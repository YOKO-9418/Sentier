//! Textes de la zone « tabs » (V5.2 D : une fonction par texte, français et anglais).
//! Onglets, terminal, collage, disposition des groupes.

#[allow(unused_imports)]
use super::{lang, t, Lang};

pub fn terminal_failed(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("Terminal impossible : {e}"),
        Lang::EnUs => format!("Terminal unavailable: {e}"),
    }
}
pub fn session_ended_code(code: u32) -> String {
    match lang() {
        Lang::Fr => format!("Session terminée (code {code})"),
        Lang::EnUs => format!("Session ended (code {code})"),
    }
}
pub fn session_ended() -> &'static str {
    t("Session terminée", "Session ended")
}
pub fn disconnected(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("Déconnecté : {e}"),
        Lang::EnUs => format!("Disconnected: {e}"),
    }
}
pub fn close_tab_title() -> &'static str {
    t("Fermer l'onglet ?", "Close tab?")
}
pub fn close_and_cancel() -> &'static str {
    t("Fermer et annuler", "Close and cancel")
}
pub fn keep_tab() -> &'static str {
    t("Garder l'onglet", "Keep tab")
}
pub fn other_view_unavailable() -> &'static str {
    t(
        "Connexion non établie : impossible d'ouvrir l'autre vue.",
        "Not connected: cannot open the other view.",
    )
}
/// V7 (audit) : collage d'une ligne : fin de ligne finale retirée.
pub fn paste_newline_removed() -> &'static str {
    t(
        "Collé sans la fin de ligne : appuyez sur Entrée pour exécuter.",
        "Pasted without the line ending: press Enter to run it.",
    )
}
/// 7.1.5 : Ctrl+V sans effet expliqué (image, fichier copié, presse-papiers vide ou tenu).
pub fn nothing_to_paste() -> &'static str {
    t(
        "Rien à coller : le presse-papiers ne contient pas de texte utilisable.",
        "Nothing to paste: the clipboard has no usable text.",
    )
}
pub fn clipboard_unavailable() -> &'static str {
    t("Presse-papiers indisponible.", "Clipboard unavailable.")
}
pub fn paste_title(lines: usize) -> String {
    match (lang(), lines) {
        (Lang::Fr, 1) => "Coller 1 ligne dans le terminal ?".into(),
        (Lang::EnUs, 1) => "Paste 1 line into the terminal?".into(),
        (Lang::Fr, _) => format!("Coller {lines} lignes dans le terminal ?"),
        (Lang::EnUs, _) => format!("Paste {lines} lines into the terminal?"),
    }
}
pub fn paste_text() -> &'static str {
    t(
        "Le programme distant n'a pas activé le collage sécurisé (bracketed paste) : chaque ligne \
         sera exécutée comme si vous l'aviez tapée.",
        "The remote program has not enabled safe pasting (bracketed paste): each line \
         will run as if you had typed it.",
    )
}
/// 7.1.3 (audit Rc-1, Rc-3, R1-1) : collage après Échap, Ctrl+V, Ctrl+Q, Ctrl+X ou Ctrl+].
pub fn paste_text_literal() -> &'static str {
    t(
        "La dernière touche envoyée (Échap, Ctrl+S, Ctrl+V, Ctrl+Q, Ctrl+X ou Ctrl+]) attend une suite : le collage \
         sécurisé ne peut pas être utilisé. Le texte sera reçu comme si vous l'aviez tapé (il peut \
         être lu comme des commandes ; chaque ligne complète sera exécutée).",
        "The last key sent (Escape, Ctrl+S, Ctrl+V, Ctrl+Q, Ctrl+X or Ctrl+]) is waiting for more: safe pasting \
         cannot be used. The text will be received as if you had typed it (it may be read as \
         commands; each complete line will run).",
    )
}
pub fn paste() -> &'static str {
    t("Coller", "Paste")
}
pub fn input_ignored() -> &'static str {
    t("Saisie ignorée : terminal occupé ou fermé.", "Input ignored: terminal busy or closed.")
}
/// 7.1.5 : « Couper » hors de la commande en cours de frappe.
pub fn cut_copied_only() -> &'static str {
    t(
        "Copié. Seule la commande que vous tapez, sélectionnée en entier, peut être effacée.",
        "Copied. Only the command you are typing, when fully selected, can be erased.",
    )
}
/// 7.1.5 : « Couper » sans rien à couper, hors d'un programme plein écran.
pub fn nothing_to_cut() -> &'static str {
    t(
        "Rien à couper : sélectionnez d'abord la commande que vous tapez. Rien n'a été envoyé au serveur.",
        "Nothing to cut: select the command you are typing first. Nothing was sent to the server.",
    )
}
/// 7.1.5 : affichage suspendu par Ctrl+S (XOFF), repris par la touche suivante.
pub fn output_resumed() -> &'static str {
    t(
        "Affichage repris : Ctrl+S l'avait suspendu sur le serveur.",
        "Output resumed: Ctrl+S had paused it on the server.",
    )
}
pub fn no_command_typed() -> &'static str {
    t("Aucune commande en cours de frappe.", "No command being typed.")
}
/// Menu de la session : disposition mémorisée effacée.
pub fn layout_reset(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Disposition de « {alias} » réinitialisée."),
        Lang::EnUs => format!("Layout of “{alias}” reset."),
    }
}
/// V7 F : console ↔ Fichiers sans connexion active (jamais rouverte ici).
pub fn switch_needs_live_connection() -> &'static str {
    t(
        "Console / Fichiers : la connexion de cette session n'est pas active (reconnectez-la d'abord).",
        "Console / Files: this session's connection is not active (reconnect it first).",
    )
}
