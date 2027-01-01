//! Établissement de la connexion : TCP (10 s), handshake + authentification
//! (30 s de temps réseau, hors attente de l'utilisateur), canaux.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use russh::client::{self, DisconnectReason, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::agent::client::AgentClient;
use russh::keys::{Algorithm, HashAlg, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate};
use russh::{kex, ChannelMsg, MethodKind, MethodSet, Preferred};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

use super::budget::TimeBudget;
use super::drain::{Reader, Stream};
use super::shell::ShellChannel;
use super::stall::StallGuard;
use super::{
    ConnError, ConnState, ConnectTarget, Interactor, KbdPrompt, SecretKind, UnknownHostPolicy, UserRequest,
};
use crate::access::StoredDecision;
use crate::display::tr;
use crate::keys::{read_key_file, KeyError};
use crate::known_hosts::{self, HostKeyStatus};
use crate::limits::{
    AGENT_TIMEOUT, CANCEL_GRACE, CHANNEL_CLOSE_TIMEOUT, CHANNEL_OPEN_TIMEOUT, HANDSHAKE_AUTH_TIMEOUT,
    MAX_BANNER_BYTES, MAX_CHANNEL_QUEUE_MESSAGES, MAX_EXIT_SIGNAL_BYTES, MAX_KBD_INTERACTIVE_PROMPTS,
    MAX_KBD_INTERACTIVE_ROUNDS, MAX_PROXY_JUMPS, PROXY_JUMP_TIMEOUT, TCP_CONNECT_TIMEOUT,
};
use crate::ports::FileReplacer;
use crate::secret::SecretString;
use crate::sftp::{Sftp, SftpOptions};
use crate::tr_fmt;

/// Nombre d'essais d'une invite (passphrase, mot de passe).
const PROMPT_ATTEMPTS: u32 = 3;

/// Gestionnaire d'événements russh : vérifie la clé d'hôte, relaie la
/// bannière et signale la déconnexion.
struct ClientHandler {
    target: Arc<ConnectTarget>,
    interactor: Interactor,
    replacer: Arc<dyn FileReplacer>,
    state: watch::Sender<ConnState>,
    /// Détail d'un refus de clé d'hôte (le handshake échoue ensuite).
    failure: Arc<Mutex<Option<ConnError>>>,
    host_key_fp: Arc<Mutex<Option<String>>>,
    /// 7.1.2 : état post-quantique PARTAGÉ par toute la chaîne (sauts et cible).
    kex_pq: KexState,
    /// 7.1.3 : noms négociés par le dernier échange de clés de CETTE connexion.
    names: Arc<Mutex<Option<KexNames>>>,
}

/// 7.1.3 : algorithmes négociés par le dernier échange de clés d'une connexion
/// (onglet « Connexion SSH » des Réglages). Noms seulement, nettoyés et bornés
/// (`sanitize::clean_algo_name`) ; le secret partagé n'est jamais lu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KexNames {
    pub kex: String,
    pub host_key: String,
    pub cipher: String,
    /// Intégrité client → serveur et serveur → client (`none` : chiffrement AEAD).
    pub mac_client: String,
    pub mac_server: String,
}

impl KexNames {
    #[must_use]
    pub fn new(kex: &str, host_key: &str, cipher: &str, mac_client: &str, mac_server: &str) -> Self {
        use crate::sanitize::clean_algo_name as c;
        Self {
            kex: c(kex),
            host_key: c(host_key),
            cipher: c(cipher),
            mac_client: c(mac_client),
            mac_server: c(mac_server),
        }
    }

    /// russh 0.66 négocie un chiffrement par sens : les deux noms s'ils diffèrent.
    #[must_use]
    fn with_server_cipher(mut self, cipher: &str) -> Self {
        let server = crate::sanitize::clean_algo_name(cipher);
        if server != self.cipher {
            self.cipher = format!("{} / {server}", self.cipher);
        }
        self
    }

    /// Intégrité affichée : `None` si elle est assurée par le chiffrement (AEAD :
    /// MAC « none » dans les deux sens), sinon le nom (les deux s'ils diffèrent).
    #[must_use]
    pub fn integrity(&self) -> Option<String> {
        let aead = |m: &str| m == "none";
        if aead(&self.mac_client) && aead(&self.mac_server) {
            None
        } else if self.mac_client == self.mac_server {
            Some(self.mac_client.clone())
        } else {
            Some(format!("{} / {}", self.mac_client, self.mac_server))
        }
    }
}

/// 7.1.2 (audit Ra-1) : échanges de clés post-quantiques de toute une chaîne
/// ProxyJump : `None` = aucun encore ; un seul échange classique (saut, cible ou
/// rééchange) rend `false` pour de bon. Les abonnés sont réveillés à chaque
/// changement (barre d'état recalculée sans minuteur).
type KexState = Arc<watch::Sender<Option<bool>>>;

/// Enregistre un échange de clés négocié (nom seulement) ; `true` si l'état a changé.
fn record_kex(state: &watch::Sender<Option<bool>>, kex: &str) -> bool {
    let pq = is_post_quantum_kex(kex);
    state.send_if_modified(|v| {
        let next = Some(v.unwrap_or(true) && pq);
        let changed = *v != next;
        *v = next;
        changed
    })
}

/// 7.1.2 : échange de clés post-quantique hybride (ML-KEM-768 + X25519) ; tout
/// autre algorithme est « classique ».
#[must_use]
pub fn is_post_quantum_kex(kex: &str) -> bool {
    kex == kex::MLKEM768X25519_SHA256.as_ref()
}

impl ClientHandler {
    fn fail(&self, e: ConnError) -> Result<bool, russh::Error> {
        *self.failure.lock().unwrap_or_else(PoisonError::into_inner) = Some(e);
        Ok(false)
    }

    async fn verify_host_key(&self, key: &PublicKey) -> Result<bool, russh::Error> {
        let t = &self.target;
        let path = t.known_hosts.clone();
        let fp = known_hosts::fingerprint(key);
        let alg = known_hosts::algorithm_name(key);
        *self.host_key_fp.lock().unwrap_or_else(PoisonError::into_inner) = Some(fp.clone());
        let names = known_hosts::lookup_names(&t.host_key_name, t.port, t.host_key_alias);
        // Nom/port d'ÉCRITURE et d'affichage (forme d'OpenSSH).
        let (name, port) = names.first().cloned().unwrap_or_else(|| (t.host_key_name.clone(), t.port));
        let extra = t.known_hosts_extra.clone();
        let k = key.clone();
        let status = tokio::task::spawn_blocking(move || {
            let main = known_hosts::load(&path)?;
            // V7 : fichiers supplémentaires en lecture seule ; illisibles = ignorés (comme OpenSSH).
            let others: Vec<known_hosts::KnownHosts> =
                extra.iter().filter_map(|p| known_hosts::load(p).ok()).collect();
            let mut sets = vec![&main];
            sets.extend(others.iter());
            Ok::<_, known_hosts::KnownHostsError>(known_hosts::check_all(&sets, &names, &k))
        })
        .await
        .map_err(|e| ConnError::KnownHosts(e.to_string()));
        let status = match status {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => return self.fail(ConnError::KnownHosts(e.to_string())),
            Err(e) => return self.fail(e),
        };
        let shown = known_hosts::host_field(&name, port);
        match status {
            HostKeyStatus::Known => Ok(true),
            HostKeyStatus::Revoked => self.fail(ConnError::HostKeyRevoked { host: shown, fingerprint: fp }),
            HostKeyStatus::Changed { expected } => {
                let expected = expected
                    .iter()
                    .map(|k| {
                        tr_fmt!("{} {} (ligne {})", "{} {} (line {})", k.algorithm, k.fingerprint, k.line)
                    })
                    .collect::<Vec<_>>()
                    .join(tr(" ; ", "; "));
                self.fail(ConnError::HostKeyChanged {
                    host: shown,
                    received: format!("{alg} {fp}"),
                    expected,
                })
            }
            HostKeyStatus::Unknown => {
                if t.unknown_host == UnknownHostPolicy::Refuse {
                    return self.fail(ConnError::HostKeyStrict { host: shown, fingerprint: fp });
                }
                match self.interactor.unknown_host(&shown, t.port, &alg, &fp).await {
                    Ok(true) => {}
                    Ok(false) => return self.fail(ConnError::HostKeyNotAccepted),
                    Err(e) => return self.fail(e),
                }
                let path = t.known_hosts.clone();
                let name = name.clone();
                let k = key.clone();
                let replacer = Arc::clone(&self.replacer);
                let saved = tokio::task::spawn_blocking(move || {
                    known_hosts::append(&path, &name, port, &k, replacer.as_ref()).map_err(|e| e.to_string())
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
                match saved {
                    Ok(_) => Ok(true),
                    // Échec fermé : clé acceptée mais non enregistrée → refus.
                    Err(e) => self.fail(ConnError::KnownHosts(tr_fmt!(
                        "enregistrement impossible : {e}",
                        "could not save: {e}"
                    ))),
                }
            }
        }
    }
}

/// Texte du bandeau d'une connexion établie puis perdue.
fn disconnect_message(reason: DisconnectReason<russh::Error>) -> String {
    match reason {
        DisconnectReason::ReceivedDisconnect(info) => {
            // 7.1.5 (audit S-10) : caractères de mise en forme (sens d'écriture) retirés aussi.
            let shown = |c: &char| !c.is_control() && !crate::sanitize::is_format_char(*c);
            let m: String = info.message.chars().filter(shown).take(200).collect();
            if m.is_empty() {
                tr("Déconnecté par le serveur", "Disconnected by the server").to_owned()
            } else {
                tr_fmt!("Déconnecté par le serveur : {m}", "Disconnected by the server: {m}")
            }
        }
        // Session établie : ne vient que d'un rééchange avec une AUTRE clé d'hôte.
        DisconnectReason::Error(russh::Error::UnknownKey) => tr(
            "Connexion coupée : la clé du serveur a changé en cours de session (attaque possible)",
            "Connection dropped: the server key changed during the session (possible attack)",
        )
        .to_owned(),
        DisconnectReason::Error(e) => tr_fmt!("Déconnecté : {e}", "Disconnected: {e}"),
    }
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    /// 7.1.2 : seul le NOM de l'algorithme négocié est lu ; le secret partagé n'est
    /// jamais utilisé, copié ni journalisé. 7.1.3 : noms des 4 algorithmes gardés
    /// (affichage), un rééchange les remplace.
    async fn kex_done(
        &mut self,
        _shared_secret: Option<&[u8]>,
        names: &russh::Names,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        record_kex(&self.kex_pq, names.kex.as_ref());
        let (up, down) = (names.client_cipher.as_ref(), names.server_cipher.as_ref());
        let n = KexNames::new(
            names.kex.as_ref(),
            names.key.as_str(),
            up,
            names.client_mac.as_ref(),
            names.server_mac.as_ref(),
        )
        .with_server_cipher(down);
        *self.names.lock().unwrap_or_else(PoisonError::into_inner) = Some(n);
        Ok(())
    }

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        match key {
            PublicKeyOrCertificate::PublicKey { key, .. } => self.verify_host_key(key).await,
            // Certificats d'hôte non pris en charge : refus (échec fermé).
            _ => self.fail(ConnError::HostCertificate),
        }
    }

    // Rééchange de clés : `check_server_key_rekey` (russh 0.67) garde son comportement
    // par défaut, seule la clé DÉJÀ acceptée est admise, sinon la connexion est coupée.

    // V7 (audit) : AUCUN canal ouvert à l'initiative du serveur n'est accepté
    // (russh 0.65 les accepte par défaut : chaque canal accepté restait dans la
    // table de la session, croissance mémoire sans borne pilotée par un serveur
    // hostile). Sentier ne demande ni redirection distante, ni X11, ni agent.
    async fn server_channel_open_session(
        &mut self,
        _channel: russh::Channel<client::Msg>,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        reply.reject(russh::ChannelOpenFailure::AdministrativelyProhibited).await;
        Ok(())
    }

    async fn server_channel_open_direct_tcpip(
        &mut self,
        _channel: russh::Channel<client::Msg>,
        _host_to_connect: &str,
        _port_to_connect: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        reply.reject(russh::ChannelOpenFailure::AdministrativelyProhibited).await;
        Ok(())
    }

    async fn server_channel_open_direct_streamlocal(
        &mut self,
        _channel: russh::Channel<client::Msg>,
        _socket_path: &str,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        reply.reject(russh::ChannelOpenFailure::AdministrativelyProhibited).await;
        Ok(())
    }

    async fn server_channel_open_x11(
        &mut self,
        _channel: russh::Channel<client::Msg>,
        _originator_address: &str,
        _originator_port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        reply.reject(russh::ChannelOpenFailure::AdministrativelyProhibited).await;
        Ok(())
    }

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        _channel: russh::Channel<client::Msg>,
        _connected_address: &str,
        _connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        reply.reject(russh::ChannelOpenFailure::AdministrativelyProhibited).await;
        Ok(())
    }

    async fn server_channel_open_forwarded_streamlocal(
        &mut self,
        _channel: russh::Channel<client::Msg>,
        _socket_path: &str,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        reply.reject(russh::ChannelOpenFailure::AdministrativelyProhibited).await;
        Ok(())
    }

    async fn server_channel_open_agent_forward(
        &mut self,
        _channel: russh::Channel<client::Msg>,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        reply.reject(russh::ChannelOpenFailure::AdministrativelyProhibited).await;
        Ok(())
    }

    /// 7.1.5 (audit, C-8) : seul message de contrôle portant des textes choisis par le
    /// serveur (jusqu'à 256 Kio), non comptés dans la fenêtre ; Sentier ne s'en sert pas.
    /// Trop longs : connexion coupée (la file en attente reste bornée).
    async fn exit_signal(
        &mut self,
        _channel: russh::ChannelId,
        signal_name: russh::Sig,
        _core_dumped: bool,
        error_message: &str,
        lang_tag: &str,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let name = if let russh::Sig::Custom(n) = &signal_name { n.len() } else { 0 };
        let total = name.saturating_add(error_message.len()).saturating_add(lang_tag.len());
        if total > MAX_EXIT_SIGNAL_BYTES {
            return Err(russh::Error::Inconsistent);
        }
        Ok(())
    }

    async fn auth_banner(&mut self, banner: &str, _session: &mut client::Session) -> Result<(), Self::Error> {
        // V3 B6 : borne en octets sur une frontière de caractère (l'ancien
        // `truncate` paniquait au milieu d'un caractère multioctet).
        let b = crate::sanitize::clean_display(banner, MAX_BANNER_BYTES);
        if !b.trim().is_empty() {
            self.interactor.banner(b);
        }
        Ok(())
    }

    async fn disconnected(&mut self, reason: DisconnectReason<Self::Error>) -> Result<(), Self::Error> {
        let msg = disconnect_message(reason);
        let _ = self.state.send(ConnState::Disconnected(msg));
        Ok(())
    }
}

/// Connexion établie et authentifiée. Les canaux (terminal, SFTP) s'ouvrent
/// sur cette connexion unique.
pub struct Connection {
    handle: Handle<ClientHandler>,
    state: watch::Receiver<ConnState>,
    pub target: Arc<ConnectTarget>,
    pub host_key_fingerprint: String,
    /// Méthode d'authentification réussie (affichage, langue du moment de la connexion).
    pub auth_method: String,
    /// V5.2 : clé IdentityFile qui a réussi (affichage du seul nom de fichier,
    /// sans dépendre du texte traduit de `auth_method`).
    auth_key: Option<PathBuf>,
    /// 7.1.2 : état post-quantique de la chaîne (voir `post_quantum`).
    kex_pq: KexState,
    /// 7.1.3 : algorithmes négociés de CETTE connexion (voir `negotiated`).
    names: Arc<Mutex<Option<KexNames>>>,
    /// Connexions des sauts ProxyJump (gardées vivantes, fermées avec la cible).
    jumps: Vec<Arc<Connection>>,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection").field("alias", &self.target.alias).finish()
    }
}

/// Échanges de clés proposés : ceux de la 7.1.4, dans le même ordre (post-quantique
/// d'abord). Liste explicite : russh 0.67 retire de sa liste par défaut les groupes 15
/// à 18, encore seuls proposés par quelques serveurs anciens ou très restreints.
const KEX_ORDER: &[kex::Name] = &[
    kex::MLKEM768X25519_SHA256,
    kex::CURVE25519,
    kex::CURVE25519_PRE_RFC_8731,
    kex::DH_GEX_SHA256,
    kex::DH_G18_SHA512,
    kex::DH_G17_SHA512,
    kex::DH_G16_SHA512,
    kex::DH_G15_SHA512,
    kex::DH_G14_SHA256,
    kex::EXTENSION_SUPPORT_AS_CLIENT,
    kex::EXTENSION_SUPPORT_AS_SERVER,
    kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
    kex::EXTENSION_OPENSSH_STRICT_KEX_AS_SERVER,
];

/// Algorithmes proposés au serveur (`known` : types de clé déjà connus pour l'hôte).
fn preferred(known: &[String]) -> Preferred {
    Preferred {
        kex: Cow::Borrowed(KEX_ORDER),
        key: Cow::Owned(host_key_preference(known)),
        ..Preferred::DEFAULT
    }
}

/// Algorithmes de clé d'hôte : ed25519 et ECDSA uniquement (V3 : AUCUN
/// algorithme RSA annoncé, RUSTSEC-2023-0071 ; russh les annonce par défaut
/// même sans sa feature `rsa`), ceux déjà connus pour cet hôte en premier
/// (évite un faux « clé différente » quand le serveur a plusieurs types de clés).
fn host_key_preference(known: &[String]) -> Vec<Algorithm> {
    let modern: Vec<Algorithm> =
        Preferred::DEFAULT.key.iter().filter(|a| !matches!(a, Algorithm::Rsa { .. })).cloned().collect();
    let (mut first, rest): (Vec<_>, Vec<_>) =
        modern.into_iter().partition(|a| known.iter().any(|k| k == a.as_str()));
    first.extend(rest);
    first
}

/// Se connecte, vérifie la clé d'hôte et authentifie l'utilisateur.
/// Les questions à l'utilisateur passent par `requests`.
pub async fn connect(
    mut target: ConnectTarget,
    requests: mpsc::Sender<UserRequest>,
    replacer: Arc<dyn FileReplacer>,
) -> Result<Connection, ConnError> {
    let jumps = std::mem::take(&mut target.jumps);
    if jumps.len() > MAX_PROXY_JUMPS {
        return Err(ConnError::Other(tr_fmt!(
            "ProxyJump : {MAX_PROXY_JUMPS} sauts au plus",
            "ProxyJump: {MAX_PROXY_JUMPS} jumps at most"
        )));
    }
    if jumps.iter().any(|j| !j.jumps.is_empty()) {
        return Err(ConnError::Other(
            tr("ProxyJump imbriqué non pris en charge", "nested ProxyJump not supported").into(),
        ));
    }
    // Chaîne : TCP vers le premier saut, puis `direct-tcpip` de saut en saut.
    let mut chain: Vec<Arc<Connection>> = Vec::new();
    let kex: KexState = Arc::new(watch::channel(None).0);
    for (i, hop) in jumps.into_iter().enumerate() {
        let label = tr_fmt!("saut {} ({}:{})", "jump {} ({}:{})", i.saturating_add(1), hop.host, hop.port);
        let conn = match chain.last() {
            None => connect_tcp(hop, requests.clone(), Arc::clone(&replacer), Arc::clone(&kex)).await,
            Some(prev) => {
                let stream = prev.direct_tcpip(&hop.host, hop.port).await?;
                connect_over(Arc::new(hop), stream, requests.clone(), Arc::clone(&replacer), Arc::clone(&kex))
                    .await
            }
        };
        match conn {
            Ok(c) => chain.push(Arc::new(c)),
            Err(e) => {
                close_chain(&chain).await;
                return Err(hop_error(&label, e));
            }
        }
    }
    let r = match chain.last() {
        None => return connect_tcp(target, requests, replacer, kex).await,
        Some(prev) => match prev.direct_tcpip(&target.host, target.port).await {
            Ok(stream) => connect_over(Arc::new(target), stream, requests, replacer, kex).await,
            Err(e) => Err(e),
        },
    };
    match r {
        Ok(mut c) => {
            c.jumps = chain;
            Ok(c)
        }
        Err(e) => {
            close_chain(&chain).await;
            Err(e)
        }
    }
}

/// Erreur d'un saut : les refus de clé d'hôte gardent leur type (messages
/// explicites), les autres sont préfixés par le saut.
fn hop_error(label: &str, e: ConnError) -> ConnError {
    match e {
        ConnError::HostKeyChanged { .. }
        | ConnError::HostKeyRevoked { .. }
        | ConnError::HostKeyStrict { .. }
        | ConnError::HostKeyNotAccepted
        | ConnError::Cancelled => e,
        other => ConnError::Other(tr_fmt!("{label} : {other}", "{label}: {other}")),
    }
}

async fn close_chain(chain: &[Arc<Connection>]) {
    for c in chain.iter().rev() {
        c.disconnect().await;
    }
}

/// Connexion directe (TCP 10 s) puis SSH.
async fn connect_tcp(
    target: ConnectTarget,
    requests: mpsc::Sender<UserRequest>,
    replacer: Arc<dyn FileReplacer>,
    kex_pq: KexState,
) -> Result<Connection, ConnError> {
    let target = Arc::new(target);
    let addr = format!("{}:{}", target.host, target.port);
    // TCP : 10 s.
    let socket = match tokio::time::timeout(TCP_CONNECT_TIMEOUT, tokio::net::TcpStream::connect(&addr)).await
    {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return Err(ConnError::Tcp(addr, e.to_string())),
        Err(_) => return Err(ConnError::Timeout(tr("connexion TCP (10 s)", "TCP connection (10 s)"))),
    };
    let _ = socket.set_nodelay(true);
    connect_over(target, socket, requests, replacer, kex_pq).await
}

/// Négociation SSH, vérification de la clé d'hôte et authentification sur
/// un flux quelconque (socket TCP ou canal `direct-tcpip` d'un saut).
async fn connect_over<S>(
    target: Arc<ConnectTarget>,
    socket: S,
    requests: mpsc::Sender<UserRequest>,
    replacer: Arc<dyn FileReplacer>,
    kex_pq: KexState,
) -> Result<Connection, ConnError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    // Algorithmes connus pour cet hôte (lecture bornée, hors thread asynchrone).
    let kh_path = target.known_hosts.clone();
    let kh_extra = target.known_hosts_extra.clone();
    let kh_names = known_hosts::lookup_names(&target.host_key_name, target.port, target.host_key_alias);
    let known_algs = tokio::task::spawn_blocking(move || {
        let sets: Vec<known_hosts::KnownHosts> = std::iter::once(&kh_path)
            .chain(kh_extra.iter())
            .filter_map(|p| known_hosts::load(p).ok())
            .collect();
        let refs: Vec<&known_hosts::KnownHosts> = sets.iter().collect();
        known_hosts::known_algorithms_all(&refs, &kh_names)
    })
    .await
    .unwrap_or_default();

    // Structure `non_exhaustive` depuis russh 0.66 : champ par champ.
    let mut config = client::Config::default();
    config.inactivity_timeout = None;
    config.keepalive_interval = target.keepalive.map(|(d, _)| d);
    config.keepalive_max = target.keepalive.map(|(_, n)| usize::try_from(n).unwrap_or(3)).unwrap_or(3);
    config.preferred = preferred(&known_algs);
    config.nodelay = true;
    // Audit 7.1.5 (C-2) : les données sont bornées en octets par la fenêtre, ce nombre ne
    // borne que les messages de contrôle, tous petits (voir `exit_signal`). À 100, un
    // canal qui envoie beaucoup sans lire (programme derrière un tunnel) remplissait sa
    // file et figeait toute la connexion.
    config.channel_buffer_size = MAX_CHANNEL_QUEUE_MESSAGES;

    // 7.1.5 (audit S-3) : même délai que les keepalives, qui ne tournent pas pendant une
    // écriture bloquée.
    let socket =
        StallGuard::new(socket, target.keepalive.map(|(d, n)| d.saturating_mul(n.saturating_add(1))));

    let budget = TimeBudget::new(HANDSHAKE_AUTH_TIMEOUT);
    let interactor = Interactor::new(requests, Arc::clone(&budget));
    let (state_tx, state_rx) = watch::channel(ConnState::Connected);
    let failure = Arc::new(Mutex::new(None));
    let fp = Arc::new(Mutex::new(None));
    let names = Arc::new(Mutex::new(None));
    let handler = ClientHandler {
        target: Arc::clone(&target),
        interactor: interactor.clone(),
        replacer,
        state: state_tx,
        failure: Arc::clone(&failure),
        host_key_fp: Arc::clone(&fp),
        kex_pq: Arc::clone(&kex_pq),
        names: Arc::clone(&names),
    };

    let work = async {
        let mut handle = client::connect_stream(Arc::new(config), socket, handler).await.map_err(|e| {
            failure.lock().unwrap_or_else(PoisonError::into_inner).take().unwrap_or_else(|| {
                ConnError::Other(tr_fmt!("échec de la négociation SSH : {e}", "SSH negotiation failed: {e}"))
            })
        })?;
        let method = authenticate(&mut handle, &target, &interactor).await?;
        Ok::<_, ConnError>((handle, method))
    };
    let (handle, (auth_method, auth_key)) = match budget.run(work).await {
        Ok(r) => r?,
        Err(_) => {
            return Err(ConnError::Timeout(tr(
                "négociation et authentification (30 s)",
                "negotiation and authentication (30 s)",
            )))
        }
    };
    let host_key_fingerprint = fp.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default();
    Ok(Connection {
        handle,
        state: state_rx,
        target,
        host_key_fingerprint,
        auth_method,
        auth_key,
        kex_pq,
        names,
        jumps: Vec::new(),
    })
}

fn allowed(methods: &Option<MethodSet>, m: MethodKind) -> bool {
    methods.as_ref().is_none_or(|s| s.contains(&m))
}

/// Ordre : clés IdentityFile (sinon clés par défaut), agent, mot de passe,
/// keyboard-interactive. Renvoie la méthode qui a réussi (texte affiché) et,
/// pour une clé IdentityFile, son chemin.
async fn authenticate(
    handle: &mut Handle<ClientHandler>,
    t: &ConnectTarget,
    ui: &Interactor,
) -> Result<(String, Option<PathBuf>), ConnError> {
    let net = |e: russh::Error| {
        ConnError::Other(tr_fmt!(
            "erreur pendant l'authentification : {e}",
            "error during authentication: {e}"
        ))
    };
    let mut tried: Vec<String> = Vec::new();
    let mut methods: Option<MethodSet> = match handle.authenticate_none(&t.user).await.map_err(net)? {
        client::AuthResult::Success => return Ok(("none".into(), None)),
        client::AuthResult::Failure { remaining_methods, .. } => Some(remaining_methods),
    };

    // 1) et 2) Clés.
    if t.try_pubkey && allowed(&methods, MethodKind::PublicKey) {
        let files = if t.identity_files.is_empty() { &t.default_identity_files } else { &t.identity_files };
        for path in files {
            match try_key_file(handle, t, ui, path).await? {
                KeyAttempt::Success => {
                    let m = tr_fmt!("clé {}", "key {}", path.display());
                    return Ok((m, Some(path.clone())));
                }
                KeyAttempt::Rejected(m) => {
                    tried.push(m);
                }
                KeyAttempt::Failed(m) => tried.push(m),
            }
            if handle.is_closed() {
                return Err(ConnError::Other(
                    tr(
                        "connexion fermée par le serveur pendant l'authentification",
                        "connection closed by the server during authentication",
                    )
                    .into(),
                ));
            }
        }
    }

    // 3) Agent OpenSSH (pipe nommé), ignoré s'il est absent.
    if t.try_pubkey && allowed(&methods, MethodKind::PublicKey) {
        if let Some(pipe) = &t.agent_pipe {
            if let Some(m) = try_agent(handle, t, pipe, &mut tried).await? {
                return Ok((m, None));
            }
        }
    }

    // 4) Mot de passe (invite masquée, jamais stocké).
    if t.try_password && allowed(&methods, MethodKind::Password) {
        for attempt in 0..PROMPT_ATTEMPTS {
            let kind =
                SecretKind::Password { user: t.user.clone(), host: t.host.clone(), retry: attempt > 0 };
            let Some(pw) = ui.secret(kind).await? else { break };
            match handle.authenticate_password(&t.user, pw.expose()).await.map_err(net)? {
                client::AuthResult::Success => return Ok((tr("mot de passe", "password").into(), None)),
                client::AuthResult::Failure { remaining_methods, .. } => {
                    tried.push(tr("mot de passe refusé", "password rejected").into());
                    methods = Some(remaining_methods);
                    if !allowed(&methods, MethodKind::Password) {
                        break;
                    }
                }
            }
        }
    }

    // 5) keyboard-interactive.
    if t.try_keyboard_interactive && allowed(&methods, MethodKind::KeyboardInteractive) {
        let mut resp =
            handle.authenticate_keyboard_interactive_start(&t.user, None::<String>).await.map_err(net)?;
        let mut rounds = 0u32;
        loop {
            match resp {
                KeyboardInteractiveAuthResponse::Success => return Ok(("keyboard-interactive".into(), None)),
                KeyboardInteractiveAuthResponse::Failure { .. } => {
                    tried.push(tr("keyboard-interactive refusé", "keyboard-interactive rejected").into());
                    break;
                }
                KeyboardInteractiveAuthResponse::InfoRequest { name, instructions, prompts } => {
                    rounds = rounds.saturating_add(1);
                    if rounds > MAX_KBD_INTERACTIVE_ROUNDS || prompts.len() > MAX_KBD_INTERACTIVE_PROMPTS {
                        tried.push(
                            tr(
                                "keyboard-interactive : trop de questions",
                                "keyboard-interactive: too many prompts",
                            )
                            .into(),
                        );
                        break;
                    }
                    let clean = |s: &str| crate::sanitize::clean_display(s, 2048);
                    let answers = if prompts.is_empty() {
                        Vec::new()
                    } else {
                        let ps = prompts
                            .iter()
                            .map(|p| KbdPrompt { text: clean(&p.prompt), echo: p.echo })
                            .collect();
                        match ui.keyboard_interactive(clean(&name), clean(&instructions), ps).await? {
                            Some(a) => a,
                            None => break,
                        }
                    };
                    // Les réponses partent dans des `String` (API russh) : effacées
                    // par `SecretString` côté appelant ; copies limitées à cet envoi.
                    let plain: Vec<String> = answers.iter().map(|a| a.expose().to_owned()).collect();
                    resp = handle.authenticate_keyboard_interactive_respond(plain).await.map_err(net)?;
                }
            }
        }
    }

    if tried.is_empty() {
        tried.push(
            tr("aucune méthode d'authentification disponible", "no authentication method available").into(),
        );
    }
    Err(ConnError::Auth(tried.join(tr(" ; ", "; "))))
}

/// Refus venant de la passphrase stockée : jamais présenté comme un refus du serveur.
fn stored_cancel(m: String) -> ConnError {
    ConnError::Other(m)
}

enum KeyAttempt {
    Success,
    Rejected(String),
    Failed(String),
}

/// Essaie une clé : passphrase stockée (après vérification F3), sinon
/// invite masquée. La clé déchiffrée est détruite (effacée) dès la fin.
async fn try_key_file(
    handle: &mut Handle<ClientHandler>,
    t: &ConnectTarget,
    ui: &Interactor,
    path: &Path,
) -> Result<KeyAttempt, ConnError> {
    let p = path.to_path_buf();
    let kf = match tokio::task::spawn_blocking(move || read_key_file(&p)).await {
        Ok(Ok(k)) => k,
        Ok(Err(KeyError::NotFound(_))) => {
            return Ok(KeyAttempt::Failed(tr_fmt!("{} introuvable", "{} not found", path.display())))
        }
        Ok(Err(e)) => return Ok(KeyAttempt::Failed(tr_fmt!("{} : {e}", "{}: {e}", path.display()))),
        Err(e) => return Ok(KeyAttempt::Failed(e.to_string())),
    };
    let name = path.display().to_string();
    let key = if !kf.encrypted {
        match kf.decode(None) {
            Ok(k) => k,
            Err(e) => return Ok(KeyAttempt::Failed(tr_fmt!("{name} : {e}", "{name}: {e}"))),
        }
    } else {
        let mut decoded = None;
        match ui.stored_passphrase(path.to_path_buf()).await? {
            StoredDecision::Use(pp) => match kf.decode(Some(&pp)) {
                Ok(k) => decoded = Some(k),
                Err(KeyError::Rsa) => {
                    return Ok(KeyAttempt::Failed(tr_fmt!("{name} : {}", "{name}: {}", KeyError::Rsa)))
                }
                Err(_) => {
                    ui.banner(tr_fmt!(
                        "La passphrase stockée de {name} est incorrecte : saisissez-la.",
                        "The stored passphrase for {name} is incorrect: enter it."
                    ));
                }
            },
            StoredDecision::PromptInstead => {}
            // 7.1.4 : annulation de l'utilisateur ou trois échecs Windows : le texte
            // dit déjà ce qui s'est passé (avant : « authentification refusée
            // (Connexion annulée.) », retour de test du 2026-12-22).
            StoredDecision::Cancel(m) => return Err(stored_cancel(m)),
        }
        let mut attempt = 0;
        while decoded.is_none() && attempt < PROMPT_ATTEMPTS {
            let kind = SecretKind::Passphrase { key: path.to_path_buf(), retry: attempt > 0 };
            let Some(pp): Option<SecretString> = ui.secret(kind).await? else { break };
            match kf.decode(Some(&pp)) {
                Ok(k) => decoded = Some(k),
                Err(KeyError::Rsa) => {
                    return Ok(KeyAttempt::Failed(tr_fmt!("{name} : {}", "{name}: {}", KeyError::Rsa)))
                }
                Err(_) => {}
            }
            attempt += 1;
        }
        match decoded {
            Some(k) => k,
            None => {
                return Ok(KeyAttempt::Failed(tr_fmt!(
                    "{name} : clé non déchiffrée",
                    "{name}: key not decrypted"
                )))
            }
        }
    };
    drop(kf);
    // Défense en profondeur : `read_key_file`/`decode` refusent déjà RSA.
    if key.algorithm().is_rsa() {
        return Ok(KeyAttempt::Failed(tr_fmt!("{name} : {}", "{name}: {}", KeyError::Rsa)));
    }
    let key = PrivateKeyWithHashAlg::new(Arc::new(key), None);
    let r = handle.authenticate_publickey(&t.user, key).await.map_err(|e| {
        ConnError::Other(tr_fmt!(
            "erreur pendant l'authentification : {e}",
            "error during authentication: {e}"
        ))
    })?;
    Ok(if r.success() {
        KeyAttempt::Success
    } else {
        KeyAttempt::Rejected(tr_fmt!("{name} refusée", "{name} rejected"))
    })
}

async fn try_agent(
    handle: &mut Handle<ClientHandler>,
    t: &ConnectTarget,
    pipe: &str,
    tried: &mut Vec<String>,
) -> Result<Option<String>, ConnError> {
    let mut agent = match tokio::time::timeout(AGENT_TIMEOUT, connect_agent(pipe, t)).await {
        Ok(Ok(Some(a))) => a,
        // 7.1.2 (audit Rb-4) : tube détenu par un autre compte : ignoré ET signalé.
        Ok(Ok(None)) => {
            tried.push(
                tr(
                    "agent ignoré : son canal appartient à un autre compte Windows",
                    "agent ignored: its channel belongs to another Windows account",
                )
                .into(),
            );
            return Ok(None);
        }
        // Agent absent ou injoignable : ignoré.
        _ => return Ok(None),
    };
    let ids = match tokio::time::timeout(AGENT_TIMEOUT, agent.request_identities()).await {
        Ok(Ok(ids)) => ids,
        _ => return Ok(None),
    };
    for id in ids.into_iter().take(32) {
        let russh::keys::agent::AgentIdentity::PublicKey { key, comment } = id else { continue };
        // V3 : clés RSA de l'agent jamais proposées (aucun algorithme RSA annoncé).
        if key.algorithm().is_rsa() {
            tried.push(
                tr(
                    "clé RSA de l'agent ignorée (non prise en charge)",
                    "agent RSA key ignored (not supported)",
                )
                .into(),
            );
            continue;
        }
        let fut = handle.authenticate_publickey_with(&t.user, key, None::<HashAlg>, &mut agent);
        match tokio::time::timeout(AGENT_TIMEOUT, fut).await {
            // 7.1.2 (audit Rb-8) : commentaire fourni par l'agent = texte non fiable.
            Ok(Ok(r)) if r.success() => {
                return Ok(Some(format!("agent ({})", crate::sanitize::clean_display(&comment, 64))))
            }
            Ok(Ok(_)) => {
                let comment = crate::sanitize::clean_display(&comment, 64);
                tried.push(tr_fmt!("clé de l'agent {comment} refusée", "agent key {comment} rejected"))
            }
            _ => tried.push(tr("agent : signature impossible", "agent: could not sign").into()),
        }
    }
    Ok(None)
}

/// 7.1.4 : erreur d'ouverture d'un canal « session ». Refus faute de place
/// (`ConnectFailed`, `ResourceShortage`) : erreur typée `SessionRefused` (une
/// autre connexion peut l'accepter) ; tout autre refus (dont « interdit par
/// l'administrateur ») reste une erreur de canal ordinaire.
fn open_error(e: russh::Error) -> ConnError {
    use russh::ChannelOpenFailure as F;
    let full = matches!(e, russh::Error::ChannelOpenFailure(F::ConnectFailed | F::ResourceShortage));
    if full {
        ConnError::SessionRefused(e.to_string())
    } else {
        ConnError::Channel(e.to_string())
    }
}

/// 7.1.4 : ferme un canal « session » abandonné avant d'être confié à son
/// propriétaire (erreur, délai dépassé, annulation). Sans cela le serveur garde
/// la session ouverte : OpenSSH en accepte `MaxSessions` (10 par défaut) par
/// connexion, puis refuse toute nouvelle vue (`ConnectFailed`).
///
/// Tâche détachée (l'appelant n'attend pas) : EOF, puis fermeture du serveur
/// attendue au plus `CHANNEL_CLOSE_TIMEOUT` (russh y répond et libère tout ; le
/// canal est LU pendant ce temps, rien ne s'accumule), sinon CHANNEL_CLOSE.
/// Fermer avant le serveur laisse ~1 Kio dans russh (0.65 à 0.67) jusqu'à la fin de la
/// connexion (voir `pipe.rs`) : seulement si le serveur ne ferme pas à l'EOF.
pub(crate) fn close_abandoned(ch: russh::Channel<russh::client::Msg>) {
    tokio::spawn(async move {
        let (reader, writer) = ch.split();
        let mut reader = Reader(reader);
        let _ = tokio::time::timeout(CHANNEL_CLOSE_TIMEOUT, writer.eof()).await;
        let by_server = async {
            while let Some(m) = reader.wait().await {
                if matches!(m, ChannelMsg::Close) {
                    break;
                }
            }
        };
        if tokio::time::timeout(CHANNEL_CLOSE_TIMEOUT, by_server).await.is_err() {
            let _ = tokio::time::timeout(CHANNEL_CLOSE_TIMEOUT, writer.close()).await;
        }
    });
}

impl Connection {
    /// 7.1.2 : `true` seulement si TOUS les échanges de clés de la chaîne (sauts,
    /// cible, rééchanges compris) ont été `mlkem768x25519-sha256`. Lu à chaque appel.
    #[must_use]
    pub fn post_quantum(&self) -> bool {
        *self.kex_pq.borrow() == Some(true)
    }

    /// 7.1.3 : algorithmes du dernier échange de clés de la connexion CIBLE (copie
    /// des noms ; `None` avant tout échange).
    #[must_use]
    pub fn negotiated(&self) -> Option<KexNames> {
        self.names.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// 7.1.2 : réveillé à chaque changement de `post_quantum` (rééchange classique).
    #[must_use]
    pub fn kex_changes(&self) -> watch::Receiver<Option<bool>> {
        self.kex_pq.subscribe()
    }

    pub fn state(&self) -> watch::Receiver<ConnState> {
        self.state.clone()
    }

    pub fn is_closed(&self) -> bool {
        self.handle.is_closed() || matches!(*self.state.borrow(), ConnState::Disconnected(_))
    }

    /// 7.1.4 (audit) : ouvre un canal « session » avant `deadline`, annulable.
    /// Abandonnée (délai ou annulation) alors que le serveur n'a pas encore
    /// répondu, l'ouverture est encore attendue au plus `CANCEL_GRACE` : un canal
    /// confirmé entre-temps est fermé (russh 0.65 le créerait sinon sans
    /// destinataire, et la session resterait ouverte sur le serveur).
    pub(crate) async fn open_session_until(
        &self,
        deadline: tokio::time::Instant,
        cancel: &CancellationToken,
        timed_out: impl FnOnce() -> ConnError,
    ) -> Result<russh::Channel<russh::client::Msg>, ConnError> {
        // Déjà annulé : RIEN n'est envoyé (le délai de grâce ne concerne qu'une
        // ouverture réellement demandée au serveur).
        if cancel.is_cancelled() {
            return Err(ConnError::Cancelled);
        }
        let open = self.handle.channel_open_session();
        tokio::pin!(open);
        let abandoned = tokio::select! {
            biased;
            () = cancel.cancelled() => ConnError::Cancelled,
            r = tokio::time::timeout_at(deadline, &mut open) => match r {
                Ok(r) => return r.map_err(open_error),
                Err(_) => timed_out(),
            },
        };
        if let Ok(Ok(ch)) = tokio::time::timeout(CANCEL_GRACE, &mut open).await {
            close_abandoned(ch);
        }
        Err(abandoned)
    }

    /// Ouvre un shell avec PTY `xterm-256color` et annonce `COLORTERM=truecolor`.
    pub async fn open_shell(&self, cols: u16, rows: u16) -> Result<ShellChannel, ConnError> {
        let deadline = tokio::time::Instant::now() + CHANNEL_OPEN_TIMEOUT;
        let timed_out =
            || ConnError::Timeout(tr("ouverture du terminal (30 s)", "opening the terminal (30 s)"));
        let mut ch = self.open_session_until(deadline, &CancellationToken::new(), timed_out).await?;
        let setup = async {
            ch.request_pty(false, "xterm-256color", u32::from(cols), u32::from(rows), 0, 0, &[])
                .await
                .map_err(|e| ConnError::Channel(e.to_string()))?;
            // Le rendu accepte le 24 bits (`Color::Spec`). Sans réponse demandée : un
            // serveur qui refuse (OpenSSH : `AcceptEnv` sans `COLORTERM`) l'ignore et la
            // session continue ; une erreur d'envoi (canal fermé) ressort à `request_shell`.
            let _ = ch.set_env(false, "COLORTERM", "truecolor").await;
            ch.request_shell(true).await.map_err(|e| ConnError::Channel(e.to_string()))?;
            ShellChannel::confirm(&mut ch).await
        };
        match tokio::time::timeout_at(deadline, setup).await {
            Ok(Ok(early)) => Ok(ShellChannel::from_confirmed(ch, early)),
            Ok(Err(e)) => {
                close_abandoned(ch);
                Err(e)
            }
            Err(_) => {
                close_abandoned(ch);
                Err(timed_out())
            }
        }
    }

    /// Ouvre le sous-système SFTP (réglages par défaut).
    pub async fn open_sftp(&self) -> Result<Sftp, ConnError> {
        self.open_sftp_with(SftpOptions::default()).await
    }

    /// Ouvre le sous-système SFTP : négocie les extensions et en déduit
    /// la taille des blocs et le pipeline des transferts.
    pub async fn open_sftp_with(&self, opts: SftpOptions) -> Result<Sftp, ConnError> {
        let deadline = tokio::time::Instant::now() + CHANNEL_OPEN_TIMEOUT;
        let timed_out = || ConnError::Timeout(tr("ouverture SFTP (30 s)", "opening SFTP (30 s)"));
        let mut ch = self.open_session_until(deadline, &CancellationToken::new(), timed_out).await?;
        let subsystem = async {
            ch.request_subsystem(true, "sftp").await.map_err(|e| ConnError::Channel(e.to_string()))?;
            loop {
                match ch.wait().await {
                    Some(ChannelMsg::Success) => return Ok(()),
                    Some(ChannelMsg::Failure) | Some(ChannelMsg::Close) | None => {
                        return Err(ConnError::Channel(
                            tr(
                                "sous-système SFTP refusé par le serveur",
                                "SFTP subsystem refused by the server",
                            )
                            .into(),
                        ))
                    }
                    Some(_) => {}
                }
            }
        };
        match tokio::time::timeout_at(deadline, subsystem).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                close_abandoned(ch);
                return Err(e);
            }
            Err(_) => {
                close_abandoned(ch);
                return Err(timed_out());
            }
        }
        // Au-delà, le flux ferme le canal quand il est abandonné (échec ou délai
        // de l'initialisation SFTP compris : `RawSftpSession` se ferme en Drop).
        tokio::time::timeout_at(deadline, Sftp::new(Stream(ch.into_stream()), opts))
            .await
            .map_err(|_| timed_out())?
            .map_err(|e| ConnError::Channel(tr_fmt!("SFTP : {e}", "SFTP: {e}")))
    }

    /// 7.1.5 (audit S-3) : borné, la file d'une connexion figée peut être pleine.
    pub async fn disconnect(&self) {
        // Fermeture en cascade : la cible, puis les sauts du plus proche au plus lointain.
        for h in std::iter::once(&self.handle).chain(self.jumps.iter().rev().map(|j| &j.handle)) {
            let bye = h.disconnect(russh::Disconnect::ByApplication, "fermeture", "fr");
            let _ = tokio::time::timeout(CHANNEL_CLOSE_TIMEOUT, bye).await;
        }
    }

    /// Sauts encore ouverts.
    pub fn jumps_alive(&self) -> usize {
        self.jumps.iter().filter(|j| !j.is_closed()).count()
    }

    /// V5.2 : méthode d'authentification pour la barre d'état : pour une clé,
    /// son seul nom de fichier (« clé id_ed25519 » / « key id_ed25519 »),
    /// jamais le chemin complet ; sinon `auth_method`.
    pub fn auth_method_short(&self) -> String {
        match &self.auth_key {
            Some(p) => {
                let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                tr_fmt!("clé {n}", "key {n}")
            }
            None => self.auth_method.clone(),
        }
    }

    /// Nombre de sauts ProxyJump de cette connexion.
    pub fn jump_count(&self) -> usize {
        self.jumps.len()
    }

    /// Canal `direct-tcpip` vers `host:port` (vu du serveur), en flux (ProxyJump, tunnels).
    pub async fn direct_tcpip(&self, host: &str, port: u16) -> Result<tokio::io::DuplexStream, ConnError> {
        let open = self.handle.channel_open_direct_tcpip(host, u32::from(port), "127.0.0.1", 0);
        match tokio::time::timeout(PROXY_JUMP_TIMEOUT, open).await {
            Ok(Ok(ch)) => Ok(super::pipe::channel_duplex(ch)),
            Ok(Err(e)) => Err(ConnError::Channel(tr_fmt!(
                "direct-tcpip vers {host}:{port} refusé : {e}",
                "direct-tcpip to {host}:{port} refused: {e}"
            ))),
            Err(_) => {
                Err(ConnError::Timeout(tr("ouverture direct-tcpip (30 s)", "opening direct-tcpip (30 s)")))
            }
        }
    }
}

/// Chemin du pipe de l'agent OpenSSH pour Windows.
pub const OPENSSH_AGENT_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";

/// 7.1.2 (audit Rb-4) : propriétaires admis du tube de l'agent : le compte
/// courant (agent tiers lancé par l'utilisateur), LocalSystem (service
/// `ssh-agent` d'OpenSSH) ou Administrateurs. Un AUTRE compte local pourrait
/// créer ce tube avant l'agent et se faire passer pour lui (menace 5). Pur.
#[must_use]
pub fn agent_pipe_owner_trusted(owner_sid: &str, current_user_sid: &str) -> bool {
    !owner_sid.is_empty()
        && (owner_sid == current_user_sid || owner_sid == "S-1-5-18" || owner_sid == "S-1-5-32-544")
}

/// 7.1.2 : SEULE fonction de connexion à l'agent : pipe nommé sous Windows,
/// socket Unix sous Unix. `Ok(None)` = tube refusé par le contrôle (Rb-4).
/// Délai (`AGENT_TIMEOUT`) et bornes : appelant.
#[cfg(windows)]
async fn connect_agent(
    endpoint: &str,
    t: &ConnectTarget,
) -> Result<Option<AgentClient<impl AsyncRead + AsyncWrite + Send + Unpin>>, russh::keys::Error> {
    // Comme `AgentClient::connect_named_pipe`, mais le tube est contrôlé AVANT
    // le moindre échange (aucune identité demandée, aucun nom d'utilisateur envoyé).
    const ERROR_PIPE_BUSY: i32 = 231;
    let pipe = loop {
        match tokio::net::windows::named_pipe::ClientOptions::new().open(endpoint) {
            Ok(p) => break p,
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {}
            Err(e) => return Err(e.into()),
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    if !(t.agent_pipe_check)(&pipe) {
        return Ok(None);
    }
    Ok(Some(AgentClient::connect(pipe)))
}

/// 7.1.2 : voir la variante Windows (socket Unix : contrôle du propriétaire à
/// prévoir en 7.1.6, REPRISE section 9).
#[cfg(unix)]
async fn connect_agent(
    endpoint: &str,
    _t: &ConnectTarget,
) -> Result<Option<AgentClient<impl AsyncRead + AsyncWrite + Send + Unpin>>, russh::keys::Error> {
    AgentClient::connect_uds(endpoint).await.map(Some)
}

/// 7.1.2 : point d'accès par défaut de l'agent : le pipe OpenSSH sous Windows.
#[cfg(windows)]
#[must_use]
pub fn default_agent_endpoint() -> Option<String> {
    Some(OPENSSH_AGENT_PIPE.to_owned())
}

/// 7.1.2 : point d'accès par défaut de l'agent sous Unix : `SSH_AUTH_SOCK`
/// (absent, vide, non UTF-8 ou plus long que `MAX_PATH_BYTES` = pas d'agent).
#[cfg(unix)]
#[must_use]
pub fn default_agent_endpoint() -> Option<String> {
    agent_endpoint_from_env(std::env::var("SSH_AUTH_SOCK").ok())
}

/// Partie pure de `default_agent_endpoint` (Unix) : valeur de `SSH_AUTH_SOCK`.
#[cfg(any(unix, test))]
fn agent_endpoint_from_env(v: Option<String>) -> Option<String> {
    v.filter(|s| !s.is_empty() && s.len() <= crate::limits::MAX_PATH_BYTES)
}

#[cfg(test)]
mod tests {

    /// 7.1.4 : annuler la vérification Windows (ou trois échecs) n'est pas un refus
    /// d'authentification du serveur (avant : « authentification refusée (Connexion
    /// annulée.) »).
    #[test]
    fn v714_stored_cancel_is_not_auth_refused() {
        let e = stored_cancel("Connexion annulée.".into());
        assert!(!matches!(e, ConnError::Auth(_)));
        assert_eq!(e.to_string(), "Connexion annulée.");
    }
    use super::*;

    /// V3 B1 : aucun algorithme RSA annoncé, même si l'hôte est connu en RSA.
    #[test]
    fn host_key_preference_never_announces_rsa() {
        for known in [vec![], vec!["ssh-rsa".to_owned()], vec!["ecdsa-sha2-nistp256".to_owned()]] {
            let prefs = host_key_preference(&known);
            assert!(!prefs.is_empty());
            assert!(prefs.iter().all(|a| !matches!(a, Algorithm::Rsa { .. })), "{prefs:?}");
            assert!(prefs.iter().all(|a| !a.as_str().contains("rsa")), "{prefs:?}");
        }
        let prefs = host_key_preference(&["ecdsa-sha2-nistp256".to_owned()]);
        assert_eq!(prefs.first().map(|a| a.as_str()), Some("ecdsa-sha2-nistp256"));
    }

    /// 7.1.5 : mêmes algorithmes proposés qu'en 7.1.4 malgré les options et la nouvelle
    /// liste par défaut de russh 0.67 (post-quantique compris) ; aucun RSA, SHA-1 ni CBC.
    #[test]
    fn v715_offered_algorithms_are_those_of_714() {
        fn names<T: AsRef<str>>(l: &[T]) -> Vec<&str> {
            l.iter().map(AsRef::as_ref).collect()
        }
        let p = preferred(&[]);
        assert_eq!(
            names(&p.kex),
            [
                "mlkem768x25519-sha256",
                "curve25519-sha256",
                "curve25519-sha256@libssh.org",
                "diffie-hellman-group-exchange-sha256",
                "diffie-hellman-group18-sha512",
                "diffie-hellman-group17-sha512",
                "diffie-hellman-group16-sha512",
                "diffie-hellman-group15-sha512",
                "diffie-hellman-group14-sha256",
                "ext-info-c",
                "ext-info-s",
                "kex-strict-c-v00@openssh.com",
                "kex-strict-s-v00@openssh.com",
            ]
        );
        let keys: Vec<&str> = p.key.iter().map(Algorithm::as_str).collect();
        assert_eq!(
            keys,
            ["ssh-ed25519", "ecdsa-sha2-nistp256", "ecdsa-sha2-nistp384", "ecdsa-sha2-nistp521"]
        );
        assert!(p.host_key_certificates.is_empty());
        assert_eq!(
            names(&p.cipher),
            [
                "chacha20-poly1305@openssh.com",
                "aes256-gcm@openssh.com",
                "aes256-ctr",
                "aes192-ctr",
                "aes128-ctr",
            ]
        );
        assert_eq!(
            names(&p.mac),
            [
                "hmac-sha2-512-etm@openssh.com",
                "hmac-sha2-256-etm@openssh.com",
                "hmac-sha2-512",
                "hmac-sha2-256",
            ]
        );
        assert_eq!(names(&p.compression), ["none"]);
    }

    /// 7.1.2 (audit Rb-4) : seuls le compte courant, LocalSystem et
    /// Administrateurs peuvent détenir le tube de l'agent ; tout autre compte
    /// (ou un propriétaire illisible) est refusé.
    #[test]
    fn v712_agent_pipe_owner_trusted() {
        let me = "S-1-5-21-1-2-3-1001";
        for ok in [me, "S-1-5-18", "S-1-5-32-544"] {
            assert!(agent_pipe_owner_trusted(ok, me), "{ok}");
        }
        for bad in ["S-1-5-21-1-2-3-1002", "S-1-5-32-545", "S-1-1-0", "S-1-5-19", "S-1-5-20", ""] {
            assert!(!agent_pipe_owner_trusted(bad, me), "{bad}");
        }
        assert!(!agent_pipe_owner_trusted("", ""), "propriétaire et compte illisibles");
    }

    /// 7.1.2 (audit Ra-1) : un échange classique APRÈS un échange post-quantique
    /// (rééchange, ou saut puis cible) rend la chaîne classique pour de bon et
    /// réveille les abonnés ; avant le correctif, l'état était figé à la connexion.
    #[test]
    fn v712_kex_downgrade_is_reported() {
        let (tx, mut rx) = watch::channel(None);
        assert!(record_kex(&tx, "mlkem768x25519-sha256"));
        assert_eq!(*rx.borrow_and_update(), Some(true));
        assert!(!record_kex(&tx, "mlkem768x25519-sha256"), "rééchange PQ : inchangé");
        assert!(!rx.has_changed().unwrap());
        assert!(record_kex(&tx, "curve25519-sha256"), "rééchange classique : signalé");
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow_and_update(), Some(false));
        assert!(!record_kex(&tx, "mlkem768x25519-sha256"), "jamais redevenu post-quantique");
        assert_eq!(*tx.borrow(), Some(false));
    }

    #[test]
    fn v715_changed_host_key_has_its_own_message() {
        let m = disconnect_message(DisconnectReason::Error(russh::Error::UnknownKey));
        assert!(m.contains("clé du serveur a changé"), "{m}");
        let m = disconnect_message(DisconnectReason::Error(russh::Error::HUP));
        assert!(m.starts_with("Déconnecté : "), "{m}");
    }

    /// 7.1.2 G : seul `mlkem768x25519-sha256` est post-quantique.
    #[test]
    fn v713_kex_names_integrity_and_cleaning() {
        // 7.1.5 (audit) : chiffrement différent par sens, séparateur conservé.
        let two = |a, b| KexNames::new("k", "h", a, "none", "none").with_server_cipher(b).cipher;
        assert_eq!(two("aes256-ctr", "aes256-ctr"), "aes256-ctr");
        assert_eq!(two("aes256-ctr", "x\u{1b}y z"), "aes256-ctr / xyz");
        let n = KexNames::new(
            "mlkem768x25519-sha256",
            "ssh-ed25519",
            "chacha20-poly1305@openssh.com",
            "none",
            "none",
        );
        assert_eq!(n.integrity(), None, "AEAD : intégrité assurée par le chiffrement");
        let n = KexNames::new(
            "k",
            "h",
            "aes256-ctr",
            "hmac-sha2-256-etm@openssh.com",
            "hmac-sha2-256-etm@openssh.com",
        );
        assert_eq!(n.integrity().as_deref(), Some("hmac-sha2-256-etm@openssh.com"));
        let n = KexNames::new("k", "h", "aes256-ctr", "hmac-sha2-256", "hmac-sha2-512");
        assert_eq!(n.integrity().as_deref(), Some("hmac-sha2-256 / hmac-sha2-512"));
        // « none » d'un seul côté n'est jamais présenté comme AEAD.
        let n = KexNames::new("k", "h", "c", "none", "hmac-sha2-256");
        assert_eq!(n.integrity().as_deref(), Some("none / hmac-sha2-256"));
        // Noms hostiles nettoyés à la construction.
        let n = KexNames::new("k\u{1b}]0;x\u{7}", "\u{202E}h", "", "m\r\n", &"z".repeat(500));
        assert_eq!((n.kex.as_str(), n.host_key.as_str(), n.cipher.as_str()), ("k]0;x", "h", "?"));
        assert_eq!(n.mac_client, "m");
        assert_eq!(n.mac_server.len(), crate::limits::MAX_ALGO_NAME_BYTES);
    }

    #[test]
    fn v712_post_quantum_kex_names() {
        assert!(is_post_quantum_kex("mlkem768x25519-sha256"));
        for classic in ["curve25519-sha256", "curve25519-sha256@libssh.org", "ecdh-sha2-nistp256", ""] {
            assert!(!is_post_quantum_kex(classic), "{classic}");
        }
        assert!(!is_post_quantum_kex("MLKEM768X25519-SHA256"));
    }

    /// 7.1.2 D : `SSH_AUTH_SOCK` absent, vide ou trop long = pas d'agent.
    #[test]
    fn v712_agent_endpoint_from_env() {
        use crate::limits::MAX_PATH_BYTES;
        assert_eq!(agent_endpoint_from_env(None), None);
        assert_eq!(agent_endpoint_from_env(Some(String::new())), None);
        assert_eq!(agent_endpoint_from_env(Some("a".repeat(MAX_PATH_BYTES + 1))), None);
        let p = "/tmp/agent.sock".to_owned();
        assert_eq!(agent_endpoint_from_env(Some(p.clone())), Some(p));
        let edge = "a".repeat(MAX_PATH_BYTES);
        assert_eq!(agent_endpoint_from_env(Some(edge.clone())), Some(edge));
    }
}
