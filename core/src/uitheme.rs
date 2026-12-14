//! 2026-12-12 : thèmes de l'interface (clair, sombre, bleu), PURS.
//!
//! Chaque thème a 6 couleurs CLÉS modifiables par l'utilisateur (fond,
//! surfaces, bordures, texte, accent, sélection) ; 5 couleurs secondaires en
//! sont déduites (surface alternée, survol, texte atténué, texte sur l'accent,
//! texte sélectionné). Une couleur secondaire dont les sources n'ont pas été
//! modifiées garde sa valeur d'origine : les thèmes clair et sombre d'origine
//! sont IDENTIQUES à ceux d'avant (test `originals_unchanged`). Les couleurs
//! d'état (danger, avertissement, succès, voile) restent celles du mode clair
//! ou sombre, non modifiables.
//!
//! Entrées non fiables (`settings.json`, saisie des Réglages) : bornes de
//! `limits.rs` ; un jeu dont le texte est trop peu contrasté sur le fond ou
//! les surfaces est refusé (l'interface reste toujours lisible).

use crate::limits::{
    sanitize_ui_theme, MAX_UI_COLORS_BYTES, MAX_UI_COLOR_INPUT_BYTES, MIN_UI_TEXT_CONTRAST_X100,
};

/// Thème modifiable (le choix « system » se résout en clair ou sombre).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiPalette {
    Light,
    Dark,
    Blue,
}

impl UiPalette {
    /// Ordre de la liste « Thème à modifier » des Réglages.
    pub const ALL: [UiPalette; 3] = [UiPalette::Light, UiPalette::Dark, UiPalette::Blue];

    /// Rang dans [`UiPalette::ALL`].
    #[must_use]
    pub fn index(self) -> usize {
        match self {
            UiPalette::Light => 0,
            UiPalette::Dark => 1,
            UiPalette::Blue => 2,
        }
    }

    /// Thème de rang `i` (valeur de l'interface) ; hors bornes → clair.
    #[must_use]
    pub fn from_index(i: i64) -> UiPalette {
        usize::try_from(i).ok().and_then(|i| Self::ALL.get(i)).copied().unwrap_or(UiPalette::Light)
    }

    /// Mode sombre des widgets standard et des jeux de couleurs du terminal.
    #[must_use]
    pub fn is_dark(self) -> bool {
        !matches!(self, UiPalette::Light)
    }

    /// Thème effectif d'un choix enregistré (`limits::UI_THEME_IDS`, non fiable).
    #[must_use]
    pub fn resolve(theme_id: &str, windows_dark: bool) -> UiPalette {
        match sanitize_ui_theme(theme_id) {
            "light" => UiPalette::Light,
            "dark" => UiPalette::Dark,
            "blue" => UiPalette::Blue,
            _ if windows_dark => UiPalette::Dark,
            _ => UiPalette::Light,
        }
    }
}

/// Nombre de couleurs clés.
pub const KEY_COUNT: usize = 6;

/// Couleurs clés (`0xRRGGBB`), dans l'ordre affiché : fond, surface, bordure,
/// texte, accent, sélection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    pub bg: u32,
    pub surface: u32,
    pub border: u32,
    pub text: u32,
    pub accent: u32,
    pub selection: u32,
}

impl Keys {
    #[must_use]
    pub fn to_array(self) -> [u32; KEY_COUNT] {
        [self.bg, self.surface, self.border, self.text, self.accent, self.selection]
    }

    #[must_use]
    pub fn from_array(a: [u32; KEY_COUNT]) -> Keys {
        let [bg, surface, border, text, accent, selection] = a.map(|c| c & 0x00ff_ffff);
        Keys { bg, surface, border, text, accent, selection }
    }

    /// Couleur `i` (0..6) remplacée ; rang hors bornes → inchangé.
    #[must_use]
    pub fn with(self, i: usize, c: u32) -> Keys {
        let mut a = self.to_array();
        if let Some(x) = a.get_mut(i) {
            *x = c & 0x00ff_ffff;
        }
        Keys::from_array(a)
    }
}

/// Couleurs clés d'origine.
#[must_use]
pub fn default_keys(p: UiPalette) -> Keys {
    let a = match p {
        UiPalette::Light => [0xf3f3f3, 0xffffff, 0xd0d0d0, 0x1b1b1b, 0x005fb8, 0xcce4f7],
        UiPalette::Dark => [0x1c1c1c, 0x2b2b2b, 0x444444, 0xf2f2f2, 0x4cc2ff, 0x264f78],
        // Bleu nuit, accent #0064FF (demande de l'utilisateur, 2026-12-12).
        UiPalette::Blue => [0x0b1a33, 0x12264a, 0x23407a, 0xffffff, 0x0064ff, 0x1d4fa8],
    };
    Keys::from_array(a)
}

/// Couleurs secondaires d'origine (thèmes d'avant 2026-12-12) ; le bleu n'en a
/// pas : les siennes sont toujours déduites.
fn original_derived(p: UiPalette) -> Option<Derived> {
    match p {
        UiPalette::Light => Some(Derived {
            surface_alt: 0xf7f7f7,
            hover: 0xebebeb,
            muted: 0x595959,
            accent_text: 0xffffff,
            selection_text: 0x000000,
        }),
        UiPalette::Dark => Some(Derived {
            surface_alt: 0x242424,
            hover: 0x353535,
            muted: 0xb0b0b0,
            accent_text: 0x001a2b,
            selection_text: 0xffffff,
        }),
        UiPalette::Blue => None,
    }
}

/// Couleurs secondaires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Derived {
    pub surface_alt: u32,
    pub hover: u32,
    pub muted: u32,
    pub accent_text: u32,
    pub selection_text: u32,
}

/// Toutes les couleurs pilotées par Rust (global `Theme` de `ui/theme.slint`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiColors {
    pub keys: Keys,
    pub derived: Derived,
    pub dark: bool,
}

/// Couleurs d'un thème avec les couleurs clés `k` (déjà validées ou d'origine).
#[must_use]
pub fn colors(p: UiPalette, k: &Keys) -> UiColors {
    let d0 = default_keys(p);
    let orig = original_derived(p);
    // Couleur secondaire d'origine si ses sources sont celles d'origine.
    let keep = |same: bool, f: fn(&Derived) -> u32| if same { orig.as_ref().map(f) } else { None };
    let muted_mix = mix(k.text, k.surface, 30);
    let derived = Derived {
        surface_alt: keep(k.surface == d0.surface && k.bg == d0.bg, |d| d.surface_alt)
            .unwrap_or_else(|| mix(k.surface, k.bg, 50)),
        hover: keep(k.surface == d0.surface && k.text == d0.text, |d| d.hover)
            .unwrap_or_else(|| mix(k.surface, k.text, 10)),
        muted: keep(k.surface == d0.surface && k.text == d0.text, |d| d.muted)
            .unwrap_or(if contrast_x100(muted_mix, k.surface) >= 300 { muted_mix } else { k.text }),
        accent_text: keep(k.accent == d0.accent, |d| d.accent_text).unwrap_or_else(|| best_text_on(k.accent)),
        selection_text: keep(k.selection == d0.selection, |d| d.selection_text)
            .unwrap_or_else(|| best_text_on(k.selection)),
    };
    UiColors { keys: *k, derived, dark: p.is_dark() }
}

/// `a` mélangé à `pct` % de `b` (par canal, arrondi ; `pct` borné à 100).
#[must_use]
pub fn mix(a: u32, b: u32, pct: u32) -> u32 {
    let p = pct.min(100);
    let ch = |c: u32, shift: u32| (c >> shift) & 0xff;
    let one = |shift: u32| (ch(a, shift) * (100 - p) + ch(b, shift) * p + 50) / 100;
    (one(16) << 16) | (one(8) << 8) | one(0)
}

/// Luminance relative WCAG 2 (0 à 1).
fn luminance(c: u32) -> f64 {
    let lin = |v: u32| {
        let s = f64::from(v & 0xff) / 255.0;
        if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c >> 16) + 0.7152 * lin(c >> 8) + 0.0722 * lin(c)
}

/// Rapport de contraste WCAG ×100 (100 à 2100), arrondi à l'inférieur.
#[must_use]
pub fn contrast_x100(a: u32, b: u32) -> u32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    let r = ((hi + 0.05) / (lo + 0.05) * 100.0).floor().clamp(100.0, 2100.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let v = r as u32;
    v
}

/// Blanc ou noir, le plus lisible sur `bg` (toujours ≥ 4,5:1).
#[must_use]
pub fn best_text_on(bg: u32) -> u32 {
    if contrast_x100(0xffffff, bg) >= contrast_x100(0x000000, bg) {
        0xffffff
    } else {
        0x000000
    }
}

/// Texte lisible sur le fond ET sur les surfaces (seuil de `limits.rs`).
#[must_use]
pub fn readable(k: &Keys) -> bool {
    contrast_x100(k.text, k.bg) >= MIN_UI_TEXT_CONTRAST_X100
        && contrast_x100(k.text, k.surface) >= MIN_UI_TEXT_CONTRAST_X100
}

/// Exactement 6 chiffres hexadécimaux ASCII → couleur.
fn hex6(s: &str) -> Option<u32> {
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

/// Saisie d'UNE couleur (Réglages) : « #rrggbb » ou « rrggbb », espaces autour
/// tolérées, casse indifférente ; tout le reste → `None`.
#[must_use]
pub fn parse_hex(input: &str) -> Option<u32> {
    if input.len() > MAX_UI_COLOR_INPUT_BYTES {
        return None;
    }
    let s = input.trim();
    hex6(s.strip_prefix('#').unwrap_or(s))
}

/// Affichage d'une couleur : « #RRGGBB ».
#[must_use]
pub fn format_hex(c: u32) -> String {
    format!("#{:06X}", c & 0x00ff_ffff)
}

/// Texte enregistré → couleurs : EXACTEMENT 6 × « rrggbb » séparés par UNE
/// espace (≤ `MAX_UI_COLORS_BYTES`) ; toute autre forme → `None`.
#[must_use]
pub fn parse_stored(s: &str) -> Option<Keys> {
    if s.len() > MAX_UI_COLORS_BYTES {
        return None;
    }
    let mut a = [0u32; KEY_COUNT];
    let mut it = s.split(' ');
    for x in &mut a {
        *x = hex6(it.next()?)?;
    }
    if it.next().is_some() {
        return None;
    }
    Some(Keys::from_array(a))
}

/// Couleurs → texte enregistré (minuscules, forme acceptée par `parse_stored`).
#[must_use]
pub fn format_stored(k: &Keys) -> String {
    k.to_array().iter().map(|c| format!("{c:06x}")).collect::<Vec<_>>().join(" ")
}

/// Texte lu (`settings.json`) : bien formé ET lisible → normalisé ; sinon vide
/// (couleurs d'origine).
#[must_use]
pub fn sanitize_stored(s: &str) -> String {
    match parse_stored(s) {
        Some(k) if readable(&k) => format_stored(&k),
        _ => String::new(),
    }
}

/// Texte à enregistrer : vide si les couleurs sont celles d'origine ou illisibles.
#[must_use]
pub fn store_keys(p: UiPalette, k: &Keys) -> String {
    if *k == default_keys(p) || !readable(k) {
        String::new()
    } else {
        format_stored(k)
    }
}

/// Couleurs clés effectives d'un thème : celles enregistrées si valides, sinon d'origine.
#[must_use]
pub fn keys_for(p: UiPalette, stored: &str) -> Keys {
    match parse_stored(stored) {
        Some(k) if readable(&k) => k,
        _ => default_keys(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Rng;

    /// Les thèmes clair et sombre d'origine sont ceux d'avant (couleurs de
    /// `ui/theme.slint` jusqu'au 2026-12-12), et tous sont lisibles.
    #[test]
    fn originals_unchanged() {
        let l = colors(UiPalette::Light, &default_keys(UiPalette::Light));
        assert_eq!(l.derived, original_derived(UiPalette::Light).unwrap());
        assert_eq!(l.keys.to_array(), [0xf3f3f3, 0xffffff, 0xd0d0d0, 0x1b1b1b, 0x005fb8, 0xcce4f7]);
        assert!(!l.dark);
        let d = colors(UiPalette::Dark, &default_keys(UiPalette::Dark));
        assert_eq!(d.derived, original_derived(UiPalette::Dark).unwrap());
        assert!(d.dark);
        let b = colors(UiPalette::Blue, &default_keys(UiPalette::Blue));
        assert_eq!(b.keys.accent, 0x0064ff);
        assert!(b.dark);
        assert_eq!(b.derived.accent_text, 0xffffff, "texte blanc sur #0064FF");
        for p in UiPalette::ALL {
            let k = default_keys(p);
            assert!(readable(&k), "{p:?}");
            assert_eq!(keys_for(p, ""), k);
            assert_eq!(store_keys(p, &k), "", "origine → rien d'enregistré");
            let c = colors(p, &k);
            assert!(contrast_x100(c.derived.muted, k.surface) >= 300, "{p:?} texte atténué");
            assert!(contrast_x100(c.derived.selection_text, k.selection) >= 450, "{p:?} sélection");
        }
    }

    /// Une couleur modifiée ne recalcule que les couleurs secondaires qui en dépendent.
    #[test]
    fn derived_follow_only_their_sources() {
        let k0 = default_keys(UiPalette::Light);
        let o = original_derived(UiPalette::Light).unwrap();
        let k = k0.with(4, 0x0064ff);
        let c = colors(UiPalette::Light, &k);
        assert_eq!(c.derived.accent_text, 0xffffff);
        assert_eq!(
            (c.derived.hover, c.derived.muted, c.derived.surface_alt),
            (o.hover, o.muted, o.surface_alt)
        );
        let c = colors(UiPalette::Light, &k0.with(0, 0xe0e0e0));
        assert_eq!(c.derived.surface_alt, mix(0xffffff, 0xe0e0e0, 50));
        assert_eq!(c.derived.hover, o.hover);
        assert_eq!(k0.with(99, 0x123456), k0, "rang hors bornes : inchangé");
        assert_eq!(k0.with(0, 0xff12_3456).bg, 0x123456, "bits au-delà de 24 ignorés");
    }

    #[test]
    fn contrast_and_mix() {
        assert_eq!(contrast_x100(0x000000, 0xffffff), 2100);
        assert_eq!(contrast_x100(0xffffff, 0x000000), 2100);
        assert_eq!(contrast_x100(0x777777, 0x777777), 100);
        assert_eq!(mix(0x000000, 0xffffff, 0), 0x000000);
        assert_eq!(mix(0x000000, 0xffffff, 100), 0xffffff);
        assert_eq!(mix(0x000000, 0xffffff, 1000), 0xffffff, "pourcentage borné");
        assert_eq!(mix(0x000000, 0xc8c8c8, 50), 0x646464);
        for c in [0u32, 0xffffff, 0x0064ff, 0x777777, 0x808080, 0xffff00] {
            assert!(contrast_x100(best_text_on(c), c) >= 450, "{c:06x}");
        }
    }

    /// Saisie et texte enregistré : formes hostiles refusées.
    #[test]
    fn parse_negative() {
        assert_eq!(parse_hex("#0064FF"), Some(0x0064ff));
        assert_eq!(parse_hex("  0064ff "), Some(0x0064ff));
        for bad in [
            "",
            "#",
            "#0064F",
            "#0064FFF",
            "0x0064ff",
            "##0064ff",
            "#+064ff",
            "#-064ff",
            "#00 4ff",
            "#٠٠٦٤ff",
            "#0064ff\u{0}",
            "\u{202E}#0064ff",
            "#ＦＦＦＦＦＦ",
            "rouge",
            "#0064ff          ",
        ] {
            assert_eq!(parse_hex(bad), None, "{bad:?}");
        }
        let k = default_keys(UiPalette::Blue);
        let s = format_stored(&k);
        assert_eq!(s.len(), MAX_UI_COLORS_BYTES);
        assert_eq!(parse_stored(&s), Some(k));
        assert_eq!(parse_stored(&s.to_uppercase()), Some(k));
        for bad in [
            String::new(),
            format!("{s} "),
            format!(" {s}"),
            s.replacen(' ', "  ", 1),
            s.replacen(' ', ",", 1),
            s.replacen(' ', "\t", 1),
            format!("{s} ffffff"),
            s.rsplit_once(' ').unwrap().0.to_owned(),
            format!("#{}", &s[1..]),
            s.replacen('b', "g", 1),
            s.replacen('0', "\u{0}", 1),
            "x".repeat(100_000),
        ] {
            assert_eq!(parse_stored(&bad), None, "{bad:?}");
            assert_eq!(sanitize_stored(&bad), "", "{bad:?}");
            assert_eq!(keys_for(UiPalette::Dark, &bad), default_keys(UiPalette::Dark));
        }
    }

    /// Texte illisible (trop proche du fond ou des surfaces) : refusé partout.
    #[test]
    fn unreadable_refused() {
        let k = default_keys(UiPalette::Dark);
        for bad in [k.with(3, k.bg), k.with(3, k.surface), k.with(0, 0xe0e0e0), k.with(3, 0x777777)] {
            assert!(!readable(&bad));
            assert_eq!(store_keys(UiPalette::Dark, &bad), "");
            assert_eq!(sanitize_stored(&format_stored(&bad)), "");
            assert_eq!(keys_for(UiPalette::Dark, &format_stored(&bad)), k);
        }
        let ok = k.with(4, 0xff8800);
        assert_eq!(keys_for(UiPalette::Dark, &store_keys(UiPalette::Dark, &ok)), ok);
    }

    #[test]
    fn resolve_and_indices() {
        assert_eq!(UiPalette::resolve("system", false), UiPalette::Light);
        assert_eq!(UiPalette::resolve("system", true), UiPalette::Dark);
        assert_eq!(UiPalette::resolve("light", true), UiPalette::Light);
        assert_eq!(UiPalette::resolve("dark", false), UiPalette::Dark);
        assert_eq!(UiPalette::resolve("blue", false), UiPalette::Blue);
        for bad in ["", "Blue", "bleu", "blue\u{0}"] {
            assert_eq!(UiPalette::resolve(bad, true), UiPalette::Dark, "{bad:?} → suit Windows");
        }
        for p in UiPalette::ALL {
            assert_eq!(UiPalette::from_index(i64::try_from(p.index()).unwrap()), p);
        }
        for bad in [-1, 3, i64::MIN, i64::MAX] {
            assert_eq!(UiPalette::from_index(bad), UiPalette::Light);
        }
    }

    /// Entrées aléatoires : jamais de panique ; tout ce qui est accepté est lisible.
    #[test]
    fn random_never_panics() {
        let mut rng = Rng::new(1212);
        for _ in 0..2000 {
            let t = String::from_utf8_lossy(&rng.texty(50, b"0123456789abcdefABCDEF# g\x00")).into_owned();
            let _ = parse_hex(&t);
            if let Some(k) = parse_stored(&t) {
                let _ = colors(UiPalette::Blue, &k);
            }
            let s = sanitize_stored(&t);
            assert!(s.is_empty() || readable(&parse_stored(&s).unwrap()));
        }
    }
}
