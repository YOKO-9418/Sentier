//! Enregistrement sûr de `~/.ssh/config` sur disque.
//!
//! Ordre des opérations d'un enregistrement (on échoue fermé : au moindre
//! doute, rien n'est écrit) :
//! 1. relecture du disque : si le fichier a changé depuis le chargement
//!    (contenu ou existence), refus ;
//! 2. contrôle de portée : hors des blocs des sessions annoncées, l'ancien et
//!    le nouveau document doivent être identiques ;
//! 3. sauvegarde horodatée `<nom>.bak-yyyyMMdd-HHmmss[-n]` du fichier actuel ;
//! 4. écriture atomique (temporaire + remplacement conservant la DACL) ;
//! 5. relecture et comparaison ; en cas d'écart, restauration de la
//!    sauvegarde ;
//! 6. rotation : seules les 10 sauvegardes les plus récentes sont gardées.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::doc::{Class, ConfigFile, Line, Term};
use super::ConfigError;
use crate::appfile::{read_bounded, timestamp, write_atomic};
use crate::limits::{CONFIG_BACKUPS_KEPT, MAX_SSH_CONFIG_BYTES};
use crate::ports::FileReplacer;
use crate::tr_fmt;

/// Nombre maximal de suffixes `-n` essayés pour une sauvegarde.
const MAX_BACKUP_SUFFIX: u32 = 1000;

/// Document chargé, avec l'état exact du disque au chargement.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub file: ConfigFile,
    /// Octets lus (vide si le fichier n'existait pas).
    pub original_bytes: Vec<u8>,
    /// Le fichier existait-il au chargement ?
    pub existed: bool,
}

/// Compte rendu d'un enregistrement réussi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveReport {
    /// Sauvegarde créée (absente si le fichier n'existait pas encore).
    pub backup: Option<PathBuf>,
}

/// Accès disque au fichier de configuration.
pub struct ConfigStore {
    path: PathBuf,
    replacer: Arc<dyn FileReplacer>,
}

impl std::fmt::Debug for ConfigStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigStore").field("path", &self.path).finish_non_exhaustive()
    }
}

fn io_err(context: String) -> impl FnOnce(io::Error) -> ConfigError {
    move |source| ConfigError::Io { context, source }
}

impl ConfigStore {
    pub fn new(path: PathBuf, replacer: Arc<dyn FileReplacer>) -> Self {
        Self { path, replacer }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Charge le fichier ; absent → document vide (`existed = false`).
    pub fn load(&self) -> Result<Loaded, ConfigError> {
        match self.read_current()? {
            Some(bytes) => {
                let file = ConfigFile::parse(&bytes)?;
                Ok(Loaded { file, original_bytes: bytes, existed: true })
            }
            None => Ok(Loaded { file: ConfigFile::new(), original_bytes: Vec::new(), existed: false }),
        }
    }

    /// Enregistre `new` à la place du fichier chargé dans `loaded`.
    ///
    /// `changed_aliases` : sessions modifiées, créées ou supprimées. Pour un
    /// renommage, donner l'ancien ET le nouvel alias.
    pub fn save(
        &self,
        loaded: &Loaded,
        new: &ConfigFile,
        changed_aliases: &[String],
    ) -> Result<SaveReport, ConfigError> {
        // 1. Modification concurrente ?
        let current = self.read_current()?;
        let unchanged = match &current {
            Some(bytes) => loaded.existed && *bytes == loaded.original_bytes,
            None => !loaded.existed,
        };
        if !unchanged {
            return Err(ConfigError::ConcurrentModification);
        }

        // 2. Portée des changements (sur les octets d'origine, pas sur
        //    `loaded.file` qui a pu être modifié par l'appelant).
        let old = ConfigFile::parse(&loaded.original_bytes)?;
        check_scope(&old, new, changed_aliases)?;

        let bytes = new.to_bytes();
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if size > MAX_SSH_CONFIG_BYTES {
            return Err(ConfigError::TooLarge { size, max: MAX_SSH_CONFIG_BYTES });
        }

        // 3. Sauvegarde du contenu actuel (identique à `original_bytes`).
        let backup = match &current {
            Some(old_bytes) => Some(self.create_backup(old_bytes)?),
            None => None,
        };

        // 4. Écriture atomique.
        let p = self.path.display();
        write_atomic(&self.path, &bytes, self.replacer.as_ref())
            .map_err(io_err(tr_fmt!("écriture de {p}", "writing {p}")))?;

        // 5. Vérification ; restauration en cas d'écart.
        let verified = matches!(self.read_current(), Ok(Some(ref b)) if *b == bytes);
        if !verified {
            let restored = self.restore(backup.as_deref(), current.as_deref());
            return Err(ConfigError::VerificationFailed { restored, backup });
        }

        // 6. Rotation (au mieux : un échec n'invalide pas l'enregistrement).
        self.rotate_backups();
        Ok(SaveReport { backup })
    }

    /// Contenu actuel du fichier (`None` s'il n'existe pas), lecture bornée.
    fn read_current(&self) -> Result<Option<Vec<u8>>, ConfigError> {
        match read_bounded(&self.path, MAX_SSH_CONFIG_BYTES) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => {
                let p = self.path.display();
                Err(ConfigError::Io { context: tr_fmt!("lecture de {p}", "reading {p}"), source: e })
            }
        }
    }

    fn leaf(&self) -> Result<String, ConfigError> {
        self.path.file_name().and_then(|n| n.to_str()).map(str::to_owned).ok_or_else(|| {
            let p = self.path.display();
            ConfigError::Io {
                context: tr_fmt!("chemin {p}", "path {p}"),
                source: io::Error::new(
                    io::ErrorKind::InvalidInput,
                    crate::display::tr("nom de fichier invalide", "invalid file name"),
                ),
            }
        })
    }

    fn dir(&self) -> PathBuf {
        match self.path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        }
    }

    /// Crée `<nom>.bak-<horodatage>[-n]` (jamais d'écrasement : `create_new`).
    ///
    /// Le suffixe part au-dessus du plus grand existant pour cet horodatage :
    /// un nom libéré par la rotation ne doit pas être réutilisé, sinon la
    /// nouvelle sauvegarde serait triée comme la plus ancienne.
    fn create_backup(&self, bytes: &[u8]) -> Result<PathBuf, ConfigError> {
        let leaf = self.leaf()?;
        let stamp = timestamp();
        let base = format!("{leaf}.bak-{stamp}");
        let dir = self.dir();
        let first = self
            .list_backups(&leaf)
            .into_iter()
            .filter(|((s, _), _)| *s == stamp)
            .map(|((_, n), _)| n.saturating_add(1))
            .max()
            .unwrap_or(1);
        for n in first..=first.saturating_add(MAX_BACKUP_SUFFIX) {
            let name = if n == 1 { base.clone() } else { format!("{base}-{n}") };
            let path = dir.join(name);
            // 7.1.2 : sauvegarde privée (0600 sous Unix dès la création).
            match crate::appfile::create_new_private(&path) {
                Ok(mut f) => {
                    let written = f.write_all(bytes).and_then(|()| f.sync_all());
                    drop(f);
                    return match written {
                        Ok(()) => Ok(path),
                        Err(e) => {
                            let _ = fs::remove_file(&path);
                            let p = path.display();
                            Err(ConfigError::Io {
                                context: tr_fmt!("sauvegarde {p}", "backup {p}"),
                                source: e,
                            })
                        }
                    };
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    let p = path.display();
                    return Err(ConfigError::Io {
                        context: tr_fmt!("sauvegarde {p}", "backup {p}"),
                        source: e,
                    });
                }
            }
        }
        let p = self.path.display();
        Err(ConfigError::Io {
            context: tr_fmt!("sauvegarde de {p}", "backup of {p}"),
            source: io::Error::new(
                io::ErrorKind::AlreadyExists,
                crate::display::tr(
                    "trop de sauvegardes portant le même horodatage",
                    "too many backups with the same timestamp",
                ),
            ),
        })
    }

    /// Remet le fichier dans son état d'origine ; `true` si c'est vérifié.
    fn restore(&self, backup: Option<&Path>, original: Option<&[u8]>) -> bool {
        match original {
            Some(orig) => {
                // On recopie la sauvegarde (repli : la copie en mémoire, identique).
                let from_backup = backup.and_then(|b| read_bounded(b, MAX_SSH_CONFIG_BYTES).ok());
                let bytes = from_backup.as_deref().unwrap_or(orig);
                write_atomic(&self.path, bytes, self.replacer.as_ref()).is_ok()
                    && matches!(self.read_current(), Ok(Some(ref b)) if b.as_slice() == bytes)
            }
            // Le fichier n'existait pas : on retire ce qui a été créé.
            None => match fs::remove_file(&self.path) {
                Ok(()) => true,
                Err(e) => e.kind() == io::ErrorKind::NotFound,
            },
        }
    }

    /// Sauvegardes existantes (clé de tri, chemin), non triées.
    fn list_backups(&self, leaf: &str) -> Vec<((String, u32), PathBuf)> {
        let Ok(entries) = fs::read_dir(self.dir()) else { return Vec::new() };
        entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name();
                let key = backup_key(leaf, name.to_str()?)?;
                Some((key, e.path()))
            })
            .collect()
    }

    /// Garde les `CONFIG_BACKUPS_KEPT` sauvegardes les plus récentes.
    fn rotate_backups(&self) {
        let Ok(leaf) = self.leaf() else { return };
        let mut backups = self.list_backups(&leaf);
        backups.sort();
        let excess = backups.len().saturating_sub(CONFIG_BACKUPS_KEPT);
        for (_, path) in backups.into_iter().take(excess) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Clé de tri d'une sauvegarde `^<leaf>\.bak-\d{8}-\d{6}(-\d+)?$` :
/// (horodatage, suffixe numérique ; 1 sans suffixe). Le tri numérique du
/// suffixe évite que `-10` passe avant `-2`.
fn backup_key(leaf: &str, name: &str) -> Option<(String, u32)> {
    let rest = name.strip_prefix(leaf)?.strip_prefix(".bak-")?;
    let stamp = rest.get(..15)?;
    let digits = |s: Option<&str>| s.is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit()));
    if !digits(stamp.get(..8)) || stamp.get(8..9) != Some("-") || !digits(stamp.get(9..)) {
        return None;
    }
    let tail = rest.get(15..)?;
    let n = if tail.is_empty() {
        1
    } else {
        let d = tail.strip_prefix('-')?;
        if d.is_empty() || !d.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        d.parse::<u32>().ok()?
    };
    Some((stamp.to_owned(), n))
}

/// Élément de comparaison : ligne hors sessions ciblées, ou bloc ciblé.
enum Unit<'a> {
    Line(&'a Line),
    Target(Vec<&'a Line>),
}

/// Découpe un document : les blocs gérés dont l'alias figure dans `targets`
/// (minuscules) deviennent des unités `Target` ; les lignes vides sont
/// ignorées (séparateurs sans effet, ajoutés ou retirés par l'édition).
fn units<'a>(doc: &'a ConfigFile, targets: &[String]) -> Vec<Unit<'a>> {
    let mut ranges: Vec<(usize, usize)> = doc
        .managed_blocks()
        .into_iter()
        .filter(|(alias, _)| targets.contains(&alias.to_ascii_lowercase()))
        .map(|(_, b)| (b.header, b.last))
        .collect();
    ranges.sort_unstable();
    let mut out = Vec::new();
    let mut ranges = ranges.into_iter().peekable();
    let mut i = 0usize;
    while let Some(line) = doc.lines.get(i) {
        if let Some(&(start, end)) = ranges.peek() {
            if start == i {
                let block = doc.lines.get(start..=end).unwrap_or(&[]);
                out.push(Unit::Target(block.iter().filter(|l| l.class != Class::Blank).collect()));
                ranges.next();
                i = end.saturating_add(1).max(i.saturating_add(1));
                continue;
            }
        }
        if line.class != Class::Blank {
            out.push(Unit::Line(line));
        }
        i = i.saturating_add(1);
    }
    out
}

/// Deux lignes équivalentes : même contenu, même fin de ligne (une ligne
/// finale sans fin de ligne peut en avoir gagné une).
fn same_line(old: &Line, new: &Line) -> bool {
    old.content() == new.content() && (old.term == new.term || old.term == Term::None)
}

/// Vérifie qu'en dehors des blocs des sessions annoncées, `new` reproduit
/// `old` (mêmes lignes non vides, dans le même ordre, même BOM).
fn check_scope(old: &ConfigFile, new: &ConfigFile, changed: &[String]) -> Result<(), ConfigError> {
    let targets: Vec<String> = changed.iter().map(|a| a.to_ascii_lowercase()).collect();
    if old.bom != new.bom {
        return Err(ConfigError::UnexpectedChange);
    }
    // Côté ancien : les blocs ciblés disparaissent purement et simplement.
    let old_lines: Vec<&Line> = units(old, &targets)
        .into_iter()
        .filter_map(|u| match u {
            Unit::Line(l) => Some(l),
            Unit::Target(_) => None,
        })
        .collect();
    let mut k = 0usize;
    for unit in units(new, &targets) {
        match unit {
            Unit::Line(l) => {
                if !old_lines.get(k).is_some_and(|o| same_line(o, l)) {
                    return Err(ConfigError::UnexpectedChange);
                }
                k = k.saturating_add(1);
            }
            Unit::Target(block) => {
                // Un bloc ciblé du nouveau document peut être un bloc
                // inchangé devenu « géré » (ex. doublon d'un alias supprimé) :
                // s'il correspond aux lignes anciennes attendues, il les consomme.
                let end = k.saturating_add(block.len());
                let same = old_lines.get(k..end).is_some_and(|olds| {
                    olds.len() == block.len() && olds.iter().zip(&block).all(|(o, n)| same_line(o, n))
                });
                if same && !block.is_empty() {
                    k = end;
                }
            }
        }
    }
    if k == old_lines.len() {
        Ok(())
    } else {
        Err(ConfigError::UnexpectedChange)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RenameReplacer;
    use crate::ssh_config::SessionInput;
    use crate::testutil::TempDir;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn input(alias: &str, host: &str) -> SessionInput {
        SessionInput {
            alias: alias.into(),
            host_name: host.into(),
            port: 22,
            user: None,
            identity_file: None,
        }
    }

    fn store(path: PathBuf) -> ConfigStore {
        ConfigStore::new(path, Arc::new(RenameReplacer))
    }

    fn backups(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".bak-"))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn creates_dir_and_file_when_missing() {
        let d = TempDir::new("store-new");
        let path = d.path().join("dossier é avec espaces").join(".ssh").join("config");
        let s = store(path.clone());
        let loaded = s.load().unwrap();
        assert!(!loaded.existed);
        let mut new = loaded.file.clone();
        new.upsert(None, &input("srv", "srv.lan")).unwrap();
        let r = s.save(&loaded, &new, &["srv".into()]).unwrap();
        assert_eq!(r.backup, None);
        assert_eq!(fs::read(&path).unwrap(), b"Host srv\r\n    HostName srv.lan\r\n    Port 22\r\n");
        // Rechargement puis modification : sauvegarde créée.
        let loaded = s.load().unwrap();
        assert!(loaded.existed);
        let mut new = loaded.file.clone();
        new.upsert(Some("srv"), &input("srv", "autre.lan")).unwrap();
        let r = s.save(&loaded, &new, &["srv".into()]).unwrap();
        let b = r.backup.unwrap();
        assert!(b.file_name().unwrap().to_str().unwrap().starts_with("config.bak-"));
        assert_eq!(fs::read(&b).unwrap(), loaded.original_bytes);
        assert_eq!(fs::read(&path).unwrap(), new.to_bytes());
    }

    #[test]
    fn backup_rotation_keeps_ten_most_recent() {
        let d = TempDir::new("store-rot");
        let path = d.path().join("config");
        fs::write(&path, b"Host v0\n  HostName h0\n").unwrap();
        let s = store(path.clone());
        let mut prev = "v0".to_string();
        for i in 1..=12 {
            let loaded = s.load().unwrap();
            let mut new = loaded.file.clone();
            let alias = format!("v{i}");
            new.upsert(Some(&prev), &input(&alias, &format!("h{i}"))).unwrap();
            s.save(&loaded, &new, &[prev.clone(), alias.clone()]).unwrap();
            prev = alias;
        }
        let names = backups(d.path());
        assert_eq!(names.len(), 10, "{names:?}");
        // Les deux plus anciennes (contenus v0 et v1) ont disparu ; restent
        // exactement v2 à v11 (contenu d'avant chaque enregistrement).
        let mut kept: Vec<String> = names
            .iter()
            .map(|n| fs::read_to_string(d.path().join(n)).unwrap().lines().next().unwrap().to_owned())
            .collect();
        kept.sort();
        let mut expected: Vec<String> = (2..=11).map(|i| format!("Host v{i}")).collect();
        expected.sort();
        assert_eq!(kept, expected);
        // Fichiers étrangers au motif jamais touchés.
        fs::write(d.path().join("config.bak-manuel"), b"x").unwrap();
        fs::write(d.path().join("config.bak-20000101-000000-x"), b"x").unwrap();
        s.rotate_backups();
        assert!(d.path().join("config.bak-manuel").exists());
        assert!(d.path().join("config.bak-20000101-000000-x").exists());
    }

    #[test]
    fn backup_key_parsing() {
        assert_eq!(backup_key("config", "config.bak-20261114-101010"), Some(("20261114-101010".into(), 1)));
        assert_eq!(
            backup_key("config", "config.bak-20261114-101010-12"),
            Some(("20261114-101010".into(), 12))
        );
        for bad in [
            "config.bak-2026111-101010",
            "config.bak-20261114-10101",
            "config.bak-20261114_101010",
            "config.bak-20261114-101010-",
            "config.bak-20261114-101010-a",
            "config.bak-20261114-101010x",
            "other.bak-20261114-101010",
            "config.bak-2026111é-101010",
        ] {
            assert_eq!(backup_key("config", bad), None, "{bad}");
        }
        assert!(
            backup_key("config", "config.bak-20261114-101010-2")
                < backup_key("config", "config.bak-20261114-101010-10")
        );
    }

    #[test]
    fn concurrent_modification_detected() {
        let d = TempDir::new("store-conc");
        let path = d.path().join("config");
        fs::write(&path, b"Host a\n  HostName x\n").unwrap();
        let s = store(path.clone());
        let loaded = s.load().unwrap();
        let mut new = loaded.file.clone();
        new.upsert(Some("a"), &input("a", "y")).unwrap();
        fs::write(&path, b"Host a\n  HostName x\n# ajout externe\n").unwrap();
        let e = s.save(&loaded, &new, &["a".into()]).unwrap_err();
        assert!(matches!(e, ConfigError::ConcurrentModification));
        assert!(e.to_string().contains("modifié par un autre programme"));
        assert_eq!(fs::read(&path).unwrap(), b"Host a\n  HostName x\n# ajout externe\n");
        assert!(backups(d.path()).is_empty());
        // Suppression externe, puis création externe.
        fs::remove_file(&path).unwrap();
        assert!(matches!(s.save(&loaded, &new, &["a".into()]), Err(ConfigError::ConcurrentModification)));
        let missing = s.load().unwrap();
        fs::write(&path, b"").unwrap();
        assert!(matches!(s.save(&missing, &new, &["a".into()]), Err(ConfigError::ConcurrentModification)));
    }

    #[test]
    fn scope_check() {
        let old =
            ConfigFile::parse(b"# g\nHost a\n  HostName x\n\n# b\nHost b\n  HostName y\nHost *\n  User z")
                .unwrap();
        // Modification d'un autre bloc que celui annoncé : refus.
        let mut new = old.clone();
        new.upsert(Some("b"), &input("b", "autre")).unwrap();
        assert!(matches!(check_scope(&old, &new, &["a".into()]), Err(ConfigError::UnexpectedChange)));
        assert!(check_scope(&old, &new, &["B".into()]).is_ok());
        // Création avant `Host *` + ajout de fin de ligne finale : accepté.
        let mut new = old.clone();
        new.upsert(None, &input("c", "w")).unwrap();
        assert!(check_scope(&old, &new, &["c".into()]).is_ok());
        assert!(check_scope(&old, &new, &[]).is_err());
        // Suppression.
        let mut new = old.clone();
        new.delete("a").unwrap();
        assert!(check_scope(&old, &new, &["a".into()]).is_ok());
        assert!(check_scope(&old, &new, &["b".into()]).is_err());
        // Renommage : ancien et nouvel alias requis.
        let mut new = old.clone();
        new.upsert(Some("a"), &input("a2", "x")).unwrap();
        assert!(check_scope(&old, &new, &["a".into()]).is_err());
        assert!(check_scope(&old, &new, &["a".into(), "a2".into()]).is_ok());
        // Commentaire global modifié, BOM ajouté : refus.
        let new =
            ConfigFile::parse(b"# G\nHost a\n  HostName x\n\n# b\nHost b\n  HostName y\nHost *\n  User z")
                .unwrap();
        assert!(check_scope(&old, &new, &["a".into(), "b".into()]).is_err());
        let mut new = old.clone();
        new.bom = true;
        assert!(check_scope(&old, &new, &["a".into()]).is_err());
        // Suppression d'un alias en double : le doublon devient géré, inchangé.
        let old = ConfigFile::parse(b"Host a\n  HostName 1\nHost a\n  HostName 2\n").unwrap();
        let mut new = old.clone();
        new.delete("a").unwrap();
        assert_eq!(new.to_bytes(), b"Host a\n  HostName 2\n");
        assert!(check_scope(&old, &new, &["a".into()]).is_ok());
    }

    /// Remplaçant qui écrit un contenu erroné lors de ses `fail` premiers appels.
    struct CorruptingReplacer {
        calls: AtomicUsize,
        fail: usize,
    }

    impl FileReplacer for CorruptingReplacer {
        fn replace(&self, tmp: &Path, target: &Path) -> io::Result<()> {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            if n < self.fail {
                fs::write(target, b"contenu corrompu")?;
                fs::remove_file(tmp)
            } else {
                fs::rename(tmp, target)
            }
        }
    }

    #[test]
    fn verification_failure_restores_backup() {
        let d = TempDir::new("store-verif");
        let path = d.path().join("répertoire à espaces").join("config");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = b"Host a\r\n  HostName x\r\n".to_vec();
        fs::write(&path, &original).unwrap();
        let s = ConfigStore::new(
            path.clone(),
            Arc::new(CorruptingReplacer { calls: AtomicUsize::new(0), fail: 1 }),
        );
        let loaded = s.load().unwrap();
        let mut new = loaded.file.clone();
        new.upsert(Some("a"), &input("a", "y")).unwrap();
        let e = s.save(&loaded, &new, &["a".into()]).unwrap_err();
        match e {
            ConfigError::VerificationFailed { restored, backup } => {
                assert!(restored);
                assert_eq!(fs::read(backup.unwrap()).unwrap(), original);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(fs::read(&path).unwrap(), original);

        // Restauration impossible (le remplaçant corrompt toujours).
        let s = ConfigStore::new(
            path.clone(),
            Arc::new(CorruptingReplacer { calls: AtomicUsize::new(0), fail: 99 }),
        );
        let loaded = s.load().unwrap();
        let e = s.save(&loaded, &new, &["a".into()]).unwrap_err();
        assert!(matches!(e, ConfigError::VerificationFailed { restored: false, .. }));
        assert!(e.to_string().contains("sauvegarde"));
    }

    #[test]
    fn oversize_file_refused_on_load() {
        let d = TempDir::new("store-big");
        let path = d.path().join("config");
        fs::write(&path, vec![b'#'; usize::try_from(MAX_SSH_CONFIG_BYTES).unwrap() + 1]).unwrap();
        assert!(store(path).load().is_err());
    }

    /// Propriété sur documents aléatoires : création, modification puis
    /// suppression d'une session ne touchent jamais au reste du document,
    /// et le résultat se relit à l'identique.
    #[test]
    fn random_documents_edit_scope() {
        let mut rng = crate::testutil::Rng::new(0xED17);
        let alphabet = b"Host Match Include User Port = \"'#*?!%\r\n\t abc";
        let mut checked = 0;
        for i in 0..3000 {
            let len = usize::try_from(rng.below(250)).unwrap();
            let bytes = if i % 2 == 0 { rng.texty(len, alphabet) } else { rng.bytes(len) };
            let old = ConfigFile::parse(&bytes).unwrap();
            let mut new = old.clone();
            let mut inp = input("zz-new", "h.example");
            if new.upsert(None, &inp).is_err() {
                continue; // alias déjà présent par hasard
            }
            let reparsed = ConfigFile::parse(&new.to_bytes()).unwrap();
            assert_eq!(reparsed.to_bytes(), new.to_bytes());
            assert_eq!(reparsed.session("zz-new").unwrap().host_name.as_deref(), Some("h.example"));
            check_scope(&old, &new, &["zz-new".into()]).unwrap();
            assert!(check_scope(&old, &new, &[]).is_err());

            let before = new.clone();
            inp.port = 2222;
            inp.user = Some("u".into());
            inp.identity_file = Some("C:\\clés\\id x".into());
            new.upsert(Some("zz-new"), &inp).unwrap();
            check_scope(&before, &new, &["zz-new".into()]).unwrap();
            let s = ConfigFile::parse(&new.to_bytes()).unwrap().session("zz-new").unwrap();
            assert_eq!((s.port, s.user.as_deref()), (Some(2222), Some("u")));
            assert_eq!(s.identity_file.as_deref(), Some("C:/clés/id x"));

            new.delete("zz-new").unwrap();
            check_scope(&old, &new, &["zz-new".into()]).unwrap();
            assert!(new.session("zz-new").is_none());
            checked += 1;
        }
        assert!(checked > 2500, "{checked}");
    }

    /// 7.1.2 E : sous Unix, configuration et sauvegardes en 0600 dès la création ;
    /// une configuration existante plus ouverte (0644) n'est jamais élargie.
    #[cfg(unix)]
    #[test]
    fn v712_unix_config_and_backup_private() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let d = TempDir::new("store-v712");
        let path = d.path().join("config");
        fs::write(&path, b"Host a\n  HostName x\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        let s = store(path.clone());
        let loaded = s.load().unwrap();
        let mut new = loaded.file.clone();
        new.upsert(Some("a"), &input("a", "y.lan")).unwrap();
        let r = s.save(&loaded, &new, &["a".into()]).unwrap();
        assert_eq!(mode(&r.backup.unwrap()), 0o600);
        assert_eq!(mode(&path), 0o600);
    }
}
