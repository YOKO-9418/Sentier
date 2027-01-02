//! Tests d'intégration SSH contre le serveur de test en boucle locale.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use sshclient_core::ports::RenameReplacer;
use sshclient_core::ssh::shell::ShellEvent;
use sshclient_core::ssh::{connect, ConnError, ConnState, UnknownHostPolicy};
use sshclient_core::testutil::TempDir;

fn replacer() -> Arc<RenameReplacer> {
    Arc::new(RenameReplacer)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn key_auth_and_host_key_learning() {
    let d = TempDir::new("ssh-key");
    let (key, public) = write_key(d.path(), "id_ed25519", None);
    let srv = TestServer::start(ServerOpts { authorized: vec![public], ..Default::default() }).await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key];

    // Hôte inconnu : question posée, refusée → aucune connexion, rien d'écrit.
    let (tx, seen) = auto_user(Answers { accept_host: false, ..Default::default() });
    let e = connect(t.clone(), tx, replacer()).await.unwrap_err();
    assert!(matches!(e, ConnError::HostKeyNotAccepted), "{e}");
    assert!(seen.contains("unknown-host SHA256:"));
    assert!(!t.known_hosts.exists());

    // Acceptée → enregistrée en clair au format [hôte]:port.
    let (tx, _) = auto_user(Answers { accept_host: true, ..Default::default() });
    let c = connect(t.clone(), tx, replacer()).await.unwrap();
    assert!(c.auth_method.starts_with("clé"));
    let kh = std::fs::read_to_string(&t.known_hosts).unwrap();
    assert!(kh.starts_with(&format!("[127.0.0.1]:{} ssh-ed25519 ", srv.port)));
    c.disconnect().await;

    // Connue → aucune question.
    let (tx, seen) = auto_user(Answers::default());
    let c = connect(t.clone(), tx, replacer()).await.unwrap();
    assert!(!seen.contains("unknown-host"));
    assert!(c.host_key_fingerprint.starts_with("SHA256:"));
}

/// V3 B1 : une IdentityFile RSA est refusée avec un message clair, jamais
/// proposée au serveur ; la clé ed25519 suivante fonctionne comme avant.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rsa_identity_refused_ed25519_unchanged() {
    let d = TempDir::new("ssh-rsa");
    let (ed, public) = write_key(d.path(), "id_ed25519", None);
    let rsa = d.path().join("id_rsa");
    std::fs::write(&rsa, include_str!("fixtures/rsa_openssh")).unwrap();
    let srv = TestServer::start(ServerOpts { authorized: vec![public], ..Default::default() }).await;
    let mut t = target(srv.port, d.path());
    known(&t, &srv);

    t.identity_files = vec![rsa.clone()];
    let (tx, _) = auto_user(Answers::default());
    let e = connect(t.clone(), tx, replacer()).await.unwrap_err();
    assert!(matches!(e, ConnError::Auth(_)), "{e}");
    // 7.1.4 : vouvoiement, comme partout ailleurs (avant : « utilise »).
    assert!(e.to_string().contains("clé RSA non prise en charge, utilisez ed25519"), "{e}");
    assert!(!srv.events.contains("auth publickey"), "aucune clé RSA proposée au serveur");

    t.identity_files = vec![rsa, ed];
    let (tx, _) = auto_user(Answers::default());
    let c = connect(t, tx, replacer()).await.unwrap();
    assert!(c.auth_method.starts_with("clé"), "{}", c.auth_method);
    assert!(srv.events.contains("auth publickey true"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changed_revoked_and_strict_host_keys_refused() {
    let d = TempDir::new("ssh-hk");
    let (key, public) = write_key(d.path(), "id", None);
    let (_, other) = write_key(d.path(), "other", None);
    let srv = TestServer::start(ServerOpts { authorized: vec![public], ..Default::default() }).await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key];
    let host = format!("[127.0.0.1]:{}", srv.port);

    // Clé différente : refus net, aucune question, aucune issue.
    std::fs::write(&t.known_hosts, format!("{host} {}\n", other.to_openssh().unwrap())).unwrap();
    let (tx, seen) = auto_user(Answers { accept_host: true, ..Default::default() });
    let e = connect(t.clone(), tx, replacer()).await.unwrap_err();
    assert!(matches!(e, ConnError::HostKeyChanged { .. }), "{e}");
    let msg = e.to_string();
    assert!(msg.contains("Reçue") && msg.contains("Attendue") && msg.contains("SHA256:"));
    assert!(seen.all().is_empty(), "aucune question ne doit être posée : {:?}", seen.all());

    // @revoked : refus.
    let hk = srv.host_public().to_openssh().unwrap();
    std::fs::write(&t.known_hosts, format!("@revoked * {hk}\n")).unwrap();
    let (tx, _) = auto_user(Answers { accept_host: true, ..Default::default() });
    assert!(matches!(connect(t.clone(), tx, replacer()).await, Err(ConnError::HostKeyRevoked { .. })));

    // StrictHostKeyChecking yes : hôte inconnu refusé sans question.
    std::fs::remove_file(&t.known_hosts).unwrap();
    t.unknown_host = UnknownHostPolicy::Refuse;
    let (tx, seen) = auto_user(Answers { accept_host: true, ..Default::default() });
    assert!(matches!(connect(t.clone(), tx, replacer()).await, Err(ConnError::HostKeyStrict { .. })));
    assert!(seen.all().is_empty());
}

fn known(t: &sshclient_core::ssh::ConnectTarget, srv: &TestServer) {
    let line = format!("[127.0.0.1]:{} {}\n", srv.port, srv.host_public().to_openssh().unwrap());
    std::fs::write(&t.known_hosts, line).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn encrypted_key_prompt_and_stored() {
    let d = TempDir::new("ssh-enc");
    let (key, public) = write_key(d.path(), "id_enc", Some("phrase secrète"));
    let srv = TestServer::start(ServerOpts { authorized: vec![public], ..Default::default() }).await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key];
    t.try_password = false;
    t.try_keyboard_interactive = false;
    known(&t, &srv);

    // Invite masquée.
    let (tx, seen) = auto_user(Answers { passphrase: Some("phrase secrète".into()), ..Default::default() });
    connect(t.clone(), tx, replacer()).await.unwrap();
    assert_eq!(seen.all(), vec!["stored", "passphrase"]);

    // Passphrase stockée (après vérification F3 côté UI) : aucune invite.
    let (tx, seen) = auto_user(Answers { stored: Some("phrase secrète".into()), ..Default::default() });
    connect(t.clone(), tx, replacer()).await.unwrap();
    assert_eq!(seen.all(), vec!["stored"]);

    // Mauvaise passphrase : 3 essais puis échec propre.
    let (tx, seen) = auto_user(Answers { passphrase: Some("faux".into()), ..Default::default() });
    let e = connect(t.clone(), tx, replacer()).await.unwrap_err();
    assert!(matches!(e, ConnError::Auth(_)), "{e}");
    assert_eq!(seen.all().iter().filter(|s| *s == "passphrase").count(), 3);
    assert!(!e.to_string().contains("faux"), "aucun secret dans les messages");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn password_kbd_and_wrong_key() {
    let d = TempDir::new("ssh-pw");
    let (wrong, _) = write_key(d.path(), "id_wrong", None);
    let srv = TestServer::start(ServerOpts { password: true, kbd: true, ..Default::default() }).await;
    let mut t = target(srv.port, d.path());
    known(&t, &srv);

    // Mauvaise clé → refusée, puis mot de passe accepté.
    t.identity_files = vec![wrong];
    let (tx, seen) = auto_user(Answers { password: Some(PASSWORD.into()), ..Default::default() });
    let c = connect(t.clone(), tx, replacer()).await.unwrap();
    assert_eq!(c.auth_method, "mot de passe");
    assert!(seen.contains("password"));
    assert!(srv.events.contains("auth publickey false"));

    // Mot de passe faux 3 fois, puis keyboard-interactive.
    let (tx, seen) = auto_user(Answers {
        password: Some("mauvais".into()),
        kbd: Some(KBD_CODE.into()),
        ..Default::default()
    });
    let c = connect(t.clone(), tx, replacer()).await.unwrap();
    assert_eq!(c.auth_method, "keyboard-interactive");
    // Le serveur russh retire « password » des méthodes restantes après un
    // échec : le client respecte la liste et passe à keyboard-interactive.
    assert!(seen.all().iter().filter(|s| *s == "password").count() >= 1);

    // Tout échoue : erreur propre, sans secret.
    let (tx, _) =
        auto_user(Answers { password: Some("mauvais".into()), kbd: Some("0".into()), ..Default::default() });
    let e = connect(t.clone(), tx, replacer()).await.unwrap_err();
    assert!(matches!(e, ConnError::Auth(_)));
    assert!(!e.to_string().contains("mauvais"));
}

/// 7.1.2 (demande de l'utilisateur) : compte SANS mot de passe. (1) Serveur qui
/// accepte la méthode `none` (tentée en premier, comme OpenSSH) : connexion sans
/// aucune question. (2) Serveur qui accepte un mot de passe VIDE : « OK » sur un
/// champ vide suffit. (3) Serveur normal : la méthode `none` est refusée et
/// n'ouvre rien (le mot de passe reste exigé).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v712_account_without_password() {
    let d = TempDir::new("ssh-nopw");
    // (1) Méthode `none`.
    let srv = TestServer::start(ServerOpts { none_auth: true, ..Default::default() }).await;
    let t = target(srv.port, d.path());
    known(&t, &srv);
    let (tx, seen) = auto_user(Answers::default());
    let c = connect(t, tx, replacer()).await.unwrap();
    assert_eq!(c.auth_method, "none");
    assert!(!seen.contains("password"), "aucune question posée");
    assert!(srv.events.contains("auth none true"));
    // (2) Mot de passe vide.
    let srv = TestServer::start(ServerOpts { empty_password: true, ..Default::default() }).await;
    let t = target(srv.port, d.path());
    known(&t, &srv);
    let (tx, seen) = auto_user(Answers { password: Some(String::new()), ..Default::default() });
    let c = connect(t, tx, replacer()).await.unwrap();
    assert_eq!(c.auth_method, "mot de passe");
    assert!(seen.contains("password"));
    assert!(srv.events.contains("auth none false") && srv.events.contains("auth password true"));
    // (3) Serveur ordinaire : `none` refusé, mot de passe vide refusé.
    let srv = TestServer::start(ServerOpts { password: true, ..Default::default() }).await;
    let t = target(srv.port, d.path());
    known(&t, &srv);
    let (tx, _) = auto_user(Answers { password: Some(String::new()), ..Default::default() });
    let e = connect(t, tx, replacer()).await.unwrap_err();
    assert!(matches!(e, ConnError::Auth(_)), "{e}");
    assert!(srv.events.contains("auth none false"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shell_pty_echo_resize_and_flood() {
    let d = TempDir::new("ssh-shell");
    let (key, public) = write_key(d.path(), "id", None);
    let srv = TestServer::start(ServerOpts { authorized: vec![public], ..Default::default() }).await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key];
    known(&t, &srv);
    let (tx, _) = auto_user(Answers::default());
    let c = connect(t, tx, replacer()).await.unwrap();
    let mut sh = c.open_shell(100, 30).await.unwrap();
    assert!(srv.events.contains("pty xterm-256color 100x30"));
    // Annoncé avant le shell (reçu quand `open_shell` rend la main).
    assert!(srv.events.all().iter().any(|e| e == "env COLORTERM=truecolor"));

    let mut got = Vec::new();
    while !String::from_utf8_lossy(&got).contains("$ ") {
        match sh.next().await {
            ShellEvent::Data(d) => got.extend(d),
            ShellEvent::Closed(_) => panic!("fermé"),
        }
    }
    sh.writer.send(b"echo-test").await.unwrap();
    let mut got = Vec::new();
    while !got.ends_with(b"echo-test") {
        if let ShellEvent::Data(d) = sh.next().await {
            got.extend(d);
        }
    }
    sh.writer.resize(132, 43).await.unwrap();
    let mut got = Vec::new();
    while !String::from_utf8_lossy(&got).contains("RESIZE 132x43") {
        if let ShellEvent::Data(d) = sh.next().await {
            got.extend(d);
        }
    }

    // 50 Mo sans perte ni corruption.
    sh.writer.send(b"flood").await.unwrap();
    let t0 = Instant::now();
    let mut n = 0usize;
    let mut tail = Vec::new();
    loop {
        match sh.next().await {
            ShellEvent::Data(d) => {
                assert!(
                    d.len() <= sshclient_core::limits::MAX_SHELL_CHUNK_BYTES,
                    "bloc de {} octets",
                    d.len()
                );
                for b in d {
                    if n < FLOOD_BYTES {
                        assert_eq!(b, pattern_byte(n), "octet {n} corrompu");
                        n += 1;
                    } else {
                        tail.push(b);
                    }
                }
                if tail.ends_with(b"FIN\r\n") {
                    break;
                }
            }
            ShellEvent::Closed(_) => panic!("fermé pendant le flux"),
        }
    }
    assert_eq!(n, FLOOD_BYTES);
    eprintln!("flux 50 Mo reçu en {:.2} s", t0.elapsed().as_secs_f64());

    sh.writer.send(b"exit").await.unwrap();
    loop {
        if let ShellEvent::Closed(code) = sh.next().await {
            assert_eq!(code, Some(3));
            break;
        }
    }
}

/// 7.1.5 (russh 0.67 revérifie la clé d'hôte à chaque rééchange) : même clé, donc
/// la session continue, sans perte, et les algorithmes affichés restent les mêmes.
/// Rééchanges prouvés par mutation : un `check_server_key_rekey` qui refuse coupe ce test.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v715_session_survives_rekeys_with_the_same_host_key() {
    let d = TempDir::new("ssh-rekey");
    let (key, public) = write_key(d.path(), "id", None);
    let opts = ServerOpts { authorized: vec![public], rekey_bytes: 4 * 1024 * 1024, ..Default::default() };
    let srv = TestServer::start(opts).await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key];
    known(&t, &srv);
    let (tx, _) = auto_user(Answers::default());
    let c = connect(t, tx, replacer()).await.unwrap();
    let before = c.negotiated();
    assert!(before.is_some());
    let mut sh = c.open_shell(80, 24).await.unwrap();
    sh.writer.send(b"flood").await.unwrap();
    let mut n = 0usize;
    let mut tail = Vec::new();
    let all = tokio::time::timeout(Duration::from_secs(60), async {
        while !tail.ends_with(b"FIN\r\n") {
            match sh.next().await {
                ShellEvent::Data(d) => {
                    n += d.len();
                    tail.extend_from_slice(&d);
                    let cut = tail.len().saturating_sub(64);
                    tail.drain(..cut);
                }
                ShellEvent::Closed(_) => panic!("fermé après {n} octets : {:?}", c.state().borrow().clone()),
            }
        }
    });
    all.await.expect("flux bloqué pendant un rééchange");
    assert!(n > FLOOD_BYTES, "{n}");
    assert_eq!(c.negotiated(), before);
    assert_eq!(*c.state().borrow(), ConnState::Connected);
}

/// 7.1.5 (audit, C-2) : un canal qui envoie beaucoup sans jamais lire (programme
/// derrière un tunnel, par exemple) ne fige pas les autres canaux de la connexion.
/// Petite fenêtre côté serveur : un message de contrôle tous les 4 Kio environ.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v715_channel_sending_without_reading_does_not_freeze_the_others() {
    let d = TempDir::new("ssh-noread");
    let (key, public) = write_key(d.path(), "id", None);
    let opts = ServerOpts { authorized: vec![public], window: 8 * 1024, ..Default::default() };
    let srv = TestServer::start(opts).await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key];
    known(&t, &srv);
    let (tx, _) = auto_user(Answers::default());
    let c = connect(t, tx, replacer()).await.unwrap();
    let busy = c.open_shell(80, 24).await.unwrap();
    // Le serveur renvoie tout en écho ; `busy` n'est jamais lu.
    let chunk = [b'z'; 4 * 1024];
    let sent = tokio::time::timeout(Duration::from_secs(30), async {
        for _ in 0..256 {
            busy.writer.send(&chunk).await.unwrap();
        }
    });
    sent.await.expect("envoi figé");
    let other = tokio::time::timeout(Duration::from_secs(20), async {
        let mut sh = c.open_shell(80, 24).await.unwrap();
        sh.writer.send(b"coucou").await.unwrap();
        let mut seen = Vec::new();
        while !seen.ends_with(b"coucou") {
            match sh.next().await {
                ShellEvent::Data(d) => seen.extend_from_slice(&d),
                ShellEvent::Closed(_) => panic!("fermé"),
            }
        }
    });
    other.await.expect("second canal figé par un canal qui ne lit pas");
}

/// 7.1.5 (audit, C-8) : les textes d'un `exit-signal` ne comptent pas dans la fenêtre ;
/// trop longs, la connexion est coupée (sinon ~1 Gio en attente possible par canal).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v715_oversized_exit_signal_cuts_the_connection() {
    let d = TempDir::new("ssh-signal");
    let (key, public) = write_key(d.path(), "id", None);
    let srv = TestServer::start(ServerOpts { authorized: vec![public], ..Default::default() }).await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key];
    known(&t, &srv);
    for which in ["nom", "message", "langue"] {
        let (tx, _) = auto_user(Answers::default());
        let c = connect(t.clone(), tx, replacer()).await.unwrap();
        let mut sh = c.open_shell(80, 24).await.unwrap();
        // Longueur ordinaire : la session continue.
        sh.writer.send(format!("signal {which} 1000").as_bytes()).await.unwrap();
        let ok = tokio::time::timeout(Duration::from_secs(10), async {
            let mut seen = Vec::new();
            while !seen.ends_with(b"apres") {
                match sh.next().await {
                    ShellEvent::Data(d) => seen.extend_from_slice(&d),
                    ShellEvent::Closed(_) => panic!("{which} : fermé"),
                }
            }
        });
        ok.await.expect("réponse attendue");
        assert_eq!(*c.state().borrow(), ConnState::Connected);
        sh.writer.send(format!("signal {which} 1100").as_bytes()).await.unwrap();
        let m = wait_disconnected(&c, Duration::from_secs(10)).await;
        assert!(m.starts_with("Déconnecté : "), "{which} : {m}");
    }
}

async fn wait_disconnected(c: &sshclient_core::ssh::Connection, max: Duration) -> String {
    let mut rx = c.state();
    let r = tokio::time::timeout(max, async {
        loop {
            if let ConnState::Disconnected(m) = rx.borrow_and_update().clone() {
                return m;
            }
            if rx.changed().await.is_err() {
                return "canal fermé".to_owned();
            }
        }
    })
    .await;
    r.expect("déconnexion non détectée")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn brutal_cut_and_keepalive_detect_disconnection() {
    let d = TempDir::new("ssh-cut");
    let (key, public) = write_key(d.path(), "id", None);
    let srv = TestServer::start(ServerOpts { authorized: vec![public], ..Default::default() }).await;
    let relay = Relay::start(Some(srv.port)).await;
    let mut t = target(relay.port, d.path());
    t.identity_files = vec![key];
    std::fs::write(
        &t.known_hosts,
        format!("[127.0.0.1]:{} {}\n", relay.port, srv.host_public().to_openssh().unwrap()),
    )
    .unwrap();

    // Coupure brutale (sockets fermées sans message de déconnexion).
    let (tx, _) = auto_user(Answers::default());
    let c = connect(t.clone(), tx, replacer()).await.unwrap();
    let _sh = c.open_shell(80, 24).await.unwrap();
    relay.cut();
    let m = wait_disconnected(&c, Duration::from_secs(10)).await;
    assert!(m.starts_with("Déconnecté"), "{m}");
    assert!(c.is_closed());

    // Connexion gelée (TCP ouvert, plus rien ne passe) : détectée par keepalive.
    t.keepalive = Some((Duration::from_secs(1), 2));
    let (tx, _) = auto_user(Answers::default());
    let c = connect(t, tx, replacer()).await.unwrap();
    // Connexion saine : le keepalive ne la coupe pas.
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!c.is_closed());
    relay.freeze();
    let m = wait_disconnected(&c, Duration::from_secs(15)).await;
    assert!(m.starts_with("Déconnecté"), "{m}");
}

/// 7.1.5 (audit S-3) : serveur qui ne LIT plus pendant un gros envoi : connexion annoncée
/// perdue et fermeture bornée (avant : « connectée » sans fin, plus aucune touche).
#[tokio::test]
async fn v715_peer_that_stops_reading_is_detected() {
    let d = TempDir::new("ssh-stall");
    let srv = TestServer::start(ServerOpts { none_auth: true, window: 64 << 20, ..Default::default() }).await;
    let relay = Relay::start(Some(srv.port)).await;
    let mut t = target(relay.port, d.path());
    t.keepalive = Some((Duration::from_secs(1), 2));
    let (tx, _) = auto_user(Answers { accept_host: true, ..Default::default() });
    let c = connect(t, tx, replacer()).await.unwrap();
    let sh = c.open_shell(80, 24).await.unwrap();
    relay.stall();
    let w = sh.writer.clone();
    let flood = tokio::spawn(async move { w.send(&vec![b'x'; 48 << 20]).await });
    // Tampons pleins ; puis deux minutes (délai minimal) sans attendre pour de vrai.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(!flood.is_finished());
    tokio::time::pause();
    let m = wait_disconnected(&c, Duration::from_secs(200)).await;
    assert!(m.starts_with("Déconnecté"), "{m}");
    tokio::time::timeout(Duration::from_secs(10), c.disconnect()).await.expect("fermeture bornée");
    tokio::time::timeout(Duration::from_secs(10), flood).await.expect("envoi terminé").unwrap().ok();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn silent_server_times_out() {
    let d = TempDir::new("ssh-silent");
    let relay = Relay::start(None).await;
    let t = target(relay.port, d.path());
    let (tx, _) = auto_user(Answers::default());
    let t0 = Instant::now();
    let e = connect(t, tx, replacer()).await.unwrap_err();
    assert!(matches!(e, ConnError::Timeout(_)), "{e}");
    let el = t0.elapsed();
    assert!(el >= Duration::from_secs(29) && el < Duration::from_secs(40), "{el:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn server_silent_after_handshake_times_out_auth() {
    let d = TempDir::new("ssh-silent2");
    let srv = TestServer::start(ServerOpts { password: true, ..Default::default() }).await;
    let relay = Arc::new(Relay::start(Some(srv.port)).await);
    let mut t = target(relay.port, d.path());
    t.try_password = true;
    // L'« utilisateur » gèle le relais au moment de répondre au mot de passe.
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    let r2 = Arc::clone(&relay);
    tokio::spawn(async move {
        while let Some(req) = rx.recv().await {
            match req {
                sshclient_core::ssh::UserRequest::UnknownHost { reply, .. } => {
                    let _ = reply.send(true);
                }
                sshclient_core::ssh::UserRequest::Secret { reply, .. } => {
                    r2.freeze();
                    let _ = reply.send(Some(sshclient_core::secret::SecretString::from_str_copy(PASSWORD)));
                }
                _ => {}
            }
        }
    });
    let t0 = Instant::now();
    let e = connect(t, tx, replacer()).await.unwrap_err();
    assert!(matches!(e, ConnError::Timeout(_)), "{e}");
    assert!(t0.elapsed() < Duration::from_secs(40));
}

/// Actions distantes (V2-F3) : canal `exec` contre le serveur de test
/// (code de retour, sortie énorme tronquée, délai, annulation).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exec_exit_codes_truncation_timeout_cancel() {
    use sshclient_core::actions::{clean_output, summary};
    use tokio_util::sync::CancellationToken;
    let d = TempDir::new("ssh-exec");
    let (key, public) = write_key(d.path(), "id_ed25519", None);
    let srv = TestServer::start(ServerOpts { authorized: vec![public], ..Default::default() }).await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key];
    let (tx, _) = auto_user(Answers { accept_host: true, ..Default::default() });
    let c = connect(t, tx, replacer()).await.unwrap();
    let none = CancellationToken::new();
    let long = Duration::from_secs(20);

    let r = c.exec("echo-test", long, &none, 4096).await.unwrap();
    assert_eq!(r.exit, Some(0));
    assert_eq!(r.output, b"bonjour\nseconde ligne\n");
    assert!(!r.truncated);

    let r = c.exec("exit3", long, &none, 4096).await.unwrap();
    assert_eq!(r.exit, Some(3));
    let s = summary("t", r.exit.map(i64::from), &clean_output(&r.output), r.truncated);
    assert_eq!(s, "« t » : code 3 — erreur rouge");

    // Sortie de 1 Mio : seuls 4 Kio gardés.
    let r = c.exec("huge", long, &none, 4096).await.unwrap();
    assert_eq!(r.output.len(), 4096);
    assert!(r.truncated);
    assert_eq!(r.exit, Some(0));

    // Serveur muet : délai global respecté.
    let t0 = Instant::now();
    let e = c.exec("silent", Duration::from_secs(1), &none, 4096).await.unwrap_err();
    assert!(matches!(e, ConnError::Timeout(_)), "{e}");
    assert!(t0.elapsed() < Duration::from_secs(5));

    // Annulation.
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        c2.cancel();
    });
    let e = c.exec("silent", long, &cancel, 4096).await.unwrap_err();
    assert!(matches!(e, ConnError::Cancelled));

    // La connexion reste utilisable.
    assert_eq!(c.exec("echo-test", long, &none, 4096).await.unwrap().exit, Some(0));
    assert!(srv.events.contains("exec echo-test"));
}

/// ProxyJump (V2-F4) : 1 et 2 sauts (shell et SFTP via les sauts), 5 sauts
/// refusés, clé d'hôte inconnue/changée à un saut, saut muet, fermeture en cascade.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn proxy_jump_chains() {
    use sshclient_core::ssh::ConnectTarget;
    let d = TempDir::new("ssh-jump");
    let (key, public) = write_key(d.path(), "id_ed25519", None);
    let root = d.path().join("srv");
    std::fs::create_dir_all(&root).unwrap();
    let opts = ServerOpts { authorized: vec![public], sftp_root: Some(root), ..Default::default() };
    let s1 = TestServer::start(opts.clone()).await;
    let s2 = TestServer::start(opts.clone()).await;
    let s3 = TestServer::start(opts).await;
    let mk = |port: u16| -> ConnectTarget {
        let mut t = target(port, d.path());
        t.identity_files = vec![key.clone()];
        t
    };
    let ok = || auto_user(Answers { accept_host: true, ..Default::default() }).0;

    // 1 saut : s1 → s2 ; shell et SFTP sur la cible.
    let mut t = mk(s2.port);
    t.jumps = vec![mk(s1.port)];
    let c = connect(t, ok(), replacer()).await.unwrap();
    assert_eq!(c.jump_count(), 1);
    assert!(s1.events.contains(&format!("direct-tcpip 127.0.0.1:{}", s2.port)));
    let mut sh = c.open_shell(80, 24).await.unwrap();
    sh.writer.send(b"via-saut\n").await.unwrap();
    let mut got = Vec::new();
    while !String::from_utf8_lossy(&got).contains("via-saut") {
        match tokio::time::timeout(Duration::from_secs(10), sh.next()).await.unwrap() {
            ShellEvent::Data(b) => got.extend(b),
            ShellEvent::Closed(_) => panic!("shell fermé"),
        }
    }
    let sftp = c.open_sftp().await.unwrap();
    assert!(sshclient_core::sftp::realpath(&sftp, ".").await.is_ok());
    // Fermeture en cascade.
    assert_eq!(c.jumps_alive(), 1);
    c.disconnect().await;
    let t0 = Instant::now();
    while c.jumps_alive() > 0 && t0.elapsed() < Duration::from_secs(10) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(c.jumps_alive(), 0, "saut fermé avec la cible");

    // 2 sauts : s1 → s2 → s3.
    let mut t = mk(s3.port);
    t.jumps = vec![mk(s1.port), mk(s2.port)];
    let c = connect(t, ok(), replacer()).await.unwrap();
    assert_eq!(c.jump_count(), 2);
    assert_eq!(
        c.exec("echo-test", Duration::from_secs(10), &Default::default(), 4096).await.unwrap().exit,
        Some(0)
    );
    c.disconnect().await;

    // 5 sauts : refusé avant toute connexion.
    let mut t = mk(s3.port);
    t.jumps = (0..5).map(|_| mk(s1.port)).collect();
    let e = connect(t, ok(), replacer()).await.unwrap_err();
    assert!(e.to_string().contains("4 sauts"), "{e}");

    // Clé d'hôte inconnue au saut, refusée par l'utilisateur.
    let d2 = TempDir::new("ssh-jump-kh");
    let mut t = mk(s2.port);
    let mut j = mk(s1.port);
    j.known_hosts = d2.path().join("known_hosts");
    t.jumps = vec![j.clone()];
    let (tx, _) = auto_user(Answers { accept_host: false, ..Default::default() });
    let e = connect(t, tx, replacer()).await.unwrap_err();
    assert!(matches!(e, ConnError::HostKeyNotAccepted), "{e}");
    // Clé d'hôte CHANGÉE au saut : refus sans issue.
    let other = russh::keys::PrivateKey::random(&mut rand::rng(), russh::keys::Algorithm::Ed25519).unwrap();
    std::fs::write(
        &j.known_hosts,
        format!("[127.0.0.1]:{} {}\n", s1.port, other.public_key().to_openssh().unwrap()),
    )
    .unwrap();
    let mut t = mk(s2.port);
    t.jumps = vec![j];
    let e = connect(t, ok(), replacer()).await.unwrap_err();
    assert!(matches!(e, ConnError::HostKeyChanged { .. }), "{e}");

    // Saut muet (accepte TCP, ne parle jamais) : délai du budget.
    let mute = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mute_port = mute.local_addr().unwrap().port();
    let _keep = tokio::spawn(async move {
        let mut socks = Vec::new();
        while let Ok((s, _)) = mute.accept().await {
            socks.push(s);
        }
    });
    let mut t = mk(s2.port);
    t.jumps = vec![mk(s1.port), mk(mute_port)];
    let t0 = Instant::now();
    let e = connect(t, ok(), replacer()).await.unwrap_err();
    assert!(e.to_string().contains("délai") || e.to_string().contains("saut 2"), "{e}");
    assert!(t0.elapsed() < Duration::from_secs(45));
}

/// Installation de clé publique (V2-F5) : script fixe envoyé par `exec`,
/// idempotent (deux installations = une seule ligne). Si un `sh` local est
/// disponible (Git pour Windows), le VRAI script est exécuté avec HOME dans
/// le bac à sable ; sinon le serveur de test émule le script attendu.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn install_public_key_idempotent() {
    use sshclient_core::keygen::{generate, install_script};
    let d = TempDir::new("ssh-install");
    let home = d.path().join("home-distant");
    std::fs::create_dir_all(&home).unwrap();
    let (key, public) = write_key(d.path(), "id_ed25519", None);
    let g = generate("nouvelle@cle", None).unwrap();
    let expected_script = install_script(&g.public_line).unwrap();
    let sh = std::path::PathBuf::from(r"C:\Program Files\Git\bin\sh.exe");
    let (home2, script2, line2) = (home.clone(), expected_script.clone(), g.public_line.clone());
    let hooks = ExecHooks::new(move |cmd| {
        if cmd != script2 {
            return None;
        }
        if sh.is_file() {
            let out = std::process::Command::new(&sh).arg("-c").arg(cmd).env("HOME", &home2).output().ok()?;
            return Some((out.stdout, u32::try_from(out.status.code().unwrap_or(1)).unwrap_or(1)));
        }
        let ak = home2.join(".ssh").join("authorized_keys");
        std::fs::create_dir_all(ak.parent().unwrap()).ok()?;
        let cur = std::fs::read_to_string(&ak).unwrap_or_default();
        if !cur.lines().any(|l| l == line2) {
            std::fs::write(&ak, format!("{cur}{line2}\n")).ok()?;
        }
        Some((Vec::new(), 0))
    });
    let srv =
        TestServer::start(ServerOpts { authorized: vec![public], exec_hooks: hooks, ..Default::default() })
            .await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key];
    let c = connect(t, auto_user(Answers { accept_host: true, ..Default::default() }).0, replacer())
        .await
        .unwrap();
    for _ in 0..2 {
        let r = c.exec(&expected_script, Duration::from_secs(30), &Default::default(), 4096).await.unwrap();
        assert_eq!(r.exit, Some(0), "{}", String::from_utf8_lossy(&r.output));
    }
    let ak = std::fs::read_to_string(home.join(".ssh").join("authorized_keys")).unwrap();
    assert_eq!(ak.lines().filter(|l| *l == g.public_line).count(), 1, "{ak}");
}

/// V7 (audit, Moyen) : `HostKeyAlias` + port non standard. OpenSSH enregistre
/// la clé sous l'ALIAS SEUL ; avant V7, Sentier ne cherchait que `[alias]:port`
/// et posait la question de confiance (au lieu de refuser une clé CHANGÉE
/// enregistrée par ssh.exe). Le fichier global (lecture seule) est aussi lu.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v7_host_key_alias_and_global_known_hosts() {
    let d = TempDir::new("ssh-hk-alias");
    let (key, public) = write_key(d.path(), "id", None);
    let (_, other) = write_key(d.path(), "other", None);
    let srv = TestServer::start(ServerOpts { authorized: vec![public], ..Default::default() }).await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key];
    t.host_key_name = "monalias".into();
    t.host_key_alias = true;
    let hk = srv.host_public().to_openssh().unwrap();

    // Clé d'un AUTRE serveur enregistrée par ssh.exe sous l'alias seul : refus net, aucune question.
    std::fs::write(&t.known_hosts, format!("monalias {}\n", other.to_openssh().unwrap())).unwrap();
    let (tx, seen) = auto_user(Answers { accept_host: true, ..Default::default() });
    let e = connect(t.clone(), tx, replacer()).await.unwrap_err();
    assert!(matches!(e, ConnError::HostKeyChanged { .. }), "{e}");
    assert!(seen.all().is_empty(), "aucune question : {:?}", seen.all());

    // Bonne clé sous l'alias seul : connexion sans question.
    std::fs::write(&t.known_hosts, format!("monalias {hk}\n")).unwrap();
    let (tx, seen) = auto_user(Answers::default());
    connect(t.clone(), tx, replacer()).await.unwrap();
    assert!(seen.all().is_empty());

    // Forme écrite par Sentier avant V7 (`[alias]:port`) : toujours reconnue.
    std::fs::write(&t.known_hosts, format!("[monalias]:{} {hk}\n", srv.port)).unwrap();
    let (tx, _) = auto_user(Answers::default());
    connect(t.clone(), tx, replacer()).await.unwrap();

    // Première connexion acceptée : écrite sous l'alias SEUL (forme d'OpenSSH).
    std::fs::remove_file(&t.known_hosts).unwrap();
    let (tx, _) = auto_user(Answers { accept_host: true, ..Default::default() });
    connect(t.clone(), tx, replacer()).await.unwrap();
    let written = std::fs::read_to_string(&t.known_hosts).unwrap();
    assert!(written.starts_with("monalias "), "{written}");

    // Fichier global en lecture seule : une révocation y l'emporte ; une autre clé épinglée = changée.
    let global = d.path().join("ssh_known_hosts");
    t.known_hosts_extra = vec![global.clone()];
    std::fs::write(&global, format!("@revoked * {hk}\n")).unwrap();
    let (tx, _) = auto_user(Answers { accept_host: true, ..Default::default() });
    assert!(matches!(connect(t.clone(), tx, replacer()).await, Err(ConnError::HostKeyRevoked { .. })));
    std::fs::remove_file(&t.known_hosts).unwrap();
    std::fs::write(&global, format!("monalias {}\n", other.to_openssh().unwrap())).unwrap();
    let (tx, seen) = auto_user(Answers { accept_host: true, ..Default::default() });
    assert!(matches!(connect(t.clone(), tx, replacer()).await, Err(ConnError::HostKeyChanged { .. })));
    assert!(seen.all().is_empty());
    // Fichier global absent ou illisible : ignoré.
    t.known_hosts_extra = vec![d.path().join("absent")];
    std::fs::write(&t.known_hosts, format!("monalias {hk}\n")).unwrap();
    let (tx, _) = auto_user(Answers::default());
    connect(t.clone(), tx, replacer()).await.unwrap();
}

/// V7 (audit, Faibles) : (1) les canaux que le SERVEUR tente d'ouvrir vers le
/// client (session, forwarded-tcpip, agent, X11) sont refusés — russh 0.65 les
/// acceptait par défaut et chaque canal restait en mémoire ; (2) un flot de
/// données avant la confirmation du shell est borné (`MAX_SHELL_EARLY_BYTES`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v7_server_opened_channels_refused_and_early_data_bounded() {
    let d = TempDir::new("ssh-hostile-open");
    let (key, public) = write_key(d.path(), "id", None);
    let srv = TestServer::start(ServerOpts {
        authorized: vec![public.clone()],
        server_opens: true,
        ..Default::default()
    })
    .await;
    let mut t = target(srv.port, d.path());
    t.identity_files = vec![key.clone()];
    known(&t, &srv);
    let (tx, _) = auto_user(Answers::default());
    let c = connect(t, tx, replacer()).await.unwrap();
    let _sh = c.open_shell(80, 24).await.unwrap();
    let t0 = Instant::now();
    while srv.events.all().iter().filter(|e| e.starts_with("ouverture ")).count() < 4 {
        assert!(t0.elapsed() < Duration::from_secs(10), "{:?}", srv.events.all());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    for kind in ["session", "forwarded-tcpip", "agent", "x11"] {
        assert!(srv.events.contains(&format!("ouverture {kind} refusée")), "{kind} : {:?}", srv.events.all());
    }

    // Petit préambule (< 1 Mio) : rejoué ; flot de 2 Mio : shell refusé proprement.
    let srv2 = TestServer::start(ServerOpts {
        authorized: vec![public.clone()],
        early_flood: 64 * 1024,
        ..Default::default()
    })
    .await;
    let mut t2 = target(srv2.port, d.path());
    t2.identity_files = vec![key.clone()];
    known(&t2, &srv2);
    let (tx, _) = auto_user(Answers::default());
    let c2 = connect(t2, tx, replacer()).await.unwrap();
    let mut sh = c2.open_shell(80, 24).await.unwrap();
    let mut got = 0usize;
    while got < 64 * 1024 {
        match sh.next().await {
            ShellEvent::Data(d) => got += d.iter().filter(|b| **b == b'x').count(),
            ShellEvent::Closed(_) => panic!("fermé"),
        }
    }
    let srv3 = TestServer::start(ServerOpts {
        authorized: vec![public],
        early_flood: 2 * 1024 * 1024,
        ..Default::default()
    })
    .await;
    let mut t3 = target(srv3.port, d.path());
    t3.identity_files = vec![key];
    known(&t3, &srv3);
    let (tx, _) = auto_user(Answers::default());
    let c3 = connect(t3, tx, replacer()).await.unwrap();
    let e = c3.open_shell(80, 24).await.err().expect("shell refusé");
    assert!(
        e.to_string().contains("avant l'ouverture du shell") || e.to_string().contains("before the shell"),
        "{e}"
    );
}

/// 7.1.2 D : agent SSH sous Unix = FAUX agent (serveur d'agent de russh) sur un
/// socket du dossier temporaire ; jamais le vrai agent ni `SSH_AUTH_SOCK`.
/// Clé de l'agent acceptée ; agent absent (socket inexistant) = ignoré sans
/// attendre, la méthode suivante (mot de passe) prend le relais.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v712_unix_fake_agent_socket() {
    use russh::keys::agent::client::AgentClient;
    use russh::keys::agent::server::{serve, Agent};
    use russh::keys::{Algorithm, PrivateKey};

    #[derive(Clone)]
    struct FakeAgent;
    impl Agent for FakeAgent {}

    let d = TempDir::new("ssh-agent-uds");
    let sock = d.path().join("agent.sock");
    let listener = tokio::net::UnixListener::bind(&sock).unwrap();
    let incoming = Box::pin(futures_util::stream::unfold(listener, |l| async move {
        let next = l.accept().await.map(|(s, _)| s);
        Some((next, l))
    }));
    let server = tokio::spawn(serve(incoming, FakeAgent));

    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let mut admin = AgentClient::connect_uds(&sock).await.unwrap();
    admin.add_identity(&key, &[]).await.unwrap();

    let srv = TestServer::start(ServerOpts {
        authorized: vec![key.public_key().clone()],
        password: true,
        ..Default::default()
    })
    .await;
    let mut t = target(srv.port, d.path());
    known(&t, &srv);

    // Agent présent : la clé de l'agent authentifie.
    t.agent_pipe = Some(sock.to_string_lossy().into_owned());
    let (tx, seen) = auto_user(Answers::default());
    let c = connect(t.clone(), tx, replacer()).await.unwrap();
    // Le serveur d'agent de russh ne renvoie pas le commentaire de la clé.
    assert!(c.auth_method.starts_with("agent ("), "{}", c.auth_method);
    assert!(!seen.contains("password"));
    assert!(srv.events.contains("auth publickey true"));
    c.disconnect().await;

    // Négatif : agent absent (socket inexistant) → ignoré, mot de passe ensuite.
    t.agent_pipe = Some(d.path().join("absent.sock").to_string_lossy().into_owned());
    let (tx, seen) = auto_user(Answers { password: Some(PASSWORD.into()), ..Default::default() });
    let started = Instant::now();
    let c = connect(t.clone(), tx, replacer()).await.unwrap();
    assert_eq!(c.auth_method, "mot de passe");
    assert!(seen.contains("password"));
    assert!(started.elapsed() < Duration::from_secs(5), "agent absent : aucune attente");
    c.disconnect().await;
    server.abort();
}

/// 7.1.2 G : indicateur post-quantique. Serveur par défaut (ML-KEM-768 + X25519
/// proposé en premier) = post-quantique ; serveur limité à curve25519 = classique ;
/// avec un rebond, « classique » dès qu'un seul saut l'est.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn v712_post_quantum_indicator() {
    let d = TempDir::new("ssh-pq");
    let (key, public) = write_key(d.path(), "id_ed25519", None);
    let opts = ServerOpts { authorized: vec![public], ..Default::default() };
    let pq = TestServer::start(opts.clone()).await;
    let classic = TestServer::start(ServerOpts { classic_kex: true, ..opts }).await;
    let mk = |port: u16| {
        let mut t = target(port, d.path());
        t.identity_files = vec![key.clone()];
        t
    };
    let ok = || auto_user(Answers { accept_host: true, ..Default::default() }).0;

    let c = connect(mk(pq.port), ok(), replacer()).await.unwrap();
    assert!(c.post_quantum(), "mlkem768x25519-sha256 attendu");
    c.disconnect().await;
    let c = connect(mk(classic.port), ok(), replacer()).await.unwrap();
    assert!(!c.post_quantum(), "curve25519 : classique");
    c.disconnect().await;

    // Rebonds : saut post-quantique → cible post-quantique ; saut classique → classique.
    let mut t = mk(pq.port);
    t.jumps = vec![mk(pq.port)];
    let c = connect(t, ok(), replacer()).await.unwrap();
    assert!(c.post_quantum());
    c.disconnect().await;
    let mut t = mk(pq.port);
    t.jumps = vec![mk(classic.port)];
    let c = connect(t, ok(), replacer()).await.unwrap();
    assert_eq!(c.jump_count(), 1);
    assert!(!c.post_quantum(), "un saut classique rend la chaîne classique");
    c.disconnect().await;
}

/// 7.1.3 : noms négociés de la connexion CIBLE (onglet « Connexion SSH ») :
/// échange de clés, clé d'hôte, chiffrement, intégrité ; ceux d'un saut ne
/// remplacent jamais ceux de la cible.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v713_negotiated_names() {
    let d = TempDir::new("ssh-names");
    let (key, public) = write_key(d.path(), "id_ed25519", None);
    let opts = ServerOpts { authorized: vec![public], ..Default::default() };
    let pq = TestServer::start(opts.clone()).await;
    let classic = TestServer::start(ServerOpts { classic_kex: true, ..opts }).await;
    let mk = |port: u16| {
        let mut t = target(port, d.path());
        t.identity_files = vec![key.clone()];
        t
    };
    let ok = || auto_user(Answers { accept_host: true, ..Default::default() }).0;

    let c = connect(mk(pq.port), ok(), replacer()).await.unwrap();
    let n = c.negotiated().expect("noms après l'échange de clés");
    assert_eq!(n.kex, "mlkem768x25519-sha256");
    assert_eq!(n.host_key, "ssh-ed25519");
    assert!(!n.cipher.is_empty() && n.cipher != "?" && n.cipher != "none", "{n:?}");
    assert!(n.integrity().is_none() || n.integrity().is_some_and(|m| m.starts_with("hmac-")), "{n:?}");
    c.disconnect().await;

    // Saut classique, cible post-quantique : la cible garde SES noms ; la chaîne est classique.
    let mut t = mk(pq.port);
    t.jumps = vec![mk(classic.port)];
    let c = connect(t, ok(), replacer()).await.unwrap();
    assert_eq!(c.negotiated().map(|n| n.kex).as_deref(), Some("mlkem768x25519-sha256"));
    assert!(!c.post_quantum());
    c.disconnect().await;
    let c = connect(mk(classic.port), ok(), replacer()).await.unwrap();
    assert_ne!(c.negotiated().map(|n| n.kex).as_deref(), Some("mlkem768x25519-sha256"));
    c.disconnect().await;
}

/// 7.1.2 (audit Rb-4) : sous Windows, le tube de l'agent est contrôlé AVANT tout
/// échange. FAUX agent (serveur d'agent de russh) sur un tube de test propre au
/// processus ; jamais le vrai agent. Contrôle accepté : la clé de l'agent
/// authentifie. Contrôle refusé (tube d'un autre compte) : agent ignoré, aucune
/// identité demandée, mot de passe ensuite. Avant le correctif : agent utilisé.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v712_windows_agent_pipe_checked() {
    use russh::keys::agent::client::AgentClient;
    use russh::keys::agent::server::{serve, Agent};
    use russh::keys::{Algorithm, PrivateKey};
    use tokio::net::windows::named_pipe::ServerOptions;

    #[derive(Clone)]
    struct FakeAgent;
    impl Agent for FakeAgent {}

    let name = format!(r"\\.\pipe\sentier-test-agent-{}", std::process::id());
    let first = ServerOptions::new().first_pipe_instance(true).create(&name).unwrap();
    let incoming = Box::pin(futures_util::stream::unfold((first, name.clone()), |(srv, name)| async move {
        let r = srv.connect().await;
        let next = ServerOptions::new().create(&name).unwrap();
        Some((r.map(|()| srv), (next, name)))
    }));
    let server = tokio::spawn(serve(incoming, FakeAgent));

    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let mut admin = AgentClient::connect_named_pipe(&name).await.unwrap();
    admin.add_identity(&key, &[]).await.unwrap();

    let d = TempDir::new("ssh-agent-pipe");
    let srv = TestServer::start(ServerOpts {
        authorized: vec![key.public_key().clone()],
        password: true,
        ..Default::default()
    })
    .await;
    let mut t = target(srv.port, d.path());
    known(&t, &srv);
    t.agent_pipe = Some(name.clone());

    // Contrôle accepté : la clé de l'agent authentifie.
    t.agent_pipe_check = |_| true;
    let (tx, seen) = auto_user(Answers::default());
    let c = connect(t.clone(), tx, replacer()).await.unwrap();
    assert!(c.auth_method.starts_with("agent ("), "{}", c.auth_method);
    assert!(!seen.contains("password"));
    c.disconnect().await;

    // Contrôle refusé : agent ignoré, mot de passe ensuite.
    t.agent_pipe_check = |_| false;
    let (tx, seen) = auto_user(Answers { password: Some(PASSWORD.into()), ..Default::default() });
    let c = connect(t.clone(), tx, replacer()).await.unwrap();
    assert_eq!(c.auth_method, "mot de passe");
    // L'agent passe avant le mot de passe : s'il avait servi, il aurait authentifié.
    assert!(seen.contains("password"));
    c.disconnect().await;
    server.abort();
}

/// Attend que le serveur de test ait reçu `n` fermetures de session du client
/// (la fermeture d'un canal abandonné part d'une tâche détachée).
async fn wait_closed(srv: &TestServer, n: usize) {
    let t0 = Instant::now();
    while srv.events.all().iter().filter(|e| *e == "session fermée").count() < n {
        assert!(t0.elapsed() < Duration::from_secs(20), "{:?}", srv.events.all());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// 7.1.4 (constat de l'utilisateur : « Terminal impossible : canal : Failed to
/// open channel (ConnectFailed) ») : un canal « session » abandonné (délai,
/// annulation, sous-système ou shell refusé, ouverture annulée avant la réponse
/// du serveur) est FERMÉ. Serveur limité comme `MaxSessions` d'OpenSSH : avant
/// le correctif, ces abandons gardaient leurs sessions ouvertes et toute
/// nouvelle vue était refusée.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v714_abandoned_channels_are_closed_max_sessions() {
    use tokio_util::sync::CancellationToken;
    let d = TempDir::new("ssh-v714-sessions");
    let (key, public) = write_key(d.path(), "id_ed25519", None);
    let start = |opts: ServerOpts| {
        let (key, public) = (key.clone(), public.clone());
        let dir = d.path().to_path_buf();
        async move {
            let srv = TestServer::start(ServerOpts { authorized: vec![public], ..opts }).await;
            let mut t = target(srv.port, &dir);
            t.identity_files = vec![key];
            known(&t, &srv);
            let (tx, _) = auto_user(Answers::default());
            let c = connect(t, tx, replacer()).await.unwrap();
            (srv, c)
        }
    };
    let cancel_after = |ms: u64| {
        let cancel = CancellationToken::new();
        let c2 = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            c2.cancel();
        });
        cancel
    };
    let none = CancellationToken::new();

    // 1) Limite 2 : 3 × (exec hors délai, exec annulé, SFTP refusé).
    let (srv, c) = start(ServerOpts { max_sessions: 2, ..Default::default() }).await;
    // Fermeture détachée (attente bornée de celle du serveur) : attendue avant
    // l'abandon suivant, sinon la limite serait atteinte par des sessions
    // encore en cours de fermeture.
    for i in 0..3 {
        let e = c.exec("silent", Duration::from_millis(300), &none, 4096).await.unwrap_err();
        assert!(matches!(e, ConnError::Timeout(_)), "{e}");
        wait_closed(&srv, 3 * i + 1).await;
        let e = c.exec("silent", Duration::from_secs(20), &cancel_after(100), 4096).await.unwrap_err();
        assert!(matches!(e, ConnError::Cancelled), "{e}");
        wait_closed(&srv, 3 * i + 2).await;
        assert!(c.open_sftp().await.is_err(), "SFTP refusé");
        wait_closed(&srv, 3 * i + 3).await;
    }
    let mut a = c.open_shell(80, 24).await.expect("shell 1 après les abandons");
    let _b = c.open_shell(80, 24).await.expect("shell 2 après les abandons");
    // Contre-épreuve : la limite du serveur de test fonctionne.
    let e = c.open_shell(80, 24).await.err().expect("troisième session refusée");
    assert!(e.to_string().contains("ConnectFailed"), "{e}");
    // 7.1.4 (bouton « + ») : refus faute de place TYPÉ (l'appli ouvre la vue ailleurs).
    assert!(matches!(e, ConnError::SessionRefused(_)), "{e:?}");
    let Err(e) = c.open_sftp().await else { panic!("SFTP refusé à la limite") };
    assert!(matches!(e, ConnError::SessionRefused(_)), "{e:?}");
    assert!(srv.events.contains("session refusée"));
    assert!(matches!(a.next().await, ShellEvent::Data(_)));

    // 2) Limite 1 : shell refusé par le client (préambule de 2 Mio), 3 fois.
    let (srv, c) =
        start(ServerOpts { max_sessions: 1, early_flood: 2 * 1024 * 1024, ..Default::default() }).await;
    for i in 1..=3 {
        assert!(c.open_shell(80, 24).await.is_err(), "shell refusé");
        wait_closed(&srv, i).await;
    }
    let r = c.exec("echo-test", Duration::from_secs(20), &none, 4096).await.expect("session libre");
    assert_eq!(r.exit, Some(0));

    // 3) Limite 1, serveur lent à confirmer (400 ms) : action annulée PENDANT
    // l'ouverture, 3 fois ; le canal confirmé ensuite est fermé (délai de grâce).
    let (srv, c) =
        start(ServerOpts { max_sessions: 1, open_delay: Duration::from_millis(400), ..Default::default() })
            .await;
    for i in 1..=3 {
        let e = c.exec("silent", Duration::from_secs(20), &cancel_after(50), 4096).await.unwrap_err();
        assert!(matches!(e, ConnError::Cancelled), "{e}");
        wait_closed(&srv, i).await;
    }
    let r = c.exec("echo-test", Duration::from_secs(20), &none, 4096).await.expect("session libre");
    assert_eq!(r.exit, Some(0));

    // 4) Ré-audit : jeton DÉJÀ annulé : aucune ouverture envoyée (avant : le délai
    // de grâce ouvrait puis refermait une session), réponse immédiate.
    let done = CancellationToken::new();
    done.cancel();
    let before = srv.events.all().len();
    let t0 = Instant::now();
    let e = c.exec("silent", Duration::from_secs(20), &done, 4096).await.unwrap_err();
    assert!(matches!(e, ConnError::Cancelled), "{e}");
    assert!(t0.elapsed() < Duration::from_millis(300), "{:?}", t0.elapsed());
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(srv.events.all().len(), before, "aucune session ouverte : {:?}", srv.events.all());

    // 5) Ré-audit : délai démesuré (`Duration::MAX`) : plafonné, sans panique
    // (avant : dépassement d'`Instant`, panique). Serveur sans limite : celui-ci
    // compte encore la session `echo-test` fermée par le serveur.
    let (_srv, c) = start(ServerOpts::default()).await;
    let r = c.exec("echo-test", Duration::MAX, &none, 4096).await.expect("délai plafonné");
    assert_eq!(r.exit, Some(0));
}

/// 7.1.4 (audit) : borne des octets reçus avant la confirmation du shell : un
/// coût fixe par paquet ; une pluie de paquets d'un octet (20 000, soit 20 Kio)
/// fait refuser le shell (avant : accepté, ~20 000 tampons alloués) ; un petit
/// préambule de 1 000 paquets reste rejoué intégralement.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v714_shell_early_tiny_packets_bounded() {
    let d = TempDir::new("ssh-v714-early");
    let (key, public) = write_key(d.path(), "id_ed25519", None);
    for (n, refused) in [(1_000usize, false), (20_000, true)] {
        let srv = TestServer::start(ServerOpts {
            authorized: vec![public.clone()],
            early_tiny: n,
            ..Default::default()
        })
        .await;
        let mut t = target(srv.port, d.path());
        t.identity_files = vec![key.clone()];
        known(&t, &srv);
        let (tx, _) = auto_user(Answers::default());
        let c = connect(t, tx, replacer()).await.unwrap();
        match c.open_shell(80, 24).await {
            Err(e) => {
                assert!(refused, "{n} paquets : {e}");
                assert!(
                    e.to_string().contains("avant l'ouverture du shell")
                        || e.to_string().contains("before the shell"),
                    "{e}"
                );
            }
            Ok(mut sh) => {
                assert!(!refused, "{n} paquets : shell accepté");
                let mut got = 0usize;
                while got < n {
                    match sh.next().await {
                        ShellEvent::Data(d) => got += d.iter().filter(|b| **b == b'x').count(),
                        ShellEvent::Closed(_) => panic!("fermé"),
                    }
                }
                assert_eq!(got, n);
            }
        }
    }
}

/// 7.1.4 : seul un refus FAUTE DE PLACE (`ConnectFailed`, `ResourceShortage`)
/// est `SessionRefused` (l'appli ouvre alors la vue sur une autre connexion) ;
/// un refus « interdit par l'administrateur » reste une erreur de canal
/// ordinaire, pour le shell comme pour SFTP (aucune nouvelle connexion tentée
/// pour rien).
#[tokio::test]
async fn v714_session_refusal_typed() {
    use russh::ChannelOpenFailure as F;
    for (reason, full) in [(F::AdministrativelyProhibited, false), (F::ResourceShortage, true)] {
        let d = TempDir::new("v714-refusal");
        let (key, public) = write_key(d.path(), "id_ed25519", None);
        let srv = TestServer::start(ServerOpts {
            authorized: vec![public],
            refuse_sessions: Some(reason.clone()),
            ..Default::default()
        })
        .await;
        let mut t = target(srv.port, d.path());
        t.identity_files = vec![key];
        let (tx, _ev) = auto_user(Answers { accept_host: true, ..Default::default() });
        let c = connect(t, tx, Arc::new(RenameReplacer)).await.expect("connexion");
        let e = c.open_shell(80, 24).await.err().expect("shell refusé");
        assert_eq!(matches!(e, ConnError::SessionRefused(_)), full, "{reason:?} : {e:?}");
        assert_eq!(matches!(e, ConnError::Channel(_)), !full, "{reason:?} : {e:?}");
        assert!(e.to_string().contains(&format!("{reason:?}")), "{e}");
        let Err(e) = c.open_sftp().await else { panic!("SFTP refusé") };
        assert_eq!(matches!(e, ConnError::SessionRefused(_)), full, "{reason:?} : {e:?}");
        c.disconnect().await;
    }
}
