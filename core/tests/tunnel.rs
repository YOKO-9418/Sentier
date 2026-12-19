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
use sshclient_core::tunnel::{start, RunningTunnel, TunnelKind, TunnelSpec};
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

/// 7.1.2 : démarre un tunnel sur un port libre. `free_port()` relâche le port avant
/// que le tunnel ne l'ouvre : un autre processus du runner peut le prendre entre-temps
/// (« port local … déjà utilisé », CI ARM64). Autre port alors, 10 essais au plus ;
/// la dernière erreur fait échouer le test (aucune vérification retirée).
async fn start_free(conn: &Arc<Connection>, mk: impl Fn(u16) -> TunnelSpec) -> (RunningTunnel, u16) {
    let mut last = String::new();
    for _ in 0..10 {
        let port = free_port();
        match start(Arc::clone(conn), &mk(port)).await {
            Ok(t) => return (t, port),
            Err(e) => last = e,
        }
    }
    panic!("aucun port local utilisable : {last}");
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
        // Sans authentification (choix explicite) : voir `socks_authenticated_end_to_end`.
        auth: false,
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
    let (mut t, port) = start_free(&conn, |p| spec(TunnelKind::Local, p, echo)).await;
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
    let (t, port) = start_free(&conn, |p| spec(TunnelKind::Socks, p, 0)).await;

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

/// Recherche binaire d'une chaîne dans tous les fichiers d'un dossier.
fn found_in_files(dir: &std::path::Path, needle: &[u8]) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    rd.flatten().any(|e| {
        let p = e.path();
        if p.is_dir() {
            found_in_files(&p, needle)
        } else {
            std::fs::read(&p).is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle))
        }
    })
}

/// V3 B5 : SOCKS5 authentifié (RFC 1929) de bout en bout.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn socks_authenticated_end_to_end() {
    let (conn, _srv, d) = setup("tun-socks-auth").await;
    let echo = echo_server().await;
    let (mut t, port) =
        start_free(&conn, |p| TunnelSpec { auth: true, ..spec(TunnelKind::Socks, p, 0) }).await;
    let sp = TunnelSpec { auth: true, ..spec(TunnelKind::Socks, port, 0) };
    let creds = Arc::clone(t.credentials.as_ref().expect("identifiants générés"));
    let (user, pass) = (creds.user().to_owned(), creds.pass().to_owned());
    // Un tunnel Local ou SOCKS sans authentification n'a pas d'identifiants.
    let (t2, _) = start_free(&conn, |p| spec(TunnelKind::Socks, p, 0)).await;
    assert!(t2.credentials.is_none());
    t2.stop();

    fn auth_req(user: &str, pass: &str) -> Vec<u8> {
        let mut v = vec![1, user.len() as u8];
        v.extend_from_slice(user.as_bytes());
        v.push(pass.len() as u8);
        v.extend_from_slice(pass.as_bytes());
        v
    }
    let p = echo.to_be_bytes();
    let connect_req = [5u8, 1, 0, 1, 127, 0, 0, 1, p[0], p[1]];

    // Bons identifiants : relayé.
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(&[5, 1, 2]).await.unwrap();
    s.write_all(&auth_req(&user, &pass)).await.unwrap();
    s.write_all(&connect_req).await.unwrap();
    let mut rep = [0u8; 14];
    tokio::time::timeout(Duration::from_secs(10), s.read_exact(&mut rep)).await.unwrap().unwrap();
    assert_eq!(&rep[..4], &[5, 2, 1, 0]);
    assert_eq!(rep[5], 0, "CONNECT réussi");
    roundtrip(&mut s, b"socks authentifie").await;
    drop(s);

    // Mauvais mot de passe ×3 : fermeture.
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(&[5, 1, 2]).await.unwrap();
    for _ in 0..3 {
        s.write_all(&auth_req(&user, "mauvais-mot-de-passe")).await.unwrap();
    }
    let mut out = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), s.read_to_end(&mut out)).await.unwrap().unwrap();
    assert_eq!(out, vec![5, 2, 1, 1, 1, 1, 1, 1]);

    // Méthode sans authentification : refusée.
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(&[5, 1, 0]).await.unwrap();
    let mut out = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), s.read_to_end(&mut out)).await.unwrap().unwrap();
    assert_eq!(out, vec![5, 0xFF]);

    // Identifiants absents du disque : tunnels.json et journal écrits dans le
    // bac à sable comme le fait l'application (type/alias/résultat seulement).
    let mut list = sshclient_core::tunnel::Tunnels::default();
    list.upsert(&sp).unwrap();
    list.save(&d.path().join("tunnels.json"), &RenameReplacer).unwrap();
    let j = sshclient_core::journal::Journal::start(
        d.path().join("journal.log"),
        &tokio::runtime::Handle::current(),
    );
    j.log("tunnel", "web", &format!("t : démarré (127.0.0.1:{port})"));
    wait_for(|| j.written() == 1).await;
    assert!(d.path().join("tunnels.json").exists());
    for needle in [&user, &pass] {
        assert!(!found_in_files(d.path(), needle.as_bytes()), "identifiant trouvé sur disque");
    }
    assert!(!format!("{creds:?}").contains(&pass));

    // Arrêt : identifiants détruits (dernière référence = celle du test).
    t.stop();
    tokio::time::timeout(Duration::from_secs(10), t.stopped()).await.unwrap();
    drop(t);
    assert_eq!(Arc::strong_count(&creds), 1, "le tunnel arrêté ne garde plus les identifiants");
}
