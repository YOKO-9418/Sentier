//! Vue Fichiers (F6, style WinSCP « Commander ») : panneau local et
//! distant, opérations, file de transferts, conflits.
//!
//! Toute I/O se fait hors du thread UI (tâches tokio ou threads bloquants) ;
//! les listes sont lues de façon incrémentale et annulable, et affichées
//! dans des modèles virtualisés (`ListView`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use slint::{Model, ModelRc, SharedString, VecModel};
use sshclient_core::fileclip::{self, Paste};
use sshclient_core::sftp::names::{
    display_name, remote_join, remote_parent, safe_local_name, sanitize_local_name, valid_remote_name,
};
use sshclient_core::sftp::{
    list_local, list_remote, local_count, local_delete, local_mkdir, local_rename, realpath, remote_chmod,
    remote_count, remote_delete, remote_mkdir, remote_rename, ConflictAction, ConflictChoice,
    ConflictRequest, Count, Direction, Entry, EntryKind, JobId, JobState, QueueSnapshot, Sftp, SftpError,
    TransferItem, TransferOptions, TransferQueue,
};
use sshclient_core::ssh::Connection;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::dialogs::DialogSpec;
use super::tabs::TabKind;
use super::{post, App};
use crate::i18n::common;
use crate::i18n::files as tr;
use crate::settings::Settings;
use crate::ui::{FileRow, FilesState, IconName, TransferRow};

const LOCAL: usize = 0;
const REMOTE: usize = 1;

/// Ligne affichée : parent (`..`) ou entrée.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RowRef {
    Parent,
    Entry(usize),
}

/// Un panneau.
pub struct Side {
    pub path: String,
    entries: Vec<Entry>,
    rows: Vec<RowRef>,
    selected: BTreeSet<String>,
    cursor: usize,
    anchor: usize,
    sort_col: i32,
    desc: bool,
    loading: bool,
    info: String,
    /// V5.2 : décompte (éléments, refusés) du dernier listage réussi, pour
    /// reformuler `info` dans une autre langue (`None` : erreur ou en cours).
    info_counts: Option<(usize, usize)>,
    cancel: Option<CancellationToken>,
    model: Rc<VecModel<FileRow>>,
}

impl Side {
    fn new() -> Self {
        Self {
            path: String::new(),
            entries: Vec::new(),
            rows: Vec::new(),
            selected: BTreeSet::new(),
            cursor: 0,
            anchor: 0,
            sort_col: 0,
            desc: false,
            loading: false,
            info: String::new(),
            info_counts: None,
            cancel: None,
            model: Rc::new(VecModel::default()),
        }
    }

    fn entry_at(&self, row: usize) -> Option<&Entry> {
        match self.rows.get(row)? {
            RowRef::Entry(i) => self.entries.get(*i),
            RowRef::Parent => None,
        }
    }

    /// Entrées visées : la sélection, sinon la ligne du curseur. V3 F : un nom
    /// distant non UTF-8 n'est JAMAIS visé (aucune opération possible).
    fn targets(&self) -> Vec<Entry> {
        self.raw_targets().into_iter().filter(|e| !e.non_utf8).collect()
    }

    fn raw_targets(&self) -> Vec<Entry> {
        let sel: Vec<Entry> =
            self.entries.iter().filter(|e| self.selected.contains(&e.name)).cloned().collect();
        if !sel.is_empty() {
            return sel;
        }
        self.entry_at(self.cursor).cloned().into_iter().collect()
    }

    /// V3 F : la sélection contient un nom non UTF-8 (écarté des opérations).
    fn has_non_utf8_target(&self) -> bool {
        self.raw_targets().iter().any(|e| e.non_utf8)
    }

    fn select_range(&mut self, a: usize, b: usize) {
        self.selected.clear();
        for r in a.min(b)..=a.max(b) {
            if let Some(e) = self.entry_at(r) {
                let n = e.name.clone();
                self.selected.insert(n);
            }
        }
    }
}

/// 7.1.1 : presse-papiers INTERNE de la vue Fichiers (jamais celui de Windows) :
/// panneau et dossier source, entrées retenues (au plus `MAX_CLIP_ITEMS`),
/// Couper ou Copier. Vidé au verrouillage ; disparaît avec l'onglet (fermeture,
/// déconnexion).
#[derive(Clone)]
struct Clip {
    side: usize,
    dir: String,
    entries: Vec<Entry>,
    cut: bool,
}

/// 7.1.1 : opération de presse-papiers demandée au clavier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipKey {
    Copy,
    Cut,
    Paste,
}

/// 7.1.1 : touche de presse-papiers de la vue Fichiers. Par défaut Ctrl+Maj+C/X/V ;
/// option « Ctrl+C/X/V simples » (`simple`) : Ctrl+C/X/V, et alors Ctrl+Maj+C/X/V
/// ne font plus rien ici. Jamais avec Alt (AltGr). Slint peut donner la lettre
/// ou le caractère de contrôle (U+0003, U+0018, U+0016).
pub fn clip_key(c: char, ctrl: bool, alt: bool, shift: bool, simple: bool) -> Option<ClipKey> {
    if !ctrl || alt || shift == simple {
        return None;
    }
    match c {
        'c' | 'C' | '\u{3}' => Some(ClipKey::Copy),
        'x' | 'X' | '\u{18}' => Some(ClipKey::Cut),
        'v' | 'V' | '\u{16}' => Some(ClipKey::Paste),
        _ => None,
    }
}

pub struct FilesTab {
    pub sides: [Side; 2],
    pub active: usize,
    pub hide_local: bool,
    pub show_hidden: bool,
    pub queue_visible: bool,
    pub parallel: u8,
    pub status: String,
    pub sftp: Option<Sftp>,
    pub queue: Option<TransferQueue>,
    pub snapshot: Option<QueueSnapshot>,
    transfers: Rc<VecModel<TransferRow>>,
    /// Déplacements inter-panneaux : source à supprimer après succès du job.
    moves: Vec<(JobId, usize, String)>,
    /// Jobs déjà pris en compte (rafraîchissement des listes).
    seen_done: BTreeSet<JobId>,
    preserve_mtime: bool,
    tasks: Vec<tokio::task::AbortHandle>,
    clip: Option<Clip>,
}

impl Drop for FilesTab {
    fn drop(&mut self) {
        for s in &self.sides {
            if let Some(c) = &s.cancel {
                c.cancel();
            }
        }
        for t in &self.tasks {
            t.abort();
        }
        // Annulation explicite : les `.part` sont supprimés, aucun fichier final tronqué.
        if let Some(q) = &self.queue {
            q.cancel_all();
        }
        if let Some(s) = &self.sftp {
            s.close();
        }
    }
}

impl FilesTab {
    fn side(&self, i: usize) -> &Side {
        let [l, r] = &self.sides;
        if i == LOCAL {
            l
        } else {
            r
        }
    }

    fn side_mut(&mut self, i: usize) -> &mut Side {
        let [l, r] = &mut self.sides;
        if i == LOCAL {
            l
        } else {
            r
        }
    }
}

impl FilesTab {
    pub fn new(s: &Settings) -> Self {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        let mut local = Side::new();
        local.path = home.to_string_lossy().into_owned();
        Self {
            sides: [local, Side::new()],
            active: REMOTE,
            hide_local: false,
            show_hidden: s.show_hidden,
            queue_visible: false,
            parallel: s.parallel_transfers,
            status: String::new(),
            sftp: None,
            queue: None,
            snapshot: None,
            transfers: Rc::new(VecModel::default()),
            moves: Vec::new(),
            seen_done: BTreeSet::new(),
            preserve_mtime: s.preserve_mtime,
            tasks: Vec::new(),
            clip: None,
        }
    }

    /// 7.1.1 : le presse-papiers interne contient des éléments (« Coller » actif).
    pub fn has_clip(&self) -> bool {
        self.clip.is_some()
    }

    fn active_jobs(&self) -> usize {
        self.snapshot.as_ref().map(|s| s.running + s.queued).unwrap_or(0)
    }
}

// --- Mise en forme ---

/// V5.2 : texte d'information d'un panneau après un listage réussi.
fn info_text(n: usize, rejected: usize) -> String {
    if rejected > 0 {
        tr::items_with_rejected(n, rejected)
    } else {
        tr::items(n)
    }
}

// V5.2 : tailles, dates et débits par `core::display` (formats effectifs
// courants ; français binaire = affichage historique, date JJ/MM/AAAA).
fn fmt_size(e: &Entry) -> String {
    if e.is_dir() {
        return String::new();
    }
    sshclient_core::display::size(e.size, &sshclient_core::display::current())
}

fn fmt_time(t: Option<u64>) -> String {
    sshclient_core::display::date_time(t, &sshclient_core::display::current())
}

fn fmt_perms(e: &Entry) -> String {
    let Some(p) = e.permissions else { return String::new() };
    let kind = match e.kind {
        EntryKind::Dir => 'd',
        EntryKind::Symlink { .. } => 'l',
        _ => '-',
    };
    let mut s = String::with_capacity(10);
    s.push(kind);
    for shift in [6u32, 3, 0] {
        let b = (p >> shift) & 7;
        s.push(if b & 4 != 0 { 'r' } else { '-' });
        s.push(if b & 2 != 0 { 'w' } else { '-' });
        s.push(if b & 1 != 0 { 'x' } else { '-' });
    }
    s
}

fn fmt_speed(bps: u64) -> String {
    sshclient_core::display::rate(bps, &sshclient_core::display::current())
}

fn is_dir_like(e: &Entry) -> bool {
    e.is_dir() || matches!(e.kind, EntryKind::Symlink { target_dir: Some(true) })
}

/// Tri : dossiers d'abord, puis la colonne choisie.
fn sort_entries(v: &mut [Entry], col: i32, desc: bool) {
    v.sort_by(|a, b| {
        is_dir_like(b).cmp(&is_dir_like(a)).then_with(|| {
            let o = match col {
                1 => a.size.cmp(&b.size),
                2 => a.mtime.cmp(&b.mtime),
                3 => a.permissions.cmp(&b.permissions),
                _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            };
            if desc {
                o.reverse()
            } else {
                o
            }
        })
    });
}

fn local_parent(p: &str) -> Option<String> {
    if p.is_empty() {
        return None;
    }
    match Path::new(p).parent() {
        Some(par) if !par.as_os_str().is_empty() => Some(par.to_string_lossy().into_owned()),
        // Racine d'un lecteur : remonter = liste des lecteurs.
        _ => Some(String::new()),
    }
}

fn local_join(dir: &str, name: &str) -> PathBuf {
    if dir.is_empty() {
        PathBuf::from(name)
    } else {
        Path::new(dir).join(name)
    }
}

/// Catégorie d'icône d'un nom de fichier ordinaire, par extension (comparaison
/// ASCII sans casse, dernière extension seulement, aucune allocation).
fn file_category(name: &str) -> IconName {
    const TEXT: &[&str] = &[
        "txt", "md", "log", "conf", "cfg", "ini", "json", "yaml", "yml", "toml", "xml", "csv", "sh", "py",
        "rs", "c", "h", "js", "ts", "html", "css", "sql", "env",
    ];
    const ARCHIVE: &[&str] = &["zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "zst", "deb", "rpm"];
    const IMAGE: &[&str] = &["png", "jpg", "jpeg", "gif", "bmp", "svg", "webp", "ico", "tif", "tiff"];
    let Some((stem, ext)) = name.rsplit_once('.') else { return IconName::File };
    if stem.is_empty() || ext.is_empty() || ext.len() > 8 {
        return IconName::File;
    }
    let is = |list: &[&str]| list.iter().any(|x| x.eq_ignore_ascii_case(ext));
    if is(TEXT) {
        IconName::FileText
    } else if is(ARCHIVE) {
        IconName::FileArchive
    } else if is(IMAGE) {
        IconName::FileImage
    } else {
        IconName::File
    }
}

/// Icône d'une entrée de listing : nom inutilisable, lien, dossier, puis catégorie.
fn file_icon(e: &Entry) -> IconName {
    if e.non_utf8 {
        IconName::Warning
    } else if matches!(e.kind, EntryKind::Symlink { .. }) {
        IconName::Link
    } else if is_dir_like(e) {
        IconName::Folder
    } else {
        file_category(&e.name)
    }
}

fn file_row(e: &Entry, selected: bool) -> FileRow {
    FileRow {
        icon: file_icon(e),
        unusable: e.non_utf8,
        name: if e.non_utf8 {
            tr::non_utf8_name(&sshclient_core::sftp::display_non_utf8(&e.name)).into()
        } else {
            display_name(&e.name).into()
        },
        size: fmt_size(e).into(),
        modified: fmt_time(e.mtime).into(),
        perms: fmt_perms(e).into(),
        is_dir: is_dir_like(e),
        is_link: matches!(e.kind, EntryKind::Symlink { .. }),
        selected,
    }
}

fn job_row(j: &sshclient_core::sftp::JobView) -> TransferRow {
    #[allow(clippy::cast_precision_loss)]
    let progress = if j.bytes_total > 0 {
        {
            #[allow(clippy::cast_possible_truncation)]
            let p = (j.bytes_done as f64 / j.bytes_total as f64).clamp(0.0, 1.0) as f32;
            p
        }
    } else if j.state == JobState::Done {
        1.0
    } else {
        0.0
    };
    let state = match &j.state {
        JobState::Queued => tr::job_queued().to_owned(),
        JobState::Running => tr::job_running(j.files_done, j.files_total),
        // V3 E : job de dossier allé au bout malgré des fichiers en échec.
        JobState::Done if j.failed > 0 => tr::job_done_with_errors(j.failed),
        JobState::Done if j.warnings.is_empty() => tr::job_done().to_owned(),
        JobState::Done => tr::job_done_with_warnings(j.warnings.len()),
        JobState::Skipped => tr::job_skipped().to_owned(),
        JobState::Failed(m) => tr::error(m),
        JobState::Cancelled => tr::job_cancelled().to_owned(),
    };
    TransferRow {
        id: i32::try_from(j.id).unwrap_or(0),
        name: j.name.as_ref().into(),
        upload: j.direction == Direction::Upload,
        progress,
        speed: if j.state == JobState::Running { fmt_speed(j.speed_bps) } else { String::new() }.into(),
        eta: j.eta.map(|d| tr::seconds(d.as_secs())).unwrap_or_default().into(),
        state: state.into(),
        failed: matches!(j.state, JobState::Failed(_)),
        has_failures: !j.failures.is_empty(),
    }
}

/// V3 E : texte de la liste des échecs d'un job (affichée au clic).
fn failures_text(j: &sshclient_core::sftp::JobView) -> String {
    let mut t: String = j
        .failures
        .iter()
        .take(50)
        .map(|f| tr::name_reason(&f.name, &f.reason))
        .collect::<Vec<_>>()
        .join("\n");
    let shown = j.failures.len().min(50);
    let more = usize::try_from(j.failed).unwrap_or(usize::MAX).saturating_sub(shown);
    if more > 0 {
        t.push('\n');
        t.push_str(&tr::and_more(more));
    }
    if usize::try_from(j.failed).unwrap_or(usize::MAX) > j.failures.len() {
        t.push('\n');
        t.push_str(&tr::failures_capped(sshclient_core::limits::MAX_JOB_FAILURES));
    }
    t
}

fn queue_summary(s: Option<&QueueSnapshot>) -> String {
    match s {
        None => tr::queue_none().into(),
        Some(s) => {
            let failed = s.jobs.iter().filter(|j| matches!(j.state, JobState::Failed(_))).count();
            let mut t = tr::queue_summary(s.running, s.queued);
            if failed > 0 {
                t.push_str(&tr::queue_failed(failed));
            }
            t
        }
    }
}

/// 7.1.1 : renommages un par un, SANS écrasement (`remote_rename(.., false)`,
/// `local_rename` refuse une destination existante). Rend (réussis, erreurs
/// mises en forme, 20 lignes au plus).
async fn rename_all(
    sftp: Option<Sftp>,
    remote: bool,
    moves: Vec<(String, String, String)>,
) -> (usize, String) {
    const SHOWN: usize = 20;
    let (mut ok, mut failed, mut lines) = (0usize, 0usize, Vec::new());
    for (shown, from, to) in moves {
        let r = if remote {
            match &sftp {
                Some(s) => remote_rename(s, &from, &to, false).await.map_err(err_s),
                None => Err(tr::sftp_not_connected().to_owned()),
            }
        } else {
            let (f, t) = (PathBuf::from(from), PathBuf::from(to));
            match tokio::task::spawn_blocking(move || local_rename(&f, &t)).await {
                Ok(r) => r.map_err(err_s),
                Err(e) => Err(err_s(e)),
            }
        };
        match r {
            Ok(()) => ok += 1,
            Err(e) => {
                failed += 1;
                if lines.len() < SHOWN {
                    lines.push(tr::name_reason(&shown, &e));
                }
            }
        }
    }
    if failed > lines.len() {
        lines.push(tr::and_more(failed - lines.len()));
    }
    (ok, lines.join("\n"))
}

fn err_s<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

impl App {
    pub(crate) fn with_files<R>(&self, tab_id: u64, f: impl FnOnce(&mut FilesTab) -> R) -> Option<R> {
        let mut st = self.st.borrow_mut();
        let tab = st.tabs.iter_mut().find(|t| t.id == tab_id)?;
        match &mut tab.kind {
            TabKind::Files(ft) => Some(f(ft)),
            TabKind::Term(_) => None,
        }
    }

    /// Onglet Fichiers actif du groupe (s'il y en a un).
    pub(crate) fn files_tab_of(&self, group: usize) -> Option<u64> {
        let id = self.active_tab(group)?;
        let is_files = self.st.borrow().tabs.iter().any(|t| t.id == id && !t.is_term());
        is_files.then_some(id)
    }

    /// Ouvre le sous-système SFTP sur la connexion puis liste les deux panneaux.
    pub fn start_files(self: &Rc<Self>, tab_id: u64, conn: Arc<Connection>) {
        self.set_tab_info(tab_id, tr::opening_sftp());
        self.ctx.rt.spawn(async move {
            let r = conn.open_sftp().await;
            let home = match &r {
                Ok(s) => realpath(s, ".").await.unwrap_or_else(|_| "/".into()),
                Err(_) => String::new(),
            };
            post(move |app| match r {
                Ok(sftp) => app.attach_sftp(tab_id, sftp, home),
                Err(e) => app.set_tab_banner(tab_id, &tr::sftp_failed(&e.to_string())),
            });
        });
    }

    fn attach_sftp(self: &Rc<Self>, tab_id: u64, sftp: Sftp, home: String) {
        let (conflict_tx, mut conflict_rx) = mpsc::channel::<ConflictRequest>(4);
        let preserve_mtime = self.with_files(tab_id, |f| f.preserve_mtime).unwrap_or(true);
        let queue = {
            let _g = self.ctx.rt.enter();
            TransferQueue::new(sftp.clone(), Some(conflict_tx), TransferOptions { preserve_mtime })
        };
        let parallel = self.with_files(tab_id, |f| f.parallel).unwrap_or(2);
        let _ = queue.set_parallelism(parallel);
        let mut snap_rx = queue.subscribe();
        // Relais : instantanés de la file (≤ 5/s) et questions de conflit.
        let t1 = self.ctx.rt.spawn(async move {
            while snap_rx.changed().await.is_ok() {
                let s = snap_rx.borrow_and_update().clone();
                post(move |app| app.files_snapshot(tab_id, s));
            }
        });
        let t2 = self.ctx.rt.spawn(async move {
            while let Some(req) = conflict_rx.recv().await {
                post(move |app| app.conflict_dialog(tab_id, req));
            }
        });
        let ok = self.with_files(tab_id, |f| {
            f.sftp = Some(sftp);
            f.queue = Some(queue);
            f.side_mut(REMOTE).path = home;
            f.tasks.push(t1.abort_handle());
            f.tasks.push(t2.abort_handle());
        });
        if ok.is_none() {
            t1.abort();
            t2.abort();
            return;
        }
        self.set_tab_banner(tab_id, "");
        self.list_side(tab_id, LOCAL);
        self.list_side(tab_id, REMOTE);
    }

    /// (Re)lit un panneau (annule la lecture précédente).
    fn list_side(self: &Rc<Self>, tab_id: u64, side: usize) {
        let Some((path, sftp, token)) = self.with_files(tab_id, |f| {
            let s = f.side_mut(side);
            if let Some(c) = s.cancel.take() {
                c.cancel();
            }
            let token = CancellationToken::new();
            s.cancel = Some(token.clone());
            s.loading = true;
            s.entries.clear();
            (s.path.clone(), f.sftp.clone(), token)
        }) else {
            return;
        };
        self.rebuild_rows(tab_id, side);
        self.refresh_files_views();
        if side == LOCAL {
            self.blocking(
                move || {
                    if path.is_empty() {
                        Ok(sshclient_platform::drives::list()
                            .into_iter()
                            .map(|d| Entry {
                                name: d.root,
                                kind: EntryKind::Dir,
                                size: 0,
                                mtime: None,
                                permissions: None,
                                hidden: false,
                                non_utf8: false,
                            })
                            .collect())
                    } else {
                        list_local(Path::new(&path))
                    }
                },
                move |app, r: Result<Vec<Entry>, SftpError>| match r {
                    Ok(v) => app.listing_done(tab_id, side, v, 0, None),
                    Err(e) => app.listing_done(tab_id, side, Vec::new(), 0, Some(e.to_string())),
                },
            );
            return;
        }
        let Some(sftp) = sftp else { return };
        self.ctx.rt.spawn(async move {
            let mut pending: Vec<Entry> = Vec::new();
            let mut last = std::time::Instant::now();
            let r = list_remote(
                &sftp,
                &path,
                |batch| {
                    pending.extend(batch);
                    // Affichage progressif, regroupé (≤ 5 mises à jour/s).
                    if last.elapsed() >= std::time::Duration::from_millis(200) {
                        last = std::time::Instant::now();
                        let chunk = std::mem::take(&mut pending);
                        post(move |app| app.listing_partial(tab_id, side, chunk));
                    }
                },
                &token,
            )
            .await;
            match r {
                Ok(sum) => post(move |app| app.listing_done(tab_id, side, pending, sum.rejected, None)),
                Err(SftpError::Cancelled) => {}
                Err(e) => {
                    let m = e.to_string();
                    post(move |app| app.listing_done(tab_id, side, Vec::new(), 0, Some(m)));
                }
            }
        });
    }

    fn listing_partial(self: &Rc<Self>, tab_id: u64, side: usize, chunk: Vec<Entry>) {
        self.with_files(tab_id, |f| {
            let s = f.side_mut(side);
            if !s.loading {
                return;
            }
            s.entries.extend(chunk);
            s.info_counts = None;
            s.info = tr::listing_progress(s.entries.len());
        });
        self.refresh_files_views();
    }

    fn listing_done(
        self: &Rc<Self>,
        tab_id: u64,
        side: usize,
        rest: Vec<Entry>,
        rejected: usize,
        err: Option<String>,
    ) {
        self.with_files(tab_id, |f| {
            let s = f.side_mut(side);
            s.entries.extend(rest);
            s.loading = false;
            s.cancel = None;
            s.info_counts = err.is_none().then_some((s.entries.len(), rejected));
            s.info = match (&err, s.info_counts) {
                (Some(e), _) => tr::error(e),
                (None, Some((n, r))) => info_text(n, r),
                (None, None) => String::new(),
            };
        });
        self.rebuild_rows(tab_id, side);
        self.refresh_files_views();
    }

    /// Recalcule tri, filtre et modèle d'un panneau.
    fn rebuild_rows(&self, tab_id: u64, side: usize) {
        self.with_files(tab_id, |f| {
            let show_hidden = f.show_hidden;
            let s = f.side_mut(side);
            sort_entries(&mut s.entries, s.sort_col, s.desc);
            let has_parent =
                if side == LOCAL { !s.path.is_empty() } else { s.path != "/" && !s.path.is_empty() };
            let mut rows = Vec::with_capacity(s.entries.len() + 1);
            if has_parent {
                rows.push(RowRef::Parent);
            }
            for (i, e) in s.entries.iter().enumerate() {
                if show_hidden || !e.hidden {
                    rows.push(RowRef::Entry(i));
                }
            }
            let names: BTreeSet<&String> = s.entries.iter().map(|e| &e.name).collect();
            s.selected.retain(|n| names.contains(n));
            s.rows = rows;
            s.cursor = s.cursor.min(s.rows.len().saturating_sub(1));
            let data: Vec<FileRow> = s
                .rows
                .iter()
                .filter_map(|r| match r {
                    RowRef::Parent => Some(FileRow {
                        icon: IconName::Up,
                        name: "..".into(),
                        size: SharedString::default(),
                        modified: SharedString::default(),
                        perms: SharedString::default(),
                        is_dir: true,
                        is_link: false,
                        selected: false,
                        unusable: false,
                    }),
                    RowRef::Entry(i) => s.entries.get(*i).map(|e| file_row(e, s.selected.contains(&e.name))),
                })
                .collect();
            s.model.set_vec(data);
        });
    }

    /// Met à jour la case « sélectionné » des lignes (sans reconstruire).
    fn refresh_selection(&self, tab_id: u64, side: usize) {
        self.with_files(tab_id, |f| {
            let s = f.side(side);
            for (row, r) in s.rows.iter().enumerate() {
                if let RowRef::Entry(i) = r {
                    let sel = s.entries.get(*i).is_some_and(|e| s.selected.contains(&e.name));
                    if let Some(mut d) = s.model.row_data(row) {
                        if d.selected != sel {
                            d.selected = sel;
                            s.model.set_row_data(row, d);
                        }
                    }
                }
            }
        });
    }

    /// V5.2 : remet en forme les textes des vues Fichiers de TOUS les onglets
    /// (langue, tailles, dates) EN PLACE : chaque ligne existante est réécrite
    /// dans le même modèle (aucun second modèle, aucune copie conservée) ;
    /// file de transferts reconstruite depuis son dernier instantané.
    pub fn refresh_files_display(self: &Rc<Self>) {
        let mut st = self.st.borrow_mut();
        for t in &mut st.tabs {
            let TabKind::Files(f) = &mut t.kind else { continue };
            for s in &mut f.sides {
                if let Some((n, r)) = s.info_counts {
                    s.info = info_text(n, r);
                }
                for (row, r) in s.rows.iter().enumerate() {
                    let RowRef::Entry(i) = r else { continue };
                    let (Some(e), Some(mut d)) = (s.entries.get(*i), s.model.row_data(row)) else { continue };
                    let fresh = file_row(e, d.selected);
                    d.name = fresh.name;
                    d.size = fresh.size;
                    d.modified = fresh.modified;
                    s.model.set_row_data(row, d);
                }
            }
            if let Some(snap) = &f.snapshot {
                let rows: Vec<TransferRow> = snap.jobs.iter().rev().take(500).map(job_row).collect();
                f.transfers.set_vec(rows);
            }
        }
    }

    /// Pousse l'état des onglets Fichiers actifs vers l'UI.
    pub fn refresh_files_views(self: &Rc<Self>) {
        let simple = self.st.borrow().settings.files_simple_clipboard;
        for g in 0..2 {
            let Some(id) = self.files_tab_of(g) else { continue };
            let data = self.with_files(id, |f| {
                let [l, r] = &f.sides;
                let st = FilesState {
                    local_path: l.path.as_str().into(),
                    remote_path: r.path.as_str().into(),
                    active_side: i32::try_from(f.active).unwrap_or(1),
                    hide_local: f.hide_local,
                    show_hidden: f.show_hidden,
                    local_cursor: i32::try_from(l.cursor).unwrap_or(0),
                    remote_cursor: i32::try_from(r.cursor).unwrap_or(0),
                    local_sort: l.sort_col,
                    remote_sort: r.sort_col,
                    local_desc: l.desc,
                    remote_desc: r.desc,
                    local_info: l.info.as_str().into(),
                    remote_info: r.info.as_str().into(),
                    status: f.status.as_str().into(),
                    queue_visible: f.queue_visible,
                    queue_summary: queue_summary(f.snapshot.as_ref()).into(),
                    parallel: i32::from(f.parallel),
                    loading_local: l.loading,
                    loading_remote: r.loading,
                    simple_clip: simple,
                    can_paste: f.clip.is_some(),
                };
                (
                    st,
                    ModelRc::from(Rc::clone(&l.model)),
                    ModelRc::from(Rc::clone(&r.model)),
                    ModelRc::from(Rc::clone(&f.transfers)),
                )
            });
            let Some((st, l, r, t)) = data else { continue };
            if g == 0 {
                self.ui.set_files_a(st);
                self.ui.set_local_a(l);
                self.ui.set_remote_a(r);
                self.ui.set_transfers_a(t);
            } else {
                self.ui.set_files_b(st);
                self.ui.set_local_b(l);
                self.ui.set_remote_b(r);
                self.ui.set_transfers_b(t);
            }
        }
    }

    /// Résumé global des transferts (barre d'état).
    pub fn transfers_summary(&self) -> String {
        let st = self.st.borrow();
        let (mut n, mut bps) = (0usize, 0u64);
        for t in &st.tabs {
            if let TabKind::Files(f) = &t.kind {
                if let Some(s) = &f.snapshot {
                    n += s.running + s.queued;
                    bps = bps.saturating_add(
                        s.jobs
                            .iter()
                            .filter(|j| j.state == JobState::Running)
                            .map(|j| j.speed_bps)
                            .sum::<u64>(),
                    );
                }
            }
        }
        if n == 0 {
            String::new()
        } else {
            crate::i18n::statusbar::transfers_summary(n, &fmt_speed(bps))
        }
    }

    pub fn files_active_transfers(&self, tab_id: u64) -> usize {
        self.with_files(tab_id, |f| f.active_jobs()).unwrap_or(0)
    }

    fn files_snapshot(self: &Rc<Self>, tab_id: u64, snap: QueueSnapshot) {
        // Jobs terminés : rafraîchir la destination, finaliser les déplacements.
        let mut refresh = [false; 2];
        let mut move_deletes: Vec<(usize, String)> = Vec::new();
        self.with_files(tab_id, |f| {
            for j in &snap.jobs {
                if j.state.is_finished() && f.seen_done.insert(j.id) {
                    match j.direction {
                        Direction::Upload => refresh[REMOTE] = true,
                        Direction::Download => refresh[LOCAL] = true,
                    }
                    if let Some(pos) = f.moves.iter().position(|m| m.0 == j.id) {
                        let (_, side, path) = f.moves.remove(pos);
                        // Source supprimée seulement après un transfert complet, sans
                        // avertissement ni fichier en échec (V3 E).
                        if j.fully_succeeded() {
                            move_deletes.push((side, path));
                        }
                    }
                }
            }
            let rows: Vec<TransferRow> = snap.jobs.iter().rev().take(500).map(job_row).collect();
            f.transfers.set_vec(rows);
            if snap.running + snap.queued > 0 {
                f.queue_visible = true;
            }
            f.snapshot = Some(snap);
        });
        self.status_segments_refresh();
        for (side, path) in move_deletes {
            self.delete_paths(tab_id, side, vec![path], false);
        }
        for (side, r) in refresh.iter().enumerate() {
            if *r {
                self.list_side(tab_id, side);
            }
        }
        self.refresh_files_views();
        self.refresh_status_right();
    }

    pub(crate) fn refresh_status_right(&self) {
        let live = self.st.borrow().conns.iter().filter(|c| c.is_live()).count();
        let t = self.transfers_summary();
        let c = crate::i18n::statusbar::connections(live);
        let s = if t.is_empty() { c } else { format!("{c} — {t}") };
        self.ui.set_status_right(s.into());
    }

    // --- Conflits ---

    fn conflict_dialog(self: &Rc<Self>, tab_id: u64, req: ConflictRequest) {
        let ConflictRequest { name, src_size, src_mtime, dst_size, dst_mtime, part_size, reply, .. } = req;
        let detail =
            tr::conflict_detail(src_size, &fmt_time(src_mtime), dst_size, &fmt_time(dst_mtime), part_size);
        let resume = part_size.is_some();
        let mut buttons: Vec<String> = vec![tr::overwrite().into(), tr::rename().into()];
        if resume {
            buttons.push(tr::resume().into());
        }
        buttons.push(tr::skip().into());
        let spec = DialogSpec {
            title: tr::conflict_title(&display_name(&name)),
            text: tr::conflict_question().into(),
            detail,
            check: Some((tr::conflict_apply_all().into(), false)),
            buttons,
            owner: Some(tab_id),
            ..DialogSpec::default()
        };
        self.dialog(spec, move |_, r| {
            let action = match (r.button, resume) {
                (0, _) => ConflictAction::Overwrite,
                (1, _) => ConflictAction::Rename,
                (2, true) => ConflictAction::Resume,
                _ => ConflictAction::Skip,
            };
            let _ = reply.send(ConflictChoice { action, apply_to_all: r.check });
        });
    }

    // --- Événements de l'UI ---

    pub fn files_action(self: &Rc<Self>, group: usize, action: &str, side: i32, arg: &str) {
        let Some(tab) = self.files_tab_of(group) else { return };
        let side = if side == 0 { LOCAL } else { REMOTE };
        // V3 F : signaler qu'un nom non UTF-8 sélectionné est écarté de l'opération.
        if matches!(action, "clip-copy" | "clip-cut" | "rename" | "delete" | "props" | "drop")
            && self.with_files(tab, |f| f.side(f.active).has_non_utf8_target()).unwrap_or(false)
        {
            self.status(tr::non_utf8_skipped(), true);
        }
        match action {
            "cd" => self.change_dir(tab, side, arg.trim().to_owned()),
            "up" => self.go_up(tab, side),
            "refresh" => self.list_side(tab, side),
            "clip-copy" => self.clip_take(tab, false),
            "clip-cut" => self.clip_take(tab, true),
            "clip-paste" => self.clip_paste(tab),
            "mkdir" => self.mkdir_dialog(tab),
            "rename" => self.rename_dialog(tab),
            "delete" => self.delete_dialog(tab),
            "props" => self.props_dialog(tab),
            "drop" => {
                self.with_files(tab, |f| f.active = side);
                self.copy_selection(tab, false);
            }
            "drop-into" => {
                self.with_files(tab, |f| f.active = side);
                self.drop_into(tab, side, arg);
            }
            "hide-local" => {
                self.with_files(tab, |f| {
                    f.hide_local = arg == "1";
                    if f.hide_local {
                        f.active = REMOTE;
                    }
                });
                self.refresh_files_views();
            }
            "show-hidden" => {
                let v = arg == "1";
                self.with_files(tab, |f| f.show_hidden = v);
                self.st.borrow_mut().settings.show_hidden = v;
                self.settings_changed();
                self.rebuild_rows(tab, LOCAL);
                self.rebuild_rows(tab, REMOTE);
                self.refresh_files_views();
            }
            "toggle-queue" => {
                self.with_files(tab, |f| f.queue_visible = !f.queue_visible);
                self.refresh_files_views();
            }
            "parallel" => {
                let n = arg.parse::<u8>().unwrap_or(2).clamp(1, 4);
                self.with_files(tab, |f| {
                    f.parallel = n;
                    if let Some(q) = &f.queue {
                        let _ = q.set_parallelism(n);
                    }
                });
                self.st.borrow_mut().settings.parallel_transfers = n;
                self.settings_changed();
                self.refresh_files_views();
            }
            "cancel-all" => {
                self.with_files(tab, |f| {
                    if let Some(q) = &f.queue {
                        q.cancel_all();
                        q.clear_conflict_policy();
                    }
                });
            }
            "retry" => {
                self.with_files(tab, |f| f.queue.as_ref().map(TransferQueue::retry_failed));
            }
            // V3 E : liste des fichiers en échec d'un job de dossier.
            "failures" => {
                let id = arg.parse::<u64>().unwrap_or(0);
                let text = self
                    .with_files(tab, |f| {
                        f.queue.as_ref().and_then(|q| q.snapshot().job(id).map(failures_text))
                    })
                    .flatten();
                if let Some(t) = text {
                    self.message(tr::failures_title(), t, true);
                }
            }
            // V3 E : un travail par fichier en échec (reprise du `.part` incluse).
            "retry-failures" => {
                let id = arg.parse::<u64>().unwrap_or(0);
                let r = self.with_files(tab, |f| f.queue.as_ref().map(|q| q.retry_failures(id))).flatten();
                match r {
                    Some(Ok(ids)) => self.status(tr::files_retried(ids.len()), false),
                    Some(Err(e)) => self.status(e.to_string(), true),
                    None => {}
                }
            }
            "cancel" => {
                let id = arg.parse::<u64>().unwrap_or(0);
                self.with_files(tab, |f| f.queue.as_ref().map(|q| q.cancel(id)));
            }
            _ => {}
        }
    }

    fn change_dir(self: &Rc<Self>, tab: u64, side: usize, path: String) {
        if path.len() > sshclient_core::limits::MAX_PATH_BYTES {
            return;
        }
        self.with_files(tab, |f| {
            let s = f.side_mut(side);
            s.path = path;
            s.cursor = 0;
            s.anchor = 0;
            s.selected.clear();
            f.active = side;
        });
        self.list_side(tab, side);
    }

    fn go_up(self: &Rc<Self>, tab: u64, side: usize) {
        let parent = self.with_files(tab, |f| {
            let p = &f.side(side).path;
            if side == LOCAL {
                local_parent(p)
            } else {
                remote_parent(p)
            }
        });
        if let Some(Some(p)) = parent {
            self.change_dir(tab, side, p);
        }
    }

    /// Entrée/double-clic : dossier → y entrer ; `..` → remonter.
    fn open_row(self: &Rc<Self>, tab: u64, side: usize, row: usize) {
        // None : rien ; Some(None) : remonter ; Some(Some(Ok(p))) : entrer ; Some(Some(Err)) : fichier.
        let target: Option<Option<Result<String, ()>>> = self
            .with_files(tab, |f| {
                let s = f.side(side);
                match s.rows.get(row)? {
                    RowRef::Parent => Some(None),
                    RowRef::Entry(i) => {
                        let e = s.entries.get(*i)?;
                        let dir_or_link =
                            is_dir_like(e) || matches!(e.kind, EntryKind::Symlink { target_dir: None });
                        if !dir_or_link {
                            return Some(Some(Err(())));
                        }
                        let p = if side == LOCAL {
                            Ok(local_join(&s.path, &e.name).to_string_lossy().into_owned())
                        } else {
                            remote_join(&s.path, &e.name).map_err(|_| ())
                        };
                        Some(Some(p))
                    }
                }
            })
            .flatten();
        match target {
            None => {}
            Some(None) => self.go_up(tab, side),
            Some(Some(Ok(p))) => self.change_dir(tab, side, p),
            Some(Some(Err(()))) => {
                self.with_files(tab, |f| f.status = tr::file_hint().into());
                self.refresh_files_views();
            }
        }
    }

    /// V4 J (revue) : rend `side` actif (menu contextuel sur une ligne déjà
    /// sélectionnée de l'AUTRE panneau) sans changer sa sélection ; curseur sur
    /// la ligne cliquée. Les opérations du menu visent alors ce panneau.
    pub fn files_activate_side(self: &Rc<Self>, group: usize, side: i32, index: i32) {
        self.group_activated(group);
        let Some(tab) = self.files_tab_of(group) else { return };
        let side = if side == 0 { LOCAL } else { REMOTE };
        self.with_files(tab, |f| {
            f.active = side;
            if let Ok(row) = usize::try_from(index) {
                f.side_mut(side).cursor = row;
            }
        });
        self.refresh_selection(tab, side);
        self.refresh_files_views();
    }

    pub fn files_row(
        self: &Rc<Self>,
        group: usize,
        side: i32,
        index: i32,
        ctrl: bool,
        shift: bool,
        dbl: bool,
    ) {
        self.group_activated(group);
        let Some(tab) = self.files_tab_of(group) else { return };
        let side = if side == 0 { LOCAL } else { REMOTE };
        let row = usize::try_from(index).unwrap_or(0);
        if dbl {
            self.open_row(tab, side, row);
            return;
        }
        self.with_files(tab, |f| {
            f.active = side;
            let s = f.side_mut(side);
            let name = s.entry_at(row).map(|e| e.name.clone());
            if shift {
                let a = s.anchor;
                s.select_range(a, row);
            } else if ctrl {
                if let Some(n) = name {
                    if !s.selected.remove(&n) {
                        s.selected.insert(n);
                    }
                }
                s.anchor = row;
            } else {
                s.selected.clear();
                if let Some(n) = name {
                    s.selected.insert(n);
                }
                s.anchor = row;
            }
            s.cursor = row;
        });
        self.refresh_selection(tab, side);
        self.refresh_files_views();
    }

    pub fn files_sort(self: &Rc<Self>, group: usize, side: i32, col: i32) {
        let Some(tab) = self.files_tab_of(group) else { return };
        let side = if side == 0 { LOCAL } else { REMOTE };
        self.with_files(tab, |f| {
            let s = f.side_mut(side);
            if s.sort_col == col {
                s.desc = !s.desc;
            } else {
                s.sort_col = col.clamp(0, 3);
                s.desc = false;
            }
        });
        self.rebuild_rows(tab, side);
        self.refresh_files_views();
    }

    fn move_cursor(self: &Rc<Self>, tab: u64, side: usize, delta: isize, to: Option<usize>, shift: bool) {
        self.with_files(tab, |f| {
            let s = f.side_mut(side);
            let n = s.rows.len();
            if n == 0 {
                return;
            }
            let last = n - 1;
            let new = match to {
                Some(t) => t.min(last),
                None => s.cursor.saturating_add_signed(delta).min(last),
            };
            if shift {
                let a = s.anchor;
                s.select_range(a, new);
            } else {
                s.anchor = new;
            }
            s.cursor = new;
        });
        self.refresh_selection(tab, side);
        self.refresh_files_views();
    }

    /// Clavier de la vue Fichiers. Renvoie `true` si la touche est consommée.
    pub fn files_key(self: &Rc<Self>, group: usize, text: &str, ctrl: bool, alt: bool, shift: bool) -> bool {
        // V4 D : fenêtre modale ouverte (ou application verrouillée) : la touche est
        // consommée sans effet (jamais d'opération de fichier sous un dialogue).
        if self.keys_blocked() {
            return true;
        }
        if self.fixed_global_key(text, ctrl, alt, shift) {
            return true;
        }
        let Some(tab) = self.files_tab_of(group) else { return false };
        let Some(side) = self.with_files(tab, |f| f.active) else { return false };
        let mut chars = text.chars();
        let c = chars.next().unwrap_or('\0');
        if chars.next().is_some() {
            return false;
        }
        // 7.1.1 : presse-papiers interne (F5 et F6 retirés).
        let simple = self.st.borrow().settings.files_simple_clipboard;
        if let Some(op) = clip_key(c, ctrl, alt, shift, simple) {
            match op {
                ClipKey::Copy => self.clip_take(tab, false),
                ClipKey::Cut => self.clip_take(tab, true),
                ClipKey::Paste => self.clip_paste(tab),
            }
            return true;
        }
        match (c, ctrl, alt) {
            ('\u{F705}', false, false) => self.rename_dialog(tab), // F2
            ('\u{F70A}', false, false) => self.mkdir_dialog(tab),  // F7
            ('\u{F70B}' | '\u{7f}', false, false) => self.delete_dialog(tab), // F8 / Suppr
            ('\n', false, true) => self.props_dialog(tab),         // Alt+Entrée
            ('\n', false, false) => {
                let row = self.with_files(tab, |f| f.side(side).cursor).unwrap_or(0);
                self.open_row(tab, side, row);
            }
            ('\u{8}', false, false) => self.go_up(tab, side),
            ('\t' | '\u{19}', false, false) => {
                self.with_files(tab, |f| f.active = if f.hide_local { REMOTE } else { 1 - f.active });
                self.refresh_files_views();
            }
            ('h' | 'H' | '\u{8}', true, true) => {
                let v = self.with_files(tab, |f| !f.show_hidden).unwrap_or(false);
                self.files_action(group, "show-hidden", 0, if v { "1" } else { "0" });
            }
            ('a' | 'A' | '\u{1}', true, false) => {
                self.with_files(tab, |f| {
                    let s = f.side_mut(side);
                    let last = s.rows.len().saturating_sub(1);
                    s.select_range(0, last);
                });
                self.refresh_selection(tab, side);
            }
            // V7 : U+0012 retiré (code Slint de la touche Alt seule, pas Ctrl+R).
            ('r' | 'R', true, false) => self.list_side(tab, side),
            ('\u{F700}', false, false) => self.move_cursor(tab, side, -1, None, shift),
            ('\u{F701}', false, false) => self.move_cursor(tab, side, 1, None, shift),
            ('\u{F72C}', false, false) => self.move_cursor(tab, side, -20, None, shift),
            ('\u{F72D}', false, false) => self.move_cursor(tab, side, 20, None, shift),
            ('\u{F729}', false, false) => self.move_cursor(tab, side, 0, Some(0), shift),
            ('\u{F72B}', false, false) => self.move_cursor(tab, side, 0, Some(usize::MAX), shift),
            // Raccourcis assignés (après les raccourcis fixes de la vue Fichiers).
            _ => return self.user_shortcut(text, ctrl, alt, shift, false, false),
        }
        true
    }

    // --- Opérations ---

    /// Glisser-déposer vers l'autre panneau : copie de la sélection.
    fn copy_selection(self: &Rc<Self>, tab: u64, mv: bool) {
        let Some((side, targets, dest, src_dir)) = self.with_files(tab, |f| {
            let s = f.active;
            (s, f.side(s).targets(), f.side(1 - s).path.clone(), f.side(s).path.clone())
        }) else {
            return;
        };
        self.transfer_dialog(tab, side, src_dir, targets, dest, mv, false);
    }

    /// Copie (ou déplacement) de `targets` (panneau `side`, dossier `src_dir`)
    /// vers le dossier `dest` de l'AUTRE panneau, après confirmation.
    /// `from_clip` : le presse-papiers (coupé) est vidé une fois le transfert lancé.
    #[allow(clippy::too_many_arguments)]
    fn transfer_dialog(
        self: &Rc<Self>,
        tab: u64,
        side: usize,
        src_dir: String,
        targets: Vec<Entry>,
        dest: String,
        mv: bool,
        from_clip: bool,
    ) {
        if targets.is_empty() || (side == LOCAL && src_dir.is_empty()) {
            return;
        }
        if side == REMOTE && dest.is_empty() {
            self.message(tr::copy_impossible(), tr::choose_local_folder(), true);
            return;
        }
        let mut items = Vec::new();
        let mut renamed = Vec::new();
        let mut refused = Vec::new();
        let mut sources = Vec::new();
        for e in &targets {
            if side == LOCAL {
                let local = local_join(&src_dir, &e.name);
                sources.push(local.to_string_lossy().into_owned());
                items.push(TransferItem::Upload { local, remote_dir: dest.clone(), name: None });
                continue;
            }
            let Ok(remote) = remote_join(&src_dir, &e.name) else {
                refused.push(display_name(&e.name));
                continue;
            };
            // Nom reçu du serveur : jamais écrit hors de la destination ;
            // nom interdit sous Windows → renommage explicite (signalé).
            let name = match safe_local_name(&e.name) {
                Ok(_) => None,
                Err(_) => match sanitize_local_name(&e.name) {
                    Some(n) => {
                        renamed.push(format!("{} → {n}", display_name(&e.name)));
                        Some(n)
                    }
                    None => {
                        refused.push(display_name(&e.name));
                        continue;
                    }
                },
            };
            sources.push(remote.clone());
            items.push(TransferItem::Download { remote, local_dir: PathBuf::from(&dest), name });
        }
        let verb = tr::transfer_verb(mv);
        let mut detail = String::new();
        if !renamed.is_empty() {
            detail.push_str(&tr::renamed_detail(&renamed.join("\n")));
        }
        if !refused.is_empty() {
            detail.push_str(&tr::refused_detail(&refused.join("\n")));
        }
        if items.is_empty() {
            self.message(tr::nothing_to_transfer(), detail, true);
            return;
        }
        let mut text = tr::transfer_question(mv, items.len(), &dest);
        if mv {
            text.push('\n');
            text.push_str(tr::move_note());
        }
        let spec = DialogSpec {
            title: tr::transfer_title(mv),
            text,
            detail,
            buttons: vec![verb.into(), common::cancel().into()],
            // V4 D : Copier (non destructif, conflits demandés ensuite) garde F5 puis
            // Entrée ; Déplacer (sources supprimées) : Entrée = Annuler.
            default: if mv { None } else { Some(0) },
            ..DialogSpec::default()
        };
        self.dialog(spec, move |app, r| {
            if r.button != 0 {
                return;
            }
            let res = app.with_files(tab, |f| {
                let q = f.queue.as_ref()?;
                let ids = q.push_all(items);
                if let (Ok(ids), true) = (&ids, mv) {
                    for (id, src) in ids.iter().zip(sources) {
                        f.moves.push((*id, side, src));
                    }
                }
                if from_clip && mv && ids.is_ok() {
                    f.clip = None;
                }
                f.queue_visible = true;
                Some(ids.map(|v| v.len()).map_err(err_s))
            });
            match res.flatten() {
                Some(Ok(n)) => app.status(tr::transfers_added(n), false),
                Some(Err(e)) => app.message(tr::transfer_queue_title(), e, true),
                None => app.status(tr::sftp_not_connected_dot(), true),
            }
            app.refresh_files_views();
        });
    }

    // --- 7.1.1 : presse-papiers interne (Copier, Couper, Coller) ---

    /// Copier / Couper : la sélection du panneau actif (sinon la ligne du
    /// curseur) est retenue dans le presse-papiers INTERNE de l'onglet.
    fn clip_take(self: &Rc<Self>, tab: u64, cut: bool) {
        let Some((side, dir, entries)) =
            self.with_files(tab, |f| (f.active, f.side(f.active).path.clone(), f.side(f.active).targets()))
        else {
            return;
        };
        if entries.is_empty() || (side == LOCAL && dir.is_empty()) {
            return;
        }
        let n = entries.len();
        if let Err(max) = fileclip::check_count(n) {
            self.status(tr::clip_too_many(max), true);
            return;
        }
        self.with_files(tab, |f| f.clip = Some(Clip { side, dir, entries, cut }));
        self.status(if cut { tr::clip_cut(n) } else { tr::clip_copied(n) }, false);
        self.refresh_files_views();
    }

    /// Coller dans le dossier du panneau ACTIF (règles : `core::fileclip`).
    fn clip_paste(self: &Rc<Self>, tab: u64) {
        let Some((clip, dst_side, dst_dir)) =
            self.with_files(tab, |f| (f.clip.clone(), f.active, f.side(f.active).path.clone()))
        else {
            return;
        };
        let Some(clip) = clip else {
            self.status(tr::clip_empty(), true);
            return;
        };
        match fileclip::plan(clip.side, dst_side, clip.cut, &clip.dir, &dst_dir) {
            Paste::Transfer { mv } => {
                self.transfer_dialog(tab, clip.side, clip.dir, clip.entries, dst_dir, mv, true);
            }
            Paste::MoveHere => self.move_here_dialog(tab, dst_side, clip.dir, clip.entries, dst_dir, true),
            Paste::SameFolder => self.status(tr::paste_same_folder(), false),
            Paste::CopySameSide => self.message(tr::copy_same_side_title(), tr::copy_same_side_text(), true),
        }
    }

    /// 7.1.1 : sélection glissée sur la ligne `row` (un DOSSIER) du même
    /// panneau = déplacement dedans, après confirmation (`move_here_dialog`).
    /// Ligne « .. », fichier, lien ou ligne hors liste : rien.
    fn drop_into(self: &Rc<Self>, tab: u64, side: usize, row: &str) {
        let Ok(row) = row.parse::<usize>() else { return };
        let Some((src_dir, targets, dir)) = self.with_files(tab, |f| {
            let s = f.side(side);
            let dir = s.entry_at(row).filter(|e| e.is_dir() && !e.non_utf8).map(|e| e.name.clone());
            (s.path.clone(), s.targets(), dir)
        }) else {
            return;
        };
        let Some(dir) = dir else { return };
        if targets.is_empty() {
            return;
        }
        let dest = if side == REMOTE {
            remote_join(&src_dir, &dir).ok()
        } else {
            safe_local_name(&dir).ok().map(|_| local_join(&src_dir, &dir).to_string_lossy().into_owned())
        };
        let Some(dest) = dest else { return };
        // Dossier visé lui-même sélectionné : refusé dans `move_here_dialog`.
        self.move_here_dialog(tab, side, src_dir, targets, dest, false);
    }

    /// Verrouillage : presse-papiers interne vidé dans tous les onglets Fichiers.
    pub fn files_clip_clear_all(self: &Rc<Self>) {
        for t in &mut self.st.borrow_mut().tabs {
            if let TabKind::Files(f) = &mut t.kind {
                f.clip = None;
            }
        }
        self.refresh_files_views();
    }

    /// Déplacement DANS un même panneau (Couper puis Coller, glisser sur un
    /// dossier) : confirmation (Entrée = Annuler), puis renommages un par un
    /// SANS écrasement ; un dossier n'est jamais déplacé dans lui-même.
    fn move_here_dialog(
        self: &Rc<Self>,
        tab: u64,
        side: usize,
        src_dir: String,
        entries: Vec<Entry>,
        dest: String,
        from_clip: bool,
    ) {
        let remote = side == REMOTE;
        if dest.is_empty() || src_dir.is_empty() {
            return;
        }
        let join = |dir: &str, name: &str| -> Option<String> {
            if remote {
                remote_join(dir, name).ok()
            } else {
                safe_local_name(name).ok()?;
                Some(local_join(dir, name).to_string_lossy().into_owned())
            }
        };
        let mut moves = Vec::new();
        for e in &entries {
            let shown = display_name(&e.name);
            let (Some(from), Some(to)) = (join(&src_dir, &e.name), join(&dest, &e.name)) else {
                self.message(tr::op_failed_title(), tr::refused_detail(&shown), true);
                return;
            };
            if fileclip::is_same_or_inside(&from, &dest, remote) {
                self.message(tr::op_failed_title(), tr::move_into_itself(&shown), true);
                return;
            }
            moves.push((shown, from, to));
        }
        if moves.is_empty() {
            return;
        }
        let text = format!("{}\n{}", tr::transfer_question(true, moves.len(), &dest), tr::move_here_note());
        let spec = DialogSpec {
            title: tr::move_here_title().into(),
            text,
            buttons: vec![tr::transfer_verb(true).into(), common::cancel().into()],
            // Défaut sûr : Entrée = Annuler.
            default: None,
            ..DialogSpec::default()
        };
        self.dialog(spec, move |app, r| {
            if r.button != 0 {
                return;
            }
            if from_clip {
                app.with_files(tab, |f| f.clip = None);
            }
            let sftp = app.with_files(tab, |f| f.sftp.clone()).flatten();
            app.ctx.rt.spawn(async move {
                let (moved, errors) = rename_all(sftp, remote, moves).await;
                post(move |app| {
                    if errors.is_empty() {
                        app.status(tr::moved_here(moved), false);
                    } else {
                        app.message(tr::op_failed_title(), errors, true);
                    }
                    app.list_side(tab, side);
                    app.refresh_files_views();
                });
            });
        });
    }

    // --- V3 G : glisser-déposer depuis l'Explorateur (envoi seulement) ---

    /// Un chemin déposé (évènement winit `DroppedFile`, un par élément) : le
    /// premier du lot arme UN minuteur monocoup qui traite tout le lot.
    pub fn drop_file(self: &Rc<Self>, p: PathBuf) {
        let arm = self.st.borrow_mut().drop.push(p);
        if arm {
            let weak = Rc::downgrade(self);
            slint::Timer::single_shot(sshclient_core::limits::DROP_GROUP_DELAY, move || {
                if let Some(app) = weak.upgrade() {
                    app.drop_fire();
                }
            });
        }
    }

    /// Vue Fichiers connectée et visible du groupe actif : (onglet, dossier distant, alias).
    fn drop_target(&self) -> Option<(u64, String, String)> {
        let group = self.st.borrow().active_group;
        let tab = self.files_tab_of(group)?;
        let dir = self
            .with_files(tab, |f| {
                (f.queue.is_some() && !f.side(REMOTE).path.is_empty()).then(|| f.side(REMOTE).path.clone())
            })
            .flatten()?;
        let alias = self.st.borrow().tabs.iter().find(|t| t.id == tab).map(|t| t.alias.clone())?;
        Some((tab, dir, alias))
    }

    fn drop_fire(self: &Rc<Self>) {
        let (paths, overflow) = self.st.borrow_mut().drop.take();
        if paths.is_empty() {
            return;
        }
        let target = self.drop_target();
        let unlocked = self.ui.get_unlocked() && !self.st.borrow().locked_now;
        if let Err(why) = sshclient_core::dropfiles::gate(unlocked, target.is_some(), self.modal_open()) {
            if !why.is_empty() {
                self.status(why, true);
            }
            return;
        }
        if overflow {
            self.message(
                tr::drop_refused_title(),
                tr::drop_too_many(sshclient_core::limits::MAX_DROP_ITEMS),
                true,
            );
            return;
        }
        let Some((tab, dir, alias)) = target else { return };
        self.blocking(
            move || sshclient_core::dropfiles::validate(&paths),
            move |app, plan| app.drop_confirm(tab, dir, alias, plan),
        );
    }

    /// Confirmation OBLIGATOIRE ; rien n'est mis en file avant « Envoyer ».
    fn drop_confirm(
        self: &Rc<Self>,
        tab: u64,
        dir: String,
        alias: String,
        plan: sshclient_core::dropfiles::DropPlan,
    ) {
        let mut detail: Vec<String> = plan.refused.iter().map(|(n, w)| tr::name_reason(n, w)).collect();
        let more = plan.refused_count.saturating_sub(plan.refused.len());
        if more > 0 {
            detail.push(tr::and_more_refused(more));
        }
        if plan.accepted.is_empty() {
            self.message(tr::nothing_to_upload(), detail.join("\n"), true);
            return;
        }
        let n = plan.accepted.len();
        let mut text = tr::upload_question(n, &display_name(&dir), &alias);
        if plan.refused_count > 0 {
            text.push('\n');
            text.push_str(&tr::upload_refused(plan.refused_count));
        }
        let spec = DialogSpec {
            title: tr::upload_title().into(),
            text,
            detail: detail.join("\n"),
            buttons: vec![tr::upload().into(), common::cancel().into()],
            owner: Some(tab),
            ..DialogSpec::default()
        };
        let accepted = plan.accepted;
        self.dialog(spec, move |app, r| {
            if r.button != 0 || !app.ui.get_unlocked() {
                return;
            }
            let items: Vec<TransferItem> = accepted
                .into_iter()
                .map(|local| TransferItem::Upload { local, remote_dir: dir.clone(), name: None })
                .collect();
            let res = app
                .with_files(tab, |f| {
                    let q = f.queue.as_ref()?;
                    f.queue_visible = true;
                    Some(q.push_all(items).map(|v| v.len()).map_err(err_s))
                })
                .flatten();
            match res {
                Some(Ok(n)) => app.status(tr::uploads_added(n), false),
                Some(Err(e)) => app.message(tr::transfer_queue_title(), e, true),
                None => app.status(tr::drop_nothing_sent(), true),
            }
            app.refresh_files_views();
        });
    }

    fn mkdir_dialog(self: &Rc<Self>, tab: u64) {
        let Some((side, dir)) = self.with_files(tab, |f| (f.active, f.side(f.active).path.clone())) else {
            return;
        };
        if side == LOCAL && dir.is_empty() {
            return;
        }
        let spec = DialogSpec {
            title: tr::mkdir_title().into(),
            text: tr::in_dir(&dir),
            input: Some((tr::folder_name().into(), false, String::new())),
            buttons: vec![tr::create().into(), common::cancel().into()],
            ..DialogSpec::default()
        };
        self.dialog(spec, move |app, r| {
            if r.button != 0 {
                return;
            }
            let name = r.input.trim().to_owned();
            app.run_op(tab, side, move |sftp| async move {
                if side == LOCAL {
                    safe_local_name(&name).map_err(err_s)?;
                    let p = local_join(&dir, &name);
                    tokio::task::spawn_blocking(move || local_mkdir(&p)).await.map_err(err_s)?.map_err(err_s)
                } else {
                    valid_remote_name(&name).map_err(err_s)?;
                    let p = remote_join(&dir, &name).map_err(err_s)?;
                    let s = sftp.ok_or(tr::sftp_not_connected())?;
                    remote_mkdir(&s, &p).await.map_err(err_s)
                }
            });
        });
    }

    fn cursor_entry(&self, tab: u64) -> Option<(usize, String, Entry)> {
        self.with_files(tab, |f| {
            let s = f.side(f.active);
            s.entry_at(s.cursor).cloned().map(|e| (f.active, s.path.clone(), e))
        })
        .flatten()
    }

    fn rename_dialog(self: &Rc<Self>, tab: u64) {
        let Some((side, dir, entry)) = self.cursor_entry(tab) else { return };
        let spec = DialogSpec {
            title: tr::rename().into(),
            text: display_name(&entry.name),
            input: Some((tr::new_name().into(), false, entry.name.clone())),
            buttons: vec![tr::rename().into(), common::cancel().into()],
            ..DialogSpec::default()
        };
        self.dialog(spec, move |app, r| {
            let new = r.input.trim().to_owned();
            if r.button != 0 || new == entry.name {
                return;
            }
            app.run_op(tab, side, move |sftp| async move {
                if side == LOCAL {
                    safe_local_name(&new).map_err(err_s)?;
                    let (from, to) = (local_join(&dir, &entry.name), local_join(&dir, &new));
                    tokio::task::spawn_blocking(move || local_rename(&from, &to))
                        .await
                        .map_err(err_s)?
                        .map_err(err_s)
                } else {
                    valid_remote_name(&new).map_err(err_s)?;
                    let from = remote_join(&dir, &entry.name).map_err(err_s)?;
                    let to = remote_join(&dir, &new).map_err(err_s)?;
                    let s = sftp.ok_or(tr::sftp_not_connected())?;
                    remote_rename(&s, &from, &to, false).await.map_err(err_s)
                }
            });
        });
    }

    /// Exécute une opération (hors thread UI) puis rafraîchit le panneau.
    fn run_op<F>(self: &Rc<Self>, tab: u64, side: usize, op: impl FnOnce(Option<Sftp>) -> F)
    where
        F: std::future::Future<Output = Result<(), String>> + Send + 'static,
    {
        let sftp = self.with_files(tab, |f| f.sftp.clone()).flatten();
        let fut = op(sftp);
        self.ctx.rt.spawn(async move {
            let r = fut.await;
            post(move |app| {
                if let Err(e) = r {
                    app.message(tr::op_failed_title(), e, true);
                }
                app.list_side(tab, side);
            });
        });
    }

    /// F8 : comptage, confirmation avec le nombre d'éléments, suppression annulable.
    fn delete_dialog(self: &Rc<Self>, tab: u64) {
        let Some((side, dir, targets)) =
            self.with_files(tab, |f| (f.active, f.side(f.active).path.clone(), f.side(f.active).targets()))
        else {
            return;
        };
        if targets.is_empty() || (side == LOCAL && dir.is_empty()) {
            return;
        }
        let paths: Vec<String> = targets
            .iter()
            .filter_map(|e| {
                if side == LOCAL {
                    Some(local_join(&dir, &e.name).to_string_lossy().into_owned())
                } else {
                    remote_join(&dir, &e.name).ok()
                }
            })
            .collect();
        let sftp = self.with_files(tab, |f| f.sftp.clone()).flatten();
        let token = CancellationToken::new();
        let p2 = paths.clone();
        self.status(tr::counting_delete(), false);
        self.ctx.rt.spawn(async move {
            let mut total = Count::default();
            let mut err = None;
            for p in &p2 {
                let c = if side == LOCAL {
                    let (pp, t) = (PathBuf::from(p), token.clone());
                    tokio::task::spawn_blocking(move || local_count(&pp, &t))
                        .await
                        .map_err(err_s)
                        .and_then(|r| r.map_err(err_s))
                } else {
                    match &sftp {
                        Some(s) => remote_count(s, p, &token).await.map_err(err_s),
                        None => Err(tr::sftp_not_connected().into()),
                    }
                };
                match c {
                    Ok(c) => {
                        total.files = total.files.saturating_add(c.files);
                        total.dirs = total.dirs.saturating_add(c.dirs);
                        total.links = total.links.saturating_add(c.links);
                    }
                    Err(e) => {
                        err = Some(e);
                        break;
                    }
                }
            }
            post(move |app| match err {
                Some(e) => app.message(tr::delete_failed_title(), e, true),
                None => {
                    let spec = DialogSpec {
                        title: tr::delete_title(total.total()),
                        text: tr::delete_text(total.files, total.dirs, total.links),
                        detail: paths.iter().take(10).cloned().collect::<Vec<_>>().join("\n"),
                        danger: true,
                        buttons: vec![common::delete().into(), common::cancel().into()],
                        ..DialogSpec::default()
                    };
                    app.dialog(spec, move |app, r| {
                        if r.button == 0 {
                            app.delete_paths(tab, side, paths, true);
                        }
                    });
                }
            });
        });
    }

    fn delete_paths(self: &Rc<Self>, tab: u64, side: usize, paths: Vec<String>, show_progress: bool) {
        let sftp = self.with_files(tab, |f| f.sftp.clone()).flatten();
        let token = CancellationToken::new();
        let t2 = token.clone();
        // Dialogue de progression avec « Annuler » (retiré à la fin).
        let owner = self.st.borrow_mut().new_id();
        if show_progress {
            let spec = DialogSpec {
                title: tr::deleting_title().into(),
                text: tr::deleting_text().into(),
                buttons: vec![common::cancel().into()],
                owner: Some(owner),
                ..DialogSpec::default()
            };
            self.dialog(spec, move |_, _| t2.cancel());
        }
        self.ctx.rt.spawn(async move {
            let mut err = None;
            for p in paths {
                let r = if side == LOCAL {
                    let t = token.clone();
                    tokio::task::spawn_blocking(move || local_delete(Path::new(&p), &t))
                        .await
                        .map_err(err_s)
                        .and_then(|r| r.map_err(err_s))
                } else {
                    match &sftp {
                        Some(s) => remote_delete(s, &p, &token, |_| {}).await.map(|_| ()).map_err(err_s),
                        None => Err(tr::sftp_not_connected().into()),
                    }
                };
                if let Err(e) = r {
                    err = Some(e);
                    break;
                }
            }
            post(move |app| {
                app.cancel_dialogs_of(owner);
                if let Some(e) = err {
                    app.message(tr::delete_interrupted_title(), e, true);
                }
                app.list_side(tab, side);
            });
        });
    }

    /// Alt+Entrée : propriétés et droits (octal + cases rwx + récursif).
    fn props_dialog(self: &Rc<Self>, tab: u64) {
        let Some((side, dir, e)) = self.cursor_entry(tab) else { return };
        let kind = match e.kind {
            EntryKind::Dir => tr::kind_dir(),
            EntryKind::File => tr::kind_file(),
            EntryKind::Symlink { .. } => tr::kind_symlink(),
            EntryKind::Other => tr::kind_other(),
        };
        let info = tr::props_info(kind, &fmt_size(&e), &fmt_time(e.mtime), &fmt_perms(&e));
        let ui = &self.ui;
        ui.set_perms_title(tr::props_title(&display_name(&e.name)).into());
        ui.set_perms_info(info.into());
        // Les droits Unix ne s'appliquent qu'au distant.
        ui.set_perms_editable(side == REMOTE && e.permissions.is_some());
        ui.set_perms_can_recurse(e.is_dir());
        ui.set_perms_mode(i32::try_from(e.permissions.unwrap_or(0) & 0o777).unwrap_or(0));
        ui.set_perms_recursive(false);
        ui.set_perms_visible(true);
        let path = if side == REMOTE { remote_join(&dir, &e.name).ok() } else { None };
        self.st.borrow_mut().perms_target = Some((tab, path));
    }

    pub fn perms_apply(self: &Rc<Self>) {
        self.ui.set_perms_visible(false);
        let Some((tab, Some(path))) = self.st.borrow_mut().perms_target.take() else { return };
        let mode = u32::try_from(self.ui.get_perms_mode()).unwrap_or(0) & 0o777;
        let recursive = self.ui.get_perms_recursive();
        self.run_op(tab, REMOTE, move |sftp| async move {
            let s = sftp.ok_or(tr::sftp_not_connected())?;
            remote_chmod(&s, &path, mode, recursive, &CancellationToken::new())
                .await
                .map(|_| ())
                .map_err(err_s)
        });
    }

    pub fn perms_cancel(self: &Rc<Self>) {
        self.ui.set_perms_visible(false);
        self.st.borrow_mut().perms_target = None;
    }

    /// Fermeture de la fenêtre : confirmation si des transferts sont actifs.
    pub fn confirm_close(self: &Rc<Self>) -> bool {
        let active: usize = self
            .st
            .borrow()
            .tabs
            .iter()
            .map(|t| match &t.kind {
                TabKind::Files(f) => f.active_jobs(),
                TabKind::Term(_) => 0,
            })
            .sum();
        if active == 0 {
            return true;
        }
        let spec = DialogSpec {
            title: tr::quit_title().into(),
            text: tr::transfers_will_cancel(active),
            danger: true,
            buttons: vec![tr::quit().into(), common::cancel().into()],
            ..DialogSpec::default()
        };
        self.dialog(spec, |_, r| {
            if r.button == 0 {
                let _ = slint::quit_event_loop();
            }
        });
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, kind: EntryKind, size: u64) -> Entry {
        Entry {
            name: name.into(),
            kind,
            size,
            mtime: Some(0),
            permissions: Some(0o755),
            hidden: false,
            non_utf8: false,
        }
    }

    #[test]
    fn formatting_and_sorting() {
        assert_eq!(fmt_size(&e("a", EntryKind::File, 512)), "512 o");
        assert_eq!(fmt_size(&e("a", EntryKind::File, 1536)), "1,5 Kio");
        assert!(!fmt_size(&e("a", EntryKind::File, u64::MAX)).is_empty());
        assert_eq!(fmt_size(&e("d", EntryKind::Dir, 4096)), "");
        assert_eq!(fmt_perms(&e("d", EntryKind::Dir, 0)), "drwxr-xr-x");
        assert_eq!(fmt_time(Some(u64::MAX)), "");
        let mut v = vec![e("b", EntryKind::File, 1), e("Z", EntryKind::Dir, 0), e("a", EntryKind::File, 9)];
        sort_entries(&mut v, 0, false);
        assert_eq!(v.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Z", "a", "b"]);
        sort_entries(&mut v, 1, true);
        assert_eq!(v.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Z", "a", "b"]);
        assert_eq!(local_parent(r"C:\"), Some(String::new()));
        assert_eq!(local_parent(r"C:\a\b"), Some(r"C:\a".into()));
        assert_eq!(local_parent(""), None);
    }

    /// V4 : icône par type et par extension (table bornée, sans casse).
    #[test]
    fn file_icons_by_kind_and_extension() {
        assert_eq!(file_icon(&e("d", EntryKind::Dir, 0)), IconName::Folder);
        assert_eq!(file_icon(&e("l", EntryKind::Symlink { target_dir: Some(true) }, 0)), IconName::Link);
        assert_eq!(file_icon(&e("l", EntryKind::Symlink { target_dir: None }, 0)), IconName::Link);
        let mut bad = e("a\u{FFFD}.txt", EntryKind::File, 0);
        bad.non_utf8 = true;
        assert_eq!(file_icon(&bad), IconName::Warning);
        for (name, want) in [
            ("notes.TXT", IconName::FileText),
            ("config.yml", IconName::FileText),
            ("archive.tar.gz", IconName::FileArchive),
            ("x.7Z", IconName::FileArchive),
            ("photo.JPEG", IconName::FileImage),
            ("logo.svg", IconName::FileImage),
            ("binaire", IconName::File),
            (".bashrc", IconName::File),
            ("fin.", IconName::File),
            ("a.extensiontroplongue", IconName::File),
            ("a.exe", IconName::File),
            ("", IconName::File),
            ("é.ü", IconName::File),
        ] {
            assert_eq!(file_icon(&e(name, EntryKind::File, 1)), want, "{name}");
        }
        // Noms hostiles ou énormes : aucune panique, icône générique ou catégorie.
        let huge = format!("{}.txt", "a".repeat(100_000));
        assert_eq!(file_category(&huge), IconName::FileText);
        assert_eq!(file_category(&"\u{202E}.\u{0}".repeat(1000)), IconName::File);
    }

    /// 7.1.1 : touches du presse-papiers interne ; jamais avec Alt (AltGr) ;
    /// l'option « Ctrl+C/X/V simples » REMPLACE Ctrl+Maj+C/X/V (jamais les deux).
    #[test]
    fn v711_clip_keys() {
        assert_eq!(clip_key('C', true, false, true, false), Some(ClipKey::Copy));
        assert_eq!(clip_key('\u{3}', true, false, true, false), Some(ClipKey::Copy));
        assert_eq!(clip_key('\u{18}', true, false, true, false), Some(ClipKey::Cut));
        assert_eq!(clip_key('v', true, false, true, false), Some(ClipKey::Paste));
        // Sans l'option, Ctrl+C reste aux raccourcis assignés.
        assert_eq!(clip_key('c', true, false, false, false), None);
        assert_eq!(clip_key('c', true, false, false, true), Some(ClipKey::Copy));
        assert_eq!(clip_key('X', true, false, false, true), Some(ClipKey::Cut));
        assert_eq!(clip_key('\u{16}', true, false, false, true), Some(ClipKey::Paste));
        // Avec l'option, Ctrl+Maj+C/X/V ne fait plus rien ici.
        assert_eq!(clip_key('C', true, false, true, true), None);
        // AltGr, sans Ctrl, autre lettre, ancienne touche F5 : rien.
        assert_eq!(clip_key('c', true, true, true, false), None);
        assert_eq!(clip_key('c', false, false, true, false), None);
        assert_eq!(clip_key('a', true, false, true, false), None);
        assert_eq!(clip_key('\u{F708}', false, false, false, false), None);
    }

    /// 7.1.1 : textes du presse-papiers, vrais pluriels dans les deux langues.
    #[test]
    fn v711_clip_texts() {
        use sshclient_core::display::{set_thread_override, Lang, LangPref, Prefs};
        set_thread_override(Some(Prefs::default().resolve(Lang::Fr)));
        assert_eq!(tr::clip_copied(1), "1 élément copié, à coller dans l'autre panneau.");
        assert!(tr::clip_cut(2).starts_with("2 éléments coupés, "));
        assert_eq!(tr::moved_here(1), "1 élément déplacé.");
        assert_eq!(tr::move_into_itself("d"), "« d » ne peut pas être déplacé dans lui-même.");
        set_thread_override(Some(Prefs { lang: LangPref::EnUs, ..Prefs::default() }.resolve(Lang::EnUs)));
        assert_eq!(tr::clip_copied(2), "2 items copied, to paste in the other pane.");
        assert_eq!(tr::moved_here(1), "1 item moved.");
        set_thread_override(None);
    }

    /// V5.2 : textes de la vue Fichiers en français (identiques) et en anglais.
    #[test]
    fn v52_files_texts_both_languages() {
        use sshclient_core::display::{set_thread_override, Lang, LangPref, Prefs};
        set_thread_override(Some(Prefs::default().resolve(Lang::Fr)));
        assert_eq!(queue_summary(None), "aucun");
        // 7.1.1 : vrais pluriels français (0 et 1 au singulier).
        assert_eq!(tr::items(3), "3 éléments");
        assert_eq!(tr::items(1), "1 élément");
        assert_eq!(
            tr::delete_text(1, 2, 0),
            "1 fichier, 2 dossiers, 0 lien symbolique (les liens ne sont jamais suivis).\n\
             Cette action est définitive."
        );
        assert_eq!(
            tr::conflict_detail(10, "d1", None, "d2", Some(4)),
            "Source      : 10 octets — d1\nDestination : (absente) — d2\nFichier partiel (.part) : 4 octets"
        );
        assert_eq!(tr::transfer_question(true, 2, "/x"), "Déplacer 2 éléments vers « /x » ?");
        assert_eq!(tr::transfer_question(false, 1, "/x"), "Copier 1 élément vers « /x » ?");
        set_thread_override(Some(Prefs { lang: LangPref::EnUs, ..Prefs::default() }.resolve(Lang::EnUs)));
        assert_eq!(queue_summary(None), "none");
        assert_eq!(tr::items(1), "1 item");
        assert_eq!(tr::items(0), "0 items");
        assert_eq!(tr::transfer_question(false, 1, "/x"), "Copy 1 item to “/x”?");
        assert_eq!(tr::job_running(1, 3), "1/3 files");
        assert_eq!(tr::delete_title(2), "Delete 2 items?");
        assert_eq!(tr::props_title("a"), "Properties of “a”");
        assert_eq!(
            tr::conflict_detail(1, "d1", Some(2), "d2", None),
            "Source:      1 byte — d1\nDestination: 2 bytes — d2"
        );
        assert_eq!(crate::i18n::tabs::paste_title(3), "Paste 3 lines into the terminal?");
        assert_eq!(crate::i18n::list::favorites(), "Favorites");
        assert_eq!(crate::i18n::list::reach_label("x"), "Status: x");
        set_thread_override(None);
    }
}
