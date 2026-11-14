//! Tunnels Local et SOCKS (V2-F4) contre le serveur SSH de test, avec un
//! serveur d'écho TCP en boucle locale.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![allow(clippy::cast_possible_truncation)]

mod common;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use sshclient_core::ports::RenameReplacer;
use sshclient_core::ssh::{connect, Connection};
use sshclient_core::testutil::{Rng, TempDir};
use sshclient_core::tunnel::{start, TunnelKind, TunnelSpec};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn echo_server() -> u16 {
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
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

async fn setup(tag: &str) -> (Arc<Connection>, TestServer, TempDir) {
    let d = TempDir::new(tag);
    let (key, public) = write_key(d.path(), "id_ed25519", None);
    let srv = TestServer::start(ServerOpts { authorized: vec![public], ..Default::default() }).await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key];
    let (tx, _) = auto_user(Answers { accept_host: true, ..Default::default() });
    let c = connect(t, tx, Arc::new(RenameReplacer)).await.unwrap();
    (Arc::new(c), srv, d)
}

fn spec(kind: TunnelKind, port_local: u16, cible_port: u16) -> TunnelSpec {
    TunnelSpec {
        id: 1,
        nom: "t".into(),
        session: "web".into(),
        kind,
        port_local,
        cible: "127.0.0.1".into(),
        port_cible: cible_port,
    }
}

async fn roundtrip(s: &mut TcpStream, msg: &[u8]) {
    s.write_all(msg).await.unwrap();
    let mut got = vec![0u8; msg.len()];
    tokio::time::timeout(Duration::from_secs(10), s.read_exact(&mut got)).await.unwrap().unwrap();
    assert_eq!(got, msg);
}

async fn wait_for(f: impl Fn() -> bool) {
    let t0 = Instant::now();
    while !f() && t0.elapsed() < Duration::from_secs(15) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(f(), "condition non atteinte");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn local_tunnel_echo_limits_and_stop() {
    let (conn, srv, _d) = setup("tun-local").await;
    let echo = echo_server().await;
    let port = free_port();
    let mut t = start(Arc::clone(&conn), &spec(TunnelKind::Local, port, echo)).await.unwrap();
    assert_eq!(t.port, port);
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    roundtrip(&mut s, b"bonjour a travers le tunnel").await;
    // Gros volume : copie à tampon fixe.
    let big: Vec<u8> = (0..1_000_000u32).map(|i| (i % 251) as u8).collect();
    roundtrip(&mut s, &big).await;
    assert!(srv.events.contains(&format!("direct-tcpip 127.0.0.1:{echo}")));
    drop(s);

    // Port occupé : refus clair.
    let e = start(Arc::clone(&conn), &spec(TunnelKind::Local, port, echo)).await.err().unwrap();
    assert!(e.contains("déjà utilisé"), "{e}");
    // Écoute en boucle locale IPv4 seulement : pas d'IPv6.
    assert!(TcpStream::connect(("::1", port)).await.is_err());

    // 64 connexions simultanées, la 65e est refusée.
    let mut held = Vec::new();
    for i in 0..64u32 {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        roundtrip(&mut s, &i.to_le_bytes()).await;
        held.push(s);
    }
    let stats = Arc::clone(&t.stats);
    wait_for(|| stats.active.load(Ordering::SeqCst) == 64).await;
    let mut extra = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut b = [0u8; 1];
    let n = tokio::time::timeout(Duration::from_secs(5), extra.read(&mut b)).await.unwrap().unwrap_or(0);
    assert_eq!(n, 0, "65e connexion fermée aussitôt");
    assert_eq!(t.stats.refused.load(Ordering::SeqCst), 1);

    // Arrêt avec connexions actives : tout est coupé.
    t.stop();
    tokio::time::timeout(Duration::from_secs(10), t.stopped()).await.unwrap();
    for mut s in held {
        let r = tokio::time::timeout(Duration::from_secs(5), s.read(&mut b)).await.unwrap();
        assert!(matches!(r, Ok(0) | Err(_)));
    }
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err(), "plus d'écoute après l'arrêt");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn socks_valid_hostile_and_churn() {
    let (conn, _srv, _d) = setup("tun-socks").await;
    let echo = echo_server().await;
    let port = free_port();
    let t = start(Arc::clone(&conn), &spec(TunnelKind::Socks, port, 0)).await.unwrap();

    async fn socks_connect(port: u16, echo: u16) -> TcpStream {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let p = echo.to_be_bytes();
        s.write_all(&[5, 1, 0, 5, 1, 0, 1, 127, 0, 0, 1, p[0], p[1]]).await.unwrap();
        let mut rep = [0u8; 12];
        tokio::time::timeout(Duration::from_secs(10), s.read_exact(&mut rep)).await.unwrap().unwrap();
        assert_eq!(&rep[..2], &[5, 0]);
        assert_eq!(rep[3], 0, "succès");
        s
    }

    let mut s = socks_connect(port, echo).await;
    roundtrip(&mut s, b"via socks").await;
    drop(s);

    // Domaine : transmis tel quel au serveur (aucune résolution locale) ;
    // le serveur de test refuse tout sauf 127.0.0.1/localhost.
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = vec![5, 1, 0, 5, 1, 0, 3, 9];
    req.extend_from_slice(b"localhost");
    req.extend_from_slice(&echo.to_be_bytes());
    s.write_all(&req).await.unwrap();
    let mut rep = [0u8; 12];
    s.read_exact(&mut rep).await.unwrap();
    assert_eq!(rep[3], 0);
    roundtrip(&mut s, b"par nom").await;
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = vec![5, 1, 0, 5, 1, 0, 3, 11];
    req.extend_from_slice(b"example.org");
    req.extend_from_slice(&[0, 80]);
    s.write_all(&req).await.unwrap();
    let mut rep = [0u8; 12];
    s.read_exact(&mut rep).await.unwrap();
    assert_eq!(rep[3], 4, "hôte injoignable");

    // Octets aléatoires, tronqués, hostiles : jamais de panique ni de blocage du tunnel.
    let mut rng = Rng::new(31);
    for i in 0..40 {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let len = usize::try_from(rng.below(900)).unwrap();
        let _ = s.write_all(&rng.bytes(len)).await;
        if i % 2 == 0 {
            drop(s); // tronqué
        } else {
            let mut sink = Vec::new();
            let _ = tokio::time::timeout(Duration::from_millis(200), s.read_to_end(&mut sink)).await;
        }
    }
    // Client muet (négociation jamais terminée) : n'empêche pas les autres.
    let _mute = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut s = socks_connect(port, echo).await;
    roundtrip(&mut s, b"toujours servi").await;
    drop(s);

    // 1 000 connexions ouvertes/fermées : aucune accumulation.
    for i in 0..1000u32 {
        let mut s = socks_connect(port, echo).await;
        roundtrip(&mut s, &i.to_le_bytes()).await;
    }
    let stats = Arc::clone(&t.stats);
    wait_for(|| stats.active.load(Ordering::SeqCst) <= 1).await; // le client muet attend son délai
    assert!(t.stats.total.load(Ordering::SeqCst) >= 1000);

    // Fermeture de la connexion SSH : le tunnel s'arrête de lui-même.
    conn.disconnect().await;
    let mut t = t;
    tokio::time::timeout(Duration::from_secs(15), t.stopped()).await.unwrap();
    assert!(t.is_stopped());
}
