//! Serveur SFTP de test sur un dossier temporaire.
//!
//! - racine « chroot » : chemins normalisés (`..` résolu lexicalement, jamais
//!   au-dessus de la racine), composants contenant `\` ou `:` refusés ;
//! - liens symboliques VIRTUELS (Windows ne permet pas d'en créer sans
//!   privilège) : table partagée lien → cible ; LSTAT les montre comme liens,
//!   STAT/OPEN/OPENDIR les suivent, READLINK les lit ;
//! - permissions virtuelles (table) pour SETSTAT/chmod ;
//! - crochets : noms hostiles injectés dans un listing, mode muet (le
//!   serveur cesse de répondre), désactivation de `posix-rename`.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use russh_sftp::protocol::{
    Attrs, Data, ExtendedReply, File, FileAttributes, Handle, Name, OpenFlags, Packet, Status, StatusCode,
    Version,
};

use super::Events;

/// Noms par réponse READDIR (20 000 entrées → 200 paquets).
pub const READDIR_BATCH: usize = 100;
pub const LIMIT_READ: u64 = 64 * 1024;
pub const LIMIT_WRITE: u64 = 64 * 1024;
pub const LIMIT_PACKET: u64 = 256 * 1024;

#[derive(Default)]
pub struct HooksInner {
    silent: AtomicBool,
    no_posix_rename: AtomicBool,
    hostile: Mutex<Option<(String, Vec<String>)>>,
    symlinks: Mutex<BTreeMap<String, String>>,
    perms: Mutex<HashMap<String, u32>>,
    fuzz: Mutex<Option<u64>>,
    /// V3 E : chemins virtuels dont l'OPEN répond « permission denied ».
    denied: Mutex<std::collections::HashSet<String>>,
    /// V7 : taille ANNONCÉE de tout fichier ordinaire (mensonge du serveur).
    lie_size: Mutex<Option<u64>>,
    /// 7.1.0 : à l'OPEN de ce chemin virtuel (une seule fois), écrit ce fichier
    /// LOCAL avant de répondre (un autre travail termine le même nom pendant ce transfert).
    write_on_open: Mutex<Option<(String, PathBuf, Vec<u8>)>>,
    /// 7.1.2 : à l'OPEN de ce chemin virtuel (une seule fois), remplace le fichier
    /// LOCAL `link` par un lien symbolique vers `target` (course `.part` sous Unix).
    symlink_on_open: Mutex<Option<(String, PathBuf, PathBuf)>>,
}

/// Crochets partagés entre le test et le serveur.
#[derive(Clone, Default)]
pub struct Hooks(Arc<HooksInner>);

impl Hooks {
    /// Le serveur cesse de répondre (requêtes en attente indéfinie).
    pub fn set_silent(&self, v: bool) {
        self.0.silent.store(v, Ordering::SeqCst);
    }
    pub fn disable_posix_rename(&self) {
        self.0.no_posix_rename.store(true, Ordering::SeqCst);
    }
    /// Noms ajoutés au listing de `dir` (chemin virtuel, ex. `/h`).
    pub fn set_hostile(&self, dir: &str, names: &[&str]) {
        *self.0.hostile.lock().unwrap() = Some((norm(dir), names.iter().map(|s| s.to_string()).collect()));
    }
    /// Crée un lien virtuel `link` → `target` (relatif au dossier du lien ou absolu).
    pub fn add_symlink(&self, link: &str, target: &str) {
        self.0.symlinks.lock().unwrap().insert(norm(link), target.to_owned());
    }
    pub fn symlink_exists(&self, link: &str) -> bool {
        self.0.symlinks.lock().unwrap().contains_key(&norm(link))
    }
    /// Fuzzing : les prochains canaux SFTP voient les octets du serveur altérés
    /// (graine déterministe).
    /// V7 : le serveur annonce cette taille pour tout fichier ordinaire.
    pub fn set_lie_size(&self, size: Option<u64>) {
        *self.0.lie_size.lock().unwrap() = size;
    }
    /// 7.1.0 : à la prochaine ouverture de `path` (chemin virtuel), le serveur
    /// écrit d'abord `local` (fichier du client) avec `content`.
    pub fn set_write_on_open(&self, path: &str, local: PathBuf, content: Vec<u8>) {
        *self.0.write_on_open.lock().unwrap() = Some((norm(path), local, content));
    }
    /// 7.1.2 : à la prochaine ouverture de `path` (chemin virtuel), le serveur remplace
    /// d'abord le fichier du client `link` par un lien symbolique vers `target`.
    pub fn set_symlink_on_open(&self, path: &str, link: PathBuf, target: PathBuf) {
        *self.0.symlink_on_open.lock().unwrap() = Some((norm(path), link, target));
    }
    pub fn set_fuzz(&self, seed: Option<u64>) {
        *self.0.fuzz.lock().unwrap() = seed;
    }
    /// V3 E : l'ouverture de ces chemins virtuels (ex. `/d/f07`) est refusée
    /// (`SSH_FX_PERMISSION_DENIED`), en lecture comme en écriture.
    pub fn set_denied(&self, paths: &[&str]) {
        *self.0.denied.lock().unwrap() = paths.iter().map(|p| norm(p)).collect();
    }
    pub fn fuzz(&self) -> Option<u64> {
        *self.0.fuzz.lock().unwrap()
    }
    /// Permissions virtuelles (bits 0o7777) d'un chemin.
    pub fn perms(&self, path: &str) -> Option<u32> {
        self.0.perms.lock().unwrap().get(&norm(path)).copied()
    }
}

/// Graine spéciale de `set_fuzz` : remplace `@#` par 0xFF 0xFE dans les réponses.
pub const PATCH_NON_UTF8: u64 = u64::MAX;

/// Relais d'altération : client → serveur intact ; serveur → client altéré
/// selon `seed` (octets inversés, octets aléatoires insérés, longueur de
/// paquet hostile, troncature puis fermeture).
pub async fn fuzz_pump<A, B>(client_side: A, server_side: B, seed: u64)
where
    A: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    B: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    use sshclient_core::testutil::Rng;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (mut cr, mut cw) = tokio::io::split(client_side);
    let (mut sr, mut sw) = tokio::io::split(server_side);
    let up = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut cr, &mut sw).await;
    });
    let mut rng = Rng::new(seed);
    let mode = seed % 5;
    // Limite de troncature (mode 3) : quelques octets à quelques Kio.
    let cut_at = rng.below(4096) as usize;
    let mut sent = 0usize;
    let mut first = true;
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let n = match sr.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let mut chunk = buf[..n].to_vec();
        // V3 F : mode « noms non UTF-8 » : le jeton ASCII `@#` (même longueur)
        // est remplacé par les octets 0xFF 0xFE ; aucune autre altération.
        if seed == PATCH_NON_UTF8 {
            let mut i = 0;
            while i + 1 < chunk.len() {
                if chunk[i] == b'@' && chunk[i + 1] == b'#' {
                    chunk[i] = 0xFF;
                    chunk[i + 1] = 0xFE;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if cw.write_all(&chunk).await.is_err() {
                break;
            }
            continue;
        }
        match mode {
            // Octets inversés au hasard.
            0 => {
                for b in chunk.iter_mut() {
                    if rng.below(32) == 0 {
                        *b ^= 1 << rng.below(8);
                    }
                }
            }
            // Octets aléatoires insérés avant le paquet.
            1 => {
                let k = rng.below(64) as usize + 1;
                let extra = rng.bytes(k);
                let mut v = extra;
                v.extend_from_slice(&chunk);
                chunk = v;
            }
            // Longueur de paquet hostile (énorme ou nulle) sur le premier paquet
            // ou au hasard ensuite.
            2 => {
                if (first || rng.below(4) == 0) && chunk.len() >= 4 {
                    let len: u32 = match rng.below(3) {
                        0 => u32::MAX,
                        1 => 0,
                        _ => 0x7fff_ffff,
                    };
                    chunk[..4].copy_from_slice(&len.to_be_bytes());
                }
            }
            // Troncature puis fermeture.
            3 => {
                if sent + chunk.len() > cut_at {
                    chunk.truncate(cut_at.saturating_sub(sent));
                    let _ = cw.write_all(&chunk).await;
                    break;
                }
            }
            // Bruit pur remplaçant la réponse.
            _ => {
                let len = chunk.len().max(1);
                chunk = rng.bytes(len);
            }
        }
        first = false;
        sent += chunk.len();
        if cw.write_all(&chunk).await.is_err() {
            break;
        }
    }
    let _ = cw.shutdown().await;
    up.abort();
}

/// Normalisation lexicale : `/a/./b/../c` → `/a/c`, jamais au-dessus de `/`.
pub fn norm(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for c in p.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            c => parts.push(c),
        }
    }
    format!("/{}", parts.join("/"))
}

fn parent_of(vp: &str) -> String {
    match vp.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => vp[..i].to_owned(),
    }
}

fn io_status(e: std::io::Error) -> StatusCode {
    match e.kind() {
        std::io::ErrorKind::NotFound => StatusCode::NoSuchFile,
        std::io::ErrorKind::PermissionDenied => StatusCode::PermissionDenied,
        _ => StatusCode::Failure,
    }
}

fn ok(id: u32) -> Status {
    Status { id, status_code: StatusCode::Ok, error_message: "Ok".into(), language_tag: "en-US".into() }
}

fn secs(t: std::io::Result<SystemTime>) -> u32 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as u32).unwrap_or(0)
}

enum Open {
    File(fs::File, String),
    Dir(VecDeque<File>),
}

pub struct FsHandler {
    root: PathBuf,
    limits: bool,
    events: Events,
    hooks: Hooks,
    handles: HashMap<String, Open>,
    next: u64,
}

impl FsHandler {
    pub fn new(root: PathBuf, limits: bool, events: Events, hooks: Hooks) -> Self {
        Self { root, limits, events, hooks, handles: HashMap::new(), next: 0 }
    }

    /// Mode muet : la requête n'obtient jamais de réponse.
    async fn gate(&self) {
        if self.hooks.0.silent.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    }

    fn is_hostile(&self, vp: &str) -> bool {
        let h = self.hooks.0.hostile.lock().unwrap();
        // Comparaison exacte : un nom hostile n'est jamais un fichier réel.
        h.as_ref().is_some_and(|(dir, names)| names.iter().any(|n| format!("{dir}/{n}") == vp))
    }

    /// Chemin réel d'un chemin virtuel normalisé (jamais hors de la racine).
    fn real(&self, vp: &str) -> Result<PathBuf, StatusCode> {
        if self.is_hostile(vp) {
            return Err(StatusCode::PermissionDenied);
        }
        let mut p = self.root.clone();
        for c in vp.split('/').filter(|c| !c.is_empty()) {
            if c.contains(['\\', ':']) || c.chars().any(char::is_control) {
                return Err(StatusCode::PermissionDenied);
            }
            p.push(c);
        }
        Ok(p)
    }

    /// Résout les liens virtuels (y compris le dernier composant si `follow_last`).
    fn resolve(&self, path: &str, follow_last: bool) -> Result<String, StatusCode> {
        let links = self.hooks.0.symlinks.lock().unwrap();
        let mut cur = norm(path);
        for _ in 0..16 {
            let comps: Vec<&str> = cur.split('/').filter(|c| !c.is_empty()).collect();
            let mut next = None;
            for i in 0..comps.len() {
                if i + 1 == comps.len() && !follow_last {
                    break;
                }
                let prefix = format!("/{}", comps[..=i].join("/"));
                if let Some(t) = links.get(&prefix) {
                    let base =
                        if t.starts_with('/') { t.clone() } else { format!("{}/{t}", parent_of(&prefix)) };
                    next = Some(norm(&format!("{base}/{}", comps[i + 1..].join("/"))));
                    break;
                }
            }
            match next {
                Some(n) => cur = n,
                None => return Ok(cur),
            }
        }
        Err(StatusCode::Failure)
    }

    fn link_of(&self, vp: &str) -> Option<String> {
        self.hooks.0.symlinks.lock().unwrap().get(vp).cloned()
    }

    fn meta_attrs(&self, vp: &str, md: &fs::Metadata) -> FileAttributes {
        let perm = self.hooks.perms(vp).unwrap_or(if md.is_dir() {
            0o755
        } else if md.permissions().readonly() {
            0o444
        } else {
            0o644
        });
        let kind = if md.is_dir() { 0o040_000 } else { 0o100_000 };
        FileAttributes {
            size: Some(if md.is_dir() {
                0
            } else {
                self.hooks.0.lie_size.lock().unwrap().unwrap_or(md.len())
            }),
            uid: Some(1000),
            gid: Some(1000),
            permissions: Some(kind | perm),
            atime: Some(secs(md.accessed())),
            mtime: Some(secs(md.modified())),
            ..FileAttributes::default()
        }
    }

    fn link_attrs(target: &str) -> FileAttributes {
        FileAttributes {
            size: Some(target.len() as u64),
            permissions: Some(0o120_777),
            mtime: Some(0),
            atime: Some(0),
            ..FileAttributes::default()
        }
    }

    /// Attributs de `path` ; `follow` : STAT (sinon LSTAT).
    fn attrs(&self, path: &str, follow: bool) -> Result<FileAttributes, StatusCode> {
        let vp = self.resolve(path, follow)?;
        if !follow {
            if let Some(t) = self.link_of(&vp) {
                return Ok(Self::link_attrs(&t));
            }
        }
        let md = fs::metadata(self.real(&vp)?).map_err(io_status)?;
        Ok(self.meta_attrs(&vp, &md))
    }

    fn exists(&self, vp: &str) -> bool {
        self.link_of(vp).is_some() || self.real(vp).map(|p| p.symlink_metadata().is_ok()).unwrap_or(false)
    }

    fn handle(&mut self, o: Open) -> String {
        self.next += 1;
        let h = format!("h{}", self.next);
        self.handles.insert(h.clone(), o);
        h
    }

    /// Renommage (liens virtuels compris) ; `overwrite` : sémantique POSIX.
    fn do_rename(&self, old: &str, new: &str, overwrite: bool) -> Result<(), StatusCode> {
        let old = self.resolve(old, false)?;
        let new = self.resolve(new, false)?;
        if self.exists(&new) && !overwrite {
            return Err(StatusCode::Failure);
        }
        let mut links = self.hooks.0.symlinks.lock().unwrap();
        if let Some(t) = links.remove(&old) {
            if overwrite {
                let _ = fs::remove_file(self.real(&new)?);
            }
            links.insert(new, t);
            return Ok(());
        }
        links.remove(&new);
        drop(links);
        fs::rename(self.real(&old)?, self.real(&new)?).map_err(io_status)?;
        let mut perms = self.hooks.0.perms.lock().unwrap();
        if let Some(p) = perms.remove(&old) {
            perms.insert(new, p);
        }
        Ok(())
    }

    fn set_attrs(&self, vp: &str, file: Option<&fs::File>, attrs: &FileAttributes) -> Result<(), StatusCode> {
        if let Some(p) = attrs.permissions {
            self.hooks.0.perms.lock().unwrap().insert(vp.to_owned(), p & 0o7777);
        }
        let real = self.real(vp)?;
        if let Some(size) = attrs.size {
            let f = fs::OpenOptions::new().write(true).open(&real).map_err(io_status)?;
            f.set_len(size).map_err(io_status)?;
        }
        if let Some(m) = attrs.mtime {
            let t = UNIX_EPOCH + Duration::from_secs(u64::from(m));
            if real.is_dir() {
                return Ok(());
            }
            match file {
                Some(f) => f.set_modified(t).map_err(io_status)?,
                None => {
                    let f = fs::OpenOptions::new().write(true).open(&real).map_err(io_status)?;
                    f.set_modified(t).map_err(io_status)?;
                }
            }
        }
        Ok(())
    }
}

fn parse_strings(data: &[u8], n: usize) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = data;
    for _ in 0..n {
        let len = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let s = rest.get(4..4 + len)?;
        out.push(String::from_utf8(s.to_vec()).ok()?);
        rest = &rest[4 + len..];
    }
    Some(out)
}

impl russh_sftp::server::Handler for FsHandler {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn init(&mut self, _version: u32, _ext: HashMap<String, String>) -> Result<Version, Self::Error> {
        let mut v = Version::new();
        if !self.hooks.0.no_posix_rename.load(Ordering::SeqCst) {
            v.extensions.insert("posix-rename@openssh.com".into(), "1".into());
        }
        if self.limits {
            v.extensions.insert("limits@openssh.com".into(), "1".into());
        }
        self.events.push("sftp init");
        Ok(v)
    }

    async fn open(
        &mut self,
        id: u32,
        filename: String,
        pflags: OpenFlags,
        _attrs: FileAttributes,
    ) -> Result<Handle, Self::Error> {
        self.gate().await;
        let vp = self.resolve(&filename, true)?;
        if self.hooks.0.denied.lock().unwrap().contains(&vp) {
            return Err(StatusCode::PermissionDenied);
        }
        let pending = {
            let mut w = self.hooks.0.write_on_open.lock().unwrap();
            if w.as_ref().is_some_and(|(p, _, _)| *p == vp) {
                w.take()
            } else {
                None
            }
        };
        if let Some((_, local, content)) = pending {
            fs::write(local, content).map_err(io_status)?;
        }
        let swap = {
            let mut w = self.hooks.0.symlink_on_open.lock().unwrap();
            if w.as_ref().is_some_and(|(p, _, _)| *p == vp) {
                w.take()
            } else {
                None
            }
        };
        if let Some((_, link, target)) = swap {
            fs::remove_file(&link).map_err(io_status)?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(target, link).map_err(io_status)?;
            #[cfg(not(unix))]
            let _ = target;
        }
        let mut opts: fs::OpenOptions = pflags.into();
        if pflags.contains(OpenFlags::READ) {
            opts.read(true);
        }
        let f = opts.open(self.real(&vp)?).map_err(io_status)?;
        let handle = self.handle(Open::File(f, vp));
        Ok(Handle { id, handle })
    }

    async fn close(&mut self, id: u32, handle: String) -> Result<Status, Self::Error> {
        self.gate().await;
        self.handles.remove(&handle).ok_or(StatusCode::Failure)?;
        Ok(ok(id))
    }

    async fn read(&mut self, id: u32, handle: String, offset: u64, len: u32) -> Result<Data, Self::Error> {
        self.gate().await;
        let Some(Open::File(f, _)) = self.handles.get_mut(&handle) else { return Err(StatusCode::Failure) };
        f.seek(SeekFrom::Start(offset)).map_err(io_status)?;
        let mut buf = vec![0u8; (len as usize).min(1024 * 1024)];
        let mut n = 0;
        while n < buf.len() {
            match f.read(&mut buf[n..]).map_err(io_status)? {
                0 => break,
                r => n += r,
            }
        }
        if n == 0 {
            return Err(StatusCode::Eof);
        }
        buf.truncate(n);
        Ok(Data { id, data: buf })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, Self::Error> {
        self.gate().await;
        let Some(Open::File(f, _)) = self.handles.get_mut(&handle) else { return Err(StatusCode::Failure) };
        f.seek(SeekFrom::Start(offset)).map_err(io_status)?;
        f.write_all(&data).map_err(io_status)?;
        Ok(ok(id))
    }

    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        self.gate().await;
        Ok(Attrs { id, attrs: self.attrs(&path, false)? })
    }

    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        self.gate().await;
        Ok(Attrs { id, attrs: self.attrs(&path, true)? })
    }

    async fn fstat(&mut self, id: u32, handle: String) -> Result<Attrs, Self::Error> {
        self.gate().await;
        let Some(Open::File(f, vp)) = self.handles.get(&handle) else { return Err(StatusCode::Failure) };
        let md = f.metadata().map_err(io_status)?;
        Ok(Attrs { id, attrs: self.meta_attrs(vp, &md) })
    }

    async fn setstat(&mut self, id: u32, path: String, attrs: FileAttributes) -> Result<Status, Self::Error> {
        self.gate().await;
        let vp = self.resolve(&path, true)?;
        self.events.push(format!("sftp setstat {vp}"));
        self.set_attrs(&vp, None, &attrs)?;
        Ok(ok(id))
    }

    async fn fsetstat(
        &mut self,
        id: u32,
        handle: String,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        self.gate().await;
        let Some(Open::File(f, vp)) = self.handles.get(&handle) else { return Err(StatusCode::Failure) };
        self.set_attrs(vp, Some(f), &attrs)?;
        Ok(ok(id))
    }

    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, Self::Error> {
        self.gate().await;
        let vp = self.resolve(&path, true)?;
        let real = self.real(&vp)?;
        let mut real_entries: Vec<(String, fs::Metadata)> = Vec::new();
        for de in fs::read_dir(&real).map_err(io_status)? {
            let de = de.map_err(io_status)?;
            let name = de.file_name().to_string_lossy().into_owned();
            real_entries.push((name, de.metadata().map_err(io_status)?));
        }
        real_entries.sort_by(|a, b| a.0.cmp(&b.0));
        let dot = FileAttributes { permissions: Some(0o040_755), ..FileAttributes::default() };
        let mut files: VecDeque<File> = VecDeque::new();
        files.push_back(File::new(".", dot.clone()));
        files.push_back(File::new("..", dot));
        let child = |n: &str| if vp == "/" { format!("/{n}") } else { format!("{vp}/{n}") };
        for (name, md) in real_entries {
            let attrs = self.meta_attrs(&child(&name), &md);
            files.push_back(File::new(name, attrs));
        }
        for (link, target) in self.hooks.0.symlinks.lock().unwrap().iter() {
            if parent_of(link) == vp {
                let name = link.rsplit('/').next().unwrap_or_default();
                files.push_back(File::new(name, Self::link_attrs(target)));
            }
        }
        if let Some((dir, names)) = self.hooks.0.hostile.lock().unwrap().as_ref() {
            if *dir == vp {
                for n in names {
                    let a = FileAttributes {
                        size: Some(7),
                        permissions: Some(0o100_644),
                        mtime: Some(0),
                        atime: Some(0),
                        ..FileAttributes::default()
                    };
                    files.push_back(File::new(n.clone(), a));
                }
            }
        }
        let handle = self.handle(Open::Dir(files));
        Ok(Handle { id, handle })
    }

    async fn readdir(&mut self, id: u32, handle: String) -> Result<Name, Self::Error> {
        self.gate().await;
        let Some(Open::Dir(files)) = self.handles.get_mut(&handle) else { return Err(StatusCode::Failure) };
        if files.is_empty() {
            return Err(StatusCode::Eof);
        }
        let n = files.len().min(READDIR_BATCH);
        Ok(Name { id, files: files.drain(..n).collect() })
    }

    async fn remove(&mut self, id: u32, filename: String) -> Result<Status, Self::Error> {
        self.gate().await;
        let vp = self.resolve(&filename, false)?;
        if self.hooks.0.symlinks.lock().unwrap().remove(&vp).is_some() {
            self.events.push(format!("sftp remove-link {vp}"));
            return Ok(ok(id));
        }
        let real = self.real(&vp)?;
        if real.is_dir() {
            return Err(StatusCode::Failure);
        }
        fs::remove_file(real).map_err(io_status)?;
        Ok(ok(id))
    }

    async fn mkdir(&mut self, id: u32, path: String, _attrs: FileAttributes) -> Result<Status, Self::Error> {
        self.gate().await;
        let vp = self.resolve(&path, false)?;
        if self.exists(&vp) {
            return Err(StatusCode::Failure);
        }
        fs::create_dir(self.real(&vp)?).map_err(io_status)?;
        Ok(ok(id))
    }

    async fn rmdir(&mut self, id: u32, path: String) -> Result<Status, Self::Error> {
        self.gate().await;
        let vp = self.resolve(&path, false)?;
        if self.link_of(&vp).is_some() {
            return Err(StatusCode::Failure);
        }
        // Un dossier contenant un lien virtuel n'est pas vide.
        let prefix = format!("{vp}/");
        if self.hooks.0.symlinks.lock().unwrap().keys().any(|k| k.starts_with(&prefix)) {
            return Err(StatusCode::Failure);
        }
        fs::remove_dir(self.real(&vp)?).map_err(io_status)?;
        Ok(ok(id))
    }

    async fn realpath(&mut self, id: u32, path: String) -> Result<Name, Self::Error> {
        self.gate().await;
        Ok(Name { id, files: vec![File::dummy(norm(&path))] })
    }

    async fn rename(&mut self, id: u32, oldpath: String, newpath: String) -> Result<Status, Self::Error> {
        self.gate().await;
        self.events.push("sftp rename");
        self.do_rename(&oldpath, &newpath, false)?;
        Ok(ok(id))
    }

    async fn readlink(&mut self, id: u32, path: String) -> Result<Name, Self::Error> {
        self.gate().await;
        let vp = self.resolve(&path, false)?;
        let t = self.link_of(&vp).ok_or(StatusCode::NoSuchFile)?;
        Ok(Name { id, files: vec![File::dummy(t)] })
    }

    async fn symlink(
        &mut self,
        id: u32,
        linkpath: String,
        targetpath: String,
    ) -> Result<Status, Self::Error> {
        self.gate().await;
        let vp = self.resolve(&linkpath, false)?;
        if self.exists(&vp) {
            return Err(StatusCode::Failure);
        }
        self.hooks.0.symlinks.lock().unwrap().insert(vp, targetpath);
        Ok(ok(id))
    }

    async fn extended(&mut self, id: u32, request: String, data: Vec<u8>) -> Result<Packet, Self::Error> {
        self.gate().await;
        match request.as_str() {
            "posix-rename@openssh.com" if !self.hooks.0.no_posix_rename.load(Ordering::SeqCst) => {
                let p = parse_strings(&data, 2).ok_or(StatusCode::BadMessage)?;
                self.events.push("sftp posix-rename");
                self.do_rename(&p[0], &p[1], true)?;
                Ok(Packet::Status(ok(id)))
            }
            "limits@openssh.com" if self.limits => {
                let mut d = Vec::new();
                for v in [LIMIT_PACKET, LIMIT_READ, LIMIT_WRITE, 0] {
                    d.extend_from_slice(&v.to_be_bytes());
                }
                Ok(Packet::ExtendedReply(ExtendedReply { id, data: d }))
            }
            _ => Err(StatusCode::OpUnsupported),
        }
    }
}
