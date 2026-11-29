//! V6 : apparence du terminal (section « Apparence » des Réglages) : jeu de
//! couleurs, appliqué EN DIRECT pendant que la fenêtre est ouverte ;
//! « Appliquer » enregistre, « Annuler » rétablit l'état d'ouverture.
//! Aucune donnée retenue fenêtre fermée (aperçu et listes vidés).

use std::rc::Rc;

use slint::{Color, ModelRc, SharedString, VecModel};
use sshclient_core::schemes;

use super::App;

/// Réglages d'apparence (copie prise à l'ouverture des Réglages).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appearance {
    pub scheme: String,
}

impl Appearance {
    pub fn of(s: &crate::settings::Settings) -> Self {
        Self { scheme: s.term_scheme.clone() }
    }

    fn store(&self, s: &mut crate::settings::Settings) {
        s.term_scheme.clone_from(&self.scheme);
    }

    /// Valeurs par défaut (= comportement d'avant la V6).
    pub fn defaults() -> Self {
        Self::of(&crate::settings::Settings::default())
    }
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
        self.appearance_to_ui(&a);
        self.st.borrow_mut().appearance_before = Some(a);
    }

    fn appearance_to_ui(self: &Rc<Self>, a: &Appearance) {
        self.ui.set_prefs_scheme(i32::try_from(schemes::index_of(&a.scheme)).unwrap_or(0));
        self.appearance_preview_colors(&a.scheme);
    }

    fn appearance_preview_colors(&self, id: &str) {
        let c = schemes::by_id(id).colors_for(self.st.borrow().dark);
        let mut v = vec![color(c.bg), color(c.fg)];
        v.extend(c.ansi.iter().map(|x| color(*x)));
        self.ui.set_prefs_scheme_preview(ModelRc::new(VecModel::from(v)));
    }

    /// Valeurs de l'interface, bornées (indices hors bornes → défaut).
    fn appearance_from_ui(&self) -> Appearance {
        Appearance { scheme: schemes::by_index(self.ui.get_prefs_scheme()).id.to_owned() }
    }

    /// Un contrôle a changé : appliqué tout de suite (non enregistré).
    pub fn appearance_preview(self: &Rc<Self>) {
        if !self.ui.get_prefs_visible() {
            return;
        }
        let a = self.appearance_from_ui();
        self.appearance_preview_colors(&a.scheme);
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
        if before.scheme != a.scheme {
            self.retheme_terminals();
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v6_appearance_defaults_are_previous_behaviour() {
        let d = Appearance::defaults();
        assert_eq!(d.scheme, schemes::DEFAULT_SCHEME);
        assert_eq!(scheme_names().len(), schemes::SCHEMES.len());
        assert_eq!(color(0x12_34_56), Color::from_rgb_u8(0x12, 0x34, 0x56));
    }
}
