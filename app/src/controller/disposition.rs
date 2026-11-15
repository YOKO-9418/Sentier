//! V4 H — disposition des groupes mémorisée par session (`meta.json` :
//! `disposition`, `ratio`).
//!
//! - Application : à la PREMIÈRE connexion interactive d'une session (aucune
//!   autre connexion vivante pour cet alias), si une disposition côte à côte ou
//!   superposée est mémorisée et que la fenêtre n'a qu'un groupe : l'autre vue
//!   de la connexion s'ouvre dans le groupe B (comme Ctrl+Maj+D), avec le sens
//!   et le partage mémorisés. Jamais de bouleversement d'une disposition déjà
//!   partagée.
//! - Mise à jour : quand l'utilisateur change « côte à côte », la disposition ou
//!   le partage, pour la session de l'onglet actif.
//! - Écriture groupée par le minuteur monocoup EXISTANT des réglages
//!   (`settings_changed`) : aucun nouveau minuteur.

use std::rc::Rc;

use sshclient_core::limits::{bounded_ratio, DEFAULT_SPLIT_RATIO, MAX_SPLIT_RATIO, MIN_SPLIT_RATIO};
use sshclient_core::meta::{Disposition, SessionMeta};

use super::App;

/// Décision PURE : faut-il appliquer la disposition mémorisée, et laquelle ?
/// `(code de disposition, ratio)` ; `None` : rien à faire.
#[must_use]
pub fn plan(m: &SessionMeta, current_layout: i32, first_connection: bool) -> Option<(i32, f32)> {
    if !first_connection || current_layout != 0 {
        return None;
    }
    match m.disposition? {
        Disposition::Un => None,
        d => Some((
            d.code(),
            bounded_ratio(
                m.ratio.unwrap_or(DEFAULT_SPLIT_RATIO),
                MIN_SPLIT_RATIO,
                MAX_SPLIT_RATIO,
                DEFAULT_SPLIT_RATIO,
            ),
        )),
    }
}

impl App {
    /// Alias de l'onglet actif du groupe actif.
    fn active_alias(&self) -> Option<String> {
        let st = self.st.borrow();
        let g = st.groups.get(st.active_group)?;
        let id = g.active?;
        st.tabs.iter().find(|t| t.id == id).map(|t| t.alias.clone())
    }

    /// L'utilisateur a changé la disposition ou le partage : mémorisé pour la
    /// session de l'onglet actif (écrit avec les réglages, dans les 2 s).
    pub fn layout_remember(self: &Rc<Self>) {
        if !self.ui.get_unlocked() {
            return;
        }
        let Some(alias) = self.active_alias() else { return };
        let d = Disposition::from_code(self.ui.get_layout());
        let r = self.ui.get_ratio();
        let changed = {
            let Ok(mut m) = self.ctx.meta.lock() else { return };
            let before = m.get(&alias);
            m.set_layout(&alias, d, Some(r)).is_ok() && m.get(&alias) != before
        };
        if changed {
            self.st.borrow_mut().meta_dirty = true;
            self.settings_changed();
        }
    }

    /// Menu de la session : « Réinitialiser la disposition » (entrée effacée).
    pub fn layout_reset(self: &Rc<Self>, alias: &str) {
        let changed = {
            let Ok(mut m) = self.ctx.meta.lock() else { return };
            let before = m.get(alias);
            m.set_layout(alias, None, None).is_ok() && m.get(alias) != before
        };
        if changed {
            self.st.borrow_mut().meta_dirty = true;
            self.settings_changed();
        }
        self.status(format!("Disposition de « {alias} » réinitialisée."), false);
    }

    /// Connexion interactive établie : application de la disposition mémorisée.
    pub fn layout_apply_on_connect(self: &Rc<Self>, alias: &str, conn_id: u64) {
        // V4 J (revue) : jamais pendant le verrouillage (aucune vue ouverte sans geste).
        if !self.can_run_background() {
            return;
        }
        let first =
            !self.st.borrow().conns.iter().any(|c| c.alias == alias && c.id != conn_id && c.is_live());
        let m = self.ctx.meta.lock().map(|m| m.get(alias)).unwrap_or_default();
        let Some((layout, ratio)) = plan(&m, self.ui.get_layout(), first) else { return };
        // L'onglet actif doit être celui de cette session (sinon : rien).
        if self.active_alias().as_deref() != Some(alias) {
            return;
        }
        self.ui.set_ratio(ratio);
        self.side_by_side();
        if self.ui.get_layout() != 0 {
            self.ui.set_layout(layout);
        }
        self.refresh_tabs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(d: Option<Disposition>, r: Option<f32>) -> SessionMeta {
        SessionMeta { disposition: d, ratio: r, ..SessionMeta::default() }
    }

    #[test]
    fn plan_rules() {
        let cote = m(Some(Disposition::Cote), Some(0.3));
        assert_eq!(plan(&cote, 0, true), Some((1, 0.3)));
        let sup = m(Some(Disposition::Superpose), None);
        assert_eq!(plan(&sup, 0, true), Some((2, 0.5)));
        // Pas la première connexion, déjà partagé, rien mémorisé, « un » : rien.
        assert_eq!(plan(&cote, 0, false), None);
        assert_eq!(plan(&cote, 1, true), None);
        assert_eq!(plan(&m(None, Some(0.3)), 0, true), None);
        assert_eq!(plan(&m(Some(Disposition::Un), Some(0.3)), 0, true), None);
        // Ratio hostile (contourné en mémoire) : borné.
        assert_eq!(plan(&m(Some(Disposition::Cote), Some(f32::NAN)), 0, true), Some((1, 0.5)));
        assert_eq!(plan(&m(Some(Disposition::Cote), Some(9.0)), 0, true), Some((1, 0.85)));
    }
}
