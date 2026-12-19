//! 7.1.3 : algorithmes négociés d'une connexion et comparaison avec ceux que
//! Sentier accepte (onglet « Connexion SSH » des Réglages et détail de
//! l'indicateur de la barre d'état). Seuls des NOMS publics sont lus (aucun
//! secret) ; fonctions pures, sans réseau.

use russh::keys::Algorithm;
use russh::Preferred;

use crate::sanitize::clean_display;

/// Longueur maximale d'un nom d'algorithme affiché (octets).
pub const MAX_ALGO_NAME_BYTES: usize = 64;

/// Famille d'algorithmes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Kex,
    HostKey,
    Cipher,
    Mac,
}

/// Algorithmes négociés au DERNIER échange de clés (rééchange compris).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Negotiated {
    pub kex: String,
    pub host_key: String,
    pub cipher: String,
    /// Intégrité client → serveur, puis serveur → client.
    pub mac_c2s: String,
    pub mac_s2c: String,
}

impl Negotiated {
    /// Depuis les noms négociés par russh (bornés et nettoyés).
    #[must_use]
    pub fn from_names(n: &russh::Names) -> Self {
        Self {
            kex: bounded(n.kex.as_ref()),
            host_key: bounded(n.key.as_str()),
            cipher: bounded(n.cipher.as_ref()),
            mac_c2s: bounded(n.client_mac.as_ref()),
            mac_s2c: bounded(n.server_mac.as_ref()),
        }
    }
}

/// Clé d'hôte : déjà dans `known_hosts`, ou acceptée à CETTE connexion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKeyTrust {
    Known,
    AddedNow,
}

/// Méthode d'authentification qui a réussi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthKind {
    /// Aucune authentification demandée par le serveur.
    None,
    KeyFile,
    Agent,
    Password,
    KeyboardInteractive,
}

/// Méthodes que Sentier essaie, dans son ordre.
pub const AUTH_ORDER: [AuthKind; 4] =
    [AuthKind::KeyFile, AuthKind::Agent, AuthKind::Password, AuthKind::KeyboardInteractive];

/// Trait qualitatif d'un algorithme (affiché à côté de son nom).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trait {
    /// Échange hybride ML-KEM-768 + X25519 (résiste à un futur ordinateur quantique).
    PostQuantumHybrid,
    /// Courbe elliptique (X25519, NIST).
    EllipticCurve,
    /// Diffie-Hellman sur un corps fini.
    FiniteFieldDh,
    /// Chiffrement authentifié (intégrité incluse).
    Aead,
    /// Chiffrement en mode compteur (intégrité par un MAC séparé).
    CounterMode,
    /// MAC calculé sur le message chiffré (« encrypt-then-MAC »).
    EncryptThenMac,
    /// MAC calculé sur le message en clair.
    MacThenEncrypt,
    Ed25519,
    Ecdsa,
    Other,
}

/// Ligne de comparaison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub used: bool,
    pub trait_: Trait,
}

/// Détail d'une connexion (cible, puis sauts ProxyJump dans l'ordre).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnInfo {
    pub alias: String,
    pub negotiated: Option<Negotiated>,
    pub host_key_fingerprint: String,
    pub host_key_trust: Option<HostKeyTrust>,
    pub auth: AuthKind,
    /// État post-quantique de TOUTE la chaîne (voir `Connection::post_quantum`).
    pub post_quantum: Option<bool>,
    pub hops: Vec<HopInfo>,
}

/// Saut ProxyJump.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HopInfo {
    pub alias: String,
    pub negotiated: Option<Negotiated>,
}

fn bounded(s: &str) -> String {
    clean_display(s, MAX_ALGO_NAME_BYTES)
}

/// Clés d'hôte acceptées : ed25519 et ECDSA (V3 : aucun RSA, RUSTSEC-2023-0071).
#[must_use]
pub fn host_key_algorithms() -> Vec<Algorithm> {
    Preferred::DEFAULT.key.iter().filter(|a| !matches!(a, Algorithm::Rsa { .. })).cloned().collect()
}

/// Noms acceptés pour une famille, dans l'ordre de préférence de Sentier (sans
/// les pseudo-algorithmes d'extension de l'échange de clés).
#[must_use]
pub fn accepted(f: Family) -> Vec<String> {
    let p = Preferred::DEFAULT;
    match f {
        Family::Kex => p
            .kex
            .iter()
            .map(|k| k.as_ref())
            .filter(|k| !k.starts_with("ext-info-") && !k.starts_with("kex-strict-"))
            .map(str::to_owned)
            .collect(),
        Family::HostKey => host_key_algorithms().iter().map(|a| a.as_str().to_owned()).collect(),
        Family::Cipher => names(&p.cipher),
        Family::Mac => names(&p.mac),
    }
}

fn names<T: AsRef<str>>(list: &[T]) -> Vec<String> {
    list.iter().map(|x| x.as_ref().to_owned()).collect()
}

/// Trait d'un algorithme (nom exact ; inconnu → `Other`).
#[must_use]
pub fn trait_of(f: Family, name: &str) -> Trait {
    match f {
        Family::Kex if crate::ssh::is_post_quantum_kex(name) => Trait::PostQuantumHybrid,
        Family::Kex if name.starts_with("curve25519") || name.starts_with("ecdh-") => Trait::EllipticCurve,
        Family::Kex if name.starts_with("diffie-hellman-") => Trait::FiniteFieldDh,
        Family::HostKey if name == "ssh-ed25519" => Trait::Ed25519,
        Family::HostKey if name.starts_with("ecdsa-sha2-") => Trait::Ecdsa,
        Family::Cipher if is_aead(name) => Trait::Aead,
        Family::Cipher if name.ends_with("-ctr") => Trait::CounterMode,
        Family::Mac if name.starts_with("hmac-") && name.ends_with("-etm@openssh.com") => {
            Trait::EncryptThenMac
        }
        Family::Mac if name.starts_with("hmac-") => Trait::MacThenEncrypt,
        _ => Trait::Other,
    }
}

/// Chiffrement authentifié : le MAC négocié n'est alors pas utilisé.
#[must_use]
pub fn is_aead(cipher: &str) -> bool {
    matches!(cipher, "chacha20-poly1305@openssh.com" | "aes256-gcm@openssh.com" | "aes128-gcm@openssh.com")
}

/// Comparaison : l'algorithme utilisé EN PREMIER (marqué), puis les autres
/// acceptés dans l'ordre de préférence. Un nom utilisé absent de la liste
/// (impossible avec russh, qui choisit dans la liste de Sentier) est quand même
/// montré en premier, borné et nettoyé ; vide = aucun.
#[must_use]
pub fn compare(f: Family, used: Option<&str>) -> Vec<Row> {
    let used = used.map(bounded).filter(|u| !u.is_empty());
    let mut rows: Vec<Row> = Vec::new();
    if let Some(u) = &used {
        rows.push(Row { name: u.clone(), used: true, trait_: trait_of(f, u) });
    }
    for name in accepted(f) {
        if used.as_deref() != Some(name.as_str()) {
            let trait_ = trait_of(f, &name);
            rows.push(Row { name, used: false, trait_ });
        }
    }
    rows
}

/// Méthodes d'authentification : celle utilisée EN PREMIER, puis les autres
/// dans l'ordre d'essai de Sentier (`None` : aucune utilisée).
#[must_use]
pub fn compare_auth(used: AuthKind) -> Vec<(AuthKind, bool)> {
    let mut out = vec![(used, true)];
    out.extend(AUTH_ORDER.iter().filter(|k| **k != used).map(|k| (*k, false)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v713_accepted_lists_are_safe() {
        let kex = accepted(Family::Kex);
        assert_eq!(kex.first().map(String::as_str), Some("mlkem768x25519-sha256"), "post-quantique en tête");
        assert!(kex.iter().all(|k| !k.starts_with("ext-info") && !k.starts_with("kex-strict")));
        assert!(kex.iter().all(|k| !k.contains("sha1")), "aucun échange SHA-1");
        let hk = accepted(Family::HostKey);
        assert_eq!(hk.first().map(String::as_str), Some("ssh-ed25519"));
        assert!(hk.iter().all(|k| !k.contains("rsa")), "aucun RSA (RUSTSEC-2023-0071)");
        let ciphers = accepted(Family::Cipher);
        assert!(ciphers.iter().all(|c| !c.contains("cbc") && c != "none" && !c.contains("3des")));
        let macs = accepted(Family::Mac);
        assert!(!macs.is_empty() && macs.iter().all(|m| !m.contains("sha1") && m != "none"));
        for f in [Family::Kex, Family::HostKey, Family::Cipher, Family::Mac] {
            for n in accepted(f) {
                assert!(n.len() <= MAX_ALGO_NAME_BYTES, "{n}");
                assert_ne!(trait_of(f, &n), Trait::Other, "{n} : trait connu");
            }
        }
    }

    #[test]
    fn v713_traits() {
        assert_eq!(trait_of(Family::Kex, "mlkem768x25519-sha256"), Trait::PostQuantumHybrid);
        assert_eq!(trait_of(Family::Kex, "curve25519-sha256"), Trait::EllipticCurve);
        assert_eq!(trait_of(Family::Kex, "diffie-hellman-group16-sha512"), Trait::FiniteFieldDh);
        assert_eq!(trait_of(Family::Cipher, "chacha20-poly1305@openssh.com"), Trait::Aead);
        assert_eq!(trait_of(Family::Cipher, "aes128-ctr"), Trait::CounterMode);
        assert_eq!(trait_of(Family::Mac, "hmac-sha2-256-etm@openssh.com"), Trait::EncryptThenMac);
        assert_eq!(trait_of(Family::Mac, "hmac-sha2-256"), Trait::MacThenEncrypt);
        assert_eq!(trait_of(Family::HostKey, "ecdsa-sha2-nistp256"), Trait::Ecdsa);
        // Casse exacte : rien n'est « post-quantique » par ressemblance.
        assert_eq!(trait_of(Family::Kex, "MLKEM768X25519-SHA256"), Trait::Other);
        assert_eq!(trait_of(Family::Cipher, ""), Trait::Other);
        assert!(is_aead("aes256-gcm@openssh.com") && !is_aead("aes256-ctr"));
    }

    #[test]
    fn v713_compare_used_first_once() {
        let rows = compare(Family::Kex, Some("curve25519-sha256"));
        assert_eq!(rows.first().map(|r| (r.name.as_str(), r.used)), Some(("curve25519-sha256", true)));
        assert_eq!(rows.iter().filter(|r| r.name == "curve25519-sha256").count(), 1, "pas de doublon");
        assert_eq!(rows.iter().filter(|r| r.used).count(), 1);
        assert_eq!(rows.len(), accepted(Family::Kex).len());
        // Aucun utilisé : la liste seule, dans l'ordre de préférence.
        let none = compare(Family::Cipher, None);
        assert!(none.iter().all(|r| !r.used));
        assert_eq!(none.iter().map(|r| r.name.clone()).collect::<Vec<_>>(), accepted(Family::Cipher));
        assert_eq!(compare(Family::Cipher, Some("")), none, "vide = aucun");
    }

    /// Nom hostile (impossible en pratique) : borné, nettoyé, jamais dupliqué.
    #[test]
    fn v713_compare_hostile_name_bounded() {
        let hostile = format!("evil\u{1b}[2J\u{202e}{}", "x".repeat(500));
        let rows = compare(Family::Mac, Some(&hostile));
        let first = rows.first().unwrap();
        assert!(first.used && first.name.len() <= MAX_ALGO_NAME_BYTES);
        assert!(!first.name.contains('\u{1b}') && !first.name.contains('\u{202e}'));
        assert_eq!(first.trait_, Trait::Other);
        assert_eq!(rows.len(), accepted(Family::Mac).len() + 1);
    }

    #[test]
    fn v713_compare_auth() {
        let rows = compare_auth(AuthKind::Agent);
        assert_eq!(rows.first(), Some(&(AuthKind::Agent, true)));
        assert_eq!(rows.len(), AUTH_ORDER.len());
        assert_eq!(rows.iter().filter(|(_, u)| *u).count(), 1);
        let none = compare_auth(AuthKind::None);
        assert_eq!(none.first(), Some(&(AuthKind::None, true)));
        assert_eq!(none.len(), AUTH_ORDER.len() + 1);
    }
}
