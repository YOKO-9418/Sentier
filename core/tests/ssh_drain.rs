//! 7.1.5 (audit, C-1) : mémoire rendue quand un canal plein de données non lues est
//! lâché. Fichier à part : la mesure porte sur tout le processus.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use sshclient_core::ports::RenameReplacer;
use sshclient_core::ssh::connect;
use sshclient_core::testutil::TempDir;

/// Mémoire résidente (`VmRSS`), en Kio.
fn rss_kib() -> usize {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = s.lines().find(|l| l.starts_with("VmRSS:")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v715_dropped_channel_gives_its_unread_data_back() {
    let d = TempDir::new("ssh-drain");
    let (key, public) = write_key(d.path(), "id", None);
    let srv = TestServer::start(ServerOpts { authorized: vec![public], ..Default::default() }).await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key];
    let line = format!("[127.0.0.1]:{} {}\n", srv.port, srv.host_public().to_openssh().unwrap());
    std::fs::write(&t.known_hosts, line).unwrap();
    let (tx, _) = auto_user(Answers::default());
    let c = connect(t, tx, Arc::new(RenameReplacer)).await.unwrap();
    let mut start = 0;
    for i in 0..44 {
        let sh = c.open_shell(80, 24).await.unwrap();
        sh.writer.send(b"flood").await.unwrap();
        // La fenêtre (2 Mio) se remplit ; personne ne lit.
        tokio::time::sleep(Duration::from_millis(150)).await;
        sh.writer.close().await;
        drop(sh);
        if i == 3 {
            start = rss_kib(); // après la mise en régime de l'allocateur
        }
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let grown = rss_kib().saturating_sub(start);
    // Sans vidage : plus de 1 Mio par canal (40 canaux).
    assert!(grown < 20 * 1024, "{grown} Kio gardés après 40 canaux lâchés");
    assert!(!c.is_closed());
}
