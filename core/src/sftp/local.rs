//! Opérations locales (std::fs, bloquantes : à appeler hors du thread
//! asynchrone). Les liens symboliques et jonctions ne sont jamais suivis.

use std::fs::{self, Metadata};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use tokio_util::sync::CancellationToken;

use super::{Count, Entry, EntryKind, SftpError};
use crate::limits::{MAX_DIR_ENTRIES, MAX_RECURSION_DEPTH};
use crate::tr_fmt;

fn entry_of(name: String, path: &Path, md: &Metadata) -> Entry {
    let ft = md.file_type();
    let kind = if ft.is_symlink() {
        // Jonctions comprises (reparse points « name surrogate »). La cible
        // n'est consultée que pour l'affichage, jamais parcourue.
        EntryKind::Symlink { target_dir: fs::metadata(path).ok().map(|m| m.is_dir()) }
    } else if ft.is_dir() {
        EntryKind::Dir
    } else if ft.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    };
    #[cfg(windows)]
    let hidden_attr = {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_HIDDEN
        md.file_attributes() & 0x2 != 0
    };
    #[cfg(not(windows))]
    let hidden_attr = false;
    Entry {
        hidden: hidden_attr || name.starts_with('.'),
        name,
        kind,
        size: if kind == EntryKind::File { md.len() } else { 0 },
        mtime: md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()),
        permissions: None,
        // Noms locaux : Windows (UTF-16) ; un nom non représentable est déjà
        // converti par `to_string_lossy` à la lecture du dossier.
        non_utf8: false,
    }
}

fn io(path: &Path) -> impl Fn(std::io::Error) -> SftpError + '_ {
    move |e| SftpError::local(path, &e)
}

/// Liste un dossier local (noms non Unicode ignorés).
pub fn list_local(path: &Path) -> Result<Vec<Entry>, SftpError> {
    list_counted(path).map(|(v, _)| v)
}

/// Liste + nombre de noms ignorés (non représentables en UTF-8).
fn list_counted(path: &Path) -> Result<(Vec<Entry>, usize), SftpError> {
    let mut out = Vec::new();
    let mut rejected = 0usize;
    for de in fs::read_dir(path).map_err(io(path))? {
        let de = de.map_err(io(path))?;
        let p = de.path();
        let Some(name) = de.file_name().to_str().map(str::to_owned) else {
            rejected = rejected.saturating_add(1);
            continue;
        };
        // `symlink_metadata` : ne suit pas les liens.
        let md = fs::symlink_metadata(&p).map_err(io(&p))?;
        out.push(entry_of(name, &p, &md));
        if out.len() > MAX_DIR_ENTRIES {
            return Err(SftpError::Limit(tr_fmt!(
                "plus de {MAX_DIR_ENTRIES} entrées dans {}",
                "more than {MAX_DIR_ENTRIES} entries in {}",
                path.display()
            )));
        }
    }
    Ok((out, rejected))
}

/// Attributs d'un chemin local sans suivre de lien ; `None` s'il n'existe pas.
pub(crate) fn local_lstat(path: &Path) -> Result<Option<Entry>, SftpError> {
    match fs::symlink_metadata(path) {
        Ok(md) => {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            Ok(Some(entry_of(name, path, &md)))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(SftpError::local(path, &e)),
    }
}

pub fn local_mkdir(path: &Path) -> Result<(), SftpError> {
    fs::create_dir(path).map_err(io(path))
}

/// Renomme sans jamais écraser une destination existante.
pub fn local_rename(from: &Path, to: &Path) -> Result<(), SftpError> {
    if local_lstat(to)?.is_some() {
        return Err(SftpError::AlreadyExists(to.display().to_string()));
    }
    fs::rename(from, to).map_err(io(from))
}

#[derive(Debug, Clone)]
pub(crate) struct LocalItem {
    pub path: PathBuf,
    pub rel: Vec<String>,
    pub entry: Entry,
}

/// Parcours récursif (un dossier toujours avant son contenu), sans suivre
/// les liens ni les jonctions.
pub(crate) fn walk_local(
    root: &Path,
    cancel: &CancellationToken,
    warnings: &mut Vec<String>,
) -> Result<Vec<LocalItem>, SftpError> {
    let mut out: Vec<LocalItem> = Vec::new();
    let mut stack: Vec<(PathBuf, Vec<String>)> = vec![(root.to_path_buf(), Vec::new())];
    while let Some((dir, rel)) = stack.pop() {
        if cancel.is_cancelled() {
            return Err(SftpError::Cancelled);
        }
        if rel.len() >= MAX_RECURSION_DEPTH {
            return Err(SftpError::Limit(tr_fmt!(
                "profondeur maximale ({MAX_RECURSION_DEPTH}) dépassée sous {}",
                "maximum depth ({MAX_RECURSION_DEPTH}) exceeded under {}",
                root.display()
            )));
        }
        let (entries, rejected) = list_counted(&dir)?;
        if rejected > 0 {
            let quoi = crate::display::plural(
                crate::display::Lang::Fr,
                u64::try_from(rejected).unwrap_or(u64::MAX),
                "nom non Unicode ignoré",
                "noms non Unicode ignorés",
            );
            warnings.push(tr_fmt!(
                "{} : {rejected} {quoi}",
                "{}: non-Unicode names ignored: {rejected}",
                dir.display()
            ));
        }
        if out.len().saturating_add(entries.len()) > MAX_DIR_ENTRIES {
            return Err(SftpError::Limit(tr_fmt!(
                "plus de {MAX_DIR_ENTRIES} entrées",
                "more than {MAX_DIR_ENTRIES} entries"
            )));
        }
        let mut subdirs = Vec::new();
        for e in entries {
            let path = dir.join(&e.name);
            let mut r = rel.clone();
            r.push(e.name.clone());
            if e.is_dir() {
                subdirs.push((path.clone(), r.clone()));
            }
            out.push(LocalItem { path, rel: r, entry: e });
        }
        stack.extend(subdirs.into_iter().rev());
    }
    Ok(out)
}

/// Refuse les chemins dangereux pour une suppression : vide, relatif,
/// racine de lecteur, `..`.
fn check_deletable(path: &Path) -> Result<(), SftpError> {
    let bad = path.as_os_str().is_empty()
        || !path.is_absolute()
        || path.file_name().is_none()
        || path.components().any(|c| matches!(c, Component::ParentDir));
    if bad {
        return Err(SftpError::Refused(tr_fmt!("suppression de « {} »", "deleting “{}”", path.display())));
    }
    Ok(())
}

/// Compte fichiers, dossiers et liens sous `path` (inclus).
pub fn local_count(path: &Path, cancel: &CancellationToken) -> Result<Count, SftpError> {
    let root = local_lstat(path)?.ok_or_else(|| SftpError::NotFound(path.display().to_string()))?;
    let mut c = Count::default();
    c.add(root.kind);
    if root.is_dir() {
        for it in walk_local(path, cancel, &mut Vec::new())? {
            c.add(it.entry.kind);
        }
    }
    Ok(c)
}

fn remove_one(path: &Path, kind: EntryKind) -> std::io::Result<()> {
    match kind {
        EntryKind::Dir => fs::remove_dir(path),
        // Lien vers un dossier ou jonction : `remove_dir` supprime le lien
        // lui-même, jamais la cible.
        EntryKind::Symlink { .. } => fs::remove_file(path).or_else(|_| fs::remove_dir(path)),
        EntryKind::File | EntryKind::Other => fs::remove_file(path),
    }
}

/// Suppression locale d'une racine sélectionnée (liens et jonctions
/// supprimés, jamais suivis). Refuse les racines de lecteur, chemins vides ou
/// relatifs.
///
/// V5 C : plus de récursion manuelle (un parcours puis une suppression
/// élément par élément laissait une course : un sous-dossier remplacé par une
/// jonction entre les deux était suivi). Racine = lien ou jonction → le lien
/// seul ; dossier → `std::fs::remove_dir_all`, qui ouvre chaque entrée par
/// handle sans suivre les points d'analyse (porte de décision vérifiée par
/// `tests::v5_gate_std_remove_dir_all_never_follows`, y compris une jonction
/// substituée à la racine entre le contrôle et la suppression). Annulation :
/// avant chaque racine ; erreur : celle de la racine (le fichier fautif n'est
/// plus nommé).
pub fn local_delete(path: &Path, cancel: &CancellationToken) -> Result<(), SftpError> {
    check_deletable(path)?;
    if cancel.is_cancelled() {
        return Err(SftpError::Cancelled);
    }
    let root = local_lstat(path)?.ok_or_else(|| SftpError::NotFound(path.display().to_string()))?;
    match root.kind {
        EntryKind::Dir => fs::remove_dir_all(path),
        kind => remove_one(path, kind),
    }
    .map_err(io(path))
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    /// Jonction `link` → `target` (créable sans privilège).
    fn junction(link: &Path, target: &Path) -> bool {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|o| o.status.success())
    }

    fn canary(d: &TempDir) -> PathBuf {
        let c = d.path().join("canari");
        fs::create_dir_all(c.join("sous")).unwrap();
        fs::write(c.join("vivant.txt"), "ok").unwrap();
        fs::write(c.join("sous").join("vivant2.txt"), "ok").unwrap();
        c
    }

    fn canary_intact(c: &Path) -> bool {
        c.join("vivant.txt").is_file() && c.join("sous").join("vivant2.txt").is_file()
    }

    /// V5 C, porte de décision : `std::fs::remove_dir_all` (toolchain du
    /// projet) ne suit ni une jonction interne, ni une jonction racine, ni un
    /// lien symbolique ; supprime les fichiers en lecture seule.
    #[test]
    fn v5_gate_std_remove_dir_all_never_follows() {
        let d = TempDir::new("v5-gate-rda");
        let c = canary(&d);
        // 1) Jonction DANS l'arborescence + fichier en lecture seule.
        let t = d.path().join("arbre");
        fs::create_dir_all(t.join("a").join("b")).unwrap();
        fs::write(t.join("a").join("b").join("f.txt"), "x").unwrap();
        let ro = t.join("a").join("lecture-seule.txt");
        fs::write(&ro, "x").unwrap();
        let mut perm = fs::metadata(&ro).unwrap().permissions();
        perm.set_readonly(true);
        fs::set_permissions(&ro, perm).unwrap();
        assert!(junction(&t.join("a").join("jonction"), &c), "mklink /J");
        fs::remove_dir_all(&t).unwrap();
        assert!(!t.exists(), "arbre supprimé (lecture seule comprise)");
        assert!(canary_intact(&c), "canari intact (jonction interne)");
        // 2) Jonction comme RACINE de la suppression.
        let j = d.path().join("racine-jonction");
        assert!(junction(&j, &c));
        let r = fs::remove_dir_all(&j);
        println!("remove_dir_all(jonction racine) = {r:?}");
        assert!(canary_intact(&c), "canari intact (jonction racine)");
        assert!(fs::symlink_metadata(&j).is_err(), "seul le lien est supprimé");
        // 3) Lien symbolique de dossier (droit requis : mode développeur ou admin).
        let s = d.path().join("lien-symbolique");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/D"])
            .arg(&s)
            .arg(&c)
            .output()
            .is_ok_and(|o| o.status.success());
        if made {
            let r = fs::remove_dir_all(&s);
            println!("remove_dir_all(lien symbolique racine) = {r:?}");
            assert!(canary_intact(&c), "canari intact (lien symbolique)");
        } else {
            println!("mklink /D refusé (droit absent) : volet lien symbolique [non vérifié]");
        }
    }

    fn set_readonly(p: &Path) {
        let mut perm = fs::metadata(p).unwrap().permissions();
        perm.set_readonly(true);
        fs::set_permissions(p, perm).unwrap();
    }

    /// V5 C : jonction interne et jonction racine via `local_delete` : lien
    /// supprimé, canari intact ; arborescence profonde et large (lecture seule
    /// comprise) supprimée entièrement ; chemins hostiles refusés avant tout.
    #[test]
    fn v5_local_delete_junctions_deep_tree_and_refusals() {
        let d = TempDir::new("v5-local-delete");
        let c = canary(&d);
        let cancel = CancellationToken::new();
        // Jonction interne.
        let t = d.path().join("arbre");
        fs::create_dir_all(t.join("x")).unwrap();
        assert!(junction(&t.join("x").join("j"), &c));
        local_delete(&t, &cancel).unwrap();
        assert!(!t.exists() && canary_intact(&c));
        // Jonction racine : le lien seul.
        let j = d.path().join("j-racine");
        assert!(junction(&j, &c));
        local_delete(&j, &cancel).unwrap();
        assert!(fs::symlink_metadata(&j).is_err() && canary_intact(&c));
        // Profonde (40 niveaux) et large (300 fichiers), lecture seule comprise.
        let deep = d.path().join("profond");
        let mut p = deep.clone();
        for i in 0..40 {
            p = p.join(format!("n{i}"));
        }
        fs::create_dir_all(&p).unwrap();
        for i in 0..300 {
            fs::write(deep.join(format!("f{i}.txt")), "x").unwrap();
        }
        fs::write(p.join("fond.txt"), "x").unwrap();
        set_readonly(&p.join("fond.txt"));
        set_readonly(&deep.join("f7.txt"));
        local_delete(&deep, &cancel).unwrap();
        assert!(!deep.exists());
        // Fichier seul (lecture seule) : supprimé.
        let f = d.path().join("seul.txt");
        fs::write(&f, "x").unwrap();
        set_readonly(&f);
        local_delete(&f, &cancel).unwrap();
        assert!(!f.exists());
        // Refus avant tout accès : vide, relatif, racine de lecteur, `..`.
        for bad in ["", "rel", r"C:\", r"\", r"C:\x\..", r"..\x"] {
            assert!(matches!(local_delete(Path::new(bad), &cancel), Err(SftpError::Refused(_))), "{bad:?}");
        }
        assert!(matches!(local_delete(&d.path().join("absent"), &cancel), Err(SftpError::NotFound(_))));
        // Annulé : rien n'est touché.
        let k = d.path().join("garde");
        fs::create_dir(&k).unwrap();
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(matches!(local_delete(&k, &cancelled), Err(SftpError::Cancelled)));
        assert!(k.exists());
        assert!(canary_intact(&c));
    }

    /// V5 C : fichier verrouillé (ouvert sans partage) → erreur propre, rien
    /// ne panique, le fichier reste ; une fois libéré, la suppression aboutit.
    #[test]
    fn v5_local_delete_locked_file_clean_error() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = TempDir::new("v5-local-locked");
        let t = d.path().join("arbre");
        fs::create_dir_all(t.join("a")).unwrap();
        fs::write(t.join("a").join("libre.txt"), "x").unwrap();
        let locked = t.join("a").join("verrou.txt");
        fs::write(&locked, "x").unwrap();
        let h = fs::OpenOptions::new().read(true).share_mode(0).open(&locked).unwrap();
        let e = local_delete(&t, &CancellationToken::new()).unwrap_err();
        assert!(matches!(e, SftpError::Local(_)), "{e:?}");
        assert!(e.to_string().contains("arbre"), "{e}");
        assert!(locked.exists(), "fichier verrouillé conservé");
        drop(h);
        local_delete(&t, &CancellationToken::new()).unwrap();
        assert!(!t.exists());
    }

    /// V5 C, essai de contrainte (pas une preuve) : un thread remplace en
    /// boucle un sous-dossier par une jonction vers le canari pendant la
    /// suppression d'une arborescence de ~2 000 fichiers ; 20 itérations.
    /// `cargo test -p sshclient-core --lib v5_stress -- --ignored --nocapture`
    #[test]
    #[ignore = "essai de contrainte (~1 min)"]
    fn v5_stress_junction_swap_during_delete() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let d = TempDir::new("v5-local-stress");
        let c = canary(&d);
        for it in 0..20 {
            let t = d.path().join(format!("arbre{it}"));
            for k in 0..20 {
                let sub = t.join(format!("d{k:02}"));
                fs::create_dir_all(&sub).unwrap();
                for i in 0..100 {
                    fs::write(sub.join(format!("f{i}.txt")), "x").unwrap();
                }
            }
            let stop = Arc::new(AtomicBool::new(false));
            let (stop2, t2, c2) = (Arc::clone(&stop), t.clone(), c.clone());
            let swapper = std::thread::spawn(move || {
                let mut swaps = 0u32;
                while !stop2.load(Ordering::Relaxed) {
                    for k in [5, 10, 15, 19] {
                        let sub = t2.join(format!("d{k:02}"));
                        // Remplace le sous-dossier (vidé si possible) par une jonction.
                        if fs::remove_dir_all(&sub).is_ok() && junction(&sub, &c2) {
                            swaps += 1;
                        }
                    }
                }
                swaps
            });
            let r = local_delete(&t, &CancellationToken::new());
            stop.store(true, Ordering::Relaxed);
            let swaps = swapper.join().unwrap();
            // Restes éventuels (jonctions recréées après la fin) : liens seuls.
            let _ = local_delete(&t, &CancellationToken::new());
            println!("itération {it} : {r:?}, substitutions : {swaps}");
            assert!(canary_intact(&c), "canari intact à l'itération {it}");
        }
    }
}
