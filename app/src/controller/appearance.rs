//! V6 : apparence du terminal (V7 : onglets « Console (CLI) · Apparence » et
//! « Interface (GUI) · Apparence » des Réglages ; l'acrylique est un réglage
//! de FENÊTRE, clé `term_acrylic` inchangée) : jeu de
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

use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};
use sshclient_core::limits::{
    bounded_opacity, bounded_ui_opacity, logo_id, logo_index, tab_overflow_id, tab_overflow_index,
    ui_theme_id, ui_theme_index, MAX_TERM_OPACITY_PCT, MAX_UI_OPACITY_PCT,
};
use sshclient_core::schemes;
use sshclient_core::uitheme::{self, UiPalette};

use super::App;

/// Réglages d'apparence (copie prise à l'ouverture des Réglages).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appearance {
    pub scheme: String,
    /// Fond : `schemes::BG_SCHEME`, `schemes::BG_SENTIER` ou (7.1.0) `schemes::BG_LOGO`.
    pub bg: String,
    pub opacity: u8,
    /// Acrylique (flou), visible à travers un fond d'opacité < 100 %.
    pub acrylic: bool,
    /// Police : famille installée, vide = police intégrée.
    pub font: String,
    /// Zoom à la molette (Ctrl+molette, Ctrl+0) ; molette seule = zoom.
    pub wheel_zoom: bool,
    pub wheel_plain: bool,
    /// V7 : opacité du fond de la vue Fichiers (« console GUI »).
    pub ui_opacity: u8,
    /// 7.1.0 : variante du logo (identifiant de `limits::LOGO_IDS`).
    pub logo: String,
    /// 7.1.1 : thème de l'interface (`limits::UI_THEME_IDS`) et couleurs enregistrées
    /// des thèmes clair, sombre et bleu (ordre de `UiPalette::ALL` ; vide = origine).
    pub theme: String,
    pub colors: [String; 3],
    /// 7.1.1 : animations d'ouverture (menus, fenêtres, panneaux).
    pub animations: bool,
    /// 7.1.4 : onglets en trop (identifiant de `limits::TAB_OVERFLOW_IDS`).
    pub tab_overflow: String,
}

impl Appearance {
    pub fn of(s: &crate::settings::Settings) -> Self {
        Self {
            scheme: s.term_scheme.clone(),
            bg: s.term_bg.clone(),
            opacity: s.term_opacity,
            acrylic: s.term_acrylic,
            font: s.term_font.clone(),
            wheel_zoom: s.wheel_zoom,
            wheel_plain: s.wheel_zoom_plain,
            ui_opacity: s.ui_opacity,
            logo: s.ui_logo.clone(),
            theme: s.ui_theme.clone(),
            colors: [s.ui_colors_light.clone(), s.ui_colors_dark.clone(), s.ui_colors_blue.clone()],
            animations: s.ui_animations,
            tab_overflow: s.ui_tab_overflow.clone(),
        }
    }

    fn store(&self, s: &mut crate::settings::Settings) {
        s.term_scheme.clone_from(&self.scheme);
        s.term_bg.clone_from(&self.bg);
        s.term_acrylic = self.acrylic;
        s.term_opacity = self.opacity;
        s.term_font.clone_from(&self.font);
        s.wheel_zoom = self.wheel_zoom;
        s.wheel_zoom_plain = self.wheel_plain;
        s.ui_opacity = self.ui_opacity;
        s.ui_logo.clone_from(&self.logo);
        s.ui_theme.clone_from(&self.theme);
        let [l, d, b] = &self.colors;
        s.ui_colors_light.clone_from(l);
        s.ui_colors_dark.clone_from(d);
        s.ui_colors_blue.clone_from(b);
        s.ui_animations = self.animations;
        s.ui_tab_overflow.clone_from(&self.tab_overflow);
    }

    /// Valeurs par défaut (= comportement d'avant la V6).
    pub fn defaults() -> Self {
        Self::of(&crate::settings::Settings::default())
    }

    /// Transparence de la fenêtre demandée : fond de la console OU fonds de
    /// la vue Fichiers d'opacité < 100 % (V7) ; l'acrylique n'est visible qu'à
    /// travers un fond translucide.
    pub fn wants_clear(&self) -> bool {
        self.opacity < MAX_TERM_OPACITY_PCT || self.ui_opacity < MAX_UI_OPACITY_PCT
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
        self.theme_edit_follow_effective();
    }

    fn appearance_to_ui(self: &Rc<Self>, a: &Appearance) {
        self.ui.set_prefs_scheme(i32::try_from(schemes::index_of(&a.scheme)).unwrap_or(0));
        self.ui.set_prefs_opacity(f32::from(a.opacity));
        self.ui.set_prefs_term_bg(i32::try_from(schemes::bg_index(&a.bg)).unwrap_or(0));
        self.ui.set_prefs_acrylic(a.acrylic);
        self.font_to_ui(&a.font);
        self.ui.set_prefs_wheel_zoom(a.wheel_zoom);
        self.ui.set_prefs_wheel_plain(a.wheel_plain);
        self.ui.set_prefs_ui_opacity(f32::from(a.ui_opacity));
        self.ui.set_prefs_ui_logo(i32::try_from(logo_index(&a.logo)).unwrap_or(0));
        self.ui.set_prefs_ui_theme(i32::try_from(ui_theme_index(&a.theme)).unwrap_or(0));
        self.ui.set_prefs_ui_animations(a.animations);
        self.ui.set_prefs_ui_tab_overflow(i32::try_from(tab_overflow_index(&a.tab_overflow)).unwrap_or(0));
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
            bg: schemes::bg_by_index(self.ui.get_prefs_term_bg()).to_owned(),
            opacity: bounded_opacity(i64::from(super::f32_to_i32(self.ui.get_prefs_opacity().round()))),
            acrylic: self.ui.get_prefs_acrylic_ok() && self.ui.get_prefs_acrylic(),
            font: self.font_from_ui(),
            wheel_zoom: self.ui.get_prefs_wheel_zoom(),
            wheel_plain: self.ui.get_prefs_wheel_plain(),
            ui_opacity: bounded_ui_opacity(i64::from(super::f32_to_i32(
                self.ui.get_prefs_ui_opacity().round(),
            ))),
            logo: logo_id(i64::from(self.ui.get_prefs_ui_logo())).to_owned(),
            theme: ui_theme_id(i64::from(self.ui.get_prefs_ui_theme())).to_owned(),
            // Couleurs : copie de travail (modifiées champ par champ, `theme_color_edited`).
            colors: Appearance::of(&self.st.borrow().settings).colors,
            animations: self.ui.get_prefs_ui_animations(),
            tab_overflow: tab_overflow_id(i64::from(self.ui.get_prefs_ui_tab_overflow())).to_owned(),
        }
    }

    /// Un contrôle a changé : appliqué tout de suite (non enregistré).
    pub fn appearance_preview(self: &Rc<Self>) {
        if !self.ui.get_prefs_visible() {
            return;
        }
        let a = self.appearance_from_ui();
        let theme_changed = a.theme != self.st.borrow().settings.ui_theme;
        // Valeurs arrondies au pas affichées telles qu'appliquées.
        self.ui.set_prefs_opacity(f32::from(a.opacity));
        self.ui.set_prefs_ui_opacity(f32::from(a.ui_opacity));
        self.appearance_preview_colors(&a);
        self.appearance_apply(&a);
        if theme_changed {
            // Le thème modifié suit le thème choisi.
            self.theme_edit_follow_effective();
        }
    }

    /// « Réinitialiser l'apparence de la console » (V7 ; V6 : tout) : jeu,
    /// fond, police, opacité du fond (appliqués) et taille de police (champ,
    /// appliquée à « Appliquer ») aux défauts ; l'acrylique (réglage de
    /// fenêtre) et les options de molette (Comportement) sont gardés.
    pub fn appearance_reset(self: &Rc<Self>) {
        let d = Appearance::defaults();
        let a = Appearance {
            scheme: d.scheme,
            bg: d.bg,
            opacity: d.opacity,
            font: d.font,
            ..self.appearance_from_ui()
        };
        self.ui.set_prefs_font(i32::from(sshclient_core::limits::DEFAULT_FONT_PX));
        self.appearance_to_ui(&a);
        self.appearance_apply(&a);
    }

    /// V7 : « Réinitialiser l'apparence de l'interface » : opacité du fond de
    /// la vue Fichiers, acrylique (réglage de fenêtre) et (7.1.0) logo aux
    /// défauts, le reste gardé.
    /// 7.1.1 : aussi le thème (« Système »), les couleurs des 3 thèmes (origine) et
    /// les animations d'ouverture (activées) ; 7.1.4 : onglets en trop (liste).
    pub fn appearance_reset_ui(self: &Rc<Self>) {
        let d = Appearance::defaults();
        let a = Appearance {
            acrylic: d.acrylic,
            ui_opacity: d.ui_opacity,
            logo: d.logo,
            theme: d.theme,
            colors: d.colors,
            animations: d.animations,
            tab_overflow: d.tab_overflow,
            ..self.appearance_from_ui()
        };
        self.appearance_to_ui(&a);
        self.appearance_apply(&a);
        self.theme_edit_follow_effective();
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
        if before.opacity != a.opacity || before.acrylic != a.acrylic || before.ui_opacity != a.ui_opacity {
            self.transparency_apply();
        }
        if before.font != a.font {
            self.font_load(a.font.clone());
        }
        if before.logo != a.logo {
            self.logo_apply();
        }
        if before.theme != a.theme || before.colors != a.colors {
            self.ui_theme_apply(false);
        }
        if before.animations != a.animations {
            self.ui.global::<crate::ui::Theme>().set_animations(a.animations);
        }
        if before.tab_overflow != a.tab_overflow {
            self.refresh_tabs();
        }
    }

    /// 7.1.0 : logo d'après le réglage : dessin de l'interface (global `Brand`)
    /// et icône de la fenêtre (si elle existe déjà ; sinon posée au premier
    /// évènement par `main.rs`). Aucun minuteur, aucune image décodée.
    pub fn logo_apply(&self) {
        let rank = logo_index(&self.st.borrow().settings.ui_logo);
        self.ui.global::<crate::ui::Brand>().set_logo(i32::try_from(rank).unwrap_or(0));
        if let Some(h) = super::window_hwnd(self.ui.window()) {
            self.window_icon_apply(h);
        }
    }

    /// 7.1.1 : thème de l'interface d'après le réglage et le thème de Windows :
    /// 11 couleurs du global `Theme`, mode sombre des widgets standard et des
    /// jeux de couleurs du terminal (`st.dark`). Sur évènement seulement.
    ///
    /// `retheme` : terminaux recolorés même sans changement clair/sombre (thème de
    /// Windows : démarrage et changement en direct ; pose aussi le fond `TermLook`).
    pub fn ui_theme_apply(self: &Rc<Self>, retheme: bool) {
        let (p, keys) = {
            let st = self.st.borrow();
            let p = UiPalette::resolve(&st.settings.ui_theme, st.windows_dark);
            (p, uitheme::keys_for(p, st.settings.ui_colors(p)))
        };
        let c = uitheme::colors(p, &keys);
        let t = self.ui.global::<crate::ui::Theme>();
        // 7.1.1 : animations d'ouverture (posées ici aussi au démarrage).
        t.set_animations(self.st.borrow().settings.ui_animations);
        t.set_bg(color(c.keys.bg));
        t.set_surface(color(c.keys.surface));
        t.set_surface_alt(color(c.derived.surface_alt));
        t.set_hover(color(c.derived.hover));
        t.set_border(color(c.keys.border));
        t.set_text(color(c.keys.text));
        t.set_muted(color(c.derived.muted));
        t.set_accent(color(c.keys.accent));
        t.set_accent_text(color(c.derived.accent_text));
        t.set_selection(color(c.keys.selection));
        t.set_selection_text(color(c.derived.selection_text));
        let dark_changed = {
            let mut st = self.st.borrow_mut();
            let changed = st.dark != c.dark;
            st.dark = c.dark;
            changed
        };
        self.ui.set_dark(c.dark);
        // Thème de Windows changé pendant que les Réglages sont ouverts : avis à jour.
        if self.ui.get_prefs_visible() {
            self.theme_edit_hidden_update();
        }
        if dark_changed || retheme {
            self.retheme_terminals();
            // Aperçu du jeu de couleurs du terminal (variante claire ou sombre).
            if self.ui.get_prefs_visible() {
                let a = Appearance::of(&self.st.borrow().settings);
                self.appearance_preview_colors(&a);
            }
        }
    }

    /// Thème modifié (Réglages) = thème effectif ; champs remplis.
    fn theme_edit_follow_effective(&self) {
        let p = {
            let st = self.st.borrow();
            UiPalette::resolve(&st.settings.ui_theme, st.windows_dark)
        };
        self.ui.set_prefs_theme_edit(i32::try_from(p.index()).unwrap_or(0));
        self.theme_rows_fill();
    }

    /// Les 6 couleurs clés du thème modifié dans les champs (nouveau modèle :
    /// champs recréés avec le texte normalisé « #RRGGBB »).
    fn theme_rows_fill(&self) {
        let p = UiPalette::from_index(i64::from(self.ui.get_prefs_theme_edit()));
        let keys = {
            let st = self.st.borrow();
            uitheme::keys_for(p, st.settings.ui_colors(p))
        };
        let rows: Vec<crate::ui::ThemeColorRow> = keys
            .to_array()
            .iter()
            .zip(crate::i18n::prefs::theme_color_labels())
            .map(|(c, label)| crate::ui::ThemeColorRow {
                label: label.into(),
                hex: uitheme::format_hex(*c).into(),
                swatch: color(*c),
            })
            .collect();
        let m = Rc::new(VecModel::from(rows));
        self.ui.set_prefs_theme_rows(ModelRc::from(m.clone()));
        self.ui.set_prefs_theme_error(SharedString::default());
        self.st.borrow_mut().theme_rows = Some(m);
        self.theme_edit_hidden_update();
    }

    /// Avis « ce thème n'est pas celui affiché » : le thème modifié diffère du
    /// thème effectif (aperçu invisible tant qu'il n'est pas choisi).
    fn theme_edit_hidden_update(&self) {
        let shown = {
            let st = self.st.borrow();
            UiPalette::resolve(&st.settings.ui_theme, st.windows_dark)
        };
        let edited = UiPalette::from_index(i64::from(self.ui.get_prefs_theme_edit()));
        self.ui.set_prefs_theme_edit_hidden(self.ui.get_prefs_visible() && edited != shown);
    }

    /// Autre thème choisi dans « Thème à modifier » (rang borné).
    pub fn theme_edit_changed(&self) {
        if !self.ui.get_prefs_visible() {
            return;
        }
        let p = UiPalette::from_index(i64::from(self.ui.get_prefs_theme_edit()));
        self.ui.set_prefs_theme_edit(i32::try_from(p.index()).unwrap_or(0));
        self.theme_rows_fill();
    }

    /// Couleur `i` du thème modifié saisie : appliquée (aperçu) si elle est au
    /// format « #RRGGBB » et garde le texte lisible ; sinon message, rien changé.
    pub fn theme_color_edited(self: &Rc<Self>, i: i32, text: &str) {
        if !self.ui.get_prefs_visible() {
            return;
        }
        let Some(idx) = usize::try_from(i).ok().filter(|i| *i < uitheme::KEY_COUNT) else { return };
        let p = UiPalette::from_index(i64::from(self.ui.get_prefs_theme_edit()));
        // Texte gardé tel que saisi (pas de saut du curseur), même refusé.
        let model = self.st.borrow().theme_rows.clone();
        if let Some(mut r) = model.as_ref().and_then(|m| m.row_data(idx)) {
            r.hex = text.into();
            if let Some(m) = &model {
                m.set_row_data(idx, r);
            }
        }
        let Some(c) = uitheme::parse_hex(text) else {
            self.ui.set_prefs_theme_error(crate::i18n::prefs::theme_color_invalid().into());
            return;
        };
        let keys = {
            let st = self.st.borrow();
            uitheme::keys_for(p, st.settings.ui_colors(p)).with(idx, c)
        };
        if !uitheme::readable(&keys) {
            self.ui.set_prefs_theme_error(crate::i18n::prefs::theme_color_unreadable().into());
            return;
        }
        let mut error = SharedString::default();
        if let Some(m) = model {
            if let Some(mut r) = m.row_data(idx) {
                r.swatch = color(c);
                m.set_row_data(idx, r);
            }
            // Un AUTRE champ encore refusé garde son message.
            for r in m.iter() {
                match uitheme::parse_hex(&r.hex) {
                    None => error = crate::i18n::prefs::theme_color_invalid().into(),
                    Some(c) if color(c) != r.swatch => {
                        error = crate::i18n::prefs::theme_color_unreadable().into();
                    }
                    Some(_) => {}
                }
            }
        }
        self.ui.set_prefs_theme_error(error);
        let mut a = self.appearance_from_ui();
        if let Some(s) = a.colors.get_mut(p.index()) {
            *s = uitheme::store_keys(p, &keys);
        }
        self.appearance_apply(&a);
    }

    /// « Couleurs d'origine de ce thème » (aperçu ; « Annuler » rétablit).
    pub fn theme_colors_reset(self: &Rc<Self>) {
        if !self.ui.get_prefs_visible() {
            return;
        }
        let p = UiPalette::from_index(i64::from(self.ui.get_prefs_theme_edit()));
        let mut a = self.appearance_from_ui();
        if let Some(s) = a.colors.get_mut(p.index()) {
            s.clear();
        }
        self.appearance_apply(&a);
        self.theme_rows_fill();
    }

    /// 7.1.0 : icône de la fenêtre `hwnd` = groupe d'icônes du logo choisi
    /// (rang + 1 ; groupe 1 = logo original). Échec ignoré (icône inchangée).
    pub fn window_icon_apply(&self, hwnd: isize) {
        let rank = logo_index(&self.st.borrow().settings.ui_logo);
        let group = u16::try_from(rank).ok().and_then(|r| r.checked_add(1)).unwrap_or(1);
        let _ = sshclient_platform::window_icon::apply(hwnd, group);
    }

    /// « Appliquer » : l'apparence affichée devient le réglage (enregistré par
    /// l'appelant) ; la copie d'ouverture est oubliée.
    /// (Listes vidées par l'appelant : `Tidy::Prefs`, après la fermeture animée.)
    pub(crate) fn appearance_commit(self: &Rc<Self>) {
        let a = self.appearance_from_ui();
        self.appearance_apply(&a);
        self.st.borrow_mut().appearance_before = None;
    }

    /// « Annuler » : état d'ouverture rétabli.
    pub(crate) fn appearance_cancel(self: &Rc<Self>) {
        let before = self.st.borrow_mut().appearance_before.take();
        if let Some(b) = before {
            self.appearance_apply(&b);
        }
    }

    /// Fenêtre fermée : listes et aperçu vidés.
    pub(crate) fn appearance_close(&self) {
        self.st.borrow_mut().appearance_before = None;
        self.st.borrow_mut().font_choices.clear();
        self.ui.set_prefs_font_names(ModelRc::default());
        self.ui.set_prefs_font_info(SharedString::default());
        self.ui.set_prefs_scheme_names(ModelRc::default());
        self.ui.set_prefs_scheme_preview(ModelRc::default());
        self.st.borrow_mut().theme_rows = None;
        self.ui.set_prefs_theme_rows(ModelRc::default());
        self.ui.set_prefs_theme_edit_hidden(false);
        self.ui.set_prefs_theme_error(SharedString::default());
    }

    /// 7.1.1 : la fenêtre revient d'une réduction (`window_restore::RestoreWatch`) :
    /// toute la fenêtre est marquée à redessiner (propriété `repaint-epoch` lue par
    /// un rectangle transparent plein cadre, `app.slint`) ; un seul rendu complet,
    /// aucun minuteur.
    pub fn force_full_repaint(&self) {
        let e = self.ui.get_repaint_epoch();
        self.ui.set_repaint_epoch(crate::window_restore::next_epoch(e));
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
        // V7 : opacité du fond de la vue Fichiers (appliquée par Slint seulement
        // quand la fenêtre est réellement translucide : `UiLook.alpha`).
        self.ui.global::<crate::ui::UiLook>().set_opacity(f32::from(a.ui_opacity) / 100.0);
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

    /// Liste affichée : police intégrée, puis les familles connues (la police
    /// réglée y figure toujours, même avant toute recherche) ; `font` choisie.
    fn font_to_ui(&self, font: &str) {
        {
            let mut st = self.st.borrow_mut();
            if !font.is_empty() && !st.font_choices.iter().any(|f| f == font) {
                st.font_choices.insert(0, font.to_owned());
            }
        }
        let st = self.st.borrow();
        let mut names: Vec<SharedString> = vec![crate::i18n::prefs::font_builtin().into()];
        names.extend(st.font_choices.iter().map(|f| SharedString::from(f.as_str())));
        let index = st.font_choices.iter().position(|f| f == font).map_or(0, |i| i.saturating_add(1));
        drop(st);
        self.ui.set_prefs_font_names(ModelRc::new(VecModel::from(names)));
        self.ui.set_prefs_font_family(i32::try_from(index).unwrap_or(0));
    }

    /// Famille choisie dans la liste ; indice hors bornes → police intégrée.
    fn font_from_ui(&self) -> String {
        let i = self.ui.get_prefs_font_family();
        usize::try_from(i)
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| self.st.borrow().font_choices.get(i).cloned())
            .unwrap_or_default()
    }

    /// « Chercher les polices » : balayage hors du fil de
    /// l'interface (registre, en-têtes, mesure des avances) ; résultat ignoré
    /// si les Réglages ont été fermés entre-temps.
    pub fn font_scan(self: &Rc<Self>) {
        if !self.ui.get_prefs_visible() {
            return;
        }
        self.ui.set_prefs_font_info(crate::i18n::prefs::font_scanning().into());
        self.blocking(crate::term::fontlist::scan_installed, |app, scan| {
            if !app.ui.get_prefs_visible() {
                return;
            }
            let current = app.font_from_ui();
            app.st.borrow_mut().font_choices = scan.choices.iter().map(|c| c.family.clone()).collect();
            app.font_to_ui(&current);
            app.ui.set_prefs_font_info(
                crate::i18n::prefs::font_scan_result(scan.choices.len(), scan.excluded).into(),
            );
        });
    }

    /// V6 : un évènement de molette de zoom : crans cumulés, appliqués UNE
    /// fois par image (un seul minuteur monocoup, jamais répétitif).
    pub(crate) fn zoom_push(self: &Rc<Self>, dy: f32) {
        let arm = {
            let mut st = self.st.borrow_mut();
            st.zoom.push(dy);
            let arm = st.zoom.pending() && !st.zoom_armed;
            if arm {
                st.zoom_armed = true;
            }
            arm
        };
        if arm {
            let weak = Rc::downgrade(self);
            slint::Timer::single_shot(sshclient_core::limits::FRAME_INTERVAL, move || {
                if let Some(app) = weak.upgrade() {
                    app.zoom_fire();
                }
            });
        }
    }

    /// Applique les crans cumulés : une nouvelle taille, un recalcul de grille
    /// et un envoi de taille au serveur par terminal visible. La taille est
    /// gardée en mémoire et enregistrée avec les réglages (fermeture, Réglages).
    fn zoom_fire(self: &Rc<Self>) {
        let (steps, cur) = {
            let mut st = self.st.borrow_mut();
            st.zoom_armed = false;
            (st.zoom.take(), st.settings.font_px)
        };
        let px = sshclient_core::limits::zoomed_font_px(cur, steps);
        self.zoom_set(px);
    }

    /// Ctrl+0 : taille de police par défaut.
    pub(crate) fn zoom_reset(self: &Rc<Self>) {
        self.st.borrow_mut().zoom = crate::term::zoom::ZoomAcc::default();
        self.zoom_set(sshclient_core::limits::DEFAULT_FONT_PX);
    }

    fn zoom_set(self: &Rc<Self>, px: u16) {
        if self.st.borrow().settings.font_px == px {
            return;
        }
        self.st.borrow_mut().settings.font_px = px;
        for g in 0..2 {
            if let Some(id) = self.active_tab(g) {
                if self.with_term(id, |_| ()).is_some() {
                    self.fit_tab(id);
                }
            }
        }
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
        assert!(d.wheel_zoom && !d.wheel_plain, "zoom Ctrl+molette actif, molette seule inactive");
        assert!(d.font.is_empty(), "police intégrée");
        assert!(
            !Appearance { acrylic: true, ..d.clone() }.wants_clear(),
            "acrylique seul : rien de translucide"
        );
        assert!(!d.wants_clear(), "défaut : opaque, comme avant la V6");
        assert!(Appearance { opacity: 95, ..d.clone() }.wants_clear());
        // V7 : la vue Fichiers translucide suffit à rendre la fenêtre transparente.
        assert_eq!(d.ui_opacity, 100, "défaut : vue Fichiers opaque, comme avant la V7");
        assert!(Appearance { ui_opacity: 95, ..d.clone() }.wants_clear());
        assert!(!Appearance { ui_opacity: 100, acrylic: true, ..d.clone() }.wants_clear());
        assert_eq!(scheme_names().len(), schemes::SCHEMES.len());
        assert_eq!(color(0x12_34_56), Color::from_rgb_u8(0x12, 0x34, 0x56));
    }
}
