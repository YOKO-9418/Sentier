//! Textes de la zone « menu » (V5.2 D : une fonction par texte, français et anglais).

#[allow(unused_imports)]
use super::{lang, t, Lang};

// --- Raccourcis FIXES affichés (aussi utilisés par la palette) ---

pub fn kbd_new_terminal() -> &'static str {
    t("Ctrl+Maj+T", "Ctrl+Shift+T")
}
pub fn kbd_close_tab() -> &'static str {
    t("Ctrl+Maj+W", "Ctrl+Shift+W")
}
pub fn kbd_side_by_side() -> &'static str {
    t("Ctrl+Maj+D", "Ctrl+Shift+D")
}
pub fn kbd_copy() -> &'static str {
    t("Ctrl+Maj+C", "Ctrl+Shift+C")
}
pub fn kbd_paste() -> &'static str {
    t("Ctrl+Maj+V", "Ctrl+Shift+V")
}
/// 7.1.1 : raccourcis du presse-papiers de la vue Fichiers (`op` : 'C', 'X' ou
/// 'V') ; `simple` : option « Ctrl+C/X/V simples » des Réglages.
pub fn kbd_files_clip(op: char, simple: bool) -> String {
    match (simple, lang()) {
        (true, _) => format!("Ctrl+{op}"),
        (false, Lang::Fr) => format!("Ctrl+Maj+{op}"),
        (false, Lang::EnUs) => format!("Ctrl+Shift+{op}"),
    }
}
pub fn cut() -> &'static str {
    t("Couper", "Cut")
}
pub fn kbd_properties() -> &'static str {
    t("Alt+Entrée", "Alt+Enter")
}

// --- Libellés ---

pub fn terminal() -> &'static str {
    t("Terminal", "Terminal")
}
pub fn files_sftp() -> &'static str {
    t("Fichiers (SFTP)", "Files (SFTP)")
}
pub fn new_connection() -> &'static str {
    t("Nouvelle connexion", "New connection")
}
pub fn open_in_wt() -> &'static str {
    t("Ouvrir dans Windows Terminal", "Open in Windows Terminal")
}
pub fn remove_favorite() -> &'static str {
    t("Retirer des favoris", "Remove from favorites")
}
pub fn add_favorite() -> &'static str {
    t("Ajouter aux favoris", "Add to favorites")
}
pub fn install_key() -> &'static str {
    t("Installer une clé publique…", "Install a public key…")
}
pub fn details() -> &'static str {
    t("Détails", "Details")
}
pub fn edit() -> &'static str {
    t("Modifier", "Edit")
}
pub fn reset_layout() -> &'static str {
    t("Réinitialiser la disposition", "Reset layout")
}
pub fn new_terminal_here() -> &'static str {
    t("Nouveau terminal sur cette connexion", "New terminal on this connection")
}
pub fn files_here() -> &'static str {
    t("Fichiers (SFTP) sur cette connexion", "Files (SFTP) on this connection")
}
pub fn move_group() -> &'static str {
    t("Déplacer vers l'autre groupe", "Move to the other group")
}
pub fn close_tab() -> &'static str {
    t("Fermer l'onglet", "Close tab")
}
pub fn run() -> &'static str {
    t("Exécuter", "Run")
}
pub fn duplicate() -> &'static str {
    t("Dupliquer", "Duplicate")
}
pub fn rename() -> &'static str {
    t("Renommer", "Rename")
}
pub fn new_folder() -> &'static str {
    t("Nouveau dossier", "New folder")
}
pub fn properties() -> &'static str {
    t("Propriétés", "Properties")
}
pub fn refresh() -> &'static str {
    t("Actualiser", "Refresh")
}
pub fn copy() -> &'static str {
    t("Copier", "Copy")
}
pub fn paste() -> &'static str {
    t("Coller", "Paste")
}
pub fn cancel_running() -> &'static str {
    t("Annuler les actions en cours", "Cancel running actions")
}
pub fn session_not_found() -> &'static str {
    t("Session introuvable.", "Session not found.")
}

// --- V6 : barre de menus dessinée par Sentier (remplace le menu natif) ---

pub fn kbd_palette() -> &'static str {
    t("Ctrl+Maj+P", "Ctrl+Shift+P")
}
pub fn main_new_session() -> &'static str {
    t("Nouvelle session…", "New session…")
}
pub fn main_lock() -> &'static str {
    t("Verrouiller maintenant", "Lock now")
}
pub fn main_export_csv() -> &'static str {
    t("Exporter la liste (CSV)…", "Export list (CSV)…")
}
pub fn main_export_json() -> &'static str {
    t("Exporter la liste (JSON)…", "Export list (JSON)…")
}
pub fn main_backup_export() -> &'static str {
    t("Exporter une sauvegarde chiffrée…", "Export encrypted backup…")
}
pub fn main_backup_import() -> &'static str {
    t("Importer une sauvegarde chiffrée…", "Import encrypted backup…")
}
pub fn main_quit() -> &'static str {
    t("Quitter", "Exit")
}
pub fn main_refresh_statuses() -> &'static str {
    t("Actualiser les statuts", "Refresh statuses")
}
pub fn main_palette() -> &'static str {
    t("Palette de commandes…", "Command palette…")
}
pub fn main_prefs() -> &'static str {
    t("Réglages…", "Settings…")
}
pub fn main_actions() -> &'static str {
    t("Gérer les actions…", "Manage actions…")
}
pub fn main_keygen() -> &'static str {
    t("Générer une clé SSH…", "Generate SSH key…")
}
pub fn main_known_hosts() -> &'static str {
    t("Hôtes connus…", "Known hosts…")
}
pub fn main_tunnels() -> &'static str {
    t("Tunnels…", "Tunnels…")
}
pub fn main_shortcuts() -> &'static str {
    t("Raccourcis clavier…", "Keyboard shortcuts…")
}
pub fn main_cancel_actions() -> &'static str {
    t("Annuler les actions en cours", "Cancel running actions")
}
pub fn main_journal() -> &'static str {
    t("Journal…", "Log…")
}

/// V7 : menu Affichage, plein écran.
pub fn main_fullscreen() -> &'static str {
    t("Plein écran", "Full screen")
}
pub fn main_fullscreen_leave() -> &'static str {
    t("Quitter le plein écran", "Leave full screen")
}
/// V7 : menu Affichage, mode épuré (le menu est masqué dans ce mode).
pub fn main_clean_view() -> &'static str {
    t("Mode épuré", "Clean view")
}
/// V7 F : menu Affichage, sessions.
pub fn main_next_session() -> &'static str {
    t("Session suivante", "Next session")
}
pub fn main_prev_session() -> &'static str {
    t("Session précédente", "Previous session")
}
pub fn main_toggle_console_files() -> &'static str {
    t("Console / Fichiers", "Console / Files")
}
/// Menu Outils : avis de licence (`App::about_open`).
pub fn main_about() -> &'static str {
    t("À propos de Sentier…", "About Sentier…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_texts() {
        super::super::actions::tests::english(|| {
            assert_eq!(kbd_new_terminal(), "Ctrl+Shift+T");
            assert_eq!(kbd_properties(), "Alt+Enter");
            assert_eq!(cut(), "Cut");
            assert_eq!(kbd_files_clip('X', false), "Ctrl+Shift+X");
            assert_eq!(kbd_files_clip('V', true), "Ctrl+V");
            assert_eq!(close_tab(), "Close tab");
            assert_eq!(main_prev_session(), "Previous session");
            assert_eq!(main_toggle_console_files(), "Console / Files");
            assert_eq!(main_about(), "About Sentier…");
        });
        assert_eq!(main_about(), "À propos de Sentier…");
        assert_eq!(kbd_new_terminal(), "Ctrl+Maj+T");
        assert_eq!(close_tab(), "Fermer l'onglet");
        assert_eq!(kbd_files_clip('C', false), "Ctrl+Maj+C");
        assert_eq!(kbd_files_clip('C', true), "Ctrl+C");
    }
}
