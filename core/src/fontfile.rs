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
}
