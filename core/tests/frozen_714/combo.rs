//! Copie FIGÉE de `Combo::from_slint` de la 7.1.4 (commit 75b70e0) : référence
//! du test d'équivalence de `v715_keys.rs`. Ne jamais la corriger ni l'adapter.

use sshclient_core::shortcuts::{Combo, Key};

pub fn from_slint(text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<Combo> {
    let mut it = text.chars();
    let ch = it.next()?;
    if it.next().is_some() {
        return None;
    }
    let (key, shift) = match ch {
        '\t' => (Key::Tab, shift),
        '\u{19}' => (Key::Tab, true), // Maj+Tab (« backtab »)
        '\u{1b}' => (Key::Escape, shift),
        '\n' | '\r' => (Key::Enter, shift),
        ' ' => (Key::Space, shift),
        '\u{8}' => (Key::Backspace, shift),
        '\u{7f}' => (Key::Delete, shift),
        '\u{F700}' => (Key::Up, shift),
        '\u{F701}' => (Key::Down, shift),
        '\u{F702}' => (Key::Left, shift),
        '\u{F703}' => (Key::Right, shift),
        '\u{F727}' => (Key::Insert, shift),
        '\u{F729}' => (Key::Home, shift),
        '\u{F72B}' => (Key::End, shift),
        '\u{F72C}' => (Key::PageUp, shift),
        '\u{F72D}' => (Key::PageDown, shift),
        c if ('\u{F704}'..='\u{F71B}').contains(&c) => {
            let n = u32::from(c).saturating_sub(0xF704).saturating_add(1);
            (Key::F(u8::try_from(n).ok()?), shift)
        }
        // Autres touches spéciales (modificateurs seuls, etc.) : ignorées.
        c if ('\u{F700}'..='\u{F8FF}').contains(&c) => return None,
        // V7 : codes Slint des touches de modificateur SEULES (Maj, Ctrl,
        // Alt, AltGr, Verr. Maj, Maj/Ctrl droits, Win) : jamais une
        // combinaison (avant : Ctrl tenu puis Maj était lu « Ctrl+Maj+P »,
        // déclenchait un raccourci assigné ou était capturé tel quel).
        '\u{10}'..='\u{18}' => return None,
        // Ctrl+lettre peut arriver comme caractère de contrôle 1..26.
        c if (c as u32) >= 1 && (c as u32) <= 26 && ctrl => (
            Key::Char(char::from(b'A'.saturating_add(u8::try_from(c as u32).ok()?.saturating_sub(1)))),
            shift,
        ),
        c if c.is_control() => return None,
        c => (Key::Char(c.to_uppercase().next().unwrap_or(c)), shift),
    };
    Some(Combo { ctrl, alt, shift, win, key })
}
