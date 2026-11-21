//! Sauvegarde chiffrée (V2-F6) : format, dérivation Argon2id et chiffrement
//! authentifié ChaCha20-Poly1305 (RustCrypto ; aucune cryptographie maison).
//!
//! Fichier : en-tête (authentifié comme données associées) puis chiffré.
//! ```text
//! magie "SSHCBK\0\x01" (8) | version u16 BE | mémoire KiB u32 | itérations u32
//! | parallélisme u32 | sel (16) | nonce (12) | chiffré + étiquette (16)
//! ```
//! Paramètres KDF validés AVANT toute dérivation ; toute erreur de
//! déchiffrement (mot de passe, octet modifié, tronqué, version) donne le
//! même message générique.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::display::tr;
use crate::limits::{
    DEFAULT_ARGON2_ITER, DEFAULT_ARGON2_MEM_KIB, DEFAULT_ARGON2_PAR, MAX_ARGON2_ITER, MAX_ARGON2_MEM_KIB,
    MAX_ARGON2_PAR, MAX_BACKUP_BYTES, MAX_BACKUP_PASSWORD_BYTES, MIN_ARGON2_ITER, MIN_ARGON2_MEM_KIB,
    MIN_ARGON2_PAR, MIN_BACKUP_PASSWORD_BYTES, MIN_BACKUP_PASSWORD_DISTINCT,
};
use crate::secret::{SecretBytes, SecretString};
use crate::tr_fmt;

const MAGIC: &[u8; 8] = b"SSHCBK\0\x01";
pub const FORMAT_VERSION: u16 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const HEADER_LEN: usize = 8 + 2 + 4 + 4 + 4 + SALT_LEN + NONCE_LEN;

/// Message unique pour tout échec de déchiffrement (français ; affiché via
/// [`generic_error`], qui suit la langue courante).
pub const GENERIC_ERROR: &str =
    "Sauvegarde illisible : mot de passe incorrect, fichier altéré ou format inconnu.";
/// Anglais de [`GENERIC_ERROR`].
const GENERIC_ERROR_EN: &str = "Backup unreadable: wrong password, altered file or unknown format.";

/// Message unique pour tout échec de déchiffrement, dans la langue courante.
pub fn generic_error() -> &'static str {
    tr(GENERIC_ERROR, GENERIC_ERROR_EN)
}

/// Paramètres Argon2id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    pub mem_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            mem_kib: DEFAULT_ARGON2_MEM_KIB,
            iterations: DEFAULT_ARGON2_ITER,
            parallelism: DEFAULT_ARGON2_PAR,
        }
    }
}

impl KdfParams {
    pub fn check(&self) -> Result<(), String> {
        let ok = (MIN_ARGON2_MEM_KIB..=MAX_ARGON2_MEM_KIB).contains(&self.mem_kib)
            && (MIN_ARGON2_ITER..=MAX_ARGON2_ITER).contains(&self.iterations)
            && (MIN_ARGON2_PAR..=MAX_ARGON2_PAR).contains(&self.parallelism);
        if ok {
            Ok(())
        } else {
            Err(tr("paramètres de dérivation hors bornes", "key derivation parameters out of range").into())
        }
    }
}

/// Mot de passe de sauvegarde (import) : 12 à 256 octets.
pub fn check_password(p: &SecretString) -> Result<(), String> {
    let n = p.expose().len();
    if !(MIN_BACKUP_PASSWORD_BYTES..=MAX_BACKUP_PASSWORD_BYTES).contains(&n) {
        return Err(tr_fmt!(
            "mot de passe : {MIN_BACKUP_PASSWORD_BYTES} à {MAX_BACKUP_PASSWORD_BYTES} octets",
            "password: {MIN_BACKUP_PASSWORD_BYTES} to {MAX_BACKUP_PASSWORD_BYTES} bytes"
        ));
    }
    Ok(())
}

/// Mot de passe d'un NOUVEL export (V3 B2) : bornes de `check_password`, et
/// refus des mots de passe triviaux : uniquement des chiffres (suites comprises),
/// ou moins de `MIN_BACKUP_PASSWORD_DISTINCT` caractères distincts (tout
/// identique compris). L'import n'applique que `check_password` (anciens fichiers).
pub fn check_new_password(p: &SecretString) -> Result<(), String> {
    check_password(p)?;
    let s = p.expose();
    if s.chars().all(|c| c.is_ascii_digit()) {
        return Err(
            tr("mot de passe trivial : uniquement des chiffres", "trivial password: digits only").into()
        );
    }
    // ≤ 256 octets (borne vérifiée ci-dessus) : comptage quadratique borné, sans allocation.
    let distinct =
        s.char_indices().filter(|&(i, c)| !s.get(..i).is_some_and(|before| before.contains(c))).count();
    if distinct < MIN_BACKUP_PASSWORD_DISTINCT {
        return Err(tr_fmt!(
            "mot de passe trivial : au moins {MIN_BACKUP_PASSWORD_DISTINCT} caractères différents",
            "trivial password: at least {MIN_BACKUP_PASSWORD_DISTINCT} different characters"
        ));
    }
    Ok(())
}

/// Dérive la clé (32 octets, effacée à la destruction). La mémoire de travail
/// d'Argon2 (`mem_kib`) est allouée puis libérée et effacée dans l'appel.
pub fn derive(password: &SecretString, salt: &[u8], p: KdfParams) -> Result<Zeroizing<[u8; 32]>, String> {
    p.check()?;
    let params = argon2::Params::new(p.mem_kib, p.iterations, p.parallelism, Some(32)).map_err(|_| {
        tr("paramètres de dérivation invalides", "invalid key derivation parameters").to_owned()
    })?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    a.hash_password_into(password.expose().as_bytes(), salt, key.as_mut())
        .map_err(|_| tr("dérivation impossible", "key derivation failed").to_owned())?;
    Ok(key)
}

fn header(p: KdfParams, salt: &[u8; SALT_LEN], nonce: &[u8; NONCE_LEN]) -> Vec<u8> {
    let mut h = Vec::with_capacity(HEADER_LEN);
    h.extend_from_slice(MAGIC);
    h.extend_from_slice(&FORMAT_VERSION.to_be_bytes());
    h.extend_from_slice(&p.mem_kib.to_be_bytes());
    h.extend_from_slice(&p.iterations.to_be_bytes());
    h.extend_from_slice(&p.parallelism.to_be_bytes());
    h.extend_from_slice(salt);
    h.extend_from_slice(nonce);
    h
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b)
        .map_err(|_| tr("aléa système indisponible", "system randomness unavailable").to_owned())?;
    Ok(b)
}

/// Chiffre `plain` (sel et nonce aléatoires, uniques à chaque appel).
pub fn seal(password: &SecretString, p: KdfParams, plain: &[u8]) -> Result<Vec<u8>, String> {
    check_new_password(password)?;
    seal_unchecked(password, p, plain)
}

/// `seal` sans la règle de mot de passe d'un nouvel export (tests : fichiers
/// « V2 » dont le mot de passe était seulement borné en longueur).
fn seal_unchecked(password: &SecretString, p: KdfParams, plain: &[u8]) -> Result<Vec<u8>, String> {
    check_password(password)?;
    let salt: [u8; SALT_LEN] = random()?;
    let nonce: [u8; NONCE_LEN] = random()?;
    let key = derive(password, &salt, p)?;
    let aad = header(p, &salt, &nonce);
    let k: &Key = key.as_slice().try_into().map_err(|_| tr("clé invalide", "invalid key").to_owned())?;
    let n: &Nonce =
        nonce.as_slice().try_into().map_err(|_| tr("nonce invalide", "invalid nonce").to_owned())?;
    let cipher = ChaCha20Poly1305::new(k);
    let ct = cipher
        .encrypt(n, Payload { msg: plain, aad: &aad })
        .map_err(|_| tr("chiffrement impossible", "encryption failed").to_owned())?;
    let mut out = aad;
    out.extend_from_slice(&ct);
    if u64::try_from(out.len()).unwrap_or(u64::MAX) > MAX_BACKUP_BYTES {
        return Err(tr("sauvegarde trop volumineuse", "backup too large").into());
    }
    Ok(out)
}

fn be_u32(b: &[u8], at: usize) -> Option<u32> {
    let s: [u8; 4] = b.get(at..at.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_be_bytes(s))
}

/// Lit les paramètres de l'en-tête (validés) sans rien dériver.
pub fn read_params(file: &[u8]) -> Result<KdfParams, String> {
    if u64::try_from(file.len()).unwrap_or(u64::MAX) > MAX_BACKUP_BYTES {
        return Err(
            tr("sauvegarde trop volumineuse (8 Mio au plus)", "backup too large (8 MiB at most)").into()
        );
    }
    if file.len() < HEADER_LEN + 16 || file.get(..8) != Some(MAGIC.as_slice()) {
        return Err(generic_error().into());
    }
    let version = file.get(8..10).and_then(|v| <[u8; 2]>::try_from(v).ok()).map(u16::from_be_bytes);
    if version != Some(FORMAT_VERSION) {
        return Err(generic_error().into());
    }
    let p = KdfParams {
        mem_kib: be_u32(file, 10).ok_or_else(generic_error)?,
        iterations: be_u32(file, 14).ok_or_else(generic_error)?,
        parallelism: be_u32(file, 18).ok_or_else(generic_error)?,
    };
    // Hors bornes : refus AVANT toute dérivation (protection mémoire/CPU).
    p.check()?;
    Ok(p)
}

/// Déchiffre ; renvoie le clair dans un tampon effacé à la destruction.
pub fn open(password: &SecretString, file: &[u8]) -> Result<SecretBytes, String> {
    let p = read_params(file)?;
    let salt = file.get(22..22 + SALT_LEN).ok_or_else(generic_error)?;
    let nonce = file.get(22 + SALT_LEN..HEADER_LEN).ok_or_else(generic_error)?;
    let aad = file.get(..HEADER_LEN).ok_or_else(generic_error)?;
    let ct = file.get(HEADER_LEN..).ok_or_else(generic_error)?;
    let key = derive(password, salt, p).map_err(|_| generic_error().to_owned())?;
    let k: &Key = key.as_slice().try_into().map_err(|_| generic_error().to_owned())?;
    let n: &Nonce = nonce.try_into().map_err(|_| generic_error().to_owned())?;
    let cipher = ChaCha20Poly1305::new(k);
    let plain = cipher.decrypt(n, Payload { msg: ct, aad }).map_err(|_| generic_error().to_owned())?;
    Ok(SecretBytes::new(plain))
}

// ---------------------------------------------------------------------------
// Contenu
// ---------------------------------------------------------------------------

/// Session exportée (bloc Host géré).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupSession {
    pub alias: String,
    pub hostname: String,
    pub port: u16,
    pub user: String,
    /// `~/…` quand la clé est dans le profil (réexpansé au profil courant à l'import).
    pub identityfile: String,
}

/// Passphrase exportée (effacée à la destruction).
#[derive(Default, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct BackupSecret {
    /// Chemin de clé (`~/…` si possible).
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub passphrase: String,
}

impl std::fmt::Debug for BackupSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupSecret").field("key", &self.key).field("passphrase", &"***").finish()
    }
}

/// Contenu complet (sans clé privée : à copier à la main).
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupData {
    pub version: u32,
    pub sessions: Vec<BackupSession>,
    pub meta: serde_json::Value,
    pub actions: serde_json::Value,
    pub raccourcis: serde_json::Value,
    pub tunnels: serde_json::Value,
    pub settings: serde_json::Value,
    pub secrets: Vec<BackupSecret>,
}

/// Compteur d'octets (sérialisation sans réallocation du tampon secret).
struct Counter(usize);
impl std::io::Write for Counter {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(b.len());
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// JSON du contenu dans un tampon alloué une seule fois (aucune copie
/// résiduelle des passphrases par réallocation), effacé à la destruction.
pub fn to_json(d: &BackupData) -> Result<SecretBytes, String> {
    let mut c = Counter(0);
    serde_json::to_writer(&mut c, d).map_err(|e| e.to_string())?;
    let mut buf = Vec::with_capacity(c.0);
    serde_json::to_writer(&mut buf, d).map_err(|e| e.to_string())?;
    Ok(SecretBytes::new(buf))
}

pub fn from_json(b: &SecretBytes) -> Result<BackupData, String> {
    serde_json::from_slice(b.expose()).map_err(|_| generic_error().to_owned())
}

/// `C:\Users\x\…` → `~/…` (séparateurs `/`) si sous `home`, sinon inchangé.
pub fn relativize(path: &str, home: &std::path::Path) -> String {
    // V3 B6 : préfixe comparé sur la chaîne D'ORIGINE (longueur d'origine) :
    // `to_lowercase` peut changer la longueur (« İ », signe Kelvin) et faire
    // couper au mauvais endroit.
    let h = home.to_string_lossy().replace('\\', "/");
    let p = path.replace('\\', "/");
    let n = h.len();
    let same_prefix = p.get(..n).is_some_and(|pre| pre.to_lowercase() == h.to_lowercase());
    if n > 0 && same_prefix && p.get(n..).is_some_and(|rest| rest.starts_with('/')) {
        format!("~/{}", p.get(n.saturating_add(1)..).unwrap_or(""))
    } else {
        p
    }
}

/// `~/…` → profil courant (séparateurs `/`, comme l'éditeur de session).
pub fn expand(path: &str, home: &std::path::Path) -> String {
    match path.strip_prefix("~/") {
        Some(rest) => format!("{}/{rest}", home.to_string_lossy().replace('\\', "/")),
        None => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pw(s: &str) -> SecretString {
        SecretString::from_str_copy(s)
    }

    fn fast() -> KdfParams {
        KdfParams { mem_kib: MIN_ARGON2_MEM_KIB, iterations: 1, parallelism: 1 }
    }

    fn sample() -> BackupData {
        BackupData {
            version: 1,
            sessions: vec![BackupSession {
                alias: "web".into(),
                hostname: "h".into(),
                port: 22,
                ..Default::default()
            }],
            secrets: vec![BackupSecret {
                key: "~/.ssh/id".into(),
                passphrase: "PASSPHRASE-DE-TEST-UNIQUE-42".into(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn roundtrip_and_no_plaintext() {
        let json = to_json(&sample()).unwrap();
        let file = seal(&pw("mot-de-passe-solide"), fast(), json.expose()).unwrap();
        // Aucune passphrase ni alias en clair dans le fichier (recherche binaire).
        for needle in [
            b"PASSPHRASE-DE-TEST-UNIQUE-42".as_slice(),
            b"\"web\"".as_slice(),
            b"mot-de-passe-solide".as_slice(),
        ] {
            assert!(!file.windows(needle.len()).any(|w| w == needle));
        }
        let back = from_json(&open(&pw("mot-de-passe-solide"), &file).unwrap()).unwrap();
        assert_eq!(back.sessions, sample().sessions);
        assert_eq!(back.secrets[0].passphrase, "PASSPHRASE-DE-TEST-UNIQUE-42");
        assert!(!format!("{:?}", back.secrets[0]).contains("PASSPHRASE"));
        // Deux scellements : sel et nonce différents.
        let f2 = seal(&pw("mot-de-passe-solide"), fast(), json.expose()).unwrap();
        assert_ne!(file.get(22..HEADER_LEN), f2.get(22..HEADER_LEN));
    }

    #[test]
    fn tampering_truncation_wrong_password_same_message() {
        let file = seal(&pw("mot-de-passe-solide"), fast(), b"{\"version\":1}").unwrap();
        assert_eq!(open(&pw("mauvais-mot-de-passe"), &file).err().unwrap(), GENERIC_ERROR);
        // Un octet modifié partout (en-tête de paramètres exclu : refusé avant dérivation si hors bornes).
        for i in 0..file.len() {
            let mut f = file.clone();
            f[i] ^= 0x01;
            let e = open(&pw("mot-de-passe-solide"), &f).err();
            assert!(e.is_some(), "octet {i} modifié non détecté");
            let e = e.unwrap();
            assert!(e == GENERIC_ERROR || e.contains("hors bornes"), "octet {i} : {e}");
        }
        for n in [0, 7, HEADER_LEN, HEADER_LEN + 15, file.len() - 1] {
            assert_eq!(open(&pw("mot-de-passe-solide"), &file[..n]).err().unwrap(), GENERIC_ERROR);
        }
        // Version inconnue.
        let mut f = file.clone();
        f[9] = 9;
        assert_eq!(open(&pw("mot-de-passe-solide"), &f).err().unwrap(), GENERIC_ERROR);
    }

    #[test]
    fn bounds_checked_before_derivation() {
        let file = seal(&pw("mot-de-passe-solide"), fast(), b"x").unwrap();
        for (off, val) in [(10usize, 1024u32 * 1024), (10, 1), (14, 0), (14, 1000), (18, 0), (18, 64)] {
            let mut f = file.clone();
            f[off..off + 4].copy_from_slice(&val.to_be_bytes());
            let t0 = std::time::Instant::now();
            let e = open(&pw("mot-de-passe-solide"), &f).err().unwrap();
            assert!(e.contains("hors bornes"), "{e}");
            assert!(t0.elapsed() < std::time::Duration::from_millis(200), "aucune dérivation");
        }
        assert!(read_params(&vec![0u8; usize::try_from(MAX_BACKUP_BYTES).unwrap() + 1])
            .unwrap_err()
            .contains("volumineuse"));
        assert!(seal(&pw("court"), fast(), b"x").unwrap_err().contains("12"));
        assert!(seal(&pw(&"abcdefgh".repeat(32)), fast(), b"x").is_ok());
        assert!(seal(&pw(&"abcdefgh".repeat(33)), fast(), b"x").is_err());
        assert!(seal(&pw("mot-de-passe-solide"), KdfParams { mem_kib: 1024, ..fast() }, b"x").is_err());
        // Paramètres par défaut V3 (64 Mio, 8 itérations, parallélisme 1) : valides, au maximum mémoire.
        let d = KdfParams::default();
        assert_eq!((d.mem_kib, d.iterations, d.parallelism), (64 * 1024, 8, 1));
        assert!(d.check().is_ok() && d.mem_kib <= MAX_ARGON2_MEM_KIB);
    }

    /// V3 B2 : mots de passe triviaux refusés à l'export, acceptés à l'import.
    #[test]
    fn trivial_passwords_refused_for_new_exports() {
        for bad in [
            "aaaaaaaaaaaa",
            "123456789012",
            "000000000000000",
            "987654321098",
            "abababababab",
            "abcdabcdabcd",
            "éééééééééééé",
            "aaaa",
        ] {
            assert!(check_new_password(&pw(bad)).is_err(), "{bad}");
            assert!(seal(&pw(bad), fast(), b"x").is_err(), "{bad}");
        }
        for good in ["abcdeabcdeab", "mot-de-passe-solide", "1234567890a-b", "Zoé été 2026!"] {
            assert!(check_new_password(&pw(good)).is_ok(), "{good}");
        }
        // Le message ne contient jamais le mot de passe.
        let e = check_new_password(&pw("aaaaaaaaaaaa")).unwrap_err();
        assert!(!e.contains("aaaa"), "{e}");
        // Import : seules les bornes de longueur.
        assert!(check_password(&pw("aaaaaaaaaaaa")).is_ok());
    }

    /// V3 B2 : un fichier aux anciens paramètres (V2 : 19 Mio / 2 itérations),
    /// au mot de passe alors accepté (trivial), s'importe toujours.
    #[test]
    fn import_old_v2_parameters() {
        let old = KdfParams { mem_kib: 19 * 1024, iterations: 2, parallelism: 1 };
        let json = to_json(&sample()).unwrap();
        let file = seal_unchecked(&pw("aaaaaaaaaaaa"), old, json.expose()).unwrap();
        let p = read_params(&file).unwrap();
        assert_eq!((p.mem_kib, p.iterations, p.parallelism), (19 * 1024, 2, 1));
        let back = from_json(&open(&pw("aaaaaaaaaaaa"), &file).unwrap()).unwrap();
        assert_eq!(back.sessions, sample().sessions);
        assert_eq!(open(&pw("aaaaaaaaaaab"), &file).err().unwrap(), GENERIC_ERROR);
    }

    #[test]
    fn home_paths() {
        let home = std::path::Path::new(r"C:\Users\Zoé");
        assert_eq!(relativize(r"C:\Users\Zoé\.ssh\id", home), "~/.ssh/id");
        assert_eq!(relativize("c:/users/zoé/.ssh/id", home), "~/.ssh/id");
        assert_eq!(relativize(r"D:\cles\id", home), "D:/cles/id");
        // V3 B6 : minuscules de longueur différente (İ → i̇, K Kelvin → k).
        let tr = std::path::Path::new("C:\\Users\\İrem");
        assert_eq!(relativize("C:/Users/İrem/.ssh/id", tr), "~/.ssh/id");
        assert_eq!(relativize("C:/Users/İremX/.ssh/id", tr), "C:/Users/İremX/.ssh/id");
        let kelvin = std::path::Path::new("C:\\Users\\\u{212A}im");
        assert_eq!(relativize("C:/Users/\u{212A}im/k", kelvin), "~/k");
        assert_eq!(relativize("c:/users/zoé", home), "c:/users/zoé");
        let other = std::path::Path::new(r"C:\Users\Bob");
        assert_eq!(expand("~/.ssh/id", other), "C:/Users/Bob/.ssh/id");
        assert_eq!(expand("D:/cles/id", other), "D:/cles/id");
    }
}
