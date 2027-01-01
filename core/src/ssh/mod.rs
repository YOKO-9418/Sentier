//! Connexion SSH : vérification de la clé d'hôte, authentification,
//! canaux multiplexés (shell, SFTP) sur une seule connexion.

pub mod budget;
mod client;
mod drain;
pub mod exec;
pub mod pipe;
pub mod shell;
mod stall;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};

pub use client::{
    agent_pipe_owner_trusted, connect, default_agent_endpoint, is_post_quantum_kex, Connection, KexNames,
    OPENSSH_AGENT_PIPE,
};

use crate::access::StoredDecision;
use crate::limits::PROMPT_TIMEOUT;
use crate::secret::SecretString;
use budget::TimeBudget;

/// Politique pour un hôte inconnu (`StrictHostKeyChecking`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnknownHostPolicy {
    /// Demander à l'utilisateur (toute valeur autre que `yes`).
    Ask,
    /// Refuser sans question (`StrictHostKeyChecking yes`).
    Refuse,
}

/// Tout ce qu'il faut pour se connecter (issu de la résolution ssh_config).
#[derive(Debug, Clone)]
pub struct ConnectTarget {
    /// Alias de la session (affichage).
    pub alias: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub known_hosts: PathBuf,
    /// Nom utilisé pour known_hosts (HostKeyAlias, sinon `host`).
    pub host_key_name: String,
    /// V7 : `host_key_name` vient de `HostKeyAlias` (recherche et écriture
    /// sous l'alias seul, comme OpenSSH ; `known_hosts::lookup_names`).
    pub host_key_alias: bool,
    /// V7 : fichiers known_hosts lus en plus de `known_hosts`, en lecture
    /// seule (`%ProgramData%\ssh\ssh_known_hosts`) ; illisible ou absent = ignoré.
    pub known_hosts_extra: Vec<PathBuf>,
    pub unknown_host: UnknownHostPolicy,
    /// IdentityFile explicites ; vides → `default_identity_files`.
    pub identity_files: Vec<PathBuf>,
    pub default_identity_files: Vec<PathBuf>,
    /// Point d'accès de l'agent : pipe nommé (Windows) ou socket Unix (Unix) ;
    /// `None` = agent non utilisé (7.1.2 : voir `default_agent_endpoint`).
    pub agent_pipe: Option<String>,
    /// 7.1.2 (audit Rb-4) : contrôle du tube OUVERT avant tout échange avec
    /// l'agent (`platform::agentpipe::trusted` : propriétaire admis) ; `false` =
    /// agent ignoré et signalé. Obligatoire : aucun agent sans contrôle.
    #[cfg(windows)]
    pub agent_pipe_check: fn(&dyn std::os::windows::io::AsRawHandle) -> bool,
    pub try_pubkey: bool,
    pub try_password: bool,
    pub try_keyboard_interactive: bool,
    /// ServerAliveInterval / ServerAliveCountMax.
    pub keepalive: Option<(Duration, u32)>,
    /// Sauts ProxyJump, dans l'ordre (≤ `MAX_PROXY_JUMPS`, chacun sans sauts propres).
    pub jumps: Vec<ConnectTarget>,
}

/// Raison d'une demande de saisie secrète.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretKind {
    Passphrase { key: PathBuf, retry: bool },
    Password { user: String, host: String, retry: bool },
}

/// Question posée par une invite keyboard-interactive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KbdPrompt {
    pub text: String,
    pub echo: bool,
}

/// Demandes adressées à l'interface pendant la connexion. Chaque réponse
/// passe par un `oneshot` ; l'abandon du `oneshot` vaut annulation.
#[derive(Debug)]
pub enum UserRequest {
    /// Hôte inconnu : [Accepter et enregistrer] / [Annuler].
    UnknownHost {
        host: String,
        port: u16,
        algorithm: String,
        fingerprint: String,
        reply: oneshot::Sender<bool>,
    },
    /// Passphrase stockée : vérification d'identité (F3) puis déchiffrement.
    StoredPassphrase { key: PathBuf, reply: oneshot::Sender<StoredDecision> },
    /// Invite masquée (jamais stockée). `None` = annuler / passer.
    Secret { kind: SecretKind, reply: oneshot::Sender<Option<SecretString>> },
    /// Invites keyboard-interactive.
    KeyboardInteractive {
        name: String,
        instructions: String,
        prompts: Vec<KbdPrompt>,
        reply: oneshot::Sender<Option<Vec<SecretString>>>,
    },
    /// Bannière du serveur (information).
    Banner(String),
}

/// État d'une connexion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnState {
    Connected,
    Disconnected(String),
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum ConnError {
    ProxyUnsupported,
    Tcp(String, String),
    Timeout(&'static str),
    HostKeyChanged {
        host: String,
        received: String,
        expected: String,
    },
    HostKeyRevoked {
        host: String,
        fingerprint: String,
    },
    HostKeyStrict {
        host: String,
        fingerprint: String,
    },
    HostKeyNotAccepted,
    HostCertificate,
    KnownHosts(String),
    Auth(String),
    Cancelled,
    Other(String),
    Channel(String),
    /// 7.1.4 : ouverture d'une session refusée faute de place sur la connexion
    /// (OpenSSH : `ConnectFailed` quand `MaxSessions` est atteint) ; l'appli ouvre
    /// alors la vue sur une autre connexion. Texte du refus conservé.
    SessionRefused(String),
}

/// V5.2 : messages en paire FR/EN (langue effective au moment de l'affichage).
impl std::fmt::Display for ConnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::display::tr;
        use crate::tr_fmt;
        let s = match self {
            Self::ProxyUnsupported => tr(
                "ProxyJump/ProxyCommand non pris en charge (V1) : ouvrez la session dans Windows Terminal",
                "ProxyJump/ProxyCommand not supported (V1): open the session in Windows Terminal",
            )
            .to_owned(),
            Self::Tcp(addr, e) => {
                tr_fmt!("connexion TCP impossible à {addr} : {e}", "could not connect over TCP to {addr}: {e}")
            }
            Self::Timeout(what) => tr_fmt!("délai dépassé : {what}", "timed out: {what}"),
            Self::HostKeyChanged { host, received, expected } => tr_fmt!(
                "CLÉ D'HÔTE DIFFÉRENTE pour {host} : connexion refusée.\nReçue : {received}\nAttendue(s) : {expected}\n\
                 Cela peut indiquer une attaque de l'intermédiaire. Vérifiez auprès de l'administrateur du serveur.",
                "HOST KEY CHANGED for {host}: connection refused.\nReceived: {received}\nExpected: {expected}\n\
                 This may indicate a man-in-the-middle attack. Check with the server administrator."
            ),
            Self::HostKeyRevoked { host, fingerprint } => tr_fmt!(
                "clé d'hôte RÉVOQUÉE (@revoked) pour {host} : connexion refusée ({fingerprint})",
                "host key REVOKED (@revoked) for {host}: connection refused ({fingerprint})"
            ),
            Self::HostKeyStrict { host, fingerprint } => tr_fmt!(
                "hôte inconnu {host} ({fingerprint}) refusé : StrictHostKeyChecking yes",
                "unknown host {host} ({fingerprint}) refused: StrictHostKeyChecking yes"
            ),
            Self::HostKeyNotAccepted => {
                tr("clé d'hôte non acceptée : connexion annulée", "host key not accepted: connection canceled")
                    .to_owned()
            }
            Self::HostCertificate => tr(
                "certificats d'hôte non pris en charge : connexion refusée",
                "host certificates not supported: connection refused",
            )
            .to_owned(),
            Self::KnownHosts(e) => tr_fmt!("known_hosts : {e}", "known_hosts: {e}"),
            Self::Auth(e) => tr_fmt!("authentification refusée ({e})", "authentication failed ({e})"),
            Self::Cancelled => tr("connexion annulée", "connection canceled").to_owned(),
            Self::Other(e) => e.clone(),
            Self::Channel(e) => tr_fmt!("canal : {e}", "channel: {e}"),
            Self::SessionRefused(e) => tr_fmt!(
                "canal : {e} — le serveur refuse une session de plus sur cette connexion (limite MaxSessions)",
                "channel: {e} — the server refuses one more session on this connection (MaxSessions limit)"
            ),
        };
        f.write_str(&s)
    }
}

/// Pont vers l'interface pour les questions posées pendant la connexion.
#[derive(Clone)]
pub struct Interactor {
    tx: mpsc::Sender<UserRequest>,
    budget: Arc<TimeBudget>,
}

impl Interactor {
    pub(crate) fn new(tx: mpsc::Sender<UserRequest>, budget: Arc<TimeBudget>) -> Self {
        Self { tx, budget }
    }

    /// Envoie une demande et attend la réponse (5 min au plus ; le budget
    /// réseau est suspendu pendant l'attente). `Err(Cancelled)` si l'UI a
    /// abandonné la demande, `Err(Timeout)` sans réponse.
    async fn ask<T>(&self, make: impl FnOnce(oneshot::Sender<T>) -> UserRequest) -> Result<T, ConnError> {
        let _pause = self.budget.pause();
        let (tx, rx) = oneshot::channel();
        self.tx.send(make(tx)).await.map_err(|_| ConnError::Cancelled)?;
        match tokio::time::timeout(PROMPT_TIMEOUT, rx).await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(_)) => Err(ConnError::Cancelled),
            Err(_) => Err(ConnError::Timeout(crate::display::tr(
                "invite sans réponse (5 min) : tentative annulée",
                "prompt unanswered (5 min): attempt canceled",
            ))),
        }
    }

    pub async fn unknown_host(
        &self,
        host: &str,
        port: u16,
        algorithm: &str,
        fp: &str,
    ) -> Result<bool, ConnError> {
        self.ask(|reply| UserRequest::UnknownHost {
            host: host.to_owned(),
            port,
            algorithm: algorithm.to_owned(),
            fingerprint: fp.to_owned(),
            reply,
        })
        .await
    }

    pub async fn stored_passphrase(&self, key: PathBuf) -> Result<StoredDecision, ConnError> {
        self.ask(|reply| UserRequest::StoredPassphrase { key, reply }).await
    }

    pub async fn secret(&self, kind: SecretKind) -> Result<Option<SecretString>, ConnError> {
        let s = self.ask(|reply| UserRequest::Secret { kind, reply }).await?;
        Ok(s.filter(|s| s.len() <= crate::limits::MAX_PROMPT_INPUT_BYTES))
    }

    pub async fn keyboard_interactive(
        &self,
        name: String,
        instructions: String,
        prompts: Vec<KbdPrompt>,
    ) -> Result<Option<Vec<SecretString>>, ConnError> {
        self.ask(|reply| UserRequest::KeyboardInteractive { name, instructions, prompts, reply }).await
    }

    pub fn banner(&self, text: String) {
        let _ = self.tx.try_send(UserRequest::Banner(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::{set_thread_override, Lang, LangPref, Prefs};
    use crate::keys::KeyError;
    use crate::known_hosts::KnownHostsError;
    use crate::reach::Reach;
    use crate::sftp::{NameError, QueueError, SftpError};

    /// V5.2 : messages du réseau, de SFTP et des clés en anglais (fil du test),
    /// français inchangé par défaut ; « ProxyCommand » présent dans les deux langues.
    #[test]
    fn v52_messages_follow_language() {
        let fr = ConnError::HostKeyNotAccepted.to_string();
        assert_eq!(fr, "clé d'hôte non acceptée : connexion annulée");
        set_thread_override(Some(Prefs { lang: LangPref::EnUs, ..Prefs::default() }.resolve(Lang::EnUs)));
        assert_eq!(ConnError::HostKeyNotAccepted.to_string(), "host key not accepted: connection canceled");
        assert_eq!(ConnError::Cancelled.to_string(), "connection canceled");
        let changed =
            ConnError::HostKeyChanged { host: "h".into(), received: "r".into(), expected: "e".into() }
                .to_string();
        assert!(
            changed.starts_with("HOST KEY CHANGED for h: connection refused.\nReceived: r\n"),
            "{changed}"
        );
        assert!(ConnError::ProxyUnsupported.to_string().contains("ProxyCommand"));
        assert_eq!(SftpError::NotFound("/x".into()).to_string(), "not found: /x");
        assert_eq!(SftpError::Name(NameError::Empty).to_string(), "name rejected: empty name");
        assert_eq!(
            QueueError::Full(3).to_string(),
            "transfer queue full (3 items at most): remove completed transfers"
        );
        assert_eq!(
            KeyError::Rsa.to_string(),
            "RSA key not supported, use ed25519 (Tools > Generate SSH key)"
        );
        assert!(KnownHostsError::LineTooLong(9)
            .to_string()
            .starts_with("known_hosts entry too long (9 bytes"));
        assert_eq!(Reach::Unreachable.label(), "unreachable");
        assert_eq!(crate::jump::parse_proxy_jump("a,,b").unwrap_err(), "ProxyJump: empty jump");
        let t = crate::tunnel::TunnelSpec { nom: "t".into(), session: "s".into(), ..Default::default() };
        assert_eq!(crate::tunnel::validate(&t).unwrap_err(), "local port: 1 to 65535");
        assert!(crate::keygen::validate_key_name("x.pub").unwrap_err().starts_with("file name:"));
        set_thread_override(None);
        assert_eq!(ConnError::Cancelled.to_string(), "connexion annulée");
        assert_eq!(Reach::Unreachable.label(), "injoignable");
    }
}
