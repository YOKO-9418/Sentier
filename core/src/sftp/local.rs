//! Opérations locales (std::fs, bloquantes : à appeler hors du thread
//! asynchrone). Les liens symboliques et jonctions ne sont jamais suivis.

use std::fs::{self, Metadata};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use tokio_util::sync::CancellationToken;

use super::{Count, Entry, EntryKind, SftpError};
use crate::limits::{MAX_DIR_ENTRIES, MAX_RECURSION_DEPTH};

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
            return Err(SftpError::Limit(format!(
                "plus de {MAX_DIR_ENTRIES} entrées dans {}",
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
            return Err(SftpError::Limit(format!(
                "profondeur maximale ({MAX_RECURSION_DEPTH}) dépassée sous {}",
                root.display()
            )));
        }
        let (entries, rejected) = list_counted(&dir)?;
        if rejected > 0 {
            warnings.push(format!("{} : {rejected} nom(s) non Unicode ignoré(s)", dir.display()));
        }
        if out.len().saturating_add(entries.len()) > MAX_DIR_ENTRIES {
            return Err(SftpError::Limit(format!("plus de {MAX_DIR_ENTRIES} entrées")));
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
        return Err(SftpError::Refused(format!("suppression de « {} »", path.display())));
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

/// Suppression récursive locale (liens et jonctions supprimés, jamais
/// suivis). Refuse les racines de lecteur, chemins vides ou relatifs.
pub fn local_delete(
    path: &Path,
    cancel: &CancellationToken,
    mut progress: impl FnMut(Count),
) -> Result<Count, SftpError> {
    check_deletable(path)?;
    let root = local_lstat(path)?.ok_or_else(|| SftpError::NotFound(path.display().to_string()))?;
    let items = if root.is_dir() { walk_local(path, cancel, &mut Vec::new())? } else { Vec::new() };
    let root = LocalItem { path: path.to_path_buf(), rel: Vec::new(), entry: root };
    let mut done = Count::default();
    // Enfants avant parents, la racine en dernier.
    for it in items.iter().rev().chain(std::iter::once(&root)) {
        if cancel.is_cancelled() {
            return Err(SftpError::Cancelled);
        }
        remove_one(&it.path, it.entry.kind).map_err(io(&it.path))?;
        done.add(it.entry.kind);
        progress(done);
    }
    Ok(done)
}
