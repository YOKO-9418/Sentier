//! 7.1.3 : Réglages > Sécurité > « Connexion SSH » : noms négociés de la
//! session de l'onglet actif (vraie connexion au serveur de test de `core`,
//! post-quantique), instantané à l'ouverture de l'onglet, vidé en le quittant,
//! à la fermeture et au verrouillage ; clic sur l'indicateur de la barre d'état
//! = cet onglet. Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::sync::Arc;

use harness::Harness;
use sshclient_app::controller::conns::ConnEntry;
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::prefs_tabs::{TAB_SECURITY, TAB_SSH_CONNECTION};
use sshclient_core::ports::RenameReplacer;
use sshclient_core::testutil::TempDir;

fn shown(h: &Harness) -> bool {
    h.ui.get_prefs_conn_has()
}

fn empty(h: &Harness) -> bool {
    !h.ui.get_prefs_conn_has()
        && h.ui.get_prefs_conn_kex().is_empty()
        && h.ui.get_prefs_conn_cipher().is_empty()
        && h.ui.get_prefs_conn_alias().is_empty()
        && h.ui.get_prefs_conn_host_key().is_empty()
}

#[test]
fn v713_ssh_connection_tab() {
    let h = Harness::new("v713-conn");

    // 1. Aucune session : message, aucun nom.
    h.ui.set_prefs_tab(TAB_SSH_CONNECTION);
    h.app.prefs_open();
    assert!(h.wait_for(2000, || h.ui.get_prefs_visible()));
    h.pump(60);
    assert!(empty(&h), "aucune session : rien affiché");
    h.app.prefs_cancel();
    assert!(h.wait_for(2000, || !h.ui.get_prefs_visible()));

    // 2. Vraie connexion (serveur de test, échange post-quantique), onglet actif dessus.
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let d = TempDir::new("v713-conn-srv");
    let (key, public) = common::write_key(d.path(), "id_ed25519", None);
    let srv = rt.block_on(common::TestServer::start(common::ServerOpts {
        authorized: vec![public],
        ..Default::default()
    }));
    let mut t = common::target(srv.port, d.path());
    t.identity_files = vec![key];
    // `auto_user` lance sa tâche sur le runtime courant : contexte du runtime du test, limité à cet appel.
    let (tx, _ev) = {
        let _rt = rt.enter();
        common::auto_user(common::Answers { accept_host: true, ..Default::default() })
    };
    let conn = Arc::new(rt.block_on(sshclient_core::ssh::connect(t, tx, Arc::new(RenameReplacer))).unwrap());
    let conn_id = 920_001;
    h.app.st.borrow_mut().conns.push(ConnEntry {
        id: conn_id,
        alias: "demo\u{1b}[31m\u{202E}".into(),
        conn: Some(Arc::clone(&conn)),
        connecting: false,
        disconnected: None,
        tasks: Vec::new(),
        on_ready: Vec::new(),
    });
    let _tab = h.app.create_tab(conn_id, "demo", NewTab::Terminal, 0);
    h.app.refresh_tabs();
    h.pump(60);

    // 3. Clic sur l'indicateur « Post-quantique » : Réglages ouverts sur « Connexion SSH ».
    assert_eq!(h.ui.get_status_kex(), sshclient_app::i18n::statusbar::kex(true).0);
    assert!(h.ui.get_status_kex_pq());
    h.ui.set_prefs_tab(TAB_SECURITY);
    h.app.status_segment("kex", 0.0, 0.0);
    assert!(h.wait_for(2000, || h.ui.get_prefs_visible()));
    assert_eq!(h.ui.get_prefs_tab(), TAB_SSH_CONNECTION);
    assert!(h.wait_for(2000, || shown(&h)), "noms relevés à l'ouverture de l'onglet");
    assert_eq!(h.ui.get_prefs_conn_kex(), "mlkem768x25519-sha256");
    assert_eq!(h.ui.get_prefs_conn_host_key(), "ssh-ed25519");
    assert!(!h.ui.get_prefs_conn_cipher().is_empty());
    assert!(h.ui.get_prefs_conn_pq());
    // Alias nettoyé (aucun contrôle ni caractère de mise en forme affiché).
    let alias = h.ui.get_prefs_conn_alias();
    assert!(alias.starts_with("demo") && !alias.contains('\u{1b}') && !alias.contains('\u{202E}'), "{alias}");

    // 4. Onglet quitté : vidé ; rouvert : relu.
    h.ui.set_prefs_tab(TAB_SECURITY);
    assert!(h.wait_for(2000, || empty(&h)), "vidé en quittant l'onglet");
    h.ui.set_prefs_tab(TAB_SSH_CONNECTION);
    assert!(h.wait_for(2000, || shown(&h)), "relu à la réouverture");

    // 5. Verrouillage : vidé sur-le-champ, jamais relu verrouillé.
    h.app.lock_now();
    h.pump(60);
    assert!(empty(&h), "vidé au verrouillage");
    h.app.ssh_conn_open();
    assert!(empty(&h), "verrouillé : rien relu");
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()));

    // 6. Réglages fermés : vidé (après la fermeture animée).
    if !h.ui.get_prefs_visible() {
        h.app.prefs_open();
        assert!(h.wait_for(2000, || h.ui.get_prefs_visible()));
    }
    assert!(h.wait_for(2000, || shown(&h)));
    h.app.prefs_cancel();
    assert!(h.wait_for(5000, || empty(&h)), "vidé à la fermeture");

    // 7. Connexion perdue : plus de noms (connexion vivante seulement).
    h.app.st.borrow_mut().conns.iter_mut().for_each(|c| c.disconnected = Some("x".into()));
    h.app.prefs_open();
    assert!(h.wait_for(2000, || h.ui.get_prefs_visible()));
    h.pump(60);
    assert!(empty(&h), "connexion perdue : rien affiché");
    h.app.prefs_cancel();
    rt.block_on(conn.disconnect());
}
