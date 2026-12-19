//! Clavier et souris → séquences xterm envoyées au distant.
//!
//! Tout est envoyé au distant SAUF les raccourcis Ctrl+Maj+… de
//! l'application. AltGr (= Ctrl+Alt sous Windows) et les touches mortes :
//! le texte produit par Slint est envoyé tel quel.

use alacritty_terminal::term::TermMode;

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

/// Raccourcis de l'application (jamais envoyés au distant).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    Copy,
    Paste,
    NewTerminal,
    CloseTab,
    SideBySide,
    /// V4 G : palette de commandes (Ctrl+Maj+P ; Ctrl+K reste au shell).
    Palette,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAction {
    /// Octets à envoyer au distant.
    Send(Vec<u8>),
    Shortcut(Shortcut),
    /// Touche ignorée (modificateur seul, touche inconnue…).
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

/// 7.1.3 : Ctrl+V SEUL (ni Maj, ni Alt, donc jamais AltGr) : collé par
/// l'application quand le réglage `ctrl_v_paste` est actif (défaut) ; sinon
/// `map_key` l'envoie au distant (`^V`).
#[must_use]
pub fn is_plain_ctrl_v(text: &str, m: Mods) -> bool {
    m.ctrl && !m.alt && !m.shift && matches!(text, "v" | "V")
}

/// 7.1.3 : `map_key` avec le réglage « Ctrl+V colle » : actif, Ctrl+V seul est le
/// raccourci « coller » et `^V` ne part JAMAIS au distant.
#[must_use]
pub fn map_key_with(text: &str, m: Mods, mode: TermMode, ctrl_v_paste: bool) -> KeyAction {
    if ctrl_v_paste && is_plain_ctrl_v(text, m) {
        return KeyAction::Shortcut(Shortcut::Paste);
    }
    map_key(text, m, mode)
}

/// Traduit une frappe. `text` est le texte de l'événement Slint.
pub fn map_key(text: &str, m: Mods, mode: TermMode) -> KeyAction {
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
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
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

/// Bouton de souris.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    /// Mouvement sans bouton (mode 1003).
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseKind {
    Press,
    Release,
    Motion,
}

/// Le distant a-t-il demandé le suivi de la souris ?
pub fn mouse_reporting(mode: TermMode) -> bool {
    mode.intersects(TermMode::MOUSE_REPORT_CLICK | TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
}

/// Encode un événement souris (colonne/ligne à partir de 0). `None` si le
/// mode courant ne demande pas cet événement.
pub fn encode_mouse(
    button: MouseButton,
    kind: MouseKind,
    col: u16,
    line: u16,
    m: Mods,
    mode: TermMode,
    button_held: bool,
) -> Option<Vec<u8>> {
    if !mouse_reporting(mode) {
        return None;
    }
    if kind == MouseKind::Motion {
        let wanted =
            mode.contains(TermMode::MOUSE_MOTION) || (mode.contains(TermMode::MOUSE_DRAG) && button_held);
        if !wanted {
            return None;
        }
    }
    let mut b: u16 = match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::None => 3,
        MouseButton::WheelUp => 64,
        MouseButton::WheelDown => 65,
    };
    if kind == MouseKind::Motion {
        b += 32;
    }
    b += 4 * u16::from(m.shift) + 8 * u16::from(m.alt) + 16 * u16::from(m.ctrl);
    let (x, y) = (u32::from(col) + 1, u32::from(line) + 1);
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if kind == MouseKind::Release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{b};{x};{y}{end}").into_bytes());
    }
    // Encodage historique X10 : limité à 223 colonnes/lignes.
    if x > 223 || y > 223 {
        return None;
    }
    if kind == MouseKind::Release {
        b = 3 + 4 * u16::from(m.shift) + 8 * u16::from(m.alt) + 16 * u16::from(m.ctrl);
    }
    let enc = |v: u32| u8::try_from(v + 32).unwrap_or(255);
    Some(vec![0x1b, b'[', b'M', enc(u32::from(b)), enc(x), enc(y)])
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: Mods = Mods { ctrl: false, alt: false, shift: false };
    const C: Mods = Mods { ctrl: true, alt: false, shift: false };
    const A: Mods = Mods { ctrl: false, alt: true, shift: false };
    const S: Mods = Mods { ctrl: false, alt: false, shift: true };
    const CS: Mods = Mods { ctrl: true, alt: false, shift: true };
    const CA: Mods = Mods { ctrl: true, alt: true, shift: false };

    /// 7.1.3 : seul Ctrl+V nu est le « coller » réglable ; Ctrl+Maj+V reste le
    /// raccourci fixe ; Ctrl+Alt+V (AltGr) et les autres lettres partent au distant.
    #[test]
    fn v713_plain_ctrl_v_only() {
        assert!(is_plain_ctrl_v("v", C));
        assert!(is_plain_ctrl_v("V", C), "Verr. Maj");
        for (text, m) in
            [("v", N), ("v", CS), ("v", CA), ("v", A), ("c", C), ("\u{16}", C), ("vv", C), ("", C)]
        {
            assert!(!is_plain_ctrl_v(text, m), "{text:?} {m:?}");
        }
        let paste = KeyAction::Shortcut(Shortcut::Paste);
        for mode in
            [TermMode::empty(), TermMode::BRACKETED_PASTE, TermMode::APP_CURSOR | TermMode::ALT_SCREEN]
        {
            // Réglage actif (défaut) : coller, jamais `^V` au distant.
            assert_eq!(map_key_with("v", C, mode, true), paste);
            assert_eq!(map_key_with("V", C, mode, true), paste);
            assert_ne!(map_key_with("v", C, mode, true), KeyAction::Send(vec![0x16]));
            // Réglage désactivé : `^V` au distant, comme avant la 7.1.3.
            assert_eq!(map_key_with("v", C, mode, false), KeyAction::Send(vec![0x16]));
            // Inchangés dans les deux cas.
            for on in [true, false] {
                assert_eq!(map_key_with("v", CS, mode, on), paste);
                assert_eq!(map_key_with("\u{F727}", S, mode, on), paste);
                assert_eq!(map_key_with("v", N, mode, on), KeyAction::Send(b"v".to_vec()));
                assert_eq!(map_key_with("c", C, mode, on), KeyAction::Send(vec![0x03]));
                assert_eq!(map_key_with("v", A, mode, on), KeyAction::Send(b"\x1bv".to_vec()));
            }
        }
    }

    fn send(text: &str, m: Mods, mode: TermMode) -> Vec<u8> {
        match map_key(text, m, mode) {
            KeyAction::Send(v) => v,
            other => panic!("{text:?} {m:?} → {other:?}"),
        }
    }

    #[test]
    fn key_table() {
        let n = TermMode::empty();
        let app = TermMode::APP_CURSOR;
        let table: &[(&str, Mods, TermMode, &[u8])] = &[
            ("a", N, n, b"a"),
            ("é", N, n, "é".as_bytes()),
            ("\u{F700}", N, n, b"\x1b[A"),
            ("\u{F701}", N, n, b"\x1b[B"),
            ("\u{F703}", N, n, b"\x1b[C"),
            ("\u{F702}", N, n, b"\x1b[D"),
            ("\u{F700}", N, app, b"\x1bOA"),
            ("\u{F702}", C, n, b"\x1b[1;5D"),
            ("\u{F703}", S, n, b"\x1b[1;2C"),
            ("\u{F700}", A, app, b"\x1b[1;3A"),
            ("\u{F729}", N, n, b"\x1b[H"),
            ("\u{F72B}", N, app, b"\x1bOF"),
            ("\u{F727}", N, n, b"\x1b[2~"),
            ("\u{007f}", N, n, b"\x1b[3~"),
            ("\u{007f}", C, n, b"\x1b[3;5~"),
            ("\u{F72C}", N, n, b"\x1b[5~"),
            ("\u{F72D}", S, n, b"\x1b[6;2~"),
            ("\u{F704}", N, n, b"\x1bOP"),
            ("\u{F707}", N, n, b"\x1bOS"),
            ("\u{F704}", C, n, b"\x1b[1;5P"),
            ("\u{F708}", N, n, b"\x1b[15~"),
            ("\u{F709}", N, n, b"\x1b[17~"),
            ("\u{F70D}", N, n, b"\x1b[21~"),
            ("\u{F70E}", N, n, b"\x1b[23~"),
            ("\u{F70F}", S, n, b"\x1b[24;2~"),
            ("\n", N, n, b"\r"),
            ("\n", A, n, b"\x1b\r"),
            ("\u{0008}", N, n, b"\x7f"),
            ("\u{0008}", C, n, b"\x08"),
            ("\t", N, n, b"\t"),
            ("\t", S, n, b"\x1b[Z"),
            ("\u{0019}", S, n, b"\x1b[Z"),
            ("\u{001b}", N, n, b"\x1b"),
            ("c", C, n, b"\x03"),
            ("C", C, n, b"\x03"),
            ("\u{3}", C, n, b"\x03"),
            (" ", C, n, b"\x00"),
            ("[", C, n, b"\x1b"),
            ("x", A, n, b"\x1bx"),
            ("x", CA, n, b"\x1b\x18"),
            // AltGr AZERTY : @ (AltGr+à), € (AltGr+e), # (AltGr+3).
            ("@", CA, n, b"@"),
            ("€", CA, n, "€".as_bytes()),
            ("#", CA, n, b"#"),
            // Touches mortes : texte composé tel quel.
            ("ê", N, n, "ê".as_bytes()),
            ("^a", N, n, b"^a"),
            // Ctrl+Maj+lettre non réservée : envoyée comme Ctrl+lettre.
            ("a", CS, n, b"\x01"),
        ];
        for (text, m, mode, want) in table {
            assert_eq!(send(text, *m, *mode), want.to_vec(), "{text:?} {m:?} {mode:?}");
        }
    }

    #[test]
    fn shortcuts_and_ignored() {
        let n = TermMode::empty();
        assert_eq!(map_key("C", CS, n), KeyAction::Shortcut(Shortcut::Copy));
        assert_eq!(map_key("v", CS, n), KeyAction::Shortcut(Shortcut::Paste));
        assert_eq!(map_key("\u{F727}", S, n), KeyAction::Shortcut(Shortcut::Paste));
        assert_eq!(map_key("T", CS, n), KeyAction::Shortcut(Shortcut::NewTerminal));
        assert_eq!(map_key("W", CS, n), KeyAction::Shortcut(Shortcut::CloseTab));
        assert_eq!(map_key("D", CS, n), KeyAction::Shortcut(Shortcut::SideBySide));
        assert_eq!(map_key("P", CS, n), KeyAction::Shortcut(Shortcut::Palette));
        // V7 : touches de modificateur SEULES (U+0010 à U+0018), sous toute
        // combinaison de modificateurs : jamais un raccourci, rien envoyé.
        for code in 0x10_u32..=0x18 {
            let k = char::from_u32(code).unwrap().to_string();
            for ctrl in [false, true] {
                for alt in [false, true] {
                    for shift in [false, true] {
                        assert_eq!(map_key(&k, Mods { ctrl, alt, shift }, n), KeyAction::Ignore, "{code:#x}");
                    }
                }
            }
        }
        // Ctrl+P et Ctrl+K (sans Maj) restent au distant (readline, shell).
        assert_eq!(map_key("p", C, n), KeyAction::Send(vec![0x10]));
        assert_eq!(map_key("k", C, n), KeyAction::Send(vec![0x0b]));
        // V7 F : Ctrl+Tab / Ctrl+Maj+Tab = commandes ASSIGNABLES (session
        // suivante / précédente) : aucune action fixe, rien envoyé au distant.
        assert_eq!(map_key("\t", C, n), KeyAction::Ignore);
        assert_eq!(map_key("\t", CS, n), KeyAction::Ignore);
        assert_eq!(map_key("\u{0019}", CS, n), KeyAction::Ignore);
        assert_eq!(map_key("\t", N, n), KeyAction::Send(vec![b'\t']), "Tab seul : au distant");
        assert_eq!(map_key("\u{0019}", S, n), KeyAction::Send(b"\x1b[Z".to_vec()), "Maj+Tab : au distant");
        assert_eq!(map_key("", N, n), KeyAction::Ignore);
        assert_eq!(map_key("\u{0010}", S, n), KeyAction::Ignore);
        assert_eq!(map_key("\u{F710}", N, n), KeyAction::Ignore);
        // Ctrl+C simple va au distant.
        assert_eq!(map_key("c", C, n), KeyAction::Send(vec![3]));
    }

    #[test]
    fn mouse_sgr_and_legacy() {
        let none = TermMode::empty();
        assert_eq!(encode_mouse(MouseButton::Left, MouseKind::Press, 0, 0, N, none, false), None);
        let sgr = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        assert_eq!(
            encode_mouse(MouseButton::Left, MouseKind::Press, 9, 4, N, sgr, false),
            Some(b"\x1b[<0;10;5M".to_vec())
        );
        assert_eq!(
            encode_mouse(MouseButton::Left, MouseKind::Release, 9, 4, N, sgr, false),
            Some(b"\x1b[<0;10;5m".to_vec())
        );
        assert_eq!(
            encode_mouse(MouseButton::WheelUp, MouseKind::Press, 0, 0, C, sgr, false),
            Some(b"\x1b[<80;1;1M".to_vec())
        );
        // Mouvement : seulement en mode 1002 (bouton tenu) ou 1003.
        assert_eq!(encode_mouse(MouseButton::Left, MouseKind::Motion, 1, 1, N, sgr, true), None);
        let drag = sgr | TermMode::MOUSE_DRAG;
        assert_eq!(
            encode_mouse(MouseButton::Left, MouseKind::Motion, 1, 1, N, drag, true),
            Some(b"\x1b[<32;2;2M".to_vec())
        );
        let legacy = TermMode::MOUSE_REPORT_CLICK;
        assert_eq!(
            encode_mouse(MouseButton::Right, MouseKind::Press, 0, 0, N, legacy, false),
            Some(vec![0x1b, b'[', b'M', 34, 33, 33])
        );
        assert_eq!(encode_mouse(MouseButton::Left, MouseKind::Press, 300, 0, N, legacy, false), None);
        assert!(encode_mouse(MouseButton::Left, MouseKind::Press, 300, 0, N, sgr, false).is_some());
    }
}
