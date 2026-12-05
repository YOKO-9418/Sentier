//! Empreinte de `Cargo.lock` inscrite dans `THIRD-PARTY-NOTICES.txt` (généré par
//! `examples/third_party_notices.rs`) : le test `third_party_notices` échoue tant que
//! le fichier d'avis n'a pas été régénéré après une modification des dépendances.
//! Aucun usage à l'exécution de l'application.

/// Ligne d'empreinte écrite dans le fichier d'avis et cherchée par le test.
pub const FINGERPRINT_PREFIX: &str = "Empreinte de Cargo.lock : ";

/// FNV-1a 64 bits du contenu, retours chariot ignorés (copie CRLF ou LF : même
/// empreinte). Détecte un changement, ne protège pas contre une falsification.
#[must_use]
pub fn lock_fingerprint(lock: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in lock.bytes().filter(|b| *b != b'\r') {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("fnv1a64:{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::lock_fingerprint;

    #[test]
    fn fingerprint_ignores_crlf_and_detects_changes() {
        let a = lock_fingerprint("[[package]]\nname = \"a\"\nversion = \"1.0.0\"\n");
        assert_eq!(a, lock_fingerprint("[[package]]\r\nname = \"a\"\r\nversion = \"1.0.0\"\r\n"));
        // Négatifs : une version, un nom ou un ajout changent l'empreinte.
        assert_ne!(a, lock_fingerprint("[[package]]\nname = \"a\"\nversion = \"1.0.1\"\n"));
        assert_ne!(a, lock_fingerprint("[[package]]\nname = \"b\"\nversion = \"1.0.0\"\n"));
        assert_ne!(a, lock_fingerprint("[[package]]\nname = \"a\"\nversion = \"1.0.0\"\n\n"));
        assert_eq!(lock_fingerprint(""), "fnv1a64:cbf29ce484222325");
    }
}
