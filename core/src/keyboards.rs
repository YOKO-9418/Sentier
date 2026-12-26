//! 7.1.5 : dispositions de clavier de Windows (QWERTY, QWERTZ, AZERTY, BÉPO,
//! cyrillique, grec…).
//!
//! Windows traduit lui-même les touches : le texte tapé suit TOUJOURS la
//! disposition active. Seules les combinaisons avec un modificateur demandent une
//! aide : sur un AZERTY, Ctrl et la touche « 0 à » donnent « à » ; sur un clavier
//! russe, Ctrl et la touche C donnent « с » cyrillique. [`by_layout`] relit alors la
//! touche telle que Windows la nomme (`sshclient_platform::keyboard::key_of`).
//! La liste ne sert qu'à AFFICHER le nom du clavier : une disposition absente
//! fonctionne aussi.

use crate::shortcuts::{KeyPress, Pressed};

/// Caractères aussi présents sur le pavé numérique : Windows ne dit pas laquelle des
/// deux touches est enfoncée, ils gardent leur sens propre.
const KEYPAD: &str = "*+-/.,";

/// La même frappe, lue selon la disposition du clavier. `None` : rien à relire (pas
/// de modificateur, lettre latine, touche sans autre sens).
#[must_use]
pub fn by_layout<'a>(p: &KeyPress<'a>, key_of: impl Fn(char) -> Option<char>) -> Option<KeyPress<'a>> {
    let Pressed::Char(c) = p.key else { return None };
    if !(p.ctrl || p.alt || p.win) || c.is_ascii_alphabetic() || c.is_control() || KEYPAD.contains(c) {
        return None;
    }
    let k = key_of(c).filter(|k| *k != c)?;
    Some(KeyPress { key: Pressed::Char(k), ..*p })
}

/// Dispositions courantes : (identifiant Windows, français, anglais).
pub const LAYOUTS: [(&str, &str, &str); 58] = [
    ("00000409", "Anglais (États-Unis), QWERTY", "English (United States), QWERTY"),
    ("00020409", "Anglais (États-Unis, international), QWERTY", "English (US International), QWERTY"),
    ("00010409", "Anglais (États-Unis), Dvorak", "English (United States), Dvorak"),
    ("00000809", "Anglais (Royaume-Uni), QWERTY", "English (United Kingdom), QWERTY"),
    ("00000452", "Anglais (Royaume-Uni, étendu), QWERTY", "English (UK Extended), QWERTY"),
    ("00001809", "Irlandais, QWERTY", "Irish, QWERTY"),
    ("00001009", "Français (Canada), QWERTY", "French (Canada), QWERTY"),
    ("00000c0c", "Français (Canada, ancien), QWERTY", "French (Canada, legacy), QWERTY"),
    ("00011009", "Canadien multilingue standard, QWERTY", "Canadian Multilingual Standard, QWERTY"),
    ("0000040c", "Français (France), AZERTY", "French (France), AZERTY"),
    ("0001040c", "Français (France, normalisé), AZERTY", "French (France, standard), AZERTY"),
    ("0002040c", "Français (France), BÉPO", "French (France), BÉPO"),
    ("0000080c", "Français (Belgique), AZERTY", "French (Belgium), AZERTY"),
    ("0001080c", "Belge (virgule), AZERTY", "Belgian (comma), AZERTY"),
    ("00000813", "Néerlandais (Belgique), AZERTY", "Dutch (Belgium), AZERTY"),
    ("00000407", "Allemand (Allemagne, Autriche), QWERTZ", "German (Germany, Austria), QWERTZ"),
    ("00010407", "Allemand (IBM), QWERTZ", "German (IBM), QWERTZ"),
    ("00000807", "Allemand (Suisse), QWERTZ", "German (Switzerland), QWERTZ"),
    ("0000100c", "Français (Suisse), QWERTZ", "French (Switzerland), QWERTZ"),
    ("0000046e", "Luxembourgeois, QWERTZ", "Luxembourgish, QWERTZ"),
    ("0000040a", "Espagnol (Espagne), QWERTY", "Spanish (Spain), QWERTY"),
    ("0000080a", "Espagnol (Amérique latine), QWERTY", "Spanish (Latin America), QWERTY"),
    ("00000410", "Italien, QWERTY", "Italian, QWERTY"),
    ("00010410", "Italien (142), QWERTY", "Italian (142), QWERTY"),
    ("00000816", "Portugais (Portugal), QWERTY", "Portuguese (Portugal), QWERTY"),
    ("00000416", "Portugais (Brésil), QWERTY", "Portuguese (Brazil), QWERTY"),
    ("00010416", "Portugais (Brésil, ABNT2), QWERTY", "Portuguese (Brazil, ABNT2), QWERTY"),
    ("00000413", "Néerlandais, QWERTY", "Dutch, QWERTY"),
    ("00000406", "Danois, QWERTY", "Danish, QWERTY"),
    ("0000041d", "Suédois, QWERTY", "Swedish, QWERTY"),
    ("00000414", "Norvégien, QWERTY", "Norwegian, QWERTY"),
    ("0000040b", "Finnois, QWERTY", "Finnish, QWERTY"),
    ("0000040f", "Islandais, QWERTY", "Icelandic, QWERTY"),
    ("00000415", "Polonais (programmeurs), QWERTY", "Polish (programmers), QWERTY"),
    ("00010415", "Polonais (214), QWERTZ", "Polish (214), QWERTZ"),
    ("00000405", "Tchèque, QWERTZ", "Czech, QWERTZ"),
    ("00010405", "Tchèque, QWERTY", "Czech, QWERTY"),
    ("0000041b", "Slovaque, QWERTZ", "Slovak, QWERTZ"),
    ("0001041b", "Slovaque, QWERTY", "Slovak, QWERTY"),
    ("0000040e", "Hongrois, QWERTZ", "Hungarian, QWERTZ"),
    ("00000418", "Roumain (ancien), QWERTZ", "Romanian (legacy), QWERTZ"),
    ("00010418", "Roumain (normalisé), QWERTY", "Romanian (standard), QWERTY"),
    ("0000041a", "Croate, QWERTZ", "Croatian, QWERTZ"),
    ("00000424", "Slovène, QWERTZ", "Slovenian, QWERTZ"),
    ("0000081a", "Serbe (latin), QWERTZ", "Serbian (Latin), QWERTZ"),
    ("00000c1a", "Serbe (cyrillique)", "Serbian (Cyrillic)"),
    ("0000041f", "Turc Q, QWERTY", "Turkish Q, QWERTY"),
    ("0001041f", "Turc F", "Turkish F"),
    ("00000408", "Grec", "Greek"),
    ("00000419", "Russe", "Russian"),
    ("00000422", "Ukrainien", "Ukrainian"),
    ("00020422", "Ukrainien (amélioré)", "Ukrainian (enhanced)"),
    ("00000423", "Biélorusse", "Belarusian"),
    ("00030402", "Bulgare", "Bulgarian"),
    ("0000040d", "Hébreu", "Hebrew"),
    ("00000401", "Arabe (101)", "Arabic (101)"),
    ("00000411", "Japonais", "Japanese"),
    ("00000412", "Coréen", "Korean"),
];

/// Nom affiché d'une disposition (identifiant de Windows, 8 chiffres hexadécimaux).
#[must_use]
pub fn name(klid: &str) -> String {
    if let Some((_, fr, en)) = LAYOUTS.iter().find(|(id, ..)| id.eq_ignore_ascii_case(klid)) {
        return crate::display::tr(fr, en).to_owned();
    }
    crate::tr_fmt!("autre disposition de Windows ({klid})", "other Windows layout ({klid})")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::shortcuts::{Bindings, Combo, Command, Key};

    fn press(c: char, ctrl: bool, alt: bool) -> KeyPress<'static> {
        KeyPress { key: Pressed::Char(c), ctrl, alt, shift: false, win: false }
    }

    /// AZERTY et russe (extraits ; les vraies tables de Windows : `platform`).
    fn key_of(c: char) -> Option<char> {
        Some(match c {
            'à' => '0',
            '(' => '5',
            '-' => '6',
            '$' => '\u{1d}',
            'с' => 'c',
            'С' => 'C',
            'a' => 'z',
            'é' => 'é',
            _ => return None,
        })
    }

    #[test]
    fn v715_reads_the_key_only_with_a_modifier() {
        let of = |c, ctrl, alt| by_layout(&press(c, ctrl, alt), key_of).map(|p| p.key);
        for (c, want) in [('à', '0'), ('(', '5'), ('$', '\u{1d}'), ('с', 'c'), ('С', 'C')] {
            assert_eq!(of(c, true, false), Some(Pressed::Char(want)), "Ctrl+{c}");
            assert_eq!(of(c, false, true), Some(Pressed::Char(want)), "Alt+{c}");
            assert_eq!(of(c, false, false), None, "« {c} » tapé : jamais changé");
        }
        // Lettre latine, pavé numérique, même touche, inconnue, contrôle : rien.
        for c in ['a', '-', 'é', 'ù', '\u{1}'] {
            assert_eq!(of(c, true, false), None, "{c:?}");
        }
        for key in [Pressed::Named(Key::Tab), Pressed::Text("ab"), Pressed::Modifier, Pressed::Unknown] {
            assert!(by_layout(&KeyPress { key, ..press('à', true, false) }, key_of).is_none());
        }
    }

    #[test]
    fn v715_shortcuts_found_by_layout() {
        let b = Bindings::default();
        let of = |c| b.terminal_command(&by_layout(&press(c, true, false), key_of).unwrap(), false);
        assert_eq!(of('à'), Some(Command::TermTextSize));
        assert_eq!(of('с'), Some(Command::TermCopy));
        // Un caractère de contrôle n'est jamais une combinaison.
        assert!(Combo::from_press(&press('\u{1d}', true, false)).is_none());
    }

    #[test]
    fn v715_layout_names() {
        for (i, (id, fr, en)) in LAYOUTS.iter().enumerate() {
            assert!(id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
            assert!(LAYOUTS.iter().skip(i + 1).all(|(o, f, e)| o != id && f != fr && e != en), "{id}");
        }
        assert!(name("0000040C").contains("AZERTY"));
        assert!(name("a0000409").contains("a0000409"));
    }
}
