//! Rendu logiciel de la grille dans un tampon RGBA (pixels physiques).
//!
//! Seules les lignes endommagées sont redessinées (dommages fournis par
//! `Term::damage`) ; un rendu complet n'a lieu qu'au redimensionnement, au
//! changement de thème, de police, de sélection ou de défilement.

use std::collections::BTreeSet;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{point_to_viewport, TermDamage};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use super::emu::Emulator;
use super::font::GlyphRaster;
use super::palette::{dim, Palette};

/// Tampon RGBA8 (non prémultiplié, opaque).
/// 7.1.3 : tampon Slint à compteur de références, PARTAGÉ avec l'image affichée
/// (`image`, sans copie) : un seul tampon au repos (avant : celui-ci plus une
/// copie par image). Une écriture pendant que l'image est encore affichée copie
/// d'abord le tampon (copie à l'écriture de `SharedVector`) : l'image affichée
/// n'est jamais modifiée et le rendu partiel repart du contenu complet.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    buf: SharedPixelBuffer<Rgba8Pixel>,
}

impl Frame {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, buf: SharedPixelBuffer::new(width, height) }
    }

    /// Pixels (RGBA8, ligne par ligne).
    pub fn pixels(&self) -> &[u8] {
        self.buf.as_bytes()
    }

    /// Image Slint qui partage le tampon (aucune copie).
    pub fn image(&self) -> Image {
        Image::from_rgba8(self.buf.clone())
    }

    fn row_mut(&mut self, y: u32) -> Option<&mut [u8]> {
        let stride = usize::try_from(self.width).ok()?.checked_mul(4)?;
        let start = usize::try_from(y).ok()?.checked_mul(stride)?;
        self.buf.make_mut_bytes().get_mut(start..start.checked_add(stride)?)
    }

    fn fill_rect(&mut self, x: u32, y: u32, w: u32, h: u32, c: Rgb) {
        self.fill_rect_a(x, y, w, h, c, 255);
    }

    /// Remplit un rectangle d'une couleur d'opacité `alpha` (V6 : 0 = fond
    /// transparent, laissé au fond translucide du terminal dans l'interface).
    fn fill_rect_a(&mut self, x: u32, y: u32, w: u32, h: u32, c: Rgb, alpha: u8) {
        let x_end = x.saturating_add(w).min(self.width);
        let y_end = y.saturating_add(h).min(self.height);
        if x >= x_end {
            return;
        }
        let (Ok(a), Ok(b)) = (usize::try_from(x), usize::try_from(x_end)) else { return };
        for yy in y..y_end {
            if let Some(row) = self.row_mut(yy) {
                if let Some(span) = row.get_mut(a * 4..b * 4) {
                    for px in span.as_chunks_mut::<4>().0 {
                        *px = [c.r, c.g, c.b, alpha];
                    }
                }
            }
        }
    }

    /// Mélange une couverture 8 bits de couleur `fg` au pixel (x, y). Pixel
    /// opaque : mélange des couleurs (comme avant la V6). Pixel transparent ou
    /// translucide (V6) : composition « par-dessus » non prémultipliée ; un
    /// pixel entièrement couvert devient opaque (le texte reste opaque).
    fn blend(&mut self, x: i64, y: i64, alpha: u8, fg: Rgb) {
        if alpha == 0 || x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return;
        }
        let (Ok(xu), Ok(yu)) = (u32::try_from(x), u32::try_from(y)) else { return };
        let Some(row) = self.row_mut(yu) else { return };
        let Ok(xi) = usize::try_from(xu) else { return };
        let Some([r, g, b, da]) = row.get_mut(xi * 4..xi * 4 + 4) else { return };
        let a = u32::from(alpha);
        let d = u32::from(*da);
        if d == 255 {
            for (dst, src) in [r, g, b].into_iter().zip([fg.r, fg.g, fg.b]) {
                let v = (u32::from(src) * a + u32::from(*dst) * (255 - a) + 127) / 255;
                *dst = u8::try_from(v).unwrap_or(255);
            }
            return;
        }
        // out_a = a + d (1 − a) ; out = (src·a + dst·d (1 − a)) / out_a.
        let dw = d * (255 - a) / 255;
        let out_a = a + dw;
        if out_a == 0 {
            return;
        }
        for (dst, src) in [r, g, b].into_iter().zip([fg.r, fg.g, fg.b]) {
            let v = (u32::from(src) * a + u32::from(*dst) * dw + out_a / 2) / out_a;
            *dst = u8::try_from(v).unwrap_or(255);
        }
        *da = u8::try_from(out_a).unwrap_or(255);
    }
}

/// État de rendu d'un terminal.
pub struct Renderer {
    pub raster: GlyphRaster,
    pub frame: Frame,
    pub palette: Palette,
    /// V6 : fond par défaut transparent (alpha 0) : la transparence du
    /// terminal est active, le fond (translucide) est dessiné par l'interface.
    pub clear_bg: bool,
    /// Ligne et colonne du curseur au dernier rendu (pour l'effacer).
    last_cursor_line: Option<usize>,
    /// Statistique : nombre de lignes redessinées au dernier rendu.
    pub last_rows_drawn: usize,
}

impl Renderer {
    pub fn new(raster: GlyphRaster, palette: Palette) -> Self {
        Self {
            raster,
            frame: Frame::new(1, 1),
            palette,
            clear_bg: false,
            last_cursor_line: None,
            last_rows_drawn: 0,
        }
    }

    /// Taille du tampon pour une grille donnée.
    pub fn frame_size(&self, cols: u16, rows: u16) -> (u32, u32) {
        let m = self.raster.metrics;
        (u32::from(cols).saturating_mul(m.width), u32::from(rows).saturating_mul(m.height))
    }

    /// Dessine les lignes modifiées. Renvoie `true` si quelque chose a été dessiné.
    pub fn render(&mut self, emu: &mut Emulator, focused: bool) -> bool {
        let size = emu.size();
        let (w, h) = self.frame_size(size.cols, size.rows);
        let mut full = emu.force_full;
        if self.frame.width != w || self.frame.height != h {
            self.frame = Frame::new(w, h);
            full = true;
        }
        let rows = usize::from(size.rows);
        let mut lines: BTreeSet<usize> = BTreeSet::new();
        match emu.term.damage() {
            TermDamage::Full => full = true,
            TermDamage::Partial(it) => {
                for d in it {
                    lines.insert(d.line);
                }
            }
        }
        // Le curseur peut avoir quitté une ligne sans qu'elle soit endommagée.
        if let Some(l) = self.last_cursor_line {
            lines.insert(l);
        }
        emu.term.reset_damage();
        emu.force_full = false;
        if full {
            lines = (0..rows).collect();
        }
        if lines.is_empty() {
            self.last_rows_drawn = 0;
            return false;
        }
        self.draw_lines(emu, &lines, focused);
        self.last_rows_drawn = lines.len();
        true
    }

    fn draw_lines(&mut self, emu: &Emulator, lines: &BTreeSet<usize>, focused: bool) {
        let term = &emu.term;
        let display_offset = term.grid().display_offset();
        let colors = term.colors();
        let selection = emu.selection_range();
        let (cursor_shape, cursor) = emu.cursor();
        let cols = term.columns();
        let m = self.raster.metrics;
        let pal = self.palette.clone();

        // Position du curseur dans la fenêtre visible.
        let cursor_vp = if cursor_shape == CursorShape::Hidden {
            None
        } else {
            point_to_viewport(display_offset, cursor)
        };
        self.last_cursor_line = cursor_vp.map(|p| p.line);

        let grid = term.grid();
        for &vl in lines {
            let Ok(vl_i32) = i32::try_from(vl) else { continue };
            let Ok(off) = i32::try_from(display_offset) else { continue };
            let line = Line(vl_i32 - off);
            if vl >= term.screen_lines() || line < grid.topmost_line() {
                continue;
            }
            let row = &grid[line];
            let y0 = u32::try_from(vl).unwrap_or(0).saturating_mul(m.height);
            // Passe 1 : fonds. Passe 2 : glyphes (un caractère large déborde
            // sur la cellule suivante, qui ne doit pas l'effacer).
            let mut glyphs: Vec<(u32, char, bool, Rgb, Flags)> = Vec::with_capacity(cols);
            for col in 0..cols {
                let cell = &row[Column(col)];
                let flags = cell.flags;
                let bold = flags.contains(Flags::BOLD);
                let mut fg = pal.resolve(cell.fg, colors, bold);
                let mut bg = pal.resolve(cell.bg, colors, false);
                // V6 : fond PAR DÉFAUT (non redéfini par OSC 11) d'une cellule
                // ordinaire : seul candidat à la transparence.
                let mut default_bg = cell.bg == Color::Named(NamedColor::Background)
                    && colors[NamedColor::Background].is_none();
                if flags.contains(Flags::DIM) {
                    fg = dim(fg);
                }
                if flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                    default_bg = false;
                }
                let point = Point::new(line, Column(col));
                if selection.is_some_and(|s| s.contains(point)) {
                    (fg, bg) = pal.selected(fg, bg);
                    default_bg = false;
                }
                let is_cursor = cursor_vp.is_some_and(|p| p.line == vl && p.column.0 == col);
                if is_cursor && focused && cursor_shape == CursorShape::Block {
                    fg = bg;
                    bg = pal.cursor;
                    default_bg = false;
                }
                let hidden = flags.contains(Flags::HIDDEN);
                let x0 = u32::try_from(col).unwrap_or(0).saturating_mul(m.width);
                let alpha = if self.clear_bg && default_bg { 0 } else { 255 };
                self.frame.fill_rect_a(x0, y0, m.width, m.height, bg, alpha);
                if is_cursor && !(focused && cursor_shape == CursorShape::Block) {
                    self.draw_cursor_outline(x0, y0, cursor_shape, focused);
                }
                // Texte masqué : rien n'est dessiné (avant la V6 : dessiné dans
                // la couleur du fond, même rendu sur fond opaque).
                if !flags.contains(Flags::WIDE_CHAR_SPACER) && !hidden {
                    glyphs.push((x0, cell.c, bold, fg, flags));
                }
            }
            for (x0, c, bold, fg, flags) in glyphs {
                if c != ' ' && c != '\t' {
                    self.draw_glyph(x0, y0, c, bold, fg);
                }
                let span = if flags.contains(Flags::WIDE_CHAR) { m.width.saturating_mul(2) } else { m.width };
                if flags.intersects(Flags::ALL_UNDERLINES) {
                    let bottom = y0.saturating_add(m.height).saturating_sub(m.stroke);
                    let uy = y0.saturating_add(m.baseline).saturating_add(m.stroke).min(bottom);
                    self.frame.fill_rect(x0, uy, span, m.stroke, fg);
                }
                if flags.contains(Flags::STRIKEOUT) {
                    let sy = y0.saturating_add(m.height / 2);
                    self.frame.fill_rect(x0, sy, span, m.stroke, fg);
                }
            }
        }
    }

    fn draw_cursor_outline(&mut self, x0: u32, y0: u32, shape: CursorShape, focused: bool) {
        let m = self.raster.metrics;
        let c = self.palette.cursor;
        let s = m.stroke;
        match (shape, focused) {
            (CursorShape::Beam, true) => self.frame.fill_rect(x0, y0, s.max(2), m.height, c),
            (CursorShape::Underline, true) => {
                self.frame.fill_rect(x0, y0 + m.height.saturating_sub(s.max(2)), m.width, s.max(2), c)
            }
            _ => {
                // Bloc creux : curseur sans focus, ou forme « HollowBlock ».
                self.frame.fill_rect(x0, y0, m.width, s, c);
                self.frame.fill_rect(x0, y0 + m.height.saturating_sub(s), m.width, s, c);
                self.frame.fill_rect(x0, y0, s, m.height, c);
                self.frame.fill_rect(x0 + m.width.saturating_sub(s), y0, s, m.height, c);
            }
        }
    }

    fn draw_glyph(&mut self, x0: u32, y0: u32, c: char, bold: bool, fg: Rgb) {
        let m = self.raster.metrics;
        if !self.raster.has_glyph(c) {
            // Glyphe absent de la police : petit cadre, jamais de panique.
            let inset = m.width / 5;
            let w = m.width.saturating_sub(inset * 2).max(1);
            let h = m.height.saturating_sub(inset * 4).max(1);
            let (x, y) = (x0 + inset, y0 + inset * 2);
            self.frame.fill_rect(x, y, w, 1, fg);
            self.frame.fill_rect(x, y + h - 1, w, 1, fg);
            self.frame.fill_rect(x, y, 1, h, fg);
            self.frame.fill_rect(x + w - 1, y, 1, h, fg);
            return;
        }
        let g = self.raster.glyph(c, bold);
        let gw = usize::try_from(g.width).unwrap_or(0);
        if gw == 0 {
            return;
        }
        let ox = i64::from(x0) + i64::from(g.left);
        let oy = i64::from(y0) + i64::from(m.baseline) - i64::from(g.top);
        for (gy, row) in g.coverage.chunks_exact(gw).enumerate() {
            let Ok(gy) = i64::try_from(gy) else { break };
            for (gx, &a) in row.iter().enumerate() {
                let Ok(gx) = i64::try_from(gx) else { break };
                self.frame.blend(ox + gx, oy + gy, a, fg);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::emu::GridSize;
    use crate::term::font::FontFace;

    fn renderer() -> Option<Renderer> {
        let face = FontFace::load_system().ok()?;
        Some(Renderer::new(GlyphRaster::new(face, 16.0), Palette::dark()))
    }

    #[test]
    fn renders_only_damaged_lines() {
        let Some(mut r) = renderer() else { return };
        let mut e = Emulator::with_defaults(GridSize { cols: 80, rows: 24 });
        assert!(r.render(&mut e, true));
        assert_eq!(r.last_rows_drawn, 24);
        // Rien n'a changé : aucun rendu.
        assert!(!r.render(&mut e, true) || r.last_rows_drawn <= 1);
        e.feed(b"\x1b[10;1Hhello");
        assert!(r.render(&mut e, true));
        assert!(r.last_rows_drawn <= 3, "lignes redessinées : {}", r.last_rows_drawn);
        let (w, h) = r.frame_size(80, 24);
        assert_eq!(r.frame.pixels().len(), usize::try_from(w * h * 4).unwrap());
    }

    #[test]
    fn sizes_80x24_to_200x60() {
        let Some(mut r) = renderer() else { return };
        for (c, l) in [(80u16, 24u16), (132, 43), (200, 60)] {
            let mut e = Emulator::with_defaults(GridSize { cols: c, rows: l });
            e.feed("\x1b[1;31mrouge\x1b[0m 日本 ─│┼ \x1b[7minv\x1b[0m\r\n".as_bytes());
            r.render(&mut e, true);
            assert_eq!(r.frame.width, u32::from(c) * r.raster.metrics.width);
            // Des pixels de couleur rouge vive (texte) sont présents.
            let red = r
                .frame
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|&[rr, gg, bb, _]| rr > 200 && gg < 120 && bb < 120);
            assert!(red);
        }
    }

    /// 7.1.3 : l'image affichée partage le tampon du rendu (un seul tampon au
    /// repos ; avant, `view.rs` en faisait une copie à chaque image : pointeurs
    /// différents) ; un rendu partiel pendant qu'elle est affichée ne la modifie
    /// jamais et donne exactement les pixels d'un rendu sans image partagée.
    #[test]
    fn v713_single_buffer_shared_with_image_same_pixels() {
        let (Some(mut a), Some(mut b)) = (renderer(), renderer()) else { return };
        let grid = GridSize { cols: 80, rows: 24 };
        let (mut ea, mut eb) = (Emulator::with_defaults(grid), Emulator::with_defaults(grid));
        let text = "\x1b[1;31mrouge\x1b[0m 日本 ─│┼ \x1b[7minv\x1b[0m\r\nligne 2".as_bytes();
        ea.feed(text);
        eb.feed(text);
        assert!(a.render(&mut ea, true) && b.render(&mut eb, true));
        let shown = a.frame.image().to_rgba8().unwrap();
        assert_eq!(shown.as_bytes().as_ptr(), a.frame.pixels().as_ptr(), "un seul tampon au repos");
        assert_eq!(shown.as_bytes(), b.frame.pixels(), "image = rendu");
        let before = shown.as_bytes().to_vec();
        ea.feed(b"\x1b[5;1Hhello");
        eb.feed(b"\x1b[5;1Hhello");
        assert!(a.render(&mut ea, true) && b.render(&mut eb, true));
        assert!(a.last_rows_drawn <= 3, "rendu partiel : {}", a.last_rows_drawn);
        assert_eq!(shown.as_bytes(), &before[..], "image affichée jamais modifiée");
        assert_ne!(a.frame.pixels(), &before[..]);
        assert_eq!(a.frame.pixels(), b.frame.pixels(), "pixels identiques à un rendu sans partage");
        drop(shown);
        let next = a.frame.image().to_rgba8().unwrap();
        assert_eq!(next.as_bytes().as_ptr(), a.frame.pixels().as_ptr());
    }

    /// 7.1.5 (audit) : moitié de caractère large restée seule en première colonne, sous
    /// le curseur : le rendu paniquait, donc l'application se fermait.
    #[test]
    fn v715_half_erased_wide_char_is_drawn() {
        let Some(mut r) = renderer() else { return };
        for text in ["漢\r\x1b[P", "😀\r\x1b[P", "漢漢a\r\x1b[3P", "\x1b[?25l漢\r\x1b[P"] {
            let mut e = Emulator::with_defaults(GridSize { cols: 20, rows: 4 });
            e.feed(text.as_bytes());
            assert!(r.render(&mut e, true), "{text:?}");
            e.select_all();
            r.render(&mut e, false);
        }
    }

    /// Capture visuelle (à inspecter puis supprimer) : `cargo test -- --ignored capture`.
    #[test]
    #[ignore]
    fn capture_term_png() {
        let Some(mut r) = renderer() else { return };
        for (name, pal) in [("sombre", Palette::dark()), ("clair", Palette::light())] {
            r.palette = pal;
            let mut e = Emulator::with_defaults(GridSize { cols: 80, rows: 24 });
            let mut s = String::from("\x1b[1mGras\x1b[0m \x1b[4mSouligné\x1b[0m \x1b[7mInversé\x1b[0m \x1b[2mFaible\x1b[0m \x1b[9mBarré\x1b[0m\r\n");
            for i in 0..16 {
                s.push_str(&format!("\x1b[38;5;{i}m█{i:02}\x1b[0m "));
            }
            s.push_str("\r\n");
            for i in 0..36 {
                s.push_str(&format!("\x1b[48;5;{}m  ", 16 + i * 6));
            }
            s.push_str("\x1b[0m\r\n\x1b[38;2;255;128;0mTruecolor orange\x1b[0m 日本語 éàçù ─│┼╔═╗ ✓ λ\r\n");
            s.push_str("user@hôte:~$ ls -la\r\ndrwxr-xr-x  2 user user 4096 nov. 14 12:00 \x1b[1;34mdossier\x1b[0m\r\n");
            s.push_str("-rw-r--r--  1 user user  220 nov. 14 12:00 fichier.txt\r\nuser@hôte:~$ ");
            e.feed(s.as_bytes());
            r.render(&mut e, true);
            let png = crate::png::encode_rgba(r.frame.width, r.frame.height, r.frame.pixels()).unwrap();
            let p = sshclient_core::testutil::sandbox_root().join(format!("capture-terminal-{name}.png"));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, png).unwrap();
        }
    }
}
