//! Enveloppes de secrets : effacées à la destruction, jamais affichées.
//!
//! Volontairement sans `Clone` : un secret ne se duplique pas par mégarde.
//! `Debug` est masqué pour qu'un secret ne puisse pas fuiter dans un message
//! d'erreur ou un journal.

use std::fmt;
use zeroize::{Zeroize, Zeroizing};

/// Texte secret (passphrase, mot de passe, réponse d'invite).
pub struct SecretString(Zeroizing<String>);

impl SecretString {
    /// Prend possession de la chaîne (aucune copie).
    pub fn new(s: String) -> Self {
        Self(Zeroizing::new(s))
    }

    /// Copie depuis une tranche (la source reste à la charge de l'appelant).
    pub fn from_str_copy(s: &str) -> Self {
        Self(Zeroizing::new(s.to_owned()))
    }

    pub fn expose(&self) -> &str {
        self.0.as_str()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Duplication explicite et volontaire (ex. : transmission à une API qui
    /// prend possession de la chaîne). La copie est elle aussi effaçable.
    pub fn duplicate(&self) -> Self {
        Self::from_str_copy(self.expose())
    }

    /// Construit depuis des octets UTF-8 ; les octets source sont effacés.
    pub fn from_utf8(mut bytes: Vec<u8>) -> Option<Self> {
        match String::from_utf8(std::mem::take(&mut bytes)) {
            Ok(s) => Some(Self::new(s)),
            Err(e) => {
                let mut v = e.into_bytes();
                v.zeroize();
                None
            }
        }
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString(***)")
    }
}

/// Octets secrets (résultat de déchiffrement DPAPI, etc.).
pub struct SecretBytes(Zeroizing<Vec<u8>>);

impl SecretBytes {
    pub fn new(v: Vec<u8>) -> Self {
        Self(Zeroizing::new(v))
    }

    pub fn expose(&self) -> &[u8] {
        self.0.as_slice()
    }

    /// Décode de l'UTF-16LE (format historique de l'outil PowerShell) vers
    /// une chaîne secrète. Retourne `None` si les octets sont invalides.
    pub fn utf16le_to_secret_string(&self) -> Option<SecretString> {
        let b = self.expose();
        if b.len() % 2 != 0 {
            return None;
        }
        let mut units: Zeroizing<Vec<u16>> = Zeroizing::new(Vec::with_capacity(b.len() / 2));
        for pair in b.chunks_exact(2) {
            if let [lo, hi] = pair {
                units.push(u16::from_le_bytes([*lo, *hi]));
            }
        }
        // Capacité maximale d'avance (≤ 3 octets UTF-8 par unité UTF-16) :
        // aucune réallocation, donc aucune copie non effacée.
        let mut out = Zeroizing::new(String::with_capacity(units.len().saturating_mul(3)));
        for c in char::decode_utf16(units.iter().copied()) {
            out.push(c.ok()?);
        }
        Some(SecretString(out))
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretBytes({} octets, ***)", self.0.len())
    }
}

/// Encode une chaîne secrète en UTF-16LE dans un tampon effaçable.
pub fn secret_to_utf16le(s: &SecretString) -> Zeroizing<Vec<u8>> {
    let mut out = Zeroizing::new(Vec::with_capacity(s.len().saturating_mul(2)));
    for u in s.expose().encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_is_masked() {
        let s = SecretString::from_str_copy("motdepasse-test-XYZ");
        let d = format!("{s:?}");
        assert!(!d.contains("XYZ"));
        let b = SecretBytes::new(b"secret-bytes-XYZ".to_vec());
        assert!(!format!("{b:?}").contains("XYZ"));
    }

    #[test]
    fn utf16_roundtrip() {
        let s = SecretString::from_str_copy("pâss€");
        let enc = secret_to_utf16le(&s);
        let back = SecretBytes::new(enc.to_vec()).utf16le_to_secret_string();
        assert_eq!(back.map(|x| x.expose().to_owned()), Some("pâss€".to_owned()));
        assert!(SecretBytes::new(vec![1, 2, 3]).utf16le_to_secret_string().is_none());
        // Surrogate isolé : refusé.
        assert!(SecretBytes::new(vec![0x00, 0xD8]).utf16le_to_secret_string().is_none());
    }

    #[test]
    fn invalid_utf8_rejected() {
        assert!(SecretString::from_utf8(vec![0xff, 0xfe]).is_none());
        assert!(SecretString::from_utf8(b"ok".to_vec()).is_some());
    }
}
