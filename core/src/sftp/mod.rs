//! SFTP : session, listings, opérations distantes et locales, transferts.
//!
//! La session s'appuie sur `RawSftpSession` (russh-sftp) plutôt que sur
//! `SftpSession` : il faut connaître les extensions annoncées
//! (`posix-rename@openssh.com`, `limits@openssh.com`), lire un dossier paquet
//! par paquet et piloter soi-même le pipeline des transferts.

mod local;
pub mod names;
pub mod queue;
mod remote;
pub mod transfer;

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use russh_sftp::client::error::Error as RawError;
use russh_sftp::client::rawsession::Limits;
use russh_sftp::client::RawSftpSession;
use russh_sftp::protocol::{FileAttributes, StatusCode};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::sync::CancellationToken;

pub use local::{list_local, local_count, local_delete, local_mkdir, local_rename};
pub use names::NameError;
pub use queue::{JobId, JobState, JobView, QueueError, QueueSnapshot, TransferQueue};
pub use remote::{
    list_remote, realpath, remote_chmod, remote_count, remote_delete, remote_lstat, remote_mkdir,
    remote_readlink, remote_rename, remote_stat,
};
pub use transfer::{
    ConflictAction, ConflictChoice, ConflictRequest, Direction, FileFailure, TransferItem, TransferOptions,
};

use crate::limits::{
    DEFAULT_SFTP_CHUNK, DEFAULT_SFTP_IN_FLIGHT, MAX_SFTP_IN_FLIGHT, MAX_SFTP_PACKET_BYTES,
    MAX_SFTP_PACKET_HARD_BYTES, SFTP_NO_PROGRESS_TIMEOUT,
};

/// Extensions OpenSSH utilisées.
const POSIX_RENAME: &str = "posix-rename@openssh.com";
const LIMITS: &str = "limits@openssh.com";
/// Marge pour l'en-tête d'un paquet READ/WRITE/DATA (type, id, handle, offset…).
const PACKET_OVERHEAD: u64 = 1024;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SftpError {
    Cancelled,
    Timeout(u64),
    NotFound(String),
    PermissionDenied(String),
    AlreadyExists(String),
    Remote(String, String),
    Local(String),
    Name(#[from] NameError),
    Limit(String),
    Refused(String),
    Protocol(String),
    Closed,
}

/// V5.2 : messages en paire FR/EN (langue effective au moment de l'affichage).
impl std::fmt::Display for SftpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::display::tr;
        use crate::tr_fmt;
        let s = match self {
            Self::Cancelled => tr("opération annulée", "operation canceled").to_owned(),
            Self::Timeout(n) => tr_fmt!(
                "aucune réponse du serveur depuis {n} s : opération abandonnée",
                "no response from the server for {n} s: operation abandoned"
            ),
            Self::NotFound(p) => tr_fmt!("introuvable : {p}", "not found: {p}"),
            Self::PermissionDenied(p) => tr_fmt!("accès refusé : {p}", "access denied: {p}"),
            Self::AlreadyExists(p) => tr_fmt!("existe déjà : {p}", "already exists: {p}"),
            Self::Remote(code, m) => {
                tr_fmt!("erreur du serveur ({code}) : {m}", "server error ({code}): {m}")
            }
            Self::Local(m) => tr_fmt!("erreur locale : {m}", "local error: {m}"),
            Self::Name(e) => tr_fmt!("nom refusé : {e}", "name rejected: {e}"),
            Self::Limit(m) => tr_fmt!("limite dépassée : {m}", "limit exceeded: {m}"),
            Self::Refused(m) => tr_fmt!("opération refusée : {m}", "operation refused: {m}"),
            Self::Protocol(m) => tr_fmt!("réponse SFTP invalide : {m}", "invalid SFTP response: {m}"),
            Self::Closed => tr("session SFTP fermée", "SFTP session closed").to_owned(),
        };
        f.write_str(&s)
    }
}

impl SftpError {
    /// Conversion d'une erreur russh-sftp, avec le chemin concerné.
    pub(crate) fn from_raw(e: RawError, path: &str, timeout: Duration) -> Self {
        let path = names::display_name(path);
        match e {
            RawError::Timeout => Self::Timeout(timeout.as_secs()),
            RawError::Status(s) => match s.status_code {
                StatusCode::NoSuchFile => Self::NotFound(path),
                StatusCode::PermissionDenied => Self::PermissionDenied(path),
                StatusCode::NoConnection | StatusCode::ConnectionLost => Self::Closed,
                code => {
                    // Message du serveur : non fiable, nettoyé et borné.
                    let m: String = s.error_message.chars().filter(|c| !c.is_control()).take(200).collect();
                    Self::Remote(code.to_string(), crate::tr_fmt!("{path} : {m}", "{path}: {m}"))
                }
            },
            RawError::Limited(m) => Self::Limit(m),
            RawError::IO(_) => Self::Closed,
            RawError::UnexpectedPacket => {
                Self::Protocol(crate::display::tr("paquet inattendu", "unexpected packet").into())
            }
            RawError::UnexpectedBehavior(m) => {
                if m.contains("closed") || m.contains("dropped") || m.contains("SendError") {
                    Self::Closed
                } else {
                    Self::Protocol(m.chars().filter(|c| !c.is_control()).take(200).collect())
                }
            }
        }
    }

    fn local(path: &std::path::Path, e: &std::io::Error) -> Self {
        Self::Local(crate::tr_fmt!("{} : {e}", "{}: {e}", path.display()))
    }

    pub(crate) fn is_eof(e: &RawError) -> bool {
        matches!(e, RawError::Status(s) if s.status_code == StatusCode::Eof)
    }

    pub(crate) fn is_no_such_file(e: &RawError) -> bool {
        matches!(e, RawError::Status(s) if s.status_code == StatusCode::NoSuchFile)
    }
}

/// Type d'une entrée de dossier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
    /// Lien symbolique (jamais suivi) ; `target_dir` : la cible est-elle un
    /// dossier (`None` = inconnu).
    Symlink {
        target_dir: Option<bool>,
    },
    Other,
}

/// Entrée de dossier (distant ou local).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: EntryKind,
    /// Taille annoncée : affichage seulement, jamais utilisée pour allouer.
    pub size: u64,
    /// Date de modification (secondes Unix).
    pub mtime: Option<u64>,
    /// Bits de permission (`0o7777`).
    pub permissions: Option<u32>,
    /// Nom commençant par un point.
    pub hidden: bool,
    /// V3 F : nom distant non UTF-8 (russh-sftp remplace les octets invalides
    /// par U+FFFD : le nom reçu n'est PLUS celui du serveur et pourrait
    /// désigner un autre fichier). Affiché, jamais utilisé pour une opération.
    pub non_utf8: bool,
}

/// V3 F : nom affiché d'une entrée non UTF-8 : chaque octet perdu (U+FFFD)
/// devient « \x?? », contrôles masqués, longueur bornée.
pub fn display_non_utf8(name: &str) -> String {
    names::display_name(&name.replace('\u{FFFD}', "\\x??"))
}

const S_IFMT: u32 = 0o170_000;

impl Entry {
    pub(crate) fn from_attrs(name: String, a: &FileAttributes) -> Self {
        let kind = match a.permissions.map(|p| p & S_IFMT) {
            Some(0o040_000) => EntryKind::Dir,
            Some(0o120_000) => EntryKind::Symlink { target_dir: None },
            // Type absent : traité comme un fichier (comme OpenSSH/WinSCP).
            Some(0o100_000) | Some(0) | None => EntryKind::File,
            Some(_) => EntryKind::Other,
        };
        Self {
            hidden: name.starts_with('.'),
            non_utf8: name.contains('\u{FFFD}'),
            name,
            kind,
            size: a.size.unwrap_or(0),
            mtime: a.mtime.map(u64::from),
            permissions: a.permissions.map(|p| p & 0o7777),
        }
    }

    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Dir
    }
}

/// Compte d'une arborescence (les liens symboliques comptent pour une
/// entrée, jamais suivis).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Count {
    pub files: u64,
    pub dirs: u64,
    pub links: u64,
}

impl Count {
    pub fn total(&self) -> u64 {
        self.files.saturating_add(self.dirs).saturating_add(self.links)
    }

    pub(crate) fn add(&mut self, kind: EntryKind) {
        let f = match kind {
            EntryKind::Dir => &mut self.dirs,
            EntryKind::Symlink { .. } => &mut self.links,
            EntryKind::File | EntryKind::Other => &mut self.files,
        };
        *f = f.saturating_add(1);
    }
}

/// Bilan d'un listing distant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListSummary {
    /// Entrées transmises (hors `.` et `..`).
    pub entries: usize,
    /// Entrées ignorées pour nom invalide (`a/b`, contrôle, vide…).
    pub rejected: usize,
}

/// Réglages de la session.
#[derive(Debug, Clone, Copy)]
pub struct SftpOptions {
    /// Délai sans réponse du serveur au-delà duquel une requête échoue
    /// (« aucune progression »). Arrondi à la seconde supérieure.
    pub request_timeout: Duration,
    /// Requêtes en vol par transfert (borné à `MAX_SFTP_IN_FLIGHT`).
    pub in_flight: usize,
    /// V7 (audit) : octets reçus au-delà de la taille ANNONCÉE au-delà desquels
    /// un téléchargement est arrêté (`MAX_DOWNLOAD_OVERRUN_BYTES`).
    pub max_download_overrun: u64,
}

impl Default for SftpOptions {
    fn default() -> Self {
        Self {
            request_timeout: SFTP_NO_PROGRESS_TIMEOUT,
            in_flight: DEFAULT_SFTP_IN_FLIGHT,
            max_download_overrun: crate::limits::MAX_DOWNLOAD_OVERRUN_BYTES,
        }
    }
}

/// Limites annoncées par `limits@openssh.com`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerLimits {
    pub max_packet_len: Option<u64>,
    pub max_read_len: Option<u64>,
    pub max_write_len: Option<u64>,
    pub max_open_handles: Option<u64>,
}

/// Caractéristiques négociées.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SftpInfo {
    pub version: u32,
    pub posix_rename: bool,
    pub limits: Option<ServerLimits>,
    /// Taille d'une requête READ / WRITE.
    pub read_chunk: u32,
    pub write_chunk: u32,
    pub in_flight: usize,
    /// V7 : voir `SftpOptions::max_download_overrun`.
    pub max_download_overrun: u64,
}

struct Inner {
    raw: RawSftpSession,
    info: SftpInfo,
    timeout: Duration,
}

/// Session SFTP partageable (clone bon marché).
#[derive(Clone)]
pub struct Sftp(Arc<Inner>);

impl std::fmt::Debug for Sftp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sftp").field("info", &self.0.info).finish()
    }
}

/// Taille de bloc : limite annoncée, bornée par le plafond absolu et par la
/// taille des paquets acceptés (en-tête compris).
fn chunk_from(announced: Option<u64>, packet_cap: u64) -> u32 {
    match announced {
        None => DEFAULT_SFTP_CHUNK,
        Some(n) => {
            let cap = MAX_SFTP_PACKET_HARD_BYTES.min(packet_cap.saturating_sub(PACKET_OVERHEAD));
            u32::try_from(n.min(cap)).unwrap_or(DEFAULT_SFTP_CHUNK).max(1024)
        }
    }
}

impl Sftp {
    /// Initialise le protocole sur un flux (canal SSH « sftp »).
    pub async fn new<S>(stream: S, opts: SftpOptions) -> Result<Self, SftpError>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let timeout_secs =
            opts.request_timeout.as_secs().saturating_add(u64::from(opts.request_timeout.subsec_nanos() > 0));
        let timeout = Duration::from_secs(timeout_secs.max(1));
        let cfg = russh_sftp::client::Config {
            // Toute réponse du serveur est bornée par cette taille.
            max_packet_len: MAX_SFTP_PACKET_BYTES,
            request_timeout_secs: timeout.as_secs(),
            ..russh_sftp::client::Config::default()
        };
        let mut raw = RawSftpSession::new_with_config(stream, cfg);
        let err = |e| {
            SftpError::from_raw(e, crate::display::tr("initialisation SFTP", "SFTP initialization"), timeout)
        };
        let version = raw.init().await.map_err(err)?;
        if version.version < 3 {
            return Err(SftpError::Protocol(crate::tr_fmt!(
                "version SFTP {} non prise en charge",
                "SFTP version {} not supported",
                version.version
            )));
        }
        let has = |n: &str| version.extensions.get(n).is_some_and(|v| v == "1");
        let posix_rename = has(POSIX_RENAME);
        let mut limits = None;
        if has(LIMITS) {
            let l = Limits::from(raw.limits().await.map_err(err)?);
            // Paquets sortants bornés par le serveur, sans dépasser le plafond absolu.
            raw.set_limits(Limits {
                packet_len: l.packet_len.map(|p| p.min(MAX_SFTP_PACKET_HARD_BYTES)),
                ..l
            });
            limits = Some(ServerLimits {
                max_packet_len: l.packet_len,
                max_read_len: l.read_len,
                max_write_len: l.write_len,
                max_open_handles: l.open_handles,
            });
        }
        let ours = u64::from(MAX_SFTP_PACKET_BYTES);
        let theirs = limits.and_then(|l| l.max_packet_len).unwrap_or(ours).min(MAX_SFTP_PACKET_HARD_BYTES);
        let info = SftpInfo {
            version: version.version,
            posix_rename,
            limits,
            // Lecture : la réponse DATA doit tenir dans nos paquets acceptés.
            read_chunk: chunk_from(limits.and_then(|l| l.max_read_len), ours),
            // Écriture : la requête WRITE doit tenir dans les paquets du serveur.
            write_chunk: chunk_from(limits.and_then(|l| l.max_write_len), theirs),
            in_flight: opts.in_flight.clamp(1, MAX_SFTP_IN_FLIGHT),
            max_download_overrun: opts.max_download_overrun,
        };
        Ok(Self(Arc::new(Inner { raw, info, timeout })))
    }

    pub fn info(&self) -> SftpInfo {
        self.0.info
    }

    pub(crate) fn raw(&self) -> &RawSftpSession {
        &self.0.raw
    }

    pub(crate) fn err(&self, path: &str) -> impl Fn(RawError) -> SftpError + '_ {
        let path = path.to_owned();
        move |e| SftpError::from_raw(e, &path, self.0.timeout)
    }

    /// Ferme le canal SFTP.
    pub fn close(&self) {
        let _ = self.0.raw.close_session();
    }
}

/// Exécute `fut` sauf annulation (prioritaire).
pub(crate) async fn cancellable<T>(
    cancel: &CancellationToken,
    fut: impl Future<Output = Result<T, SftpError>>,
) -> Result<T, SftpError> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(SftpError::Cancelled),
        r = fut => r,
    }
}

/// Envoie la fermeture d'un handle sans attendre la réponse (nettoyage après
/// erreur ou annulation : jamais bloquant).
pub(crate) fn close_nowait(sftp: &Sftp, handle: String) {
    use futures_util::FutureExt;
    // Le premier `poll` émet la requête ; la réponse est ignorée.
    let _ = sftp.raw().close(handle).now_or_never();
}
