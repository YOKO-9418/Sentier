//! Coffre des passphrases : `<data>\secrets.json`.
//!
//! Une passphrase appartient à une CLÉ (pas à une session) : l'index est le
//! chemin complet normalisé de l'IdentityFile. Format compatible avec l'outil
//! PowerShell d'origine : objet JSON plat `{ "<chemin>": "<hex>" }` où le blob
//! est `DPAPI(UTF-16LE(passphrase))`, portée utilisateur.
//!
//! Aucun clair n'est jamais écrit : seul le blob chiffré est stocké.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use crate::appfile;
use crate::limits::{MAX_APP_FILE_BYTES, MAX_PROMPT_INPUT_BYTES, MAX_SECRETS};
use crate::ports::{FileReplacer, SecretStore};
use crate::secret::{secret_to_utf16le, SecretBytes, SecretString};

/// Erreur du coffre (message dans la langue courante ; aucun secret).
#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    Locked,
    Store(#[from] crate::ports::StoreError),
    Io(String),
    Corrupt,
    Invalid,
    Full,
}

impl std::fmt::Display for VaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::display::tr;
        match self {
            VaultError::Locked => f.write_str(tr(
                "coffre verrouillé : passphrases stockées inaccessibles",
                "vault locked: stored passphrases unavailable",
            )),
            VaultError::Store(e) => write!(f, "{e}"),
            VaultError::Io(e) => f.write_str(&crate::tr_fmt!(
                "enregistrement du coffre impossible : {e}",
                "could not save the vault: {e}"
            )),
            VaultError::Corrupt => f.write_str(tr(
                "passphrase stockée illisible (blob corrompu)",
                "stored passphrase unreadable (corrupted blob)",
            )),
            VaultError::Invalid => {
                f.write_str(tr("passphrase vide ou trop longue", "passphrase empty or too long"))
            }
            VaultError::Full => {
                f.write_str(tr("trop de passphrases stockées", "too many stored passphrases"))
            }
        }
    }
}

/// Normalise un chemin de clé pour l'index du coffre :
/// `~` → dossier personnel, `/` → `\`, relatif → rattaché au dossier
/// personnel, `.`/`..` résolus lexicalement, minuscules.
pub fn normalize_key_path(path: &str, home: &Path) -> String {
    let p = path.trim();
    let expanded: PathBuf = if p == "~" {
        home.to_path_buf()
    } else if let Some(rest) = p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
        home.join(rest.replace('/', "\\"))
    } else {
        let p = PathBuf::from(p.replace('/', "\\"));
        if p.is_absolute() {
            p
        } else {
            home.join(p)
        }
    };
    let mut out = PathBuf::new();
    for c in expanded.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out.to_string_lossy().replace('/', "\\").to_lowercase()
}

pub struct Vault {
    path: PathBuf,
    entries: BTreeMap<String, String>,
    store: Arc<dyn SecretStore>,
    replacer: Arc<dyn FileReplacer>,
    home: PathBuf,
    locked: bool,
}

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vault").field("entries", &self.entries.len()).field("locked", &self.locked).finish()
    }
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let (pairs, _) = s.as_bytes().as_chunks::<2>();
    pairs
        .iter()
        .map(|&[h, l]| {
            let h = char::from(h).to_digit(16)?;
            let l = char::from(l).to_digit(16)?;
            u8::try_from(h * 16 + l).ok()
        })
        .collect()
}

fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl Vault {
    /// Charge le coffre (tolérant : un fichier corrompu est mis de côté).
    /// Renvoie aussi un éventuel avertissement à afficher.
    pub fn load(
        path: PathBuf,
        home: PathBuf,
        store: Arc<dyn SecretStore>,
        replacer: Arc<dyn FileReplacer>,
    ) -> (Vault, Option<String>) {
        let loaded = appfile::load_json_tolerant::<BTreeMap<String, String>>(&path, MAX_APP_FILE_BYTES);
        let mut warning = loaded.warning;
        let mut entries = loaded.value;
        // Entrées invalides (clé ou blob non hexadécimal) ignorées, jamais d'erreur bloquante.
        let before = entries.len();
        entries
            .retain(|k, v| !k.is_empty() && k.len() <= 4096 && hex_decode(v).is_some_and(|b| !b.is_empty()));
        // Index renormalisé (fichier édité à la main ou venant d'un autre outil).
        entries =
            entries.into_iter().take(MAX_SECRETS).map(|(k, v)| (normalize_key_path(&k, &home), v)).collect();
        if entries.len() != before && warning.is_none() {
            let n = before.saturating_sub(entries.len());
            let what = crate::display::plural(
                crate::display::lang(),
                u64::try_from(n).unwrap_or(u64::MAX),
                "invalid entry",
                "invalid entries",
            );
            let fr = crate::display::fr_n(n, "entrée invalide ignorée", "entrées invalides ignorées");
            warning =
                Some(crate::tr_fmt!("{n} {fr} dans secrets.json.", "{n} {what} ignored in secrets.json."));
        }
        (Vault { path, entries, store, replacer, home, locked: false }, warning)
    }

    /// Mode verrouillé : plus aucun déchiffrement ni modification.
    pub fn lock(&mut self) {
        self.locked = true;
    }

    /// Réouverture après un verrouillage manuel ou automatique (V2-F2), une fois
    /// l'identité Windows vérifiée. Le coffre ne garde jamais de clair en mémoire :
    /// chaque lecture redéchiffre (DPAPI).
    pub fn unlock(&mut self) {
        self.locked = false;
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn key_for(&self, key_path: &str) -> String {
        normalize_key_path(key_path, &self.home)
    }

    /// Une passphrase est-elle stockée pour cette clé ? (sans déchiffrer)
    pub fn has(&self, key_path: &str) -> bool {
        self.entries.contains_key(&self.key_for(key_path))
    }

    /// Clés (chemins normalisés) ayant une passphrase stockée (sans déchiffrer).
    pub fn key_paths(&self) -> Vec<String> {
        self.entries.keys().cloned().collect()
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Déchiffre la passphrase d'une clé. À n'appeler qu'APRÈS vérification
    /// de l'identité (F3).
    pub fn get(&self, key_path: &str) -> Result<Option<SecretString>, VaultError> {
        if self.locked {
            return Err(VaultError::Locked);
        }
        let Some(hex) = self.entries.get(&self.key_for(key_path)) else { return Ok(None) };
        let blob = hex_decode(hex).ok_or(VaultError::Corrupt)?;
        let plain: SecretBytes = self.store.unprotect(&blob)?;
        plain.utf16le_to_secret_string().map(Some).ok_or(VaultError::Corrupt)
    }

    /// Stocke (ou remplace) la passphrase d'une clé et enregistre le fichier.
    pub fn set(&mut self, key_path: &str, passphrase: &SecretString) -> Result<(), VaultError> {
        if self.locked {
            return Err(VaultError::Locked);
        }
        if passphrase.is_empty() || passphrase.len() > MAX_PROMPT_INPUT_BYTES {
            return Err(VaultError::Invalid);
        }
        let key = self.key_for(key_path);
        if !self.entries.contains_key(&key) && self.entries.len() >= MAX_SECRETS {
            return Err(VaultError::Full);
        }
        let plain = secret_to_utf16le(passphrase);
        let blob = self.store.protect(&plain)?;
        let previous = self.entries.insert(key.clone(), hex_encode(&blob));
        if let Err(e) = self.save() {
            // Retour à l'état précédent en mémoire : disque et mémoire cohérents.
            match previous {
                Some(v) => self.entries.insert(key, v),
                None => self.entries.remove(&key),
            };
            return Err(e);
        }
        Ok(())
    }

    /// Supprime la passphrase d'une clé. Renvoie `true` si elle existait.
    pub fn remove(&mut self, key_path: &str) -> Result<bool, VaultError> {
        if self.locked {
            return Err(VaultError::Locked);
        }
        let key = self.key_for(key_path);
        let Some(previous) = self.entries.remove(&key) else { return Ok(false) };
        if let Err(e) = self.save() {
            self.entries.insert(key, previous);
            return Err(e);
        }
        Ok(true)
    }

    /// Après suppression d'une session : supprime la passphrase de sa clé
    /// seulement si aucune AUTRE session n'utilise cette clé.
    pub fn remove_if_unused<'a>(
        &mut self,
        key_path: &str,
        remaining_identity_files: impl IntoIterator<Item = &'a str>,
    ) -> Result<bool, VaultError> {
        let key = self.key_for(key_path);
        let used = remaining_identity_files.into_iter().any(|p| self.key_for(p) == key);
        if used {
            Ok(false)
        } else {
            self.remove(key_path)
        }
    }

    fn save(&self) -> Result<(), VaultError> {
        let json = serde_json::to_vec_pretty(&self.entries).map_err(|e| VaultError::Io(e.to_string()))?;
        // 7.1.1 (audit R2-4) : jamais un fichier que `load` refuserait (> borne de
        // lecture) : il mettrait TOUT le coffre en quarantaine au démarrage suivant.
        if !u64::try_from(json.len()).is_ok_and(|n| n <= MAX_APP_FILE_BYTES) {
            return Err(VaultError::Full);
        }
        appfile::write_atomic(&self.path, &json, self.replacer.as_ref())
            .map_err(|e| VaultError::Io(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::fake::FakeSecretStore;
    use crate::ports::RenameReplacer;
    use crate::testutil::TempDir;

    /// 7.1.5 (audit S-4) : illisible au démarrage seulement : jamais écrasé ensuite.
    #[test]
    fn v715_unreadable_file_is_never_overwritten() {
        let d = TempDir::new("coffre-v715");
        let p = d.path().join("secrets.json");
        let kept = b"contenu de l'utilisateur";
        let open =
            || Vault::load(p.clone(), d.path().into(), Arc::new(FakeSecretStore), Arc::new(RenameReplacer));
        let (mut v, w) = crate::testutil::unreadable_while(&p, kept, open).unwrap();
        assert!(w.unwrap().contains("illisible"));
        assert!(v.set("id_test", &SecretString::new("valeur".into())).is_err());
        assert!(!v.has("id_test"));
        assert_eq!(std::fs::read(&p).unwrap(), kept);
    }

    /// 7.1.1 (audit R2-4) : coffre rempli jusqu'au refus : le fichier reste sous
    /// la borne de lecture, et se recharge entier, sans quarantaine (avant :
    /// écrit au-delà de 1 Mio, puis refusé et mis à l'écart au chargement).
    #[test]
    #[cfg(windows)] // 7.1.2 : test Windows (normalisation Windows des chemins de clés)
    fn v711_vault_file_never_exceeds_read_bound() {
        let d = TempDir::new("vault-v711");
        let mut v = vault(&d);
        let pass = SecretString::from_str_copy(&"p".repeat(MAX_PROMPT_INPUT_BYTES));
        let mut stored = 0usize;
        let mut full = false;
        for i in 0..MAX_SECRETS {
            match v.set(&format!("~/.ssh/k{i}"), &pass) {
                Ok(()) => stored += 1,
                Err(VaultError::Full) => {
                    full = true;
                    break;
                }
                Err(e) => panic!("erreur inattendue : {e}"),
            }
        }
        assert!(full, "la borne du fichier doit être atteinte avant MAX_SECRETS");
        assert_eq!(v.len(), stored, "entrée refusée retirée de la mémoire");
        let path = d.path().join("data").join("secrets.json");
        let size = std::fs::metadata(&path).unwrap().len();
        assert!(size <= MAX_APP_FILE_BYTES, "{size} octets");
        let (again, warning) = Vault::load(
            path,
            PathBuf::from(r"C:\Users\Test"),
            Arc::new(FakeSecretStore),
            Arc::new(RenameReplacer),
        );
        assert!(warning.is_none(), "{warning:?}");
        assert_eq!(again.len(), stored, "rechargé entier, sans quarantaine");
        assert!(again.has("~/.ssh/k0"));
    }

    fn vault(d: &TempDir) -> Vault {
        Vault::load(
            d.path().join("data").join("secrets.json"),
            PathBuf::from(r"C:\Users\Test"),
            Arc::new(FakeSecretStore),
            Arc::new(RenameReplacer),
        )
        .0
    }

    #[test]
    #[cfg(windows)] // 7.1.2 : test Windows (normalisation Windows des chemins de clés)
    fn normalization() {
        let h = Path::new(r"C:\Users\Test");
        assert_eq!(normalize_key_path("~/.ssh/ID_ed25519", h), r"c:\users\test\.ssh\id_ed25519");
        assert_eq!(normalize_key_path(r"C:/Users/Test/.ssh/../.ssh/./k", h), r"c:\users\test\.ssh\k");
        assert_eq!(normalize_key_path(".ssh/k", h), r"c:\users\test\.ssh\k");
        assert_eq!(normalize_key_path(r"  C:\Users\Test\.SSH\k  ", h), r"c:\users\test\.ssh\k");
        assert_eq!(normalize_key_path("~", h), r"c:\users\test");
    }

    #[test]
    #[cfg(windows)] // 7.1.2 : test Windows (normalisation Windows des chemins de clés)
    fn roundtrip_and_conditional_removal() {
        let d = TempDir::new("vault");
        let mut v = vault(&d);
        let p = SecretString::from_str_copy("Passphrase-De-Test-7f3a");
        v.set("~/.ssh/id_a", &p).unwrap();
        assert!(v.has(r"C:\Users\Test\.ssh\ID_A"));
        assert_eq!(v.get("~/.ssh/id_a").unwrap().unwrap().expose(), p.expose());
        // Rechargement depuis le disque.
        let v2 = vault(&d);
        assert_eq!(v2.get(r"c:/users/test/.ssh/id_a").unwrap().unwrap().expose(), p.expose());
        // Encore utilisée par une autre session : conservée.
        assert!(!v.remove_if_unused("~/.ssh/id_a", ["C:/Users/Test/.ssh/id_a"]).unwrap());
        assert!(v.has("~/.ssh/id_a"));
        assert!(v.remove_if_unused("~/.ssh/id_a", ["~/.ssh/other"]).unwrap());
        assert!(!v.has("~/.ssh/id_a"));
    }

    #[test]
    fn plaintext_never_on_disk() {
        let d = TempDir::new("vault2");
        let mut v = vault(&d);
        let secret = "Passphrase-Unique-ABCDEF-123";
        v.set("~/.ssh/k", &SecretString::from_str_copy(secret)).unwrap();
        let utf16: Vec<u8> = secret.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for e in walk(d.path()) {
            let bytes = std::fs::read(&e).unwrap();
            assert!(!contains(&bytes, secret.as_bytes()), "clair UTF-8 trouvé dans {e:?}");
            assert!(!contains(&bytes, &utf16), "clair UTF-16 trouvé dans {e:?}");
        }
        assert!(!format!("{v:?}").contains("ABCDEF"));
    }

    #[test]
    fn locked_vault_refuses_everything() {
        let d = TempDir::new("vault3");
        let mut v = vault(&d);
        v.set("~/.ssh/k", &SecretString::from_str_copy("x")).unwrap();
        v.lock();
        assert!(matches!(v.get("~/.ssh/k"), Err(VaultError::Locked)));
        assert!(matches!(v.set("~/.ssh/k", &SecretString::from_str_copy("y")), Err(VaultError::Locked)));
        assert!(matches!(v.remove("~/.ssh/k"), Err(VaultError::Locked)));
        assert!(v.has("~/.ssh/k"));
    }

    #[test]
    fn relock_cycle_with_lock_screen() {
        use crate::access::{LockScreen, LockState};
        use crate::ports::{PasswordOutcome, VerifyOutcome};
        let d = TempDir::new("vault-relock");
        let mut v = vault(&d);
        v.set("~/.ssh/k", &SecretString::from_str_copy("x")).unwrap();
        // Verrouillage manuel : coffre fermé.
        v.lock();
        assert!(matches!(v.get("~/.ssh/k"), Err(VaultError::Locked)));
        // Déverrouillage refusé puis accepté (Hello) : mêmes règles qu'à l'ouverture.
        let mut ls = LockScreen::default();
        ls.on_hello(VerifyOutcome::Refused);
        assert!(matches!(ls.state, LockState::Refused { .. }));
        assert!(v.is_locked());
        ls.on_hello(VerifyOutcome::Verified);
        assert_eq!(ls.state, LockState::Unlocked);
        v.unlock();
        assert_eq!(v.get("~/.ssh/k").unwrap().unwrap().expose(), "x");
        // Trois échecs de mot de passe : sortie, coffre resté fermé.
        v.lock();
        let mut ls = LockScreen::default();
        ls.on_hello(VerifyOutcome::Unavailable);
        for _ in 0..3 {
            ls.on_password(PasswordOutcome::Incorrect);
        }
        assert_eq!(ls.state, LockState::Exit);
        assert!(v.is_locked());
    }

    #[test]
    fn corrupt_and_hostile_files() {
        let d = TempDir::new("vault4");
        let p = d.path().join("data").join("secrets.json");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"{\"a\": \"zz\", \"b\": \"0102\", \"\": \"01\"}").unwrap();
        let (v, w) = Vault::load(
            p.clone(),
            PathBuf::from("C:\\h"),
            Arc::new(FakeSecretStore),
            Arc::new(RenameReplacer),
        );
        assert_eq!(v.len(), 1);
        assert!(w.is_some());
        // Blob non reconnu par le coffre : erreur propre.
        assert!(v.get("C:\\h\\b").is_err() || v.get("b").is_err());
        for bad in [&b"{{{"[..], b"", b"[1,2,3]", b"\xff\xfe", b"{\"a\": 5}"] {
            std::fs::write(&p, bad).unwrap();
            let (v, w) = Vault::load(
                p.clone(),
                PathBuf::from("C:\\h"),
                Arc::new(FakeSecretStore),
                Arc::new(RenameReplacer),
            );
            assert!(v.is_empty());
            assert!(w.is_some(), "avertissement attendu pour {bad:?}");
        }
        assert!(hex_decode("0g").is_none());
        assert!(hex_decode("abc").is_none());
    }

    fn walk(p: &Path) -> Vec<PathBuf> {
        let mut v = Vec::new();
        for e in std::fs::read_dir(p).unwrap() {
            let e = e.unwrap().path();
            if e.is_dir() {
                v.extend(walk(&e));
            } else {
                v.push(e);
            }
        }
        v
    }

    fn contains(h: &[u8], n: &[u8]) -> bool {
        h.windows(n.len()).any(|w| w == n)
    }
}
