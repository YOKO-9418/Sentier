//! 7.1.5 : tâche réseau de la console. Une saisie que le programme distant ne lit pas
//! ne fige pas l'affichage. Serveur de test en boucle locale.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{auto_user, target, Answers, ServerOpts, TestServer};
use sshclient_app::term::emu::{Emulator, GridSize};
use sshclient_app::term::session::{spawn, TermCmd, TermEvent};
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

/// 7.1.5 (audit S-8) : 3000 titres d'affilée : quelques-uns vers l'interface, le dernier compris.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v715_title_burst_is_paced_and_ends_right() {
    let dir = TempDir::new("term-titles");
    let srv = TestServer::start(ServerOpts { none_auth: true, ..Default::default() }).await;
    let (ask, _) = auto_user(Answers { accept_host: true, ..Default::default() });
    let conn = connect(target(srv.port, dir.path()), ask, Arc::new(RenameReplacer)).await.unwrap();
    let shell = conn.open_shell(80, 24).await.unwrap();
    let shared = TermShared::new(Emulator::with_defaults(GridSize { cols: 80, rows: 24 }));
    let titles = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&titles);
    let events = Arc::new(move |e| {
        if let TermEvent::Title(Some(t)) = e {
            seen.lock().unwrap().push(t);
        }
    });
    let t0 = std::time::Instant::now();
    let (tx, _task) = spawn(&tokio::runtime::Handle::current(), shell, shared, Arc::new(|| {}), events);
    tx.send(TermCmd::Input(b"titres".to_vec())).await.unwrap();
    assert!(wait(|| titles.lock().unwrap().last().is_some_and(|t| t == "t2999")).await, "dernier titre");
    let (n, max) = (titles.lock().unwrap().len(), t0.elapsed().as_millis() / 100 + 2);
    assert!(n as u128 <= max, "{n} titres en {:?}", t0.elapsed());
}

/// 7.1.5 (relecture R1-E) : shell fermé juste après un changement de titre : le dernier
/// titre arrive, avant la fin.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v715_last_title_comes_before_the_end() {
    let dir = TempDir::new("term-last-title");
    let srv = TestServer::start(ServerOpts { none_auth: true, ..Default::default() }).await;
    let (ask, _) = auto_user(Answers { accept_host: true, ..Default::default() });
    let conn = connect(target(srv.port, dir.path()), ask, Arc::new(RenameReplacer)).await.unwrap();
    let shell = conn.open_shell(80, 24).await.unwrap();
    let shared = TermShared::new(Emulator::with_defaults(GridSize { cols: 80, rows: 24 }));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    let events = Arc::new(move |e| log.lock().unwrap().push(e));
    let (tx, _task) = spawn(&tokio::runtime::Handle::current(), shell, shared, Arc::new(|| {}), events);
    tx.send(TermCmd::Input(b"titres puis fin".to_vec())).await.unwrap();
    assert!(wait(|| matches!(seen.lock().unwrap().last(), Some(TermEvent::Closed(_)))).await, "fin");
    let seen = seen.lock().unwrap();
    assert_eq!(seen[seen.len() - 2], TermEvent::Title(Some("t4".into())), "{seen:?}");
}
