//! 7.1.3 : onglet « Connexion SSH » des Réglages et détail de l'indicateur de
//! la barre d'état.

use super::{lang, t, Lang};
use sshclient_core::ssh::algos::{AuthKind, HostKeyTrust, Trait};

pub fn kex_title() -> &'static str {
    t("Échange de clés", "Key exchange")
}
pub fn cipher_title() -> &'static str {
    t("Chiffrement et intégrité", "Encryption and integrity")
}
pub fn host_key_title() -> &'static str {
    t("Clé d'hôte du serveur", "Server host key")
}
pub fn auth_title() -> &'static str {
    t("Authentification", "Authentication")
}

/// Titre d'un saut ProxyJump (`n` à partir de 1).
pub fn hop_title(n: usize, alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Saut ProxyJump {n} : {alias}"),
        Lang::EnUs => format!("ProxyJump hop {n}: {alias}"),
    }
}

/// Résumé en tête de l'onglet.
pub fn summary(alias: Option<&str>, post_quantum: Option<bool>) -> String {
    match (alias, post_quantum) {
        (None, _) => t(
            "Aucune session SSH active dans l'onglet courant : voici les algorithmes que Sentier accepte, dans son ordre de préférence.",
            "No live SSH session in the current tab: here are the algorithms Sentier accepts, in its order of preference.",
        )
        .into(),
        (Some(a), Some(true)) => match lang() {
            Lang::Fr => format!("Session « {a} » : échange de clés post-quantique sur toute la chaîne."),
            Lang::EnUs => format!("Session “{a}”: post-quantum key exchange across the whole chain."),
        },
        (Some(a), _) => match lang() {
            Lang::Fr => format!("Session « {a} » : échange de clés classique (au moins une étape de la chaîne)."),
            Lang::EnUs => format!("Session “{a}”: classic key exchange (at least one step of the chain)."),
        },
    }
}

pub fn used_label() -> &'static str {
    t("Utilisé", "In use")
}
/// « Utilisé : nom ».
pub fn used_line(name: &str) -> String {
    match lang() {
        Lang::Fr => format!("Utilisé : {name}"),
        Lang::EnUs => format!("In use: {name}"),
    }
}
pub fn none_used() -> &'static str {
    t("Aucun (pas de session active)", "None (no live session)")
}
pub fn others_label() -> &'static str {
    t("Autres acceptés :", "Others accepted:")
}
pub fn mac_label() -> &'static str {
    t("Intégrité (MAC) acceptée :", "Integrity (MAC) accepted:")
}

/// Intégrité : incluse (AEAD) ou MAC négocié (deux sens).
pub fn integrity(aead: bool, c2s: &str, s2c: &str) -> String {
    if aead {
        return t(
            "Intégrité incluse dans le chiffrement (AEAD).",
            "Integrity built into the encryption (AEAD).",
        )
        .into();
    }
    if c2s == s2c {
        match lang() {
            Lang::Fr => format!("Intégrité : {c2s}"),
            Lang::EnUs => format!("Integrity: {c2s}"),
        }
    } else {
        match lang() {
            Lang::Fr => format!("Intégrité : {c2s} (vers le serveur), {s2c} (vers Sentier)"),
            Lang::EnUs => format!("Integrity: {c2s} (to the server), {s2c} (to Sentier)"),
        }
    }
}

pub fn trait_label(x: Trait) -> &'static str {
    match x {
        Trait::PostQuantumHybrid => {
            t("post-quantique hybride (ML-KEM-768 + X25519)", "hybrid post-quantum (ML-KEM-768 + X25519)")
        }
        Trait::EllipticCurve => t("classique, courbe elliptique", "classic, elliptic curve"),
        Trait::FiniteFieldDh => t("classique, Diffie-Hellman", "classic, Diffie-Hellman"),
        Trait::Aead => t("chiffrement authentifié", "authenticated encryption"),
        Trait::CounterMode => t("mode compteur, MAC séparé", "counter mode, separate MAC"),
        Trait::EncryptThenMac => t("MAC après chiffrement", "encrypt-then-MAC"),
        Trait::MacThenEncrypt => t("MAC avant chiffrement", "MAC-then-encrypt"),
        Trait::Ed25519 => t("Ed25519", "Ed25519"),
        Trait::Ecdsa => t("ECDSA (courbe NIST)", "ECDSA (NIST curve)"),
        Trait::Other => t("inconnu", "unknown"),
    }
}

pub fn trust(x: Option<HostKeyTrust>) -> &'static str {
    match x {
        Some(HostKeyTrust::Known) => t("déjà connue (known_hosts)", "already known (known_hosts)"),
        Some(HostKeyTrust::AddedNow) => {
            t("acceptée à cette connexion (première fois)", "accepted at this connection (first time)")
        }
        None => t("état inconnu", "unknown state"),
    }
}

/// Empreinte publique de la clé d'hôte et son état.
pub fn fingerprint(fp: &str, trust: &str) -> String {
    match lang() {
        Lang::Fr => format!("Empreinte : {fp} — {trust}"),
        Lang::EnUs => format!("Fingerprint: {fp} — {trust}"),
    }
}

pub fn auth_label(x: AuthKind) -> &'static str {
    match x {
        AuthKind::None => t("aucune (le serveur n'en a pas demandé)", "none (the server asked for none)"),
        AuthKind::KeyFile => t("clé (fichier IdentityFile)", "key (IdentityFile)"),
        AuthKind::Agent => t("clé de l'agent SSH", "SSH agent key"),
        AuthKind::Password => t("mot de passe", "password"),
        AuthKind::KeyboardInteractive => {
            t("questions du serveur (keyboard-interactive)", "server prompts (keyboard-interactive)")
        }
    }
}

pub fn auth_trait(x: AuthKind) -> &'static str {
    match x {
        AuthKind::KeyFile | AuthKind::Agent => {
            t("clé privée jamais envoyée au serveur", "private key never sent to the server")
        }
        AuthKind::Password | AuthKind::KeyboardInteractive => {
            t("secret envoyé au serveur (chiffré)", "secret sent to the server (encrypted)")
        }
        AuthKind::None => t("aucune preuve d'identité", "no proof of identity"),
    }
}

/// Ligne « nom — trait ».
pub fn line(name: &str, what: &str) -> String {
    format!("{name} — {what}")
}

// ── Détail ouvert depuis la barre d'état ──

pub fn detail_title() -> &'static str {
    t("Sécurité de la connexion SSH", "SSH connection security")
}
pub fn compare_button() -> &'static str {
    t("Comparer dans les Réglages", "Compare in Settings")
}
pub fn close_button() -> &'static str {
    t("Fermer", "Close")
}
