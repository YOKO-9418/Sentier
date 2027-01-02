//! 7.1.5 étape 2 : traduction des touches de Slint (`slint_keys`) comparée aux
//! constantes de Slint lui-même.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use sshclient_app::slint_keys::key_press;

/// La traduction suit les constantes de Slint lui-même (une mise à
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
