//! V7 F — basculer entre les sessions : UN ordre unique couvre les onglets de
//! console (CLI) ET les vues Fichiers (GUI), dans l'ordre d'affichage (groupe
//! 1 puis groupe 2 en côte à côte ; logique pure dans `taborder`). Commandes
//! assignables (`core::shortcuts::Command`) : session suivante / précédente,
//! aller à la session N, console ↔ Fichiers de la connexion active. Rien
//! verrouillé ni sous une fenêtre modale ; le clavier suit la session choisie.

use std::rc::Rc;

use super::tabs::NewTab;
use super::{taborder, App};
use crate::i18n::tabs as tr;

impl App {
    /// (groupe, position, identifiant) de chaque session, dans l'ordre affiché.
    fn session_list(&self) -> Vec<(usize, usize, u64)> {
        let second = self.ui.get_layout() != 0;
        let st = self.st.borrow();
        let orders: Vec<&[u64]> = st.groups.iter().map(|g| g.order.as_slice()).collect();
        taborder::session_order(&orders, second)
    }

    /// Position de la session active (onglet actif du groupe actif).
    fn session_current(&self, list: &[(usize, usize, u64)]) -> Option<usize> {
        let st = self.st.borrow();
        let g = st.active_group;
        let id = st.groups.get(g)?.active?;
        list.iter().position(|(gg, _, x)| *gg == g && *x == id)
    }

    fn switch_allowed(&self) -> bool {
        self.can_run_background() && !self.modal_open()
    }

    /// Active l'onglet `i` du groupe `g` et lui donne le clavier.
    fn session_activate(self: &Rc<Self>, g: usize, i: usize) {
        self.tab_select(g, i);
    }

    /// Le clavier va à la vue active : tout de suite (vue existante) et, par
    /// un minuteur À UN COUP, une fois la vue créée par Slint (passage console
    /// → Fichiers dans un même groupe : la vue n'existe qu'au rendu suivant).
    /// Jamais sous une fenêtre modale ni verrouillé.
    pub(crate) fn focus_active_view(self: &Rc<Self>) {
        // Slint ne rend le clavier à personne quand l'élément qui l'avait disparaît :
        // toute ouverture, fermeture ou bascule de vue doit donc passer par ici.
        if self.can_run_background() && !self.modal_open() {
            self.ui.invoke_focus_active_view();
        }
        let weak = Rc::downgrade(self);
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(app) = weak.upgrade() {
                if app.can_run_background() && !app.modal_open() {
                    app.ui.invoke_focus_active_view();
                }
            }
        });
    }

    /// Session suivante (`forward`) ou précédente, avec bouclage ; aucune
    /// action s'il y a au plus une session.
    pub fn session_step(self: &Rc<Self>, forward: bool) {
        if !self.switch_allowed() {
            return;
        }
        let list = self.session_list();
        let cur = self.session_current(&list);
        let Some(p) = taborder::step(list.len(), cur, forward) else { return };
        if let Some((g, i, _)) = list.get(p).copied() {
            self.session_activate(g, i);
        }
    }

    /// Session de rang `n` (1 à 9) ; sans effet hors bornes.
    pub fn session_go(self: &Rc<Self>, n: usize) {
        if !self.switch_allowed() {
            return;
        }
        let list = self.session_list();
        let Some(p) = taborder::nth(list.len(), n) else { return };
        if let Some((g, i, _)) = list.get(p).copied() {
            self.session_activate(g, i);
        }
    }

    /// Pour la connexion de la session active : de sa console à sa vue Fichiers
    /// et inversement (la première dans l'ordre affiché). Si l'autre vue
    /// n'existe pas, elle est ouverte sur la connexion ACTIVE ; une connexion
    /// fermée ou en cours d'établissement n'est jamais rouverte ici (message).
    pub fn session_toggle_view(self: &Rc<Self>) {
        if !self.switch_allowed() {
            return;
        }
        let list = self.session_list();
        let Some((g, i, id)) = self.session_current(&list).and_then(|c| list.get(c).copied()) else {
            return;
        };
        let (target, live, is_term) = {
            let st = self.st.borrow();
            let Some(t) = st.tabs.iter().find(|t| t.id == id) else { return };
            let (conn_id, is_term) = (t.conn_id, t.is_term());
            let target = list
                .iter()
                .find(|(_, _, x)| {
                    st.tabs.iter().any(|o| o.id == *x && o.conn_id == conn_id && o.is_term() != is_term)
                })
                .copied();
            let live = st.conns.iter().any(|c| c.id == conn_id && c.is_live());
            (target, live, is_term)
        };
        if let Some((tg, ti, _)) = target {
            self.session_activate(tg, ti);
        } else if live {
            self.tab_new_view(g, i, if is_term { NewTab::Files } else { NewTab::Terminal }, false);
            self.focus_active_view();
        } else {
            self.status(tr::switch_needs_live_connection(), false);
        }
    }
}
