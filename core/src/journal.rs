//! Journal local `<data>\journal.log` : une ligne par événement
//! (`horodatage local | type | alias | résultat`).
//!
//! - JAMAIS de commande, passphrase, mot de passe ni contenu de terminal :
//!   l'API n'accepte que trois champs courts (type, alias, résultat) choisis
//!   par l'application.
//! - Caractères de contrôle et sauts de ligne neutralisés (anti-injection de
//!   journal), séparateur `|` neutralisé dans les champs, ligne ≤ 512 octets.
//! - Rotation à 1 Mio : `journal.log` → `journal.log.1` (une seule copie).
//! - Écriture par une tâche tokio alimentée par une file bornée : si elle est
//!   pleine, l'événement est perdu mais compté (ligne « événements perdus »
//!   écrite à la prochaine occasion). Aucun minuteur.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;

use crate::appfile;
use crate::limits::{JOURNAL_QUEUE, JOURNAL_VIEW_LINES, MAX_JOURNAL_BYTES, MAX_JOURNAL_LINE_BYTES};

/// Longueur maximale d'un champ (caractères) avant troncature de la ligne.
const MAX_FIELD_CHARS: usize = 160;

/// Neutralise un champ : contrôles (dont CR/LF/tab) → espace, `|` → `¦`,
/// espaces de bord retirés, longueur bornée.
pub fn clean_field(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| {
            if c.is_control() {
                ' '
            } else if c == '|' {
                '¦'
            } else {
                c
            }
        })
        .take(MAX_FIELD_CHARS)
        .collect();
    out = out.trim().to_owned();
    if out.is_empty() {
        out.push('-');
    }
    out
}

/// Tronque à `max` octets sur une frontière de caractère.
fn truncate_bytes(s: &mut String, max: usize) {
    if s.len() <= max {
        return;
    }
    let mut cut = max;
    while cut > 0 && !s.is_char_boundary(cut) {
        cut = cut.saturating_sub(1);
    }
    s.truncate(cut);
}

/// Formate une ligne (sans le saut de ligne final), ≤ `MAX_JOURNAL_LINE_BYTES - 1`.
pub fn format_line(timestamp: &str, kind: &str, alias: &str, result: &str) -> String {
    let mut line = format!(
        "{} | {} | {} | {}",
        clean_field(timestamp),
        clean_field(kind),
        clean_field(alias),
        clean_field(result)
    );
    truncate_bytes(&mut line, MAX_JOURNAL_LINE_BYTES.saturating_sub(1));
    line
}

fn now_local() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Ajoute `line` (+ `\n`) au fichier, avec rotation si la taille dépasserait la borne.
pub async fn append_with_rotation(path: &Path, line: &str) -> io::Result<()> {
    let len = match tokio::fs::metadata(path).await {
        Ok(m) => m.len(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
        Err(e) => return Err(e),
    };
    let add = u64::try_from(line.len()).unwrap_or(u64::MAX).saturating_add(1);
    if len > 0 && len.saturating_add(add) > MAX_JOURNAL_BYTES {
        let old = rotated_path(path);
        // Une seule copie : l'ancienne `.1` est remplacée.
        let _ = tokio::fs::remove_file(&old).await;
        tokio::fs::rename(path, &old).await?;
    }
    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    let mut o = tokio::fs::OpenOptions::new();
    o.create(true).append(true);
    // 7.1.2 : journal privé (0600 sous Unix dès la création ; un journal existant garde ses droits).
    #[cfg(unix)]
    o.mode(crate::appfile::PRIVATE_MODE);
    let mut f = o.open(path).await?;
    f.write_all(line.as_bytes()).await?;
    f.write_all(b"\n").await?;
    f.flush().await
}

pub fn rotated_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".1");
    PathBuf::from(s)
}

/// Poignée d'écriture (clonable, utilisable depuis n'importe quel thread).
#[derive(Clone)]
pub struct Journal {
    tx: Option<mpsc::Sender<String>>,
    dropped: Arc<AtomicU64>,
    written: Arc<AtomicU64>,
}

impl std::fmt::Debug for Journal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Journal").field("dropped", &self.dropped()).finish()
    }
}

impl Journal {
    /// Journal inactif (tests, ou fichier indisponible).
    pub fn disabled() -> Self {
        Self { tx: None, dropped: Arc::default(), written: Arc::default() }
    }

    /// Démarre la tâche d'écriture sur `rt`.
    pub fn start(path: PathBuf, rt: &tokio::runtime::Handle) -> Self {
        Self::start_with_capacity(path, rt, JOURNAL_QUEUE)
    }

    pub fn start_with_capacity(path: PathBuf, rt: &tokio::runtime::Handle, capacity: usize) -> Self {
        let (tx, mut rx) = mpsc::channel::<String>(capacity.max(1));
        let dropped: Arc<AtomicU64> = Arc::default();
        let written: Arc<AtomicU64> = Arc::default();
        let (d2, w2) = (Arc::clone(&dropped), Arc::clone(&written));
        rt.spawn(async move {
            let mut reported = 0u64;
            while let Some(line) = rx.recv().await {
                let lost = d2.load(Ordering::Relaxed);
                if lost > reported {
                    let note = format_line(
                        &now_local(),
                        "journal",
                        "-",
                        // 7.1.4 : accord exact (texte du journal, jamais traduit).
                        &format!(
                            "{} {} (file pleine)",
                            lost.saturating_sub(reported),
                            crate::display::fr_n(
                                lost.saturating_sub(reported),
                                "événement perdu",
                                "événements perdus"
                            )
                        ),
                    );
                    reported = lost;
                    let _ = append_with_rotation(&path, &note).await;
                }
                if append_with_rotation(&path, &line).await.is_ok() {
                    w2.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
        Self { tx: Some(tx), dropped, written }
    }

    /// Ajoute un événement (non bloquant). Ne jamais y passer de secret.
    pub fn log(&self, kind: &str, alias: &str, result: &str) {
        self.log_line(format_line(&now_local(), kind, alias, result));
    }

    fn log_line(&self, line: String) {
        let Some(tx) = &self.tx else { return };
        if tx.try_send(line).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Événements perdus (file pleine).
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Lignes écrites avec succès.
    pub fn written(&self) -> u64 {
        self.written.load(Ordering::Relaxed)
    }
}

/// Dernières lignes du journal (au plus `JOURNAL_VIEW_LINES`), lecture bornée.
/// Bloquant : à appeler hors du thread UI.
pub fn read_tail(path: &Path) -> io::Result<Vec<String>> {
    let bytes = match appfile::read_bounded(path, MAX_JOURNAL_BYTES.saturating_mul(2)) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(JOURNAL_VIEW_LINES);
    Ok(lines.get(start..).unwrap_or(&[]).iter().map(|l| clean_field(l)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use std::time::{Duration, Instant};

    #[test]
    fn neutralization_and_truncation() {
        let l = format_line("2026-01-01 00:00:00", "connexion", "web\nFAUX | 2026 | x", "ok\r\n\u{1b}[31m");
        assert!(!l.contains('\n') && !l.contains('\r') && !l.contains('\u{1b}'));
        assert_eq!(l.matches(" | ").count(), 3, "{l}");
        let big = "é".repeat(5000);
        let l = format_line(&big, &big, &big, &big);
        assert!(l.len() < MAX_JOURNAL_LINE_BYTES);
        assert!(std::str::from_utf8(l.as_bytes()).is_ok());
        assert_eq!(clean_field("  "), "-");
    }

    async fn wait_written(j: &Journal, n: u64) {
        let t0 = Instant::now();
        while j.written() < n && t0.elapsed() < Duration::from_secs(10) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rotation_keeps_one_copy() {
        let d = TempDir::new("journal-rot");
        let p = d.path().join("journal.log");
        let j = Journal::start(p.clone(), &tokio::runtime::Handle::current());
        // ~500 octets par ligne : rotation après ~2100 lignes ; on en écrit 5000.
        let alias = "a".repeat(150);
        let res = "r".repeat(150);
        let mut sent = 0u64;
        for _ in 0..5000 {
            while j.tx.as_ref().unwrap().capacity() == 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            j.log("connexion", &alias, &res);
            sent += 1;
        }
        wait_written(&j, sent).await;
        assert_eq!(j.dropped(), 0);
        let main = std::fs::metadata(&p).unwrap().len();
        let old = std::fs::metadata(rotated_path(&p)).unwrap().len();
        assert!(main <= MAX_JOURNAL_BYTES && old <= MAX_JOURNAL_BYTES, "{main} {old}");
        let names: Vec<_> = std::fs::read_dir(d.path()).unwrap().collect();
        assert_eq!(names.len(), 2, "journal.log + journal.log.1 seulement");
        let tail = read_tail(&p).unwrap();
        assert_eq!(tail.len(), JOURNAL_VIEW_LINES);
        assert!(tail.iter().all(|l| l.contains("connexion")));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn full_queue_counts_lost_events() {
        let d = TempDir::new("journal-full");
        let p = d.path().join("journal.log");
        let j = Journal::start_with_capacity(p.clone(), &tokio::runtime::Handle::current(), 1);
        // Rafale : la file d'une place déborde forcément.
        for i in 0..2000 {
            j.log("action", &format!("h{i}"), "0");
        }
        assert!(j.dropped() > 0);
        let lost = j.dropped();
        wait_written(&j, 2000 - lost).await;
        j.log("verrouillage", "-", "ok");
        wait_written(&j, 2001 - lost).await;
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(
            text.contains("événements perdus (file pleine)")
                || text.contains(" 1 événement perdu (file pleine)"),
            "{text}"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn no_secret_and_tail_bounds() {
        let d = TempDir::new("journal-secret");
        let p = d.path().join("journal.log");
        assert!(read_tail(&p).unwrap().is_empty());
        let j = Journal::start(p.clone(), &tokio::runtime::Handle::current());
        // L'application ne journalise que type, alias et résultat : les
        // secrets de test n'atteignent jamais l'API, on vérifie le fichier.
        let secrets = ["Mdp-De-Test-9z!", "passphrase-secrete-42"];
        j.log("connexion", "web", "ok");
        j.log("deverrouillage", "-", "échec");
        wait_written(&j, 2).await;
        let raw = std::fs::read(&p).unwrap();
        for s in secrets {
            assert!(!raw.windows(s.len()).any(|w| w == s.as_bytes()));
        }
        // Fichier énorme : lecture refusée proprement.
        std::fs::write(&p, vec![b'x'; 3 * 1024 * 1024]).unwrap();
        assert!(read_tail(&p).is_err());
        assert_eq!(Journal::disabled().dropped(), 0);
    }

    /// 7.1.2 E : sous Unix, journal créé en 0600 (aussi après rotation).
    #[cfg(unix)]
    #[tokio::test]
    async fn v712_unix_journal_private() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let d = TempDir::new("journal-v712");
        let p = d.path().join("journal.log");
        append_with_rotation(&p, "ligne").await.unwrap();
        assert_eq!(mode(&p), 0o600);
        std::fs::write(&p, vec![b'x'; usize::try_from(MAX_JOURNAL_BYTES).unwrap()]).unwrap();
        append_with_rotation(&p, "après rotation").await.unwrap();
        assert!(rotated_path(&p).exists());
        assert_eq!(mode(&p), 0o600);
    }
}
