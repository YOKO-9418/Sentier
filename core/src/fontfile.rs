//! V6 : lecture MINIMALE de l'en-tête d'un fichier de police (OpenType/TrueType,
//! collection `.ttc`) pour savoir, sans charger la police, quelles faces se
//! déclarent à chasse fixe (`post.isFixedPitch`). Entrée non fiable : chaque
//! lecture est bornée (`limits`), chaque calcul vérifié, aucune panique ; un
//! en-tête invalide = aucune face retenue. La police retenue est ensuite
//! VÉRIFIÉE par mesure des avances (`fontdue`, côté application).
//!
//! L'accès au fichier est fourni par l'appelant (`read_at`) : module pur, testable.

use crate::limits::{MAX_FONT_COLLECTION_FACES, MAX_FONT_FILE_BYTES, MAX_FONT_TABLES};

/// Lecture de `buf.len()` octets à la position donnée ; `false` = échec.
pub type ReadAt<'a> = dyn FnMut(u64, &mut [u8]) -> bool + 'a;

fn be_u16(b: &[u8], at: usize) -> Option<u16> {
    let s = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([*s.first()?, *s.get(1)?]))
}

fn be_u32(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([*s.first()?, *s.get(1)?, *s.get(2)?, *s.get(3)?]))
}

fn read_vec(read_at: &mut ReadAt<'_>, file_len: u64, at: u64, len: usize) -> Option<Vec<u8>> {
    let end = at.checked_add(u64::try_from(len).ok()?)?;
    if end > file_len {
        return None;
    }
    let mut v = vec![0u8; len];
    read_at(at, &mut v).then_some(v)
}

/// Indicateur « chasse fixe » d'une face commençant à `offset` (table `post`).
fn face_fixed_pitch(read_at: &mut ReadAt<'_>, file_len: u64, offset: u64) -> Option<bool> {
    let head = read_vec(read_at, file_len, offset, 12)?;
    let version = be_u32(&head, 0)?;
    // 0x00010000 (TrueType), « OTTO » (CFF), « true » (Apple).
    if !matches!(version, 0x0001_0000 | 0x4F54_544F | 0x7472_7565) {
        return None;
    }
    let tables = be_u16(&head, 4)?;
    if tables == 0 || tables > MAX_FONT_TABLES {
        return None;
    }
    let dir_len = usize::from(tables).checked_mul(16)?;
    let dir = read_vec(read_at, file_len, offset.checked_add(12)?, dir_len)?;
    for i in 0..usize::from(tables) {
        let rec = i.checked_mul(16)?;
        if dir.get(rec..rec.checked_add(4)?)? != b"post" {
            continue;
        }
        let t_off = u64::from(be_u32(&dir, rec.checked_add(8)?)?);
        let t_len = u64::from(be_u32(&dir, rec.checked_add(12)?)?);
        // `post` : version (4), italicAngle (4), underlinePosition (2),
        // underlineThickness (2), isFixedPitch (4) …
        if t_len < 16 || t_off.checked_add(t_len)? > file_len {
            return None;
        }
        let f = read_vec(read_at, file_len, t_off.checked_add(12)?, 4)?;
        return Some(be_u32(&f, 0)? != 0);
    }
    None
}

/// Pour chaque face du fichier (une seule hors collection ; au plus
/// `MAX_FONT_COLLECTION_FACES` dans une collection), `true` si elle se déclare
/// à chasse fixe. Fichier vide, trop gros ou invalide → liste vide ; une face
/// illisible d'une collection → `false` pour elle seule.
pub fn fixed_pitch_faces(read_at: &mut ReadAt<'_>, file_len: u64) -> Vec<bool> {
    if !(12..=MAX_FONT_FILE_BYTES).contains(&file_len) {
        return Vec::new();
    }
    let Some(head) = read_vec(read_at, file_len, 0, 12) else { return Vec::new() };
    if head.get(0..4) != Some(b"ttcf".as_slice()) {
        return face_fixed_pitch(read_at, file_len, 0).map(|f| vec![f]).unwrap_or_default();
    }
    let Some(n) = be_u32(&head, 8) else { return Vec::new() };
    let n = n.min(MAX_FONT_COLLECTION_FACES);
    let Ok(n_us) = usize::try_from(n) else { return Vec::new() };
    let Some(len) = n_us.checked_mul(4) else { return Vec::new() };
    let Some(offs) = read_vec(read_at, file_len, 12, len) else { return Vec::new() };
    (0..n_us)
        .map(|i| {
            i.checked_mul(4)
                .and_then(|at| be_u32(&offs, at))
                .and_then(|o| face_fixed_pitch(read_at, file_len, u64::from(o)))
                .unwrap_or(false)
        })
        .collect()
}

/// Lecture depuis un tampon en mémoire (tests, petits fichiers).
pub fn fixed_pitch_faces_in(bytes: &[u8]) -> Vec<bool> {
    let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let mut r = |at: u64, buf: &mut [u8]| -> bool {
        let Ok(at) = usize::try_from(at) else { return false };
        let Some(end) = at.checked_add(buf.len()) else { return false };
        match bytes.get(at..end) {
            Some(s) => {
                buf.copy_from_slice(s);
                true
            }
            None => false,
        }
    };
    fixed_pitch_faces(&mut r, len)
}

// ---------------------------------------------------------------- V7 (audit)

/// Tables d'une face (étiquette → tranche du fichier), répertoire contrôlé.
fn face_tables(bytes: &[u8], offset: usize) -> Option<Vec<([u8; 4], &[u8])>> {
    let version = be_u32(bytes, offset)?;
    if !matches!(version, 0x0001_0000 | 0x4F54_544F | 0x7472_7565) {
        return None;
    }
    let n = be_u16(bytes, offset.checked_add(4)?)?;
    if n == 0 || n > MAX_FONT_TABLES {
        return None;
    }
    let mut out = Vec::with_capacity(usize::from(n));
    for i in 0..usize::from(n) {
        let rec = offset.checked_add(12)?.checked_add(i.checked_mul(16)?)?;
        let tag = bytes.get(rec..rec.checked_add(4)?)?;
        let t_off = usize::try_from(be_u32(bytes, rec.checked_add(8)?)?).ok()?;
        let t_len = usize::try_from(be_u32(bytes, rec.checked_add(12)?)?).ok()?;
        let data = bytes.get(t_off..t_off.checked_add(t_len)?)?;
        out.push(([*tag.first()?, *tag.get(1)?, *tag.get(2)?, *tag.get(3)?], data));
    }
    Some(out)
}

/// Début de la face `index` (0 hors collection).
fn face_offset(bytes: &[u8], index: u32) -> Option<usize> {
    if bytes.get(0..4) != Some(b"ttcf".as_slice()) {
        return (index == 0).then_some(0);
    }
    let n = be_u32(bytes, 8)?;
    if index >= n || index >= MAX_FONT_COLLECTION_FACES {
        return None;
    }
    let at = 12usize.checked_add(usize::try_from(index).ok()?.checked_mul(4)?)?;
    usize::try_from(be_u32(bytes, at)?).ok()
}

/// Contours TrueType (`glyf`/`loca`) d'une face, pour le calcul du coût.
struct Glyf<'a> {
    loca: &'a [u8],
    glyf: &'a [u8],
    long: bool,
    num_glyphs: u16,
    /// Aire (doublée) sous laquelle `fontdue` ne coupe plus une courbe.
    max_area: f64,
    max_extent: f64,
}

impl<'a> Glyf<'a> {
    fn affordable(&self, c: &Cost) -> bool {
        c.bytes <= crate::limits::MAX_FONT_OUTLINE_WORK_BYTES
            && c.segments <= crate::limits::MAX_FONT_SEGMENTS
            && c.extent <= self.max_extent
    }

    /// Données du glyphe `g` (vide = glyphe sans contour) ; `None` = loca invalide.
    fn data(&self, g: u16) -> Option<&'a [u8]> {
        if g >= self.num_glyphs {
            // Composant hors bornes : ignoré par `ttf-parser`, coût nul.
            return Some(&[]);
        }
        let i = usize::from(g);
        let (a, b) = if self.long {
            let at = i.checked_mul(4)?;
            (be_u32(self.loca, at)?, be_u32(self.loca, at.checked_add(4)?)?)
        } else {
            let at = i.checked_mul(2)?;
            (
                u32::from(be_u16(self.loca, at)?).checked_mul(2)?,
                u32::from(be_u16(self.loca, at.checked_add(2)?)?).checked_mul(2)?,
            )
        };
        let (a, b) = (usize::try_from(a).ok()?, usize::try_from(b).ok()?);
        if a >= b {
            return Some(&[]);
        }
        self.glyf.get(a..b)
    }
}

/// Composant d'un glyphe composé : index et transformation (`x' = a·x + c·y + e`…).
struct Component {
    glyph: u16,
    /// a, b, c, d.
    m: [f64; 4],
    offset: f64,
}

/// Composants d'un glyphe composé (données après l'en-tête de 10 octets).
fn components(data: &[u8]) -> Option<Vec<Component>> {
    let mut out = Vec::new();
    let mut at = 10usize;
    loop {
        let flags = be_u16(data, at)?;
        let glyph = be_u16(data, at.checked_add(2)?)?;
        let args = at.checked_add(4)?;
        let wide = flags & 0x0001 != 0;
        let offset = if flags & 0x0002 == 0 {
            0.0
        } else if wide {
            be_i16(data, args)?.abs().max(be_i16(data, args.checked_add(2)?)?.abs())
        } else {
            let b = data.get(args..args.checked_add(2)?)?;
            b.iter().map(|v| f64::from(i8::from_be_bytes([*v])).abs()).fold(0.0, f64::max)
        };
        let scale = args.checked_add(if wide { 4 } else { 2 })?;
        let f = |i: usize| Some(be_i16(data, scale.checked_add(i.checked_mul(2)?)?)? / 16_384.0);
        let (m, len) = if flags & 0x0080 != 0 {
            ([f(0)?, f(1)?, f(2)?, f(3)?], 8)
        } else if flags & 0x0040 != 0 {
            ([f(0)?, 0.0, 0.0, f(1)?], 4)
        } else if flags & 0x0008 != 0 {
            ([f(0)?, 0.0, 0.0, f(0)?], 2)
        } else {
            ([1.0, 0.0, 0.0, 1.0], 0)
        };
        out.push(Component { glyph, m, offset });
        at = scale.checked_add(len)?;
        if flags & 0x0020 == 0 {
            return Some(out);
        }
    }
}

fn be_i16(b: &[u8], at: usize) -> Option<f64> {
    be_u16(b, at).map(|v| f64::from(i16::from_be_bytes(v.to_be_bytes())))
}

/// Ce qu'un glyphe coûte à `fontdue`, composites développés.
#[derive(Clone, Copy, Default)]
struct Cost {
    /// Octets de contours parcourus.
    bytes: u64,
    /// Segments de droite gardés en mémoire (majorant).
    segments: u64,
    /// Plus grande coordonnée, en valeur absolue.
    extent: f64,
}

/// Segments tirés d'une courbe dont le triangle début-milieu-fin a cette aire (doublée) :
/// `fontdue` coupe en deux tant qu'elle dépasse `max_area`, chaque moitié en a le huitième.
fn pieces(mut area: f64, max_area: f64) -> u64 {
    let mut n = 1u64;
    while area > max_area && n < 1 << 32 {
        area /= 8.0;
        n = n.saturating_mul(2);
    }
    n
}

/// Contour fermé : un segment par point, et les découpes des points hors courbe.
fn contour_segments(points: &[(f64, f64, bool)], max_area: f64) -> u64 {
    let Some(mut prev) = points.last() else { return 0 };
    let mut n = 1u64;
    for (p, next) in points.iter().zip(points.iter().cycle().skip(1)) {
        let cross = (p.0 - prev.0) * (next.1 - p.1) - (p.1 - prev.1) * (next.0 - p.0);
        // Un voisin hors courbe rapproche encore l'extrémité : majorant.
        n = n.saturating_add(if p.2 { 1 } else { pieces(cross.abs() / 2.0, max_area) });
        prev = p;
    }
    n
}

/// Coût d'un glyphe simple, lu comme `ttf-parser` ; `None` = données invalides, que
/// `ttf-parser` ignore aussi.
fn simple_cost(data: &[u8], contours: usize, max_area: f64) -> Option<(u64, f64)> {
    let ends = data.get(10..10usize.checked_add(contours.checked_mul(2)?)?)?;
    let mut ends = ends.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c));
    let total = usize::from(be_u16(data, 8usize.checked_add(contours.checked_mul(2)?)?)?).checked_add(1)?;
    let at = 10usize.checked_add(contours.checked_mul(2)?)?;
    let hints = usize::from(be_u16(data, at)?);
    let mut rest = data.get(at.checked_add(2)?.checked_add(hints)?..)?.iter();
    let mut flags = Vec::with_capacity(total);
    while flags.len() < total {
        let f = *rest.next()?;
        let n = if f & 0x08 != 0 { usize::from(*rest.next()?).checked_add(1)? } else { 1 };
        if n > total.saturating_sub(flags.len()) {
            return None;
        }
        flags.extend(std::iter::repeat_n(f, n));
    }
    let mut axis = |short: u8, same: u8| -> Option<Vec<f64>> {
        let mut v = 0i16;
        let step = |f: &u8| {
            let d = match (f & short != 0, f & same != 0) {
                (true, positive) => {
                    let d = i16::from(*rest.next()?);
                    if positive {
                        d
                    } else {
                        -d
                    }
                }
                (false, true) => 0,
                (false, false) => i16::from_be_bytes([*rest.next()?, *rest.next()?]),
            };
            v = v.wrapping_add(d);
            Some(f64::from(v))
        };
        flags.iter().map(step).collect()
    };
    let (xs, ys) = (axis(0x02, 0x10)?, axis(0x04, 0x20)?);
    let extent = xs.iter().chain(&ys).fold(0.0f64, |m, v| m.max(v.abs()));
    let mut segments = 0u64;
    let mut contour = Vec::new();
    // Fins de contour : chacune relative à la précédente ; après la dernière, chaque point
    // ferme le sien (données malformées).
    let mut end = ends.next()?;
    let mut left = end;
    for ((x, y), f) in xs.iter().zip(&ys).zip(&flags) {
        contour.push((*x, *y, f & 0x01 != 0));
        if left > 0 {
            left = left.saturating_sub(1);
            continue;
        }
        segments = segments.saturating_add(contour_segments(&contour, max_area));
        contour.clear();
        if let Some(e) = ends.next() {
            left = e.saturating_sub(end).saturating_sub(1);
            end = e;
        }
    }
    segments = segments.saturating_add(contour_segments(&contour, max_area));
    Some((segments, extent))
}

/// Coût développé du glyphe `g` (mémoïsé) ; `None` = cycle, profondeur ou
/// budget dépassés, données invalides.
fn glyph_cost(t: &Glyf<'_>, g: u16, depth: u8, memo: &mut [Option<Cost>], busy: &mut [bool]) -> Option<Cost> {
    if depth > crate::limits::MAX_FONT_COMPONENT_DEPTH {
        return None;
    }
    let i = usize::from(g);
    if let Some(Some(c)) = memo.get(i) {
        return Some(*c);
    }
    let data = t.data(g)?;
    if data.is_empty() {
        return Some(Cost::default());
    }
    let contours = i16::from_be_bytes(data.get(0..2)?.try_into().ok()?);
    let mut cost = Cost { bytes: u64::try_from(data.len()).ok()?, ..Cost::default() };
    if let Ok(contours) = usize::try_from(contours) {
        if contours > 0 {
            // Illisible : rien ne sera tracé, mais le lire a un prix (le plus grand possible).
            (cost.segments, cost.extent) = simple_cost(data, contours, t.max_area).unwrap_or((1 << 16, 0.0));
        }
    } else {
        if *busy.get(i)? {
            return None; // cycle de composants
        }
        *busy.get_mut(i)? = true;
        for p in components(data)? {
            let c = glyph_cost(t, p.glyph, depth.checked_add(1)?, memo, busy)?;
            let [a, b, c2, d] = p.m;
            // Agrandie, une courbe se découpe davantage : son aire suit le déterminant.
            let more = pieces((a * d - b * c2).abs(), 1.0);
            let scale = (a.abs() + c2.abs()).max(b.abs() + d.abs());
            cost.bytes = cost.bytes.checked_add(c.bytes)?;
            cost.segments = cost.segments.checked_add(c.segments.checked_mul(more)?)?;
            cost.extent = cost.extent.max(scale * c.extent + p.offset);
            if !t.affordable(&cost) {
                return None;
            }
        }
        *busy.get_mut(i)? = false;
    }
    if !t.affordable(&cost) {
        return None;
    }
    if let Some(m) = memo.get_mut(i) {
        *m = Some(cost);
    }
    Some(cost)
}

/// V7 (audit) : la face `index` peut-elle être confiée à `fontdue`/`ttf-parser`
/// sans risque d'explosion du temps ou de la mémoire ? Pur, borné, jamais de
/// panique. Refus : en-tête invalide, `unitsPerEm` hors norme, contours CFF
/// (sous-routines imbriquées : coût non borné par `ttf-parser`), absence de
/// `glyf`/`loca`, composants en cycle ou trop profonds, travail total de tracé
/// (somme sur TOUS les glyphes, composites développés) au-delà de
/// `MAX_FONT_OUTLINE_WORK_BYTES` ; 7.1.5 : plus de `MAX_FONT_SEGMENTS` segments une fois
/// les courbes découpées (à l'échelle `FONT_OUTLINE_SCALE`), ou un contour qui dépasse
/// `MAX_FONT_EXTENT_EM`.
pub fn outline_work_ok(bytes: &[u8], index: u32) -> bool {
    outline_cost(bytes, index).is_some()
}

/// Échelle donnée à `fontdue` : plus elle est grande, plus il découpe les courbes.
pub const FONT_OUTLINE_SCALE: f32 = 20.0;

fn outline_cost(bytes: &[u8], index: u32) -> Option<Cost> {
    use crate::limits::{MAX_FONT_EXTENT_EM, MAX_FONT_UNITS_PER_EM, MIN_FONT_UNITS_PER_EM};
    if u64::try_from(bytes.len()).map_or(true, |l| l > MAX_FONT_FILE_BYTES) {
        return None;
    }
    let tables = face_tables(bytes, face_offset(bytes, index)?)?;
    let find = |tag: &[u8; 4]| tables.iter().find(|(t, _)| t == tag).map(|(_, d)| *d);
    if find(b"CFF ").is_some() || find(b"CFF2").is_some() {
        return None;
    }
    let (head, maxp, loca, glyf) = (find(b"head")?, find(b"maxp")?, find(b"loca")?, find(b"glyf")?);
    let upem = be_u16(head, 18)?;
    if !(MIN_FONT_UNITS_PER_EM..=MAX_FONT_UNITS_PER_EM).contains(&upem) {
        return None;
    }
    let long = match be_u16(head, 50)? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let num_glyphs = be_u16(maxp, 4)?;
    let em = f64::from(upem);
    // Seuil de `fontdue` (`Geometry::new`) : trois pixels.
    let max_area = 6.0 * em / f64::from(FONT_OUTLINE_SCALE);
    let t = Glyf { loca, glyf, long, num_glyphs, max_area, max_extent: MAX_FONT_EXTENT_EM * em };
    let mut memo = vec![None; usize::from(num_glyphs)];
    let mut busy = vec![false; usize::from(num_glyphs)];
    let mut total = Cost::default();
    for g in 0..num_glyphs {
        let c = glyph_cost(&t, g, 0, &mut memo, &mut busy)?;
        total.bytes = total.bytes.saturating_add(c.bytes);
        total.segments = total.segments.saturating_add(c.segments);
        total.extent = total.extent.max(c.extent);
        if !t.affordable(&total) {
            return None;
        }
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Rng;

    /// Police minimale : en-tête + répertoire + tables (seule `post` compte).
    fn sfnt(fixed: Option<u32>, extra_tables: u16) -> Vec<u8> {
        let tables = extra_tables + u16::from(fixed.is_some());
        let mut v = Vec::new();
        v.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        v.extend_from_slice(&tables.to_be_bytes());
        v.extend_from_slice(&[0; 6]);
        let data_at = 12 + 16 * u32::from(tables);
        for _ in 0..extra_tables {
            v.extend_from_slice(b"glyf");
            v.extend_from_slice(&[0; 4]);
            v.extend_from_slice(&data_at.to_be_bytes());
            v.extend_from_slice(&0u32.to_be_bytes());
        }
        if fixed.is_some() {
            v.extend_from_slice(b"post");
            v.extend_from_slice(&[0; 4]);
            v.extend_from_slice(&data_at.to_be_bytes());
            v.extend_from_slice(&32u32.to_be_bytes());
        }
        if let Some(f) = fixed {
            let mut post = vec![0u8; 32];
            post[12..16].copy_from_slice(&f.to_be_bytes());
            v.extend_from_slice(&post);
        }
        v
    }

    fn ttc(faces: &[Vec<u8>]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"ttcf");
        v.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        v.extend_from_slice(&u32::try_from(faces.len()).unwrap().to_be_bytes());
        let mut at = 12 + 4 * faces.len();
        let mut offs = Vec::new();
        for f in faces {
            offs.push(at);
            at += f.len();
        }
        for o in &offs {
            v.extend_from_slice(&u32::try_from(*o).unwrap().to_be_bytes());
        }
        for (f, o) in faces.iter().zip(&offs) {
            // Les offsets internes d'une face sont relatifs au FICHIER : on les décale.
            let mut f = f.clone();
            let tables = usize::from(u16::from_be_bytes([f[4], f[5]]));
            for t in 0..tables {
                let p = 12 + 16 * t + 8;
                let old = u32::from_be_bytes([f[p], f[p + 1], f[p + 2], f[p + 3]]);
                let new = old + u32::try_from(*o).unwrap();
                f[p..p + 4].copy_from_slice(&new.to_be_bytes());
            }
            v.extend_from_slice(&f);
        }
        v
    }

    #[test]
    fn v6_fixed_pitch_flag_single_and_collection() {
        assert_eq!(fixed_pitch_faces_in(&sfnt(Some(1), 0)), vec![true]);
        assert_eq!(fixed_pitch_faces_in(&sfnt(Some(0), 3)), vec![false]);
        assert_eq!(fixed_pitch_faces_in(&sfnt(Some(0x8000_0000), 2)), vec![true]);
        // Sans table `post` : face non retenue.
        assert_eq!(fixed_pitch_faces_in(&sfnt(None, 2)), Vec::<bool>::new());
        let c = ttc(&[sfnt(Some(1), 1), sfnt(Some(0), 0), sfnt(None, 1)]);
        assert_eq!(fixed_pitch_faces_in(&c), vec![true, false, false]);
    }

    #[test]
    fn v6_hostile_headers_never_panic() {
        // Vides, tronqués, versions inconnues, tables démesurées, offsets hors fichier.
        assert!(fixed_pitch_faces_in(&[]).is_empty());
        assert!(fixed_pitch_faces_in(b"ttcf").is_empty());
        let good = sfnt(Some(1), 2);
        for cut in 0..good.len() {
            let r = fixed_pitch_faces_in(&good[..cut]);
            assert!(r.is_empty() || r == vec![false], "coupe {cut}");
        }
        let mut bad = good.clone();
        bad[0..4].copy_from_slice(b"wOFF");
        assert!(fixed_pitch_faces_in(&bad).is_empty());
        let mut bad = good.clone();
        bad[4..6].copy_from_slice(&u16::MAX.to_be_bytes());
        assert!(fixed_pitch_faces_in(&bad).is_empty());
        // Offset de `post` au-delà de la fin, longueur trop courte.
        let mut bad = good.clone();
        let p = 12 + 16 * 2 + 8;
        bad[p..p + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(fixed_pitch_faces_in(&bad).is_empty());
        let mut bad = good.clone();
        bad[p + 4..p + 8].copy_from_slice(&4u32.to_be_bytes());
        assert!(fixed_pitch_faces_in(&bad).is_empty());
        // Collection annonçant 4 milliards de faces : bornée.
        let mut c = ttc(&[sfnt(Some(1), 0)]);
        c[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
        let r = fixed_pitch_faces_in(&c);
        assert!(r.len() <= usize::try_from(MAX_FONT_COLLECTION_FACES).unwrap());
        // Octets aléatoires.
        let mut rng = Rng::new(0x6f6e_7473);
        for _ in 0..2000 {
            let n = usize::try_from(rng.below(300)).unwrap();
            let mut v: Vec<u8> = rng.bytes(n);
            if rng.below(2) == 0 && v.len() >= 4 {
                v[0..4].copy_from_slice(if rng.below(2) == 0 { b"ttcf" } else { &[0, 1, 0, 0] });
            }
            let _ = fixed_pitch_faces_in(&v);
        }
    }

    #[test]
    fn v6_oversized_file_refused_before_reading() {
        let mut reads = 0u32;
        let mut r = |_: u64, _: &mut [u8]| {
            reads += 1;
            true
        };
        assert!(fixed_pitch_faces(&mut r, MAX_FONT_FILE_BYTES + 1).is_empty());
        assert_eq!(reads, 0);
        let mut r2 = |_: u64, _: &mut [u8]| false;
        assert!(fixed_pitch_faces(&mut r2, 1000).is_empty());
    }

    // ------------------------------------------------------------ V7 (audit)

    /// Glyphe simple (1 contour) de `pad` octets de données après l'en-tête.
    fn simple(pad: usize) -> Vec<u8> {
        let mut g = vec![0u8, 1];
        g.extend_from_slice(&[0; 8]);
        g.extend(std::iter::repeat_n(0u8, pad));
        g
    }

    /// Glyphe composé : chaque élément de `parts` est un composant (index).
    fn composite(parts: &[u16]) -> Vec<u8> {
        let mut g = vec![0xFF, 0xFF];
        g.extend_from_slice(&[0; 8]);
        for (i, p) in parts.iter().enumerate() {
            let more = if i + 1 < parts.len() { 0x0020u16 } else { 0 };
            g.extend_from_slice(&(0x0001u16 | more).to_be_bytes());
            g.extend_from_slice(&p.to_be_bytes());
            g.extend_from_slice(&[0; 4]);
        }
        g
    }

    /// Face TrueType minimale : head, maxp, loca (longue), glyf (+ tables vides `extra`).
    fn tt_face(glyphs: &[Vec<u8>], upem: u16, extra: &[&[u8; 4]]) -> Vec<u8> {
        let mut head = vec![0u8; 54];
        head[18..20].copy_from_slice(&upem.to_be_bytes());
        head[50..52].copy_from_slice(&1u16.to_be_bytes());
        let mut maxp = vec![0u8; 6];
        maxp[4..6].copy_from_slice(&u16::try_from(glyphs.len()).unwrap().to_be_bytes());
        let mut glyf = Vec::new();
        let mut loca = Vec::new();
        for g in glyphs {
            loca.extend_from_slice(&u32::try_from(glyf.len()).unwrap().to_be_bytes());
            glyf.extend_from_slice(g);
        }
        loca.extend_from_slice(&u32::try_from(glyf.len()).unwrap().to_be_bytes());
        let mut tables: Vec<([u8; 4], Vec<u8>)> =
            vec![(*b"head", head), (*b"maxp", maxp), (*b"loca", loca), (*b"glyf", glyf)];
        for t in extra {
            tables.push((**t, vec![0u8; 4]));
        }
        let n = tables.len();
        let mut v = Vec::new();
        v.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        v.extend_from_slice(&u16::try_from(n).unwrap().to_be_bytes());
        v.extend_from_slice(&[0; 6]);
        let mut at = 12 + 16 * n;
        for (tag, data) in &tables {
            v.extend_from_slice(tag);
            v.extend_from_slice(&[0; 4]);
            v.extend_from_slice(&u32::try_from(at).unwrap().to_be_bytes());
            v.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
            at += data.len();
        }
        for (_, data) in &tables {
            v.extend_from_slice(data);
        }
        v
    }

    #[test]
    fn v7_outline_work_valid_fonts_accepted() {
        assert!(outline_work_ok(&tt_face(&[simple(20), composite(&[0, 0]), Vec::new()], 2048, &[]), 0));
        // Composant hors bornes : ignoré (comme `ttf-parser`).
        assert!(outline_work_ok(&tt_face(&[simple(4), composite(&[60_000])], 1000, &[]), 0));
        // Collection : face 0 seulement ; index hors bornes refusé.
        let one = tt_face(&[simple(4)], 1000, &[]);
        assert!(outline_work_ok(&one, 0));
        assert!(!outline_work_ok(&one, 1));
    }

    #[test]
    fn v7_hostile_outlines_refused() {
        // Cycle de composants (A → A, A → B → A).
        assert!(!outline_work_ok(&tt_face(&[simple(4), composite(&[1])], 1000, &[]), 0));
        assert!(!outline_work_ok(&tt_face(&[composite(&[1]), composite(&[0])], 1000, &[]), 0));
        // Cascade exponentielle : 30 niveaux, chacun 2 fois le suivant → 2^30 tracés.
        let mut gs: Vec<Vec<u8>> = (0..30u16).map(|i| composite(&[i + 1, i + 1])).collect();
        gs.push(simple(200));
        let t = std::time::Instant::now();
        assert!(!outline_work_ok(&tt_face(&gs, 1000, &[]), 0));
        assert!(t.elapsed() < std::time::Duration::from_secs(1), "contrôle lui-même borné");
        // Profondeur > 32 (chaîne simple, travail faible).
        let mut deep: Vec<Vec<u8>> = (0..40u16).map(|i| composite(&[i + 1])).collect();
        deep.push(simple(1));
        assert!(!outline_work_ok(&tt_face(&deep, 1000, &[]), 0));
        // Contours CFF, unitsPerEm hors norme, tables absentes, loca invalide.
        assert!(!outline_work_ok(&tt_face(&[simple(4)], 1000, &[b"CFF "]), 0));
        assert!(!outline_work_ok(&tt_face(&[simple(4)], 1000, &[b"CFF2"]), 0));
        assert!(!outline_work_ok(&tt_face(&[simple(4)], 1, &[]), 0));
        assert!(!outline_work_ok(&tt_face(&[simple(4)], 16_385, &[]), 0));
        assert!(!outline_work_ok(&sfnt(Some(1), 2), 0));
        let mut bad_loca = tt_face(&[simple(4)], 1000, &[]);
        let head_at = usize::try_from(u32::from_be_bytes(bad_loca[20..24].try_into().unwrap())).unwrap();
        bad_loca[head_at + 50..head_at + 52].copy_from_slice(&2u16.to_be_bytes());
        assert!(!outline_work_ok(&bad_loca, 0));
        assert!(!outline_work_ok(&[], 0));
    }

    /// Un contour de `n` points hors courbe, aux coins d'un carré de demi-côté `r`.
    fn curves(n: u16, r: i16) -> Vec<u8> {
        let mut g = vec![0u8, 1];
        g.extend_from_slice(&[0; 8]);
        g.extend_from_slice(&(n - 1).to_be_bytes());
        g.extend_from_slice(&[0; 2]);
        g.extend(std::iter::repeat_n(0u8, usize::from(n)));
        for turned in [0, 1] {
            let mut prev = 0i16;
            for k in 0..n {
                let v = if (k + turned) % 4 < 2 { -r } else { r };
                g.extend_from_slice(&v.wrapping_sub(prev).to_be_bytes());
                prev = v;
            }
        }
        g
    }

    /// 7.1.5 (relecture R1-H) : peu d'octets, mais des courbes que `fontdue` découpe en
    /// millions de segments gardés en mémoire : refusées ; les contours ordinaires, non.
    #[test]
    fn v715_curves_are_counted_once_cut() {
        let cost = |gs: &[Vec<u8>], upem| outline_cost(&tt_face(gs, upem, &[]), 0);
        // Une courbe de 2048 unités de haut : 32 segments ou moins, jamais 1.
        let c = cost(&[curves(4, 1024)], 2048).unwrap();
        assert!((4 * 8..=4 * 32 + 1).contains(&c.segments), "{}", c.segments);
        assert!(cost(&[curves(2000, 1024)], 2048).is_some());
        // Coordonnées démesurées pour la police, quel que soit le nombre de points.
        assert!(cost(&[curves(4, 16_000)], 16).is_none());
        // Étendue permise, mais trop de segments en tout.
        let many: Vec<Vec<u8>> = (0..4).map(|_| curves(60_000, 15_000)).collect();
        assert!(cost(&many[..1], 1000).is_some());
        assert!(cost(&many, 1000).is_none());
        // Agrandie par un composé : mêmes limites.
        let grown = |of: u16| {
            let mut g = vec![0xFF, 0xFF];
            g.extend_from_slice(&[0; 8]);
            g.extend_from_slice(&0x0008u16.to_be_bytes());
            g.extend_from_slice(&of.to_be_bytes());
            g.extend_from_slice(&[0, 0, 0x7F, 0xFF]);
            g
        };
        let one = cost(&[curves(4, 1024), grown(0)], 2048).unwrap();
        assert!(one.segments > 2 * c.segments && one.extent > 2000.0);
        let mut chain = vec![curves(4, 1024)];
        chain.extend((0..8u16).map(grown));
        assert!(cost(&chain, 2048).is_none());
        // Contour illisible : compté au prix fort, sans panique.
        let mut cut = curves(200, 100);
        cut.truncate(100);
        assert_eq!(cost(&[cut], 1000).unwrap().segments, 1 << 16);
    }

    #[test]
    fn v7_outline_work_random_never_panics() {
        let mut gs: Vec<Vec<u8>> = (0..8u16).map(|i| composite(&[i + 1, (i + 2) % 9])).collect();
        gs.push(simple(16));
        let base = tt_face(&gs, 1000, &[]);
        let mut rng = Rng::new(77);
        for _ in 0..3000 {
            let mut v = base.clone();
            for _ in 0..rng.below(8) + 1 {
                let i = usize::try_from(rng.below(u64::try_from(v.len()).unwrap())).unwrap();
                v[i] = u8::try_from(rng.below(256)).unwrap();
            }
            let cut = usize::try_from(rng.below(u64::try_from(v.len()).unwrap() + 1)).unwrap();
            v.truncate(cut.max(v.len() / 2));
            let _ = outline_work_ok(&v, 0);
        }
    }
}
