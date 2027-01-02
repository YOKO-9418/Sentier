//! Serveur SSH de test en boucle locale (russh serveur dans le processus,
//! port aléatoire sur 127.0.0.1) et relais TCP capable de « geler » ou de
//! couper la connexion. Aucun accès réseau extérieur.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    dead_code
)]

pub mod sftp_server;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, PrivateKey, PublicKey};
use russh::server::{self, Auth, Msg, Session};
use russh::{Channel, ChannelId, MethodKind, MethodSet};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Notify};

use sshclient_core::ssh::{ConnectTarget, UnknownHostPolicy, UserRequest};

pub const USER: &str = "alice";
pub const PASSWORD: &str = "Mdp-De-Test-9z!";
pub const KBD_CODE: &str = "424242";
/// Taille du flux massif envoyé sur la commande `flood`.
pub const FLOOD_BYTES: usize = 50 * 1024 * 1024;

pub fn pattern_byte(i: usize) -> u8 {
    // Octets imprimables, jamais ESC : vérifiables sans ambiguïté.
    b"abcdefghijklmnopqrstuvwxyz0123456789"[i % 36]
}

#[derive(Clone, Default)]
pub struct ServerOpts {
    pub authorized: Vec<PublicKey>,
    pub password: bool,
    pub kbd: bool,
    pub sftp_root: Option<PathBuf>,
    /// Paquets SFTP : annonce `limits@openssh.com`.
    pub sftp_limits: bool,
    /// Crochets du serveur SFTP (liens virtuels, noms hostiles, mode muet).
    pub sftp_hooks: sftp_server::Hooks,
    /// Commandes `exec` supplémentaires (installation de clé…).
    pub exec_hooks: ExecHooks,
    /// V7 : à la demande de shell, le serveur tente d'ouvrir des canaux vers le client
    /// (session, forwarded-tcpip, agent, x11) ; résultats dans `events`.
    pub server_opens: bool,
    /// V7 : `n` octets envoyés AVANT la confirmation du shell (0 = rien).
    pub early_flood: usize,
    /// 7.1.2 : le serveur n'accepte qu'un échange de clés classique (curve25519).
    pub classic_kex: bool,
    /// 7.1.2 : compte sans mot de passe : méthode `none` acceptée.
    pub none_auth: bool,
    /// 7.1.2 : compte sans mot de passe : mot de passe VIDE accepté.
    pub empty_password: bool,
    /// 7.1.4 : sessions ouvertes au plus par connexion (0 = sans limite), comme
    /// `MaxSessions` d'OpenSSH : au-delà, ouverture refusée (`ConnectFailed`).
    /// Une session compte jusqu'à la réception de la fermeture du CLIENT (une
    /// fermeture venue du serveur n'est pas décomptée : les tests n'en dépendent pas).
    pub max_sessions: usize,
    /// 7.1.4 (audit) : délai avant d'accepter l'ouverture d'une session (réponse
    /// tardive du serveur).
    pub open_delay: Duration,
    /// 7.1.4 (audit) : `n` paquets d'UN octet envoyés avant la confirmation du shell.
    pub early_tiny: usize,
    /// 7.1.4 : toute session refusée avec ce motif (ex. « interdit par
    /// l'administrateur », qui n'est PAS un manque de place).
    pub refuse_sessions: Option<russh::ChannelOpenFailure>,
    /// 7.1.5 : rééchange de clés demandé par le serveur tous les `n` octets (0 = défaut).
    pub rekey_bytes: usize,
    /// 7.1.5 : fenêtre de réception du serveur, en octets (0 = défaut).
    pub window: u32,
    /// 7.1.5 : le programme distant ne lit plus ses saisies (fenêtre jamais rendue)
    /// mais continue d'afficher « TIC ».
    pub unread: bool,
}

/// Interpréteur de commandes `exec` de test : fonction partagée.
type ExecFn = dyn Fn(&str) -> Option<(Vec<u8>, u32)> + Send + Sync;

#[derive(Clone, Default)]
pub struct ExecHooks(Option<Arc<ExecFn>>);

impl ExecHooks {
    pub fn new(f: impl Fn(&str) -> Option<(Vec<u8>, u32)> + Send + Sync + 'static) -> Self {
        Self(Some(Arc::new(f)))
    }
    pub fn run(&self, cmd: &str) -> Option<(Vec<u8>, u32)> {
        self.0.as_ref().and_then(|f| f(cmd))
    }
}

/// Journal des événements vus par le serveur.
#[derive(Clone, Default)]
pub struct Events(Arc<Mutex<Vec<String>>>);

impl Events {
    pub fn push(&self, s: impl Into<String>) {
        self.0.lock().unwrap().push(s.into());
    }
    pub fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
    pub fn contains(&self, needle: &str) -> bool {
        self.all().iter().any(|e| e.contains(needle))
    }
}

pub struct TestServer {
    pub port: u16,
    pub host_key: PrivateKey,
    pub events: Events,
    accept_task: tokio::task::JoinHandle<()>,
    sessions: Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.accept_task.abort();
        for s in self.sessions.lock().unwrap().drain(..) {
            s.abort();
        }
    }
}

impl TestServer {
    pub async fn start(opts: ServerOpts) -> TestServer {
        let host_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let mut methods = vec![MethodKind::PublicKey];
        if opts.password || opts.empty_password {
            methods.push(MethodKind::Password);
        }
        if opts.kbd {
            methods.push(MethodKind::KeyboardInteractive);
        }
        let mut config = server::Config::default();
        config.keys = vec![host_key.clone()];
        config.methods = MethodSet::from(&methods[..]);
        config.auth_rejection_time = Duration::from_millis(10);
        config.auth_rejection_time_initial = Some(Duration::from_millis(0));
        config.inactivity_timeout = None;
        config.preferred = if opts.classic_kex {
            russh::Preferred {
                kex: std::borrow::Cow::Borrowed(&[russh::kex::CURVE25519]),
                ..russh::Preferred::DEFAULT
            }
        } else {
            russh::Preferred::DEFAULT
        };
        if opts.rekey_bytes > 0 {
            config.limits.rekey_write_limit = opts.rekey_bytes;
        }
        if opts.window > 0 {
            config.window_size = opts.window;
        }
        let config = Arc::new(config);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let events = Events::default();
        let sessions: Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>> = Arc::default();
        let (ev, sess) = (events.clone(), Arc::clone(&sessions));
        let accept_task = tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else { break };
                let handler = TestHandler {
                    opts: opts.clone(),
                    events: ev.clone(),
                    channels: HashMap::new(),
                    kbd_round: 0,
                    sftp_channels: HashSet::new(),
                    tcpip_channels: HashSet::new(),
                    open_sessions: HashSet::new(),
                };
                let cfg = Arc::clone(&config);
                let t = tokio::spawn(async move {
                    if let Ok(running) = server::run_stream(cfg, sock, handler).await {
                        let _ = running.await;
                    }
                });
                sess.lock().unwrap().push(t);
            }
        });
        TestServer { port, host_key, events, accept_task, sessions }
    }

    /// Coupe brutalement toutes les sessions (sockets fermées sans au revoir).
    pub fn kill_sessions(&self) {
        for s in self.sessions.lock().unwrap().drain(..) {
            s.abort();
        }
    }

    pub fn host_public(&self) -> PublicKey {
        self.host_key.public_key().clone()
    }
}

struct TestHandler {
    opts: ServerOpts,
    events: Events,
    channels: HashMap<ChannelId, Channel<Msg>>,
    kbd_round: u32,
    /// Canaux SFTP : leurs données vont au serveur SFTP, jamais à l'écho.
    sftp_channels: HashSet<ChannelId>,
    /// Canaux `direct-tcpip` : relayés, jamais renvoyés en écho.
    tcpip_channels: HashSet<ChannelId>,
    /// 7.1.4 : sessions ouvertes, non encore fermées par le client.
    open_sessions: HashSet<ChannelId>,
}

impl server::Handler for TestHandler {
    type Error = russh::Error;

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: server::VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let ok =
            user == USER && self.opts.authorized.iter().any(|k| k.key_data() == key.public_key.key_data());
        self.events.push(format!("auth publickey {ok}"));
        Ok(if ok { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_none(&mut self, user: &str) -> Result<Auth, Self::Error> {
        let ok = self.opts.none_auth && user == USER;
        self.events.push(format!("auth none {ok}"));
        Ok(if ok { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        let ok = user == USER
            && ((self.opts.password && password == PASSWORD)
                || (self.opts.empty_password && password.is_empty()));
        self.events.push(format!("auth password {ok}"));
        Ok(if ok { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _sub: &str,
        response: Option<server::Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        if !self.opts.kbd || user != USER {
            return Ok(Auth::reject());
        }
        match response {
            None => {
                self.kbd_round = 1;
                Ok(Auth::Partial {
                    name: "Vérification".into(),
                    instructions: "Code à usage unique".into(),
                    prompts: vec![("Code : ".into(), false)].into(),
                })
            }
            Some(mut r) => {
                let ok = r.next().map(|b| b.as_ref() == KBD_CODE.as_bytes()).unwrap_or(false);
                self.events.push(format!("auth kbd {ok}"));
                Ok(if ok { Auth::Accept } else { Auth::reject() })
            }
        }
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if !self.opts.open_delay.is_zero() {
            tokio::time::sleep(self.opts.open_delay).await;
        }
        if let Some(reason) = self.opts.refuse_sessions.clone() {
            reply.reject(reason).await;
            return Ok(());
        }
        if self.opts.max_sessions > 0 && self.open_sessions.len() >= self.opts.max_sessions {
            self.events.push("session refusée");
            reply.reject(russh::ChannelOpenFailure::ConnectFailed).await;
            return Ok(());
        }
        self.open_sessions.insert(channel.id());
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    /// 7.1.4 : fermeture ENVOYÉE PAR LE CLIENT : la session ne compte plus (russh
    /// n'appelle pas ce crochet quand le client répond à une fermeture du serveur).
    async fn channel_close(&mut self, channel: ChannelId, _session: &mut Session) -> Result<(), Self::Error> {
        if self.open_sessions.remove(&channel) {
            self.events.push("session fermée");
        }
        self.channels.remove(&channel);
        Ok(())
    }

    /// `direct-tcpip` (ProxyJump, tunnels) : vers 127.0.0.1 UNIQUEMENT.
    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host_to_connect: &str,
        port_to_connect: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        let local = host_to_connect == "127.0.0.1" || host_to_connect == "localhost";
        let port = u16::try_from(port_to_connect).ok().filter(|p| *p > 0);
        self.events.push(format!("direct-tcpip {host_to_connect}:{port_to_connect}"));
        let (true, Some(port)) = (local, port) else {
            reply.reject(russh::ChannelOpenFailure::AdministrativelyProhibited).await;
            return Ok(());
        };
        match TcpStream::connect(("127.0.0.1", port)).await {
            Ok(mut tcp) => {
                self.tcpip_channels.insert(channel.id());
                reply.accept().await;
                tokio::spawn(async move {
                    let mut ch = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut ch, &mut tcp).await;
                });
            }
            Err(_) => reply.reject(russh::ChannelOpenFailure::ConnectFailed).await,
        }
        Ok(())
    }

    async fn pty_request(
        &mut self,
        _channel: ChannelId,
        term: &str,
        cols: u32,
        rows: u32,
        _pw: u32,
        _ph: u32,
        _modes: &[(russh::Pty, u32)],
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.events.push(format!("pty {term} {cols}x{rows}"));
        Ok(())
    }

    async fn env_request(
        &mut self,
        _channel: ChannelId,
        variable_name: &str,
        variable_value: &str,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.events.push(format!("env {variable_name}={variable_value}"));
        Ok(())
    }

    async fn shell_request(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        // russh 0.67 : un canal accepté doit être lu ou lâché (sinon sa file pleine
        // fige la session du serveur) ; le shell de test répond par `data`.
        if self.opts.unread {
            let handle = session.handle();
            tokio::spawn(async move {
                while handle.data(channel, b"TIC\r\n".to_vec()).await.is_ok() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            });
        } else {
            self.channels.remove(&channel);
        }
        if self.opts.early_flood > 0 {
            let mut left = self.opts.early_flood;
            while left > 0 {
                let n = left.min(32 * 1024);
                session.data(channel, vec![b'x'; n])?;
                left -= n;
            }
        }
        if self.opts.server_opens {
            let handle = session.handle();
            let ev = self.events.clone();
            tokio::spawn(async move {
                let r = handle.channel_open_session().await;
                ev.push(format!("ouverture session {}", if r.is_ok() { "acceptée" } else { "refusée" }));
                let r = handle.channel_open_forwarded_tcpip("127.0.0.1", 1, "127.0.0.1", 2).await;
                ev.push(format!(
                    "ouverture forwarded-tcpip {}",
                    if r.is_ok() { "acceptée" } else { "refusée" }
                ));
                let r = handle.channel_open_agent().await;
                ev.push(format!("ouverture agent {}", if r.is_ok() { "acceptée" } else { "refusée" }));
                let r = handle.channel_open_x11("127.0.0.1", 3).await;
                ev.push(format!("ouverture x11 {}", if r.is_ok() { "acceptée" } else { "refusée" }));
            });
        }
        // russh 0.67 regroupe les paquets voisins de même nature : un octet d'erreur
        // standard (ignoré avant la confirmation) les sépare, c'est le pire cas.
        for _ in 0..self.opts.early_tiny {
            session.data(channel, vec![b'x'])?;
            session.extended_data(channel, 1, vec![b'e'])?;
        }
        self.events.push("shell");
        session.channel_success(channel)?;
        session.data(channel, b"bienvenue\r\n$ ".to_vec())?;
        Ok(())
    }

    async fn window_change_request(
        &mut self,
        channel: ChannelId,
        cols: u32,
        rows: u32,
        _pw: u32,
        _ph: u32,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.events.push(format!("resize {cols}x{rows}"));
        session.data(channel, format!("RESIZE {cols}x{rows}\r\n").into_bytes())?;
        Ok(())
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.opts.unread || self.sftp_channels.contains(&channel) || self.tcpip_channels.contains(&channel)
        {
            return Ok(());
        }
        if data.windows(5).any(|w| w == b"flood") {
            let handle = session.handle();
            tokio::spawn(async move {
                let mut sent = 0usize;
                while sent < FLOOD_BYTES {
                    let n = (FLOOD_BYTES - sent).min(32 * 1024);
                    let chunk: Vec<u8> = (sent..sent + n).map(pattern_byte).collect();
                    if handle.data(channel, chunk).await.is_err() {
                        return;
                    }
                    sent += n;
                }
                let _ = handle.data(channel, b"\r\nFIN\r\n".to_vec()).await;
            });
        } else if let Some(n) = std::str::from_utf8(data).ok().and_then(|s| s.strip_prefix("signal ")) {
            // 7.1.5 : `signal nom|message|langue longueur` : un des textes à cette longueur.
            let (which, len) = n.split_once(' ').unwrap();
            let text = |w: &str| if w == which { "S".repeat(len.parse().unwrap()) } else { "x".into() };
            let name = russh::Sig::Custom(text("nom"));
            session.exit_signal_request(channel, name, false, &text("message"), &text("langue"))?;
            session.data(channel, b"apres".to_vec())?;
        } else if data == b"titres" || data == b"titres puis fin" {
            // 7.1.5 : rafale de titres, chacun dans son propre message.
            let handle = session.handle();
            let (count, end) = if data == b"titres" { (3000u32, false) } else { (5, true) };
            tokio::spawn(async move {
                for i in 0..count {
                    let title = format!("\x1b]0;t{i}\x07").into_bytes();
                    if handle.data(channel, title).await.is_err()
                        || handle.extended_data(channel, 7, vec![1]).await.is_err()
                    {
                        return;
                    }
                }
                if end {
                    let _ = handle.close(channel).await;
                }
            });
        } else if data.windows(4).any(|w| w == b"exit") {
            session.exit_status_request(channel, 3)?;
            session.close(channel)?;
        } else {
            session.data(channel, data.to_vec())?;
        }
        Ok(())
    }

    /// `exec` : commandes de test FIXES uniquement (aucun shell réel).
    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let cmd = String::from_utf8_lossy(data).into_owned();
        self.events.push(format!("exec {}", cmd.chars().take(60).collect::<String>()));
        session.channel_success(channel)?;
        let handle = session.handle();
        let hooks = self.opts.exec_hooks.clone();
        tokio::spawn(async move {
            let (out, err, code): (Vec<u8>, Vec<u8>, Option<u32>) = match cmd.as_str() {
                "echo-test" => (b"bonjour\nseconde ligne\n".to_vec(), Vec::new(), Some(0)),
                "exit3" => (Vec::new(), b"erreur\x1b[31m rouge\n".to_vec(), Some(3)),
                "huge" => (vec![b'x'; 1024 * 1024], Vec::new(), Some(0)),
                "silent" => return,
                c => match hooks.run(c) {
                    Some((o, code)) => (o, Vec::new(), Some(code)),
                    None => (Vec::new(), b"commande inconnue\n".to_vec(), Some(127)),
                },
            };
            for chunk in out.chunks(32 * 1024) {
                if handle.data(channel, chunk.to_vec()).await.is_err() {
                    return;
                }
            }
            if !err.is_empty() {
                let _ = handle.extended_data(channel, 1, err).await;
            }
            if let Some(c) = code {
                let _ = handle.exit_status_request(channel, c).await;
            }
            let _ = handle.eof(channel).await;
            let _ = handle.close(channel).await;
        });
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        match (name, self.opts.sftp_root.clone(), self.channels.remove(&channel)) {
            ("sftp", Some(root), Some(ch)) => {
                session.channel_success(channel)?;
                self.sftp_channels.insert(channel);
                let h = sftp_server::FsHandler::new(
                    root,
                    self.opts.sftp_limits,
                    self.events.clone(),
                    self.opts.sftp_hooks.clone(),
                );
                match self.opts.sftp_hooks.fuzz() {
                    None => {
                        tokio::spawn(russh_sftp::server::run(ch.into_stream(), h));
                    }
                    Some(seed) => {
                        // Serveur réel derrière un relais qui altère ses réponses.
                        let (a, b) = tokio::io::duplex(64 * 1024);
                        tokio::spawn(russh_sftp::server::run(a, h));
                        tokio::spawn(sftp_server::fuzz_pump(ch.into_stream(), b, seed));
                    }
                }
            }
            _ => session.channel_failure(channel)?,
        }
        Ok(())
    }
}

/// Relais TCP 127.0.0.1 → serveur : peut geler le trafic (connexion ouverte
/// mais muette) ou tout couper.
pub struct Relay {
    pub port: u16,
    frozen: Arc<AtomicBool>,
    /// 7.1.5 : plus rien n'est LU non plus (les tampons TCP se remplissent).
    stalled: Arc<AtomicBool>,
    cut: Arc<Notify>,
    /// Génération de coupure : une connexion se ferme dès qu'elle change
    /// (un `notify_waiters` seul est perdu pendant une écriture).
    cut_gen: Arc<AtomicU64>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Relay {
    /// `target = None` : serveur muet (accepte et ne répond jamais).
    pub async fn start(target: Option<u16>) -> Relay {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let frozen = Arc::new(AtomicBool::new(false));
        let stalled = Arc::new(AtomicBool::new(false));
        let st = Arc::clone(&stalled);
        let cut = Arc::new(Notify::new());
        let cut_gen = Arc::new(AtomicU64::new(0));
        let (f, c, cf) = (Arc::clone(&frozen), Arc::clone(&cut), Arc::clone(&cut_gen));
        let task = tokio::spawn(async move {
            let mut held = Vec::new();
            loop {
                let Ok((mut a, _)) = listener.accept().await else { break };
                let Some(tp) = target else {
                    held.push(a);
                    continue;
                };
                let Ok(mut b) = TcpStream::connect(("127.0.0.1", tp)).await else { continue };
                let (f, c, cf) = (Arc::clone(&f), Arc::clone(&c), Arc::clone(&cf));
                let st = Arc::clone(&st);
                tokio::spawn(async move {
                    let (mut ar, mut aw) = a.split();
                    let (mut br, mut bw) = b.split();
                    let mut b1 = vec![0u8; 64 * 1024];
                    let mut b2 = vec![0u8; 64 * 1024];
                    let g0 = cf.load(Ordering::SeqCst);
                    while cf.load(Ordering::SeqCst) == g0 {
                        if st.load(Ordering::SeqCst) {
                            c.notified().await;
                            break;
                        }
                        tokio::select! {
                            r = ar.read(&mut b1) => match r {
                                Ok(0) | Err(_) => break,
                                Ok(n) => if !f.load(Ordering::SeqCst) && bw.write_all(&b1[..n]).await.is_err() { break },
                            },
                            r = br.read(&mut b2) => match r {
                                Ok(0) | Err(_) => break,
                                Ok(n) => if !f.load(Ordering::SeqCst) && aw.write_all(&b2[..n]).await.is_err() { break },
                            },
                            _ = c.notified() => break,
                        }
                    }
                });
            }
        });
        Relay { port, frozen, stalled, cut, cut_gen, task }
    }

    pub fn freeze(&self) {
        self.frozen.store(true, Ordering::SeqCst);
    }

    pub fn stall(&self) {
        self.stalled.store(true, Ordering::SeqCst);
    }

    pub fn cut(&self) {
        self.cut_gen.fetch_add(1, Ordering::SeqCst);
        self.cut.notify_waiters();
    }
}

/// Écrit une clé privée (éventuellement chiffrée) au format OpenSSH.
pub fn write_key(dir: &Path, name: &str, passphrase: Option<&str>) -> (PathBuf, PublicKey) {
    let k = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let public = k.public_key().clone();
    let k = match passphrase {
        Some(p) => k.encrypt(&mut rand::rng(), p).unwrap(),
        None => k,
    };
    let p = dir.join(name);
    std::fs::write(&p, k.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
    (p, public)
}

/// Cible de connexion de base vers le serveur de test (aucun agent).
pub fn target(port: u16, ssh_dir: &Path) -> ConnectTarget {
    ConnectTarget {
        alias: "test".into(),
        host: "127.0.0.1".into(),
        port,
        user: USER.into(),
        known_hosts: ssh_dir.join("known_hosts"),
        host_key_name: "127.0.0.1".into(),
        host_key_alias: false,
        known_hosts_extra: Vec::new(),
        unknown_host: UnknownHostPolicy::Ask,
        identity_files: Vec::new(),
        default_identity_files: Vec::new(),
        agent_pipe: None,
        // 7.1.2 : aucun tube d'agent admis par défaut dans les tests.
        #[cfg(windows)]
        agent_pipe_check: |_| false,
        try_pubkey: true,
        try_password: true,
        try_keyboard_interactive: true,
        keepalive: None,
        jumps: Vec::new(),
    }
}

/// Réponses automatiques de l'« utilisateur » pendant les tests.
#[derive(Clone, Default)]
pub struct Answers {
    pub accept_host: bool,
    pub passphrase: Option<String>,
    pub password: Option<String>,
    pub kbd: Option<String>,
    pub stored: Option<String>,
}

/// Lance un « utilisateur » automatique qui répond aux demandes ; renvoie
/// l'émetteur à passer à `connect` et le journal des demandes reçues.
pub fn auto_user(a: Answers) -> (mpsc::Sender<UserRequest>, Events) {
    let (tx, mut rx) = mpsc::channel::<UserRequest>(8);
    let seen = Events::default();
    let s = seen.clone();
    tokio::spawn(async move {
        use sshclient_core::access::StoredDecision;
        use sshclient_core::secret::SecretString;
        use sshclient_core::ssh::SecretKind;
        while let Some(req) = rx.recv().await {
            match req {
                UserRequest::UnknownHost { fingerprint, reply, .. } => {
                    s.push(format!("unknown-host {fingerprint}"));
                    let _ = reply.send(a.accept_host);
                }
                UserRequest::StoredPassphrase { reply, .. } => {
                    s.push("stored");
                    let d = match &a.stored {
                        Some(p) => StoredDecision::Use(SecretString::from_str_copy(p)),
                        None => StoredDecision::PromptInstead,
                    };
                    let _ = reply.send(d);
                }
                UserRequest::Secret { kind, reply } => {
                    let v = match kind {
                        SecretKind::Passphrase { .. } => {
                            s.push("passphrase");
                            a.passphrase.clone()
                        }
                        SecretKind::Password { .. } => {
                            s.push("password");
                            a.password.clone()
                        }
                    };
                    let _ = reply.send(v.map(SecretString::new));
                }
                UserRequest::KeyboardInteractive { prompts, reply, .. } => {
                    s.push(format!("kbd {}", prompts.len()));
                    let _ = reply.send(a.kbd.clone().map(|c| vec![SecretString::new(c)]));
                }
                UserRequest::Banner(b) => s.push(format!("banner {b}")),
            }
        }
    });
    (tx, seen)
}
