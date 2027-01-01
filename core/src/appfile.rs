//! Fichiers de l'application : écriture atomique et lecture tolérante.
//!
//! - Écriture : fichier temporaire dans le même dossier, `sync`, puis
//!   remplacement atomique (`FileReplacer`, `ReplaceFileW` sous Windows).
//! - Lecture : un fichier illisible ou corrompu est renommé
//!   `<nom>.corrupt-<date>` (jamais écrasé ni perdu) et l'appelant repart des
//!   valeurs par défaut en le signalant.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use serde::de::DeserializeOwned;

use crate::display::tr;
use crate::ports::FileReplacer;
use crate::tr_fmt;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// 7.1.5 (audit S-4) : fichiers présents mais illisibles au dernier chargement (verrou d'un
/// antivirus, droits). `write_atomic` refuse de les remplacer par des valeurs par défaut.
/// Seul un chargement qui REMPLACE la mémoire change cette liste (`peek_json` : jamais).
/// Quelques chemins au plus : ceux des fichiers de l'application.
static UNREADABLE: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn set_unreadable(path: &Path, unreadable: bool) {
    let mut set = UNREADABLE.lock().unwrap_or_else(PoisonError::into_inner);
    if unreadable {
        set.insert(path.to_path_buf());
    } else {
        set.remove(path);
    }
}

/// Illisible au chargement ET toujours là (un fichier supprimé depuis peut être recréé).
fn is_protected(path: &Path) -> bool {
    UNREADABLE.lock().unwrap_or_else(PoisonError::into_inner).contains(path)
        && fs::symlink_metadata(path).is_ok()
}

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

/// 7.1.2 : droits Unix des fichiers de l'application et des clés privées générées
/// (lecture et écriture du seul propriétaire), posés à l'OUVERTURE, jamais par un
/// `chmod` après coup. Sous Windows : sans effet (DACL héritée, comportement inchangé).
pub const PRIVATE_MODE: u32 = 0o600;

/// 7.1.2 : création exclusive (`create_new`) d'un fichier privé : `PRIVATE_MODE`
/// sous Unix dès la création ; sous Windows, comme avant.
pub fn create_new_private(path: &Path) -> io::Result<fs::File> {
    open_new_with_mode(path, PRIVATE_MODE)
}

/// 7.1.2 : écrit un NOUVEAU fichier privé (jamais d'écrasement) : rédacteur des clés
/// privées générées sous Unix (`keygen::write_pair`) ; supprimé en cas d'échec.
pub fn write_new_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = create_new_private(path)?;
    let res = f.write_all(bytes).and_then(|()| f.sync_all());
    if res.is_err() {
        drop(f);
        let _ = fs::remove_file(path);
    }
    res
}

fn open_new_with_mode(path: &Path, mode: u32) -> io::Result<fs::File> {
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, mode);
    #[cfg(not(unix))]
    let _ = mode;
    o.open(path)
}

/// 7.1.2 : droits du temporaire d'un remplacement : `PRIVATE_MODE`, restreints à
/// ceux de la cible existante (sous Unix, un remplacement n'élargit jamais les droits).
fn replacement_mode(target: &Path) -> u32 {
    #[cfg(unix)]
    if let Ok(m) = fs::metadata(target) {
        return std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & PRIVATE_MODE;
    }
    #[cfg(not(unix))]
    let _ = target;
    PRIVATE_MODE
}

/// Écrit `bytes` dans `target` de façon atomique. Crée le dossier si besoin.
/// En cas d'échec, la cible d'origine est intacte et le temporaire supprimé.
/// 7.1.2 : sous Unix, le temporaire (donc le résultat) est créé en `PRIVATE_MODE`,
/// jamais plus large que la cible remplacée.
/// 7.1.5 : refuse un fichier de l'application illisible à son dernier chargement.
pub fn write_atomic(target: &Path, bytes: &[u8], replacer: &dyn FileReplacer) -> io::Result<()> {
    if is_protected(target) {
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        return Err(io::Error::other(tr_fmt!(
            "{name} était illisible au démarrage : non réécrit, relancez Sentier",
            "{name} was unreadable at startup: not rewritten, restart Sentier"
        )));
    }
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = temp_path_for(target)?;
    let result = (|| {
        let mut f = open_new_with_mode(&tmp, replacement_mode(target))?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if target.exists() {
            replacer.replace(&tmp, target)
        } else {
            fs::rename(&tmp, target)
        }
    })();
    match &result {
        // Fichier supprimé puis recréé d'ici : le contenu est celui de la mémoire.
        Ok(()) => set_unreadable(target, false),
        Err(_) => {
            let _ = fs::remove_file(&tmp);
        }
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
    let r = read_json(path, max);
    set_unreadable(path, r.unreadable);
    (r.loaded, r.bytes)
}

/// 7.1.5 (relecture R1-A) : relecture à côté de la mémoire (export, aperçu et fusion d'un
/// import) : ne change rien à la protection de `write_atomic`. Illisible : erreur, jamais
/// des valeurs par défaut prises pour le contenu.
pub fn peek_json<T: DeserializeOwned + Default>(path: &Path, max: u64) -> Result<Loaded<T>, String> {
    let r = read_json(path, max);
    if r.unreadable {
        return Err(r.loaded.warning.unwrap_or_default());
    }
    Ok(r.loaded)
}

struct JsonRead<T> {
    loaded: Loaded<T>,
    bytes: Option<Vec<u8>>,
    /// Présent, et laissé en place sans avoir pu être lu.
    unreadable: bool,
}

fn read_json<T: DeserializeOwned + Default>(path: &Path, max: u64) -> JsonRead<T> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or(tr("fichier", "file")).to_owned();
    let bytes = match read_bounded(path, max) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let loaded = Loaded { value: T::default(), warning: None };
            return JsonRead { loaded, bytes: None, unreadable: false };
        }
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            return corrupt(path, &name, &e.to_string());
        }
        Err(e) => {
            // Illisible (droits, verrou) : on ne touche pas au fichier, ni maintenant ni
            // au prochain enregistrement.
            let warning = Some(tr_fmt!(
                "{name} illisible ({e}) : valeurs par défaut utilisées.",
                "{name} unreadable ({e}): default values used."
            ));
            let loaded = Loaded { value: T::default(), warning };
            return JsonRead { loaded, bytes: None, unreadable: true };
        }
    };
    match serde_json::from_slice::<T>(&bytes) {
        Ok(v) => {
            JsonRead { loaded: Loaded { value: v, warning: None }, bytes: Some(bytes), unreadable: false }
        }
        Err(e) => {
            let (line, col) = (e.line(), e.column());
            let reason = tr_fmt!(
                "JSON invalide (ligne {line}, colonne {col})",
                "invalid JSON (line {line}, column {col})"
            );
            corrupt(path, &name, &reason)
        }
    }
}

fn corrupt<T: Default>(path: &Path, name: &str, reason: &str) -> JsonRead<T> {
    let moved = quarantine(path);
    let warning = match &moved {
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
    let loaded = Loaded { value: T::default(), warning: Some(warning) };
    JsonRead { loaded, bytes: None, unreadable: moved.is_err() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RenameReplacer;
    use crate::testutil::TempDir;

    /// 7.1.5 (audit S-4) : refus levé dès que le fichier est relu, ou supprimé.
    #[test]
    fn v715_protection_ends_with_a_good_read_or_a_deletion() {
        let d = TempDir::new("appfile-v715");
        let p = d.path().join("s.json");
        let load = || load_json_tolerant::<S>(&p, 1024);
        assert!(crate::testutil::unreadable_while(&p, b"{\"a\":7}", load).unwrap().warning.is_some());
        assert!(write_atomic(&p, b"{}", &RenameReplacer).is_err());
        assert_eq!(load().value, S { a: 7 });
        write_atomic(&p, b"{\"a\":8}", &RenameReplacer).unwrap();
        fs::remove_file(&p).unwrap();
        assert!(crate::testutil::unreadable_while(&p, b"{}", load).unwrap().warning.is_some());
        fs::remove_file(&p).unwrap();
        write_atomic(&p, b"{\"a\":9}", &RenameReplacer).unwrap();
        write_atomic(&p, b"{\"a\":10}", &RenameReplacer).unwrap();
    }

    /// 7.1.5 (relecture R1-A) : un export ou un aperçu d'import relit le fichier sans lever
    /// la protection (les valeurs par défaut de la mémoire l'écrasaient ensuite), ni la
    /// poser si c'est cette relecture-là qui échoue.
    #[test]
    fn v715_peek_never_changes_the_protection() {
        let d = TempDir::new("appfile-peek");
        let p = d.path().join("s.json");
        let load = || load_json_tolerant::<S>(&p, 1024);
        crate::testutil::unreadable_while(&p, b"{\"a\":7}", load).unwrap();
        assert_eq!(peek_json::<S>(&p, 1024).unwrap().value, S { a: 7 });
        assert!(write_atomic(&p, b"{}", &RenameReplacer).is_err());
        assert_eq!(fs::read(&p).unwrap(), b"{\"a\":7}");
        // L'inverse : mémoire bonne, relecture en échec.
        let q = d.path().join("t.json");
        fs::write(&q, b"{\"a\":1}").unwrap();
        assert!(load_json_tolerant::<S>(&q, 1024).warning.is_none());
        fs::remove_file(&q).unwrap();
        let peek = || peek_json::<S>(&q, 1024);
        assert!(crate::testutil::unreadable_while(&q, b"{\"a\":1}", peek).unwrap().is_err());
        write_atomic(&q, b"{\"a\":2}", &RenameReplacer).unwrap();
    }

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

    /// 7.1.2 E : sous Unix, fichiers de l'application en 0600 dès la création ; un
    /// remplacement atomique n'élargit jamais les droits de la cible (avant : droits
    /// par défaut du processus, 0644 avec un umask 022).
    #[cfg(unix)]
    #[test]
    fn v712_unix_private_modes_never_widened() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let d = TempDir::new("appfile-v712");
        let p = d.path().join("settings.json");
        write_atomic(&p, b"{}", &RenameReplacer).unwrap();
        assert_eq!(mode(&p), 0o600);
        // Cible plus large (0644) : remplacée en 0600.
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        write_atomic(&p, b"{\"a\":1}", &RenameReplacer).unwrap();
        assert_eq!(mode(&p), 0o600);
        // Cible plus stricte (0400) : jamais élargie.
        fs::set_permissions(&p, fs::Permissions::from_mode(0o400)).unwrap();
        write_atomic(&p, b"{\"a\":2}", &RenameReplacer).unwrap();
        assert_eq!(mode(&p), 0o400);
        assert_eq!(fs::read(&p).unwrap(), b"{\"a\":2}");
        // Création exclusive : 0600, jamais d'écrasement.
        let k = d.path().join("id_test");
        write_new_private(&k, b"cle").unwrap();
        assert_eq!(mode(&k), 0o600);
        assert!(write_new_private(&k, b"autre").is_err());
        assert_eq!(fs::read(&k).unwrap(), b"cle");
    }
}
