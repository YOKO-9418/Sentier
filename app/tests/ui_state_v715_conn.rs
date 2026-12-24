//! 7.1.5 étape 1 : choix de la connexion d'une nouvelle vue, figé (état du
//! contrôleur seul, aucun serveur). La réouverture ailleurs, les connexions
//! pleines et la vue en attente avec un VRAI serveur sont figées par
//! `ui_state_v714_add.rs` (inchangé). Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use sshclient_app::controller::conns::{ConnEntry, OnReady};
use sshclient_app::controller::tabs::NewTab;

fn entry(id: u64, alias: &str, connecting: bool, disconnected: bool, one_shot: bool) -> ConnEntry {
    let on_ready: Vec<OnReady> = if one_shot { vec![Box::new(|_, _| {})] } else { Vec::new() };
    ConnEntry {
        id,
        alias: alias.into(),
        conn: None,
        connecting,
        disconnected: disconnected.then(|| "x".into()),
        tasks: Vec::new(),
        on_ready,
    }
}

/// Connexion choisie pour une nouvelle vue de « demo » : `Some(id)` d'une entrée
/// existante, `None` : une nouvelle connexion a été créée.
fn chosen(h: &Harness, conns: Vec<ConnEntry>, full: &[u64], force_new: bool) -> Option<u64> {
    let known: Vec<u64> = conns.iter().map(|c| c.id).collect();
    {
        let mut st = h.app.st.borrow_mut();
        st.conns = conns;
        st.full_conns = full.iter().copied().collect();
    }
    h.app.open_session("demo", NewTab::Terminal, force_new, 0);
    let tab = h.app.active_tab(0).unwrap();
    let (conn, banner, info) = {
        let st = h.app.st.borrow();
        let t = st.tabs.iter().find(|t| t.id == tab).unwrap();
        (t.conn_id, t.banner.clone(), t.banner_info)
    };
    assert_eq!(banner, sshclient_app::i18n::conns::tab_connecting());
    assert!(info, "bandeau d'information, sans « Reconnecter »");
    // Aucune tentative réelle ne va jusqu'au bout : tout est retiré avant.
    h.app.remove_tab(tab);
    h.app.st.borrow_mut().conns.clear();
    known.contains(&conn).then_some(conn)
}

#[test]
fn v715_which_connection_gets_a_new_view() {
    let h = Harness::new("v715-conn");
    let c = |id, connecting, disconnected, one_shot| entry(id, "demo", connecting, disconnected, one_shot);
    // En cours d'établissement pour des vues : la vue l'attend.
    assert_eq!(chosen(&h, vec![c(71, true, false, false)], &[], false), Some(71));
    // La première qui convient, dans l'ordre d'ouverture.
    let two = || vec![c(71, true, false, false), c(72, true, false, false)];
    assert_eq!(chosen(&h, two(), &[], false), Some(71));
    assert_eq!(chosen(&h, two(), &[71], false), Some(72), "connexion pleine écartée");
    assert_eq!(chosen(&h, two(), &[71, 72], false), None, "toutes pleines : nouvelle connexion");
    assert_eq!(chosen(&h, two(), &[], true), None, "« Nouvelle connexion » demandée");
    // Jamais : action à usage unique, connexion perdue ou finie, autre session.
    assert_eq!(chosen(&h, vec![c(71, true, false, true)], &[], false), None, "usage unique");
    assert_eq!(chosen(&h, vec![c(71, true, true, false)], &[], false), None, "perdue");
    assert_eq!(chosen(&h, vec![c(71, false, false, false)], &[], false), None, "ni vive ni en cours");
    assert_eq!(chosen(&h, vec![entry(71, "autre", true, false, false)], &[], false), None);
    assert_eq!(chosen(&h, vec![], &[], false), None);
    // Rien ne reste derrière.
    assert!(h.app.st.borrow().tabs.is_empty());
}
