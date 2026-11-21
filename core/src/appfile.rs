//! Fichiers de l'application : écriture atomique et lecture tolérante.
//!
//! - Écriture : fichier temporaire dans le même dossier, `sync`, puis
//!   remplacement atomique (`FileReplacer`, `ReplaceFileW` sous Windows).
//! - Lecture : un fichier illisible ou corrompu est renommé
//!   `<nom>.corrupt-<date>` (jamais écrasé ni perdu) et l'appelant repart des
//!   valeurs par défaut en le signalant.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::de::DeserializeOwned;

use crate::display::tr;
use crate::ports::FileReplacer;
use crate::tr_fmt;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Horodatage local `yyyyMMdd-HHmmss` pour les noms de sauvegarde.
pub fn timestamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// Chemin d'un fichier temporaire unique, caché, dans le dossier de `target`.
pub fn temp_path_for(target: &Path) -> io::Result<PathBuf> {
    let dir = target.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            tr("chemin sans dossier parent", "path without a parent folder"),
        )
    })?;
    let leaf = target.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, tr("nom de fichier invalide", "invalid file name"))
    })?;
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    Ok(dir.join(format!(".{leaf}.{}-{nanos:x}-{n}.tmp", std::process::id())))
}

/// Écrit `bytes` dans `target` de façon atomique. Crée le dossier si besoin.
/// En cas d'échec, la cible d'origine est intacte et le temporaire supprimé.
pub fn write_atomic(target: &Path, bytes: &[u8], replacer: &dyn FileReplacer) -> io::Result<()> {
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = temp_path_for(target)?;
    let result = (|| {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if target.exists() {
            replacer.replace(&tmp, target)
        } else {
            fs::rename(&tmp, target)
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Lit au plus `max` octets ; refuse un fichier plus gros (erreur explicite).
pub fn read_bounded(path: &Path, max: u64) -> io::Result<Vec<u8>> {
    let f = fs::File::open(path)?;
    let len = f.metadata()?.len();
    if len > max {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            tr_fmt!(
                "fichier trop volumineux ({len} octets, maximum {max})",
                "file too large ({len} bytes, maximum {max})"
            ),
        ));
    }
    let mut buf = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    // `take` protège contre un fichier qui grossit pendant la lecture.
    f.take(max.saturating_add(1)).read_to_end(&mut buf)?;
    if u64::try_from(buf.len()).unwrap_or(u64::MAX) > max {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            tr("fichier trop volumineux", "file too large"),
        ));
    }
    Ok(buf)
}

/// Résultat d'un chargement tolérant.
#[derive(Debug)]
pub struct Loaded<T> {
    pub value: T,
    /// Message à afficher à l'utilisateur (fichier corrompu mis de côté…).
    pub warning: Option<String>,
}

/// Renomme un fichier corrompu en `<nom>.corrupt-<date>[-n]`.
pub fn quarantine(path: &Path) -> io::Result<PathBuf> {
    let base = format!("{}.corrupt-{}", path.display(), timestamp());
    let mut candidate = PathBuf::from(&base);
    let mut n = 2u32;
    while candidate.exists() {
        candidate = PathBuf::from(format!("{base}-{n}"));
        n = n.saturating_add(1);
        if n > 1000 {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                tr("trop de fichiers corrompus", "too many corrupted files"),
            ));
        }
    }
    fs::rename(path, &candidate)?;
    Ok(candidate)
}

/// Charge un JSON ; absent → défaut ; corrompu → mis en quarantaine + défaut.
/// Ne panique jamais et ne renvoie jamais d'erreur bloquante.
pub fn load_json_tolerant<T: DeserializeOwned + Default>(path: &Path, max: u64) -> Loaded<T> {
    load_json_tolerant_raw(path, max).0
}

/// Comme `load_json_tolerant`, et renvoie aussi les octets LUS (une seule
/// lecture) quand le JSON a été analysé : sert à l'empreinte d'intégrité.
pub fn load_json_tolerant_raw<T: DeserializeOwned + Default>(
    path: &Path,
    max: u64,
) -> (Loaded<T>, Option<Vec<u8>>) {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or(tr("fichier", "file")).to_owned();
    let bytes = match read_bounded(path, max) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return (Loaded { value: T::default(), warning: None }, None);
        }
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            return (corrupt(path, &name, &e.to_string()), None);
        }
        Err(e) => {
            // Illisible (droits, verrou) : on ne touche pas au fichier.
            let warning = Some(tr_fmt!(
                "{name} illisible ({e}) : valeurs par défaut utilisées.",
                "{name} unreadable ({e}): default values used."
            ));
            return (Loaded { value: T::default(), warning }, None);
        }
    };
    match serde_json::from_slice::<T>(&bytes) {
        Ok(v) => (Loaded { value: v, warning: None }, Some(bytes)),
        Err(e) => {
            let (line, col) = (e.line(), e.column());
            let reason =
                tr_fmt!("JSON invalide ligne {line} colonne {col}", "invalid JSON line {line} column {col}");
            (corrupt(path, &name, &reason), None)
        }
    }
}

fn corrupt<T: Default>(path: &Path, name: &str, reason: &str) -> Loaded<T> {
    let warning = match quarantine(path) {
        Ok(p) => tr_fmt!(
            "{name} corrompu ({reason}) : mis de côté sous « {} », valeurs par défaut utilisées.",
            "{name} corrupted ({reason}): set aside as “{}”, default values used.",
            p.file_name().and_then(|n| n.to_str()).unwrap_or("?")
        ),
        Err(e) => tr_fmt!(
            "{name} corrompu ({reason}) et impossible à renommer ({e}) : valeurs par défaut utilisées.",
            "{name} corrupted ({reason}) and could not be renamed ({e}): default values used."
        ),
    };
    Loaded { value: T::default(), warning: Some(warning) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RenameReplacer;
    use crate::testutil::TempDir;

    #[derive(serde::Deserialize, Default, Debug, PartialEq)]
    struct S {
        a: u32,
    }

    #[test]
    fn atomic_write_creates_and_replaces() {
        let d = TempDir::new("appfile");
        let p = d.path().join("sous dossier é").join("f.json");
        write_atomic(&p, b"{\"a\":1}", &RenameReplacer).unwrap();
        write_atomic(&p, b"{\"a\":2}", &RenameReplacer).unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"{\"a\":2}");
        // Aucun temporaire résiduel.
        let n = fs::read_dir(p.parent().unwrap()).unwrap().count();
        assert_eq!(n, 1);
    }

    #[test]
    fn corrupt_file_is_quarantined() {
        let d = TempDir::new("appfile2");
        let p = d.path().join("settings.json");
        fs::write(&p, b"{\"a\": 1,,,").unwrap();
        let l: Loaded<S> = load_json_tolerant(&p, 1024);
        assert_eq!(l.value, S::default());
        assert!(l.warning.unwrap().contains("corrompu"));
        assert!(!p.exists());
        let names: Vec<String> = fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().any(|n| n.starts_with("settings.json.corrupt-")));
    }

    #[test]
    fn oversize_and_invalid_utf8_quarantined() {
        let d = TempDir::new("appfile3");
        let p = d.path().join("s.json");
        fs::write(&p, vec![b' '; 2000]).unwrap();
        let l: Loaded<S> = load_json_tolerant(&p, 1000);
        assert!(l.warning.is_some());
        fs::write(&p, [0xff, 0xfe, 0x00]).unwrap();
        let l: Loaded<S> = load_json_tolerant(&p, 1000);
        assert!(l.warning.is_some());
        // Absent : défaut silencieux.
        let l: Loaded<S> = load_json_tolerant(&d.path().join("absent.json"), 1000);
        assert!(l.warning.is_none());
    }
}
