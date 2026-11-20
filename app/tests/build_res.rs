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

use build_res::{res_from_ico, MAX_ICO_IMAGES, MAX_ICO_IMAGE_BYTES};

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
        if seed % 2 == 0 && b.len() >= 6 {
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
