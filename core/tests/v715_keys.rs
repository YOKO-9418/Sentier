//! 7.1.5 étape 1 : touches → combinaisons (`Combo`) et collage Ctrl+V, figés
//! AVANT le passage à un type de touche neutre. Deux filets : une table
//! lisible, touche par touche, et la comparaison EXHAUSTIVE (tout Unicode ×
//! 16 combinaisons de modificateurs) à la copie figée de la 7.1.4.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "frozen_714/combo.rs"]
mod frozen;

/// Traduction des touches de Slint (frontière, côté `app`).
#[path = "../../app/src/slint_keys.rs"]
mod slint_keys;

use slint_keys::key_press;
use sshclient_core::shortcuts::{Bindings, Combo, Command, Key};

/// Frappe Slint → combinaison (seul point à adapter si l'API change).
fn combo(text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<Combo> {
    Combo::from_press(&key_press(text, ctrl, alt, shift, win))
}

/// Frappe Slint → « Ctrl+V colle » (idem) ; raccourcis par défaut, où
/// `TermPaste` est Ctrl+V (Ctrl+Maj+V et Maj+Inser sont deux autres commandes).
fn pastes(b: &Bindings, text: &str, ctrl: bool, alt: bool, shift: bool, to_remote: bool) -> bool {
    let p = key_press(text, ctrl, alt, shift, false);
    b.terminal_command(&p, to_remote) == Some(Command::TermPaste)
}

fn mods(m: u8) -> (bool, bool, bool, bool) {
    (m & 1 != 0, m & 2 != 0, m & 4 != 0, m & 8 != 0)
}

#[test]
fn v715_named_keys_table() {
    let mut table: Vec<(char, Key)> = vec![
        ('\t', Key::Tab),
        ('\u{1b}', Key::Escape),
        ('\n', Key::Enter),
        ('\r', Key::Enter),
        (' ', Key::Space),
        ('\u{8}', Key::Backspace),
        ('\u{7f}', Key::Delete),
        ('\u{F700}', Key::Up),
        ('\u{F701}', Key::Down),
        ('\u{F702}', Key::Left),
        ('\u{F703}', Key::Right),
        ('\u{F727}', Key::Insert),
        ('\u{F729}', Key::Home),
        ('\u{F72B}', Key::End),
        ('\u{F72C}', Key::PageUp),
        ('\u{F72D}', Key::PageDown),
        ('a', Key::Char('A')),
        ('V', Key::Char('V')),
        ('é', Key::Char('É')),
        ('+', Key::Char('+')),
        ('1', Key::Char('1')),
    ];
    // F1 à F24.
    for n in 1..=24_u8 {
        table.push((char::from_u32(0xF703 + u32::from(n)).unwrap(), Key::F(n)));
    }
    for (c, key) in table {
        for m in 0..16 {
            let (ctrl, alt, shift, win) = mods(m);
            assert_eq!(
                combo(&c.to_string(), ctrl, alt, shift, win),
                Some(Combo { ctrl, alt, shift, win, key }),
                "{c:?} {m}"
            );
        }
    }
    // « Backtab » : toujours Maj+Tab. Ctrl+lettre livré en caractère de contrôle.
    for m in 0..16 {
        let (ctrl, alt, shift, win) = mods(m);
        let want = Some(Combo { ctrl, alt, shift: true, win, key: Key::Tab });
        assert_eq!(combo("\u{19}", ctrl, alt, shift, win), want);
        let want = ctrl.then_some(Combo { ctrl, alt, shift, win, key: Key::Char('A') });
        assert_eq!(combo("\u{1}", ctrl, alt, shift, win), want);
        // Jamais une combinaison : Ctrl droit seul et les autres modificateurs
        // seuls, touches spéciales inconnues, texte composé, rien.
        for t in
            ["\u{10}", "\u{11}", "\u{14}", "\u{16}", "\u{17}", "\u{18}", "\u{F71C}", "\u{F8FF}", "^a", ""]
        {
            assert_eq!(combo(t, ctrl, alt, shift, win), None, "{t:?} {m}");
        }
    }
}

/// Seule Ctrl+V (lettre, sans autre modificateur, réglage par défaut) colle.
#[test]
fn v715_ctrl_v_exhaustive() {
    let b = Bindings::default();
    for c in (0..0x11_0000_u32).filter_map(char::from_u32) {
        let t = c.to_string();
        for m in 0..16 {
            let (ctrl, alt, shift, to_remote) = mods(m);
            let want = matches!(c, 'v' | 'V') && ctrl && !alt && !shift && !to_remote;
            assert_eq!(pastes(&b, &t, ctrl, alt, shift, to_remote), want, "{c:?} {m}");
        }
    }
    for t in ["", "vv", "v\u{16}", "\u{16}v"] {
        assert!(!pastes(&b, t, true, false, false, false), "{t:?}");
    }
}

#[test]
fn v715_combos_identical_to_714_exhaustive() {
    let check = |t: &str| {
        for m in 0..16 {
            let (ctrl, alt, shift, win) = mods(m);
            let mut want = frozen::from_slint(t, ctrl, alt, shift, win);
            // SEULE différence voulue : une lettre dont la majuscule compte
            // plusieurs caractères (« ß » → « SS ») reste elle-même (7.1.4 :
            // Ctrl+ß était lu « Ctrl+S »).
            let mut it = t.chars();
            if let (Some(c), None, Some(w)) = (it.next(), it.next(), want.as_mut()) {
                if c.to_uppercase().count() > 1 {
                    w.key = Key::Char(c);
                }
            }
            assert_eq!(combo(t, ctrl, alt, shift, win), want, "{t:?} {m}");
        }
    };
    (0..0x11_0000_u32).filter_map(char::from_u32).for_each(|c| check(&c.to_string()));
    // Texte composé (touches mortes, IME) : premier caractère spécial compris.
    for t in ["", "ab", "^a", "\u{F700}a", "\u{10}\u{10}", "a\n", "\t\t", "é\u{301}"] {
        check(t);
    }
}
