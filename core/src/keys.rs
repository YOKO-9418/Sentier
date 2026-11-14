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
    #[error("clé introuvable : {0}")]
    NotFound(String),
    #[error("lecture de la clé impossible ({0})")]
    Io(String),
    #[error("format PuTTY (.ppk) non pris en charge : convertissez la clé au format OpenSSH")]
    Putty,
    #[error("la clé est chiffrée : passphrase requise")]
    Encrypted,
    #[error("passphrase incorrecte ou clé illisible")]
    WrongPassphrase,
    #[error("format de clé non reconnu")]
    Invalid,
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

fn detect_encrypted(text: &str) -> bool {
    if text.contains("-----BEGIN OPENSSH PRIVATE KEY-----") {
        // En cas d'échec d'analyse, on considère « chiffrée » : la tentative
        // de déchiffrement donnera l'erreur exacte.
        return russh::keys::ssh_key::PrivateKey::from_openssh(text)
            .map(|k| k.is_encrypted())
            .unwrap_or(true);
    }
    text.contains("ENCRYPTED")
}

/// Lit une clé (taille bornée), refuse le format PuTTY.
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
    let encrypted = detect_encrypted(&text);
    Ok(KeyFile { path: path.to_path_buf(), text, encrypted })
}

impl KeyFile {
    /// Décode la clé (avec la passphrase si elle est chiffrée).
    pub fn decode(&self, passphrase: Option<&SecretString>) -> Result<PrivateKey, KeyError> {
        if is_putty(&self.text) {
            return Err(KeyError::Putty);
        }
        match (self.encrypted, passphrase) {
            (true, None) => Err(KeyError::Encrypted),
            (true, Some(p)) => russh::keys::decode_secret_key(&self.text, Some(p.expose()))
                .map_err(|_| KeyError::WrongPassphrase),
            (false, _) => russh::keys::decode_secret_key(&self.text, None).map_err(|e| match e {
                russh::keys::Error::KeyIsEncrypted => KeyError::Encrypted,
                _ => KeyError::Invalid,
            }),
        }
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
