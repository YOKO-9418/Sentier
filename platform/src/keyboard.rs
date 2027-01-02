//! 7.1.5 : disposition de clavier active de Windows (celle du thread appelant : celui
//! de l'interface). Interrogée à la frappe d'une combinaison seulement : aucun
//! minuteur, aucun crochet clavier, aucune disposition chargée ni activée.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, GetKeyboardLayoutNameW, MapVirtualKeyExW, ToUnicodeEx, VkKeyScanExW, HKL,
    MAPVK_VK_TO_VSC, VK_CONTROL, VK_SHIFT,
};

/// Identifiant de la disposition active (« 0000040C »), `None` si Windows ne le dit pas.
pub fn layout_id() -> Option<String> {
    let mut buf = [0u16; 9];
    // SAFETY : tampon local de 9 caractères, la taille exigée (`KL_NAMELENGTH`).
    unsafe { GetKeyboardLayoutNameW(&mut buf) }.ok()?;
    let s = String::from_utf16_lossy(buf.split(|c| *c == 0).next()?);
    (s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit())).then_some(s)
}

/// Sens d'une touche avec Ctrl, d'après le caractère qu'elle produit : la lettre
/// latine ou le chiffre par lequel Windows la nomme, sinon le caractère de contrôle
/// que la disposition lui donne (AZERTY : Ctrl+$ = ^]). `None` : aucun.
pub fn key_of(c: char) -> Option<char> {
    // SAFETY : sans pointeur ; 0 = thread appelant ; ne peut pas échouer.
    key_on(c, unsafe { GetKeyboardLayout(0) })
}

fn key_on(c: char, layout: HKL) -> Option<char> {
    let unit = u16::try_from(u32::from(c)).ok()?;
    // SAFETY : valeurs simples ; -1 si aucune touche ne produit `c`.
    let scan = unsafe { VkKeyScanExW(unit, layout) };
    let [vk, state] = scan.to_le_bytes();
    // Aller-retour : jamais une simple ressemblance (« ª » n'est pas la touche A).
    if state > 1 || char_on(vk, state == 1, false, layout) != Some(c) {
        return None;
    }
    match vk {
        b'A'..=b'Z' if state == 1 => Some(char::from(vk)),
        b'A'..=b'Z' => Some(char::from(vk.to_ascii_lowercase())),
        // Chiffres et symboles : la touche seule. Avec Maj, le caractère tapé compte
        // (« ) » d'un QWERTY n'est pas Ctrl+0).
        _ if state == 1 => None,
        b'0'..=b'9' => Some(char::from(vk)),
        _ => char_on(vk, false, true, layout).filter(|k| ('\u{1b}'..='\u{1f}').contains(k)),
    }
}

/// Caractère de la touche `vk` (`None` : touche morte, plusieurs caractères ou rien).
fn char_on(vk: u8, shift: bool, ctrl: bool, layout: HKL) -> Option<char> {
    let mut state = [0u8; 256];
    for (key, down) in [(VK_SHIFT, shift), (VK_CONTROL, ctrl)] {
        *state.get_mut(usize::from(key.0))? = if down { 0x80 } else { 0 };
    }
    let mut out = [0u16; 8];
    // Bit 2 : l'état du clavier (touche morte en attente) n'est pas modifié.
    const KEEP_STATE: u32 = 1 << 2;
    // SAFETY : valeurs simples ; `state` et `out` sont des tableaux locaux dont les
    // tailles sont transmises par les types.
    let n = unsafe {
        let scan = MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, Some(layout));
        ToUnicodeEx(u32::from(vk), scan, &state, &mut out, KEEP_STATE, Some(layout))
    };
    (n == 1).then(|| char::from_u32(u32::from(*out.first()?))).flatten()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use sshclient_core::keyboards::LAYOUTS;
    use std::fmt::Write as _;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        LoadKeyboardLayoutW, UnloadKeyboardLayout, KLF_NOTELLSHELL,
    };

    #[test]
    fn v715_active_layout_is_readable() {
        if let Some(id) = layout_id() {
            assert_eq!(id.len(), 8, "{id}");
        }
        // Jamais de panique, quel que soit le caractère ; hors du plan de base : rien.
        for c in ('\0'..='\u{2FFF}').chain(['\u{FFFF}', '\u{1F600}']) {
            let _ = key_of(c);
        }
        assert_eq!(key_of('\u{1F600}'), None);
    }

    /// VRAIES dispositions de Windows. CI seulement : elles sont chargées le temps du
    /// test (jamais activées), ce qu'on ne fait pas sur un poste.
    #[test]
    fn v715_every_listed_layout() {
        if std::env::var_os("CI").is_none() {
            eprintln!("non exécuté hors CI");
            return;
        }
        let expected: &[(&str, &str, &str)] = &[
            // (disposition, caractères des touches, sens avec Ctrl)
            ("0000040c", "&é\"'(è_çà$", "1234578\u{39}0\u{1d}"),
            ("0000080c", "&é\"'(§è!çà$", "12345678\u{39}0\u{1d}"),
            ("00000813", "&é\"'(§è!çà$", "12345678\u{39}0\u{1d}"),
            ("00000407", "ü#", "\u{1b}\u{1c}"),
            ("00000405", "ěščřžýáíé", "234567890"),
            ("00000419", "сСмфч", "cCvax"),
            ("00000422", "смфч", "cvax"),
            ("00000408", "ψωαχ", "cvax"),
            ("0000040d", "בהשס", "cvax"),
        ];
        let (mut report, mut seen) = (String::new(), 0);
        for (id, name, _) in LAYOUTS {
            // SAFETY : chaîne terminée par un zéro, vivante pendant l'appel.
            let loaded = unsafe { LoadKeyboardLayoutW(PCWSTR(HSTRING::from(id).as_ptr()), KLF_NOTELLSHELL) };
            let Ok(layout) = loaded else {
                let _ = writeln!(report, "{id} {name} : non chargée");
                continue;
            };
            seen += 1;
            for vk in (b'A'..=b'Z').chain(b'0'..=b'9') {
                let Some(c) = char_on(vk, false, false, layout) else { continue };
                // Caractère ASCII : son sens propre l'emporte déjà.
                let want = char::from(vk.to_ascii_lowercase());
                if !c.is_ascii() && key_on(c, layout) != Some(want) {
                    let got = key_on(c, layout);
                    let _ = writeln!(report, "{id} {name} : touche {want}, « {c} » → {got:?}");
                }
            }
            for (_, chars, keys) in expected.iter().filter(|e| e.0 == id) {
                for (c, k) in chars.chars().zip(keys.chars()) {
                    if key_on(c, layout) != Some(k) {
                        let got = key_on(c, layout);
                        let _ = writeln!(report, "{id} {name} : « {c} » → {got:?}, attendu {k:?}");
                    }
                }
            }
            // Texte tapé avec Maj ou AltGr : jamais relu.
            for (other, c) in [("00000409", ')'), ("0000040c", '0'), ("0000040c", '['), ("00000407", '=')] {
                if other == id && key_on(c, layout).is_some() {
                    let _ = writeln!(report, "{id} {name} : « {c} » relu");
                }
            }
            // SAFETY : disposition chargée ci-dessus.
            let _ = unsafe { UnloadKeyboardLayout(layout) };
        }
        assert!(report.is_empty(), "{seen} dispositions vérifiées\n{report}");
        assert_eq!(seen, LAYOUTS.len());
    }
}
