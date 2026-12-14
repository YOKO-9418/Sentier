//! V4 E — panneau latéral NON modal (Journal, Tunnels, Actions, Hôtes connus) :
//! un seul panneau à la fois, à droite de la zone des onglets qu'il réduit.
//! Son contenu n'est instancié que s'il est ouvert (`if` Slint) et ses modèles
//! sont vidés à la fermeture. Verrouillage : fermé et vidé, le dernier panneau
//! rouvre au déverrouillage (contenus relus). Aucune mise à jour périodique.

use std::rc::Rc;

use slint::{ModelRc, SharedString};
use sshclient_core::limits::{bounded_ratio, DEFAULT_PANEL_RATIO, MAX_PANEL_RATIO, MIN_PANEL_RATIO};

use super::App;

/// Panneaux latéraux (ordre de la bande d'icônes ; valeur = code de l'UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Journal = 1,
    Tunnels = 2,
    Actions = 3,
    KnownHosts = 4,
}

impl Panel {
    pub const ALL: [Panel; 4] = [Panel::Journal, Panel::Tunnels, Panel::Actions, Panel::KnownHosts];

    /// Code de l'interface → panneau (inconnu : `None`).
    #[must_use]
    pub fn from_code(code: i32) -> Option<Panel> {
        Panel::ALL.into_iter().find(|p| *p as i32 == code)
    }
}

impl App {
    /// Panneau ouvert (au plus un).
    pub fn current_panel(&self) -> Option<Panel> {
        let ui = &self.ui;
        if ui.get_journal_visible() {
            Some(Panel::Journal)
        } else if ui.get_tunnels_visible() {
            Some(Panel::Tunnels)
        } else if ui.get_actions_visible() {
            Some(Panel::Actions)
        } else if ui.get_kh_visible() {
            Some(Panel::KnownHosts)
        } else {
            None
        }
    }

    /// Bande d'icônes et menu Outils : ouvre le panneau, ou le ferme s'il est déjà ouvert.
    pub fn panel_toggle(self: &Rc<Self>, p: Panel) {
        if !self.ui.get_unlocked() {
            return;
        }
        if self.current_panel() == Some(p) {
            self.panel_close();
        } else {
            self.panel_open(p);
        }
    }

    /// Ouvre `p` (contenu relu) après avoir fermé et vidé le panneau courant.
    pub fn panel_open(self: &Rc<Self>, p: Panel) {
        if !self.ui.get_unlocked() {
            return;
        }
        if let Some(cur) = self.current_panel() {
            if cur == p {
                return;
            }
            self.panel_close();
        }
        match p {
            Panel::Journal => self.journal_open(),
            Panel::Tunnels => self.tunnels_open(),
            Panel::Actions => self.actions_open(None),
            Panel::KnownHosts => self.kh_open(),
        }
    }

    /// Appelé au début de chaque ouverture (`journal_open`, `tunnels_open`,
    /// `actions_open`, `kh_open`, quel que soit le chemin : menu, barre d'actions,
    /// palette) : un seul panneau à la fois.
    pub fn panel_prepare(self: &Rc<Self>, p: Panel) {
        if self.current_panel().is_some_and(|cur| cur != p) {
            self.panel_close();
        }
    }

    /// Ferme le panneau courant et détruit ses modèles (lignes du journal,
    /// listes, formulaire, identifiants SOCKS affichés).
    pub fn panel_close(self: &Rc<Self>) {
        match self.current_panel() {
            Some(Panel::Journal) => self.journal_close(),
            Some(Panel::Tunnels) => self.tunnels_close(),
            Some(Panel::Actions) => self.actions_close(),
            Some(Panel::KnownHosts) => self.kh_close(),
            None => {}
        }
        // 7.1.1 : modèles vidés après la fermeture animée (`closing`) ; les
        // identifiants SOCKS sont déjà effacés (`tunnels_close`).
        self.tidy_later(super::closing::Tidy::Panels);
    }

    /// Vide les modèles des quatre panneaux (fermés), y compris les champs des
    /// formulaires Actions et Tunnels : rien ne reste interrogeable.
    pub fn panel_clear_models(&self) {
        self.panel_clear_models_except(None);
    }

    /// Vide les modèles de chaque panneau sauf `keep` (celui ouvert).
    pub(crate) fn panel_clear_models_except(&self, keep: Option<Panel>) {
        let ui = &self.ui;
        for p in Panel::ALL {
            if Some(p) == keep {
                continue;
            }
            match p {
                Panel::Journal => {
                    ui.set_journal_lines(ModelRc::default());
                    ui.set_journal_info(SharedString::default());
                }
                Panel::Tunnels => {
                    ui.set_tunnels_rows(ModelRc::default());
                    self.clear_tunnel_credentials();
                    ui.set_tf_name(SharedString::default());
                    ui.set_tf_session(SharedString::default());
                    ui.set_tf_error(SharedString::default());
                }
                Panel::Actions => {
                    ui.set_actions_items(ModelRc::default());
                    ui.set_af_name(SharedString::default());
                    ui.set_af_session(SharedString::default());
                    ui.set_af_command(SharedString::default());
                    ui.set_af_args(SharedString::default());
                    ui.set_af_shortcut(SharedString::default());
                    ui.set_af_error(SharedString::default());
                }
                Panel::KnownHosts => {
                    ui.set_kh_rows(ModelRc::default());
                    ui.set_kh_sources(ModelRc::default());
                    ui.set_kh_info(SharedString::default());
                    ui.set_kh_filter(SharedString::default());
                }
            }
        }
    }

    /// Verrouillage : panneau fermé et vidé ; mémorisé pour le déverrouillage.
    pub fn panel_lock(self: &Rc<Self>) {
        let cur = self.current_panel();
        let sel = if cur == Some(Panel::Tunnels) { self.ui.get_tunnels_selected() } else { -1 };
        {
            let mut st = self.st.borrow_mut();
            st.last_panel = cur;
            st.last_tunnel_sel = sel;
        }
        if cur.is_some() {
            self.panel_close();
        }
        self.panel_clear_models();
    }

    /// Déverrouillage : le dernier panneau rouvre (contenu relu).
    pub fn panel_unlock(self: &Rc<Self>) {
        let (last, sel) = {
            let mut st = self.st.borrow_mut();
            (st.last_panel.take(), std::mem::replace(&mut st.last_tunnel_sel, -1))
        };
        if let Some(p) = last {
            self.panel_open(p);
            // Tunnel sélectionné avant le verrouillage : resélectionné (ses
            // identifiants SOCKS réapparaissent s'il tourne toujours, règle V3).
            if p == Panel::Tunnels && sel >= 0 {
                self.tunnels_select(sel);
            }
        }
    }

    /// Poignée relâchée : largeur bornée, enregistrée par le minuteur monocoup existant.
    pub fn panel_ratio_committed(self: &Rc<Self>, r: f32) {
        let r = bounded_ratio(r, MIN_PANEL_RATIO, MAX_PANEL_RATIO, DEFAULT_PANEL_RATIO);
        self.ui.set_panel_ratio(r);
        self.st.borrow_mut().settings.panel_ratio = r;
        self.settings_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::Panel;

    #[test]
    fn panel_codes_roundtrip_and_unknown() {
        for p in Panel::ALL {
            assert_eq!(Panel::from_code(p as i32), Some(p));
        }
        for bad in [0, -1, 5, i32::MAX, i32::MIN] {
            assert_eq!(Panel::from_code(bad), None);
        }
    }
}
