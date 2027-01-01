//! 7.1.5 : tâche réseau de la console. Une saisie que le programme distant ne lit pas
//! ne fige pas l'affichage. Serveur de test en boucle locale.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{auto_user, target, Answers, ServerOpts, TestServer};
use sshclient_app::term::emu::{Emulator, GridSize};
use sshclient_app::term::session::{spawn, TermCmd};
use sshclient_app::term::view::{FrameCallback, TermShared};
use sshclient_core::ports::RenameReplacer;
use sshclient_core::ssh::connect;
use sshclient_core::testutil::TempDir;

/// Attend jusqu'à 10 s que `f` soit vrai.
async fn wait(f: impl Fn() -> bool) -> bool {
    for _ in 0..200 {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v715_unread_input_never_freezes_the_display() {
    let dir = TempDir::new("term-session");
    let opts = ServerOpts { none_auth: true, unread: true, window: 4096, ..Default::default() };
    let srv = TestServer::start(opts).await;
    let (ask, _) = auto_user(Answers { accept_host: true, ..Default::default() });
    let conn = connect(target(srv.port, dir.path()), ask, Arc::new(RenameReplacer)).await.unwrap();
    let shell = conn.open_shell(80, 24).await.unwrap();

    let shared = TermShared::new(Emulator::with_defaults(GridSize { cols: 80, rows: 24 }));
    let images = Arc::new(Mutex::new(0u32));
    let (sh, n) = (Arc::clone(&shared), Arc::clone(&images));
    // Chaque lot affiché compte ; l'image suivante peut être demandée aussitôt.
    let on_frame: FrameCallback = Arc::new(move || {
        *n.lock().unwrap() += 1;
        sh.frame_due();
    });
    let rt = tokio::runtime::Handle::current();
    let (tx, task) = spawn(&rt, shell, Arc::clone(&shared), on_frame, Arc::new(|_| {}));
    let shown = || *images.lock().unwrap();
    assert!(wait(|| shown() > 3).await, "le serveur affiche");

    // Bien plus que la fenêtre du serveur, qui ne lit rien : l'écriture attend.
    tx.send(TermCmd::Input(vec![b'x'; 64 * 1024])).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = shown();
    assert!(wait(|| shown() > before + 5).await, "affichage figé par une saisie non lue");

    // Fermer l'onglet termine la tâche, saisie en attente ou non.
    tx.send(TermCmd::Close).await.unwrap();
    assert!(tokio::time::timeout(Duration::from_secs(8), task).await.is_ok(), "tâche jamais finie");
}
