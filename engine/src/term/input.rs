//! Clavier et souris → séquences xterm envoyées au distant.
//!
//! Tout est envoyé au distant. AltGr (= Ctrl+Alt sous Windows) et les touches
//! mortes : le texte produit par le clavier est envoyé tel quel. 7.1.5 : les
//! frappes arrivent sous forme neutre (`KeyPress`), sans le codage de
//! l'interface, et les raccourcis de l'application, tous modifiables, sont
//! reconnus AVANT par l'appelant (`core::shortcuts::Bindings`).

use alacritty_terminal::term::TermMode;
use sshclient_core::shortcuts::{Key, KeyPress, Pressed};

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAction {
    /// Octets à envoyer au distant.
    Send(Vec<u8>),
    /// Touche ignorée (modificateur seul, touche inconnue…).
    Ignore,
}

/// Traduit une frappe en octets xterm, ou en rien.
pub fn map_key(p: &KeyPress<'_>, mode: TermMode) -> KeyAction {
    let m = Mods { ctrl: p.ctrl, alt: p.alt, shift: p.shift };
    // V7 F : Ctrl+Tab et Ctrl+Maj+Tab (avant : onglet suivant/précédent FIXES)
    // sont des commandes assignables (session suivante/précédente, traitées par
    // l'appelant) ; le terminal n'a aucun encodage pour elles : jamais envoyées
    // au distant, même désassignées.
    if m.ctrl && !m.alt && matches!(p.key, Pressed::Named(Key::Tab) | Pressed::BackTab) {
        return KeyAction::Ignore;
    }
    match p.key {
        Pressed::Named(k) => named_key(k, m, mode.contains(TermMode::APP_CURSOR)),
        Pressed::BackTab => csi("Z"),
        Pressed::Modifier | Pressed::Unknown => KeyAction::Ignore,
        // Texte composé (touches mortes, IME basique) : envoyé tel quel.
        Pressed::Text(t) => KeyAction::Send(t.as_bytes().to_vec()),
        Pressed::Char(c) => char_key(c, m),
    }
}

fn csi(s: &str) -> KeyAction {
    KeyAction::Send(format!("\x1b[{s}").into_bytes())
}

/// Octets précédés d'ÉCHAP si Alt est tenu.
fn esc(mut v: Vec<u8>, m: Mods) -> KeyAction {
    if m.alt {
        v.insert(0, 0x1b);
    }
    KeyAction::Send(v)
}

/// Touches sans caractère propre.
fn named_key(k: Key, m: Mods, app_cursor: bool) -> KeyAction {
    // ESC O x (`ss3`) ou ESC [ x ; avec modificateurs : ESC [ 1 ; m x.
    let letter = |l: char, ss3: bool| -> KeyAction {
        if m.any() {
            csi(&format!("1;{}{l}", m.param()))
        } else if ss3 {
            KeyAction::Send(format!("\x1bO{l}").into_bytes())
        } else {
            csi(&l.to_string())
        }
    };
    let tilde = |n: u8| -> KeyAction {
        if m.any() {
            csi(&format!("{n};{}~", m.param()))
        } else {
            csi(&format!("{n}~"))
        }
    };
    match k {
        Key::Up => letter('A', app_cursor),
        Key::Down => letter('B', app_cursor),
        Key::Right => letter('C', app_cursor),
        Key::Left => letter('D', app_cursor),
        Key::Home => letter('H', app_cursor),
        Key::End => letter('F', app_cursor),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F(1) => letter('P', true),
        Key::F(2) => letter('Q', true),
        Key::F(3) => letter('R', true),
        Key::F(4) => letter('S', true),
        Key::F(5) => tilde(15),
        Key::F(n @ 6..=10) => tilde(n.saturating_add(11)),
        Key::F(n @ 11..=12) => tilde(n.saturating_add(12)),
        // F13 et au-delà : non gérées.
        Key::F(_) => KeyAction::Ignore,
        Key::Enter => esc(vec![b'\r'], m),
        Key::Backspace => esc(vec![if m.ctrl { 0x08 } else { 0x7f }], m),
        Key::Escape => esc(vec![0x1b], m),
        Key::Tab if m.shift => csi("Z"),
        Key::Tab => esc(vec![b'\t'], m),
        Key::Space => char_key(' ', m),
        Key::Char(c) => char_key(c, m),
    }
}

/// 7.1.5 : `map_key`, mais Ctrl + un caractère sans code connu (AZERTY : Ctrl+« ( » de la
/// touche 5 ; russe : Ctrl+« с ») envoie celui de la même touche lue selon la
/// disposition du clavier (`core::keyboards::by_layout`).
pub fn map_key_by_layout(p: &KeyPress<'_>, layout: Option<&KeyPress<'_>>, mode: TermMode) -> KeyAction {
    let code = |k: &KeyPress<'_>| match k.key {
        Pressed::Char(c) => control_byte(c),
        _ => None,
    };
    match layout {
        Some(l) if p.ctrl && !p.alt && code(p).is_none() && code(l).is_some() => map_key(l, mode),
        _ => map_key(p, mode),
    }
}

/// Octet de Ctrl + `c` (`None` : aucun, le caractère part tel quel).
fn control_byte(c: char) -> Option<u8> {
    match c {
        // Certains systèmes livrent déjà le caractère de contrôle ; 7.1.5 : ^[ à ^_
        // donnés par la disposition du clavier.
        '\u{1}'..='\u{1f}' => u8::try_from(u32::from(c)).ok(),
        'a'..='z' | 'A'..='Z' => Some(c.to_ascii_lowercase() as u8 & 0x1f),
        ' ' | '@' | '2' => Some(0),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '-' | '/' | '7' => Some(0x1f),
        '8' | '?' => Some(0x7f),
        _ => None,
    }
}

/// Un caractère : tel quel, Ctrl+caractère (contrôle), Alt+caractère (ÉCHAP).
fn char_key(c: char, m: Mods) -> KeyAction {
    let text = || c.to_string().into_bytes();
    // Une fin de ligne livrée comme caractère : la touche Entrée.
    if c == '\r' {
        return esc(vec![b'\r'], m);
    }
    // AltGr (Ctrl+Alt) produisant un caractère : texte tel quel.
    if m.ctrl && m.alt && !c.is_ascii_alphabetic() && !c.is_control() {
        return KeyAction::Send(text());
    }
    if m.ctrl {
        if let Some(b) = control_byte(c) {
            return esc(vec![b], m);
        }
    }
    esc(text(), m)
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
    use crate::slint_keys::key_press;

    /// Frappe telle que Slint la livre → octets ou rien.
    fn map_key(text: &str, m: Mods, mode: TermMode) -> KeyAction {
        super::map_key(&key_press(text, m.ctrl, m.alt, m.shift, false), mode)
    }

    const N: Mods = Mods { ctrl: false, alt: false, shift: false };
    const C: Mods = Mods { ctrl: true, alt: false, shift: false };
    const A: Mods = Mods { ctrl: false, alt: true, shift: false };
    const S: Mods = Mods { ctrl: false, alt: false, shift: true };
    const CS: Mods = Mods { ctrl: true, alt: false, shift: true };
    const CA: Mods = Mods { ctrl: true, alt: true, shift: false };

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

    /// 7.1.5 : la relecture selon le clavier ne sert qu'à Ctrl + un caractère sans code.
    #[test]
    fn v715_layout_only_fills_a_missing_control_code() {
        let n = TermMode::empty();
        let p = |c, ctrl, alt| KeyPress { key: Pressed::Char(c), ctrl, alt, shift: false, win: false };
        let sent = |c, layout: Option<char>, ctrl, alt| {
            let l = layout.map(|l| p(l, ctrl, alt));
            map_key_by_layout(&p(c, ctrl, alt), l.as_ref(), n)
        };
        let raw = |s: &str| KeyAction::Send(s.as_bytes().to_vec());
        assert_eq!(sent('с', Some('c'), true, false), KeyAction::Send(vec![3]));
        assert_eq!(sent('(', Some('5'), true, false), KeyAction::Send(vec![0x1d]));
        assert_eq!(sent('$', Some('\u{1d}'), true, false), KeyAction::Send(vec![0x1d]));
        // Code déjà connu, relu sans code, rien à relire, Alt, texte : inchangés.
        assert_eq!(sent('_', Some('8'), true, false), KeyAction::Send(vec![0x1f]));
        assert_eq!(sent('à', Some('0'), true, false), raw("à"));
        assert_eq!(sent('с', None, true, false), raw("с"));
        assert_eq!(sent('с', Some('c'), false, true), raw("\u{1b}с"));
        assert_eq!(sent('с', Some('c'), true, true), raw("с"));
        assert_eq!(sent('с', Some('c'), false, false), raw("с"));
    }

    #[test]
    fn shortcuts_and_ignored() {
        let n = TermMode::empty();
        // 7.1.5 : raccourcis reconnus AVANT (`Bindings`) ; un raccourci retiré par
        // l'utilisateur rend sa touche au distant, encodée comme les autres.
        use sshclient_core::shortcuts::{Bindings, Combo, Command, Scope};
        let b = Bindings::default();
        for (k, m, scope, want, freed) in [
            ("C", CS, Scope::Terminal, Command::TermCopyOnly, vec![3]),
            ("v", CS, Scope::Terminal, Command::TermPaste2, vec![0x16]),
            ("\u{F727}", S, Scope::Terminal, Command::TermPaste3, b"\x1b[2;2~".to_vec()),
            ("T", CS, Scope::Global, Command::NewTerminal, vec![0x14]),
            ("W", CS, Scope::Global, Command::CloseTab, vec![0x17]),
            ("D", CS, Scope::Global, Command::SideBySide, vec![4]),
            ("P", CS, Scope::Global, Command::Palette, vec![0x10]),
        ] {
            let combo = Combo::from_press(&key_press(k, m.ctrl, m.alt, m.shift, false)).unwrap();
            assert_eq!(b.command_for(&combo, scope), Some(want), "{k}");
            assert_eq!(map_key(k, m, n), KeyAction::Send(freed), "{k}");
        }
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
