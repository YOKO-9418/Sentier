//! V5 F — module de ressource d'icône (`app/build_res.rs`, inclus aussi par
//! `build.rs`) : structure exacte du `.res` produit depuis le vrai
//! `sentier.ico`, refus propre des `.ico` hostiles (jamais de panique).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

#[path = "../build_res.rs"]
mod build_res;

use build_res::{
    logo_icon_dib, res_from_ico, res_with_logo_icons, LOGO_ICON_SIZES, LOGO_VARIANTS, MAX_ICO_IMAGES,
    MAX_ICO_IMAGE_BYTES,
};

const _: () = assert!(MAX_ICO_IMAGES == 16);

const ICO: &[u8] = include_bytes!("../assets/sentier.ico");

fn u16le(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Entrée lue dans un `.res` : (type, nom, drapeaux, langue, données).
struct ResEntry {
    kind: u16,
    name: u16,
    flags: u16,
    lang: u16,
    data: Vec<u8>,
}

fn parse_res(res: &[u8]) -> Vec<ResEntry> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < res.len() {
        assert_eq!(at % 4, 0, "entrée alignée sur 4 octets");
        let size = u32le(res, at) as usize;
        assert_eq!(u32le(res, at + 4), 32, "HeaderSize");
        assert_eq!(u16le(res, at + 8), 0xFFFF, "TYPE ordinal");
        assert_eq!(u16le(res, at + 12), 0xFFFF, "NAME ordinal");
        assert_eq!(u32le(res, at + 16), 0, "DataVersion");
        assert_eq!(u32le(res, at + 24), 0, "Version");
        assert_eq!(u32le(res, at + 28), 0, "Characteristics");
        out.push(ResEntry {
            kind: u16le(res, at + 10),
            name: u16le(res, at + 14),
            flags: u16le(res, at + 20),
            lang: u16le(res, at + 22),
            data: res[at + 32..at + 32 + size].to_vec(),
        });
        at += 32 + size;
        at = at.div_ceil(4) * 4;
        assert!(at <= res.len(), "bourrage dans le fichier");
    }
    out
}

/// `.res` du vrai `sentier.ico` : entrée vide, 7 `RT_ICON` (1 à 7), un
/// `RT_GROUP_ICON` (1) dont les entrées renvoient aux `RT_ICON` et reprennent
/// les champs de l'ICO ; tailles cohérentes.
#[test]
fn v5_res_from_real_ico_structure() {
    assert_eq!(&ICO[..6], &[0, 0, 1, 0, 7, 0], "ICO à 7 images");
    let res = res_from_ico(ICO).unwrap();
    assert_eq!(res.len() % 4, 0);
    let e = parse_res(&res);
    assert_eq!(e.len(), 1 + 7 + 1);
    // Entrée vide obligatoire : 32 octets, tout à zéro hors HeaderSize et 0xFFFF.
    assert_eq!(
        &res[..32],
        &[
            0, 0, 0, 0, 32, 0, 0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0
        ]
    );
    for (i, icon) in e[1..8].iter().enumerate() {
        assert_eq!((icon.kind, icon.name, icon.flags, icon.lang), (3, i as u16 + 1, 0x1010, 0x0409));
        // Données = octets de l'image de l'ICO, tels quels.
        let entry = 6 + 16 * i;
        let (size, off) = (u32le(ICO, entry + 8) as usize, u32le(ICO, entry + 12) as usize);
        assert_eq!(icon.data, &ICO[off..off + size]);
    }
    let g = &e[8];
    assert_eq!((g.kind, g.name, g.flags, g.lang), (14, 1, 0x1030, 0x0409));
    assert_eq!(g.data.len(), 6 + 7 * 14);
    assert_eq!((u16le(&g.data, 0), u16le(&g.data, 2), u16le(&g.data, 4)), (0, 1, 7));
    let mut sizes = Vec::new();
    for i in 0..7 {
        let d = &g.data[6 + 14 * i..6 + 14 * (i + 1)];
        let entry = 6 + 16 * i;
        assert_eq!(&d[..4], &[ICO[entry], ICO[entry + 1], ICO[entry + 2], 0], "largeur, hauteur, couleurs");
        assert_eq!(u16le(d, 4), u16le(ICO, entry + 4), "plans");
        assert_eq!(u16le(d, 6), u16le(ICO, entry + 6), "bits");
        assert_eq!(u32le(d, 8) as usize, e[1 + i].data.len(), "bytesInRes = taille du RT_ICON");
        assert_eq!(u16le(d, 12), i as u16 + 1, "identifiant du RT_ICON correspondant");
        sizes.push(if d[0] == 0 { 256 } else { u32::from(d[0]) });
    }
    sizes.sort_unstable();
    assert_eq!(sizes, vec![16, 24, 32, 48, 64, 128, 256], "7 tailles (0 = 256)");
}

/// V5.1 : l'icône de fenêtre (`platform::window_icon`) charge le groupe
/// `APP_ICON_ID` ; c'est bien l'identifiant du SEUL `RT_GROUP_ICON` produit.
#[test]
fn v51_group_icon_id_matches_window_icon() {
    let res = res_from_ico(ICO).unwrap();
    let groups: Vec<u16> = parse_res(&res).iter().filter(|e| e.kind == 14).map(|e| e.name).collect();
    assert_eq!(groups, vec![sshclient_platform::window_icon::APP_ICON_ID]);
}

/// `.ico` minimal valide à `n` images de `size` octets.
fn ico_with(n: u16, size: u32) -> Vec<u8> {
    let mut v = vec![0, 0, 1, 0];
    v.extend_from_slice(&n.to_le_bytes());
    let dir_end = 6 + 16 * u32::from(n);
    for i in 0..u32::from(n) {
        v.extend_from_slice(&[16, 16, 0, 0, 1, 0, 32, 0]);
        v.extend_from_slice(&size.to_le_bytes());
        v.extend_from_slice(&(dir_end + i * size).to_le_bytes());
    }
    v.resize(v.len() + (size * u32::from(n)) as usize, 0xAB);
    v
}

#[test]
fn v5_res_from_hostile_ico_refused() {
    assert!(res_from_ico(&ico_with(1, 40)).is_ok(), "témoin valide");
    assert!(res_from_ico(&ico_with(16, 8)).is_ok(), "16 images : borne incluse");
    let refuse = |b: &[u8], why: &str| {
        let e = res_from_ico(b).expect_err(why);
        assert!(e.starts_with("icône invalide"), "{why} : {e}");
    };
    refuse(&[], "vide");
    refuse(&ICO[..5], "en-tête tronqué");
    refuse(&ICO[..6 + 16 * 3], "répertoire tronqué");
    refuse(&ICO[..ICO.len() - 1], "dernière image tronquée");
    refuse(&[0, 0, 2, 0, 1, 0], "type 2 (curseur)");
    refuse(&[1, 0, 1, 0, 1, 0], "réservé non nul");
    refuse(&ico_with(0, 8), "n = 0");
    refuse(&ico_with(17, 8), "n = 17");
    // Décalage hors fichier, débordement, image dans le répertoire.
    let mut b = ico_with(1, 40);
    b[18..22].copy_from_slice(&10_000u32.to_le_bytes());
    refuse(&b, "décalage hors fichier");
    b[18..22].copy_from_slice(&u32::MAX.to_le_bytes());
    refuse(&b, "décalage + taille débordent");
    b[18..22].copy_from_slice(&0u32.to_le_bytes());
    refuse(&b, "image chevauchant l'en-tête");
    // Taille d'image nulle ou énorme.
    let mut b = ico_with(1, 40);
    b[14..18].copy_from_slice(&0u32.to_le_bytes());
    refuse(&b, "taille nulle");
    b[14..18].copy_from_slice(&(MAX_ICO_IMAGE_BYTES as u32 + 1).to_le_bytes());
    refuse(&b, "taille > 1 Mio");
    b[14..18].copy_from_slice(&u32::MAX.to_le_bytes());
    refuse(&b, "taille énorme");
}

/// Octets aléatoires (50 graines) et ICO réel altéré : jamais de panique.
#[test]
fn v5_res_from_random_bytes_never_panics() {
    let mut rng = sshclient_core::testutil::Rng::new(0x1C0_5E47);
    for seed in 0..50u64 {
        let len = rng.below(2048) as usize;
        let mut b = rng.bytes(len);
        if seed.is_multiple_of(2) && b.len() >= 6 {
            // En-tête plausible pour aller plus loin que la première vérification.
            b[..6].copy_from_slice(&[0, 0, 1, 0, (seed % 18) as u8, 0]);
        }
        let _ = res_from_ico(&b);
        let mut ico = ICO.to_vec();
        for _ in 0..8 {
            let i = rng.below(ico.len() as u64) as usize;
            ico[i] = rng.next_u64() as u8;
        }
        if let Ok(res) = res_from_ico(&ico) {
            assert_eq!(res.len() % 4, 0);
        }
    }
}

/// 7.1.0 : `.res` livré = celui de `sentier.ico` (groupe 1, inchangé : icône de
/// l'exe dans l'Explorateur) SUIVI des groupes 2 à 4 (variantes du logo) ; un
/// groupe par rang de `core::limits::LOGO_IDS`, autant que `window_icon::ICON_GROUPS`.
#[test]
fn v71_res_with_logo_icons_structure() {
    use sshclient_platform::window_icon::{APP_ICON_ID, ICON_GROUPS};
    assert_eq!(sshclient_core::limits::LOGO_IDS.len(), usize::from(ICON_GROUPS));
    assert_eq!(LOGO_VARIANTS.len() + 1, usize::from(ICON_GROUPS));
    let base = res_from_ico(ICO).unwrap();
    let res = res_with_logo_icons(ICO).unwrap();
    assert!(res.starts_with(&base), "groupe 1 et ses 7 images strictement inchangés");
    assert_eq!(res.len() % 4, 0);
    let e = parse_res(&res);
    let groups: Vec<u16> = e.iter().filter(|x| x.kind == 14).map(|x| x.name).collect();
    assert_eq!(groups, vec![APP_ICON_ID, 2, 3, 4], "groupe 1 d'abord (plus bas : icône de l'exe)");
    let icons: Vec<&ResEntry> = e.iter().filter(|x| x.kind == 3).collect();
    assert_eq!(icons.len(), 7 + 3 * LOGO_ICON_SIZES.len());
    let ids: Vec<u16> = icons.iter().map(|x| x.name).collect();
    assert_eq!(ids, (1..=u16::try_from(icons.len()).unwrap()).collect::<Vec<_>>(), "identifiants uniques");
    for x in &e[1..] {
        assert_eq!((x.lang, x.flags), (0x0409, if x.kind == 3 { 0x1010 } else { 0x1030 }));
    }
    for g in e.iter().filter(|x| x.kind == 14 && x.name > 1) {
        let n = LOGO_ICON_SIZES.len();
        assert_eq!(g.data.len(), 6 + 14 * n);
        assert_eq!((u16le(&g.data, 0), u16le(&g.data, 2), usize::from(u16le(&g.data, 4))), (0, 1, n));
        for (i, size) in LOGO_ICON_SIZES.iter().enumerate() {
            let d = &g.data[6 + 14 * i..6 + 14 * (i + 1)];
            assert_eq!(&d[..4], &[*size, *size, 0, 0]);
            assert_eq!((u16le(d, 4), u16le(d, 6)), (1, 32), "plans, bits");
            let icon = icons.iter().find(|x| x.name == u16le(d, 12)).unwrap();
            assert_eq!(u32le(d, 8) as usize, icon.data.len(), "bytesInRes = taille du RT_ICON");
            // DIB : en-tête de 40 octets, hauteur double (image + masque), 32 bits, BI_RGB.
            let side = u32::from(*size);
            assert_eq!(u32le(&icon.data, 0), 40);
            assert_eq!((u32le(&icon.data, 4), u32le(&icon.data, 8)), (side, 2 * side));
            assert_eq!((u16le(&icon.data, 12), u16le(&icon.data, 14), u32le(&icon.data, 16)), (1, 32, 0));
            let mask = side * (side.div_ceil(32) * 4);
            assert_eq!(icon.data.len() as u32, 40 + side * side * 4 + mask);
            assert_eq!(u32le(&icon.data, 20), side * side * 4 + mask, "biSizeImage");
        }
    }
    // Coût mesuré du livrable : < 160 Kio ajoutés aux ressources de l'exe.
    assert!(res.len() - base.len() < 160 * 1024, "{} octets ajoutés", res.len() - base.len());
}

/// 7.1.0 : rendu des variantes : pixel (x, y) depuis le haut → (B, G, R, A).
fn pixel(dib: &[u8], side: usize, x: usize, y: usize) -> [u8; 4] {
    let at = 40 + ((side - 1 - y) * side + x) * 4;
    [dib[at], dib[at + 1], dib[at + 2], dib[at + 3]]
}

/// Géométrie du SVG (repère 60 40 168 160 → 64 px : 0,381 px par unité, 1,52 px
/// de marge verticale) : sommet du chevron (146,118) → pixel (32,31), centre du
/// curseur (178,176) → (44,53), coin et centre du « vide » transparents.
#[test]
fn v71_logo_icons_follow_svg_geometry() {
    let [(teal, amber), (black, _), (white, _)] = LOGO_VARIANTS;
    let sym = logo_icon_dib(64, teal, amber);
    assert_eq!(pixel(&sym, 64, 32, 31), [0xD4, 0xEA, 0x5E, 255], "chevron turquoise opaque");
    assert_eq!(pixel(&sym, 64, 44, 53), [0x24, 0xBF, 0xFB, 255], "curseur ambre opaque");
    for (x, y) in [(0, 0), (63, 0), (0, 63), (63, 63), (55, 20), (20, 31)] {
        assert_eq!(pixel(&sym, 64, x, y)[3], 0, "transparent en ({x},{y})");
    }
    let noir = logo_icon_dib(64, black, black);
    let blanc = logo_icon_dib(64, white, white);
    for (x, y) in [(32, 31), (44, 53)] {
        assert_eq!(pixel(&noir, 64, x, y), [0, 0, 0, 255]);
        assert_eq!(pixel(&blanc, 64, x, y), [255, 255, 255, 255]);
    }
    // Même couverture (alpha) pour les trois variantes, à chaque taille.
    for size in LOGO_ICON_SIZES {
        let side = usize::from(size);
        let (a, b, c) = (
            logo_icon_dib(size, teal, amber),
            logo_icon_dib(size, black, black),
            logo_icon_dib(size, white, white),
        );
        for i in 0..side * side {
            assert_eq!(a[40 + 4 * i + 3], b[40 + 4 * i + 3]);
            assert_eq!(b[40 + 4 * i + 3], c[40 + 4 * i + 3]);
        }
        let covered = (0..side * side).filter(|i| a[40 + 4 * i + 3] > 0).count();
        assert!(
            covered > side * side / 10 && covered < side * side / 2,
            "{size} px : {covered} pixels couverts"
        );
    }
}
