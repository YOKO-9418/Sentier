//! Transferts de fichiers et de dossiers (envoi et réception).
//!
//! Invariants :
//! - on écrit toujours dans `<nom>.part`, puis renommage final : une
//!   interruption ne laisse jamais de fichier final tronqué ;
//! - annulation explicite → `.part` supprimé ; erreur réseau → `.part`
//!   conservé (reprise possible) ;
//! - requêtes pipelinées (`read_chunk`/`write_chunk`, `in_flight`), chaque
//!   requête bornée par le délai « aucune progression » de la session ;
//! - les liens vers des dossiers ne sont jamais suivis.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, UNIX_EPOCH};

use futures_util::stream::{FuturesOrdered, StreamExt};
use russh_sftp::protocol::{FileAttributes, OpenFlags};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, Notify};
use tokio_util::sync::CancellationToken;

use super::local::{local_lstat, walk_local};
use super::names::{self, join_local, numbered_name, remote_file_name, remote_join};
use super::remote::{remote_exists, remote_lstat, remote_rename, remote_stat, walk_remote};
use super::{cancellable, close_nowait, Entry, EntryKind, Sftp, SftpError};
use crate::display::tr;
use crate::tr_fmt;

/// Essais de renommage automatique « nom (k).ext ».
const MAX_RENAME_TRIES: u32 = 999;

/// Tests unitaires : un élément de ce nom fait paniquer le transfert.
#[cfg(test)]
pub(crate) const PANIC_TEST_NAME: &str = "__panique_de_test__";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Upload,
    Download,
}

/// Élément à transférer (fichier ou dossier, récursif).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferItem {
    /// Envoie `local` dans le dossier distant `remote_dir` (sous `name` si
    /// fourni, sinon sous son nom local).
    Upload { local: PathBuf, remote_dir: String, name: Option<String> },
    /// Reçoit `remote` dans le dossier local `local_dir` (sous `name` si
    /// fourni — renommage explicite —, sinon sous son nom distant validé).
    Download { remote: String, local_dir: PathBuf, name: Option<String> },
}

impl TransferItem {
    pub fn direction(&self) -> Direction {
        match self {
            Self::Upload { .. } => Direction::Upload,
            Self::Download { .. } => Direction::Download,
        }
    }

    /// Nom affiché.
    pub fn display_name(&self) -> String {
        match self {
            Self::Upload { local, name, .. } => name.clone().unwrap_or_else(|| {
                local.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            }),
            Self::Download { remote, name, .. } => {
                names::display_name(name.as_deref().or_else(|| remote_file_name(remote)).unwrap_or(remote))
            }
        }
    }
}

/// V3 E : échec d'UN fichier dans un job de dossier (le job continue).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFailure {
    /// Chemin relatif affiché (nettoyé).
    pub name: String,
    pub reason: String,
    /// Élément d'un seul fichier pour « Relancer les échecs » (reprise du `.part` incluse).
    pub retry: TransferItem,
}

/// V3 E : erreur propre à un fichier (droits, nom refusé, déjà existant,
/// verrou, erreur du serveur pour ce fichier) : le job de dossier continue.
/// Les autres (annulation, délai, session fermée, protocole, limite)
/// arrêtent le job (reprise possible), comme avant.
pub(crate) fn is_per_file(e: &SftpError) -> bool {
    matches!(
        e,
        SftpError::NotFound(_)
            | SftpError::PermissionDenied(_)
            | SftpError::AlreadyExists(_)
            | SftpError::Remote(..)
            | SftpError::Local(_)
            | SftpError::Name(_)
            | SftpError::Refused(_)
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferOptions {
    /// Conserver la date de modification (défaut : oui).
    pub preserve_mtime: bool,
}

impl Default for TransferOptions {
    fn default() -> Self {
        Self { preserve_mtime: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictAction {
    Overwrite,
    Skip,
    /// Nom libre automatique « nom (1).ext ».
    Rename,
    /// Reprise du `.part` (s'il est plus petit que la source, sinon depuis 0).
    Resume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConflictChoice {
    pub action: ConflictAction,
    /// Mémorisé pour la file jusqu'à `clear_conflict_policy`.
    pub apply_to_all: bool,
}

/// Question posée à l'interface : la destination (ou un `.part`) existe.
#[derive(Debug)]
pub struct ConflictRequest {
    pub name: String,
    pub direction: Direction,
    pub src_size: u64,
    pub src_mtime: Option<u64>,
    /// `None` si seul un `.part` existe.
    pub dst_size: Option<u64>,
    pub dst_mtime: Option<u64>,
    pub part_size: Option<u64>,
    pub reply: oneshot::Sender<ConflictChoice>,
}

/// Résolution des conflits, partagée par une file.
pub(crate) struct Conflicts {
    tx: Option<mpsc::Sender<ConflictRequest>>,
    all: Mutex<Option<ConflictAction>>,
    /// Une seule question à la fois (le « pour tous » s'applique aux suivantes).
    ask: tokio::sync::Mutex<()>,
}

impl Conflicts {
    pub(crate) fn new(tx: Option<mpsc::Sender<ConflictRequest>>) -> Self {
        Self { tx, all: Mutex::new(None), ask: tokio::sync::Mutex::new(()) }
    }

    pub(crate) fn clear(&self) {
        *self.all.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn policy(&self) -> Option<ConflictAction> {
        *self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `None` : pas de réponse (interface absente ou question abandonnée).
    async fn resolve(
        &self,
        cancel: &CancellationToken,
        make: impl FnOnce(oneshot::Sender<ConflictChoice>) -> ConflictRequest,
    ) -> Result<Option<ConflictAction>, SftpError> {
        if let Some(a) = self.policy() {
            return Ok(Some(a));
        }
        let _turn = cancellable(cancel, async { Ok(self.ask.lock().await) }).await?;
        if let Some(a) = self.policy() {
            return Ok(Some(a));
        }
        let Some(tx) = &self.tx else { return Ok(None) };
        let (rtx, rrx) = oneshot::channel();
        if cancellable(cancel, async { Ok(tx.send(make(rtx)).await) }).await?.is_err() {
            return Ok(None);
        }
        let Ok(choice) = cancellable(cancel, async { Ok(rrx.await) }).await? else { return Ok(None) };
        if choice.apply_to_all {
            *self.all.lock().unwrap_or_else(PoisonError::into_inner) = Some(choice.action);
        }
        Ok(Some(choice.action))
    }
}

/// Avancement d'un travail (lu par la file pour ses instantanés).
#[derive(Debug, Default)]
pub(crate) struct Progress {
    pub bytes_done: AtomicU64,
    pub bytes_total: AtomicU64,
    pub files_done: AtomicU64,
    pub files_total: AtomicU64,
    pub notify: Arc<Notify>,
}

impl Progress {
    pub(crate) fn new(notify: Arc<Notify>) -> Self {
        Self { notify, ..Self::default() }
    }

    fn add(&self, n: u64) {
        self.bytes_done.fetch_add(n, Ordering::Relaxed);
        self.notify.notify_one();
    }

    /// Octets qui ne seront pas transférés (fichier ignoré, reprise).
    fn discount(&self, n: u64) {
        let t = &self.bytes_total;
        let mut cur = t.load(Ordering::Relaxed);
        while let Err(v) =
            t.compare_exchange_weak(cur, cur.saturating_sub(n), Ordering::Relaxed, Ordering::Relaxed)
        {
            cur = v;
        }
        self.notify.notify_one();
    }

    fn file_done(&self) {
        self.files_done.fetch_add(1, Ordering::Relaxed);
        self.notify.notify_one();
    }
}

/// Contexte d'un travail.
pub(crate) struct Ctx<'a> {
    pub sftp: &'a Sftp,
    pub cancel: &'a CancellationToken,
    pub progress: &'a Progress,
    pub conflicts: &'a Conflicts,
    pub opts: TransferOptions,
    pub warnings: Vec<String>,
    /// V3 E : échecs par fichier (≤ `MAX_JOB_FAILURES`), et leur nombre total.
    pub failures: Vec<FileFailure>,
    pub failed: u64,
}

/// `FILE_FLAG_OPEN_REPARSE_POINT` (Win32) : ouvre le point d'analyse lui-même.
#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

/// V3 B6 : avertissements d'un travail bornés (un serveur hostile pourrait en
/// produire un par entrée d'un listing d'un million d'entrées).
pub(crate) fn push_bounded(v: &mut Vec<String>, msg: String) {
    use std::cmp::Ordering as O;
    match v.len().cmp(&crate::limits::MAX_JOB_WARNINGS) {
        O::Less => v.push(msg),
        O::Equal => v.push(tr("… avertissements suivants omis", "… further warnings omitted").into()),
        O::Greater => {}
    }
}

impl Ctx<'_> {
    fn warn(&mut self, msg: String) {
        push_bounded(&mut self.warnings, msg);
    }

    /// V3 E : au-delà de `MAX_JOB_FAILURES`, l'échec est seulement compté.
    fn fail(&mut self, f: FileFailure) {
        self.failed = self.failed.saturating_add(1);
        if self.failures.len() < crate::limits::MAX_JOB_FAILURES {
            self.failures.push(f);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Done,
    Skipped,
}

/// Étape d'un plan : création de dossier ou fichier à copier.
enum Step<S, D> {
    MkDir(D),
    File { src: S, dst_dir: D, name: String, size: u64, mtime: Option<u64> },
}

enum Decision {
    Skip,
    Write { name: String, offset: u64, overwrite: bool },
}

/// Exécute un élément complet.
pub(crate) async fn run(ctx: &mut Ctx<'_>, item: &TransferItem) -> Result<Outcome, SftpError> {
    #[cfg(test)]
    #[allow(clippy::panic)]
    if item.display_name() == PANIC_TEST_NAME {
        panic!("panique de test");
    }
    let res = match item {
        TransferItem::Download { remote, local_dir, name } => {
            let Some(steps) = plan_download(ctx, remote, local_dir, name.as_deref()).await? else {
                return Ok(Outcome::Skipped);
            };
            let retry = |src: &String, dst: &PathBuf, n: &str| TransferItem::Download {
                remote: src.clone(),
                local_dir: dst.clone(),
                name: Some(n.to_owned()),
            };
            execute(ctx, steps, download_file, ensure_local_dir, retry).await?
        }
        TransferItem::Upload { local, remote_dir, name } => {
            let Some(steps) = plan_upload(ctx, local, remote_dir, name.as_deref()).await? else {
                return Ok(Outcome::Skipped);
            };
            let retry = |src: &PathBuf, dst: &String, n: &str| TransferItem::Upload {
                local: src.clone(),
                remote_dir: dst.clone(),
                name: Some(n.to_owned()),
            };
            execute(ctx, steps, upload_file, ensure_remote_dir, retry).await?
        }
    };
    for w in res.warnings {
        ctx.warn(w);
    }
    for f in res.failures {
        ctx.fail(f);
    }
    Ok(res.outcome)
}

/// Résultat d'un plan exécuté.
struct Executed {
    outcome: Outcome,
    warnings: Vec<String>,
    failures: Vec<FileFailure>,
}

/// Exécute un plan dans l'ordre (dossiers avant leur contenu). Un seul
/// fichier : son issue (fait / ignoré / erreur) devient celle du travail.
/// V3 E : dans un dossier, une erreur PROPRE À UN FICHIER (`is_per_file`) est
/// enregistrée et le job continue ; toute autre erreur l'arrête.
async fn execute<'c, 'x, S, D, FF, FD, F1, F2, FR>(
    ctx: &'x Ctx<'c>,
    steps: Vec<Step<S, D>>,
    file: FF,
    dir: FD,
    retry: FR,
) -> Result<Executed, SftpError>
where
    FF: Fn(&'x Ctx<'c>, S, D, String, u64, Option<u64>) -> F1,
    F1: Future<Output = Result<(Outcome, Vec<String>), SftpError>>,
    FD: Fn(&'x Ctx<'c>, D) -> F2,
    F2: Future<Output = Result<(), SftpError>>,
    FR: Fn(&S, &D, &str) -> TransferItem,
    D: Clone,
{
    let mut total = 0u64;
    let mut files = 0u64;
    for s in &steps {
        if let Step::File { size, .. } = s {
            total = total.saturating_add(*size);
            files = files.saturating_add(1);
        }
    }
    ctx.progress.bytes_total.store(total, Ordering::Relaxed);
    ctx.progress.files_total.store(files, Ordering::Relaxed);
    let single = steps.len() == 1;
    let mut outcome = Outcome::Done;
    let mut warnings = Vec::new();
    let mut failures: Vec<FileFailure> = Vec::new();
    for s in steps {
        if ctx.cancel.is_cancelled() {
            return Err(SftpError::Cancelled);
        }
        match s {
            Step::MkDir(d) => match dir(ctx, d).await {
                Ok(()) => {}
                // Dossier impossible à créer : ses fichiers échoueront un par un.
                Err(e) if !single && is_per_file(&e) => {
                    push_bounded(&mut warnings, tr_fmt!("dossier non créé : {e}", "folder not created: {e}"));
                }
                Err(e) => return Err(e),
            },
            Step::File { src, dst_dir, name, size, mtime } => {
                let shown = names::display_name(&name);
                let again = (!single).then(|| retry(&src, &dst_dir, &name));
                let before = ctx.progress.bytes_done.load(Ordering::Relaxed);
                match file(ctx, src, dst_dir, name, size, mtime).await {
                    Ok((o, w)) => {
                        for m in w {
                            push_bounded(&mut warnings, m);
                        }
                        if single {
                            outcome = o;
                        } else if o == Outcome::Skipped {
                            // V3 B6 : un fichier ignoré dans un dossier = job incomplet,
                            // donc « Déplacer » ne supprime jamais la source.
                            push_bounded(
                                &mut warnings,
                                tr_fmt!("{shown} : ignoré (conflit)", "{shown}: skipped (conflict)"),
                            );
                        }
                    }
                    Err(e) if !single && is_per_file(&e) => {
                        // Le reste du fichier ne sera pas transféré : retiré du total.
                        let sent = ctx.progress.bytes_done.load(Ordering::Relaxed).saturating_sub(before);
                        ctx.progress.discount(size.saturating_sub(sent));
                        ctx.progress.file_done();
                        if let Some(retry) = again {
                            failures.push(FileFailure { name: shown, reason: e.to_string(), retry });
                        }
                    }
                    Err(e) => return Err(e),
                }
            }
        }
    }
    Ok(Executed { outcome, warnings, failures })
}

// ---------------------------------------------------------------- plans

/// Plan de réception. `None` : rien à faire (lien vers un dossier…).
async fn plan_download(
    ctx: &mut Ctx<'_>,
    remote: &str,
    local_dir: &Path,
    name: Option<&str>,
) -> Result<Option<Vec<Step<String, PathBuf>>>, SftpError> {
    let name = name.or_else(|| remote_file_name(remote)).ok_or(names::NameError::Empty)?.to_owned();
    // Nom local validé avant toute requête : un nom hostile échoue tout de suite.
    join_local(local_dir, &name)?;
    let root = remote_lstat(ctx.sftp, remote).await?;
    match root.kind {
        EntryKind::File => Ok(Some(vec![Step::File {
            src: remote.to_owned(),
            dst_dir: local_dir.to_path_buf(),
            name,
            size: root.size,
            mtime: root.mtime,
        }])),
        EntryKind::Symlink { .. } => match symlink_target_file(ctx, remote).await {
            Some(t) => Ok(Some(vec![Step::File {
                src: remote.to_owned(),
                dst_dir: local_dir.to_path_buf(),
                name,
                size: t.size,
                mtime: t.mtime,
            }])),
            None => Ok(None),
        },
        EntryKind::Other => {
            ctx.warn(tr_fmt!(
                "{} : fichier spécial ignoré",
                "{}: special file ignored",
                names::display_name(remote)
            ));
            Ok(None)
        }
        EntryKind::Dir => {
            let dst = join_local(local_dir, &name)?;
            let mut steps = vec![Step::MkDir(dst.clone())];
            let mut dirs: HashMap<String, PathBuf> = HashMap::from([(String::new(), dst)]);
            let items = walk_remote(ctx.sftp, remote, ctx.cancel, &mut ctx.warnings).await?;
            for it in items {
                let Some((last, parent)) = it.rel.split_last() else { continue };
                // Parent ignoré (nom refusé) : contenu ignoré aussi.
                let Some(local_parent) = dirs.get(&parent.join("/")).cloned() else { continue };
                if let Err(e) = join_local(&local_parent, last) {
                    ctx.warn(tr_fmt!("{} : {e}", "{}: {e}", names::display_name(&it.path)));
                    continue;
                }
                let (size, mtime) = match it.entry.kind {
                    EntryKind::Dir => {
                        let p = join_local(&local_parent, last)?;
                        dirs.insert(it.rel.join("/"), p.clone());
                        steps.push(Step::MkDir(p));
                        continue;
                    }
                    EntryKind::File => (it.entry.size, it.entry.mtime),
                    EntryKind::Symlink { .. } => match symlink_target_file(ctx, &it.path).await {
                        Some(t) => (t.size, t.mtime),
                        None => continue,
                    },
                    EntryKind::Other => {
                        ctx.warnings.push(tr_fmt!(
                            "{} : fichier spécial ignoré",
                            "{}: special file ignored",
                            names::display_name(&it.path)
                        ));
                        continue;
                    }
                };
                steps.push(Step::File {
                    src: it.path,
                    dst_dir: local_parent,
                    name: last.clone(),
                    size,
                    mtime,
                });
            }
            Ok(Some(steps))
        }
    }
}

/// Lien distant : `Some(cible)` si la cible est un fichier ordinaire,
/// sinon avertissement et `None` (un lien vers un dossier n'est jamais suivi).
async fn symlink_target_file(ctx: &mut Ctx<'_>, path: &str) -> Option<Entry> {
    let shown = names::display_name(path);
    match remote_stat(ctx.sftp, path).await {
        Ok(t) if t.kind == EntryKind::File => Some(t),
        Ok(t) if t.is_dir() => {
            ctx.warn(tr_fmt!(
                "{shown} : lien symbolique vers un dossier ignoré",
                "{shown}: symbolic link to a folder ignored"
            ));
            None
        }
        Ok(_) => {
            ctx.warn(tr_fmt!(
                "{shown} : lien symbolique vers un fichier spécial ignoré",
                "{shown}: symbolic link to a special file ignored"
            ));
            None
        }
        Err(e) => {
            ctx.warn(tr_fmt!(
                "{shown} : lien symbolique ignoré ({e})",
                "{shown}: symbolic link ignored ({e})"
            ));
            None
        }
    }
}

/// Plan d'envoi. `None` : rien à faire.
async fn plan_upload(
    ctx: &mut Ctx<'_>,
    local: &Path,
    remote_dir: &str,
    name: Option<&str>,
) -> Result<Option<Vec<Step<PathBuf, String>>>, SftpError> {
    let name = match name {
        Some(n) => n.to_owned(),
        None => local
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| {
                SftpError::Local(tr_fmt!("{} : nom non Unicode", "{}: non-Unicode name", local.display()))
            })?
            .to_owned(),
    };
    let dst = remote_join(remote_dir, &name)?;
    let (local_p, cancel) = (local.to_path_buf(), ctx.cancel.clone());
    // Parcours local hors du thread asynchrone (annulable).
    let scanned = tokio::task::spawn_blocking(move || {
        let root =
            local_lstat(&local_p)?.ok_or_else(|| SftpError::NotFound(local_p.display().to_string()))?;
        let mut warnings = Vec::new();
        let items = if root.is_dir() { walk_local(&local_p, &cancel, &mut warnings)? } else { Vec::new() };
        // Liens vers des fichiers : envoyés (contenu de la cible) ; les
        // autres liens sont ignorés.
        let follow = |p: &Path| std::fs::metadata(p).map(|m| (m.is_file(), m.len(), mtime_of(&m))).ok();
        let root_target = matches!(root.kind, EntryKind::Symlink { .. }).then(|| follow(&local_p)).flatten();
        let items: Vec<_> = items
            .into_iter()
            .map(|it| {
                let t =
                    matches!(it.entry.kind, EntryKind::Symlink { .. }).then(|| follow(&it.path)).flatten();
                (it, t)
            })
            .collect();
        Ok::<_, SftpError>((root, root_target, items, warnings))
    })
    .await
    .map_err(|e| {
        SftpError::Local(tr_fmt!("parcours local interrompu : {e}", "local scan interrupted: {e}"))
    })??;
    let (root, root_target, items, warnings) = scanned;
    ctx.warnings.extend(warnings);
    let link_skipped = |w: &mut Vec<String>, p: &Path| {
        w.push(tr_fmt!(
            "{} : lien symbolique vers un dossier (ou cible absente) ignoré",
            "{}: symbolic link to a folder (or missing target) ignored",
            p.display()
        ))
    };
    match root.kind {
        EntryKind::File => Ok(Some(vec![Step::File {
            src: local.to_path_buf(),
            dst_dir: remote_dir.to_owned(),
            name,
            size: root.size,
            mtime: root.mtime,
        }])),
        EntryKind::Symlink { .. } => match root_target {
            Some((true, size, mtime)) => Ok(Some(vec![Step::File {
                src: local.to_path_buf(),
                dst_dir: remote_dir.to_owned(),
                name,
                size,
                mtime,
            }])),
            _ => {
                link_skipped(&mut ctx.warnings, local);
                Ok(None)
            }
        },
        EntryKind::Other => {
            ctx.warn(tr_fmt!("{} : fichier spécial ignoré", "{}: special file ignored", local.display()));
            Ok(None)
        }
        EntryKind::Dir => {
            let mut steps = vec![Step::MkDir(dst.clone())];
            let mut dirs: HashMap<String, String> = HashMap::from([(String::new(), dst)]);
            for (it, target) in items {
                let Some((last, parent)) = it.rel.split_last() else { continue };
                let Some(remote_parent) = dirs.get(&parent.join("/")).cloned() else { continue };
                let path = match remote_join(&remote_parent, last) {
                    Ok(p) => p,
                    Err(e) => {
                        ctx.warn(tr_fmt!("{} : {e}", "{}: {e}", it.path.display()));
                        continue;
                    }
                };
                let (size, mtime) = match it.entry.kind {
                    EntryKind::Dir => {
                        dirs.insert(it.rel.join("/"), path.clone());
                        steps.push(Step::MkDir(path));
                        continue;
                    }
                    EntryKind::File => (it.entry.size, it.entry.mtime),
                    EntryKind::Symlink { .. } => match target {
                        Some((true, size, mtime)) => (size, mtime),
                        _ => {
                            link_skipped(&mut ctx.warnings, &it.path);
                            continue;
                        }
                    },
                    EntryKind::Other => {
                        ctx.warn(tr_fmt!(
                            "{} : fichier spécial ignoré",
                            "{}: special file ignored",
                            it.path.display()
                        ));
                        continue;
                    }
                };
                steps.push(Step::File {
                    src: it.path,
                    dst_dir: remote_parent,
                    name: last.clone(),
                    size,
                    mtime,
                });
            }
            Ok(Some(steps))
        }
    }
}

fn mtime_of(m: &std::fs::Metadata) -> Option<u64> {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs())
}

async fn ensure_local_dir(_ctx: &Ctx<'_>, d: PathBuf) -> Result<(), SftpError> {
    match tokio::fs::symlink_metadata(&d).await {
        Ok(m) if m.is_dir() => Ok(()),
        Ok(_) => Err(SftpError::AlreadyExists(tr_fmt!(
            "{} (n'est pas un dossier)",
            "{} (not a folder)",
            d.display()
        ))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tokio::fs::create_dir(&d).await.map_err(|e| SftpError::local(&d, &e))
        }
        Err(e) => Err(SftpError::local(&d, &e)),
    }
}

async fn ensure_remote_dir(ctx: &Ctx<'_>, d: String) -> Result<(), SftpError> {
    match remote_exists(ctx.sftp, &d).await? {
        Some(e) if e.is_dir() => Ok(()),
        Some(_) => Err(SftpError::AlreadyExists(tr_fmt!(
            "{} (n'est pas un dossier)",
            "{} (not a folder)",
            names::display_name(&d)
        ))),
        None => super::remote_mkdir(ctx.sftp, &d).await,
    }
}

// ------------------------------------------------------------ conflits

/// Décide quoi faire d'un fichier : pas de conflit → écriture depuis 0 ;
/// sinon question (ou politique « pour tous »).
#[allow(clippy::too_many_arguments)]
async fn decide<FE, Fut>(
    ctx: &Ctx<'_>,
    direction: Direction,
    name: &str,
    src_size: u64,
    src_mtime: Option<u64>,
    dst: Option<Entry>,
    part: Option<u64>,
    exists: FE,
) -> Result<(Decision, Option<String>), SftpError>
where
    FE: Fn(String) -> Fut,
    Fut: Future<Output = Result<bool, SftpError>>,
{
    if dst.is_none() && part.is_none() {
        return Ok((Decision::Write { name: name.to_owned(), offset: 0, overwrite: false }, None));
    }
    let action = ctx
        .conflicts
        .resolve(ctx.cancel, |reply| ConflictRequest {
            name: name.to_owned(),
            direction,
            src_size,
            src_mtime,
            dst_size: dst.as_ref().map(|d| d.size),
            dst_mtime: dst.as_ref().and_then(|d| d.mtime),
            part_size: part,
            reply,
        })
        .await?;
    let shown = names::display_name(name);
    Ok(match action {
        None => (
            Decision::Skip,
            Some(tr_fmt!(
                "{shown} : conflit sans réponse, fichier ignoré",
                "{shown}: conflict unanswered, file skipped"
            )),
        ),
        Some(ConflictAction::Skip) => (Decision::Skip, None),
        Some(ConflictAction::Overwrite) => {
            (Decision::Write { name: name.to_owned(), offset: 0, overwrite: true }, None)
        }
        Some(ConflictAction::Resume) => {
            let offset = part.filter(|p| *p <= src_size).unwrap_or(0);
            // 7.1.1 (audit R1-1, choix de l'utilisateur) : la reprise n'écrase QUE
            // la destination qui existait quand l'utilisateur a répondu ; une
            // destination apparue pendant la reprise fait échouer le travail
            // (`.part` repris conservé), jamais remplacée sans question.
            (Decision::Write { name: name.to_owned(), offset, overwrite: dst.is_some() }, None)
        }
        Some(ConflictAction::Rename) => {
            for k in 1..=MAX_RENAME_TRIES {
                let c = numbered_name(name, k);
                if !exists(c.clone()).await? && !exists(format!("{c}.part")).await? {
                    return Ok((Decision::Write { name: c, offset: 0, overwrite: false }, None));
                }
            }
            return Err(SftpError::Limit(tr_fmt!(
                "aucun nom libre pour {shown}",
                "no free name for {shown}"
            )));
        }
    })
}

// ------------------------------------------------------------ réception

async fn download_file(
    ctx: &Ctx<'_>,
    src: String,
    dir: PathBuf,
    name: String,
    size: u64,
    mtime: Option<u64>,
) -> Result<(Outcome, Vec<String>), SftpError> {
    let part_name = |n: &str| format!("{n}.part");
    let final_path = join_local(&dir, &name)?;
    let part_path = join_local(&dir, &part_name(&name))?;
    let dst = local_lstat(&final_path)?;
    let part_entry = local_lstat(&part_path)?;
    // V3 B6 : un `.part` qui n'est pas un fichier ordinaire (lien, jonction…)
    // n'est jamais ouvert ni suivi.
    if part_entry.as_ref().is_some_and(|e| e.kind != EntryKind::File) {
        return Err(SftpError::Local(tr_fmt!(
            "{} : fichier de reprise qui n'est pas un fichier ordinaire, refusé",
            "{}: resume file is not a regular file, refused",
            part_path.display()
        )));
    }
    let part = part_entry.map(|e| e.size);
    let exists = |n: String| {
        let p = join_local(&dir, &n);
        async move { Ok(local_lstat(&p?)?.is_some()) }
    };
    let (decision, warning) = decide(ctx, Direction::Download, &name, size, mtime, dst, part, exists).await?;
    let (name, offset, overwrite) = match decision {
        Decision::Skip => {
            ctx.progress.discount(size);
            ctx.progress.file_done();
            return Ok((Outcome::Skipped, warning.into_iter().collect()));
        }
        Decision::Write { name, offset, overwrite } => (name, offset, overwrite),
    };
    let final_path = join_local(&dir, &name)?;
    let part_path = join_local(&dir, &part_name(&name))?;
    // `.part` absent au moment de la décision (ou nom renommé) : création
    // EXCLUSIVE (deux travaux parallèles sur `A`/`a` ne partagent jamais un `.part`).
    let fresh = offset == 0 && local_lstat(&part_path)?.is_none();
    ctx.progress.discount(offset);
    match fetch(ctx, &src, &part_path, offset, mtime, fresh, size).await {
        Ok(()) => {}
        Err(SftpError::Cancelled) => {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(SftpError::Cancelled);
        }
        Err(e) => return Err(e),
    }
    if let Err(e) = finalize_local(&part_path, &final_path, overwrite).await {
        // 7.1.0 : la destination est apparue PENDANT le transfert (autre travail
        // sur le même nom, ex. `A`/`a` sur NTFS) : un `.part` créé par CE travail
        // (création exclusive) est une copie complète sans usage ; supprimé.
        // Un `.part` non créé par ce travail n'est jamais supprimé ici.
        if fresh && matches!(e, SftpError::AlreadyExists(_)) {
            let _ = tokio::fs::remove_file(&part_path).await;
        }
        return Err(e);
    }
    ctx.progress.file_done();
    Ok((Outcome::Done, Vec::new()))
}

/// V7 (audit) : marque « provenance Internet » (flux NTFS `Zone.Identifier`,
/// `ZoneId=3`, comme un navigateur) sur le fichier reçu, AVANT la date et le renommage
/// final (le flux suit le fichier) : SmartScreen et le mode protégé d'Office
/// contrôlent un exécutable ou un document venu d'un serveur. Aucun nom
/// d'hôte écrit. Volume sans flux (FAT, exFAT, partage) : ignoré.
pub const ZONE_IDENTIFIER: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

async fn mark_internet_zone(part: &Path) {
    #[cfg(windows)]
    {
        let mut s = part.as_os_str().to_owned();
        s.push(":Zone.Identifier");
        let _ = tokio::fs::write(PathBuf::from(s), ZONE_IDENTIFIER).await;
    }
    #[cfg(not(windows))]
    let _ = part;
}

/// Renommage final `.part` → fichier. Sans écrasement autorisé : lien dur
/// (échoue atomiquement si la cible existe, aucune fenêtre de course) puis
/// suppression du `.part` ; repli test + renommage si le volume ne gère pas
/// les liens durs (FAT, partage réseau).
async fn finalize_local(part: &Path, final_path: &Path, overwrite: bool) -> Result<(), SftpError> {
    let lerr = |e: std::io::Error| SftpError::local(final_path, &e);
    if overwrite {
        return tokio::fs::rename(part, final_path).await.map_err(lerr);
    }
    match tokio::fs::hard_link(part, final_path).await {
        Ok(()) => tokio::fs::remove_file(part).await.map_err(|e| SftpError::local(part, &e)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(SftpError::AlreadyExists(final_path.display().to_string()))
        }
        Err(_) => {
            if local_lstat(final_path)?.is_some() {
                return Err(SftpError::AlreadyExists(final_path.display().to_string()));
            }
            tokio::fs::rename(part, final_path).await.map_err(lerr)
        }
    }
}

/// Télécharge `src` dans `part` à partir de `offset`.
async fn fetch(
    ctx: &Ctx<'_>,
    src: &str,
    part: &Path,
    offset: u64,
    mtime: Option<u64>,
    fresh: bool,
    announced: u64,
) -> Result<(), SftpError> {
    let sftp = ctx.sftp;
    let handle = cancellable(ctx.cancel, async {
        sftp.raw().open(src, OpenFlags::READ, FileAttributes::empty()).await.map_err(sftp.err(src))
    })
    .await?
    .handle;
    let res = async {
        let lerr = |e: std::io::Error| SftpError::local(part, &e);
        let mut opts = tokio::fs::OpenOptions::new();
        opts.write(true);
        if fresh {
            opts.create_new(true);
        } else {
            opts.create(true).truncate(offset == 0);
        }
        // V3 B6 : un point d'analyse (lien, jonction) est ouvert LUI-MÊME,
        // jamais suivi ; refusé ensuite s'il n'est pas un fichier ordinaire.
        #[cfg(windows)]
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        // 7.1.2 : sous Unix, un `.part` lien symbolique n'est jamais suivi (ELOOP : refusé,
        // cible intacte) ; droits du fichier reçu inchangés (habituels).
        #[cfg(unix)]
        opts.custom_flags(libc::O_NOFOLLOW);
        let mut f = opts.open(part).await.map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                SftpError::AlreadyExists(part.display().to_string())
            } else {
                lerr(e)
            }
        })?;
        let md = f.metadata().await.map_err(lerr)?;
        if !md.is_file() || md.file_type().is_symlink() {
            return Err(SftpError::Local(tr_fmt!(
                "{} : fichier de reprise qui n'est pas un fichier ordinaire, refusé",
                "{}: resume file is not a regular file, refused",
                part.display()
            )));
        }
        if offset > 0 {
            f.set_len(offset).await.map_err(lerr)?;
            f.seek(std::io::SeekFrom::Start(offset)).await.map_err(lerr)?;
        }
        // V7 (audit) : plafond = taille annoncée + marge (`MAX_DOWNLOAD_OVERRUN_BYTES`).
        let limit = announced.saturating_add(ctx.sftp.info().max_download_overrun);
        pull(ctx, &handle, src, &mut f, offset, limit).await?;
        f.flush().await.map_err(lerr)?;
        f.sync_all().await.map_err(lerr)?;
        // V7 : marque écrite AVANT la date de modification (écrire un flux la change).
        mark_internet_zone(part).await;
        if let (true, Some(t)) = (ctx.opts.preserve_mtime, mtime) {
            let std = f.into_std().await;
            let t = UNIX_EPOCH + Duration::from_secs(t);
            tokio::task::spawn_blocking(move || std.set_modified(t))
                .await
                .map_err(|e| SftpError::Local(e.to_string()))?
                .map_err(lerr)?;
        }
        Ok(())
    }
    .await;
    match res {
        Ok(()) => {
            let _ = sftp.raw().close(handle).await;
        }
        Err(_) => close_nowait(sftp, handle),
    }
    res
}

/// Lectures pipelinées, écrites dans l'ordre. Lit jusqu'à EOF (la taille
/// annoncée n'est jamais utilisée pour allouer ni pour s'arrêter).
async fn pull(
    ctx: &Ctx<'_>,
    handle: &str,
    src: &str,
    f: &mut tokio::fs::File,
    start: u64,
    limit: u64,
) -> Result<(), SftpError> {
    let raw = ctx.sftp.raw();
    let err = ctx.sftp.err(src);
    let info = ctx.sftp.info();
    let chunk = info.read_chunk;
    let read_at = |off: u64, len: u32| async move { (off, len, raw.read(handle, off, len).await) };
    let overflow = || SftpError::Protocol(tr("position hors limites", "position out of bounds").into());
    let too_big = || {
        SftpError::Local(
            tr(
                "fichier plus gros que la taille annoncée par le serveur : téléchargement arrêté",
                "file larger than the size announced by the server: download stopped",
            )
            .into(),
        )
    };
    let mut q = FuturesOrdered::new();
    let (mut next, mut pos) = (start, start);
    loop {
        while q.len() < info.in_flight {
            q.push_back(read_at(next, chunk));
            next = next.checked_add(u64::from(chunk)).ok_or_else(overflow)?;
        }
        let item = tokio::select! {
            biased;
            _ = ctx.cancel.cancelled() => return Err(SftpError::Cancelled),
            r = q.next() => r,
        };
        let Some((off, len, res)) = item else { return Ok(()) };
        let data = match res {
            Ok(d) => d.data,
            // Fin de fichier : les requêtes suivantes (plus loin) sont abandonnées.
            Err(e) if SftpError::is_eof(&e) => return Ok(()),
            Err(e) => return Err(err(e)),
        };
        let n = u64::try_from(data.len()).map_err(|_| overflow())?;
        if n > u64::from(len) || off != pos {
            return Err(SftpError::Protocol(
                tr("réponse READ incohérente", "inconsistent READ response").into(),
            ));
        }
        if n == 0 {
            return Ok(());
        }
        write_local(f, &data, ctx).await?;
        pos = pos.checked_add(n).ok_or_else(overflow)?;
        if pos > limit {
            return Err(too_big());
        }
        // Lecture courte : on complète le trou avant de continuer (rare).
        let end = off.checked_add(u64::from(len)).ok_or_else(overflow)?;
        while pos < end {
            let want = u32::try_from(end.saturating_sub(pos)).unwrap_or(chunk);
            let r = cancellable(ctx.cancel, async { Ok(raw.read(handle, pos, want).await) }).await?;
            let d = match r {
                Ok(d) => d.data,
                Err(e) if SftpError::is_eof(&e) => return Ok(()),
                Err(e) => return Err(err(e)),
            };
            let m = u64::try_from(d.len()).map_err(|_| overflow())?;
            if m == 0 {
                return Ok(());
            }
            if m > u64::from(want) {
                return Err(SftpError::Protocol(
                    tr("réponse READ incohérente", "inconsistent READ response").into(),
                ));
            }
            write_local(f, &d, ctx).await?;
            pos = pos.checked_add(m).ok_or_else(overflow)?;
            if pos > limit {
                return Err(too_big());
            }
        }
    }
}

async fn write_local(f: &mut tokio::fs::File, data: &[u8], ctx: &Ctx<'_>) -> Result<(), SftpError> {
    f.write_all(data).await.map_err(|e| SftpError::Local(tr_fmt!("écriture : {e}", "write: {e}")))?;
    ctx.progress.add(u64::try_from(data.len()).unwrap_or(0));
    Ok(())
}

// ---------------------------------------------------------------- envoi

async fn upload_file(
    ctx: &Ctx<'_>,
    src: PathBuf,
    dir: String,
    name: String,
    size: u64,
    mtime: Option<u64>,
) -> Result<(Outcome, Vec<String>), SftpError> {
    let sftp = ctx.sftp;
    let final_path = remote_join(&dir, &name)?;
    let part_path = remote_join(&dir, &format!("{name}.part"))?;
    let dst = remote_exists(sftp, &final_path).await?;
    let part = remote_exists(sftp, &part_path).await?.map(|e| e.size);
    let exists = |n: String| {
        let p = remote_join(&dir, &n);
        async move { Ok(remote_exists(sftp, &p?).await?.is_some()) }
    };
    let (decision, warning) = decide(ctx, Direction::Upload, &name, size, mtime, dst, part, exists).await?;
    let (name, offset, overwrite) = match decision {
        Decision::Skip => {
            ctx.progress.discount(size);
            ctx.progress.file_done();
            return Ok((Outcome::Skipped, warning.into_iter().collect()));
        }
        Decision::Write { name, offset, overwrite } => (name, offset, overwrite),
    };
    let final_path = remote_join(&dir, &name)?;
    let part_path = remote_join(&dir, &format!("{name}.part"))?;
    ctx.progress.discount(offset);
    match send(ctx, &src, &part_path, offset, mtime).await {
        Ok(()) => {}
        Err(SftpError::Cancelled) => {
            // Envoyé après la fermeture du handle : le serveur traite dans l'ordre.
            use futures_util::FutureExt;
            let _ = sftp.raw().remove(part_path.as_str()).now_or_never();
            return Err(SftpError::Cancelled);
        }
        Err(e) => return Err(e),
    }
    remote_rename(sftp, &part_path, &final_path, overwrite).await?;
    ctx.progress.file_done();
    Ok((Outcome::Done, Vec::new()))
}

async fn send(
    ctx: &Ctx<'_>,
    src: &Path,
    part: &str,
    offset: u64,
    mtime: Option<u64>,
) -> Result<(), SftpError> {
    let sftp = ctx.sftp;
    let lerr = |e: std::io::Error| SftpError::local(src, &e);
    let mut f = tokio::fs::File::open(src).await.map_err(lerr)?;
    if offset > 0 {
        f.seek(std::io::SeekFrom::Start(offset)).await.map_err(lerr)?;
    }
    let mut flags = OpenFlags::WRITE | OpenFlags::CREATE;
    if offset == 0 {
        flags |= OpenFlags::TRUNCATE;
    }
    let handle = cancellable(ctx.cancel, async {
        sftp.raw().open(part, flags, FileAttributes::empty()).await.map_err(sftp.err(part))
    })
    .await?
    .handle;
    match push(ctx, &handle, part, &mut f, offset).await {
        Ok(()) => {
            // Erreur de fermeture significative (écriture différée côté serveur).
            sftp.raw().close(handle).await.map_err(sftp.err(part))?;
        }
        Err(e) => {
            close_nowait(sftp, handle);
            return Err(e);
        }
    }
    if let (true, Some(t)) = (ctx.opts.preserve_mtime, mtime.and_then(|t| u32::try_from(t).ok())) {
        let attrs = FileAttributes { atime: Some(t), mtime: Some(t), ..FileAttributes::empty() };
        sftp.raw().setstat(part, attrs).await.map_err(sftp.err(part))?;
    }
    Ok(())
}

/// Écritures pipelinées depuis le fichier local, jusqu'à sa fin.
async fn push(
    ctx: &Ctx<'_>,
    handle: &str,
    dst: &str,
    f: &mut tokio::fs::File,
    start: u64,
) -> Result<(), SftpError> {
    let raw = ctx.sftp.raw();
    let err = ctx.sftp.err(dst);
    let info = ctx.sftp.info();
    let chunk = usize::try_from(info.write_chunk).unwrap_or(32 * 1024);
    let write_at = |off: u64, data: Vec<u8>| async move {
        let n = u64::try_from(data.len()).unwrap_or(0);
        (n, raw.write(handle, off, data).await)
    };
    let mut q = FuturesOrdered::new();
    let mut off = start;
    let mut eof = false;
    loop {
        while !eof && q.len() < info.in_flight {
            let mut buf = vec![0u8; chunk];
            let mut n = 0usize;
            // Remplit le bloc (une lecture peut être courte).
            while n < chunk {
                let rest = buf.get_mut(n..).unwrap_or_default();
                let r = f
                    .read(rest)
                    .await
                    .map_err(|e| SftpError::Local(tr_fmt!("lecture : {e}", "read: {e}")))?;
                if r == 0 {
                    eof = true;
                    break;
                }
                n = n.saturating_add(r);
            }
            if n == 0 {
                break;
            }
            buf.truncate(n);
            let len = u64::try_from(n)
                .map_err(|_| SftpError::Local(tr("bloc trop grand", "block too large").into()))?;
            q.push_back(write_at(off, buf));
            off = off
                .checked_add(len)
                .ok_or_else(|| SftpError::Local(tr("fichier trop grand", "file too large").into()))?;
        }
        let item = tokio::select! {
            biased;
            _ = ctx.cancel.cancelled() => return Err(SftpError::Cancelled),
            r = q.next() => r,
        };
        match item {
            None => return Ok(()),
            Some((n, Ok(_))) => ctx.progress.add(n),
            Some((_, Err(e))) => return Err(err(e)),
        }
    }
}
