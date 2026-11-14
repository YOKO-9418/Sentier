//! Boîte de message native (`MessageBoxW`) pour les erreurs qui doivent
//! rester visibles même sans fenêtre Slint (arguments invalides, création de
//! fenêtre impossible) ou en dehors de la boucle d'interface.
//!
//! Le texte est borné et nettoyé (caractères de contrôle retirés, sauf les
//! sauts de ligne) ; l'appelant ne doit jamais y placer de secret.

use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND};

/// Longueur maximale du texte affiché (caractères).
pub const MAX_TEXT_CHARS: usize = 1024;
/// Longueur maximale du titre (caractères).
pub const MAX_TITLE_CHARS: usize = 128;

/// Nettoie et borne un texte destiné à une boîte de message.
pub fn clean(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().filter(|c| *c == '\n' || !c.is_control()).take(max_chars).collect();
    if text.chars().filter(|c| *c == '\n' || !c.is_control()).nth(max_chars).is_some() {
        out.push('…');
    }
    out
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Affiche une erreur bloquante (bouton OK). Sans fenêtre propriétaire.
pub fn show_error(title: &str, text: &str) {
    let t = wide(&clean(title, MAX_TITLE_CHARS));
    let m = wide(&clean(text, MAX_TEXT_CHARS));
    // SAFETY: deux chaînes UTF-16 terminées par 0, vivantes pendant l'appel ;
    // aucune fenêtre propriétaire (None).
    let _ = unsafe {
        MessageBoxW(None, PCWSTR(m.as_ptr()), PCWSTR(t.as_ptr()), MB_OK | MB_ICONERROR | MB_SETFOREGROUND)
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_bounds_and_strips_controls() {
        assert_eq!(clean("a\u{1b}[31mb\r\nc\u{0}", 100), "a[31mb\nc");
        let long = "x".repeat(5000);
        let c = clean(&long, MAX_TEXT_CHARS);
        assert_eq!(c.chars().count(), MAX_TEXT_CHARS + 1);
        assert!(c.ends_with('…'));
        assert_eq!(clean("é", 1), "é");
    }
}
