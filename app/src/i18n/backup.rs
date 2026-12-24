//! Textes de la zone « backup » (V5.2 D : une fonction par texte, français et anglais).

#[allow(unused_imports)]
use super::{fr, lang, t, Lang};
use sshclient_core::display::plural;

fn n64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

pub fn action_unreadable() -> &'static str {
    t("action illisible", "unreadable action")
}
pub fn tunnel_unreadable() -> &'static str {
    t("tunnel illisible", "unreadable tunnel")
}
/// Élément invalide sans nom (numéro à partir de 1).
pub fn action_n(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("action {n}"),
        Lang::EnUs => format!("action {n}"),
    }
}
pub fn tunnel_n(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("tunnel {n}"),
        Lang::EnUs => format!("tunnel {n}"),
    }
}
pub fn key_path_invalid() -> &'static str {
    t("chemin de clé invalide", "invalid key path")
}
pub fn key_path(reason: &str) -> String {
    match lang() {
        Lang::Fr => format!("chemin de clé : {reason}"),
        Lang::EnUs => format!("key path: {reason}"),
    }
}
pub fn passphrase_bad() -> &'static str {
    t("passphrase vide ou trop longue", "passphrase empty or too long")
}
pub fn passphrase_of(key: &str) -> String {
    match lang() {
        Lang::Fr => format!("passphrase de {key}"),
        Lang::EnUs => format!("passphrase for {key}"),
    }
}
pub fn item_shortcuts() -> &'static str {
    t("raccourcis clavier", "keyboard shortcuts")
}
pub fn item_settings() -> &'static str {
    t("réglages (sans position de fenêtre)", "settings (without window position)")
}
pub fn session_refused(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("session « {alias} » refusée"),
        Lang::EnUs => format!("session “{alias}” refused"),
    }
}
pub fn report_sessions(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("{n} {}", fr(n64(n), "session", "sessions")),
        Lang::EnUs => format!("{n} {}", plural(Lang::EnUs, n64(n), "session", "sessions")),
    }
}
pub fn report_actions(n: usize) -> String {
    match lang() {
        Lang::Fr => {
            format!("{n} {} (confirmation activée, raccourci à réassigner)", fr(n64(n), "action", "actions"))
        }
        Lang::EnUs => format!(
            "{n} {} (confirmation enabled, shortcut to reassign)",
            plural(Lang::EnUs, n64(n), "action", "actions")
        ),
    }
}
pub fn report_tunnels(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("{n} {}", fr(n64(n), "tunnel", "tunnels")),
        Lang::EnUs => format!("{n} {}", plural(Lang::EnUs, n64(n), "tunnel", "tunnels")),
    }
}
pub fn report_shortcuts() -> &'static str {
    t("raccourcis (revérifiés au prochain démarrage)", "shortcuts (rechecked at next startup)")
}
pub fn report_settings() -> &'static str {
    t("réglages (au prochain démarrage)", "settings (at next startup)")
}
pub fn report_passphrases(n: usize) -> String {
    match lang() {
        Lang::Fr => {
            format!("{n} {} par Windows", fr(n64(n), "passphrase reprotégée", "passphrases reprotégées"))
        }
        Lang::EnUs => {
            format!("{n} {} re-protected by Windows", plural(Lang::EnUs, n64(n), "passphrase", "passphrases"))
        }
    }
}
pub fn nothing_imported() -> &'static str {
    t("Rien n'a été importé.", "Nothing was imported.")
}
pub fn imported(list: &str) -> String {
    match lang() {
        Lang::Fr => format!("Importé : {list}."),
        Lang::EnUs => format!("Imported: {list}."),
    }
}
pub fn passwords_differ() -> &'static str {
    t("Les deux mots de passe diffèrent.", "The two passwords do not match.")
}
pub fn pick_title() -> &'static str {
    t("Choisir la sauvegarde", "Choose the backup")
}
pub fn import_canceled() -> &'static str {
    t("Import annulé.", "Import canceled.")
}
pub fn read_failed(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("Lecture impossible : {e}"),
        Lang::EnUs => format!("Could not read: {e}"),
    }
}
/// Invite Windows Hello / mot de passe Windows.
pub fn why_import() -> &'static str {
    t("Importer une sauvegarde Sentier", "Import a Sentier backup")
}
pub fn why_export() -> &'static str {
    t("Exporter une sauvegarde Sentier", "Export a Sentier backup")
}
pub fn identity_refused() -> &'static str {
    t("Vérification de l'identité Windows refusée.", "Windows identity verification refused.")
}
pub fn identity_failed(m: &str) -> String {
    match lang() {
        Lang::Fr => format!("Vérification impossible : {m}"),
        Lang::EnUs => format!("Verification failed: {m}"),
    }
}
pub fn save_title() -> &'static str {
    t("Enregistrer la sauvegarde chiffrée", "Save the encrypted backup")
}
/// Libellé du filtre de la boîte « Enregistrer » (le motif ne change pas).
pub fn filter_label() -> &'static str {
    t("Sauvegarde Sentier", "Sentier backup")
}
pub fn export_canceled() -> &'static str {
    t("Export annulé.", "Export canceled.")
}
/// 7.1.1 (audit R2-3) : passphrase(s) du coffre illisibles : export refusé.
pub fn vault_unreadable(n: usize) -> String {
    let w = plural(lang(), n64(n), "passphrase", "passphrases");
    match lang() {
        Lang::Fr => format!(
            "{n} {} (coffre verrouillé ou donnée abîmée) : export annulé, rien n'est écrit. {}, puis \
             recommencez.",
            fr(n64(n), "passphrase enregistrée illisible", "passphrases enregistrées illisibles"),
            fr(n64(n), "Ressaisissez ou oubliez cette passphrase", "Ressaisissez ou oubliez ces passphrases"),
        ),
        Lang::EnUs => format!(
            "{n} saved {w} unreadable (vault locked or damaged data): export canceled, nothing was written. \
             Re-enter or forget these passphrases, then try again."
        ),
    }
}
pub fn already_exists(path: &str) -> String {
    match lang() {
        Lang::Fr => format!("« {path} » existe déjà : choisissez un autre nom."),
        Lang::EnUs => format!("“{path}” already exists: choose another name."),
    }
}
pub fn exported_title() -> &'static str {
    t("Sauvegarde exportée", "Backup exported")
}
pub fn exported_text(path: &str) -> String {
    match lang() {
        Lang::Fr => format!(
            "Fichier : {path}\nLes fichiers de clés privées ne sont pas inclus : copiez-les à la main."
        ),
        Lang::EnUs => format!("File: {path}\nPrivate key files are not included: copy them manually."),
    }
}
pub fn row_rejected(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("rejeté : {e}"),
        Lang::EnUs => format!("rejected: {e}"),
    }
}
pub fn row_exists() -> &'static str {
    t("existe déjà — cocher pour REMPLACER", "already exists — check to REPLACE")
}
pub fn row_new() -> &'static str {
    t("nouveau", "new")
}
pub fn actions_warning() -> &'static str {
    t(
        "\nActions importées : la confirmation avant exécution est activée ; vérifiez chaque commande.",
        "\nImported actions: confirmation before running is enabled; check each command.",
    )
}
pub fn import_done() -> &'static str {
    t("Import terminé", "Import complete")
}
pub fn import_failed() -> &'static str {
    t("Import impossible", "Import failed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_texts() {
        super::super::actions::tests::english(|| {
            assert_eq!(report_sessions(1), "1 session");
            assert_eq!(report_sessions(2), "2 sessions");
            assert_eq!(imported("x"), "Imported: x.");
            assert_eq!(filter_label(), "Sentier backup");
            assert_eq!(row_exists(), "already exists — check to REPLACE");
        });
        // 7.1.4 : accord exact (avant : « 2 session(s) »).
        assert_eq!(report_sessions(2), "2 sessions");
        assert_eq!(report_sessions(1), "1 session");
        assert_eq!(action_n(2), "action 2");
    }
}
