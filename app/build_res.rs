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
    while out.len() % 4 != 0 {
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
