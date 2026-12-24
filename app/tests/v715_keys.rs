//! 7.1.5 étape 1 : touches → octets envoyés au serveur (`map_key`), figés
//! AVANT le passage à un type de touche neutre. Deux filets : une table
//! lisible (flèches, F1 à F12, Inser, Ctrl droit seul, AltGr, collages) et la
//! comparaison EXHAUSTIVE (tout Unicode × 8 modificateurs × 2 modes) à la copie
//! figée de la 7.1.4.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "frozen_714/input.rs"]
mod frozen;

use alacritty_terminal::term::TermMode;
use sshclient_app::slint_keys::key_press;
use sshclient_app::term::input::{map_key, KeyAction};

/// Résultat comparable, indépendant des types : octets, raccourci ou rien.
#[derive(Debug, PartialEq, Eq)]
enum Out {
    Bytes(Vec<u8>),
    Shortcut(String),
    Ignore,
}

/// Frappe Slint → résultat actuel (seul point à adapter si l'API change).
fn now(text: &str, (ctrl, alt, shift): (bool, bool, bool), app_cursor: bool) -> Out {
    let mode = if app_cursor { TermMode::APP_CURSOR } else { TermMode::empty() };
    match map_key(&key_press(text, ctrl, alt, shift, false), mode) {
        KeyAction::Send(b) => Out::Bytes(b),
        KeyAction::Shortcut(s) => Out::Shortcut(format!("{s:?}")),
        KeyAction::Ignore => Out::Ignore,
    }
}

fn before(text: &str, (ctrl, alt, shift): (bool, bool, bool), app_cursor: bool) -> Out {
    match frozen::map_key(text, frozen::Mods { ctrl, alt, shift }, app_cursor) {
        frozen::KeyAction::Send(b) => Out::Bytes(b),
        frozen::KeyAction::Shortcut(s) => Out::Shortcut(format!("{s:?}")),
        frozen::KeyAction::Ignore => Out::Ignore,
    }
}

fn mods(m: u8) -> (bool, bool, bool) {
    (m & 1 != 0, m & 2 != 0, m & 4 != 0)
}

/// Paramètre xterm : 1 + Maj + 2·Alt + 4·Ctrl.
fn param(m: u8) -> u8 {
    let (ctrl, alt, shift) = mods(m);
    1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl)
}

fn bytes(s: String) -> Out {
    Out::Bytes(s.into_bytes())
}

#[test]
fn v715_special_keys_table() {
    // Flèches, Début, Fin : ESC O x en mode « curseur d'application » sans
    // modificateur, ESC [ x sinon ; F1 à F4 : toujours ESC O x.
    for (c, letter) in [('\u{F700}', 'A'), ('\u{F701}', 'B'), ('\u{F703}', 'C'), ('\u{F702}', 'D')]
        .into_iter()
        .chain([('\u{F729}', 'H'), ('\u{F72B}', 'F')])
        .chain([('\u{F704}', 'P'), ('\u{F705}', 'Q'), ('\u{F706}', 'R'), ('\u{F707}', 'S')])
    {
        let f_key = matches!(letter, 'P'..='S');
        for m in 0..8 {
            for app in [false, true] {
                let want = match (m, f_key || app) {
                    (0, true) => format!("\x1bO{letter}"),
                    (0, false) => format!("\x1b[{letter}"),
                    _ => format!("\x1b[1;{}{letter}", param(m)),
                };
                assert_eq!(now(&c.to_string(), mods(m), app), bytes(want), "{c:?} {m} {app}");
            }
        }
    }
    // Inser, Suppr, PgPréc, PgSuiv, F5 à F12 : ESC [ n ~.
    for (c, n) in [('\u{F727}', 2), ('\u{7f}', 3), ('\u{F72C}', 5), ('\u{F72D}', 6)]
        .into_iter()
        .chain([('\u{F708}', 15), ('\u{F709}', 17), ('\u{F70A}', 18), ('\u{F70B}', 19)])
        .chain([('\u{F70C}', 20), ('\u{F70D}', 21), ('\u{F70E}', 23), ('\u{F70F}', 24)])
    {
        for m in 0..8 {
            let want = match (c, mods(m)) {
                // Maj+Inser : collage.
                ('\u{F727}', (false, false, true)) => Out::Shortcut("Paste".into()),
                (_, (false, false, false)) => bytes(format!("\x1b[{n}~")),
                _ => bytes(format!("\x1b[{n};{}~", param(m))),
            };
            assert_eq!(now(&c.to_string(), mods(m), false), want, "{c:?} {m}");
        }
    }
    // F13 à F24 et touches spéciales inconnues : rien.
    for c in ('\u{F710}'..='\u{F726}').chain(['\u{F728}', '\u{F72A}', '\u{F72E}', '\u{F8FF}']) {
        for m in 0..8 {
            assert_eq!(now(&c.to_string(), mods(m), false), Out::Ignore, "{c:?} {m}");
        }
    }
}

#[test]
fn v715_letters_modifiers_and_altgr_table() {
    const C: (bool, bool, bool) = (true, false, false);
    const CS: (bool, bool, bool) = (true, false, true);
    const CA: (bool, bool, bool) = (true, true, false);
    // Modificateur SEUL (Ctrl droit = U+0016 compris) : jamais rien.
    for code in 0x10_u32..=0x18 {
        for m in 0..8 {
            let t = char::from_u32(code).unwrap().to_string();
            assert_eq!(now(&t, mods(m), false), Out::Ignore, "{code:#x} {m}");
        }
    }
    for (i, c) in ('a'..='z').enumerate() {
        let ctl = u8::try_from(i + 1).unwrap();
        let (low, up) = (c.to_string(), c.to_ascii_uppercase().to_string());
        // Seule, Alt, Ctrl (Ctrl+V compris : le collage est décidé AVANT, par
        // `ctrl_v_pastes`), Ctrl+Alt+lettre.
        assert_eq!(now(&low, (false, false, false), false), bytes(low.clone()));
        assert_eq!(now(&up, (false, false, true), false), bytes(up.clone()));
        assert_eq!(now(&low, (false, true, false), false), bytes(format!("\x1b{c}")));
        assert_eq!(now(&low, C, false), Out::Bytes(vec![ctl]), "Ctrl+{c}");
        assert_eq!(now(&low, CA, false), Out::Bytes(vec![0x1b, ctl]), "Ctrl+Alt+{c}");
        // Ctrl+Maj+lettre : six raccourcis fixes, le reste comme Ctrl+lettre.
        let want = match c {
            'c' => Out::Shortcut("Copy".into()),
            'v' => Out::Shortcut("Paste".into()),
            't' => Out::Shortcut("NewTerminal".into()),
            'w' => Out::Shortcut("CloseTab".into()),
            'd' => Out::Shortcut("SideBySide".into()),
            'p' => Out::Shortcut("Palette".into()),
            _ => Out::Bytes(vec![ctl]),
        };
        assert_eq!(now(&up, CS, false), want, "Ctrl+Maj+{c}");
    }
    // AltGr (Ctrl+Alt) donnant un caractère : le caractère, tel quel.
    for t in ["@", "#", "€", "{", "}", "[", "]", "|", "\\", "~", "^", "`", "0", "é"] {
        assert_eq!(now(t, CA, false), bytes(t.into()), "AltGr {t}");
    }
    // Texte composé : tel quel, quels que soient les modificateurs.
    for t in ["ê\u{301}", "^a", "né"] {
        for m in 0..8 {
            assert_eq!(now(t, mods(m), false), bytes(t.into()), "{t:?} {m}");
        }
    }
}

#[test]
fn v715_bytes_identical_to_714_exhaustive() {
    let check = |t: &str| {
        for m in 0..8 {
            for app in [false, true] {
                assert_eq!(now(t, mods(m), app), before(t, mods(m), app), "{t:?} {m} {app}");
            }
        }
    };
    (0..0x11_0000_u32).filter_map(char::from_u32).for_each(|c| check(&c.to_string()));
    for t in ["", "ab", "^a", "\u{F700}a", "\u{10}\u{10}", "a\n", "\t\t", "v\u{16}", "é\u{301}"] {
        check(t);
    }
}

/// Étape 2 : la traduction suit les constantes de Slint lui-même (une mise à
/// jour de Slint qui changerait un code serait vue ici).
#[test]
fn v715_translation_matches_slint_constants() {
    use slint::platform::Key as S;
    use sshclient_core::shortcuts::{Key, Pressed};
    let named = [
        (S::Backspace, Key::Backspace),
        (S::Tab, Key::Tab),
        (S::Return, Key::Enter),
        (S::Escape, Key::Escape),
        (S::Delete, Key::Delete),
        (S::UpArrow, Key::Up),
        (S::DownArrow, Key::Down),
        (S::LeftArrow, Key::Left),
        (S::RightArrow, Key::Right),
        (S::Insert, Key::Insert),
        (S::Home, Key::Home),
        (S::End, Key::End),
        (S::PageUp, Key::PageUp),
        (S::PageDown, Key::PageDown),
        (S::F1, Key::F(1)),
        (S::F2, Key::F(2)),
        (S::F11, Key::F(11)),
        (S::F12, Key::F(12)),
        (S::F13, Key::F(13)),
        (S::F24, Key::F(24)),
    ];
    let of = |k: S| {
        let t = char::from(k).to_string();
        // Durée de vie : seul `Text` emprunte, jamais une touche.
        match key_press(&t, false, false, false, false).key {
            Pressed::Named(k) => Pressed::Named(k),
            Pressed::BackTab => Pressed::BackTab,
            Pressed::Modifier => Pressed::Modifier,
            Pressed::Unknown => Pressed::Unknown,
            Pressed::Char(c) => Pressed::Char(c),
            Pressed::Text(_) => panic!("une touche n'est jamais un texte"),
        }
    };
    for (s, k) in named {
        assert_eq!(of(s), Pressed::Named(k));
    }
    assert_eq!(of(S::Backtab), Pressed::BackTab);
    assert_eq!(of(S::Space), Pressed::Char(' '));
    for s in [S::Shift, S::Control, S::Alt, S::AltGr, S::CapsLock, S::ShiftR, S::ControlR, S::Meta, S::MetaR]
    {
        assert_eq!(of(s), Pressed::Modifier);
    }
    for s in [S::ScrollLock, S::Pause, S::SysReq, S::Menu] {
        assert_eq!(of(s), Pressed::Unknown);
    }
}
