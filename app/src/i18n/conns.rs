//! Textes de la zone « conns » (V5.2 D : une fonction par texte, français et anglais).

#[allow(unused_imports)]
use super::{lang, t, Lang};

pub fn tab_connecting() -> &'static str {
    t("Connexion en cours…", "Connecting…")
}
pub fn connecting_to(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Connexion à « {alias} »…"),
        Lang::EnUs => format!("Connecting to “{alias}”…"),
    }
}
/// 7.1.4 : vue refusée faute de place sur la connexion, rouverte ailleurs.
pub fn session_limit_reached(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!(
            "« {alias} » : limite de sessions du serveur atteinte sur cette connexion, vue ouverte sur une autre connexion de la session"
        ),
        Lang::EnUs => format!(
            "“{alias}”: the server's session limit is reached on this connection, view opened on another connection"
        ),
    }
}
pub fn config_warning(w: &str) -> String {
    match lang() {
        Lang::Fr => format!("Avertissement ssh_config : {w}"),
        Lang::EnUs => format!("ssh_config warning: {w}"),
    }
}
pub fn connection_closed() -> &'static str {
    t("Connexion fermée", "Connection closed")
}
pub fn connected(alias: &str, method: &str) -> String {
    match lang() {
        Lang::Fr => format!("Connecté à « {alias} » ({method})."),
        Lang::EnUs => format!("Connected to “{alias}” ({method})."),
    }
}
pub fn connect_failed_status(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Connexion à « {alias} » impossible."),
        Lang::EnUs => format!("Could not connect to “{alias}”."),
    }
}
pub fn connect_failed_title(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Connexion à « {alias} » impossible"),
        Lang::EnUs => format!("Could not connect to “{alias}”"),
    }
}
pub fn open_in_wt() -> &'static str {
    t("Ouvrir dans Windows Terminal", "Open in Windows Terminal")
}
pub fn reconnect_banner(msg: &str) -> String {
    match lang() {
        Lang::Fr => format!("{msg} — Reconnecter ?"),
        Lang::EnUs => format!("{msg} — Reconnect?"),
    }
}
pub fn unknown_host_title(host: &str) -> String {
    match lang() {
        Lang::Fr => format!("Hôte inconnu : {host}"),
        Lang::EnUs => format!("Unknown host: {host}"),
    }
}
pub fn unknown_host_text() -> &'static str {
    t(
        "La clé de cet hôte n'est pas encore connue. Vérifiez l'empreinte auprès de \
         l'administrateur du serveur avant d'accepter.",
        "This host's key is not known yet. Check the fingerprint with the server \
         administrator before accepting.",
    )
}
pub fn unknown_host_detail(algorithm: &str, fingerprint: &str) -> String {
    match lang() {
        Lang::Fr => format!("Type : {algorithm}\nEmpreinte : {fingerprint}"),
        Lang::EnUs => format!("Type: {algorithm}\nFingerprint: {fingerprint}"),
    }
}
pub fn accept_and_save() -> &'static str {
    t("Accepter et enregistrer", "Accept and save")
}
pub fn key_passphrase_title() -> &'static str {
    t("Passphrase de la clé", "Key passphrase")
}
pub fn passphrase_incorrect() -> &'static str {
    t("Passphrase incorrecte. ", "Incorrect passphrase. ")
}
pub fn passphrase_label() -> &'static str {
    t("Passphrase (non enregistrée)", "Passphrase (not saved)")
}
pub fn password_title(user: &str, host: &str) -> String {
    match lang() {
        Lang::Fr => format!("Mot de passe pour {user}@{host}"),
        Lang::EnUs => format!("Password for {user}@{host}"),
    }
}
pub fn password_refused() -> &'static str {
    t("Mot de passe refusé, réessayez.", "Password refused, try again.")
}
pub fn password_label() -> &'static str {
    t("Mot de passe (non enregistré)", "Password (not saved)")
}
pub fn server_message(first: &str) -> String {
    match lang() {
        Lang::Fr => format!("Message du serveur : {first}"),
        Lang::EnUs => format!("Server message: {first}"),
    }
}
pub fn without_stored() -> &'static str {
    t("Sans passphrase stockée", "Without saved passphrase")
}
pub fn verify_title() -> &'static str {
    t("Vérification de votre identité requise", "Identity verification required")
}
pub fn verify_text(message: &str) -> String {
    match lang() {
        Lang::Fr => format!(
            "{message}\nLa passphrase enregistrée ne sera déchiffrée qu'après vérification. \
             « Sans passphrase stockée » : elle vous sera demandée (non enregistrée)."
        ),
        Lang::EnUs => format!(
            "{message}\nThe saved passphrase is decrypted only after verification. \
             “Without saved passphrase”: you will be asked for it (not saved)."
        ),
    }
}

/// 7.1.1 (audit R2-2) : titre FIXE des invites keyboard-interactive (jamais le
/// titre choisi par le serveur, qui pourrait imiter une invite locale).
pub fn kbd_title() -> &'static str {
    t("Question du serveur distant", "Remote server prompt")
}
/// Texte d'une invite keyboard-interactive : provenance, puis le titre et les
/// instructions du serveur (déjà nettoyés), dans le CORPS du dialogue.
pub fn kbd_text(name: &str, instructions: &str) -> String {
    let mut s = String::from(t(
        "Le serveur demande la réponse ci-dessous ; elle lui sera ENVOYÉE (ce n'est pas une invite de Sentier).",
        "The server asks for the answer below; it will be SENT to the server (this is not a Sentier prompt).",
    ));
    for part in [name.trim(), instructions.trim()] {
        if !part.is_empty() {
            s.push_str("\n\n");
            s.push_str(part);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 7.1.1 (audit R2-2) : un serveur qui se fait passer pour l'invite locale
    /// de passphrase ne choisit plus le titre (avant : `name` = titre, tel quel).
    #[test]
    fn v711_kbd_prompt_cannot_spoof_local_title() {
        let spoof = key_passphrase_title();
        assert_ne!(kbd_title(), spoof);
        let text = kbd_text(spoof, "%USERPROFILE%\\.ssh\\id_ed25519");
        assert!(text.starts_with("Le serveur demande"), "{text}");
        assert!(text.contains(spoof) && text.contains("id_ed25519"));
        assert_eq!(kbd_text("", " "), kbd_text(" ", ""), "parties vides omises");
        super::super::actions::tests::english(|| {
            assert_eq!(kbd_title(), "Remote server prompt");
            assert!(kbd_text("x", "").starts_with("The server asks"));
        });
    }

    #[test]
    fn english_texts() {
        super::super::actions::tests::english(|| {
            assert_eq!(connected("web", "key id"), "Connected to “web” (key id).");
            assert_eq!(unknown_host_detail("ed25519", "SHA256:x"), "Type: ed25519\nFingerprint: SHA256:x");
            assert!(unknown_host_text().contains("with the server administrator before"));
        });
        assert!(unknown_host_text().contains("auprès de l'administrateur du serveur"));
        assert_eq!(connect_failed_status("a"), "Connexion à « a » impossible.");
    }
}
