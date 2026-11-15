//! Mesures de la V2 (banc manuel, ignoré par défaut) :
//! `cargo test --release -p sshclient --test measure_v2 -- --ignored --nocapture`
//!
//! Tout en boucle locale (serveur SSH de test dans le processus) : la
//! mémoire mesurée inclut donc le serveur de test et le runtime du banc.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use sshclient_core::ports::RenameReplacer;
use sshclient_core::reach::{probe_all_default, Probe};
use sshclient_core::ssh::connect;
use sshclient_core::testutil::TempDir;
use sshclient_core::tunnel::{start, TunnelKind, TunnelSpec};
use sshclient_platform::process::{cpu_time_us, memory};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

fn mib(b: u64) -> f64 {
    b as f64 / 1024.0 / 1024.0
}

#[test]
#[ignore = "banc de mesure manuel"]
fn measure_v2() {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.block_on(async {
        let d = TempDir::new("measure-v2");
        // Serveur externe (processus séparé) : MESURE_PORT + MESURE_DIR (dossier du bac à sable).
        let external = std::env::var("MESURE_PORT").ok().and_then(|p| p.parse::<u16>().ok());
        let (srv, t) = match external {
            Some(port) => {
                let ssh = std::path::PathBuf::from(std::env::var("MESURE_DIR").unwrap()).join(".ssh");
                let mut t = target(port, &ssh);
                t.identity_files = vec![ssh.join("id_ed25519")];
                t.known_hosts = ssh.join("known_hosts");
                (None, t)
            }
            None => {
                let (key, public) = write_key(d.path(), "id_ed25519", None);
                let srv =
                    TestServer::start(ServerOpts { authorized: vec![public], ..Default::default() }).await;
                let mut t = target(srv.port, d.path());
                t.identity_files = vec![key];
                (Some(srv), t)
            }
        };
        let c = Arc::new(
            connect(
                t,
                auto_user(Answers { accept_host: true, ..Default::default() }).0,
                Arc::new(RenameReplacer),
            )
            .await
            .unwrap(),
        );
        // Écho TCP local.
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let echo = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let (mut r, mut w) = s.split();
                    let _ = tokio::io::copy(&mut r, &mut w).await;
                });
            }
        });
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let spec = TunnelSpec {
            id: 1,
            nom: "m".into(),
            session: "s".into(),
            kind: TunnelKind::Local,
            port_local: port,
            cible: "127.0.0.1".into(),
            port_cible: echo,
            auth: true,
        };
        let tun = start(Arc::clone(&c), &spec).await.unwrap();

        // 0) Témoin : 3 séries de 1 000 connexions TCP brutes vers l'écho (sans SSH).
        if std::env::var("MESURE_TEMOIN").is_ok() {
            for serie in 1..=3 {
                let before = memory().unwrap();
                for i in 0..1000u32 {
                    let mut s = TcpStream::connect(("127.0.0.1", echo)).await.unwrap();
                    s.write_all(&i.to_le_bytes()).await.unwrap();
                    let mut b = [0u8; 4];
                    s.read_exact(&mut b).await.unwrap();
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
                let after = memory().unwrap();
                println!(
                    "TEMOIN_TCP serie {serie} prive {:.1} -> {:.1} Mio",
                    mib(before.private),
                    mib(after.private)
                );
            }
        }
        // 1) Tunnel actif sans trafic, 30 s.
        tokio::time::sleep(Duration::from_secs(2)).await;
        let (m0, c0) = (memory().unwrap(), cpu_time_us().unwrap());
        tokio::time::sleep(Duration::from_secs(30)).await;
        let (m1, c1) = (memory().unwrap(), cpu_time_us().unwrap());
        println!(
            "TUNNEL_REPOS cpu={:.3}% prive {:.1} -> {:.1} Mio",
            (c1 - c0) as f64 / 30_000_000.0 * 100.0,
            mib(m0.private),
            mib(m1.private)
        );

        // 2) 3 séries de 1 000 connexions ouvertes/fermées (palier ou croissance ?).
        let series: u32 = std::env::var("MESURE_SERIES").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
        for serie in 1..=series {
            let before = memory().unwrap();
            let t0 = Instant::now();
            for i in 0..1000u32 {
                let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                s.write_all(&i.to_le_bytes()).await.unwrap();
                let mut b = [0u8; 4];
                s.read_exact(&mut b).await.unwrap();
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            let after = memory().unwrap();
            println!(
                "TUNNEL_1000 serie {serie} {:.1} s prive {:.1} -> {:.1} Mio (actives {})",
                t0.elapsed().as_secs_f64(),
                mib(before.private),
                mib(after.private),
                tun.stats.active.load(std::sync::atomic::Ordering::SeqCst)
            );
        }
        drop(tun);
        // 2b) Diagnostic : 1 000 canaux direct-tcpip ouverts/fermés SANS tunnel.
        let before = memory().unwrap();
        for i in 0..1000u32 {
            let mut ch = c.direct_tcpip("127.0.0.1", echo).await.unwrap();
            ch.write_all(&i.to_le_bytes()).await.unwrap();
            let mut b = [0u8; 4];
            ch.read_exact(&mut b).await.unwrap();
            ch.shutdown().await.unwrap();
            drop(ch);
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
        let after = memory().unwrap();
        println!("DIRECT_1000 prive {:.1} -> {:.1} Mio", mib(before.private), mib(after.private));
        if let Some(s) = &srv {
            println!("EVENEMENTS_SERVEUR {}", s.events.all().len());
        }

        if std::env::var("MESURE_PASTILLES").is_ok() {
            // 3) 500 hôtes avec pastilles (boucle locale : 250 joignables, 250 fermés).
            let open = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let op = open.local_addr().unwrap().port();
            tokio::spawn(async move {
                while let Ok((s, _)) = open.accept().await {
                    drop(s);
                }
            });
            let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            let probes: Vec<Probe> = (0..500)
                .map(|i| Probe {
                    alias: format!("h{i}"),
                    addr: Some(("127.0.0.1".into(), if i % 2 == 0 { op } else { closed })),
                })
                .collect();
            let before = memory().unwrap();
            let t0 = Instant::now();
            let mut n = 0usize;
            probe_all_default(probes, CancellationToken::new(), |_, _| n += 1).await;
            let after = memory().unwrap();
            println!(
                "PASTILLES_500 n={n} {:.1} s prive {:.1} -> {:.1} Mio",
                t0.elapsed().as_secs_f64(),
                mib(before.private),
                mib(after.private)
            );
        }
        c.disconnect().await;
    });

    // 4) Argon2id (paramètres par défaut V3 : 64 Mio, 8 itérations) : pic et retour.
    let pw = sshclient_core::secret::SecretString::from_str_copy("mot-de-passe-de-mesure");
    let before = memory().unwrap();
    let t0 = Instant::now();
    sshclient_core::backup::derive(&pw, &[3u8; 16], sshclient_core::backup::KdfParams::default()).unwrap();
    let dt = t0.elapsed();
    let after = memory().unwrap();
    println!(
        "ARGON2 {:.0} ms prive {:.1} -> {:.1} Mio, pic du processus {:.1} Mio",
        dt.as_secs_f64() * 1000.0,
        mib(before.private),
        mib(after.private),
        mib(after.peak_private)
    );
}
