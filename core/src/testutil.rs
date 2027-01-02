//! Outils de test : dossiers temporaires dans le bac à sable `_sandbox` du
//! workspace (jamais dans le vrai profil utilisateur).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static N: AtomicU64 = AtomicU64::new(0);

/// Racine du bac à sable : `<workspace>/_sandbox`.
pub fn sandbox_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let ws = manifest.parent().map(Path::to_path_buf).unwrap_or(manifest);
    ws.join("_sandbox")
}

/// Dossier temporaire supprimé à la destruction.
pub struct TempDir(PathBuf);

impl TempDir {
    #[allow(clippy::expect_used)]
    pub fn new(tag: &str) -> Self {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let p = sandbox_root().join(format!("t-{tag}-{}-{nanos:x}-{n}", std::process::id()));
        std::fs::create_dir_all(&p).expect("création du dossier de test");
        Self(p)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 7.1.5 : `content` dans `path`, illisible pendant `during` seulement (un antivirus sous
/// Windows ; sous Unix, un lien en boucle : vrai même pour root).
pub fn unreadable_while<T>(path: &Path, content: &[u8], during: impl FnOnce() -> T) -> std::io::Result<T> {
    #[cfg(windows)]
    {
        std::fs::write(path, content)?;
        let mut o = std::fs::OpenOptions::new();
        std::os::windows::fs::OpenOptionsExt::share_mode(o.read(true), 0);
        let _lock = o.open(path)?;
        Ok(during())
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(path, path)?;
        let r = during();
        std::fs::remove_file(path)?;
        std::fs::write(path, content)?;
        Ok(r)
    }
}

/// Générateur pseudo-aléatoire déterministe (xorshift64*), sans dépendance.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next_u64() % n
        }
    }
    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next_u64().to_le_bytes()[0]).collect()
    }
    /// Octets biaisés vers les caractères « intéressants » d'un format texte.
    pub fn texty(&mut self, len: usize, alphabet: &[u8]) -> Vec<u8> {
        (0..len)
            .map(|_| {
                if alphabet.is_empty() || self.below(4) == 0 {
                    self.next_u64().to_le_bytes()[0]
                } else {
                    let i = usize::try_from(self.below(alphabet.len() as u64)).unwrap_or(0);
                    alphabet.get(i).copied().unwrap_or(b'a')
                }
            })
            .collect()
    }
}
