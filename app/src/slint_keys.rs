//! 7.1.5 : SEUL endroit qui connaît le codage des touches de Slint
//! (`slint::platform::Key` : caractères de contrôle et zone privée U+F700…).
//! Tout le reste (raccourcis, octets envoyés au distant, vue Fichiers) reçoit
//! une `KeyPress`, indépendante de l'interface.
//!
//! Fichier sans dépendance à Slint : les tests de `core` l'incluent aussi, donc
//! la traduction est vérifiée sous Linux et sous Windows.

use sshclient_core::shortcuts::{Key, KeyPress, Pressed};

/// Évènement clavier de Slint (`text` et modificateurs) → frappe neutre.
#[must_use]
pub fn key_press(text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> KeyPress<'_> {
    let mut chars = text.chars();
    let key = match (chars.next(), chars.next()) {
        (None, _) => Pressed::Unknown,
        (Some(c), None) => pressed(c),
        // Texte composé (touches mortes, IME) : tel quel.
        (Some(_), Some(_)) => Pressed::Text(text),
    };
    KeyPress { key, ctrl, alt, shift, win }
}

fn pressed(c: char) -> Pressed<'static> {
    Pressed::Named(match c {
        '\u{8}' => Key::Backspace,
        '\t' => Key::Tab,
        '\n' => Key::Enter,
        '\u{1b}' => Key::Escape,
        '\u{7f}' => Key::Delete,
        '\u{F700}' => Key::Up,
        '\u{F701}' => Key::Down,
        '\u{F702}' => Key::Left,
        '\u{F703}' => Key::Right,
        '\u{F727}' => Key::Insert,
        '\u{F729}' => Key::Home,
        '\u{F72B}' => Key::End,
        '\u{F72C}' => Key::PageUp,
        '\u{F72D}' => Key::PageDown,
        // F1 à F24.
        '\u{F704}'..='\u{F71B}' => match u8::try_from(u32::from(c).saturating_sub(0xF703)) {
            Ok(n) => Key::F(n),
            Err(_) => return Pressed::Unknown,
        },
        '\u{19}' => return Pressed::BackTab,
        // V7 : touches de modificateur SEULES (Maj, Ctrl, Alt, AltGr, Verr. Maj,
        // Maj/Ctrl droits, Win) : jamais un caractère de contrôle. Ctrl DROIT
        // seul est U+0016, et non ^V (audit 7.1.3 Ra-1).
        '\u{10}'..='\u{18}' => return Pressed::Modifier,
        // Autres touches spéciales (Arrêt défil, Pause, Menu…).
        '\u{F700}'..='\u{F8FF}' => return Pressed::Unknown,
        c => return Pressed::Char(c),
    })
}
