//! V5 F : ressource Windows (`.res`) d'icône produite à partir d'un `.ico`, en
//! Rust standard (aucune crate, aucun `rc.exe`) ; `link.exe` accepte le `.res`
//! en entrée. Inclus par `build.rs` (`#[path]`) et par `tests/build_res.rs`.
//!
//! Format produit (little-endian, entrées alignées sur 4 octets) :
//! - entrée vide obligatoire de 32 octets ;
//! - une entrée `RT_ICON` (type 3) par image, identifiants 1..=n, drapeaux
//!   `0x1010`, langue `0x0409`, données = octets de l'image tels quels (DIB
//!   sans en-tête de fichier, ou PNG) ;
//! - une entrée `RT_GROUP_ICON` (type 14), identifiant 1 (le plus bas : icône
//!   de l'exe dans l'Explorateur), drapeaux `0x1030`, données = `GRPICONDIR`
//!   puis n `GRPICONDIRENTRY` de 14 octets.
//!
//! Aucune ressource de manifeste. Entrée = fichier du dépôt, validée au build :
//! tout `.ico` non conforme est refusé (le build échoue).

/// Images au plus dans le `.ico`.
pub const MAX_ICO_IMAGES: usize = 16;
/// Taille maximale d'une image du `.ico`.
pub const MAX_ICO_IMAGE_BYTES: usize = 1024 * 1024;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const ICON_FLAGS: u16 = 0x1010;
const GROUP_FLAGS: u16 = 0x1030;
const LANG_EN_US: u16 = 0x0409;
const ICO_HEADER: usize = 6;
const ICO_ENTRY: usize = 16;

/// Image décrite par une entrée du répertoire du `.ico`.
struct IcoImage<'a> {
    width: u8,
    height: u8,
    colors: u8,
    planes: u16,
    bit_count: u16,
    data: &'a [u8],
}

fn le_u16(b: &[u8], at: usize) -> Option<u16> {
    let s = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(<[u8; 2]>::try_from(s).ok()?))
}

fn le_u32(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(<[u8; 4]>::try_from(s).ok()?))
}

/// Valide le `.ico` et renvoie ses images (refus de tout le reste).
fn parse_ico(ico: &[u8]) -> Result<Vec<IcoImage<'_>>, String> {
    let bad = |m: &str| format!("icône invalide : {m}");
    if le_u16(ico, 0) != Some(0) || le_u16(ico, 2) != Some(1) {
        return Err(bad("en-tête ICO attendu (0, 1, n)"));
    }
    let n = usize::from(le_u16(ico, 4).ok_or_else(|| bad("en-tête tronqué"))?);
    if n == 0 || n > MAX_ICO_IMAGES {
        return Err(bad(&format!("{n} image(s) (1 à {MAX_ICO_IMAGES} attendues)")));
    }
    let dir_end =
        n.checked_mul(ICO_ENTRY).and_then(|d| d.checked_add(ICO_HEADER)).ok_or_else(|| bad("taille"))?;
    if ico.len() < dir_end {
        return Err(bad("répertoire tronqué"));
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let e = ICO_HEADER
            .checked_add(i.checked_mul(ICO_ENTRY).ok_or_else(|| bad("taille"))?)
            .ok_or_else(|| bad("taille"))?;
        let byte = |k: usize| ico.get(e.saturating_add(k)).copied().ok_or_else(|| bad("entrée tronquée"));
        let size = usize::try_from(le_u32(ico, e + 8).ok_or_else(|| bad("entrée tronquée"))?)
            .map_err(|_| bad("taille"))?;
        let offset = usize::try_from(le_u32(ico, e + 12).ok_or_else(|| bad("entrée tronquée"))?)
            .map_err(|_| bad("décalage"))?;
        if size == 0 || size > MAX_ICO_IMAGE_BYTES {
            return Err(bad(&format!("image {} : taille {size} (1 à {MAX_ICO_IMAGE_BYTES} octets)", i + 1)));
        }
        let end = offset.checked_add(size).ok_or_else(|| bad("décalage"))?;
        if offset < dir_end || end > ico.len() {
            return Err(bad(&format!("image {} hors du fichier", i + 1)));
        }
        out.push(IcoImage {
            width: byte(0)?,
            height: byte(1)?,
            colors: byte(2)?,
            planes: le_u16(ico, e + 4).ok_or_else(|| bad("entrée tronquée"))?,
            bit_count: le_u16(ico, e + 6).ok_or_else(|| bad("entrée tronquée"))?,
            data: ico.get(offset..end).ok_or_else(|| bad("image hors du fichier"))?,
        });
    }
    Ok(out)
}

/// Ajoute une entrée `.res` (en-tête de 32 octets, données, bourrage à 4).
fn push_entry(
    out: &mut Vec<u8>,
    kind: u16,
    id: u16,
    flags: u16,
    lang: u16,
    data: &[u8],
) -> Result<(), String> {
    let size = u32::try_from(data.len()).map_err(|_| "ressource trop grande".to_owned())?;
    out.extend_from_slice(&size.to_le_bytes()); // DataSize
    out.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize
    out.extend_from_slice(&0xFFFFu16.to_le_bytes()); // TYPE (ordinal)
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes()); // NAME (ordinal)
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&flags.to_le_bytes()); // MemoryFlags
    out.extend_from_slice(&lang.to_le_bytes()); // LanguageId
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(data);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
    Ok(())
}

/// `.res` (entrée vide, `RT_ICON` 1..=n, `RT_GROUP_ICON` 1) depuis un `.ico`.
pub fn res_from_ico(ico: &[u8]) -> Result<Vec<u8>, String> {
    let images = parse_ico(ico)?;
    let total: usize = images.iter().map(|i| i.data.len().saturating_add(36)).fold(64, usize::saturating_add);
    let mut out = Vec::with_capacity(total.saturating_add(images.len().saturating_mul(14)));
    push_entry(&mut out, 0, 0, 0, 0, &[])?;
    let count = u16::try_from(images.len()).map_err(|_| "trop d'images".to_owned())?;
    let mut group = Vec::with_capacity(6 + images.len() * 14);
    group.extend_from_slice(&0u16.to_le_bytes()); // reserved
    group.extend_from_slice(&1u16.to_le_bytes()); // type : icône
    group.extend_from_slice(&count.to_le_bytes());
    for (id, img) in (1u16..).zip(&images) {
        push_entry(&mut out, RT_ICON, id, ICON_FLAGS, LANG_EN_US, img.data)?;
        group.extend_from_slice(&[img.width, img.height, img.colors, 0]);
        group.extend_from_slice(&img.planes.to_le_bytes());
        group.extend_from_slice(&img.bit_count.to_le_bytes());
        let bytes = u32::try_from(img.data.len()).map_err(|_| "image trop grande".to_owned())?;
        group.extend_from_slice(&bytes.to_le_bytes());
        group.extend_from_slice(&id.to_le_bytes());
    }
    push_entry(&mut out, RT_GROUP_ICON, 1, GROUP_FLAGS, LANG_EN_US, &group)?;
    Ok(out)
}

// --- 7.1.0 : icônes de fenêtre des variantes du logo (groupes 2 à 4) ---
//
// Rendues ICI, au build, depuis la géométrie EXACTE des SVG `assets/logos/`
// (repère 60 40 168 160) : chevron = polyline 86,66 146,118 86,170, trait 28,
// bouts et angle ronds (= union de deux « capsules » de rayon 14) ; curseur =
// rect 150,166 56×20 rx 10 (= capsule (160,176)-(196,176) de rayon 10).
// Aucune crate, aucun fichier image ; anticrénelage par 8 × 8 échantillons.
// Le groupe 1 (logo original, icône de l'exe) reste celui de `sentier.ico`.

/// Tailles (pixels) des icônes générées : petites et grandes icônes de fenêtre
/// de 100 % à 200 % d'échelle (Windows redimensionne au-delà).
pub const LOGO_ICON_SIZES: [u8; 7] = [16, 20, 24, 32, 40, 48, 64];

/// Variantes générées, dans l'ordre des groupes 2, 3, 4 (= rangs 1 à 3 de
/// `core::limits::LOGO_IDS`) : (chevron, curseur) en 0xRRGGBB.
pub const LOGO_VARIANTS: [(u32, u32); 3] = [
    (0x005E_EAD4, 0x00FB_BF24), // symbole sans fond : turquoise, ambre
    (0x0000_0000, 0x0000_0000), // monochrome noir
    (0x00FF_FFFF, 0x00FF_FFFF), // monochrome blanc
];

/// Échantillons par axe (8 × 8 = 64 par pixel).
const SUPERSAMPLE: u16 = 8;
const SAMPLES: u32 = 64;
const _: () = assert!(SAMPLES == SUPERSAMPLE as u32 * SUPERSAMPLE as u32);

/// Distance du point `p` au segment `[a, b]` (repère des SVG).
fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (qx, qy) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
    (qx * qx + qy * qy).sqrt()
}

/// Ce que couvre le point `(x, y)` du repère : 1 chevron, 2 curseur, 0 rien.
fn logo_sample(x: f32, y: f32) -> u8 {
    let p = (x, y);
    if dist_to_segment(p, (86.0, 66.0), (146.0, 118.0)) <= 14.0
        || dist_to_segment(p, (146.0, 118.0), (86.0, 170.0)) <= 14.0
    {
        1
    } else if dist_to_segment(p, (160.0, 176.0), (196.0, 176.0)) <= 10.0 {
        2
    } else {
        0
    }
}

/// Image `RT_ICON` (DIB 32 bits BGRA sans en-tête de fichier, lignes de bas en
/// haut, alpha non prémultiplié, masque AND nul) de côté `size`, repère des SVG
/// ajusté sans déformation et centré.
pub fn logo_icon_dib(size: u8, chevron: u32, cursor: u32) -> Vec<u8> {
    let n = u16::from(size);
    let nf = f32::from(size);
    let scale = nf / 168.0;
    let oy = (nf - 160.0 * scale) / 2.0;
    let ss = f32::from(SUPERSAMPLE);
    let side = usize::from(size);
    let mask_row = side.div_ceil(32) * 4;
    let image_bytes = u32::from(n) * u32::from(n) * 4 + u32::from(n) * u32::from(n).div_ceil(32) * 4;
    let mut out = Vec::with_capacity(40 + side * side * 4 + mask_row * side);
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&i32::from(n).to_le_bytes()); // biWidth
    out.extend_from_slice(&(i32::from(n) * 2).to_le_bytes()); // biHeight : image + masque
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    out.extend_from_slice(&image_bytes.to_le_bytes()); // biSizeImage
    out.extend_from_slice(&[0; 16]); // résolutions, couleurs utilisées et importantes
    for row in (0..n).rev() {
        for col in 0..n {
            let (mut on_chevron, mut on_cursor) = (0u32, 0u32);
            for sy in 0..SUPERSAMPLE {
                for sx in 0..SUPERSAMPLE {
                    let x = (f32::from(col) + (f32::from(sx) + 0.5) / ss) / scale + 60.0;
                    let y = (f32::from(row) + (f32::from(sy) + 0.5) / ss - oy) / scale + 40.0;
                    match logo_sample(x, y) {
                        1 => on_chevron += 1,
                        2 => on_cursor += 1,
                        _ => {}
                    }
                }
            }
            let color = if on_chevron >= on_cursor { chevron } else { cursor };
            let [_, r, g, b] = color.to_be_bytes();
            let alpha =
                u8::try_from(((on_chevron + on_cursor) * 255 + SAMPLES / 2) / SAMPLES).unwrap_or(u8::MAX);
            out.extend_from_slice(&[b, g, r, alpha]);
        }
    }
    // Masque AND : la transparence est portée par l'alpha.
    out.resize(out.len() + mask_row * side, 0);
    out
}

/// 7.1.0 : `.res` de [`res_from_ico`] (groupe 1 = `sentier.ico`, inchangé),
/// suivi des groupes 2 à 4 (variantes [`LOGO_VARIANTS`], tailles
/// [`LOGO_ICON_SIZES`]) ; leurs `RT_ICON` suivent ceux de l'ICO.
pub fn res_with_logo_icons(ico: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = res_from_ico(ico)?;
    let first = u16::try_from(parse_ico(ico)?.len()).map_err(|_| "trop d'images".to_owned())?;
    let mut next_id = first;
    let count = u16::try_from(LOGO_ICON_SIZES.len()).map_err(|_| "trop de tailles".to_owned())?;
    for (group_id, (chevron, cursor)) in (2u16..).zip(LOGO_VARIANTS) {
        let mut group = Vec::with_capacity(6 + LOGO_ICON_SIZES.len() * 14);
        group.extend_from_slice(&0u16.to_le_bytes()); // reserved
        group.extend_from_slice(&1u16.to_le_bytes()); // type : icône
        group.extend_from_slice(&count.to_le_bytes());
        for size in LOGO_ICON_SIZES {
            next_id = next_id.checked_add(1).ok_or_else(|| "trop d'icônes".to_owned())?;
            let dib = logo_icon_dib(size, chevron, cursor);
            push_entry(&mut out, RT_ICON, next_id, ICON_FLAGS, LANG_EN_US, &dib)?;
            group.extend_from_slice(&[size, size, 0, 0]);
            group.extend_from_slice(&1u16.to_le_bytes()); // plans
            group.extend_from_slice(&32u16.to_le_bytes()); // bits
            let bytes = u32::try_from(dib.len()).map_err(|_| "image trop grande".to_owned())?;
            group.extend_from_slice(&bytes.to_le_bytes());
            group.extend_from_slice(&next_id.to_le_bytes());
        }
        push_entry(&mut out, RT_GROUP_ICON, group_id, GROUP_FLAGS, LANG_EN_US, &group)?;
    }
    Ok(out)
}
