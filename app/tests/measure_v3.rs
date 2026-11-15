//! Mesures de la V3 (banc manuel, ignoré par défaut) :
//! `cargo test --release -p sshclient --test measure_v3 -- --ignored --nocapture`
//!
//! Serveur SSH/SFTP de test DANS le processus : les valeurs absolues incluent
//! le serveur ; on lit surtout les écarts avant/après (stabilité, pics).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use sshclient_core::ports::RenameReplacer;
use sshclient_core::sftp::{JobState, TransferItem, TransferOptions, TransferQueue};
use sshclient_core::ssh::connect;
use sshclient_core::testutil::TempDir;
use sshclient_core::tunnel::{start, TunnelKind, TunnelSpec};
use sshclient_platform::process::{cpu_time_us, memory};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn mib(b: u64) -> f64 {
    b as f64 / 1024.0 / 1024.0
}

fn private() -> f64 {
    mib(memory().unwrap().private)
}

#[test]
#[ignore = "banc de mesure manuel"]
fn measure_v3() {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.block_on(async {
        let d = TempDir::new("measure-v3");
        let root = d.path().join("srv");
        std::fs::create_dir_all(root.join("lot")).unwrap();
        let mut denied = Vec::new();
        for i in 0..5000 {
            std::fs::write(root.join("lot").join(format!("f{i:04}")), b"x").unwrap();
            if i % 10 == 3 {
                denied.push(format!("/lot/f{i:04}"));
            }
        }
        let hooks = sftp_server::Hooks::default();
        hooks.set_denied(&denied.iter().map(String::as_str).collect::<Vec<_>>());
        let (key, public) = write_key(d.path(), "id_ed25519", None);
        let srv = TestServer::start(ServerOpts {
            authorized: vec![public],
            sftp_root: Some(root.clone()),
            sftp_hooks: hooks.clone(),
            ..Default::default()
        })
        .await;
        let mut t = target(srv.port, d.path());
        t.identity_files = vec![key];
        // Serveur externe (processus séparé : `test_server`) : MESURE_PORT + MESURE_DIR ;
        // seuls les scénarios réseau (tunnels) sont alors mesurés, client seul.
        let external = std::env::var("MESURE_PORT").ok().and_then(|p| p.parse::<u16>().ok());
        if let Some(port) = external {
            let ssh = std::path::PathBuf::from(std::env::var("MESURE_DIR").unwrap()).join(".ssh");
            t = target(port, &ssh);
            t.identity_files = vec![ssh.join("id_ed25519")];
            t.known_hosts = ssh.join("known_hosts");
        }
        let c = Arc::new(
            connect(t, auto_user(Answers { accept_host: true, ..Default::default() }).0, Arc::new(RenameReplacer))
                .await
                .unwrap(),
        );

        // 1) Tunnel SOCKS authentifié, au repos 30 s.
        let echo = {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = l.local_addr().unwrap().port();
            tokio::spawn(async move {
                while let Ok((mut s, _)) = l.accept().await {
                    tokio::spawn(async move {
                        let (mut r, mut w) = s.split();
                        let _ = tokio::io::copy(&mut r, &mut w).await;
                    });
                }
            });
            port
        };
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let spec = TunnelSpec {
            id: 1,
            nom: "s".into(),
            session: "s".into(),
            kind: TunnelKind::Socks,
            port_local: port,
            auth: true,
            ..TunnelSpec::default()
        };
        let tun = start(Arc::clone(&c), &spec).await.unwrap();
        let creds = Arc::clone(tun.credentials.as_ref().unwrap());
        tokio::time::sleep(Duration::from_secs(2)).await;
        let (m0, c0, t0) = (private(), cpu_time_us().unwrap(), Instant::now());
        tokio::time::sleep(Duration::from_secs(30)).await;
        let (m1, c1) = (private(), cpu_time_us().unwrap());
        println!(
            "SOCKS_REPOS 30 s : CPU {:.3} % ; privée {m0:.1} -> {m1:.1} Mio",
            (c1 - c0) as f64 / t0.elapsed().as_micros() as f64 * 100.0
        );

        // 2) 1 000 connexions SOCKS authentifiées ouvertes/fermées (2 séries).
        let mut req = vec![5u8, 1, 2, 1, creds.user().len() as u8];
        req.extend_from_slice(creds.user().as_bytes());
        req.push(creds.pass().len() as u8);
        req.extend_from_slice(creds.pass().as_bytes());
        let p = echo.to_be_bytes();
        req.extend_from_slice(&[5, 1, 0, 1, 127, 0, 0, 1, p[0], p[1]]);
        for serie in 1..=2 {
            let (m0, t0) = (private(), Instant::now());
            for i in 0..1000u32 {
                let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                s.write_all(&req).await.unwrap();
                let mut rep = [0u8; 14];
                s.read_exact(&mut rep).await.unwrap();
                assert_eq!(&rep[..4], &[5, 2, 1, 0]);
                s.write_all(&i.to_le_bytes()).await.unwrap();
                let mut b = [0u8; 4];
                s.read_exact(&mut b).await.unwrap();
            }
            tokio::time::sleep(Duration::from_secs(6)).await;
            println!(
                "SOCKS_1000 série {serie} : {:.1} s ; privée {m0:.1} -> {:.1} Mio",
                t0.elapsed().as_secs_f64(),
                private()
            );
        }
        tun.stop();
        drop(tun);
        drop(creds);
        // Témoin : tunnel Local, mêmes 1 000 connexions (serveur dans le processus).
        let lport = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let lspec = TunnelSpec {
            id: 2,
            nom: "l".into(),
            session: "s".into(),
            kind: TunnelKind::Local,
            port_local: lport,
            cible: "127.0.0.1".into(),
            port_cible: echo,
            ..TunnelSpec::default()
        };
        let ltun = start(Arc::clone(&c), &lspec).await.unwrap();
        for serie in 1..=2 {
            let m0 = private();
            for i in 0..1000u32 {
                let mut s = TcpStream::connect(("127.0.0.1", lport)).await.unwrap();
                s.write_all(&i.to_le_bytes()).await.unwrap();
                let mut b = [0u8; 4];
                s.read_exact(&mut b).await.unwrap();
            }
            tokio::time::sleep(Duration::from_secs(6)).await;
            println!("LOCAL_1000 (témoin) série {serie} : privée {m0:.1} -> {:.1} Mio", private());
        }
        ltun.stop();
        drop(ltun);
        if external.is_some() {
            c.disconnect().await;
            return;
        }

        // 3) Job de dossier de 5 000 fichiers dont 500 refusés.
        let local = d.path().join("local");
        std::fs::create_dir_all(&local).unwrap();
        let q = TransferQueue::new(c.open_sftp().await.unwrap(), None, TransferOptions::default());
        let (m0, t0) = (private(), Instant::now());
        let id = q.push(TransferItem::Download { remote: "/lot".into(), local_dir: local.clone(), name: None }).unwrap();
        let mut rx = q.subscribe();
        let mut peak = m0;
        let j = loop {
            let s = rx.borrow_and_update().clone();
            peak = peak.max(private());
            if let Some(j) = s.job(id).filter(|j| j.state.is_finished()) {
                break j.clone();
            }
            rx.changed().await.unwrap();
        };
        assert_eq!(j.state, JobState::Done);
        let m1 = private();
        q.clear_finished();
        drop(j.clone());
        tokio::time::sleep(Duration::from_secs(2)).await;
        println!(
            "JOB_5000 : {:.1} s ; {} échecs ({} listés) ; privée {m0:.1} -> pic {peak:.1} -> fin {m1:.1} -> après retrait {:.1} Mio",
            t0.elapsed().as_secs_f64(),
            j.failed,
            j.failures.len(),
            private()
        );
        drop(j);
        drop(q);

        // 4) Dépôt de 10 000 éléments (regroupement + validation).
        let dropdir = d.path().join("depot");
        std::fs::create_dir_all(&dropdir).unwrap();
        let paths: Vec<std::path::PathBuf> = (0..10_000)
            .map(|i| {
                let p = dropdir.join(format!("d{i:05}.txt"));
                std::fs::write(&p, b"d").unwrap();
                p
            })
            .collect();
        let (m0, t0) = (private(), Instant::now());
        let mut col = sshclient_core::dropfiles::DropCollector::default();
        let arms: usize = paths.into_iter().map(|p| usize::from(col.push(p))).sum();
        let (got, over) = col.take();
        let plan = tokio::task::spawn_blocking(move || sshclient_core::dropfiles::validate(&got)).await.unwrap();
        println!(
            "DEPOT_10000 : {:.0} ms ; {} acceptés, {} refusés, dépassement {over}, minuteurs armés {arms} ; privée {m0:.1} -> {:.1} Mio",
            t0.elapsed().as_secs_f64() * 1000.0,
            plan.accepted.len(),
            plan.refused_count,
            private()
        );
        drop(plan);
        println!("DEPOT_10000 après libération : privée {:.1} Mio", private());

        // 5) Argon2id par défaut (64 Mio, 8 itérations).
        let pw = sshclient_core::secret::SecretString::from_str_copy("mot-de-passe-de-mesure");
        let (m0, t0) = (memory().unwrap(), Instant::now());
        sshclient_core::backup::derive(&pw, &[3u8; 16], sshclient_core::backup::KdfParams::default()).unwrap();
        let dt = t0.elapsed();
        let m1 = memory().unwrap();
        println!(
            "ARGON2 : {:.0} ms ; privée {:.1} -> {:.1} Mio ; pic du processus {:.1} Mio",
            dt.as_secs_f64() * 1000.0,
            mib(m0.private),
            mib(m1.private),
            mib(m1.peak_private)
        );
        c.disconnect().await;
        drop(srv);
    });
}
