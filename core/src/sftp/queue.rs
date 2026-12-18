//! File de transferts : parallélisme réglable (1 à 4), annulation,
//! reprise des échecs, instantanés observables (≤ ~5/s, aucun minuteur au
//! repos). Chaque travail tourne dans une tâche isolée (une panique devient
//! un échec) ; la file possède ses tâches et les interrompt à sa destruction.

use std::panic::AssertUnwindSafe;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use tokio::sync::{mpsc, watch, Notify};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::transfer::{self, Conflicts, Ctx, Outcome, Progress};
use super::{ConflictRequest, Direction, FileFailure, Sftp, SftpError, TransferItem, TransferOptions};
use crate::limits::{
    CANCEL_GRACE, DEFAULT_PARALLEL_TRANSFERS, MAX_PARALLEL_TRANSFERS, MAX_TRANSFER_QUEUE,
    MIN_PARALLEL_TRANSFERS, TRANSFER_SNAPSHOT_INTERVAL,
};

pub type JobId = u64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobState {
    Queued,
    Running,
    Done,
    Skipped,
    Failed(String),
    Cancelled,
}

impl JobState {
    pub fn is_finished(&self) -> bool {
        !matches!(self, Self::Queued | Self::Running)
    }
}

/// Vue d'un travail dans un instantané.
#[derive(Debug, Clone)]
pub struct JobView {
    pub id: JobId,
    pub name: Arc<str>,
    pub direction: Direction,
    pub state: JobState,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub files_done: u64,
    pub files_total: u64,
    /// Débit (moyenne glissante pendant le transfert, moyenne globale à la fin), octets/s.
    pub speed_bps: u64,
    pub eta: Option<Duration>,
    pub elapsed: Duration,
    /// Avertissements (noms refusés, liens ignorés…), connus à la fin.
    pub warnings: Arc<[String]>,
    /// V3 E : fichiers en échec d'un job de dossier (≤ `MAX_JOB_FAILURES`)
    /// et nombre total d'échecs (au-delà de la liste : comptés seulement).
    pub failures: Arc<[FileFailure]>,
    pub failed: u64,
}

impl JobView {
    /// « Terminé avec N erreurs » : job de dossier allé au bout avec des échecs.
    pub fn done_with_errors(&self) -> bool {
        self.state == JobState::Done && self.failed > 0
    }

    /// Entièrement réussi (règle de « Déplacer » : seule issue qui autorise la
    /// suppression de la source).
    pub fn fully_succeeded(&self) -> bool {
        self.state == JobState::Done && self.failed == 0 && self.warnings.is_empty()
    }
}

#[derive(Debug, Clone, Default)]
pub struct QueueSnapshot {
    pub jobs: Vec<JobView>,
    pub parallelism: u8,
    pub running: usize,
    pub queued: usize,
}

impl QueueSnapshot {
    /// Plus rien en attente ni en cours.
    pub fn is_idle(&self) -> bool {
        self.running == 0 && self.queued == 0
    }

    pub fn job(&self, id: JobId) -> Option<&JobView> {
        self.jobs.iter().find(|j| j.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueueError {
    Full(usize),
    Parallelism(u8),
}

/// V5.2 : messages en paire FR/EN (langue effective au moment de l'affichage).
impl std::fmt::Display for QueueError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Self::Full(n) => crate::tr_fmt!(
                "file de transferts pleine ({n} éléments au plus) : retirez les transferts terminés",
                "transfer queue full ({n} items at most): remove completed transfers"
            ),
            Self::Parallelism(n) => crate::tr_fmt!(
                "nombre de transferts simultanés invalide : {n} (de {MIN_PARALLEL_TRANSFERS} à {MAX_PARALLEL_TRANSFERS})",
                "invalid number of simultaneous transfers: {n} ({MIN_PARALLEL_TRANSFERS} to {MAX_PARALLEL_TRANSFERS})"
            ),
        };
        f.write_str(&s)
    }
}

struct Job {
    id: JobId,
    item: TransferItem,
    name: Arc<str>,
    state: JobState,
    progress: Arc<Progress>,
    cancel: CancellationToken,
    warnings: Arc<[String]>,
    failures: Arc<[FileFailure]>,
    failed: u64,
    started: Option<Instant>,
    elapsed: Duration,
    task: Option<JoinHandle<()>>,
    /// Débit lissé et dernier échantillon (instant, octets).
    speed: u64,
    sample: Option<(Instant, u64)>,
}

struct State {
    jobs: Vec<Job>,
    parallelism: u8,
    running: usize,
    next_id: JobId,
    /// File détruite : plus aucune tâche lancée.
    closed: bool,
}

struct Shared {
    state: Mutex<State>,
    /// Signal « instantané à publier » (coalescent).
    dirty: Arc<Notify>,
    snap: watch::Sender<QueueSnapshot>,
    sftp: Sftp,
    conflicts: Conflicts,
    opts: TransferOptions,
    /// Runtime capturé à la création : la file peut être pilotée depuis
    /// n'importe quel thread (y compris le thread UI).
    rt: tokio::runtime::Handle,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// File de transferts d'une session SFTP.
pub struct TransferQueue {
    shared: Arc<Shared>,
    publisher: JoinHandle<()>,
}

impl Drop for TransferQueue {
    fn drop(&mut self) {
        self.publisher.abort();
        let mut st = self.shared.lock();
        st.closed = true;
        for j in &mut st.jobs {
            j.cancel.cancel();
            if let Some(t) = j.task.take() {
                t.abort();
            }
        }
    }
}

fn rate(bytes: u64, d: Duration) -> u64 {
    let ms = d.as_millis().max(1);
    u64::try_from(u128::from(bytes).saturating_mul(1000) / ms).unwrap_or(u64::MAX)
}

impl TransferQueue {
    /// Crée la file (dans un runtime tokio). Les conflits sont posés sur
    /// `conflicts` ; sans interface (`None`), un conflit vaut « ignorer ».
    pub fn new(sftp: Sftp, conflicts: Option<mpsc::Sender<ConflictRequest>>, opts: TransferOptions) -> Self {
        let dirty = Arc::new(Notify::new());
        let (snap, _) = watch::channel(QueueSnapshot {
            parallelism: DEFAULT_PARALLEL_TRANSFERS,
            ..QueueSnapshot::default()
        });
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                jobs: Vec::new(),
                parallelism: DEFAULT_PARALLEL_TRANSFERS,
                running: 0,
                next_id: 1,
                closed: false,
            }),
            dirty: Arc::clone(&dirty),
            snap,
            sftp,
            conflicts: Conflicts::new(conflicts),
            opts,
            rt: tokio::runtime::Handle::current(),
        });
        let publisher = shared.rt.spawn(publish_loop(Arc::downgrade(&shared), dirty));
        Self { shared, publisher }
    }

    /// Instantanés (au plus ~5 par seconde ; le dernier état est toujours publié).
    pub fn subscribe(&self) -> watch::Receiver<QueueSnapshot> {
        self.shared.snap.subscribe()
    }

    /// Instantané immédiat.
    pub fn snapshot(&self) -> QueueSnapshot {
        build_snapshot(&self.shared)
    }

    /// Ajoute un élément.
    pub fn push(&self, item: TransferItem) -> Result<JobId, QueueError> {
        self.push_all(vec![item]).map(|v| v.into_iter().next().unwrap_or_default())
    }

    /// Ajoute plusieurs éléments (tout ou rien si la file déborderait).
    pub fn push_all(&self, items: Vec<TransferItem>) -> Result<Vec<JobId>, QueueError> {
        let ids = {
            let mut st = self.shared.lock();
            if st.jobs.len().saturating_add(items.len()) > MAX_TRANSFER_QUEUE {
                return Err(QueueError::Full(MAX_TRANSFER_QUEUE));
            }
            let mut ids = Vec::with_capacity(items.len());
            for item in items {
                let id = st.next_id;
                st.next_id = st.next_id.saturating_add(1);
                st.jobs.push(Job {
                    id,
                    name: Arc::from(item.display_name()),
                    item,
                    state: JobState::Queued,
                    progress: Arc::new(Progress::new(Arc::clone(&self.shared.dirty))),
                    cancel: CancellationToken::new(),
                    warnings: Arc::from(Vec::new()),
                    failures: Arc::from(Vec::new()),
                    failed: 0,
                    started: None,
                    elapsed: Duration::ZERO,
                    task: None,
                    speed: 0,
                    sample: None,
                });
                ids.push(id);
            }
            ids
        };
        schedule(&self.shared);
        Ok(ids)
    }

    /// Annule un travail en attente ou en cours (`.part` supprimé).
    pub fn cancel(&self, id: JobId) -> bool {
        let mut st = self.shared.lock();
        let Some(j) = st.jobs.iter_mut().find(|j| j.id == id) else { return false };
        let ok = cancel_job(j);
        drop(st);
        self.shared.dirty.notify_one();
        ok
    }

    pub fn cancel_all(&self) {
        for j in &mut self.shared.lock().jobs {
            cancel_job(j);
        }
        self.shared.dirty.notify_one();
    }

    /// Remet en attente les travaux échoués ; renvoie leur nombre.
    pub fn retry_failed(&self) -> usize {
        let n = {
            let mut st = self.shared.lock();
            let mut n = 0usize;
            for j in st.jobs.iter_mut().filter(|j| matches!(j.state, JobState::Failed(_))) {
                j.state = JobState::Queued;
                j.progress = Arc::new(Progress::new(Arc::clone(&self.shared.dirty)));
                j.cancel = CancellationToken::new();
                j.warnings = Arc::from(Vec::new());
                j.failures = Arc::from(Vec::new());
                j.failed = 0;
                j.speed = 0;
                j.sample = None;
                n = n.saturating_add(1);
            }
            n
        };
        schedule(&self.shared);
        n
    }

    /// V3 E : « Relancer les échecs » d'un job de dossier : un travail par
    /// fichier en échec (même destination, reprise du `.part` existant via
    /// la question de conflit) ; la liste est retirée du job d'origine.
    pub fn retry_failures(&self, id: JobId) -> Result<Vec<JobId>, QueueError> {
        let items: Vec<TransferItem> = {
            let mut st = self.shared.lock();
            let Some(j) = st.jobs.iter_mut().find(|j| j.id == id && j.state.is_finished()) else {
                return Ok(Vec::new());
            };
            let items: Vec<TransferItem> = j.failures.iter().map(|f| f.retry.clone()).collect();
            if st.jobs.len().saturating_add(items.len()) > MAX_TRANSFER_QUEUE {
                return Err(QueueError::Full(MAX_TRANSFER_QUEUE));
            }
            if let Some(j) = st.jobs.iter_mut().find(|j| j.id == id) {
                j.failures = Arc::from(Vec::new());
            }
            items
        };
        self.shared.dirty.notify_one();
        self.push_all(items)
    }

    /// Retire les travaux terminés ; renvoie leur nombre.
    pub fn clear_finished(&self) -> usize {
        let mut st = self.shared.lock();
        let before = st.jobs.len();
        st.jobs.retain(|j| !j.state.is_finished());
        let n = before.saturating_sub(st.jobs.len());
        drop(st);
        self.shared.dirty.notify_one();
        n
    }

    /// Transferts simultanés (1 à 4), modifiable à tout moment.
    pub fn set_parallelism(&self, n: u8) -> Result<(), QueueError> {
        if !(MIN_PARALLEL_TRANSFERS..=MAX_PARALLEL_TRANSFERS).contains(&n) {
            return Err(QueueError::Parallelism(n));
        }
        self.shared.lock().parallelism = n;
        schedule(&self.shared);
        Ok(())
    }

    pub fn parallelism(&self) -> u8 {
        self.shared.lock().parallelism
    }

    /// Oublie le choix « pour tous » des conflits.
    pub fn clear_conflict_policy(&self) {
        self.shared.conflicts.clear();
    }
}

fn cancel_job(j: &mut Job) -> bool {
    match j.state {
        JobState::Queued => {
            j.state = JobState::Cancelled;
            true
        }
        JobState::Running => {
            j.cancel.cancel();
            true
        }
        _ => false,
    }
}

/// Lance des travaux tant que le parallélisme le permet.
fn schedule(shared: &Arc<Shared>) {
    let mut st = shared.lock();
    while !st.closed && st.running < usize::from(st.parallelism) {
        let Some(j) = st.jobs.iter_mut().find(|j| j.state == JobState::Queued) else { break };
        j.state = JobState::Running;
        j.started = Some(Instant::now());
        let fut =
            job_task(Arc::clone(shared), j.id, j.item.clone(), Arc::clone(&j.progress), j.cancel.clone());
        j.task = Some(shared.rt.spawn(fut));
        st.running = st.running.saturating_add(1);
    }
    drop(st);
    shared.dirty.notify_one();
}

async fn job_task(
    shared: Arc<Shared>,
    id: JobId,
    item: TransferItem,
    progress: Arc<Progress>,
    cancel: CancellationToken,
) {
    let mut ctx = Ctx {
        sftp: &shared.sftp,
        cancel: &cancel,
        progress: &progress,
        conflicts: &shared.conflicts,
        opts: shared.opts,
        warnings: Vec::new(),
        failures: Vec::new(),
        failed: 0,
    };
    // Une panique dans le transfert devient un échec : la file continue.
    // V3 E : une requête de préparation (LSTAT, listing…) sans réponse
    // n'écoutait pas l'annulation (attente jusqu'au délai de 60 s). Après
    // « Annuler », le transfert a `CANCEL_GRACE` pour s'arrêter proprement
    // (suppression du `.part`), puis il est abandonné.
    let res = {
        let run = AssertUnwindSafe(transfer::run(&mut ctx, &item)).catch_unwind();
        tokio::pin!(run);
        tokio::select! {
            r = &mut run => r,
            () = async {
                cancel.cancelled().await;
                tokio::time::sleep(CANCEL_GRACE).await;
            } => Ok(Err(SftpError::Cancelled)),
        }
    };
    let (warnings, failures, failed) = (ctx.warnings, ctx.failures, ctx.failed);
    let state = match res {
        Ok(Ok(Outcome::Done)) => JobState::Done,
        Ok(Ok(Outcome::Skipped)) => JobState::Skipped,
        Ok(Err(SftpError::Cancelled)) => JobState::Cancelled,
        Ok(Err(e)) => JobState::Failed(e.to_string()),
        Err(_) => JobState::Failed(
            crate::display::tr("erreur interne pendant le transfert", "internal error during the transfer")
                .into(),
        ),
    };
    {
        let mut st = shared.lock();
        st.running = st.running.saturating_sub(1);
        if let Some(j) = st.jobs.iter_mut().find(|j| j.id == id) {
            j.state = state;
            j.warnings = Arc::from(warnings);
            j.failures = Arc::from(failures);
            j.failed = failed;
            j.elapsed = j.started.map(|t| t.elapsed()).unwrap_or_default();
            j.speed = rate(progress.bytes_done.load(Ordering::Relaxed), j.elapsed);
            j.task = None;
        }
    }
    schedule(&shared);
}

/// Construit un instantané (et met à jour les débits lissés).
fn build_snapshot(shared: &Shared) -> QueueSnapshot {
    let now = Instant::now();
    let mut st = shared.lock();
    let mut snap =
        QueueSnapshot { parallelism: st.parallelism, running: st.running, ..QueueSnapshot::default() };
    snap.jobs.reserve(st.jobs.len());
    for j in &mut st.jobs {
        let p = &j.progress;
        let done = p.bytes_done.load(Ordering::Relaxed);
        let total = p.bytes_total.load(Ordering::Relaxed);
        let elapsed = match (&j.state, j.started) {
            (JobState::Running, Some(t)) => now.saturating_duration_since(t),
            _ => j.elapsed,
        };
        if j.state == JobState::Running {
            match j.sample {
                Some((t0, b0)) if now.saturating_duration_since(t0) >= Duration::from_millis(100) => {
                    let inst = rate(done.saturating_sub(b0), now.saturating_duration_since(t0));
                    // Moyenne glissante exponentielle (70 % ancien, 30 % nouveau).
                    j.speed = if j.speed == 0 {
                        inst
                    } else {
                        j.speed.saturating_mul(7).saturating_add(inst.saturating_mul(3)) / 10
                    };
                    j.sample = Some((now, done));
                }
                Some(_) => {}
                None => j.sample = Some((now, done)),
            }
        }
        if j.state == JobState::Queued {
            snap.queued = snap.queued.saturating_add(1);
        }
        let eta = (j.state == JobState::Running && j.speed > 0 && total > done)
            .then(|| Duration::from_secs(total.saturating_sub(done) / j.speed));
        snap.jobs.push(JobView {
            id: j.id,
            name: Arc::clone(&j.name),
            direction: j.item.direction(),
            state: j.state.clone(),
            bytes_done: done,
            bytes_total: total,
            files_done: p.files_done.load(Ordering::Relaxed),
            files_total: p.files_total.load(Ordering::Relaxed),
            speed_bps: j.speed,
            eta,
            elapsed,
            warnings: Arc::clone(&j.warnings),
            failures: Arc::clone(&j.failures),
            failed: j.failed,
        });
    }
    snap
}

/// Publie un instantané à chaque signal, au plus une fois par intervalle.
/// Au repos : attente du signal, sans minuteur.
async fn publish_loop(shared: Weak<Shared>, dirty: Arc<Notify>) {
    let mut last: Option<Instant> = None;
    loop {
        dirty.notified().await;
        if let Some(t) = last {
            let wait = (t + TRANSFER_SNAPSHOT_INTERVAL).saturating_duration_since(Instant::now());
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
        }
        let Some(s) = shared.upgrade() else { return };
        let snap = build_snapshot(&s);
        s.snap.send_replace(snap);
        drop(s);
        last = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sftp::SftpOptions;

    /// Serveur SFTP minimal (INIT seulement) sur un tube en mémoire.
    struct Mini;
    impl russh_sftp::server::Handler for Mini {
        type Error = russh_sftp::protocol::StatusCode;
        fn unimplemented(&self) -> Self::Error {
            russh_sftp::protocol::StatusCode::OpUnsupported
        }
    }

    async fn session() -> Sftp {
        let (a, b) = tokio::io::duplex(64 * 1024);
        russh_sftp::server::run(b, Mini).await;
        Sftp::new(a, SftpOptions { request_timeout: Duration::from_secs(5), ..Default::default() })
            .await
            .unwrap()
    }

    async fn wait_idle(q: &TransferQueue, n: usize) -> QueueSnapshot {
        let mut rx = q.subscribe();
        loop {
            let s = rx.borrow_and_update().clone();
            if s.is_idle() && s.jobs.len() == n {
                return s;
            }
            tokio::time::timeout(Duration::from_secs(10), rx.changed()).await.unwrap().unwrap();
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn panic_in_task_is_isolated() {
        let q = TransferQueue::new(session().await, None, TransferOptions::default());
        let mk = |n: &str| TransferItem::Upload {
            // 7.1.2 : dossier absent sous Windows comme sous Unix.
            local: std::path::Path::new(if cfg!(windows) { "C:\\inexistant" } else { "/inexistant" }).join(n),
            remote_dir: "/".into(),
            name: None,
        };
        let ids = q.push_all(vec![mk(transfer::PANIC_TEST_NAME), mk("autre")]).unwrap();
        let s = wait_idle(&q, 2).await;
        assert_eq!(
            s.job(ids[0]).unwrap().state,
            JobState::Failed("erreur interne pendant le transfert".into())
        );
        // La file a continué : le second travail a été exécuté (et a échoué normalement).
        assert!(matches!(&s.job(ids[1]).unwrap().state, JobState::Failed(m) if m.contains("introuvable")));
        // Et elle accepte encore du travail.
        q.push(mk("encore")).unwrap();
        let s = wait_idle(&q, 3).await;
        assert_eq!(s.jobs.len(), 3);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn limits_and_parallelism_validation() {
        let q = TransferQueue::new(session().await, None, TransferOptions::default());
        assert_eq!(q.parallelism(), DEFAULT_PARALLEL_TRANSFERS);
        assert_eq!(q.set_parallelism(0), Err(QueueError::Parallelism(0)));
        assert_eq!(q.set_parallelism(5), Err(QueueError::Parallelism(5)));
        q.set_parallelism(1).unwrap();
        // Débordement : tout ou rien.
        let item = TransferItem::Upload {
            local: std::path::PathBuf::from("C:\\inexistant\\x"),
            remote_dir: "/".into(),
            name: None,
        };
        let too_many = vec![item.clone(); MAX_TRANSFER_QUEUE + 1];
        assert_eq!(q.push_all(too_many), Err(QueueError::Full(MAX_TRANSFER_QUEUE)));
        assert!(q.snapshot().jobs.is_empty());
    }
}
