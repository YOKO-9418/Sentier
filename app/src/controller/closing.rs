//! 7.1.1 — vidage APRÈS la fermeture animée « Miroir ». La copie qui se ferme
//! (100 ms, inerte) affiche les mêmes modèles que l'élément ouvert : les vider
//! à la fermeture la montrait VIDE pendant l'animation (clignotement, retour de
//! test du 2026-12-13). Les listes et champs NON secrets (panneaux, palette,
//! listes des Réglages) sont donc vidés JUSTE APRÈS l'animation (minuteur
//! monocoup de 120 ms, un seul, relancé à chaque fermeture), sauf si l'élément
//! a été rouvert entre-temps (vidé alors avant d'être rempli,
//! `tidy_before_open`). Sans animation, ou pendant un
//! verrouillage : vidage IMMÉDIAT ; le verrouillage vide aussi tout ce qui
//! attendait (`tidy_flush`). Secrets (phrase de passe, identifiants SOCKS) :
//! toujours effacés sur-le-champ, jamais différés.

use std::time::Duration;

use slint::{ComponentHandle, TimerMode};

use super::{with_app, App};

/// Après la fermeture « Miroir » (100 ms) : la copie a disparu.
const TIDY_DELAY: Duration = Duration::from_millis(120);

/// Contenus vidés après la fermeture animée (un bit chacun).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tidy {
    /// Modèles des quatre panneaux latéraux (sauf celui ouvert).
    Panels = 1,
    /// Requête et lignes de la palette.
    Palette = 2,
    /// Listes et bilan de sécurité des Réglages.
    Prefs = 4,
}

impl Tidy {
    const ALL: [Tidy; 3] = [Tidy::Panels, Tidy::Palette, Tidy::Prefs];

    fn bit(self) -> u8 {
        self as u8
    }
}

impl App {
    /// À la fermeture : vide maintenant, ou à la fin de l'animation si une copie
    /// animée est affichée (animations actives, interface déverrouillée).
    pub(crate) fn tidy_later(&self, t: Tidy) {
        let deferred = {
            let st = self.st.borrow();
            st.unlocked && !st.locked_now
        } && self.ui.get_unlocked()
            && self.ui.global::<crate::ui::Theme>().get_animations();
        if deferred {
            let mut st = self.st.borrow_mut();
            st.tidy |= t.bit();
            st.tidy_timer.start(TimerMode::SingleShot, TIDY_DELAY, || with_app(|a| a.closings_done()));
        } else {
            self.tidy_now(t);
        }
    }

    /// Fin des fermetures animées : vide ce qui attendait, sauf un élément
    /// rouvert entre-temps (son contenu est neuf).
    pub fn closings_done(&self) {
        let bits = std::mem::take(&mut self.st.borrow_mut().tidy);
        for t in Tidy::ALL {
            if bits & t.bit() != 0 && !self.tidy_reopened(t) {
                self.tidy_now(t);
            }
        }
    }

    /// Réouverture pendant la fermeture animée : le vidage en attente de cet
    /// élément est fait TOUT DE SUITE, avant de le remplir (état neuf, jamais un
    /// ancien contenu, p. ex. un bilan de sécurité périmé : CI rouge du 2026-12-14).
    pub(crate) fn tidy_before_open(&self, t: Tidy) {
        let pending = {
            let mut st = self.st.borrow_mut();
            let was = st.tidy & t.bit() != 0;
            st.tidy &= !t.bit();
            was
        };
        if pending {
            self.tidy_now(t);
        }
    }

    /// Verrouillage : tout ce qui attendait est vidé sur-le-champ.
    pub(crate) fn tidy_flush(&self) {
        let bits = {
            let mut st = self.st.borrow_mut();
            st.tidy_timer.stop();
            std::mem::take(&mut st.tidy)
        };
        for t in Tidy::ALL {
            if bits & t.bit() != 0 {
                self.tidy_now(t);
            }
        }
    }

    /// Vidages en attente (tests).
    #[must_use]
    pub fn tidy_pending(&self) -> u8 {
        self.st.borrow().tidy
    }

    fn tidy_reopened(&self, t: Tidy) -> bool {
        match t {
            // Les panneaux fermés sont vidés même si un autre est ouvert.
            Tidy::Panels => false,
            Tidy::Palette => self.ui.get_palette_visible(),
            Tidy::Prefs => self.ui.get_prefs_visible(),
        }
    }

    fn tidy_now(&self, t: Tidy) {
        match t {
            Tidy::Panels => self.panel_clear_models_except(self.current_panel()),
            Tidy::Palette => self.palette_clear(),
            Tidy::Prefs => {
                self.security_clear();
                self.appearance_close();
                self.shortcuts_page_leave();
            }
        }
    }
}
