//! Textes de la zone « sessions » (V5.2 D : une fonction par texte, français et anglais).

#[allow(unused_imports)]
use super::{lang, t, Lang};

pub fn config_unreadable() -> &'static str {
    t("Configuration SSH illisible", "Unreadable SSH configuration")
}
pub fn pick_private_key() -> &'static str {
    t("Choisir la clé privée (format OpenSSH)", "Choose the private key (OpenSSH format)")
}
pub fn port_invalid() -> &'static str {
    t("Port invalide (1 à 65535).", "Invalid port (1 to 65535).")
}
pub fn passphrase_needs_key() -> &'static str {
    t("Une passphrase nécessite une clé (IdentityFile).", "A passphrase requires a key (IdentityFile).")
}
pub fn delete_title(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Supprimer la session « {alias} » ?"),
        Lang::EnUs => format!("Delete session “{alias}”?"),
    }
}
pub fn delete_text() -> &'static str {
    t(
        "Le bloc Host est retiré du fichier config (une sauvegarde horodatée est créée). \
         La passphrase de la clé n'est supprimée que si aucune autre session ne l'utilise.",
        "The Host block is removed from the config file (a timestamped backup is created). \
         The key passphrase is deleted only if no other session uses it.",
    )
}
pub fn delete_failed() -> &'static str {
    t("Suppression impossible", "Could not delete")
}
/// Ligne « directive : valeur » des détails (noms de directives inchangés).
pub fn detail_line(key: &str, value: &str) -> String {
    match lang() {
        Lang::Fr => format!("{key} : {value}\n"),
        Lang::EnUs => format!("{key}: {value}\n"),
    }
}
pub fn proxy_jump_hops(jump: &str, hops: &str) -> String {
    match lang() {
        Lang::Fr => format!("ProxyJump : {jump}\n  sauts : {hops}\n"),
        Lang::EnUs => format!("ProxyJump: {jump}\n  hops: {hops}\n"),
    }
}
pub fn proxy_command(cmd: &str) -> String {
    match lang() {
        Lang::Fr => format!("ProxyCommand : {cmd} (non pris en charge : Ouvrir dans Windows Terminal)\n"),
        Lang::EnUs => format!("ProxyCommand: {cmd} (not supported: Open in Windows Terminal)\n"),
    }
}
pub fn ignored_directives(list: &str) -> String {
    match lang() {
        Lang::Fr => format!("Directives ignorées : {list}"),
        Lang::EnUs => format!("Ignored directives: {list}"),
    }
}
pub fn session_title(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Session « {alias} »"),
        Lang::EnUs => format!("Session “{alias}”"),
    }
}
pub fn resolve_failed() -> &'static str {
    t("Résolution impossible", "Could not resolve")
}
pub fn alias_unsupported() -> &'static str {
    t("Alias non pris en charge.", "Alias not supported.")
}
pub fn opened_in_wt(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Session « {alias} » ouverte dans Windows Terminal."),
        Lang::EnUs => format!("Session “{alias}” opened in Windows Terminal."),
    }
}
pub fn wt_not_found() -> &'static str {
    t("Windows Terminal introuvable", "Windows Terminal not found")
}
pub fn key_path_refused() -> &'static str {
    t(
        "Chemin de clé refusé (chemin réseau ou hors du profil) : copiez la clé sur ce poste.",
        "Key path refused (network path or outside the profile): copy the key to this computer.",
    )
}
pub fn key_file_not_found() -> &'static str {
    t("Fichier de clé introuvable.", "Key file not found.")
}
pub fn locked_passphrase() -> &'static str {
    t("Mode verrouillé : passphrase non modifiable.", "Locked mode: passphrase cannot be changed.")
}
pub fn saved_with_backup(alias: &str, backup: &str) -> String {
    match lang() {
        Lang::Fr => format!("Session « {alias} » enregistrée (sauvegarde {backup})."),
        Lang::EnUs => format!("Session “{alias}” saved (backup {backup})."),
    }
}
pub fn saved(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Session « {alias} » enregistrée."),
        Lang::EnUs => format!("Session “{alias}” saved."),
    }
}
pub fn warning(e: &str) -> String {
    match lang() {
        Lang::Fr => format!(" Attention : {e}"),
        Lang::EnUs => format!(" Warning: {e}"),
    }
}
pub fn config_saved_but_passphrase(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("Config enregistrée, mais passphrase : {e}"),
        Lang::EnUs => format!("Config saved, but passphrase: {e}"),
    }
}
pub fn passphrase_saved() -> &'static str {
    t(" Passphrase chiffrée enregistrée.", " Encrypted passphrase saved.")
}
pub fn passphrase_forgotten() -> &'static str {
    t(" Passphrase oubliée.", " Passphrase forgotten.")
}
pub fn deleted(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Session « {alias} » supprimée."),
        Lang::EnUs => format!("Session “{alias}” deleted."),
    }
}
pub fn passphrase_deleted() -> &'static str {
    t(" Passphrase associée supprimée.", " Associated passphrase deleted.")
}
pub fn metadata(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("métadonnées : {e}"),
        Lang::EnUs => format!("metadata: {e}"),
    }
}
pub fn meta_not_saved(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("meta.json non enregistré : {e}"),
        Lang::EnUs => format!("meta.json not saved: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_texts() {
        super::super::actions::tests::english(|| {
            assert_eq!(detail_line("Port", "22"), "Port: 22\n");
            assert_eq!(saved("web"), "Session “web” saved.");
            assert_eq!(proxy_jump_hops("a", "b"), "ProxyJump: a\n  hops: b\n");
            assert!(delete_text().contains("(a timestamped backup is created). The key"));
        });
        assert_eq!(detail_line("Port", "22"), "Port : 22\n");
        assert!(delete_text().contains("est créée). La passphrase"));
    }
}
