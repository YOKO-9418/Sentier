//! V4 I — barre d'état à segments cliquables, masqués quand ils valent zéro :
//! transferts en cours (→ file de la vue Fichiers), tunnels actifs (→ panneau
//! Tunnels), actions en cours (→ menu « Annuler les actions en cours »),
//! verrouillage automatique (valeur du réglage, STATIQUE : aucun compte à
//! rebours, donc aucun minuteur ; → Réglages), message (détails, comme avant).
//! Mises à jour sur évènement seulement (instantané de file, début/fin d'action,
//! tunnel démarré/arrêté, réglage modifié).

use std::rc::Rc;

use slint::SharedString;

use super::panel::Panel;
use super::tabs::TabKind;
use super::App;

/// Textes des segments (vide = masqué). Pur.
#[must_use]
pub fn segments(transfers: usize, actions: usize, autolock_min: u32) -> (String, String, String) {
    use crate::i18n::statusbar as tr;
    let t = if transfers == 0 { String::new() } else { tr::transfers(transfers) };
    let a = if actions == 0 { String::new() } else { tr::actions_running(actions) };
    let l = if autolock_min == 0 { String::new() } else { tr::autolock(autolock_min) };
    (t, a, l)
}

/// 7.1.2 : segment « échange de clés » de la session de l'onglet actif : (texte,
/// libellé accessible) ; `None` = aucune session connectée : vides (masqué). Pur.
#[must_use]
pub fn kex_segment(post_quantum: Option<bool>) -> (&'static str, &'static str) {
    post_quantum.map_or(("", ""), crate::i18n::statusbar::kex)
}

impl App {
    /// Recalcule les segments (sur évènement).
    pub fn status_segments_refresh(&self) {
        let (transfers, actions, autolock) = {
            let st = self.st.borrow();
            let tr: usize = st
                .tabs
                .iter()
                .map(|t| match &t.kind {
                    TabKind::Files(f) => {
                        f.snapshot.as_ref().map_or(0, |s| s.running.saturating_add(s.queued))
                    }
                    TabKind::Term(_) => 0,
                })
                .fold(0, usize::saturating_add);
            (tr, st.act.running.iter().filter(|c| !c.is_cancelled()).count(), st.settings.autolock_min)
        };
        let (t, a, l) = segments(transfers, actions, autolock);
        self.ui.set_status_transfers(SharedString::from(t));
        self.ui.set_status_actions(SharedString::from(a));
        self.ui.set_status_autolock(SharedString::from(l));
    }

    /// Clic sur un segment (`x`, `y` : position dans la fenêtre, pour un menu).
    pub fn status_segment(self: &Rc<Self>, id: &str, x: f32, y: f32) {
        if !self.ui.get_unlocked() || self.st.borrow().locked_now || self.modal_open() {
            return;
        }
        match id {
            "transfers" => self.show_active_transfers(),
            "tunnels" => self.panel_open(Panel::Tunnels),
            "actions" => self.running_actions_menu(x, y),
            "autolock" => self.prefs_open(),
            // 7.1.3 : indicateur « Post-quantique / Classique » → Réglages > Connexion SSH.
            "kex" => {
                self.ui.set_prefs_tab(crate::prefs_tabs::TAB_SSH_CONNECTION);
                self.prefs_open();
            }
            _ => {}
        }
    }

    /// Affiche la vue Fichiers qui a des transferts actifs, file dépliée.
    fn show_active_transfers(self: &Rc<Self>) {
        let target = {
            let st = self.st.borrow();
            st.tabs
                .iter()
                .find(|t| match &t.kind {
                    TabKind::Files(f) => f.snapshot.as_ref().is_some_and(|s| s.running > 0 || s.queued > 0),
                    TabKind::Term(_) => false,
                })
                .map(|t| t.id)
        };
        let Some(id) = target else { return };
        let pos = {
            let st = self.st.borrow();
            st.groups
                .iter()
                .enumerate()
                .find_map(|(g, gr)| gr.order.iter().position(|x| *x == id).map(|i| (g, i)))
        };
        if let Some((g, i)) = pos {
            self.with_files(id, |f| f.queue_visible = true);
            self.tab_select(g, i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{kex_segment, segments};

    /// 7.1.2 G : post-quantique, classique, aucune session (masqué).
    #[test]
    fn v712_kex_segment() {
        assert_eq!(kex_segment(Some(true)), ("Post-quantique", "Échange de clés post-quantique"));
        assert_eq!(kex_segment(Some(false)), ("Classique", "Échange de clés classique"));
        assert_eq!(kex_segment(None), ("", ""));
        use sshclient_core::display::{set_thread_override, Lang, LangPref, Prefs};
        set_thread_override(Some(Prefs { lang: LangPref::EnUs, ..Prefs::default() }.resolve(Lang::EnUs)));
        assert_eq!(kex_segment(Some(true)), ("Post-quantum", "Post-quantum key exchange"));
        assert_eq!(kex_segment(Some(false)), ("Classic", "Classic key exchange"));
        set_thread_override(None);
    }

    #[test]
    fn segments_hidden_at_zero() {
        assert_eq!(segments(0, 0, 0), (String::new(), String::new(), String::new()));
        assert_eq!(segments(1, 1, 10).0, "1 transfert");
        assert_eq!(segments(3, 2, 10).1, "2 actions en cours");
        assert_eq!(segments(0, 0, 240).2, "Verrouillage auto : 240 min");
        assert_eq!(segments(usize::MAX, usize::MAX, u32::MAX).0, format!("{} transferts", usize::MAX));
    }

    #[test]
    fn v52_segments_in_english() {
        use sshclient_core::display::{set_thread_override, Lang, LangPref, Prefs};
        set_thread_override(Some(Prefs { lang: LangPref::EnUs, ..Prefs::default() }.resolve(Lang::EnUs)));
        assert_eq!(
            segments(1, 1, 10),
            ("1 transfer".into(), "1 action running".into(), "Auto-lock: 10 min".into())
        );
        assert_eq!(segments(3, 2, 0).0, "3 transfers");
        assert_eq!(segments(3, 2, 0).1, "2 actions running");
        assert_eq!(crate::i18n::statusbar::connections(1), "1 connection");
        assert_eq!(crate::i18n::statusbar::connections(0), "0 connections");
        assert_eq!(crate::i18n::statusbar::transfers_summary(2, "1.5 MB/s"), "2 transfers 1.5 MB/s");
        set_thread_override(Some(Prefs::default().resolve(Lang::Fr)));
        assert_eq!(crate::i18n::statusbar::connections(2), "2 connexions");
        assert_eq!(crate::i18n::statusbar::connections(1), "1 connexion");
        set_thread_override(None);
    }
}
