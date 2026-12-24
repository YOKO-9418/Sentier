//! Copie FIGÉE de `map_key` (`app/src/term/input.rs`) de la 7.1.4 (commit
//! 75b70e0) : référence des tests d'équivalence 7.1.5 (octets envoyés au
//! serveur). Seules adaptations : ses propres types, et le mode « curseur
//! d'application » reçu en booléen. Ne jamais la corriger ni l'adapter.
#![allow(dead_code)]

/// Modificateurs actifs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Mods {
    /// Paramètre xterm des modificateurs (1 + Maj + 2·Alt + 4·Ctrl).
    fn param(self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl)
    }
    fn any(self) -> bool {
        self.ctrl || self.alt || self.shift
    }
}

/// Raccourcis fixes, par leur nom (indépendant du type actuel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    Copy,
    Paste,
    NewTerminal,
    CloseTab,
    SideBySide,
    Palette,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAction {
    Send(Vec<u8>),
    Shortcut(Shortcut),
    Ignore,
}

// Codes des touches spéciales de Slint (`slint::platform::Key`).
const K_BACKSPACE: char = '\u{0008}';
const K_TAB: char = '\u{0009}';
const K_RETURN: char = '\u{000a}';
const K_ESCAPE: char = '\u{001b}';
const K_BACKTAB: char = '\u{0019}';
const K_DELETE: char = '\u{007f}';
const K_UP: char = '\u{F700}';
const K_DOWN: char = '\u{F701}';
const K_LEFT: char = '\u{F702}';
const K_RIGHT: char = '\u{F703}';
const K_F1: u32 = 0xF704;
const K_F12: u32 = 0xF70F;
const K_INSERT: char = '\u{F727}';
const K_HOME: char = '\u{F729}';
const K_END: char = '\u{F72B}';
const K_PAGE_UP: char = '\u{F72C}';
const K_PAGE_DOWN: char = '\u{F72D}';

fn is_modifier_key(c: char) -> bool {
    matches!(c, '\u{0010}'..='\u{0018}')
}

/// Traduit une frappe. `text` est le texte de l'événement Slint.
pub fn map_key(text: &str, m: Mods, app_cursor: bool) -> KeyAction {
    let mut chars = text.chars();
    let Some(c) = chars.next() else { return KeyAction::Ignore };
    let single = chars.next().is_none();

    // V7 : une touche de modificateur SEULE (codes Slint U+0010 à U+0018 :
    // Maj, Ctrl, Alt, AltGr, Verr. Maj, Maj/Ctrl droits, Win) n'est JAMAIS un
    // raccourci : vérifié AVANT les raccourcis (avant : Ctrl tenu puis Maj =
    // U+0010 = « Ctrl+Maj+P » ouvrait la palette ; Ctrl+Maj puis Ctrl droit =
    // U+0016 = « coller » dans le terminal ; Ctrl+Maj puis Win = U+0017 =
    // fermeture de l'onglet). Les Ctrl+lettre arrivent sous forme de lettre.
    if single && is_modifier_key(c) {
        return KeyAction::Ignore;
    }
    // Raccourcis de l'application.
    if single {
        if m.ctrl && m.shift && !m.alt {
            match c.to_ascii_lowercase() {
                'c' | '\u{3}' => return KeyAction::Shortcut(Shortcut::Copy),
                'v' => return KeyAction::Shortcut(Shortcut::Paste),
                't' => return KeyAction::Shortcut(Shortcut::NewTerminal),
                'w' => return KeyAction::Shortcut(Shortcut::CloseTab),
                'd' | '\u{4}' => return KeyAction::Shortcut(Shortcut::SideBySide),
                'p' => return KeyAction::Shortcut(Shortcut::Palette),
                _ => {}
            }
        }
        // V7 F : Ctrl+Tab et Ctrl+Maj+Tab (avant : onglet suivant/précédent
        // FIXES) sont des commandes assignables (session suivante/précédente,
        // traitées par l'appelant) ; le terminal n'a aucun encodage pour elles :
        // jamais envoyées au distant, même désassignées.
        if m.ctrl && !m.alt && (c == K_TAB || c == K_BACKTAB) {
            return KeyAction::Ignore;
        }
        if m.shift && !m.ctrl && !m.alt && c == K_INSERT {
            return KeyAction::Shortcut(Shortcut::Paste);
        }
    }
    if !single {
        // Texte composé (touches mortes, IME basique) : envoyé tel quel.
        return KeyAction::Send(text.as_bytes().to_vec());
    }
    let csi = |s: &str| KeyAction::Send(format!("\x1b[{s}").into_bytes());

    // Touches de navigation.
    let cursor_key = |letter: char| -> KeyAction {
        if m.any() {
            csi(&format!("1;{}{letter}", m.param()))
        } else if app_cursor {
            KeyAction::Send(format!("\x1bO{letter}").into_bytes())
        } else {
            csi(&letter.to_string())
        }
    };
    let tilde = |n: u8| -> KeyAction {
        if m.any() {
            csi(&format!("{n};{}~", m.param()))
        } else {
            csi(&format!("{n}~"))
        }
    };
    match c {
        K_UP => return cursor_key('A'),
        K_DOWN => return cursor_key('B'),
        K_RIGHT => return cursor_key('C'),
        K_LEFT => return cursor_key('D'),
        K_HOME => return cursor_key('H'),
        K_END => return cursor_key('F'),
        K_INSERT => return tilde(2),
        K_PAGE_UP => return tilde(5),
        K_PAGE_DOWN => return tilde(6),
        _ => {}
    }
    let code = u32::from(c);
    if (K_F1..=K_F12).contains(&code) {
        let n = code - K_F1 + 1;
        return match n {
            1..=4 => {
                let letter =
                    char::from(b"PQRS".get(usize::try_from(n - 1).unwrap_or(0)).copied().unwrap_or(b'P'));
                if m.any() {
                    csi(&format!("1;{}{letter}", m.param()))
                } else {
                    KeyAction::Send(format!("\x1bO{letter}").into_bytes())
                }
            }
            _ => {
                let t: u8 = match n {
                    5 => 15,
                    6 => 17,
                    7 => 18,
                    8 => 19,
                    9 => 20,
                    10 => 21,
                    11 => 23,
                    _ => 24,
                };
                tilde(t)
            }
        };
    }
    if (0xF700..=0xF8FF).contains(&code) {
        // Autre touche spéciale non gérée (F13+, etc.).
        return KeyAction::Ignore;
    }

    let esc = |mut v: Vec<u8>| {
        if m.alt {
            v.insert(0, 0x1b);
        }
        KeyAction::Send(v)
    };
    match c {
        K_RETURN | '\r' => return esc(vec![b'\r']),
        K_BACKSPACE => return esc(vec![if m.ctrl { 0x08 } else { 0x7f }]),
        K_DELETE => return tilde(3),
        K_ESCAPE => return esc(vec![0x1b]),
        K_BACKTAB => return csi("Z"),
        K_TAB if m.shift => return csi("Z"),
        K_TAB => return esc(vec![b'\t']),
        _ => {}
    }

    // AltGr (Ctrl+Alt) produisant un caractère : texte tel quel.
    let altgr = m.ctrl && m.alt;
    if altgr && !c.is_ascii_alphabetic() && !c.is_control() {
        return KeyAction::Send(text.as_bytes().to_vec());
    }
    if m.ctrl {
        let ctl = match c {
            // Certains systèmes livrent déjà le caractère de contrôle.
            '\u{1}'..='\u{1a}' => Some(u8::try_from(u32::from(c)).unwrap_or(0)),
            'a'..='z' | 'A'..='Z' => Some(c.to_ascii_lowercase() as u8 & 0x1f),
            ' ' | '@' | '2' => Some(0),
            '[' | '3' => Some(0x1b),
            '\\' | '4' => Some(0x1c),
            ']' | '5' => Some(0x1d),
            '^' | '6' => Some(0x1e),
            '_' | '-' | '/' | '7' => Some(0x1f),
            '8' | '?' => Some(0x7f),
            _ => None,
        };
        if let Some(b) = ctl {
            return esc(vec![b]);
        }
    }
    if c.is_control() {
        return esc(text.as_bytes().to_vec());
    }
    esc(text.as_bytes().to_vec())
}
