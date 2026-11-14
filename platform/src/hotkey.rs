//! Sonde « combinaison réservée par Windows ou un autre programme » (conflit
//! 4 des raccourcis) : `RegisterHotKey` puis `UnregisterHotKey` immédiat.
//! Ne sert JAMAIS à déclencher un raccourci (aucun raccourci global).

use sshclient_core::shortcuts::{Combo, Key};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, VkKeyScanW, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};

/// Identifiant de la sonde (propre au thread appelant).
const PROBE_ID: i32 = 0x5C01;

/// Code de touche virtuelle de `key` (`None` : sans équivalent).
pub fn vk_of(key: Key) -> Option<u32> {
    Some(match key {
        Key::F(n) if (1..=24).contains(&n) => 0x6F_u32.saturating_add(u32::from(n)),
        Key::F(_) => return None,
        Key::Tab => 0x09,
        Key::Escape => 0x1B,
        Key::Enter => 0x0D,
        Key::Space => 0x20,
        Key::Backspace => 0x08,
        Key::Delete => 0x2E,
        Key::Insert => 0x2D,
        Key::Home => 0x24,
        Key::End => 0x23,
        Key::PageUp => 0x21,
        Key::PageDown => 0x22,
        Key::Left => 0x25,
        Key::Up => 0x26,
        Key::Right => 0x27,
        Key::Down => 0x28,
        Key::Char(c) if c.is_ascii_uppercase() || c.is_ascii_digit() => u32::from(c),
        Key::Char(c) => {
            let mut buf = [0u16; 2];
            let units = c.encode_utf16(&mut buf);
            if units.len() != 1 {
                return None;
            }
            let u = *units.first()?;
            // SAFETY: fonction sans pointeur, uniquement un caractère UTF-16 en entrée.
            let r = unsafe { VkKeyScanW(u) };
            if r == -1 {
                return None;
            }
            u32::from(u16::try_from(r).ok()? & 0xFF)
        }
    })
}

pub fn modifiers_of(c: &Combo) -> HOT_KEY_MODIFIERS {
    let mut m = MOD_NOREPEAT;
    if c.ctrl {
        m |= MOD_CONTROL;
    }
    if c.alt {
        m |= MOD_ALT;
    }
    if c.shift {
        m |= MOD_SHIFT;
    }
    if c.win {
        m |= MOD_WIN;
    }
    m
}

/// `Some(true)` : combinaison libre ; `Some(false)` : réservée ailleurs ;
/// `None` : non sondable (touche sans code virtuel).
pub fn probe(c: &Combo) -> Option<bool> {
    let vk = vk_of(c.key)?;
    // SAFETY: enregistrement associé au thread appelant (pas de fenêtre),
    // identifiant propre ; désenregistré aussitôt par le même thread.
    let ok = unsafe { RegisterHotKey(None, PROBE_ID, modifiers_of(c), vk) }.is_ok();
    if ok {
        // SAFETY: même thread, même identifiant que l'enregistrement ci-dessus.
        let _ = unsafe { UnregisterHotKey(None, PROBE_ID) };
    }
    Some(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Raccourci enregistré par le test, désenregistré à la destruction
    /// (équivalent d'un `finally`, même en cas d'échec d'assertion).
    struct Held(i32);
    impl Drop for Held {
        fn drop(&mut self) {
            // SAFETY: désenregistre l'identifiant enregistré par ce même thread.
            let _ = unsafe { UnregisterHotKey(None, self.0) };
        }
    }

    #[test]
    fn probe_detects_registered_combination() {
        // Combinaison improbable.
        let c = Combo::parse("Ctrl+Alt+Maj+Win+F23").unwrap();
        let vk = vk_of(c.key).unwrap();
        // SAFETY: enregistrement de test sur le thread courant, libéré par `Held`.
        let held = unsafe { RegisterHotKey(None, 0x5C02, modifiers_of(&c), vk) }.is_ok();
        if !held {
            // Déjà prise par un autre programme : la sonde doit le voir aussi.
            assert_eq!(probe(&c), Some(false));
            return;
        }
        let guard = Held(0x5C02);
        assert_eq!(probe(&c), Some(false), "réservée par le test");
        drop(guard);
        assert_eq!(probe(&c), Some(true), "libérée");
        assert_eq!(vk_of(Key::F(1)), Some(0x70));
        assert_eq!(vk_of(Key::Char('A')), Some(0x41));
        assert_eq!(vk_of(Key::F(30)), None);
    }
}
