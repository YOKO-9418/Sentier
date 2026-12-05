//! Textes de la zone « palette » (V5.2 D : une fonction par texte, français et anglais).
//! Raccourcis fixes affichés : `super::menu::kbd_*`.

#[allow(unused_imports)]
use super::{lang, t, Lang};

pub fn connect(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Connecter : {alias}"),
        Lang::EnUs => format!("Connect: {alias}"),
    }
}
pub fn new_session() -> &'static str {
    t("Nouvelle session", "New session")
}
pub fn lock() -> &'static str {
    t("Verrouiller", "Lock")
}
pub fn side_by_side() -> &'static str {
    t("Côte à côte", "Side by side")
}
pub fn new_terminal() -> &'static str {
    t("Nouveau terminal (connexion active)", "New terminal (active connection)")
}
pub fn close_tab() -> &'static str {
    t("Fermer l'onglet", "Close tab")
}
pub fn settings() -> &'static str {
    t("Réglages", "Settings")
}
pub fn journal() -> &'static str {
    t("Journal", "Log")
}
pub fn tunnels() -> &'static str {
    t("Tunnels", "Tunnels")
}
pub fn actions() -> &'static str {
    t("Actions", "Actions")
}
pub fn known_hosts() -> &'static str {
    t("Hôtes connus", "Known hosts")
}
pub fn run(name: &str) -> String {
    match lang() {
        Lang::Fr => format!("Exécuter : {name}"),
        Lang::EnUs => format!("Run: {name}"),
    }
}
pub fn refresh_statuses() -> &'static str {
    t("Actualiser les statuts", "Refresh statuses")
}
pub fn keygen() -> &'static str {
    t("Générer une clé SSH", "Generate an SSH key")
}
pub fn backup_export() -> &'static str {
    t("Sauvegarde chiffrée : exporter", "Encrypted backup: export")
}
pub fn backup_import() -> &'static str {
    t("Sauvegarde chiffrée : importer", "Encrypted backup: import")
}
pub fn shortcuts() -> &'static str {
    t("Raccourcis clavier", "Keyboard shortcuts")
}
pub fn cancel_actions() -> &'static str {
    t("Annuler les actions en cours", "Cancel running actions")
}
pub fn go_to(title: &str) -> String {
    match lang() {
        Lang::Fr => format!("Aller à : {title}"),
        Lang::EnUs => format!("Go to: {title}"),
    }
}
pub fn files(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Fichiers (SFTP) : {alias}"),
        Lang::EnUs => format!("Files (SFTP): {alias}"),
    }
}
pub fn open_in_wt(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Ouvrir dans Windows Terminal : {alias}"),
        Lang::EnUs => format!("Open in Windows Terminal: {alias}"),
    }
}
pub fn session_not_found() -> &'static str {
    t("Session introuvable.", "Session not found.")
}

/// V7 : plein écran (bascule).
pub fn fullscreen() -> &'static str {
    t("Plein écran (activer / quitter)", "Full screen (enter / leave)")
}
/// V7 : mode épuré (bascule).
pub fn clean_view() -> &'static str {
    t(
        "Mode épuré : plein écran, sessions seules (activer / quitter)",
        "Clean view: full screen, sessions only (enter / leave)",
    )
}
/// V7 F : sessions.
pub fn next_session() -> &'static str {
    t("Session suivante", "Next session")
}
pub fn prev_session() -> &'static str {
    t("Session précédente", "Previous session")
}
pub fn toggle_console_files() -> &'static str {
    t("Basculer console / Fichiers (connexion active)", "Switch console / Files (active connection)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_texts() {
        super::super::actions::tests::english(|| {
            assert_eq!(connect("web"), "Connect: web");
            assert_eq!(side_by_side(), "Side by side");
            assert_eq!(next_session(), "Next session");
            assert_eq!(toggle_console_files(), "Switch console / Files (active connection)");
            assert_eq!(journal(), "Log");
            assert_eq!(backup_export(), "Encrypted backup: export");
        });
        assert_eq!(connect("web"), "Connecter : web");
        assert_eq!(side_by_side(), "Côte à côte");
    }
}
