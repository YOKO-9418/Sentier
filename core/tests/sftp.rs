//! Tests d'intégration SFTP contre le serveur de test en boucle locale.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::sftp_server::Hooks;
use common::*;
use sha2::{Digest, Sha256};
use sshclient_core::ports::RenameReplacer;
use sshclient_core::sftp::*;
use sshclient_core::ssh::{connect, Connection};
use sshclient_core::testutil::{Rng, TempDir};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

const MB: usize = 1024 * 1024;

struct Env {
    // Ordre de destruction : connexion, serveur, puis dossier.
    conn: Connection,
    srv: TestServer,
    relay: Option<Relay>,
    hooks: Hooks,
    root: PathBuf,
    local: PathBuf,
    d: TempDir,
}

async fn setup(tag: &str, limits: bool, hooks: Hooks) -> Env {
    setup_opt(tag, limits, hooks, false).await
}

/// `via_relay` : connexion à travers un relais TCP que le test peut couper.
async fn setup_opt(tag: &str, limits: bool, hooks: Hooks, via_relay: bool) -> Env {
    let d = TempDir::new(tag);
    let ssh = d.path().join("ssh");
    let root = d.path().join("srv");
    let local = d.path().join("local");
    for p in [&ssh, &root, &local] {
        std::fs::create_dir_all(p).unwrap();
    }
    let (key, public) = write_key(&ssh, "id", None);
    let srv = TestServer::start(ServerOpts {
        authorized: vec![public],
        sftp_root: Some(root.clone()),
        sftp_limits: limits,
        sftp_hooks: hooks.clone(),
        ..Default::default()
    })
    .await;
    let relay = if via_relay { Some(Relay::start(Some(srv.port)).await) } else { None };
    let port = relay.as_ref().map_or(srv.port, |r| r.port);
    let mut t = target(port, &ssh);
    t.identity_files = vec![key];
    t.try_password = false;
    t.try_keyboard_interactive = false;
    let line = format!("[127.0.0.1]:{port} {}\n", srv.host_public().to_openssh().unwrap());
    std::fs::write(&t.known_hosts, line).unwrap();
    let (tx, _) = auto_user(Answers::default());
    let conn = connect(t, tx, Arc::new(RenameReplacer)).await.unwrap();
    Env { conn, srv, relay, hooks, root, local, d }
}

impl Env {
    async fn sftp(&self) -> Sftp {
        self.conn.open_sftp().await.unwrap()
    }
}

fn write_rand(path: &Path, len: usize, seed: u64) {
    let mut rng = Rng::new(seed);
    let mut buf = vec![0u8; len];
    for c in buf.chunks_mut(8) {
        let x = rng.next_u64().to_le_bytes();
        c.copy_from_slice(&x[..c.len()]);
    }
    std::fs::write(path, buf).unwrap();
}

fn sha(path: &Path) -> Vec<u8> {
    Sha256::digest(std::fs::read(path).unwrap()).to_vec()
}

fn down(remote: &str, local_dir: &Path) -> TransferItem {
    TransferItem::Download { remote: remote.into(), local_dir: local_dir.to_path_buf(), name: None }
}

fn up(local: &Path, remote_dir: &str) -> TransferItem {
    TransferItem::Upload { local: local.to_path_buf(), remote_dir: remote_dir.into(), name: None }
}

/// Attend que la file soit au repos avec tous les travaux `ids` terminés.
async fn wait_done(q: &TransferQueue, ids: &[JobId]) -> QueueSnapshot {
    let mut rx = q.subscribe();
    let deadline = Instant::now() + Duration::from_secs(600);
    loop {
        let s = rx.borrow_and_update().clone();
        if ids.iter().all(|id| s.job(*id).is_some_and(|j| j.state.is_finished())) {
            return s;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        tokio::time::timeout(left, rx.changed()).await.expect("file bloquée").unwrap();
    }
}

async fn run(q: &TransferQueue, items: Vec<TransferItem>) -> (Vec<JobId>, QueueSnapshot, Duration) {
    let t0 = Instant::now();
    let ids = q.push_all(items).unwrap();
    let s = wait_done(q, &ids).await;
    (ids, s, t0.elapsed())
}

fn mbps(bytes: usize, d: Duration) -> f64 {
    bytes as f64 / MB as f64 / d.as_secs_f64()
}

/// « Utilisateur » qui répond aux conflits dans l'ordre et note les questions.
type Seen = Arc<Mutex<Vec<(String, Option<u64>, Option<u64>)>>>;
fn responder(choices: Vec<ConflictChoice>) -> (mpsc::Sender<ConflictRequest>, Seen) {
    let (tx, mut rx) = mpsc::channel::<ConflictRequest>(4);
    let seen: Seen = Arc::default();
    let s = Arc::clone(&seen);
    tokio::spawn(async move {
        let mut it = choices.into_iter();
        while let Some(r) = rx.recv().await {
            s.lock().unwrap().push((r.name.clone(), r.dst_size, r.part_size));
            let c = it.next().unwrap_or(ConflictChoice { action: ConflictAction::Skip, apply_to_all: false });
            let _ = r.reply.send(c);
        }
    });
    (tx, seen)
}

fn choice(action: ConflictAction, all: bool) -> ConflictChoice {
    ConflictChoice { action, apply_to_all: all }
}

/// Tous les chemins (relatifs) sous `dir`.
fn tree(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(p) = stack.pop() {
        for e in std::fs::read_dir(&p).unwrap() {
            let e = e.unwrap();
            let rel = e.path().strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
            if e.file_type().unwrap().is_dir() {
                stack.push(e.path());
            }
            out.push(rel);
        }
    }
    out.sort();
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn listing_20000_entries_incremental() {
    let env = setup("sftp-list", false, Hooks::default()).await;
    let big = env.root.join("big");
    std::fs::create_dir(&big).unwrap();
    let t0 = Instant::now();
    for i in 0..20_000 {
        std::fs::File::create(big.join(format!("f{i:05}.txt"))).unwrap();
    }
    std::fs::write(big.join(".cache"), b"x").unwrap();
    println!("création de 20 001 fichiers : {:?}", t0.elapsed());
    let sftp = env.sftp().await;
    let cancel = CancellationToken::new();
    let mut batches = 0usize;
    let mut count = 0usize;
    let mut hidden = 0usize;
    let t0 = Instant::now();
    let mut first_batch = None;
    let sum = list_remote(
        &sftp,
        "/big",
        |b| {
            first_batch.get_or_insert_with(|| t0.elapsed());
            batches += 1;
            count += b.len();
            hidden += b.iter().filter(|e| e.hidden).count();
            assert!(b.iter().all(|e| e.kind == EntryKind::File && e.name != "." && e.name != ".."));
        },
        &cancel,
    )
    .await
    .unwrap();
    let total = t0.elapsed();
    println!(
        "listing 20 001 entrées : {batches} lots, premier lot après {:?}, total {total:?}",
        first_batch.unwrap()
    );
    assert_eq!(count, 20_001);
    assert_eq!(sum.entries, 20_001);
    assert_eq!(sum.rejected, 0);
    assert_eq!(hidden, 1);
    assert!(batches >= 200, "lecture incrémentale attendue ({batches} lots)");

    // Annulation pendant le listing.
    let cancel = CancellationToken::new();
    let mut n = 0;
    let c2 = cancel.clone();
    let r = list_remote(
        &sftp,
        "/big",
        |_| {
            n += 1;
            if n == 3 {
                c2.cancel();
            }
        },
        &cancel,
    )
    .await;
    assert_eq!(r, Err(SftpError::Cancelled));
    assert_eq!(n, 3);

    // Listing local.
    let l = list_local(&big).unwrap();
    assert_eq!(l.len(), 20_001);
    assert_eq!(realpath(&sftp, "/big/../big/./").await.unwrap(), "/big");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn transfers_0_1_50mb_both_ways() {
    let env = setup("sftp-xfer", false, Hooks::default()).await;
    let sftp = env.sftp().await;
    let info = sftp.info();
    assert!(info.posix_rename);
    assert_eq!(info.limits, None);
    assert_eq!((info.read_chunk, info.write_chunk, info.in_flight), (32 * 1024, 32 * 1024, 16));
    let q = TransferQueue::new(sftp, None, TransferOptions::default());
    let src = env.d.path().join("src");
    std::fs::create_dir(&src).unwrap();
    let sizes = [("zero.bin", 0usize), ("one.bin", 1), ("big.bin", 50 * MB)];
    for (i, (n, len)) in sizes.iter().enumerate() {
        write_rand(&src.join(n), *len, 7 + i as u64);
    }
    let mtime = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    std::fs::File::options().write(true).open(src.join("one.bin")).unwrap().set_modified(mtime).unwrap();

    // Envoi.
    for (n, len) in sizes {
        let (ids, s, d) = run(&q, vec![up(&src.join(n), "/")]).await;
        let j = s.job(ids[0]).unwrap();
        assert_eq!(j.state, JobState::Done, "{n}: {:?}", j.state);
        assert_eq!(j.bytes_done, len as u64);
        assert_eq!(sha(&env.root.join(n)), sha(&src.join(n)), "{n}");
        assert!(!env.root.join(format!("{n}.part")).exists());
        if len == 50 * MB {
            println!("ENVOI 50 Mo (sans limits@openssh.com, 32 Kio × 16) : {:.1} Mo/s ({d:?})", mbps(len, d));
        }
    }
    assert_eq!(std::fs::metadata(env.root.join("one.bin")).unwrap().modified().unwrap(), mtime);

    // Réception.
    let dst = env.local.clone();
    for (n, len) in sizes {
        let (ids, s, d) = run(&q, vec![down(&format!("/{n}"), &dst)]).await;
        let j = s.job(ids[0]).unwrap();
        assert_eq!(j.state, JobState::Done, "{n}: {:?}", j.state);
        assert_eq!(j.bytes_done, len as u64);
        assert_eq!(sha(&dst.join(n)), sha(&src.join(n)), "{n}");
        assert!(!dst.join(format!("{n}.part")).exists());
        if len == 50 * MB {
            println!(
                "RÉCEPTION 50 Mo (sans limits@openssh.com, 32 Kio × 16) : {:.1} Mo/s ({d:?})",
                mbps(len, d)
            );
            assert!(j.speed_bps > 0);
        }
    }
    assert_eq!(std::fs::metadata(dst.join("one.bin")).unwrap().modified().unwrap(), mtime);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn throughput_with_limits_extension() {
    let env = setup("sftp-limits", true, Hooks::default()).await;
    let sftp = env.sftp().await;
    let info = sftp.info();
    let l = info.limits.expect("limits@openssh.com annoncée");
    assert_eq!(l.max_read_len, Some(64 * 1024));
    assert_eq!((info.read_chunk, info.write_chunk), (64 * 1024, 64 * 1024));
    let q = TransferQueue::new(sftp, None, TransferOptions::default());
    let src = env.d.path().join("big.bin");
    write_rand(&src, 50 * MB, 99);
    let (ids, s, d) = run(&q, vec![up(&src, "/")]).await;
    assert_eq!(s.job(ids[0]).unwrap().state, JobState::Done);
    println!("ENVOI 50 Mo (limits@openssh.com, 64 Kio × 16) : {:.1} Mo/s ({d:?})", mbps(50 * MB, d));
    let (ids, s, d) = run(&q, vec![down("/big.bin", &env.local)]).await;
    assert_eq!(s.job(ids[0]).unwrap().state, JobState::Done);
    println!("RÉCEPTION 50 Mo (limits@openssh.com, 64 Kio × 16) : {:.1} Mo/s ({d:?})", mbps(50 * MB, d));
    assert_eq!(sha(&env.local.join("big.bin")), sha(&src));
    assert_eq!(sha(&env.root.join("big.bin")), sha(&src));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn resume_existing_part_both_ways() {
    let env = setup("sftp-resume", false, Hooks::default()).await;
    let (tx, seen) =
        responder(vec![choice(ConflictAction::Resume, false), choice(ConflictAction::Resume, false)]);
    let q = TransferQueue::new(env.sftp().await, Some(tx), TransferOptions::default());
    let full = env.d.path().join("full.bin");
    write_rand(&full, 3 * MB + 123, 5);
    let data = std::fs::read(&full).unwrap();

    // Réception : `.part` local contenant le premier Mio.
    std::fs::copy(&full, env.root.join("r.bin")).unwrap();
    std::fs::write(env.local.join("r.bin.part"), &data[..MB]).unwrap();
    let (ids, s, _) = run(&q, vec![down("/r.bin", &env.local)]).await;
    let j = s.job(ids[0]).unwrap();
    assert_eq!(j.state, JobState::Done);
    assert_eq!(j.bytes_done, (2 * MB + 123) as u64, "seule la fin est transférée");
    assert_eq!(sha(&env.local.join("r.bin")), sha(&full));
    assert!(!env.local.join("r.bin.part").exists());

    // Envoi : `.part` distant contenant le premier Mio.
    std::fs::write(env.root.join("full.bin.part"), &data[..MB]).unwrap();
    let (ids, s, _) = run(&q, vec![up(&full, "/")]).await;
    let j = s.job(ids[0]).unwrap();
    assert_eq!(j.state, JobState::Done);
    assert_eq!(j.bytes_done, (2 * MB + 123) as u64);
    assert_eq!(sha(&env.root.join("full.bin")), sha(&full));
    assert!(!env.root.join("full.bin.part").exists());

    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        seen,
        vec![("r.bin".into(), None, Some(MB as u64)), ("full.bin".into(), None, Some(MB as u64))]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn conflicts_overwrite_skip_rename_resume_for_all() {
    let env = setup("sftp-conflict", false, Hooks::default()).await;
    let (tx, seen) = responder(vec![
        choice(ConflictAction::Overwrite, false),
        choice(ConflictAction::Skip, false),
        choice(ConflictAction::Rename, false),
        choice(ConflictAction::Skip, true),
        // Après effacement du « pour tous » :
        choice(ConflictAction::Overwrite, true),
    ]);
    let q = TransferQueue::new(env.sftp().await, Some(tx), TransferOptions::default());
    q.set_parallelism(1).unwrap();
    for n in ["a.txt", "b.txt", "c.txt", "d1.txt", "d2.txt", "e1.txt", "e2.txt"] {
        std::fs::write(env.root.join(n), format!("distant {n}")).unwrap();
        std::fs::write(env.local.join(n), "ancien local").unwrap();
    }
    let l = &env.local;
    let (ids, s, _) = run(&q, vec![down("/a.txt", l), down("/b.txt", l), down("/c.txt", l)]).await;
    let st: Vec<_> = ids.iter().map(|i| s.job(*i).unwrap().state.clone()).collect();
    assert_eq!(st, vec![JobState::Done, JobState::Skipped, JobState::Done]);
    assert_eq!(std::fs::read_to_string(l.join("a.txt")).unwrap(), "distant a.txt");
    assert_eq!(std::fs::read_to_string(l.join("b.txt")).unwrap(), "ancien local");
    assert_eq!(std::fs::read_to_string(l.join("c.txt")).unwrap(), "ancien local");
    assert_eq!(std::fs::read_to_string(l.join("c (1).txt")).unwrap(), "distant c.txt");

    // « Ignorer pour tous » : une seule question pour d1 et d2.
    let (ids, s, _) = run(&q, vec![down("/d1.txt", l), down("/d2.txt", l)]).await;
    assert!(ids.iter().all(|i| s.job(*i).unwrap().state == JobState::Skipped));
    assert_eq!(seen.lock().unwrap().len(), 4);

    // Choix oublié → nouvelle question ; « écraser pour tous ».
    q.clear_conflict_policy();
    let (ids, s, _) = run(&q, vec![down("/e1.txt", l), down("/e2.txt", l)]).await;
    assert!(ids.iter().all(|i| s.job(*i).unwrap().state == JobState::Done));
    assert_eq!(std::fs::read_to_string(l.join("e2.txt")).unwrap(), "distant e2.txt");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 5);
    assert_eq!(seen[0], ("a.txt".into(), Some(12), None));
    assert_eq!(seen[4].0, "e1.txt");

    // Envoi avec conflit : renommage côté serveur.
    let (tx, _) = responder(vec![choice(ConflictAction::Rename, false)]);
    let q = TransferQueue::new(env.sftp().await, Some(tx), TransferOptions::default());
    let (ids, s, _) = run(&q, vec![up(&l.join("a.txt"), "/")]).await;
    assert_eq!(s.job(ids[0]).unwrap().state, JobState::Done);
    assert_eq!(std::fs::read_to_string(env.root.join("a (1).txt")).unwrap(), "distant a.txt");

    // Sans interface : conflit = ignoré, avec avertissement.
    let q = TransferQueue::new(env.sftp().await, None, TransferOptions::default());
    let (ids, s, _) = run(&q, vec![up(&l.join("a.txt"), "/")]).await;
    let j = s.job(ids[0]).unwrap();
    assert_eq!(j.state, JobState::Skipped);
    assert!(j.warnings.iter().any(|w| w.contains("conflit")));
}

/// V3 B6 : fichier ignoré dans un dossier = avertissement (« Déplacer » garde la
/// source) ; `.part` jonction jamais suivi ; collision de casse en parallèle
/// jamais fusionnée.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[cfg(windows)] // 7.1.2 : test Windows (jonction mklink /J, casse NTFS)
async fn v3_skip_in_folder_part_junction_and_case_collision() {
    let env = setup("sftp-v3-local", false, Hooks::default()).await;
    let l = &env.local;
    // 1) Dossier avec un fichier en conflit « Ignorer pour tous ».
    std::fs::create_dir_all(env.root.join("d")).unwrap();
    std::fs::write(env.root.join("d").join("a.txt"), "distant a").unwrap();
    std::fs::write(env.root.join("d").join("b.txt"), "distant b").unwrap();
    std::fs::create_dir_all(l.join("d")).unwrap();
    std::fs::write(l.join("d").join("a.txt"), "local a").unwrap();
    let (tx, _) = responder(vec![choice(ConflictAction::Skip, true)]);
    let q = TransferQueue::new(env.sftp().await, Some(tx), TransferOptions::default());
    let (ids, s, _) = run(&q, vec![down("/d", l)]).await;
    let j = s.job(ids[0]).unwrap();
    assert_eq!(j.state, JobState::Done);
    assert!(j.warnings.iter().any(|w| w.contains("a.txt") && w.contains("ignoré")), "{:?}", j.warnings);
    assert_eq!(std::fs::read_to_string(l.join("d").join("a.txt")).unwrap(), "local a");
    assert_eq!(std::fs::read_to_string(l.join("d").join("b.txt")).unwrap(), "distant b");

    // 2) `.part` = jonction vers un autre dossier : refusé, cible intacte.
    std::fs::write(env.root.join("p.txt"), "contenu").unwrap();
    let target = env.d.path().join("cible-jonction");
    std::fs::create_dir_all(&target).unwrap();
    let st = std::process::Command::new(r"C:\Windows\System32\cmd.exe")
        .args(["/c", "mklink", "/J"])
        .arg(l.join("p.txt.part"))
        .arg(&target)
        .output()
        .unwrap();
    assert!(st.status.success(), "mklink /J");
    let (tx, _) = responder(vec![choice(ConflictAction::Overwrite, false)]);
    let q = TransferQueue::new(env.sftp().await, Some(tx), TransferOptions::default());
    let (ids, s, _) = run(&q, vec![down("/p.txt", l)]).await;
    assert!(
        matches!(s.job(ids[0]).unwrap().state, JobState::Failed(_)),
        "{:?}",
        s.job(ids[0]).unwrap().state
    );
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0, "rien écrit à travers la jonction");
    assert!(!l.join("p.txt").exists());
    std::fs::remove_dir(l.join("p.txt.part")).unwrap();

    // 3) `A.bin` et `a.bin` (casse) en parallèle vers NTFS : jamais de mélange.
    let l2 = env.d.path().join("casse");
    std::fs::create_dir_all(&l2).unwrap();
    std::fs::write(env.root.join("A.bin"), vec![0x41u8; MB]).unwrap();
    std::fs::write(env.root.join("a.bin"), vec![0x61u8; MB]).unwrap();
    for _ in 0..3 {
        let _ = std::fs::remove_file(l2.join("a.bin"));
        let q = TransferQueue::new(env.sftp().await, None, TransferOptions::default());
        q.set_parallelism(2).unwrap();
        let (ids, s, _) = run(&q, vec![down("/A.bin", &l2), down("/a.bin", &l2)]).await;
        let done = ids.iter().filter(|i| s.job(**i).unwrap().state == JobState::Done).count();
        assert_eq!(done, 1, "un seul des deux écrit le fichier");
        let got = std::fs::read(l2.join("a.bin")).unwrap();
        assert!(got == vec![0x41u8; MB] || got == vec![0x61u8; MB], "fichier fusionné");
        assert_eq!(std::fs::read_dir(&l2).unwrap().count(), 1, "aucun .part résiduel");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn remote_ops_rename_mkdir_delete_chmod() {
    let env = setup("sftp-ops", false, Hooks::default()).await;
    let sftp = env.sftp().await;
    let c = CancellationToken::new();
    remote_mkdir(&sftp, "/d").await.unwrap();
    assert!(remote_mkdir(&sftp, "/d").await.is_err());
    remote_mkdir(&sftp, "/d/sub").await.unwrap();
    std::fs::write(env.root.join("d/sub/f1"), "1").unwrap();
    std::fs::write(env.root.join("d/f2"), "2").unwrap();
    std::fs::write(env.root.join("x"), "x").unwrap();
    assert!(remote_lstat(&sftp, "/d").await.unwrap().is_dir());

    // Renommage (posix-rename annoncé) ; refus si la destination existe.
    remote_rename(&sftp, "/x", "/y", false).await.unwrap();
    assert!(env.srv.events.contains("sftp posix-rename"));
    std::fs::write(env.root.join("z"), "z").unwrap();
    assert!(matches!(remote_rename(&sftp, "/y", "/z", false).await, Err(SftpError::AlreadyExists(_))));
    remote_rename(&sftp, "/y", "/z", true).await.unwrap();
    assert_eq!(std::fs::read_to_string(env.root.join("z")).unwrap(), "x");

    // chmod simple et récursif (liens ignorés).
    env.hooks.add_symlink("/d/lien", "/z");
    remote_chmod(&sftp, "/z", 0o600, false, &c).await.unwrap();
    assert_eq!(env.hooks.perms("/z"), Some(0o600));
    assert_eq!(remote_stat(&sftp, "/z").await.unwrap().permissions, Some(0o600));
    let n = remote_chmod(&sftp, "/d", 0o750, true, &c).await.unwrap();
    assert_eq!(n, Count { files: 2, dirs: 2, links: 0 });
    for p in ["/d", "/d/sub", "/d/sub/f1", "/d/f2"] {
        assert_eq!(env.hooks.perms(p), Some(0o750), "{p}");
    }
    assert_eq!(env.hooks.perms("/z"), Some(0o600), "la cible d'un lien n'est pas modifiée");

    // 7.1.5 : setgid d'un dossier partagé gardé ; d'un fichier, retiré (comme `chmod`).
    remote_chmod(&sftp, "/d/sub", 0o2775, false, &c).await.unwrap();
    remote_chmod(&sftp, "/d/f2", 0o4755, false, &c).await.unwrap();
    remote_chmod(&sftp, "/d", 0o750, true, &c).await.unwrap();
    assert_eq!(env.hooks.perms("/d/sub"), Some(0o2750));
    assert_eq!(env.hooks.perms("/d/f2"), Some(0o750));

    // Comptage puis suppression récursive.
    let n = remote_count(&sftp, "/d", &c).await.unwrap();
    assert_eq!(n, Count { files: 2, dirs: 2, links: 1 });
    for bad in ["/", "", ".", "//", "/d/..", "/./", "d/../.."] {
        assert!(matches!(remote_delete(&sftp, bad, &c, |_| {}).await, Err(SftpError::Refused(_))), "{bad:?}");
    }
    let mut steps = 0;
    let done = remote_delete(&sftp, "/d", &c, |_| steps += 1).await.unwrap();
    assert_eq!(done, n);
    assert_eq!(steps, 5);
    assert!(!env.root.join("d").exists());
    assert!(env.root.join("z").exists(), "la cible du lien survit");

    // Local : mkdir, renommage sans écrasement, suppression récursive, refus.
    let l = env.local.join("ld");
    local_mkdir(&l).unwrap();
    std::fs::write(l.join("a"), "a").unwrap();
    std::fs::write(env.local.join("b"), "b").unwrap();
    assert!(matches!(local_rename(&l.join("a"), &env.local.join("b")), Err(SftpError::AlreadyExists(_))));
    local_rename(&l.join("a"), &l.join("a2")).unwrap();
    assert_eq!(local_count(&l, &c).unwrap(), Count { files: 1, dirs: 1, links: 0 });
    for bad in [Path::new(""), Path::new("C:\\"), Path::new("\\"), Path::new("rel"), Path::new("C:\\x\\..")] {
        assert!(matches!(local_delete(bad, &c), Err(SftpError::Refused(_))), "{bad:?}");
    }
    local_delete(&l, &c).unwrap();
    assert!(!l.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn rename_without_posix_rename() {
    let hooks = Hooks::default();
    hooks.disable_posix_rename();
    let env = setup("sftp-plain", false, hooks).await;
    let sftp = env.sftp().await;
    assert!(!sftp.info().posix_rename);
    std::fs::write(env.root.join("a"), "a").unwrap();
    std::fs::write(env.root.join("b"), "b").unwrap();
    remote_rename(&sftp, "/a", "/b", true).await.unwrap();
    assert_eq!(std::fs::read_to_string(env.root.join("b")).unwrap(), "a");
    assert!(env.srv.events.contains("sftp rename"));
    assert!(!env.srv.events.contains("sftp posix-rename"));
    // Envoi avec écrasement : suppression puis RENAME.
    let (tx, _) = responder(vec![choice(ConflictAction::Overwrite, false)]);
    let q = TransferQueue::new(sftp, Some(tx), TransferOptions::default());
    std::fs::write(env.local.join("b"), "nouveau").unwrap();
    let (ids, s, _) = run(&q, vec![up(&env.local.join("b"), "/")]).await;
    assert_eq!(s.job(ids[0]).unwrap().state, JobState::Done);
    assert_eq!(std::fs::read_to_string(env.root.join("b")).unwrap(), "nouveau");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn symlinks_shown_never_followed() {
    let env = setup("sftp-links", false, Hooks::default()).await;
    let sftp = env.sftp().await;
    let c = CancellationToken::new();
    std::fs::create_dir_all(env.root.join("target/inner")).unwrap();
    std::fs::write(env.root.join("target/inner/keep.txt"), "garde").unwrap();
    std::fs::write(env.root.join("target/file.txt"), "contenu cible").unwrap();
    std::fs::create_dir(env.root.join("tree")).unwrap();
    std::fs::write(env.root.join("tree/own.txt"), "à moi").unwrap();
    env.hooks.add_symlink("/tree/link_dir", "/target");
    env.hooks.add_symlink("/tree/link_file", "../target/file.txt");
    env.hooks.add_symlink("/tree/dangling", "/nulle/part");

    let mut entries = Vec::new();
    list_remote(&sftp, "/tree", |b| entries.extend(b), &c).await.unwrap();
    let kind = |n: &str| entries.iter().find(|e| e.name == n).unwrap().kind;
    assert_eq!(kind("link_dir"), EntryKind::Symlink { target_dir: Some(true) });
    assert_eq!(kind("link_file"), EntryKind::Symlink { target_dir: Some(false) });
    assert_eq!(kind("dangling"), EntryKind::Symlink { target_dir: None });
    assert_eq!(remote_readlink(&sftp, "/tree/link_dir").await.unwrap(), "/target");
    assert!(remote_lstat(&sftp, "/tree/link_dir").await.unwrap().kind != EntryKind::Dir);
    assert!(remote_stat(&sftp, "/tree/link_dir").await.unwrap().is_dir());

    // Réception récursive : lien vers dossier ignoré (avertissement),
    // lien vers fichier : contenu de la cible.
    let q = TransferQueue::new(sftp.clone(), None, TransferOptions::default());
    let (ids, s, _) = run(&q, vec![down("/tree", &env.local)]).await;
    let j = s.job(ids[0]).unwrap();
    assert_eq!(j.state, JobState::Done, "{:?}", j.state);
    assert!(
        j.warnings.iter().any(|w| w.contains("link_dir") && w.contains("dossier ignoré")),
        "{:?}",
        j.warnings
    );
    assert!(j.warnings.iter().any(|w| w.contains("dangling")), "{:?}", j.warnings);
    assert_eq!(tree(&env.local), vec!["tree", "tree/link_file", "tree/own.txt"]);
    assert_eq!(std::fs::read_to_string(env.local.join("tree/link_file")).unwrap(), "contenu cible");

    // Lien vers dossier en racine du transfert : ignoré.
    let (ids, s, _) = run(&q, vec![down("/tree/link_dir", &env.local)]).await;
    assert_eq!(s.job(ids[0]).unwrap().state, JobState::Skipped);

    // Suppression récursive : les liens sont supprimés, jamais suivis.
    let n = remote_count(&sftp, "/tree", &c).await.unwrap();
    assert_eq!(n, Count { files: 1, dirs: 1, links: 3 });
    remote_delete(&sftp, "/tree", &c, |_| {}).await.unwrap();
    assert!(!env.root.join("tree").exists());
    assert!(!env.hooks.symlink_exists("/tree/link_dir"));
    assert_eq!(std::fs::read_to_string(env.root.join("target/inner/keep.txt")).unwrap(), "garde");
    assert!(env.root.join("target/file.txt").exists());

    // Local : jonction (créable sans privilège) jamais suivie.
    let tgt = env.d.path().join("jtarget");
    std::fs::create_dir(&tgt).unwrap();
    std::fs::write(tgt.join("survivant.txt"), "ok").unwrap();
    let ld = env.local.join("ldel");
    std::fs::create_dir(&ld).unwrap();
    let j = ld.join("jonction");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&j)
        .arg(&tgt)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if made {
        let l = list_local(&ld).unwrap();
        assert_eq!(l[0].kind, EntryKind::Symlink { target_dir: Some(true) });
        assert_eq!(local_count(&ld, &c).unwrap(), Count { files: 0, dirs: 1, links: 1 });
        local_delete(&ld, &c).unwrap();
        assert!(!ld.exists());
        assert!(tgt.join("survivant.txt").exists(), "la cible de la jonction survit");
        // Envoi récursif : jonction ignorée.
        std::fs::create_dir(&ld).unwrap();
        std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&j).arg(&tgt).output().unwrap();
        std::fs::write(ld.join("f.txt"), "f").unwrap();
        let (ids, s, _) = run(&q, vec![up(&ld, "/")]).await;
        let job = s.job(ids[0]).unwrap();
        assert_eq!(job.state, JobState::Done);
        assert!(job.warnings.iter().any(|w| w.contains("jonction")), "{:?}", job.warnings);
        assert!(env.root.join("ldel/f.txt").exists());
        assert!(!env.root.join("ldel/jonction").exists());
    } else {
        println!("mklink /J indisponible : volet jonction ignoré");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hostile_names_never_escape() {
    let env = setup("sftp-hostile", false, Hooks::default()).await;
    let hostile = [
        "..",
        "../evil",
        "..\\evil",
        "a/b",
        "/abs",
        "C:\\x",
        "C:evil",
        "\\\\srv\\share",
        "CON",
        "nul.txt",
        "aux .log",
        "COM1",
        "a<b",
        "q?",
        "trail.",
        "trail ",
        "ctl\x1b[31m",
        "nl\nx",
        "nul\0byte",
        "",
        "evil:stream",
    ];
    env.hooks.set_hostile("/h", &hostile);
    std::fs::create_dir(env.root.join("h")).unwrap();
    std::fs::write(env.root.join("h/ok.txt"), "ok").unwrap();
    std::fs::create_dir(env.root.join("h/sub")).unwrap();
    std::fs::write(env.root.join("h/sub/ok2.txt"), "ok2").unwrap();
    let sftp = env.sftp().await;
    let c = CancellationToken::new();
    let mut names = Vec::new();
    let sum = list_remote(&sftp, "/h", |b| names.extend(b.into_iter().map(|e| e.name)), &c).await.unwrap();
    // Invalides même côté serveur : "../evil", "a/b", "/abs", 3 × contrôles, ""
    // (".." est ignoré silencieusement, comme ".").
    assert_eq!(sum.rejected, 7, "{names:?}");
    assert!(names.contains(&"CON".to_string()) && names.contains(&"C:\\x".to_string()));
    assert!(names.iter().all(|n| !n.contains('/') && n != ".." && !n.contains(char::is_control)));

    let q = TransferQueue::new(sftp, None, TransferOptions::default());
    let dest = env.local.join("dest");
    std::fs::create_dir(&dest).unwrap();
    let (ids, s, _) = run(&q, vec![down("/h", &dest)]).await;
    let j = s.job(ids[0]).unwrap();
    assert_eq!(j.state, JobState::Done, "{:?}", j.state);
    // Rien n'est écrit hors de la destination, et seuls les noms sûrs y sont.
    assert_eq!(tree(&dest), vec!["h", "h/ok.txt", "h/sub", "h/sub/ok2.txt"]);
    assert_eq!(tree(&env.local), vec!["dest", "dest/h", "dest/h/ok.txt", "dest/h/sub", "dest/h/sub/ok2.txt"]);
    let mut top: Vec<String> = std::fs::read_dir(env.d.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    top.sort();
    assert_eq!(top, ["local", "srv", "ssh"]);
    assert!(!env.d.path().parent().unwrap().join("evil").exists());
    for n in ["CON", "nul.txt", "aux .log", "a<b", "C:\\x", "C:evil", "..\\evil", "trail.", "evil:stream"] {
        assert!(j.warnings.iter().any(|w| w.contains(&format!("/h/{n} :"))), "{n} : {:?}", j.warnings);
    }
    // 7.1.4 : accord exact (avant : « 7 nom(s) invalide(s) »).
    assert!(j.warnings.iter().any(|w| w.contains("7 noms invalides ignorés")), "{:?}", j.warnings);

    // Fichier unique au nom hostile : refus explicite ; nom de remplacement accepté.
    let (ids, s, _) = run(&q, vec![down("/h/CON", &dest)]).await;
    assert!(matches!(&s.job(ids[0]).unwrap().state, JobState::Failed(m) if m.contains("réservé")));
    assert_eq!(names::sanitize_local_name("CON").as_deref(), Some("_CON"));
    let item = TransferItem::Download {
        remote: "/h/ok.txt".into(),
        local_dir: dest.clone(),
        name: Some("..".into()),
    };
    let (ids, s, _) = run(&q, vec![item]).await;
    assert!(matches!(&s.job(ids[0]).unwrap().state, JobState::Failed(_)));
    assert_eq!(tree(&env.local).len(), 5);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_mid_transfer_leaves_no_file() {
    let env = setup_opt("sftp-cancel", false, Hooks::default(), true).await;
    let q = TransferQueue::new(env.sftp().await, None, TransferOptions::default());
    let src = env.d.path().join("big.bin");
    write_rand(&src, 50 * MB, 3);
    std::fs::copy(&src, env.root.join("big.bin")).unwrap();

    async fn cancel_after(q: &TransferQueue, id: JobId, bytes: u64) -> QueueSnapshot {
        let mut rx = q.subscribe();
        loop {
            let s = rx.borrow_and_update().clone();
            if let Some(j) = s.job(id) {
                assert!(!j.state.is_finished(), "terminé trop tôt : {:?}", j.state);
                if j.bytes_done >= bytes {
                    q.cancel(id);
                    return wait_done(q, &[id]).await;
                }
            }
            rx.changed().await.unwrap();
        }
    }

    // Réception annulée : ni fichier final ni `.part`.
    let id = q.push(down("/big.bin", &env.local)).unwrap();
    let s = cancel_after(&q, id, 5 * MB as u64).await;
    assert_eq!(s.job(id).unwrap().state, JobState::Cancelled);
    assert!(s.job(id).unwrap().bytes_done < 50 * MB as u64);
    assert!(tree(&env.local).is_empty(), "{:?}", tree(&env.local));

    // Envoi annulé : rien côté serveur (le `.part` est supprimé).
    std::fs::create_dir(env.root.join("in")).unwrap();
    let id = q.push(up(&src, "/in")).unwrap();
    let s = cancel_after(&q, id, 5 * MB as u64).await;
    assert_eq!(s.job(id).unwrap().state, JobState::Cancelled);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !tree(&env.root.join("in")).is_empty() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(tree(&env.root.join("in")).is_empty(), "{:?}", tree(&env.root.join("in")));

    // Coupure réseau : échec, `.part` conservé (reprise possible), jamais de final tronqué.
    let id = q.push(down("/big.bin", &env.local)).unwrap();
    let mut rx = q.subscribe();
    loop {
        let s = rx.borrow_and_update().clone();
        if s.job(id).is_some_and(|j| j.bytes_done >= 5 * MB as u64) {
            break;
        }
        rx.changed().await.unwrap();
    }
    env.relay.as_ref().unwrap().cut();
    let s = wait_done(&q, &[id]).await;
    assert!(matches!(&s.job(id).unwrap().state, JobState::Failed(_)), "{:?}", s.job(id).unwrap().state);
    assert!(!env.local.join("big.bin").exists());
    let part = std::fs::metadata(env.local.join("big.bin.part")).unwrap().len();
    assert!(part > 0 && part < 50 * MB as u64);
}

/// V3 F : nom distant non UTF-8 (`0xFF 0xFE`) : le listing réussit, l'entrée est
/// marquée et JAMAIS utilisée (elle pourrait désigner un autre fichier).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn non_utf8_remote_names_listed_never_used() {
    let env = setup("sftp-v3-utf8", false, Hooks::default()).await;
    let n = env.root.join("n");
    std::fs::create_dir_all(&n).unwrap();
    // Sur le disque du serveur : « a@# .txt » (envoyé « a\xFF\xFE.txt ») et un
    // AUTRE fichier dont le nom UTF-8 valide est celui que donnerait le décodage.
    std::fs::write(n.join("a@#.txt"), "vrai").unwrap();
    std::fs::write(n.join("a\u{FFFD}\u{FFFD}.txt"), "autre").unwrap();
    std::fs::write(n.join("ok.txt"), "ok").unwrap();
    env.hooks.set_fuzz(Some(common::sftp_server::PATCH_NON_UTF8));
    let sftp = env.sftp().await;
    let c = CancellationToken::new();

    // 1) Listing : réussi, entrées marquées, nom affiché « \x?? ».
    let mut got = Vec::new();
    let sum = list_remote(&sftp, "/n", |b| got.extend(b), &c).await.unwrap();
    assert_eq!(sum.entries, 3);
    let bad: Vec<_> = got.iter().filter(|e| e.non_utf8).collect();
    assert_eq!(bad.len(), 2, "{got:?}");
    assert!(got.iter().any(|e| e.name == "ok.txt" && !e.non_utf8));
    assert_eq!(sshclient_core::sftp::display_non_utf8(&bad[0].name), "a\\x??\\x??.txt");

    // 2) Aucune opération : chemin refusé avant toute requête.
    let p = format!("/n/{}", bad[0].name);
    for r in [
        remote_delete(&sftp, &p, &c, |_| {}).await.err(),
        remote_lstat(&sftp, &p).await.err(),
        remote_rename(&sftp, &p, "/n/x.txt", false).await.err(),
    ] {
        let e = r.expect("refusé");
        assert!(e.to_string().contains("non UTF-8"), "{e}");
    }
    assert_eq!(std::fs::read_to_string(n.join("a\u{FFFD}\u{FFFD}.txt")).unwrap(), "autre");

    // 3) Téléchargement du dossier : seules les entrées sûres, avertissements.
    let q = TransferQueue::new(sftp, None, TransferOptions::default());
    let (ids, s, _) = run(&q, vec![down("/n", &env.local)]).await;
    let j = s.job(ids[0]).unwrap();
    assert_eq!(j.state, JobState::Done);
    assert_eq!(j.warnings.iter().filter(|w| w.contains("non UTF-8")).count(), 2, "{:?}", j.warnings);
    assert_eq!(tree(&env.local.join("n")), vec!["ok.txt".to_owned()]);
    env.hooks.set_fuzz(None);
}

/// V3 E : une erreur sur un fichier n'arrête plus le job d'un dossier.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn folder_job_continues_after_file_errors() {
    let env = setup_opt("sftp-v3-errors", false, Hooks::default(), true).await;
    let l = &env.local;
    std::fs::create_dir_all(env.root.join("d")).unwrap();
    for i in 0..50 {
        std::fs::write(env.root.join("d").join(format!("f{i:02}")), format!("contenu {i}")).unwrap();
    }
    env.hooks.set_denied(&["/d/f07", "/d/f21", "/d/f42"]);
    let q = TransferQueue::new(env.sftp().await, None, TransferOptions::default());

    // 1) 50 fichiers dont 3 refusés : job terminé, résumé exact.
    let (ids, s, _) = run(&q, vec![down("/d", l)]).await;
    let j = s.job(ids[0]).unwrap();
    assert_eq!(j.state, JobState::Done);
    assert!(j.done_with_errors() && !j.fully_succeeded());
    assert_eq!(j.failed, 3);
    let names: Vec<&str> = j.failures.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, vec!["f07", "f21", "f42"]);
    assert!(j.failures.iter().all(|f| f.reason.contains("accès refusé")), "{:?}", j.failures);
    assert_eq!(j.files_done, 50);
    assert_eq!(tree(&l.join("d")).len(), 47);
    assert!(!l.join("d").join("f07").exists() && !l.join("d").join("f07.part").exists());

    // 2) « Relancer les échecs » : un travail par fichier, liste retirée du job d'origine.
    env.hooks.set_denied(&[]);
    let retried = q.retry_failures(ids[0]).unwrap();
    assert_eq!(retried.len(), 3);
    let s = wait_done(&q, &retried).await;
    assert!(retried.iter().all(|i| s.job(*i).unwrap().state == JobState::Done));
    assert!(s.job(ids[0]).unwrap().failures.is_empty());
    assert_eq!(tree(&l.join("d")).len(), 50);
    assert_eq!(std::fs::read_to_string(l.join("d").join("f21")).unwrap(), "contenu 21");

    // 3) Envoi d'un dossier avec un fichier refusé côté serveur : « Déplacer »
    //    ne supprimerait pas la source (job non entièrement réussi).
    let src = env.d.path().join("u");
    std::fs::create_dir_all(&src).unwrap();
    for i in 0..5 {
        std::fs::write(src.join(format!("x{i}")), "x").unwrap();
    }
    std::fs::create_dir_all(env.root.join("up")).unwrap();
    env.hooks.set_denied(&["/up/u/x2.part", "/up/u/x2"]);
    let (ids, s, _) = run(&q, vec![up(&src, "/up")]).await;
    let j = s.job(ids[0]).unwrap();
    assert_eq!((j.state.clone(), j.failed), (JobState::Done, 1));
    assert!(!j.fully_succeeded(), "source gardée par « Déplacer »");
    assert_eq!(tree(&src).len(), 5, "source intacte");
    env.hooks.set_denied(&[]);

    // 4) Plafond : 1 100 refus → 1 000 listés, tous comptés.
    std::fs::create_dir_all(env.root.join("many")).unwrap();
    let denied: Vec<String> = (0..1100).map(|i| format!("/many/m{i:04}")).collect();
    for i in 0..1100 {
        std::fs::write(env.root.join("many").join(format!("m{i:04}")), "m").unwrap();
    }
    env.hooks.set_denied(&denied.iter().map(String::as_str).collect::<Vec<_>>());
    let (ids, s, _) = run(&q, vec![down("/many", l)]).await;
    let j = s.job(ids[0]).unwrap();
    assert_eq!(j.failed, 1100);
    assert_eq!(j.failures.len(), sshclient_core::limits::MAX_JOB_FAILURES);
    env.hooks.set_denied(&[]);

    // 5) Annulation d'un job avec des échecs : tout s'arrête (Annulé).
    std::fs::create_dir_all(env.root.join("big")).unwrap();
    for i in 0..20 {
        write_rand(&env.root.join("big").join(format!("b{i:02}")), 2 * MB, i);
    }
    env.hooks.set_denied(&["/big/b00", "/big/b01"]);
    // Réseau figé dès le démarrage (le job ne peut pas finir seul), puis annulation.
    let id = q.push(down("/big", &env.d.path().join("annul"))).unwrap();
    env.relay.as_ref().unwrap().freeze();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!q.snapshot().job(id).unwrap().state.is_finished());
    q.cancel(id);
    let s = wait_done(&q, &[id]).await;
    assert_eq!(s.job(id).unwrap().state, JobState::Cancelled);
    let annul = env.d.path().join("annul").join("big");
    assert!(!annul.exists() || tree(&annul).len() < 20);

    // 6) Coupure réseau pendant un job de dossier : arrêt (Erreur), ancien comportement.
    let id = q.push(down("/big", &env.d.path().join("coupure"))).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    env.relay.as_ref().unwrap().cut();
    let s = wait_done(&q, &[id]).await;
    assert!(matches!(&s.job(id).unwrap().state, JobState::Failed(_)), "{:?}", s.job(id).unwrap().state);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn queue_parallelism_1_and_4_retry_and_limit() {
    let env = setup("sftp-queue", false, Hooks::default()).await;
    let q = TransferQueue::new(env.sftp().await, None, TransferOptions::default());
    let src = env.d.path().join("src");
    std::fs::create_dir(&src).unwrap();
    for i in 0..8 {
        write_rand(&src.join(format!("f{i}.bin")), 2 * MB + i, 100 + i as u64);
    }
    let items = |dir: &str| (0..8).map(|i| up(&src.join(format!("f{i}.bin")), dir)).collect::<Vec<_>>();
    for (par, dir) in [(1u8, "p1"), (4, "p4")] {
        std::fs::create_dir(env.root.join(dir)).unwrap();
        q.set_parallelism(par).unwrap();
        let t0 = Instant::now();
        let ids = q.push_all(items(&format!("/{dir}"))).unwrap();
        let s = q.snapshot();
        assert_eq!(s.running, usize::from(par), "parallélisme {par}");
        assert_eq!(s.queued, 8 - usize::from(par));
        let mut rx = q.subscribe();
        let mut max_running = 0;
        loop {
            let s = rx.borrow_and_update().clone();
            max_running = max_running.max(s.running);
            if ids.iter().all(|id| s.job(*id).is_some_and(|j| j.state.is_finished())) {
                break;
            }
            rx.changed().await.unwrap();
        }
        assert!(max_running <= usize::from(par));
        println!("8 × 2 Mo, parallélisme {par} : {:?}", t0.elapsed());
        for i in 0..8 {
            let n = format!("f{i}.bin");
            assert_eq!(sha(&env.root.join(dir).join(&n)), sha(&src.join(&n)));
        }
    }

    // Échec puis reprise après correction.
    let id = q.push(down("/absent.bin", &env.local)).unwrap();
    let s = wait_done(&q, &[id]).await;
    assert!(matches!(&s.job(id).unwrap().state, JobState::Failed(m) if m.contains("introuvable")));
    std::fs::write(env.root.join("absent.bin"), "présent").unwrap();
    assert_eq!(q.retry_failed(), 1);
    let s = loop {
        let s = q.snapshot();
        if s.job(id).is_some_and(|j| j.state.is_finished()) {
            break s;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(s.job(id).unwrap().state, JobState::Done);

    // Limite de la file : refus clair au-delà de 10 000 éléments.
    q.clear_finished();
    let missing = env.d.path().join("absent");
    let many: Vec<_> = (0..sshclient_core::limits::MAX_TRANSFER_QUEUE).map(|_| up(&missing, "/")).collect();
    let ids = q.push_all(many).unwrap();
    let e = q.push(up(&missing, "/")).unwrap_err();
    assert_eq!(e, QueueError::Full(10_000));
    assert!(e.to_string().contains("pleine"));
    q.cancel_all();
    let s = wait_done(&q, &ids).await;
    assert_eq!(s.jobs.len(), 10_000);
    assert_eq!(q.clear_finished(), 10_000);
    q.push(up(&missing, "/")).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn silent_server_times_out() {
    let env = setup("sftp-silent", false, Hooks::default()).await;
    let sftp = env
        .conn
        .open_sftp_with(SftpOptions { request_timeout: Duration::from_secs(2), ..Default::default() })
        .await
        .unwrap();
    std::fs::write(env.root.join("f.bin"), vec![1u8; 1024]).unwrap();
    let q = TransferQueue::new(sftp.clone(), None, TransferOptions::default());
    env.hooks.set_silent(true);
    let t0 = Instant::now();
    let r = list_remote(&sftp, "/", |_| {}, &CancellationToken::new()).await;
    assert_eq!(r, Err(SftpError::Timeout(2)));
    assert!(t0.elapsed() < Duration::from_secs(10));
    let t0 = Instant::now();
    let (ids, s, _) = run(&q, vec![down("/f.bin", &env.local)]).await;
    match &s.job(ids[0]).unwrap().state {
        JobState::Failed(m) => assert!(m.contains("aucune réponse"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert!(t0.elapsed() < Duration::from_secs(10), "{:?}", t0.elapsed());
    assert!(tree(&env.local).is_empty());
}

/// Fuzzing borné des réponses du serveur SFTP : octets inversés, insérés,
/// longueurs hostiles, troncature, bruit. Jamais de panique, jamais de
/// blocage au-delà du délai, connexion SSH toujours utilisable ensuite.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fuzzed_sftp_replies_never_panic_or_hang() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static PANICS: AtomicUsize = AtomicUsize::new(0);
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        PANICS.fetch_add(1, Ordering::SeqCst);
        prev(i);
    }));

    let env = setup("sftp-fuzz", true, Hooks::default()).await;
    std::fs::create_dir_all(env.root.join("d")).unwrap();
    for i in 0..30 {
        std::fs::write(env.root.join(format!("d/f{i}.txt")), b"contenu").unwrap();
    }
    write_rand(&env.root.join("d/gros.bin"), 300 * 1024, 9);
    let opts = SftpOptions { request_timeout: Duration::from_secs(1), ..Default::default() };
    let failures = AtomicUsize::new(0);
    let t_all = Instant::now();
    for seed in 1..=40u64 {
        env.hooks.set_fuzz(Some(seed));
        let local = env.local.join(format!("s{seed}"));
        std::fs::create_dir_all(&local).unwrap();
        let r = tokio::time::timeout(Duration::from_secs(10), async {
            let Ok(sftp) = env.conn.open_sftp_with(opts).await else {
                failures.fetch_add(1, Ordering::SeqCst);
                return;
            };
            if list_remote(&sftp, "/d", |_| {}, &CancellationToken::new()).await.is_err() {
                failures.fetch_add(1, Ordering::SeqCst);
            }
            let _ = realpath(&sftp, ".").await;
            let _ = remote_stat(&sftp, "/d/gros.bin").await;
            let q = TransferQueue::new(sftp.clone(), None, TransferOptions::default());
            let _ = run(&q, vec![down("/d/gros.bin", &local)]).await;
            sftp.close();
        })
        .await;
        assert!(r.is_ok(), "graine {seed} : blocage au-delà de 10 s");
    }
    assert_eq!(PANICS.load(Ordering::SeqCst), 0, "panique pendant le fuzzing");
    // Le fuzzing agit réellement : la plupart des graines provoquent une erreur propre.
    let f = failures.load(Ordering::SeqCst);
    assert!(f >= 20, "seulement {f} échecs sur 40 graines");
    assert!(t_all.elapsed() < Duration::from_secs(300));
    // La connexion SSH reste utilisable : nouvelle session SFTP intacte.
    env.hooks.set_fuzz(None);
    let sftp = env.sftp().await;
    let mut n = 0usize;
    let s = list_remote(&sftp, "/d", |b| n += b.len(), &CancellationToken::new()).await.unwrap();
    assert_eq!(s.entries, 31);
    assert_eq!(n, 31);
}

/// V7 (audit, Faibles) : (1) fichier téléchargé marqué « provenance Internet »
/// (`Zone.Identifier`, `ZoneId=3`) ; (2) un serveur qui envoie plus que la taille
/// annoncée + la marge voit le téléchargement arrêté (avant V7 : lu jusqu'à la
/// fin, disque rempli possible) ; (3) nom bidi masqué à l'affichage.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[cfg(windows)] // 7.1.2 : test Windows (flux NTFS Zone.Identifier)
async fn v7_download_marked_internet_zone_and_overrun_stopped() {
    let env = setup("sftp-v7", false, Hooks::default()).await;
    let q = TransferQueue::new(env.sftp().await, None, TransferOptions::default());
    write_rand(&env.root.join("outil.exe"), 4096, 11);
    let (ids, s, _) = run(&q, vec![down("/outil.exe", &env.local)]).await;
    assert!(matches!(s.job(ids[0]).unwrap().state, JobState::Done), "{:?}", s.job(ids[0]).unwrap().state);
    let mut ads = env.local.join("outil.exe").into_os_string();
    ads.push(":Zone.Identifier");
    let zone = std::fs::read(PathBuf::from(ads)).expect("flux Zone.Identifier présent");
    assert_eq!(zone, sshclient_core::sftp::transfer::ZONE_IDENTIFIER);

    // Taille annoncée 1 Kio, 2 Mio envoyés, marge réglée à 64 Kio : arrêt.
    write_rand(&env.root.join("gros.bin"), 2 * MB, 12);
    env.hooks.set_lie_size(Some(1024));
    let sftp = env
        .conn
        .open_sftp_with(SftpOptions { max_download_overrun: 64 * 1024, ..Default::default() })
        .await
        .unwrap();
    let q2 = TransferQueue::new(sftp, None, TransferOptions::default());
    let (ids, s, _) = run(&q2, vec![down("/gros.bin", &env.local)]).await;
    match &s.job(ids[0]).unwrap().state {
        JobState::Failed(m) => assert!(m.contains("plus gros que la taille annoncée"), "{m}"),
        other => panic!("attendu un échec, obtenu {other:?}"),
    }
    assert!(!env.local.join("gros.bin").exists());
    let part = env.local.join("gros.bin.part");
    assert!(std::fs::metadata(&part).map_or(0, |m| m.len()) <= 1024 + 64 * 1024 + 64 * 1024);
    env.hooks.set_lie_size(None);

    assert!(!sshclient_core::sftp::names::display_name("\u{202E}gpj.exe").contains('\u{202E}'));
}

/// 7.1.0 (révélé par la CI ARM64 sur `v3_skip_in_folder_part_junction_and_case_collision`) :
/// la destination apparaît PENDANT le téléchargement (autre travail sur le même nom,
/// ex. `A.bin`/`a.bin` sur NTFS). Avant : échec « existe déjà » mais copie complète
/// laissée en `.part` dans le dossier. Maintenant : `.part` créé par ce travail supprimé,
/// fichier de l'autre travail intact. (Une reprise choisie par l'utilisateur vaut
/// écrasement, comportement inchangé : non concernée.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn v71_final_appears_during_download_leaves_no_part() {
    let env = setup("sftp-v71", false, Hooks::default()).await;
    let l = &env.local;

    // 1) `.part` créé par ce travail : supprimé.
    std::fs::write(env.root.join("x.bin"), vec![0x78u8; MB]).unwrap();
    env.hooks.set_write_on_open("/x.bin", l.join("x.bin"), b"autre travail".to_vec());
    let q = TransferQueue::new(env.sftp().await, None, TransferOptions::default());
    let (ids, s, _) = run(&q, vec![down("/x.bin", l)]).await;
    match &s.job(ids[0]).unwrap().state {
        JobState::Failed(m) => assert!(m.contains("existe déjà") || m.contains("already exists"), "{m}"),
        other => panic!("attendu un échec « existe déjà », obtenu {other:?}"),
    }
    assert_eq!(
        std::fs::read(l.join("x.bin")).unwrap(),
        b"autre travail",
        "fichier de l'autre travail intact"
    );
    assert!(!l.join("x.bin.part").exists(), "aucun .part résiduel");
}

/// 7.1.1 (audit R1-1, choix de l'utilisateur) : « Reprendre » un `.part` alors que la
/// destination est ABSENTE au moment de la réponse, puis destination apparue pendant la
/// reprise : échec, destination de l'autre travail intacte, `.part` repris conservé.
/// Avant : `overwrite: true` → destination remplacée sans nouvelle question (cas retiré
/// le 2026-12-08 en `8790d36`, remis ici).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn v711_resume_never_overwrites_destination_appeared_meanwhile() {
    let env = setup("sftp-v711", false, Hooks::default()).await;
    let l = &env.local;
    std::fs::write(env.root.join("y.bin"), vec![0x79u8; MB]).unwrap();
    std::fs::write(l.join("y.bin.part"), vec![0x79u8; MB / 2]).unwrap();
    env.hooks.set_write_on_open("/y.bin", l.join("y.bin"), b"autre travail".to_vec());
    let (tx, _) = responder(vec![choice(ConflictAction::Resume, false)]);
    let q = TransferQueue::new(env.sftp().await, Some(tx), TransferOptions::default());
    let (ids, s, _) = run(&q, vec![down("/y.bin", l)]).await;
    assert!(
        matches!(s.job(ids[0]).unwrap().state, JobState::Failed(_)),
        "{:?}",
        s.job(ids[0]).unwrap().state
    );
    assert_eq!(std::fs::read(l.join("y.bin")).unwrap(), b"autre travail", "jamais écrasée");
    assert!(l.join("y.bin.part").exists(), "le .part repris est conservé");
}

/// 7.1.2 E : reprise d'un téléchargement sous Unix : le `.part` est remplacé par un
/// lien symbolique APRÈS la vérification `lstat` (à l'ouverture distante). Avant :
/// le lien était suivi (la cible, un fichier ordinaire, passait le contrôle) et la
/// cible était écrasée. Maintenant : `O_NOFOLLOW`, travail en échec, cible intacte.
/// Le fichier reçu garde les droits habituels (seuls les fichiers de l'application sont privés).
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn v712_unix_resume_part_symlink_never_followed() {
    use std::os::unix::fs::PermissionsExt;
    let env = setup("sftp-v712-nofollow", false, Hooks::default()).await;
    let l = &env.local;
    write_rand(&env.root.join("p.bin"), 64 * 1024, 21);
    let victim = env.d.path().join("victime.txt");
    std::fs::write(&victim, b"ne pas toucher").unwrap();
    let part = l.join("p.bin.part");
    std::fs::write(&part, vec![0u8; 1024]).unwrap();
    env.hooks.set_symlink_on_open("/p.bin", part.clone(), victim.clone());
    let (tx, _) = responder(vec![choice(ConflictAction::Resume, false)]);
    let q = TransferQueue::new(env.sftp().await, Some(tx), TransferOptions::default());
    let (ids, s, _) = run(&q, vec![down("/p.bin", l)]).await;
    assert!(
        matches!(s.job(ids[0]).unwrap().state, JobState::Failed(_)),
        "{:?}",
        s.job(ids[0]).unwrap().state
    );
    assert_eq!(std::fs::read(&victim).unwrap(), b"ne pas toucher", "cible du lien intacte");
    assert!(!l.join("p.bin").exists());
    assert!(std::fs::symlink_metadata(&part).unwrap().file_type().is_symlink());
    std::fs::remove_file(&part).unwrap();

    // Sans lien : téléchargement normal, droits habituels (ceux d'un fichier créé
    // normalement par le processus, quel que soit l'umask).
    let q = TransferQueue::new(env.sftp().await, None, TransferOptions::default());
    let (ids, s, _) = run(&q, vec![down("/p.bin", l)]).await;
    assert_eq!(s.job(ids[0]).unwrap().state, JobState::Done);
    let reference = env.d.path().join("reference.txt");
    std::fs::write(&reference, b"r").unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&l.join("p.bin")), mode(&reference), "fichier reçu : droits habituels");
}
