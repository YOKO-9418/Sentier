//! Clés privées au format OpenSSH (et PEM/PKCS#8 historiques d'OpenSSH).
//!
//! Le format PuTTY (`.ppk`) est REFUSÉ, même si la bibliothèque sait le lire.
//! Une clé déchiffrée n'existe en mémoire que le temps de l'authentification :
//! `PrivateKey` (ssh-key) efface ses données à la destruction.

use std::path::{Path, PathBuf};

use russh::keys::PrivateKey;
use zeroize::Zeroizing;

use crate::limits::MAX_PRIVATE_KEY_BYTES;
use crate::secret::SecretString;

#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    NotFound(String),
    Io(String),
    Putty,
    Encrypted,
    WrongPassphrase,
    Invalid,
    /// V3 : RSA retiré (RUSTSEC-2023-0071, aucune version corrigée).
    Rsa,
}

/// V5.2 : messages en paire FR/EN (langue effective au moment de l'affichage).
impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::display::tr;
        use crate::tr_fmt;
        let s = match self {
            Self::NotFound(p) => tr_fmt!("clé introuvable : {p}", "key not found: {p}"),
            Self::Io(e) => tr_fmt!("lecture de la clé impossible ({e})", "could not read the key ({e})"),
            Self::Putty => tr(
                "format PuTTY (.ppk) non pris en charge : convertissez la clé au format OpenSSH",
                "PuTTY format (.ppk) not supported: convert the key to the OpenSSH format",
            )
            .to_owned(),
            Self::Encrypted => {
                tr("la clé est chiffrée : passphrase requise", "the key is encrypted: passphrase required")
                    .to_owned()
            }
            Self::WrongPassphrase => {
                tr("passphrase incorrecte ou clé illisible", "wrong passphrase or unreadable key").to_owned()
            }
            Self::Invalid => tr("format de clé non reconnu", "unrecognized key format").to_owned(),
            Self::Rsa => tr(
                "clé RSA non prise en charge, utilisez ed25519 (Outils > Générer une clé SSH)",
                "RSA key not supported, use ed25519 (Tools > Generate SSH key)",
            )
            .to_owned(),
        };
        f.write_str(&s)
    }
}

/// OID `rsaEncryption` (1.2.840.113549.1.1.1), contenu DER (sans étiquette ni longueur).
const RSA_OID: [u8; 9] = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];

/// Corps base64 d'un bloc PEM `-----BEGIN <label>-----` (effacé à la destruction).
fn pem_body(text: &str, label: &str) -> Option<Zeroizing<String>> {
    let begin = format!("-----BEGIN {label}-----");
    let mut lines = text.lines().skip_while(|l| l.trim() != begin);
    lines.next()?;
    // Capacité fixée d'avance : aucune réallocation (copie non effacée).
    let mut body = Zeroizing::new(String::with_capacity(text.len()));
    for l in lines {
        let l = l.trim();
        if l.starts_with("-----END ") {
            return Some(body);
        }
        body.push_str(l);
    }
    None
}

/// Clé PKCS#8 en clair (`BEGIN PRIVATE KEY`) dont l'algorithme est RSA.
fn pkcs8_is_rsa(text: &str) -> bool {
    let Some(body) = pem_body(text, "PRIVATE KEY") else { return false };
    let Ok(der) = data_encoding::BASE64_MIME.decode(body.as_bytes()) else { return false };
    let der = Zeroizing::new(der);
    der.windows(RSA_OID.len()).any(|w| w == RSA_OID)
}

/// Classe une clé lue : `Ok(chiffrée)` ou refus (RSA). Ne déchiffre rien.
fn classify(text: &str) -> Result<bool, KeyError> {
    if text.contains("-----BEGIN RSA PRIVATE KEY-----") {
        return Err(KeyError::Rsa);
    }
    if text.contains("-----BEGIN OPENSSH PRIVATE KEY-----") {
        // La clé publique est en clair même quand la clé privée est chiffrée.
        // En cas d'échec d'analyse, on considère « chiffrée » : la tentative
        // de déchiffrement donnera l'erreur exacte.
        return match russh::keys::ssh_key::PrivateKey::from_openssh(text) {
            Ok(k) if k.algorithm().is_rsa() => Err(KeyError::Rsa),
            Ok(k) => Ok(k.is_encrypted()),
            Err(_) => Ok(true),
        };
    }
    if pkcs8_is_rsa(text) {
        return Err(KeyError::Rsa);
    }
    Ok(text.contains("ENCRYPTED"))
}

/// Erreur de décodage russh désignant une clé RSA (PKCS#1/PKCS#5, PKCS#8 chiffrée).
fn is_rsa_error(e: &russh::keys::Error) -> bool {
    match e {
        russh::keys::Error::UnsupportedKeyType { key_type_string, .. } => {
            key_type_string.to_ascii_lowercase().contains("rsa")
        }
        russh::keys::Error::UnknownAlgorithm(oid) => oid.as_bytes() == RSA_OID,
        _ => false,
    }
}

/// Clé lue sur disque, pas encore déchiffrée.
pub struct KeyFile {
    pub path: PathBuf,
    text: Zeroizing<String>,
    pub encrypted: bool,
}

impl std::fmt::Debug for KeyFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyFile").field("path", &self.path).field("encrypted", &self.encrypted).finish()
    }
}

fn is_putty(text: &str) -> bool {
    text.trim_start().starts_with("PuTTY-User-Key-File-")
}

/// Lit une clé (taille bornée), refuse le format PuTTY et les clés RSA.
pub fn read_key_file(path: &Path) -> Result<KeyFile, KeyError> {
    let bytes = crate::appfile::read_bounded(path, MAX_PRIVATE_KEY_BYTES).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => KeyError::NotFound(path.display().to_string()),
        _ => KeyError::Io(e.to_string()),
    })?;
    let text = Zeroizing::new(String::from_utf8(bytes).map_err(|e| {
        let mut b = e.into_bytes();
        zeroize::Zeroize::zeroize(&mut b);
        KeyError::Invalid
    })?);
    if is_putty(&text) {
        return Err(KeyError::Putty);
    }
    if !text.contains("PRIVATE KEY-----") {
        return Err(KeyError::Invalid);
    }
    let encrypted = classify(&text)?;
    Ok(KeyFile { path: path.to_path_buf(), text, encrypted })
}

impl KeyFile {
    /// Décode la clé (avec la passphrase si elle est chiffrée). Une clé RSA
    /// est refusée (`KeyError::Rsa`), jamais utilisée.
    pub fn decode(&self, passphrase: Option<&SecretString>) -> Result<PrivateKey, KeyError> {
        if is_putty(&self.text) {
            return Err(KeyError::Putty);
        }
        let key = match (self.encrypted, passphrase) {
            (true, None) => Err(KeyError::Encrypted),
            (true, Some(p)) => russh::keys::decode_secret_key(&self.text, Some(p.expose())).map_err(|e| {
                if is_rsa_error(&e) {
                    KeyError::Rsa
                } else {
                    KeyError::WrongPassphrase
                }
            }),
            (false, _) => russh::keys::decode_secret_key(&self.text, None).map_err(|e| match e {
                russh::keys::Error::KeyIsEncrypted => KeyError::Encrypted,
                ref e if is_rsa_error(e) => KeyError::Rsa,
                _ => KeyError::Invalid,
            }),
        }?;
        if key.algorithm().is_rsa() {
            return Err(KeyError::Rsa);
        }
        Ok(key)
    }
}

/// Clés par défaut, dans l'ordre d'essai (seules celles qui existent).
pub fn default_identity_files(ssh_dir: &Path) -> Vec<PathBuf> {
    ["id_ed25519", "id_ecdsa", "id_rsa"].iter().map(|n| ssh_dir.join(n)).filter(|p| p.is_file()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use russh::keys::ssh_key::{Algorithm, LineEnding};

    fn write_key(dir: &Path, name: &str, pass: Option<&str>) -> PathBuf {
        let k = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let k = match pass {
            Some(p) => k.encrypt(&mut rand::rng(), p).unwrap(),
            None => k,
        };
        let p = dir.join(name);
        std::fs::write(&p, k.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
        p
    }

    #[test]
    fn plain_and_encrypted_keys() {
        let d = TempDir::new("keys");
        let plain = write_key(d.path(), "id_ed25519", None);
        let enc = write_key(d.path(), "id_enc", Some("phrase de test"));
        let kf = read_key_file(&plain).unwrap();
        assert!(!kf.encrypted);
        assert!(kf.decode(None).is_ok());
        let kf = read_key_file(&enc).unwrap();
        assert!(kf.encrypted);
        assert!(matches!(kf.decode(None), Err(KeyError::Encrypted)));
        let bad = SecretString::from_str_copy("mauvaise");
        assert!(matches!(kf.decode(Some(&bad)), Err(KeyError::WrongPassphrase)));
        let good = SecretString::from_str_copy("phrase de test");
        assert!(kf.decode(Some(&good)).is_ok());
        assert_eq!(default_identity_files(d.path()), vec![plain]);
        // Le Debug ne montre jamais le contenu.
        assert!(!format!("{kf:?}").contains("BEGIN"));
    }

    /// V3 B1 : clés RSA (générées une fois par `ssh-keygen -t rsa -b 1024` dans
    /// le bac à sable, embarquées : la génération RSA n'existe plus ici).
    #[test]
    fn rsa_keys_refused_with_clear_message() {
        let d = TempDir::new("keys_rsa");
        let fixtures: [(&str, &str); 5] = [
            ("rsa_openssh", include_str!("../tests/fixtures/rsa_openssh")),
            ("rsa_openssh_enc", include_str!("../tests/fixtures/rsa_openssh_enc")),
            ("rsa_pem", include_str!("../tests/fixtures/rsa_pem")),
            ("rsa_pkcs8", include_str!("../tests/fixtures/rsa_pkcs8")),
            ("rsa_pkcs8_enc", include_str!("../tests/fixtures/rsa_pkcs8_enc")),
        ];
        for (name, text) in fixtures {
            let p = d.path().join(name);
            std::fs::write(&p, text).unwrap();
            match read_key_file(&p) {
                Err(KeyError::Rsa) => {}
                // PKCS#8 chiffré : l'algorithme n'est connu qu'après déchiffrement,
                // et le chiffrement produit par OpenSSH (PBKDF2-HMAC-SHA1) n'est
                // pas lu par russh : erreur propre, clé jamais utilisée.
                Ok(kf) if name == "rsa_pkcs8_enc" => {
                    assert!(kf.encrypted);
                    let pp = SecretString::from_str_copy("phrase de test");
                    assert!(kf.decode(Some(&pp)).is_err(), "{name}");
                    assert!(kf.decode(None).is_err(), "{name}");
                }
                other => panic!("{name} : {other:?}"),
            }
        }
        let msg = KeyError::Rsa.to_string();
        assert!(msg.contains("RSA non prise en charge") && msg.contains("ed25519"), "{msg}");
        // Clé par défaut `id_rsa` : listée (pour un refus explicite), puis refusée.
        std::fs::write(d.path().join("id_rsa"), fixtures[0].1).unwrap();
        let defaults = default_identity_files(d.path());
        assert_eq!(defaults, vec![d.path().join("id_rsa")]);
        assert!(matches!(read_key_file(&defaults[0]), Err(KeyError::Rsa)));
        // Une ed25519 reste acceptée.
        let ed = write_key(d.path(), "id_ed25519", None);
        assert!(read_key_file(&ed).unwrap().decode(None).is_ok());
    }

    #[test]
    fn rejects_putty_garbage_and_huge() {
        let d = TempDir::new("keys2");
        let p = d.path().join("k.ppk");
        std::fs::write(&p, "PuTTY-User-Key-File-3: ssh-ed25519\nEncryption: none\n").unwrap();
        assert!(matches!(read_key_file(&p), Err(KeyError::Putty)));
        std::fs::write(&p, [0xff, 0xfe, 0x00]).unwrap();
        assert!(matches!(read_key_file(&p), Err(KeyError::Invalid)));
        std::fs::write(&p, "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----\n")
            .unwrap();
        let kf = read_key_file(&p).unwrap();
        assert!(kf.decode(None).is_err());
        std::fs::write(&p, vec![b'a'; 300 * 1024]).unwrap();
        assert!(matches!(read_key_file(&p), Err(KeyError::Io(_))));
        assert!(matches!(read_key_file(&d.path().join("absent")), Err(KeyError::NotFound(_))));
    }
}
