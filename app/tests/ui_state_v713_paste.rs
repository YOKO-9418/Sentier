//! 7.1.3 : Ctrl+V dans une console. Avant : Ctrl+V seul envoyait ^V (0x16) au
//! distant ; tapé avant un collage, il neutralisait le collage encadré de bash
//! (lignes collées exécutées). Banc réel : console sans connexion, canal
//! d'envoi observé ; seuls les octets réellement transmis sont vérifiés.
//! Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::term::session::TermCmd;
use tokio::sync::mpsc;

/// Octets transmis depuis le dernier appel.
fn sent(rx: &mut mpsc::Receiver<TermCmd>) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    while let Ok(c) = rx.try_recv() {
        if let TermCmd::Input(b) = c {
            out.push(b);
        }
    }
    out
}

#[test]
fn v713_ctrl_v_pastes_and_never_sends_ctrl_v() {
    let h = Harness::new("v713-paste");
    let id = h.app.create_tab(910_001, "demo", NewTab::Terminal, 0);
    h.app.refresh_tabs();
    h.pump(60);
    let (tx, mut rx) = mpsc::channel(64);
    h.app.with_term(id, |t| t.tx = Some(tx.clone())).unwrap();

    // Ctrl+V (lettre ou majuscule) : consommé, JAMAIS 0x16.
    // Le collage lit le presse-papiers du poste (contenu inconnu) : un aperçu
    // éventuel est annulé ; un contenu collé est toujours nettoyé (aucun contrôle).
    for t in ["v", "V"] {
        assert!(h.app.term_key(0, t, true, false, false), "{t:?} consommé");
        h.pump(40);
        if h.ui.get_dialog_visible() {
            h.key(slint::platform::Key::Escape);
        }
        for b in sent(&mut rx) {
            assert!(!b.contains(&0x16), "Ctrl+V ({t:?}) n'envoie jamais ^V : {b:?}");
        }
    }
    // Audit Ra-1 : Ctrl DROIT seul (U+0016 pour Slint, ctrl = vrai) : ni collage
    // (aucun aperçu) ni octet envoyé.
    assert!(
        !h.app.term_key(0, "\u{16}", true, false, false),
        "Ctrl droit seul : non consommé (avant : collage)"
    );
    h.pump(40);
    assert!(!h.ui.get_dialog_visible(), "Ctrl droit seul : aucun collage");
    assert!(sent(&mut rx).is_empty(), "Ctrl droit seul : rien envoyé");

    // Les autres Ctrl+lettre partent toujours au distant (inchangé).
    // (7.1.5 : sauf Ctrl+A, qui sélectionne tout : `ui_state_v715_shortcuts`).
    assert!(h.app.term_key(0, "b", true, false, false));
    assert_eq!(sent(&mut rx), vec![vec![0x02]]);

    // Audit Ra-3 : le drapeau d'insertion littérale ne suit que ce qui part
    // vraiment. File d'envoi d'une place : ^V transmis (réglage « au distant »),
    // puis « a » refusé (file pleine) → toujours armé ; « a » transmis → désarmé.
    let armed = |h: &Harness| h.app.with_term(id, |t| t.literal_armed).unwrap();
    let (tx1, mut rx1) = mpsc::channel(1);
    h.app.with_term(id, |t| t.tx = Some(tx1)).unwrap();
    h.app.st.borrow_mut().settings.ctrl_v_remote = true;
    assert!(h.app.term_key(0, "v", true, false, false));
    assert!(armed(&h), "^V transmis : armé");
    assert!(h.app.term_key(0, "a", false, false, false));
    assert!(armed(&h), "« a » refusé (file pleine) : toujours armé");
    assert_eq!(sent(&mut rx1), vec![vec![0x16]]);
    assert!(h.app.term_key(0, "a", false, false, false));
    assert!(!armed(&h), "« a » transmis : désarmé");
    assert_eq!(sent(&mut rx1), vec![b"a".to_vec()]);
    h.app.st.borrow_mut().settings.ctrl_v_remote = false;
    h.app.with_term(id, |t| t.tx = Some(tx)).unwrap();
    h.pump(40);

    // Réglage « Ctrl+V envoyé au distant » : ^V part, rien n'est collé.
    h.app.st.borrow_mut().settings.ctrl_v_remote = true;
    assert!(h.app.term_key(0, "v", true, false, false));
    h.pump(40);
    assert!(!h.ui.get_dialog_visible(), "aucun aperçu de collage");
    assert_eq!(sent(&mut rx), vec![vec![0x16]]);

    // Réglage dans la fenêtre Réglages (Console · Comportement) : lu, appliqué, défaut décoché.
    h.app.prefs_open();
    assert!(h.wait_for(2000, || h.ui.get_prefs_visible()));
    assert!(h.ui.get_prefs_ctrl_v_remote());
    h.ui.set_prefs_ctrl_v_remote(false);
    h.app.prefs_apply();
    assert!(!h.app.st.borrow().settings.ctrl_v_remote, "décoché : Ctrl+V colle");
    assert!(!sshclient_app::settings::Settings::default().ctrl_v_remote);
}
