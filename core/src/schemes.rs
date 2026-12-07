//! V6 : jeux de couleurs du terminal, FIGÉS à la compilation.
//!
//! Source des 16 jeux intégrés de Windows Terminal : le fichier `defaults.json`
//! de Windows Terminal 1.25.3131.0 enregistré par l'utilisateur (section
//! `schemes`), relevé par script, jamais lu à l'exécution, ni livré ni
//! embarqué (attribution : fichier `NOTICE`). Le jeu « Sentier » (défaut) reprend
//! les deux palettes historiques de l'application (sombre et claire, selon le
//! thème de Windows). Les couleurs sont des entiers `0xRRGGBB`.
//!
//! Règles dérivées (documentées, Windows Terminal ne les fournit pas toutes) :
//! - `selectionBackground` absent → blanc `0xFFFFFF` (valeur par défaut de
//!   Windows Terminal `[non vérifié]`) ;
//! - la sélection des jeux de Windows Terminal est un VOILE de cette couleur
//!   posé sur le fond de la cellule à [`SELECTION_OVERLAY_PCT`] %, le texte
//!   gardant sa couleur (lisible même quand le voile est blanc ou très sombre) ;
//!   « Sentier » garde sa sélection pleine historique (fond ET texte).

use crate::limits::MAX_DISPLAY_PREF_BYTES;

/// Opacité du voile de sélection des jeux de Windows Terminal (pour cent).
pub const SELECTION_OVERLAY_PCT: u8 = 30;

/// Identifiant du jeu par défaut.
pub const DEFAULT_SCHEME: &str = "sentier";

/// Rendu de la sélection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    /// Fond et texte remplacés (jeu « Sentier »).
    Solid { bg: u32, fg: u32 },
    /// Voile de `color` à [`SELECTION_OVERLAY_PCT`] % sur le fond, texte inchangé.
    Overlay { color: u32 },
}

/// Couleurs d'un jeu (`0xRRGGBB`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemeColors {
    /// Noir, rouge, vert, jaune, bleu, violet, cyan, blanc, puis les 8 vives.
    pub ansi: [u32; 16],
    pub fg: u32,
    pub bg: u32,
    pub cursor: u32,
    pub selection: Selection,
}

/// Jeu de couleurs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scheme {
    /// Identifiant STABLE enregistré dans `settings.json` (ASCII minuscule,
    /// ≤ `MAX_DISPLAY_PREF_BYTES`), jamais traduit.
    pub id: &'static str,
    /// Nom d'origine (nom propre, non traduit).
    pub name: &'static str,
    /// Couleurs (thème sombre pour « Sentier »).
    pub colors: SchemeColors,
    /// Variante du thème clair de Windows (« Sentier » seulement).
    pub light: Option<SchemeColors>,
    /// Fond clair : texte foncé (indication d'aperçu).
    pub light_bg: bool,
}

impl Scheme {
    /// Couleurs effectives selon le thème de Windows.
    pub fn colors_for(&self, dark_theme: bool) -> SchemeColors {
        match (dark_theme, self.light) {
            (false, Some(l)) => l,
            _ => self.colors,
        }
    }
}

const fn wt(
    id: &'static str,
    name: &'static str,
    ansi: [u32; 16],
    fg: u32,
    bg: u32,
    cursor: u32,
    selection: Option<u32>,
) -> Scheme {
    let color = match selection {
        Some(c) => c,
        None => 0xFF_FF_FF,
    };
    Scheme {
        id,
        name,
        colors: SchemeColors { ansi, fg, bg, cursor, selection: Selection::Overlay { color } },
        light: None,
        light_bg: luminance_is_light(bg),
    }
}

/// Fond « clair » : luminance perçue approchée (0,299 R + 0,587 G + 0,114 B) > 50 %.
const fn luminance_is_light(c: u32) -> bool {
    let r = (c >> 16) & 0xFF;
    let g = (c >> 8) & 0xFF;
    let b = c & 0xFF;
    299 * r + 587 * g + 114 * b > 1000 * 128
}

/// « Sentier » sombre : palette historique de l'application (proche de Campbell).
const SENTIER_DARK: SchemeColors = SchemeColors {
    ansi: [
        0x0C0C0C, 0xC50F1F, 0x13A10E, 0xC19C00, 0x3B78FF, 0x881798, 0x3A96DD, 0xCCCCCC, 0x767676, 0xE74856,
        0x16C60C, 0xF9F1A5, 0x6E9EFF, 0xB4009E, 0x61D6D6, 0xF2F2F2,
    ],
    fg: 0xCCCCCC,
    bg: 0x1E1E1E,
    cursor: 0xE0E0E0,
    selection: Selection::Solid { bg: 0x264F78, fg: 0xFFFFFF },
};

/// « Sentier » clair : palette historique (couleurs assombries sur fond blanc).
const SENTIER_LIGHT: SchemeColors = SchemeColors {
    ansi: [
        0x000000, 0xC50F1F, 0x107C10, 0x8A6D00, 0x0037DA, 0x881798, 0x0B6E9E, 0x6E6E6E, 0x505050, 0xE74856,
        0x139E0C, 0xA08000, 0x3B78FF, 0xB4009E, 0x108A8A, 0x303030,
    ],
    fg: 0x1E1E1E,
    bg: 0xFBFBFB,
    cursor: 0x202020,
    selection: Selection::Solid { bg: 0xADD6FF, fg: 0x000000 },
};

/// Les 17 jeux : « Sentier » d'abord (défaut), puis ceux de Windows Terminal
/// dans l'ordre alphabétique. Valeurs relevées dans `defaults.json` (script,
/// vérifié par le test ignoré `v6_table_matches_defaults_json`).
#[rustfmt::skip]
pub const SCHEMES: [Scheme; 17] = [
    Scheme { id: DEFAULT_SCHEME, name: "Sentier", colors: SENTIER_DARK, light: Some(SENTIER_LIGHT), light_bg: false },
    wt("cga", "CGA", [0x000000, 0xAA0000, 0x00AA00, 0xAA5500, 0x0000AA, 0xAA00AA, 0x00AAAA, 0xAAAAAA, 0x555555, 0xFF5555, 0x55FF55, 0xFFFF55, 0x5555FF, 0xFF55FF, 0x55FFFF, 0xFFFFFF], 0xAAAAAA, 0x000000, 0x00AA00, Some(0xFFFFFF)),
    wt("campbell", "Campbell", [0x0C0C0C, 0xC50F1F, 0x13A10E, 0xC19C00, 0x0037DA, 0x881798, 0x3A96DD, 0xCCCCCC, 0x767676, 0xE74856, 0x16C60C, 0xF9F1A5, 0x3B78FF, 0xB4009E, 0x61D6D6, 0xF2F2F2], 0xCCCCCC, 0x0C0C0C, 0xFFFFFF, None),
    wt("campbell-ps", "Campbell Powershell", [0x0C0C0C, 0xC50F1F, 0x13A10E, 0xC19C00, 0x0037DA, 0x881798, 0x3A96DD, 0xCCCCCC, 0x767676, 0xE74856, 0x16C60C, 0xF9F1A5, 0x3B78FF, 0xB4009E, 0x61D6D6, 0xF2F2F2], 0xCCCCCC, 0x012456, 0xFFFFFF, None),
    wt("dark-plus", "Dark+", [0x000000, 0xCD3131, 0x0DBC79, 0xE5E510, 0x2472C8, 0xBC3FBC, 0x11A8CD, 0xE5E5E5, 0x666666, 0xF14C4C, 0x23D18B, 0xF5F543, 0x3B8EEA, 0xD670D6, 0x29B8DB, 0xE5E5E5], 0xCCCCCC, 0x1E1E1E, 0x808080, Some(0xFFFFFF)),
    wt("dimidium", "Dimidium", [0x000000, 0xCF494C, 0x60B442, 0xDB9C11, 0x0575D8, 0xAF5ED2, 0x1DB6BB, 0xBAB7B6, 0x817E7E, 0xFF643B, 0x37E57B, 0xFCCD1A, 0x688DFD, 0xED6FE9, 0x32E0FB, 0xDEE3E4], 0xBAB7B6, 0x141414, 0x37E57B, Some(0x8DB8E5)),
    wt("ibm-5153", "IBM 5153", [0x000000, 0xAA0000, 0x00AA00, 0xC47E00, 0x0000AA, 0xAA00AA, 0x00AAAA, 0xAAAAAA, 0x555555, 0xFF5555, 0x55FF55, 0xFFFF55, 0x5555FF, 0xFF55FF, 0x55FFFF, 0xFFFFFF], 0xAAAAAA, 0x000000, 0x00AA00, Some(0xFFFFFF)),
    wt("one-half-dark", "One Half Dark", [0x282C34, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xDCDFE4, 0x5A6374, 0xE06C75, 0x98C379, 0xE5C07B, 0x61AFEF, 0xC678DD, 0x56B6C2, 0xDCDFE4], 0xDCDFE4, 0x282C34, 0xFFFFFF, None),
    wt("one-half-light", "One Half Light", [0x383A42, 0xE45649, 0x50A14F, 0xC18301, 0x0184BC, 0xA626A4, 0x0997B3, 0xFAFAFA, 0x4F525D, 0xDF6C75, 0x98C379, 0xE4C07A, 0x61AFEF, 0xC577DD, 0x56B5C1, 0xFFFFFF], 0x383A42, 0xFAFAFA, 0x4F525D, Some(0x383A42)),
    wt("ottosson", "Ottosson", [0x000000, 0xBE2C21, 0x3FAE3A, 0xBE9A4A, 0x204DBE, 0xBB54BE, 0x00A7B2, 0xBEBEBE, 0x808080, 0xFF3E30, 0x58EA51, 0xFFC944, 0x2F6AFF, 0xFC74FF, 0x00E1F0, 0xFFFFFF], 0xBEBEBE, 0x000000, 0xFFFFFF, Some(0x92A4FD)),
    wt("solarized-dark", "Solarized Dark", [0x002B36, 0xDC322F, 0x859900, 0xB58900, 0x268BD2, 0xD33682, 0x2AA198, 0xEEE8D5, 0x073642, 0xCB4B16, 0x586E75, 0x657B83, 0x839496, 0x6C71C4, 0x93A1A1, 0xFDF6E3], 0x839496, 0x002B36, 0xFFFFFF, None),
    wt("solarized-light", "Solarized Light", [0x002B36, 0xDC322F, 0x859900, 0xB58900, 0x268BD2, 0xD33682, 0x2AA198, 0xEEE8D5, 0x073642, 0xCB4B16, 0x586E75, 0x657B83, 0x839496, 0x6C71C4, 0x93A1A1, 0xFDF6E3], 0x657B83, 0xFDF6E3, 0x002B36, Some(0x2C4D57)),
    wt("tango-dark", "Tango Dark", [0x000000, 0xCC0000, 0x4E9A06, 0xC4A000, 0x3465A4, 0x75507B, 0x06989A, 0xD3D7CF, 0x555753, 0xEF2929, 0x8AE234, 0xFCE94F, 0x729FCF, 0xAD7FA8, 0x34E2E2, 0xEEEEEC], 0xD3D7CF, 0x000000, 0xFFFFFF, None),
    wt("tango-light", "Tango Light", [0x000000, 0xCC0000, 0x4E9A06, 0xC4A000, 0x3465A4, 0x75507B, 0x06989A, 0xD3D7CF, 0x555753, 0xEF2929, 0x8AE234, 0xFCE94F, 0x729FCF, 0xAD7FA8, 0x34E2E2, 0xEEEEEC], 0x555753, 0xFFFFFF, 0x000000, Some(0x141414)),
    wt("vscode-dark", "VSCode Dark Modern", [0x000000, 0xCD3131, 0x0DBC79, 0xE5E510, 0x2472C8, 0xBC3FBC, 0x11A8CD, 0xE5E5E5, 0x666666, 0xF14C4C, 0x23D18B, 0xF5F543, 0x3B8EEA, 0xD670D6, 0x29B8DB, 0xE5E5E5], 0xCCCCCC, 0x1F1F1F, 0xFFFFFF, Some(0x264F78)),
    wt("vscode-light", "VSCode Light Modern", [0x000000, 0xCD3131, 0x00BC00, 0x949800, 0x0451A5, 0xBC05BC, 0x0598BC, 0x555555, 0x666666, 0xCD3131, 0x14CE14, 0xB5BA00, 0x0451A5, 0xBC05BC, 0x0598BC, 0xA5A5A5], 0x3B3B3B, 0xFFFFFF, 0x000000, Some(0xADD6FF)),
    wt("vintage", "Vintage", [0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0xFF0000, 0x00FF00, 0xFFFF00, 0x0000FF, 0xFF00FF, 0x00FFFF, 0xFFFFFF], 0xC0C0C0, 0x000000, 0xFFFFFF, None),
];

/// Jeu par défaut (« Sentier »).
pub fn default_scheme() -> &'static Scheme {
    match SCHEMES.first() {
        Some(s) => s,
        None => &SENTIER_FALLBACK,
    }
}

/// Repli inatteignable (table non vide), évite toute indexation directe.
static SENTIER_FALLBACK: Scheme = Scheme {
    id: DEFAULT_SCHEME,
    name: "Sentier",
    colors: SENTIER_DARK,
    light: Some(SENTIER_LIGHT),
    light_bg: false,
};

/// Jeu d'après son identifiant ; inconnu, vide, trop long → « Sentier ».
pub fn by_id(id: &str) -> &'static Scheme {
    if id.len() > MAX_DISPLAY_PREF_BYTES {
        return default_scheme();
    }
    SCHEMES.iter().find(|s| s.id == id).unwrap_or_else(default_scheme)
}

/// Rang dans [`SCHEMES`] (liste de l'interface) ; inconnu → 0.
pub fn index_of(id: &str) -> usize {
    SCHEMES.iter().position(|s| s.id == id).unwrap_or(0)
}

/// Jeu d'après son rang dans la liste ; hors bornes → « Sentier ».
pub fn by_index(i: i32) -> &'static Scheme {
    usize::try_from(i).ok().and_then(|i| SCHEMES.get(i)).unwrap_or_else(default_scheme)
}

/// Identifiant stable retenu pour un texte lu (fichier) : identifiant connu,
/// sinon celui du défaut.
pub fn sanitize_id(id: &str) -> &'static str {
    by_id(id).id
}

/// V6 : fond du terminal, réglé À PART du jeu (choix de l'utilisateur) :
/// celui du jeu (défaut, comme Windows Terminal) ou celui de Sentier (clair ou
/// sombre selon le thème de Windows). Identifiants stables (`settings.json`).
pub const BG_SCHEME: &str = "scheme";
pub const BG_SENTIER: &str = "sentier";
/// 7.1.0 : fond aux couleurs du logo (bleu nuit du fond du logo), quel que soit
/// le thème de Windows. Fond du terminal SEULEMENT : aucun thème d'interface.
pub const BG_LOGO: &str = "logo";

/// Fonds proposés, dans l'ordre de la liste des Réglages (identifiants stables).
pub const BG_IDS: [&str; 3] = [BG_SCHEME, BG_SENTIER, BG_LOGO];

/// 7.1.0 : fond du logo (`#172634`, haut du dégradé de `assets/logos/sentier.svg`).
pub const LOGO_BG: u32 = 0x17_26_34;
/// 7.1.0 : texte dérivé du fond du logo (`#E6EEF3`, blanc bleuté), utilisé
/// seulement si le texte du jeu n'atteint pas [`MIN_TEXT_CONTRAST`] sur ce fond :
/// contraste 13,1 : 1 (WCAG AAA).
pub const LOGO_TEXT: u32 = 0xE6_EE_F3;
/// Contraste minimal du texte par défaut sur le fond du logo (WCAG AA, texte normal).
pub const MIN_TEXT_CONTRAST: f32 = 4.5;

/// Identifiant de fond retenu pour un texte lu : `sentier` ou `logo` (exacts),
/// sinon celui du jeu.
pub fn sanitize_bg(s: &str) -> &'static str {
    BG_IDS.iter().copied().find(|id| *id == s).unwrap_or(BG_SCHEME)
}

/// Rang d'un fond dans [`BG_IDS`] (liste des Réglages) ; inconnu → 0 (jeu).
pub fn bg_index(s: &str) -> usize {
    BG_IDS.iter().position(|id| *id == s).unwrap_or(0)
}

/// Fond de rang `i` (valeur venant de l'interface) ; hors bornes → celui du jeu.
pub fn bg_by_index(i: i32) -> &'static str {
    usize::try_from(i).ok().and_then(|i| BG_IDS.get(i)).copied().unwrap_or(BG_SCHEME)
}

/// Luminance relative WCAG 2.x d'une couleur `0xRRGGBB` (0 à 1).
fn relative_luminance(c: u32) -> f32 {
    let lin = |v: u32| {
        let v = f32::from(u8::try_from(v & 0xFF).unwrap_or(0)) / 255.0;
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c >> 16) + 0.7152 * lin(c >> 8) + 0.0722 * lin(c)
}

/// Rapport de contraste WCAG 2.x entre deux couleurs (1 à 21).
pub fn contrast_ratio(a: u32, b: u32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Couleurs effectives : jeu `id` selon le thème, fond remplacé par celui de
/// Sentier si `bg` vaut `sentier` (texte, curseur et sélection du jeu gardés) ;
/// 7.1.0 : par celui du logo si `bg` vaut `logo`, avec le texte par défaut
/// remplacé par [`LOGO_TEXT`] seulement s'il serait illisible (contraste <
/// [`MIN_TEXT_CONTRAST`]) ; les 16 couleurs ANSI du jeu sont gardées.
pub fn effective_colors(id: &str, bg: &str, dark_theme: bool) -> SchemeColors {
    let mut c = by_id(id).colors_for(dark_theme);
    match sanitize_bg(bg) {
        BG_SENTIER => c.bg = default_scheme().colors_for(dark_theme).bg,
        BG_LOGO => {
            c.bg = LOGO_BG;
            if contrast_ratio(c.fg, LOGO_BG) < MIN_TEXT_CONTRAST {
                c.fg = LOGO_TEXT;
            }
        }
        _ => {}
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v6_seventeen_schemes_sixteen_colors_valid() {
        assert_eq!(SCHEMES.len(), 17);
        let mut ids = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for s in &SCHEMES {
            assert!(ids.insert(s.id), "identifiant en double : {}", s.id);
            assert!(names.insert(s.name), "nom en double : {}", s.name);
            assert!(!s.id.is_empty() && s.id.len() <= MAX_DISPLAY_PREF_BYTES, "{}", s.id);
            assert!(
                s.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "{}",
                s.id
            );
            let all = [Some(s.colors), s.light];
            for c in all.iter().flatten() {
                assert_eq!(c.ansi.len(), 16);
                for v in c.ansi.iter().chain([c.fg, c.bg, c.cursor].iter()) {
                    assert!(*v <= 0xFF_FF_FF, "{} : {v:#x}", s.id);
                }
                match c.selection {
                    Selection::Solid { bg, fg } => assert!(bg <= 0xFF_FF_FF && fg <= 0xFF_FF_FF),
                    Selection::Overlay { color } => assert!(color <= 0xFF_FF_FF),
                }
                // Lisibilité minimale : texte différent du fond.
                assert_ne!(c.fg, c.bg, "{}", s.id);
            }
        }
        assert_eq!(default_scheme().id, DEFAULT_SCHEME);
        assert!(default_scheme().light.is_some());
    }

    #[test]
    fn v6_ids_stable_and_lookup_tolerant() {
        // Identifiants STABLES (enregistrés dans settings.json) : ne jamais les changer.
        let expected = [
            "sentier",
            "cga",
            "campbell",
            "campbell-ps",
            "dark-plus",
            "dimidium",
            "ibm-5153",
            "one-half-dark",
            "one-half-light",
            "ottosson",
            "solarized-dark",
            "solarized-light",
            "tango-dark",
            "tango-light",
            "vscode-dark",
            "vscode-light",
            "vintage",
        ];
        let ids: Vec<&str> = SCHEMES.iter().map(|s| s.id).collect();
        assert_eq!(ids, expected);
        for (i, id) in expected.iter().enumerate() {
            assert_eq!(by_id(id).id, *id);
            assert_eq!(index_of(id), i);
            assert_eq!(by_index(i32::try_from(i).unwrap()).id, *id);
        }
        // Inconnus, hostiles, trop longs : « Sentier ».
        let long = "a".repeat(MAX_DISPLAY_PREF_BYTES + 1);
        for bad in
            ["", "Campbell", "CAMPBELL", "campbell ", "x", "sentier\u{0}", "\u{202E}cga", long.as_str()]
        {
            assert_eq!(by_id(bad).id, DEFAULT_SCHEME, "{bad:?}");
            assert_eq!(sanitize_id(bad), DEFAULT_SCHEME);
        }
        for i in [-1, 17, i32::MIN, i32::MAX] {
            assert_eq!(by_index(i).id, DEFAULT_SCHEME);
        }
        assert_eq!(index_of("inconnu"), 0);
    }

    #[test]
    fn v6_light_schemes_flagged_and_theme_variant() {
        let light: Vec<&str> = SCHEMES.iter().filter(|s| s.light_bg).map(|s| s.id).collect();
        assert_eq!(light, ["one-half-light", "solarized-light", "tango-light", "vscode-light"]);
        let s = default_scheme();
        assert_eq!(s.colors_for(true).bg, 0x1E1E1E);
        assert_eq!(s.colors_for(false).bg, 0xFBFBFB);
        // Les jeux de Windows Terminal ne suivent pas le thème.
        let c = by_id("campbell");
        assert_eq!(c.colors_for(true), c.colors_for(false));
        // Sélection absente → voile blanc.
        assert_eq!(c.colors.selection, Selection::Overlay { color: 0xFFFFFF });
    }

    #[test]
    fn v71_logo_background_exact_and_readable() {
        assert_eq!(sanitize_bg("logo"), BG_LOGO);
        for bad in
            ["Logo", "LOGO", " logo", "logo ", "logo\0", "logo\n", "l\u{43e}go", "logos", "logo-sentier", ""]
        {
            assert_eq!(sanitize_bg(bad), BG_SCHEME, "{bad:?}");
            assert_eq!(bg_index(bad), 0, "{bad:?}");
        }
        for (i, id) in BG_IDS.iter().enumerate() {
            assert_eq!(bg_index(id), i);
            assert_eq!(bg_by_index(i32::try_from(i).unwrap()), *id);
        }
        for bad in [-1, 3, 99, i32::MIN, i32::MAX] {
            assert_eq!(bg_by_index(bad), BG_SCHEME, "{bad}");
        }
        // Contraste WCAG : bornes et couleurs du logo (calcul vérifié à part).
        assert!((contrast_ratio(0x000000, 0xFFFFFF) - 21.0).abs() < 0.01);
        assert!((contrast_ratio(0x123456, 0x123456) - 1.0).abs() < 0.001);
        assert!((contrast_ratio(LOGO_TEXT, LOGO_BG) - 13.12).abs() < 0.05);
        // Tous les jeux, deux thèmes : fond EXACT du logo, texte lisible, ANSI,
        // curseur et sélection du jeu gardés ; texte du jeu gardé s'il est lisible.
        for s in &SCHEMES {
            for dark in [true, false] {
                let base = s.colors_for(dark);
                let c = effective_colors(s.id, BG_LOGO, dark);
                assert_eq!(c.bg, LOGO_BG, "{}", s.id);
                assert!(contrast_ratio(c.fg, c.bg) >= MIN_TEXT_CONTRAST, "{} : texte illisible", s.id);
                assert_eq!((c.ansi, c.cursor, c.selection), (base.ansi, base.cursor, base.selection));
                let kept = contrast_ratio(base.fg, LOGO_BG) >= MIN_TEXT_CONTRAST;
                assert_eq!(c.fg, if kept { base.fg } else { LOGO_TEXT }, "{}", s.id);
            }
        }
        // Jeu clair (texte foncé) : texte dérivé du logo ; jeu sombre : texte du jeu.
        assert_eq!(effective_colors("tango-light", BG_LOGO, true).fg, LOGO_TEXT);
        assert_eq!(effective_colors("campbell", BG_LOGO, true).fg, by_id("campbell").colors.fg);
    }

    #[test]
    fn v6_background_choice_separate_from_scheme() {
        assert_eq!(sanitize_bg("sentier"), BG_SENTIER);
        for bad in ["", "scheme", "SENTIER", "jeu", "sentier ", "x"] {
            assert_eq!(sanitize_bg(bad), BG_SCHEME, "{bad:?}");
        }
        let c = effective_colors("campbell-ps", BG_SCHEME, true);
        assert_eq!(c.bg, 0x012456);
        let s = effective_colors("campbell-ps", BG_SENTIER, true);
        assert_eq!(s.bg, 0x1E1E1E);
        assert_eq!((s.fg, s.ansi, s.cursor), (c.fg, c.ansi, c.cursor), "texte du jeu gardé");
        assert_eq!(effective_colors("campbell-ps", BG_SENTIER, false).bg, 0xFBFBFB);
        assert_eq!(effective_colors("inconnu", "inconnu", true), default_scheme().colors);
    }

    /// Recoupe la table avec `defaults.json` (fichier de l'utilisateur, NON
    /// versionné) à la racine du dépôt : `cargo test -p sshclient-core --lib
    /// v6_table_matches_defaults_json -- --ignored`.
    #[test]
    #[ignore]
    fn v6_table_matches_defaults_json() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("defaults.json");
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let start = lines.iter().position(|l| l.trim_start().starts_with("\"schemes\":")).unwrap();
        let end = lines.iter().position(|l| l.trim_start().starts_with("\"themes\":")).unwrap();
        let body: Vec<&str> =
            lines[start + 1..end].iter().copied().filter(|l| !l.trim_start().starts_with("//")).collect();
        let json = body.join("\n");
        let json = json.trim().trim_end_matches(',');
        let v: serde_json::Value = serde_json::from_str(json).unwrap();
        let arr = v.as_array().unwrap();
        assert_eq!(arr.len(), 16);
        let hex = |o: &serde_json::Value, k: &str| -> Option<u32> {
            o.get(k)
                .and_then(|x| x.as_str())
                .map(|s| u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap())
        };
        let keys = [
            "black",
            "red",
            "green",
            "yellow",
            "blue",
            "purple",
            "cyan",
            "white",
            "brightBlack",
            "brightRed",
            "brightGreen",
            "brightYellow",
            "brightBlue",
            "brightPurple",
            "brightCyan",
            "brightWhite",
        ];
        for o in arr {
            let name = o["name"].as_str().unwrap();
            let s = SCHEMES.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("absent : {name}"));
            for (k, v) in keys.iter().zip(s.colors.ansi.iter()) {
                assert_eq!(hex(o, k), Some(*v), "{name} {k}");
            }
            assert_eq!(hex(o, "foreground"), Some(s.colors.fg), "{name}");
            assert_eq!(hex(o, "background"), Some(s.colors.bg), "{name}");
            assert_eq!(hex(o, "cursorColor"), Some(s.colors.cursor), "{name}");
            let sel = hex(o, "selectionBackground").unwrap_or(0xFFFFFF);
            assert_eq!(s.colors.selection, Selection::Overlay { color: sel }, "{name}");
        }
    }
}
