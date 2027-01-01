//! Opérations distantes : listing incrémental, stat, mkdir, renommage,
//! chmod, comptage et suppression récursive (liens jamais suivis).

use futures_util::future::join_all;
use russh_sftp::protocol::FileAttributes;
use tokio_util::sync::CancellationToken;

use super::names::{self, check_remote_path, remote_join, valid_remote_name};
use super::{cancellable, close_nowait, Count, Entry, EntryKind, ListSummary, Sftp, SftpError};
use crate::display::tr;
use crate::limits::{MAX_DIR_ENTRIES, MAX_LISTING_BYTES, MAX_RECURSION_DEPTH};
use crate::tr_fmt;

/// V3 B6 : décompte des octets de noms d'un listing ou d'un parcours ;
/// au-delà de `MAX_LISTING_BYTES`, erreur propre (`Limit`).
fn charge_listing(total: &mut usize, add: usize, path: &str) -> Result<(), SftpError> {
    *total = total.saturating_add(add);
    if *total > MAX_LISTING_BYTES {
        return Err(SftpError::Limit(tr_fmt!(
            "plus de {} Mio de noms sous {}",
            "more than {} MiB of names under {}",
            MAX_LISTING_BYTES / (1024 * 1024),
            names::display_name(path)
        )));
    }
    Ok(())
}

/// Liste un dossier distant paquet par paquet : chaque réponse READDIR
/// donne un lot transmis à `batch` (affichage progressif). `.`/`..` sont
/// ignorés, les noms invalides comptés dans `rejected`. Les liens
/// symboliques sont signalés comme tels ; leur cible est résolue au mieux.
pub async fn list_remote(
    sftp: &Sftp,
    path: &str,
    mut batch: impl FnMut(Vec<Entry>),
    cancel: &CancellationToken,
) -> Result<ListSummary, SftpError> {
    check_remote_path(path)?;
    let err = sftp.err(path);
    let handle = cancellable(cancel, async { sftp.raw().opendir(path).await.map_err(&err) }).await?.handle;
    let mut sum = ListSummary::default();
    let mut bytes = 0usize;
    let res = async {
        loop {
            let name =
                match cancellable(cancel, async { Ok(sftp.raw().readdir(handle.as_str()).await) }).await? {
                    Ok(n) => n,
                    Err(e) if SftpError::is_eof(&e) => return Ok(()),
                    Err(e) => return Err(err(e)),
                };
            let mut out = Vec::with_capacity(name.files.len());
            for f in name.files {
                if f.filename == "." || f.filename == ".." {
                    continue;
                }
                if valid_remote_name(&f.filename).is_err() {
                    sum.rejected = sum.rejected.saturating_add(1);
                    continue;
                }
                // V3 B6 : borne en octets (1 M noms de 1 Kio = 1 Gio sinon).
                charge_listing(&mut bytes, f.filename.len(), path)?;
                out.push(Entry::from_attrs(f.filename, &f.attrs));
            }
            sum.entries = sum.entries.saturating_add(out.len());
            if sum.entries > MAX_DIR_ENTRIES {
                return Err(SftpError::Limit(tr_fmt!(
                    "plus de {MAX_DIR_ENTRIES} entrées dans {path}",
                    "more than {MAX_DIR_ENTRIES} entries in {path}"
                )));
            }
            resolve_links(sftp, path, &mut out, cancel).await?;
            if !out.is_empty() {
                batch(out);
            }
        }
    }
    .await;
    match res {
        Ok(()) => {
            let _ = sftp.raw().close(handle).await;
            Ok(sum)
        }
        Err(e) => {
            close_nowait(sftp, handle);
            Err(e)
        }
    }
}

/// Pour chaque lien du lot, `stat` (au mieux, en parallèle) : la cible
/// est-elle un dossier ?
async fn resolve_links(
    sftp: &Sftp,
    dir: &str,
    entries: &mut [Entry],
    cancel: &CancellationToken,
) -> Result<(), SftpError> {
    let links: Vec<(usize, String)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e.kind, EntryKind::Symlink { .. }))
        .filter_map(|(i, e)| remote_join(dir, &e.name).ok().map(|p| (i, p)))
        .collect();
    if links.is_empty() {
        return Ok(());
    }
    let stats = cancellable(cancel, async {
        Ok(join_all(links.iter().map(|(_, p)| sftp.raw().stat(p.as_str()))).await)
    })
    .await?;
    for ((i, _), st) in links.iter().zip(stats) {
        if let (Some(e), Ok(a)) = (entries.get_mut(*i), st) {
            let t = Entry::from_attrs(String::new(), &a.attrs);
            e.kind = EntryKind::Symlink { target_dir: Some(t.is_dir()) };
        }
    }
    Ok(())
}

/// Chemin absolu canonique (REALPATH).
pub async fn realpath(sftp: &Sftp, path: &str) -> Result<String, SftpError> {
    check_remote_path(path)?;
    let name = sftp.raw().realpath(path).await.map_err(sftp.err(path))?;
    let p =
        name.files.into_iter().next().map(|f| f.filename).ok_or_else(|| {
            SftpError::Protocol(tr("réponse REALPATH vide", "empty REALPATH response").into())
        })?;
    check_remote_path(&p)?;
    Ok(p)
}

fn entry_for(path: &str, a: &FileAttributes) -> Entry {
    Entry::from_attrs(names::remote_file_name(path).unwrap_or(path).to_owned(), a)
}

/// Attributs sans suivre un lien final (LSTAT).
pub async fn remote_lstat(sftp: &Sftp, path: &str) -> Result<Entry, SftpError> {
    check_remote_path(path)?;
    let a = sftp.raw().lstat(path).await.map_err(sftp.err(path))?;
    Ok(entry_for(path, &a.attrs))
}

/// Attributs en suivant les liens (STAT).
pub async fn remote_stat(sftp: &Sftp, path: &str) -> Result<Entry, SftpError> {
    check_remote_path(path)?;
    let a = sftp.raw().stat(path).await.map_err(sftp.err(path))?;
    Ok(entry_for(path, &a.attrs))
}

/// `Some(entrée)` si le chemin existe (LSTAT), `None` s'il est absent.
pub(crate) async fn remote_exists(sftp: &Sftp, path: &str) -> Result<Option<Entry>, SftpError> {
    check_remote_path(path)?;
    match sftp.raw().lstat(path).await {
        Ok(a) => Ok(Some(entry_for(path, &a.attrs))),
        Err(e) if SftpError::is_no_such_file(&e) => Ok(None),
        Err(e) => Err(sftp.err(path)(e)),
    }
}

/// Cible d'un lien symbolique.
pub async fn remote_readlink(sftp: &Sftp, path: &str) -> Result<String, SftpError> {
    check_remote_path(path)?;
    let n = sftp.raw().readlink(path).await.map_err(sftp.err(path))?;
    let t =
        n.files.into_iter().next().map(|f| f.filename).ok_or_else(|| {
            SftpError::Protocol(tr("réponse READLINK vide", "empty READLINK response").into())
        })?;
    check_remote_path(&t)?;
    Ok(t)
}

pub async fn remote_mkdir(sftp: &Sftp, path: &str) -> Result<(), SftpError> {
    check_remote_path(path)?;
    sftp.raw().mkdir(path, FileAttributes::empty()).await.map_err(sftp.err(path))?;
    Ok(())
}

/// Renomme `from` en `to`. Sans `overwrite`, refuse si `to` existe.
/// Utilise `posix-rename@openssh.com` (atomique) si le serveur l'annonce ;
/// sinon RENAME standard (après suppression de `to` si `overwrite`).
pub async fn remote_rename(sftp: &Sftp, from: &str, to: &str, overwrite: bool) -> Result<(), SftpError> {
    check_remote_path(from)?;
    check_remote_path(to)?;
    let existing = remote_exists(sftp, to).await?;
    if existing.is_some() && !overwrite {
        return Err(SftpError::AlreadyExists(names::display_name(to)));
    }
    if sftp.info().posix_rename {
        let mut data = Vec::new();
        for s in [from, to] {
            let len = u32::try_from(s.len()).map_err(|_| names::NameError::PathTooLong)?;
            data.extend_from_slice(&len.to_be_bytes());
            data.extend_from_slice(s.as_bytes());
        }
        let p = sftp.raw().extended(super::POSIX_RENAME, data).await.map_err(sftp.err(from))?;
        return match p {
            russh_sftp::protocol::Packet::Status(s)
                if s.status_code == russh_sftp::protocol::StatusCode::Ok =>
            {
                Ok(())
            }
            russh_sftp::protocol::Packet::Status(s) => Err(sftp.err(from)(s.into())),
            _ => Err(SftpError::Protocol(
                tr("réponse inattendue à posix-rename", "unexpected response to posix-rename").into(),
            )),
        };
    }
    if let Some(e) = existing {
        if e.is_dir() {
            sftp.raw().rmdir(to).await.map_err(sftp.err(to))?;
        } else {
            sftp.raw().remove(to).await.map_err(sftp.err(to))?;
        }
    }
    sftp.raw().rename(from, to).await.map_err(sftp.err(from))?;
    Ok(())
}

/// Élément d'un parcours récursif (un dossier toujours avant son contenu).
#[derive(Debug, Clone)]
pub(crate) struct WalkItem {
    pub path: String,
    /// Composants relatifs à la racine du parcours (noms distants valides).
    pub rel: Vec<String>,
    pub entry: Entry,
}

/// Parcourt `root` (un dossier) sans jamais suivre de lien. Profondeur ≤
/// `MAX_RECURSION_DEPTH`, entrées ≤ `MAX_DIR_ENTRIES` au total. Les noms
/// invalides ignorés sont signalés dans `warnings`.
pub(crate) async fn walk_remote(
    sftp: &Sftp,
    root: &str,
    cancel: &CancellationToken,
    warnings: &mut Vec<String>,
) -> Result<Vec<WalkItem>, SftpError> {
    let mut out: Vec<WalkItem> = Vec::new();
    let mut bytes = 0usize;
    // Pile : (chemin, composants relatifs). Préordre : on insère les
    // enfants d'un dossier juste après lui.
    let mut stack: Vec<(String, Vec<String>)> = vec![(root.to_owned(), Vec::new())];
    while let Some((dir, rel)) = stack.pop() {
        if rel.len() >= MAX_RECURSION_DEPTH {
            return Err(SftpError::Limit(tr_fmt!(
                "profondeur maximale ({MAX_RECURSION_DEPTH}) dépassée sous {}",
                "maximum depth ({MAX_RECURSION_DEPTH}) exceeded under {}",
                names::display_name(root)
            )));
        }
        let mut entries = Vec::new();
        let sum = list_remote(sftp, &dir, |b| entries.extend(b), cancel).await?;
        if sum.rejected > 0 {
            let fr = crate::display::fr_n(sum.rejected, "nom invalide ignoré", "noms invalides ignorés");
            super::transfer::push_bounded(
                warnings,
                tr_fmt!(
                    "{} : {} {fr}",
                    "{}: invalid names ignored: {}",
                    names::display_name(&dir),
                    sum.rejected
                ),
            );
        }
        if out.len().saturating_add(entries.len()) > MAX_DIR_ENTRIES {
            return Err(SftpError::Limit(tr_fmt!(
                "plus de {MAX_DIR_ENTRIES} entrées",
                "more than {MAX_DIR_ENTRIES} entries"
            )));
        }
        // Un dossier est toujours émis avant son contenu (qui n'est listé
        // qu'après) : l'ordre inverse donne « enfants avant parents ».
        let mut subdirs = Vec::new();
        for e in entries {
            // V3 F : nom non UTF-8 : jamais copié, supprimé ni modifié (le nom
            // reçu ne désigne plus le fichier du serveur).
            if e.non_utf8 {
                super::transfer::push_bounded(
                    warnings,
                    tr_fmt!(
                        "{} : nom non UTF-8 ignoré (opérations impossibles)",
                        "{}: non-UTF-8 name ignored (operations not possible)",
                        super::display_non_utf8(&e.name)
                    ),
                );
                continue;
            }
            let path = remote_join(&dir, &e.name)?;
            let mut r = rel.clone();
            r.push(e.name.clone());
            // V3 B6 : mémoire du parcours bornée en octets (chemin + composants
            // relatifs + nom), pas seulement en nombre d'entrées.
            let cost = r
                .iter()
                .map(String::len)
                .sum::<usize>()
                .saturating_add(path.len())
                .saturating_add(e.name.len());
            charge_listing(&mut bytes, cost, root)?;
            if e.is_dir() {
                subdirs.push((path.clone(), r.clone()));
            }
            out.push(WalkItem { path, rel: r, entry: e });
        }
        // Ordre de parcours stable (premier dossier d'abord).
        stack.extend(subdirs.into_iter().rev());
    }
    Ok(out)
}

/// Compte fichiers, dossiers et liens sous `path` (inclus).
pub async fn remote_count(sftp: &Sftp, path: &str, cancel: &CancellationToken) -> Result<Count, SftpError> {
    let root = remote_lstat(sftp, path).await?;
    let mut c = Count::default();
    c.add(root.kind);
    if root.is_dir() {
        let mut w = Vec::new();
        for it in walk_remote(sftp, path, cancel, &mut w).await? {
            c.add(it.entry.kind);
        }
    }
    Ok(c)
}

/// Supprime `path` récursivement (sans suivre les liens : un lien est
/// supprimé, jamais sa cible). Refuse `/`, un chemin vide, `.` ou contenant
/// `..`. `progress` reçoit le compte supprimé après chaque élément.
pub async fn remote_delete(
    sftp: &Sftp,
    path: &str,
    cancel: &CancellationToken,
    mut progress: impl FnMut(Count),
) -> Result<Count, SftpError> {
    let Some(path) = names::remote_normalize_for_delete(path) else {
        return Err(SftpError::Refused(tr_fmt!(
            "suppression de « {} »",
            "deleting “{}”",
            names::display_name(path)
        )));
    };
    let root = remote_lstat(sftp, &path).await?;
    let items = if root.is_dir() {
        let mut w = Vec::new();
        walk_remote(sftp, &path, cancel, &mut w).await?
    } else {
        Vec::new()
    };
    let root = WalkItem { path: path.clone(), rel: Vec::new(), entry: root };
    let mut done = Count::default();
    // Ordre inverse du parcours (enfants avant parents), la racine en dernier.
    for it in items.iter().rev().chain(std::iter::once(&root)) {
        if cancel.is_cancelled() {
            return Err(SftpError::Cancelled);
        }
        let p = it.path.as_str();
        let r = if it.entry.is_dir() { sftp.raw().rmdir(p).await } else { sftp.raw().remove(p).await };
        r.map_err(sftp.err(p))?;
        done.add(it.entry.kind);
        progress(done);
    }
    Ok(done)
}

/// Change les permissions (`mode & 0o7777`) ; récursif sur option (les
/// liens sont ignorés : SETSTAT suivrait la cible).
/// 7.1.5 : les bits spéciaux d'un DOSSIER (setgid d'un dossier partagé, « sticky ») sont
/// gardés, comme `chmod` : la fenêtre ne les montre pas, elle ne doit pas les effacer.
pub async fn remote_chmod(
    sftp: &Sftp,
    path: &str,
    mode: u32,
    recursive: bool,
    cancel: &CancellationToken,
) -> Result<Count, SftpError> {
    let root = remote_lstat(sftp, path).await?;
    let root_dir = root.is_dir();
    let mut targets = vec![(path.to_owned(), root)];
    if recursive && root_dir {
        let mut w = Vec::new();
        targets.extend(walk_remote(sftp, path, cancel, &mut w).await?.into_iter().map(|i| (i.path, i.entry)));
    }
    let mut done = Count::default();
    for (p, entry) in targets {
        if cancel.is_cancelled() {
            return Err(SftpError::Cancelled);
        }
        if matches!(entry.kind, EntryKind::Symlink { .. }) {
            continue;
        }
        let special = if entry.is_dir() { entry.permissions.unwrap_or(0) & 0o7000 } else { 0 };
        let attrs = FileAttributes { permissions: Some(mode & 0o7777 | special), ..FileAttributes::empty() };
        sftp.raw().setstat(p.as_str(), attrs).await.map_err(sftp.err(&p))?;
        done.add(entry.kind);
    }
    Ok(done)
}

#[cfg(test)]
mod budget_tests {
    use super::*;

    #[test]
    fn listing_budget_is_enforced() {
        let mut t = 0usize;
        assert!(charge_listing(&mut t, MAX_LISTING_BYTES, "/d").is_ok());
        assert!(matches!(charge_listing(&mut t, 1, "/d"), Err(SftpError::Limit(_))));
        let mut t = usize::MAX - 1;
        assert!(charge_listing(&mut t, 10, "/d").is_err(), "saturation sans débordement");
        // 70 000 noms de 1 Kio (serveur hostile) : refusés avant la fin.
        let mut t = 0usize;
        let n = (0..70_000).take_while(|_| charge_listing(&mut t, 1024, "/d").is_ok()).count();
        assert_eq!(n, MAX_LISTING_BYTES / 1024);
    }
}
