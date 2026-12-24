//! Palette du terminal (jeu de couleurs de `core::schemes`, V6) et table des
//! 256 couleurs xterm.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use sshclient_core::schemes::{self, SchemeColors, Selection};

/// Rendu de la sélection (voir `core::schemes::Selection`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionStyle {
    /// Fond et texte remplacés.
    Solid { bg: Rgb, fg: Rgb },
    /// Voile de `color` posé sur le fond (opacité `SELECTION_OVERLAY_PCT`), texte inchangé.
    Overlay { color: Rgb },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    pub ansi: [Rgb; 16],
    pub fg: Rgb,
    pub bg: Rgb,
    pub cursor: Rgb,
    pub selection: SelectionStyle,
}

const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    Rgb { r, g, b }
}

/// `0xRRGGBB` → `Rgb` (les bits au-delà de 24 sont ignorés).
pub const fn from_u32(c: u32) -> Rgb {
    let [_, r, g, b] = c.to_be_bytes();
    rgb(r, g, b)
}

impl Palette {
    /// Palette d'un jeu de couleurs.
    pub fn from_colors(c: &SchemeColors) -> Self {
        let mut ansi = [rgb(0, 0, 0); 16];
        for (d, s) in ansi.iter_mut().zip(c.ansi.iter()) {
            *d = from_u32(*s);
        }
        let selection = match c.selection {
            Selection::Solid { bg, fg } => SelectionStyle::Solid { bg: from_u32(bg), fg: from_u32(fg) },
            Selection::Overlay { color } => SelectionStyle::Overlay { color: from_u32(color) },
        };
        Self { ansi, fg: from_u32(c.fg), bg: from_u32(c.bg), cursor: from_u32(c.cursor), selection }
    }

    /// Palette du jeu `id` (inconnu → « Sentier ») pour le thème de Windows.
    pub fn for_scheme(id: &str, dark_theme: bool) -> Self {
        Self::from_colors(&schemes::by_id(id).colors_for(dark_theme))
    }

    /// V6 : palette effective : jeu `id`, fond `bg` (« scheme » ou « sentier »).
    pub fn effective(id: &str, bg: &str, dark_theme: bool) -> Self {
        Self::from_colors(&schemes::effective_colors(id, bg, dark_theme))
    }

    /// « Sentier » sombre (palette historique).
    pub fn dark() -> Self {
        Self::for_scheme(schemes::DEFAULT_SCHEME, true)
    }

    /// « Sentier » clair (palette historique).
    pub fn light() -> Self {
        Self::for_scheme(schemes::DEFAULT_SCHEME, false)
    }

    /// Couleurs (fond, texte) d'une cellule sélectionnée.
    pub fn selected(&self, fg: Rgb, bg: Rgb) -> (Rgb, Rgb) {
        match self.selection {
            SelectionStyle::Solid { bg, fg } => (fg, bg),
            SelectionStyle::Overlay { color } => (fg, mix(bg, color, schemes::SELECTION_OVERLAY_PCT)),
        }
    }

    /// Couleur indexée 0..=255 (16 ANSI, cube 6×6×6, rampe de gris).
    pub fn indexed(&self, i: u8) -> Rgb {
        match i {
            0..=15 => self.ansi.get(usize::from(i)).copied().unwrap_or(self.fg),
            16..=231 => {
                let n = i - 16;
                let level = |v: u8| if v == 0 { 0 } else { v.saturating_mul(40).saturating_add(55) };
                rgb(level(n / 36), level((n / 6) % 6), level(n % 6))
            }
            232..=255 => {
                let v = (i - 232).saturating_mul(10).saturating_add(8);
                rgb(v, v, v)
            }
        }
    }

    /// Résout une couleur de cellule. `overrides` = couleurs redéfinies par
    /// le distant (OSC 4/10/11). `bold` éclaircit les 8 couleurs de base.
    pub fn resolve(&self, c: Color, overrides: &Colors, bold: bool) -> Rgb {
        match c {
            Color::Spec(rgb) => rgb,
            Color::Indexed(i) => {
                let i = if bold && i < 8 { i + 8 } else { i };
                overrides[usize::from(i)].unwrap_or_else(|| self.indexed(i))
            }
            Color::Named(n) => self.named(n, overrides, bold),
        }
    }

    fn named(&self, n: NamedColor, overrides: &Colors, bold: bool) -> Rgb {
        let idx = n as usize;
        if let Some(c) = overrides[n] {
            return c;
        }
        match n {
            NamedColor::Foreground | NamedColor::BrightForeground => self.fg,
            NamedColor::Background => self.bg,
            NamedColor::Cursor => self.cursor,
            NamedColor::DimForeground => dim(self.fg),
            NamedColor::DimBlack
            | NamedColor::DimRed
            | NamedColor::DimGreen
            | NamedColor::DimYellow
            | NamedColor::DimBlue
            | NamedColor::DimMagenta
            | NamedColor::DimCyan
            | NamedColor::DimWhite => {
                let base = idx.saturating_sub(NamedColor::DimBlack as usize);
                dim(self.ansi.get(base).copied().unwrap_or(self.fg))
            }
            _ => {
                let i = if bold && idx < 8 { idx + 8 } else { idx };
                self.ansi.get(i).copied().unwrap_or(self.fg)
            }
        }
    }
}

/// Atténue une couleur (attribut « faible »).
pub fn dim(c: Rgb) -> Rgb {
    let f = |v: u8| u8::try_from(u16::from(v) * 2 / 3).unwrap_or(v);
    rgb(f(c.r), f(c.g), f(c.b))
}

/// Mélange `top` sur `base` à `pct` % (borné à 100).
pub fn mix(base: Rgb, top: Rgb, pct: u8) -> Rgb {
    let a = u16::from(pct.min(100));
    let f =
        |b: u8, t: u8| u8::try_from((u16::from(t) * a + u16::from(b) * (100 - a) + 50) / 100).unwrap_or(t);
    rgb(f(base.r, top.r), f(base.g, top.g), f(base.b, top.b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_and_gray() {
        let p = Palette::dark();
        assert_eq!(p.indexed(16), rgb(0, 0, 0));
        assert_eq!(p.indexed(231), rgb(255, 255, 255));
        assert_eq!(p.indexed(196), rgb(255, 0, 0));
        assert_eq!(p.indexed(232), rgb(8, 8, 8));
        assert_eq!(p.indexed(255), rgb(238, 238, 238));
        assert_eq!(p.indexed(1), p.ansi[1]);
    }

    #[test]
    fn resolve_named_bold_and_overrides() {
        let p = Palette::dark();
        let mut o = Colors::default();
        assert_eq!(p.resolve(Color::Named(NamedColor::Red), &o, false), p.ansi[1]);
        assert_eq!(p.resolve(Color::Named(NamedColor::Red), &o, true), p.ansi[9]);
        assert_eq!(p.resolve(Color::Named(NamedColor::Background), &o, true), p.bg);
        assert_eq!(p.resolve(Color::Spec(rgb(1, 2, 3)), &o, false), rgb(1, 2, 3));
        o[3] = Some(rgb(9, 9, 9));
        assert_eq!(p.resolve(Color::Indexed(3), &o, false), rgb(9, 9, 9));
        assert_eq!(p.resolve(Color::Named(NamedColor::DimRed), &Colors::default(), false), dim(p.ansi[1]));
    }
    /// Palette sombre (proche de Campbell, contraste renforcé).
    fn historical_dark() -> Palette {
        Palette {
            ansi: [
                rgb(0x0c, 0x0c, 0x0c),
                rgb(0xc5, 0x0f, 0x1f),
                rgb(0x13, 0xa1, 0x0e),
                rgb(0xc1, 0x9c, 0x00),
                rgb(0x3b, 0x78, 0xff),
                rgb(0x88, 0x17, 0x98),
                rgb(0x3a, 0x96, 0xdd),
                rgb(0xcc, 0xcc, 0xcc),
                rgb(0x76, 0x76, 0x76),
                rgb(0xe7, 0x48, 0x56),
                rgb(0x16, 0xc6, 0x0c),
                rgb(0xf9, 0xf1, 0xa5),
                rgb(0x6e, 0x9e, 0xff),
                rgb(0xb4, 0x00, 0x9e),
                rgb(0x61, 0xd6, 0xd6),
                rgb(0xf2, 0xf2, 0xf2),
            ],
            fg: rgb(0xcc, 0xcc, 0xcc),
            bg: rgb(0x1e, 0x1e, 0x1e),
            cursor: rgb(0xe0, 0xe0, 0xe0),
            selection: SelectionStyle::Solid { bg: rgb(0x26, 0x4f, 0x78), fg: rgb(0xff, 0xff, 0xff) },
        }
    }

    /// Palette claire (couleurs assombries pour rester lisibles sur blanc).
    fn historical_light() -> Palette {
        Palette {
            ansi: [
                rgb(0x00, 0x00, 0x00),
                rgb(0xc5, 0x0f, 0x1f),
                rgb(0x10, 0x7c, 0x10),
                rgb(0x8a, 0x6d, 0x00),
                rgb(0x00, 0x37, 0xda),
                rgb(0x88, 0x17, 0x98),
                rgb(0x0b, 0x6e, 0x9e),
                rgb(0x6e, 0x6e, 0x6e),
                rgb(0x50, 0x50, 0x50),
                rgb(0xe7, 0x48, 0x56),
                rgb(0x13, 0x9e, 0x0c),
                rgb(0xa0, 0x80, 0x00),
                rgb(0x3b, 0x78, 0xff),
                rgb(0xb4, 0x00, 0x9e),
                rgb(0x10, 0x8a, 0x8a),
                rgb(0x30, 0x30, 0x30),
            ],
            fg: rgb(0x1e, 0x1e, 0x1e),
            bg: rgb(0xfb, 0xfb, 0xfb),
            cursor: rgb(0x20, 0x20, 0x20),
            selection: SelectionStyle::Solid { bg: rgb(0xad, 0xd6, 0xff), fg: rgb(0x00, 0x00, 0x00) },
        }
    }

    /// V6 : le jeu « Sentier » (défaut) reproduit EXACTEMENT les palettes
    /// historiques (valeurs d'avant la V6, recopiées du code de `v5-2-1-final`).
    #[test]
    fn v6_sentier_equals_historical_palettes() {
        assert_eq!(Palette::dark(), historical_dark());
        assert_eq!(Palette::light(), historical_light());
        assert_eq!(Palette::for_scheme("inconnu", true), historical_dark());
        assert_eq!(Palette::for_scheme("", false), historical_light());
    }

    #[test]
    fn v6_selection_solid_or_overlay() {
        let s = Palette::dark();
        let (fg, bg) = s.selected(rgb(1, 2, 3), rgb(4, 5, 6));
        assert_eq!((fg, bg), (rgb(0xff, 0xff, 0xff), rgb(0x26, 0x4f, 0x78)));
        // Voile blanc à 30 % sur noir : texte inchangé, fond éclairci.
        let c = Palette::for_scheme("campbell", true);
        let (fg, bg) = c.selected(rgb(10, 20, 30), rgb(0, 0, 0));
        assert_eq!(fg, rgb(10, 20, 30));
        assert_eq!(bg, rgb(77, 77, 77));
        assert_eq!(mix(rgb(0, 0, 0), rgb(255, 255, 255), 0), rgb(0, 0, 0));
        assert_eq!(mix(rgb(0, 0, 0), rgb(255, 255, 255), 100), rgb(255, 255, 255));
        assert_eq!(mix(rgb(0, 0, 0), rgb(255, 255, 255), 255), rgb(255, 255, 255));
        assert_eq!(from_u32(0xFF12_3456), rgb(0x12, 0x34, 0x56));
        // Les 17 jeux donnent une palette, chacun dans les deux thèmes.
        for sc in &schemes::SCHEMES {
            for dark in [true, false] {
                let p = Palette::for_scheme(sc.id, dark);
                assert_ne!(p.fg, p.bg, "{}", sc.id);
            }
        }
    }
}
