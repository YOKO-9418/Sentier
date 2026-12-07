//! File de dialogues modaux : un seul affiché à la fois, les autres
//! attendent. Chaque dialogue a une fonction de fin appelée avec le bouton
//! choisi, la saisie (retirée aussitôt de l'UI) et l'état de la case.

use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};

use super::App;
use crate::ui::FrameButton;

/// Résultat d'un dialogue.
pub struct DialogResult {
    pub button: usize,
    /// Saisie ; pour une saisie masquée, l'appelant la place aussitôt dans
    /// un `SecretString` (la copie de l'UI est vidée).
    pub input: String,
    pub check: bool,
}

/// V4 J : délai après la dernière frappe de terminal pendant lequel une invite ne
/// prend pas le focus.
pub const TYPING_GRACE: std::time::Duration = std::time::Duration::from_millis(1500);

pub type DialogDone = Box<dyn FnOnce(&Rc<App>, DialogResult)>;

#[derive(Default, Clone)]
pub struct DialogSpec {
    pub title: String,
    pub text: String,
    pub detail: String,
    pub danger: bool,
    /// (libellé, masquée, valeur initiale)
    pub input: Option<(String, bool, String)>,
    /// (texte, valeur initiale)
    pub check: Option<(String, bool)>,
    /// Boutons ; le dernier est l'annulation (Échap).
    pub buttons: Vec<String>,
    /// V4 D : bouton activé par Entrée et focalisé à l'ouverture. `None` = le
    /// DERNIER (annuler/refuser) : défaut sûr ; un choix sans risque (copier)
    /// peut le désigner explicitement. Entrée dans une saisie valide la saisie
    /// (bouton 0), comme avant.
    pub default: Option<usize>,
    /// Connexion propriétaire : le dialogue est retiré si la tentative se termine.
    pub owner: Option<u64>,
    /// 7.1.0 : logo choisi (Réglages) en tête du dialogue (« À propos » seulement).
    pub logo: bool,
}

/// Index du bouton par défaut (Entrée, focus initial) : celui que la spécification
/// désigne s'il existe, sinon le DERNIER (annuler/refuser) ; 0 si aucun bouton.
pub fn safe_default(spec: &DialogSpec) -> usize {
    let last = spec.buttons.len().saturating_sub(1);
    spec.default.filter(|d| *d <= last).unwrap_or(last)
}

/// « À propos de Sentier » : avis de licence (GPL-3.0 §0) ; un seul bouton « OK »
/// (Entrée et Échap ferment), aucune donnée lue : textes fixes et version de l'exe.
pub fn about_spec() -> DialogSpec {
    use crate::i18n::app as tx;
    DialogSpec {
        title: tx::about_title().into(),
        text: tx::about_text(env!("CARGO_PKG_VERSION")),
        detail: tx::about_files().into(),
        buttons: vec![crate::i18n::common::ok().into()],
        logo: true,
        ..DialogSpec::default()
    }
}

pub struct Pending {
    pub spec: DialogSpec,
    pub done: DialogDone,
}

impl App {
    /// Ajoute un dialogue à la file (affiché dès que possible).
    pub fn dialog(self: &Rc<Self>, spec: DialogSpec, done: impl FnOnce(&Rc<App>, DialogResult) + 'static) {
        self.st.borrow_mut().dialogs.push_back(Pending { spec, done: Box::new(done) });
        self.show_next_dialog();
    }

    /// Menu Outils › « À propos de Sentier… » (file de dialogues : modal opaque,
    /// Échap = fermer, aucune touche envoyée au terminal).
    pub fn about_open(self: &Rc<Self>) {
        self.dialog(about_spec(), |_, _| {});
    }

    /// Message simple avec un bouton « OK ».
    pub fn message(self: &Rc<Self>, title: impl Into<String>, text: impl Into<String>, danger: bool) {
        let spec = DialogSpec {
            title: title.into(),
            text: text.into(),
            danger,
            buttons: vec![crate::i18n::common::ok().into()],
            ..DialogSpec::default()
        };
        self.dialog(spec, |_, _| {});
    }

    fn show_next_dialog(self: &Rc<Self>) {
        let next = {
            let mut st = self.st.borrow_mut();
            if st.dialog_current.is_some() {
                return;
            }
            let Some(p) = st.dialogs.pop_front() else { return };
            let spec = p.spec.clone();
            st.dialog_current = Some(p);
            spec
        };
        let ui = &self.ui;
        ui.set_dialog_title(next.title.as_str().into());
        ui.set_dialog_text(next.text.as_str().into());
        ui.set_dialog_detail(next.detail.as_str().into());
        ui.set_dialog_danger(next.danger);
        ui.set_dialog_logo(next.logo);
        match &next.input {
            Some((label, masked, init)) => {
                ui.set_dialog_has_input(true);
                ui.set_dialog_masked(*masked);
                ui.set_dialog_input_label(label.as_str().into());
                ui.set_dialog_input(init.as_str().into());
            }
            None => {
                ui.set_dialog_has_input(false);
                ui.set_dialog_input(SharedString::default());
            }
        }
        match &next.check {
            Some((t, v)) => {
                ui.set_dialog_check_text(t.as_str().into());
                ui.set_dialog_check(*v);
            }
            None => {
                ui.set_dialog_check_text(SharedString::default());
                ui.set_dialog_check(false);
            }
        }
        let default = safe_default(&next);
        let buttons: Vec<FrameButton> = next
            .buttons
            .iter()
            .enumerate()
            .map(|(i, b)| FrameButton {
                id: i.to_string().into(),
                label: b.as_str().into(),
                primary: i == default,
                enabled: true,
            })
            .collect();
        ui.set_dialog_buttons(ModelRc::new(VecModel::from(buttons)));
        ui.set_dialog_default(default.to_string().into());
        // V4 J (revue) : invite surgissant pendant une frappe dans un terminal (ex.
        // mot de passe d'une connexion en arrière-plan) : le champ ne prend PAS le
        // focus, sinon la suite de la frappe et Entrée y partiraient ; le focus va
        // au bouton sûr (Entrée = Annuler), un clic dans le champ suffit.
        let typing = self.st.borrow().last_term_key.is_some_and(|t| t.elapsed() < TYPING_GRACE);
        ui.set_dialog_focus_input(!typing);
        // V5 I (revue) : champ de saisie recréé à chaque dialogue (historique
        // d'annulation du précédent détruit avec lui).
        ui.set_dialog_input_flip(!ui.get_dialog_input_flip());
        // V4 J (revue) : un menu contextuel ne reste jamais au-dessus d'un dialogue.
        self.menu_close();
        ui.set_dialog_visible(true);
    }

    /// Clic sur un bouton du dialogue courant.
    pub fn dialog_button(self: &Rc<Self>, button: i32) {
        let Some(p) = self.st.borrow_mut().dialog_current.take() else { return };
        let n = p.spec.buttons.len();
        let button = usize::try_from(button).unwrap_or(n.saturating_sub(1)).min(n.saturating_sub(1));
        let input = self.ui.get_dialog_input().to_string();
        // La saisie ne reste pas dans l'UI.
        self.ui.set_dialog_input(SharedString::default());
        let check = self.ui.get_dialog_check();
        self.ui.set_dialog_visible(false);
        (p.done)(self, DialogResult { button, input, check });
        self.show_next_dialog();
    }

    /// Retire les dialogues d'une tentative de connexion terminée.
    pub fn cancel_dialogs_of(self: &Rc<Self>, owner: u64) {
        let current_matches = {
            let mut st = self.st.borrow_mut();
            st.dialogs.retain(|d| d.spec.owner != Some(owner));
            st.dialog_current.as_ref().is_some_and(|d| d.spec.owner == Some(owner))
        };
        if current_matches {
            // Abandon : la fonction de fin n'est pas appelée (la demande
            // côté réseau est déjà terminée ou annulée).
            self.st.borrow_mut().dialog_current = None;
            self.ui.set_dialog_input(SharedString::default());
            self.ui.set_dialog_visible(false);
            self.show_next_dialog();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{about_spec, safe_default};

    /// GPL-3.0 §0 : copyright, absence de garantie, licence et accès à son texte,
    /// dans les deux langues ; un seul bouton (Entrée/Échap = OK).
    #[test]
    fn about_dialog_shows_legal_notices() {
        let check = |no_warranty: &str, version3: &str| {
            let s = about_spec();
            assert!(!s.title.is_empty());
            assert!(s.text.contains(env!("CARGO_PKG_VERSION")));
            assert!(s.text.contains("Copyright (C) 2026 Sentier contributors"));
            assert!(s.text.contains("GNU"));
            assert!(s.text.contains(no_warranty), "{}", s.text);
            assert!(s.text.contains(version3), "{}", s.text);
            for f in
                ["LICENSE", "THIRD-PARTY-NOTICES.txt", "NOTICE", "https://www.gnu.org/licenses/gpl-3.0.html"]
            {
                assert!(s.detail.contains(f), "{f}");
            }
            assert_eq!(s.buttons.len(), 1);
            assert_eq!(safe_default(&s), 0);
            assert!(!s.danger && s.input.is_none() && s.check.is_none() && s.owner.is_none());
        };
        crate::i18n::actions::tests::english(|| check("WITHOUT ANY WARRANTY", "version 3 only"));
        check("SANS AUCUNE GARANTIE", "version 3 uniquement");
    }

    /// Le copyright affiché est celui de `NOTICE` (même titulaire, même année).
    #[test]
    fn about_copyright_matches_notice() {
        let notice = include_str!("../../../NOTICE");
        assert!(notice.contains(crate::i18n::app::COPYRIGHT));
    }
}
