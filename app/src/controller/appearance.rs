//! V6 : apparence du terminal (section « Apparence » des Réglages) : jeu de
//! couleurs et transparence du fond, appliqués EN DIRECT pendant
//! que la fenêtre est ouverte ; « Appliquer » enregistre, « Annuler » rétablit
//! l'état d'ouverture. Aucune donnée retenue fenêtre fermée (aperçu et listes
//! vidés).
//!
//! Transparence : seulement le FOND du terminal (cellules au fond par défaut
//! et marge) ; texte, onglets, panneaux, vue Fichiers et dialogues restent
//! opaques ; tout dialogue autre que les Réglages et le verrouillage rendent la
//! fenêtre opaque (`app.slint`, `term-see-through`). DWM est réglé D'ABORD
//! (`platform::backdrop`) : refus → fond opaque gardé, message non bloquant.

use std::rc::Rc;

use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel};
use sshclient_core::limits::{bounded_opacity, MAX_TERM_OPACITY_PCT};
use sshclient_core::schemes;

use super::App;

/// Réglages d'apparence (copie prise à l'ouverture des Réglages).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appearance {
    pub scheme: String,
    /// Fond : `schemes::BG_SCHEME` ou `schemes::BG_SENTIER`.
    pub bg: String,
    pub opacity: u8,
    /// Acrylique (flou), visible à travers un fond d'opacité < 100 %.
    pub acrylic: bool,
}

impl Appearance {
    pub fn of(s: &crate::settings::Settings) -> Self {
        Self {
            scheme: s.term_scheme.clone(),
            bg: s.term_bg.clone(),
            opacity: s.term_opacity,
            acrylic: s.term_acrylic,
        }
    }

    fn store(&self, s: &mut crate::settings::Settings) {
        s.term_scheme.clone_from(&self.scheme);
        s.term_bg.clone_from(&self.bg);
        s.term_acrylic = self.acrylic;
        s.term_opacity = self.opacity;
    }

    /// Valeurs par défaut (= comportement d'avant la V6).
    pub fn defaults() -> Self {
        Self::of(&crate::settings::Settings::default())
    }

    /// Transparence demandée (opacité < 100 % ; l'acrylique n'est visible qu'à
    /// travers un fond translucide).
    pub fn wants_clear(&self) -> bool {
        self.opacity < MAX_TERM_OPACITY_PCT
    }
}

/// État DWM appliqué à la fenêtre (acrylique seulement avec la transparence).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DwmState {
    pub clear: bool,
    pub acrylic: bool,
}

/// Noms affichés des jeux (ordre de `schemes::SCHEMES`).
fn scheme_names() -> Vec<SharedString> {
    schemes::SCHEMES
        .iter()
        .map(|s| {
            if s.id == schemes::DEFAULT_SCHEME {
                crate::i18n::prefs::scheme_default_name().into()
            } else {
                s.name.into()
            }
        })
        .collect()
}

fn color(c: u32) -> Color {
    let [_, r, g, b] = c.to_be_bytes();
    Color::from_rgb_u8(r, g, b)
}

impl App {
    /// Ouverture des Réglages : copie de l'état, listes et aperçu.
    pub(crate) fn appearance_open(self: &Rc<Self>) {
        let a = Appearance::of(&self.st.borrow().settings);
        self.ui.set_prefs_scheme_names(ModelRc::new(VecModel::from(scheme_names())));
        self.ui.set_prefs_acrylic_ok(sshclient_platform::backdrop::acrylic_supported());
        self.appearance_to_ui(&a);
        self.st.borrow_mut().appearance_before = Some(a);
    }

    fn appearance_to_ui(self: &Rc<Self>, a: &Appearance) {
        self.ui.set_prefs_scheme(i32::try_from(schemes::index_of(&a.scheme)).unwrap_or(0));
        self.ui.set_prefs_opacity(f32::from(a.opacity));
        self.ui.set_prefs_term_bg(i32::from(a.bg == schemes::BG_SENTIER));
        self.ui.set_prefs_acrylic(a.acrylic);
        self.appearance_preview_colors(a);
    }

    fn appearance_preview_colors(&self, a: &Appearance) {
        let c = schemes::effective_colors(&a.scheme, &a.bg, self.st.borrow().dark);
        let mut v = vec![color(c.bg), color(c.fg)];
        v.extend(c.ansi.iter().map(|x| color(*x)));
        self.ui.set_prefs_scheme_preview(ModelRc::new(VecModel::from(v)));
    }

    /// Valeurs de l'interface, bornées (indices ou valeurs hors bornes → bornes).
    fn appearance_from_ui(&self) -> Appearance {
        Appearance {
            scheme: schemes::by_index(self.ui.get_prefs_scheme()).id.to_owned(),
            bg: if self.ui.get_prefs_term_bg() == 1 { schemes::BG_SENTIER } else { schemes::BG_SCHEME }
                .to_owned(),
            opacity: bounded_opacity(i64::from(super::f32_to_i32(self.ui.get_prefs_opacity().round()))),
            acrylic: self.ui.get_prefs_acrylic_ok() && self.ui.get_prefs_acrylic(),
        }
    }

    /// Un contrôle a changé : appliqué tout de suite (non enregistré).
    pub fn appearance_preview(self: &Rc<Self>) {
        if !self.ui.get_prefs_visible() {
            return;
        }
        let a = self.appearance_from_ui();
        // Valeur arrondie au pas affichée telle qu'appliquée.
        self.ui.set_prefs_opacity(f32::from(a.opacity));
        self.appearance_preview_colors(&a);
        self.appearance_apply(&a);
    }

    /// « Réinitialiser l'apparence » : défauts dans l'interface ET appliqués.
    pub fn appearance_reset(self: &Rc<Self>) {
        let d = Appearance::defaults();
        self.appearance_to_ui(&d);
        self.appearance_apply(&d);
    }

    /// Applique `a` aux terminaux ouverts (seulement ce qui change).
    pub(crate) fn appearance_apply(self: &Rc<Self>, a: &Appearance) {
        let before = Appearance::of(&self.st.borrow().settings);
        if before == *a {
            return;
        }
        a.store(&mut self.st.borrow_mut().settings);
        if before.scheme != a.scheme || before.bg != a.bg {
            self.retheme_terminals();
        }
        if before.opacity != a.opacity || before.acrylic != a.acrylic {
            self.transparency_apply();
        }
    }

    /// « Appliquer » : l'apparence affichée devient le réglage (enregistré par
    /// l'appelant) ; la copie d'ouverture est oubliée.
    pub(crate) fn appearance_commit(self: &Rc<Self>) {
        let a = self.appearance_from_ui();
        self.appearance_apply(&a);
        self.appearance_close();
    }

    /// « Annuler » : état d'ouverture rétabli.
    pub(crate) fn appearance_cancel(self: &Rc<Self>) {
        let before = self.st.borrow_mut().appearance_before.take();
        if let Some(b) = before {
            self.appearance_apply(&b);
        }
        self.appearance_close();
    }

    /// Fenêtre fermée : listes et aperçu vidés.
    fn appearance_close(&self) {
        self.st.borrow_mut().appearance_before = None;
        self.ui.set_prefs_scheme_names(ModelRc::default());
        self.ui.set_prefs_scheme_preview(ModelRc::default());
    }

    /// Transparence : DWM d'abord (fenêtre créée), puis l'interface et les
    /// terminaux (un rendu complet chacun, seulement si l'état change).
    /// Appelée au premier évènement de la fenêtre et à chaque changement.
    pub fn transparency_apply(self: &Rc<Self>) {
        let a = Appearance::of(&self.st.borrow().settings);
        let clear = a.wants_clear();
        let want = DwmState { clear, acrylic: clear && a.acrylic };
        let applied = self.st.borrow().dwm;
        let effective =
            if applied == Some(want) { want } else { self.dwm_sync(want, applied.unwrap_or_default()) };
        let look = self.ui.global::<crate::ui::TermLook>();
        look.set_opacity(f32::from(a.opacity) / 100.0);
        look.set_clear(effective.clear);
        let changed = {
            let mut st = self.st.borrow_mut();
            let c = st.term_clear != effective.clear;
            st.term_clear = effective.clear;
            c
        };
        if changed {
            self.terminals_clear_bg(effective.clear);
        }
    }

    /// Règle DWM ; renvoie l'état réellement obtenu (repli opaque en cas de refus).
    fn dwm_sync(self: &Rc<Self>, want: DwmState, before: DwmState) -> DwmState {
        let Some(h) = super::window_hwnd(self.ui.window()) else {
            // Fenêtre pas encore créée : opaque jusqu'au premier évènement.
            return DwmState::default();
        };
        let mut got = before;
        if want.clear != before.clear {
            if sshclient_platform::backdrop::set_transparent(h, want.clear) {
                got.clear = want.clear;
            } else if want.clear {
                self.status(crate::i18n::prefs::transparency_refused(), true);
            }
        }
        // Acrylique : appelé seulement s'il change (jamais si l'utilisateur ne
        // l'a pas activé : fenêtre laissée au défaut de Windows) ; coupé avec la
        // transparence.
        let want_acr = want.acrylic && got.clear;
        if want_acr != before.acrylic && sshclient_platform::backdrop::acrylic_supported() {
            if sshclient_platform::backdrop::set_acrylic(h, want_acr) {
                got.acrylic = want_acr;
            } else if want_acr {
                self.status(crate::i18n::prefs::acrylic_refused(), true);
            }
        }
        self.st.borrow_mut().dwm = Some(got);
        got
    }

    /// Fond par défaut des terminaux ouverts transparent (ou non) : un rendu
    /// complet par terminal, grille intacte.
    fn terminals_clear_bg(self: &Rc<Self>, clear: bool) {
        let ids: Vec<u64> = self.st.borrow().tabs.iter().filter(|t| t.is_term()).map(|t| t.id).collect();
        for id in ids {
            let cb = self.with_term(id, |t| {
                let v = t.view.as_mut()?;
                v.renderer.clear_bg = clear;
                t.shared.lock().force_full = true;
                Some(std::sync::Arc::clone(&t.on_frame))
            });
            if let (Some(Some(cb)), Some(sh)) = (cb, self.with_term(id, |t| std::sync::Arc::clone(&t.shared)))
            {
                sh.notify(&cb);
            }
        }
    }
}

impl App {
    /// V6 : charge la police `family` (vide = intégrée) hors du fil de
    /// l'interface ; échec → police intégrée et message non bloquant. Un seul
    /// résultat appliqué (le plus récent) ; une seule police en mémoire.
    pub(crate) fn font_load(self: &Rc<Self>, family: String) {
        let gen = {
            let mut st = self.st.borrow_mut();
            st.font_gen = st.font_gen.wrapping_add(1);
            st.font_gen
        };
        self.blocking(
            move || crate::term::font::FontFace::load_configured(&family),
            move |app, (r, err)| {
                if app.st.borrow().font_gen != gen {
                    return;
                }
                if err.is_some() {
                    app.status(crate::i18n::prefs::font_fallback(), true);
                }
                match r {
                    Ok(f) => {
                        app.st.borrow_mut().font = Some(f);
                        app.refont_terminals();
                    }
                    Err(e) => app.status(crate::i18n::app::terminal_font(&e), true),
                }
            },
        );
    }

    /// Nouvelle police : terminaux visibles recalculés ; vues masquées
    /// libérées (recréées à leur affichage) pour ne garder qu'une police.
    fn refont_terminals(self: &Rc<Self>) {
        let visible: Vec<u64> = (0..2).filter_map(|g| self.active_tab(g)).collect();
        let ids: Vec<u64> = self.st.borrow().tabs.iter().filter(|t| t.is_term()).map(|t| t.id).collect();
        for id in ids {
            if visible.contains(&id) {
                self.fit_tab(id);
            } else {
                let _ = self.with_term(id, |t| t.view = None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v6_appearance_defaults_are_previous_behaviour() {
        let d = Appearance::defaults();
        assert_eq!(d.scheme, schemes::DEFAULT_SCHEME);
        assert_eq!(d.opacity, 100);
        assert!(!d.acrylic);
        assert!(
            !Appearance { acrylic: true, ..d.clone() }.wants_clear(),
            "acrylique seul : rien de translucide"
        );
        assert!(!d.wants_clear(), "défaut : opaque, comme avant la V6");
        assert!(Appearance { opacity: 95, ..d.clone() }.wants_clear());
        assert_eq!(scheme_names().len(), schemes::SCHEMES.len());
        assert_eq!(color(0x12_34_56), Color::from_rgb_u8(0x12, 0x34, 0x56));
    }
}
