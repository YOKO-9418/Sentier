//! Police du terminal : chargement d'une police système (non embarquée),
//! métriques de cellule et cache borné de glyphes rastérisés (`fontdue`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use sshclient_core::limits::MAX_GLYPH_CACHE;

/// Polices recherchées, par ordre de préférence (fichiers de `%WINDIR%\Fonts`
/// ou des polices installées pour l'utilisateur).
const CANDIDATES: &[(&str, &str)] = &[("Cascadia Mono", "CascadiaMono.ttf"), ("Consolas", "consola.ttf")];

/// Police chargée, partageable entre terminaux (une seule copie en mémoire).
pub struct FontFace {
    /// Famille (police intégrée : Cascadia Mono ou Consolas ; V6 : police choisie).
    pub name: String,
    font: fontdue::Font,
}

impl std::fmt::Debug for FontFace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontFace").field("name", &self.name).finish()
    }
}

fn font_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(w) = std::env::var_os("WINDIR") {
        v.push(PathBuf::from(w).join("Fonts"));
    }
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        v.push(PathBuf::from(l).join("Microsoft").join("Windows").join("Fonts"));
    }
    v
}

impl FontFace {
    /// Charge la première police disponible. I/O bloquante : à appeler hors
    /// du thread UI.
    pub fn load_system() -> Result<Arc<FontFace>, String> {
        for (name, file) in CANDIDATES {
            for dir in font_dirs() {
                let p = dir.join(file);
                // Une police de plus de 32 Mo n'est pas une police monospace attendue.
                let Ok(bytes) = sshclient_core::appfile::read_bounded(&p, 32 * 1024 * 1024) else {
                    continue;
                };
                // 7.1.5 (relecture R1-H) : même contrôle que pour une police choisie.
                if !sshclient_core::fontfile::outline_work_ok(&bytes, 0) {
                    continue;
                }
                if let Ok(f) = Self::from_bytes(name, &bytes) {
                    return Ok(Arc::new(f));
                }
            }
        }
        Err(crate::i18n::app::no_font().into())
    }

    pub fn from_bytes(name: &str, bytes: &[u8]) -> Result<FontFace, String> {
        let settings = fontdue::FontSettings {
            scale: sshclient_core::fontfile::FONT_OUTLINE_SCALE,
            ..fontdue::FontSettings::default()
        };
        let font = fontdue::Font::from_bytes(bytes, settings).map_err(|e| e.to_string())?;
        Ok(FontFace { name: name.to_owned(), font })
    }

    /// V6 : police déjà analysée et vérifiée (`fontlist`).
    pub fn from_font(name: String, font: fontdue::Font) -> FontFace {
        FontFace { name, font }
    }

    /// V6 : police réglée (`family`, vide = intégrée) ; introuvable, refusée,
    /// illisible ou non fixe → police intégrée et raison (message non
    /// bloquant). Bloquant : hors du fil de l'interface.
    pub fn load_configured(
        family: &str,
    ) -> (Result<Arc<FontFace>, String>, Option<super::fontlist::FontError>) {
        if family.is_empty() {
            return (Self::load_system(), None);
        }
        match super::fontlist::load_family(family) {
            Ok((name, font)) => (Ok(Arc::new(Self::from_font(name, font))), None),
            Err(e) => (Self::load_system(), Some(e)),
        }
    }
}

/// Métriques de cellule en pixels physiques.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellMetrics {
    pub width: u32,
    pub height: u32,
    /// Distance du haut de la cellule à la ligne de base.
    pub baseline: u32,
    /// Épaisseur des soulignements.
    pub stroke: u32,
}

/// Glyphe rastérisé (couverture 8 bits).
pub struct Glyph {
    pub left: i32,
    /// Décalage vertical du haut du glyphe par rapport à la ligne de base.
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub coverage: Vec<u8>,
}

/// Rastériseur à une taille donnée, avec cache borné.
pub struct GlyphRaster {
    face: Arc<FontFace>,
    px: f32,
    pub metrics: CellMetrics,
    cache: HashMap<(char, bool), Arc<Glyph>>,
}

fn to_u32(v: f32) -> u32 {
    if v.is_finite() && v > 0.0 {
        // Valeur bornée juste avant : la conversion ne peut pas tronquer.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let r = v.min(10_000.0) as u32;
        r
    } else {
        0
    }
}

impl GlyphRaster {
    pub fn new(face: Arc<FontFace>, px: f32) -> Self {
        let px = px.clamp(4.0, 200.0);
        let lm = face.font.horizontal_line_metrics(px);
        let (ascent, descent, gap) =
            lm.map(|m| (m.ascent, m.descent, m.line_gap)).unwrap_or((px * 0.8, -px * 0.2, 0.0));
        let adv = face.font.metrics('M', px).advance_width;
        let width = to_u32(adv.round()).max(1);
        let height = to_u32((ascent - descent + gap).ceil()).max(1);
        let baseline = to_u32((ascent + gap / 2.0).ceil()).min(height);
        let stroke = to_u32((px / 14.0).round()).max(1);
        Self { face, px, metrics: CellMetrics { width, height, baseline, stroke }, cache: HashMap::new() }
    }

    pub fn px(&self) -> f32 {
        self.px
    }

    pub fn face(&self) -> &Arc<FontFace> {
        &self.face
    }

    /// `true` si la police possède un glyphe pour `c`.
    pub fn has_glyph(&self, c: char) -> bool {
        self.face.font.lookup_glyph_index(c) != 0
    }

    /// Glyphe (mis en cache). Gras simulé par épaississement horizontal.
    pub fn glyph(&mut self, c: char, bold: bool) -> Arc<Glyph> {
        if let Some(g) = self.cache.get(&(c, bold)) {
            return Arc::clone(g);
        }
        if self.cache.len() >= MAX_GLYPH_CACHE {
            // Cache plein : on repart de zéro (simple et borné).
            self.cache.clear();
        }
        // V7 (audit) : boîte du glyphe mesurée AVANT de rastériser (une police
        // piégée pourrait réclamer w × h octets démesurés) ; trop grande → vide.
        let pre = self.face.font.metrics(c, self.px);
        if !super::fontlist::glyph_box_ok(usize::max(pre.width, pre.height), self.px) {
            let g = Arc::new(Glyph { left: 0, top: 0, width: 0, height: 0, coverage: Vec::new() });
            self.cache.insert((c, bold), Arc::clone(&g));
            return g;
        }
        let (m, mut cov) = self.face.font.rasterize(c, self.px);
        let mut width = u32::try_from(m.width).unwrap_or(0);
        let height = u32::try_from(m.height).unwrap_or(0);
        if bold && width > 0 {
            cov = embolden(&cov, m.width, m.height);
            width = width.saturating_add(1);
        }
        let g = Arc::new(Glyph {
            left: m.xmin,
            top: m.ymin.saturating_add(i32::try_from(m.height).unwrap_or(0)),
            width,
            height,
            coverage: cov,
        });
        self.cache.insert((c, bold), Arc::clone(&g));
        g
    }

    pub fn cache_len(&self) -> usize {
        self.cache.len()
    }
}

/// Gras synthétique : chaque pixel prend le max de lui-même et de son voisin
/// de gauche (le glyphe s'élargit d'un pixel).
fn embolden(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let nw = w.saturating_add(1);
    let mut out = vec![0u8; nw.saturating_mul(h)];
    for (y, row) in src.chunks_exact(w.max(1)).take(h).enumerate() {
        let Some(dst) = out.get_mut(y * nw..(y + 1) * nw) else { continue };
        let mut prev = 0u8;
        for (x, d) in dst.iter_mut().enumerate() {
            let cur = row.get(x).copied().unwrap_or(0);
            *d = cur.max(prev);
            prev = cur;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embolden_widens() {
        let src = [0u8, 255, 0, 0, 128, 0];
        let out = embolden(&src, 3, 2);
        assert_eq!(out, vec![0, 255, 255, 0, 0, 128, 128, 0]);
    }

    #[test]
    fn conversions_are_bounded() {
        assert_eq!(to_u32(f32::NAN), 0);
        assert_eq!(to_u32(-3.0), 0);
        assert_eq!(to_u32(1e30), 10_000);
    }
}
