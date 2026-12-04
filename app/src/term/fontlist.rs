//! V6 : polices à chasse fixe installées sur le PC (registre de Windows) et
//! chargement d'une police choisie. Une police est une ENTRÉE NON FIABLE :
//! - chemin : refus des chemins réseau (`core::localpath`) AVANT tout accès
//!   disque, aucun `..`, puis chemin canonique (liens résolus) qui doit rester
//!   sous `%WINDIR%\Fonts` ou le dossier de polices de l'utilisateur ;
//! - taille bornée (`MAX_FONT_FILE_BYTES`), extensions `.ttf`/`.otf`/`.ttc`
//!   seulement (`.fon` et polices bitmap ignorées) ;
//! - analyse hors du fil de l'interface (appelant), sous `catch_unwind` ;
//! - chasse fixe : indicateur `post.isFixedPitch` (en-tête, `core::fontfile`)
//!   PUIS mesure des avances par `fontdue` sur un échantillon.
//!
//! La liste n'est construite qu'à la demande (sélecteur des Réglages), bornée
//! (`MAX_FONT_CHOICES`), triée, et libérée à la fermeture : aucun cache.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use sshclient_core::limits::{
    FONT_FIXED_PITCH_TOLERANCE, FONT_MAX_ADVANCE_EM, FONT_MAX_GLYPH_EM, FONT_MAX_LINE_EM,
    FONT_MIN_ADVANCE_EM, FONT_MIN_LINE_EM, MAX_FONT_CHOICES, MAX_FONT_FAMILY_BYTES, MAX_FONT_FILE_BYTES,
};

/// Police proposée : famille, fichier, rang de la face dans une collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontChoice {
    pub family: String,
    pub path: PathBuf,
    pub index: u32,
}

/// Résultat d'un balayage : polices retenues et nombre de familles écartées
/// (chasse variable, fichier illisible ou refusé).
#[derive(Debug, Default)]
pub struct FontScan {
    pub choices: Vec<FontChoice>,
    pub excluded: usize,
}

/// Mots de style : une valeur du registre qui en contient un est une variante
/// (gras, italique…) d'une famille, pas la famille elle-même.
const STYLE_WORDS: &[&str] = &[
    "bold",
    "italic",
    "oblique",
    "light",
    "thin",
    "medium",
    "semibold",
    "demibold",
    "black",
    "heavy",
    "extralight",
    "ultralight",
    "extrabold",
    "ultrabold",
    "semilight",
    "book",
];

/// Familles d'une valeur du registre (« Consolas (TrueType) » → « Consolas » ;
/// « MS Gothic & MS UI Gothic & MS PGothic (TrueType) » → trois faces ;
/// « Consolas Bold (TrueType) » → aucune). Noms nettoyés et bornés.
pub fn families_of(reg_name: &str) -> Vec<String> {
    let base = match reg_name.rfind(" (") {
        Some(i) if reg_name.ends_with(')') => reg_name.get(..i).unwrap_or(reg_name),
        _ => reg_name,
    };
    base.split(" & ")
        .map(|f| {
            let f = f.trim();
            let f = f.strip_suffix(" Regular").unwrap_or(f);
            f.trim().to_owned()
        })
        .map(|f| if is_style_variant(&f) { String::new() } else { f })
        .map(|f| if valid_family(&f) { f } else { String::new() })
        .collect()
}

fn is_style_variant(f: &str) -> bool {
    f.split_whitespace().skip(1).any(|w| STYLE_WORDS.iter().any(|s| w.eq_ignore_ascii_case(s)))
}

/// Nom de famille acceptable (réglage ou liste) : non vide, borné, sans
/// caractère de contrôle ni de mise en forme invisible.
pub fn valid_family(f: &str) -> bool {
    !f.is_empty()
        && f.len() <= MAX_FONT_FAMILY_BYTES
        && f.chars().all(|c| !c.is_control() && !sshclient_core::sanitize::is_format_char(c))
}

fn allowed_extension(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["ttf", "otf", "ttc"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Dossiers de polices autorisés : `%WINDIR%\Fonts` et
/// `%LOCALAPPDATA%\Microsoft\Windows\Fonts`. V7 (audit) : ces variables
/// d'environnement sont contrôlées comme tout chemin venant de l'extérieur
/// (`localpath`) : une valeur réseau (chemin UNC) écarte le dossier AVANT
/// tout accès disque (sinon `canonicalize` ouvrirait une connexion SMB).
pub fn font_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(w) = std::env::var_os("WINDIR") {
        v.push(PathBuf::from(w).join("Fonts"));
    }
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        v.push(PathBuf::from(l).join("Microsoft").join("Windows").join("Fonts"));
    }
    v.retain(|d| d.to_str().is_some_and(|s| sshclient_core::localpath::check_local(s).is_ok()));
    v
}

/// Chemin d'un fichier de police venant du registre, contrôlé : réseau
/// refusé AVANT tout accès disque, aucun `..`, extension permise, puis chemin
/// canonique (liens résolus) sous l'un des dossiers `allowed`. `None` sinon.
pub fn checked_font_path(file: &str, allowed: &[PathBuf]) -> Option<PathBuf> {
    sshclient_core::localpath::check_local(file).ok()?;
    let raw = Path::new(file);
    if raw.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    let full = if raw.is_absolute() {
        raw.to_path_buf()
    } else if raw.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
        allowed.first()?.join(raw)
    } else {
        // `C:rel`, `\rel` : formes ambiguës refusées.
        return None;
    };
    if !allowed_extension(&full) {
        return None;
    }
    // V7 (audit) : chemin JOINT et dossiers recontrôlés avant tout accès disque.
    let local = |p: &Path| p.to_str().is_some_and(|s| sshclient_core::localpath::check_local(s).is_ok());
    if !local(&full) {
        return None;
    }
    let canon = std::fs::canonicalize(&full).ok()?;
    let inside =
        allowed.iter().any(|d| local(d) && std::fs::canonicalize(d).is_ok_and(|d| canon.starts_with(&d)));
    (inside && allowed_extension(&canon)).then_some(canon)
}

/// Faces déclarées à chasse fixe (en-tête seulement : deux petites lectures).
fn header_fixed_faces(path: &Path) -> Vec<bool> {
    let Ok(mut f) = std::fs::File::open(path) else { return Vec::new() };
    let Ok(len) = f.metadata().map(|m| m.len()) else { return Vec::new() };
    let mut read_at = |at: u64, buf: &mut [u8]| -> bool {
        f.seek(SeekFrom::Start(at)).is_ok() && f.read_exact(buf).is_ok()
    };
    sshclient_core::fontfile::fixed_pitch_faces(&mut read_at, len)
}

/// Erreur de chargement d'une police (message non bloquant, police intégrée gardée).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontError {
    NotFound,
    Refused,
    TooLarge,
    Unreadable,
    NotMonospace,
}

/// Analyse `bytes` (face `index`) sous `catch_unwind` et vérifie la chasse
/// fixe par mesure des avances. Aucune panique ne remonte.
pub fn parse_monospace(bytes: &[u8], index: u32) -> Result<fontdue::Font, FontError> {
    // V7 (audit) : `catch_unwind` ne rattrape ni une boucle ni un épuisement
    // mémoire (arrêt du processus) : coût de tracé borné AVANT `fontdue`.
    if !sshclient_core::fontfile::outline_work_ok(bytes, index) {
        return Err(FontError::Refused);
    }
    let settings = fontdue::FontSettings { collection_index: index, scale: 20.0, load_substitutions: false };
    let parsed =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fontdue::Font::from_bytes(bytes, settings)));
    let font = match parsed {
        Ok(Ok(f)) => f,
        _ => return Err(FontError::Unreadable),
    };
    if is_monospace(&font) {
        Ok(font)
    } else {
        Err(FontError::NotMonospace)
    }
}

/// Mesure des avances (`i`, `W`, `M`, `.`, `0`, espace) à 20 px : écart ≤
/// `FONT_FIXED_PITCH_TOLERANCE` × taille. Glyphes latins absents → refus.
pub fn is_monospace(font: &fontdue::Font) -> bool {
    const SAMPLE: [char; 6] = ['i', 'W', 'M', '.', '0', ' '];
    const PX: f32 = 20.0;
    // V7 (audit) : dimensions bornées (une avance, une ligne ou une boîte de
    // glyphe démesurée ferait allouer des Gio au rendu).
    let Some(line) = font.horizontal_line_metrics(PX) else { return false };
    let lh = line.new_line_size;
    if !lh.is_finite() || !(FONT_MIN_LINE_EM * PX..=FONT_MAX_LINE_EM * PX).contains(&lh) {
        return false;
    }
    let mut min = f32::MAX;
    let mut max = 0.0f32;
    for c in SAMPLE {
        if c != ' ' && font.lookup_glyph_index(c) == 0 {
            return false;
        }
        let m = font.metrics(c, PX);
        let a = m.advance_width;
        if !a.is_finite() || !(FONT_MIN_ADVANCE_EM * PX..=FONT_MAX_ADVANCE_EM * PX).contains(&a) {
            return false;
        }
        let biggest = usize::max(m.width, m.height);
        if !glyph_box_ok(biggest, PX) {
            return false;
        }
        min = min.min(a);
        max = max.max(a);
    }
    max - min <= FONT_FIXED_PITCH_TOLERANCE * PX
}

/// V7 (audit) : côté (pixels) d'une boîte de glyphe acceptable à la taille `px`.
pub fn glyph_box_ok(side: usize, px: f32) -> bool {
    let max = (FONT_MAX_GLYPH_EM * px.max(1.0)).ceil();
    let s = side as f32;
    s <= max
}

/// Polices à chasse fixe installées (registre HKLM puis HKCU), sans doublon
/// de famille (insensible à la casse), triées, au plus `MAX_FONT_CHOICES`.
/// Entrées/sorties bloquantes : à appeler hors du fil de l'interface.
pub fn scan_installed() -> FontScan {
    scan_entries(&sshclient_platform::fonts::registry_entries(), &font_dirs(), true)
}

fn scan_entries(
    entries: &[sshclient_platform::fonts::FontEntry],
    dirs: &[PathBuf],
    measure: bool,
) -> FontScan {
    let mut scan = FontScan::default();
    let mut seen = std::collections::HashSet::new();
    for e in entries {
        let fams = families_of(&e.name);
        if fams.iter().all(String::is_empty) {
            continue;
        }
        let Some(path) = checked_font_path(&e.file, dirs) else {
            scan.excluded = scan.excluded.saturating_add(1);
            continue;
        };
        let flags = header_fixed_faces(&path);
        // Collection dont le nombre de noms ne correspond pas : face 0 seulement.
        let pairs: Vec<(usize, &String)> = if fams.len() == flags.len() {
            fams.iter().enumerate().collect()
        } else {
            fams.iter().take(1).map(|f| (0, f)).collect()
        };
        for (i, fam) in pairs {
            if fam.is_empty() || !seen.insert(fam.to_lowercase()) {
                continue;
            }
            let fixed = flags.get(i).copied().unwrap_or(false);
            let Ok(index) = u32::try_from(i) else { continue };
            if !fixed || (measure && load_checked(&path, index).is_err()) {
                scan.excluded = scan.excluded.saturating_add(1);
                continue;
            }
            if scan.choices.len() < MAX_FONT_CHOICES {
                scan.choices.push(FontChoice { family: fam.clone(), path: path.clone(), index });
            }
        }
    }
    scan.choices.sort_by_key(|c| c.family.to_lowercase());
    scan
}

/// Lit (taille bornée) et vérifie une police à un chemin déjà contrôlé.
fn load_checked(path: &Path, index: u32) -> Result<fontdue::Font, FontError> {
    let bytes = match sshclient_core::appfile::read_bounded(path, MAX_FONT_FILE_BYTES) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => return Err(FontError::TooLarge),
        Err(_) => return Err(FontError::Unreadable),
    };
    parse_monospace(&bytes, index)
}

/// Charge la famille `family` (réglage) : retrouvée par la liste du registre
/// au moment de l'appel, puis mêmes contrôles que la liste. Bloquant.
pub fn load_family(family: &str) -> Result<(String, fontdue::Font), FontError> {
    if !valid_family(family) {
        return Err(FontError::Refused);
    }
    let dirs = font_dirs();
    for e in sshclient_platform::fonts::registry_entries() {
        let fams = families_of(&e.name);
        let Some(i) = fams.iter().position(|f| f.eq_ignore_ascii_case(family)) else { continue };
        let Some(path) = checked_font_path(&e.file, &dirs) else { return Err(FontError::Refused) };
        let flags = header_fixed_faces(&path);
        let index = if fams.len() == flags.len() { i } else { 0 };
        let Ok(index) = u32::try_from(index) else { return Err(FontError::Refused) };
        let name = fams.get(i).cloned().unwrap_or_default();
        return load_checked(&path, index).map(|f| (name, f));
    }
    Err(FontError::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sshclient_core::testutil::TempDir;

    #[test]
    fn v6_families_from_registry_names() {
        assert_eq!(families_of("Consolas (TrueType)"), vec!["Consolas"]);
        assert_eq!(families_of("Cascadia Mono Regular (TrueType)"), vec!["Cascadia Mono"]);
        assert_eq!(families_of("Consolas Bold (TrueType)"), vec![""]);
        assert_eq!(families_of("Courier New Bold Italic (TrueType)"), vec![""]);
        assert_eq!(families_of("Lucida Console (TrueType)"), vec!["Lucida Console"]);
        assert_eq!(
            families_of("MS Gothic & MS UI Gothic & MS PGothic (TrueType)"),
            vec!["MS Gothic", "MS UI Gothic", "MS PGothic"]
        );
        assert_eq!(families_of("Bold"), vec!["Bold"]); // un seul mot : pas une variante
                                                       // Hostiles : contrôle, bidi, trop long → écartés.
        assert_eq!(families_of("Evil\u{0}Font (TrueType)"), vec![""]);
        assert_eq!(families_of("\u{202E}fnoc (TrueType)"), vec![""]);
        let long = format!("{} (TrueType)", "A".repeat(MAX_FONT_FAMILY_BYTES + 1));
        assert_eq!(families_of(&long), vec![""]);
        assert!(valid_family("Cascadia Mono"));
        assert!(!valid_family(""));
        assert!(!valid_family(&"x".repeat(MAX_FONT_FAMILY_BYTES + 1)));
    }

    #[test]
    fn v6_font_paths_outside_folders_refused() {
        let d = TempDir::new("fonts-paths");
        let fonts = d.path().join("Fonts");
        let user = d.path().join("UserFonts");
        let outside = d.path().join("ailleurs");
        for p in [&fonts, &user, &outside] {
            std::fs::create_dir_all(p).unwrap();
        }
        std::fs::write(fonts.join("ok.ttf"), b"x").unwrap();
        std::fs::write(fonts.join("bitmap.fon"), b"x").unwrap();
        std::fs::write(user.join("u.otf"), b"x").unwrap();
        std::fs::write(outside.join("evil.ttf"), b"x").unwrap();
        let allowed = vec![fonts.clone(), user.clone()];
        assert!(checked_font_path("ok.ttf", &allowed).is_some());
        assert!(checked_font_path(&user.join("u.otf").to_string_lossy(), &allowed).is_some());
        // Hors des dossiers, `..`, réseau, extension, absent, formes ambiguës.
        assert!(checked_font_path(&outside.join("evil.ttf").to_string_lossy(), &allowed).is_none());
        assert!(checked_font_path("..\\ailleurs\\evil.ttf", &allowed).is_none());
        assert!(checked_font_path("sub\\..\\..\\ailleurs\\evil.ttf", &allowed).is_none());
        assert!(checked_font_path("\\\\serveur-inexistant\\p\\x.ttf", &allowed).is_none());
        assert!(checked_font_path("//serveur-inexistant/p/x.ttf", &allowed).is_none());
        assert!(checked_font_path("\\\\?\\UNC\\h\\p\\x.ttf", &allowed).is_none());
        assert!(checked_font_path("bitmap.fon", &allowed).is_none());
        assert!(checked_font_path("absent.ttf", &allowed).is_none());
        assert!(checked_font_path("C:ok.ttf", &allowed).is_none());
        assert!(checked_font_path("", &allowed).is_none());
        assert!(checked_font_path("ok.ttf\u{0}", &allowed).is_none());
        assert!(checked_font_path("ok.ttf", &[]).is_none());
    }

    /// V7 (audit) : un dossier de polices réseau (variable d'environnement
    /// `WINDIR`/`LOCALAPPDATA` piégée) est refusé SANS accès disque : avant V7,
    /// le chemin joint réseau partait vers `canonicalize` (connexion SMB).
    #[test]
    fn v7_network_font_dirs_refused_without_disk_access() {
        let t = std::time::Instant::now();
        for d in
            [r"\\hote-inexistant-v7\p\Fonts", r"\\?\UNC\hote-inexistant-v7\p\Fonts", "//hote-inexistant-v7/p"]
        {
            assert!(checked_font_path("consola.ttf", &[PathBuf::from(d)]).is_none(), "{d}");
        }
        assert!(t.elapsed() < std::time::Duration::from_millis(500), "aucune tentative réseau");
    }

    #[test]
    fn v6_font_parse_corrupt_oversized_and_proportional() {
        // Corrompue / aléatoire : erreur propre, jamais de panique.
        // V7 : refusées dès le pré-contrôle du coût de tracé (avant V7 : Unreadable).
        assert_eq!(parse_monospace(b"", 0).err(), Some(FontError::Refused));
        assert_eq!(parse_monospace(&[0u8; 64], 0).err(), Some(FontError::Refused));
        let mut rng = sshclient_core::testutil::Rng::new(6);
        for _ in 0..200 {
            let n = usize::try_from(rng.below(2048)).unwrap();
            let mut v = rng.bytes(n);
            if v.len() >= 4 {
                v[0..4].copy_from_slice(&[0, 1, 0, 0]);
            }
            assert!(parse_monospace(&v, 0).is_err());
        }
        // Fichier trop gros : refusé avant analyse.
        let d = TempDir::new("fonts-big");
        let big = d.path().join("big.ttf");
        let f = std::fs::File::create(&big).unwrap();
        f.set_len(MAX_FONT_FILE_BYTES + 1).unwrap();
        drop(f);
        assert_eq!(load_checked(&big, 0).err(), Some(FontError::TooLarge));
        // Vraies polices du système (si présentes) : Consolas fixe, Arial écartée.
        let dirs = font_dirs();
        if let Some(p) = checked_font_path("consola.ttf", &dirs) {
            assert!(load_checked(&p, 0).is_ok(), "Consolas devrait être à chasse fixe");
        }
        if let Some(p) = checked_font_path("arial.ttf", &dirs) {
            assert_eq!(load_checked(&p, 0).err(), Some(FontError::NotMonospace));
            assert_eq!(header_fixed_faces(&p), vec![false]);
        }
        assert_eq!(load_family("").err(), Some(FontError::Refused));
        assert_eq!(load_family("Police inexistante 12345").err(), Some(FontError::NotFound));
        assert_eq!(load_family("A\u{202E}B").err(), Some(FontError::Refused));
    }

    #[test]
    fn v6_scan_installed_only_fixed_sorted_bounded() {
        let s = scan_installed();
        assert!(s.choices.len() <= MAX_FONT_CHOICES);
        let fams: Vec<String> = s.choices.iter().map(|c| c.family.to_lowercase()).collect();
        let mut sorted = fams.clone();
        sorted.sort();
        assert_eq!(fams, sorted);
        let mut dedup = fams.clone();
        dedup.dedup();
        assert_eq!(fams, dedup);
        for c in &s.choices {
            let bytes = std::fs::read(&c.path).unwrap();
            assert!(parse_monospace(&bytes, c.index).is_ok(), "{}", c.family);
        }
        if checked_font_path("consola.ttf", &font_dirs()).is_some() {
            assert!(fams.iter().any(|f| f == "consolas"), "Consolas absente de {fams:?}");
        }
        if checked_font_path("arial.ttf", &font_dirs()).is_some() {
            assert!(!fams.iter().any(|f| f == "arial"));
            assert!(s.excluded > 0);
        }
    }

    // ------------------------------------------------------------ V7 (audit)

    fn be16(v: &mut Vec<u8>, x: u16) {
        v.extend_from_slice(&x.to_be_bytes());
    }

    /// Police TrueType COMPLÈTE (head, hhea, maxp, cmap, hmtx, loca, glyf) dont
    /// les glyphes de `i W M . 0 espace` pointent vers un composé en cascade :
    /// `levels` niveaux, chacun référençant 2 fois le suivant (2^levels tracés),
    /// feuille simple d'un point complétée à `leaf` octets. Avance unique 600/1000.
    fn bomb_font(levels: u16, leaf: usize) -> Vec<u8> {
        let mut glyphs: Vec<Vec<u8>> = vec![Vec::new()];
        for i in 0..levels {
            let mut g = vec![0xFF, 0xFF];
            g.extend_from_slice(&[0; 8]);
            for k in 0..2u16 {
                be16(&mut g, if k == 0 { 0x0021 } else { 0x0001 });
                be16(&mut g, i + 2);
                g.extend_from_slice(&[0; 4]);
            }
            glyphs.push(g);
        }
        let mut l = vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01, 0, 0, 0, 0];
        l.resize(leaf.max(l.len()), 0);
        glyphs.push(l);
        let n = u16::try_from(glyphs.len()).unwrap();
        let mut head = vec![0u8; 54];
        head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
        head[18..20].copy_from_slice(&1000u16.to_be_bytes());
        head[50..52].copy_from_slice(&1u16.to_be_bytes());
        let mut hhea = vec![0u8; 36];
        hhea[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        hhea[4..6].copy_from_slice(&800i16.to_be_bytes());
        hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes());
        hhea[34..36].copy_from_slice(&1u16.to_be_bytes());
        let mut maxp = vec![0, 0, 0x50, 0];
        be16(&mut maxp, n);
        let mut hmtx = Vec::new();
        be16(&mut hmtx, 600);
        be16(&mut hmtx, 0);
        hmtx.resize(4 + 2 * usize::from(n - 1), 0);
        // cmap format 4 : un segment par caractère → glyphe 1, puis 0xFFFF.
        let chars: [u16; 6] = [0x20, 0x2E, 0x30, 0x4D, 0x57, 0x69];
        let seg = u16::try_from(chars.len() + 1).unwrap();
        let mut sub = Vec::new();
        be16(&mut sub, 4);
        be16(&mut sub, 16 + 8 * seg);
        be16(&mut sub, 0);
        be16(&mut sub, seg * 2);
        sub.extend_from_slice(&[0; 6]);
        for c in chars {
            be16(&mut sub, c);
        }
        be16(&mut sub, 0xFFFF);
        be16(&mut sub, 0);
        for c in chars {
            be16(&mut sub, c);
        }
        be16(&mut sub, 0xFFFF);
        for c in chars {
            be16(&mut sub, 1u16.wrapping_sub(c));
        }
        be16(&mut sub, 1);
        sub.extend(std::iter::repeat_n(0u8, 2 * usize::from(seg)));
        let mut cmap = vec![0, 0, 0, 1, 0, 3, 0, 1, 0, 0, 0, 12];
        cmap.extend_from_slice(&sub);
        let (mut glyf, mut loca) = (Vec::new(), Vec::new());
        for g in &glyphs {
            loca.extend_from_slice(&u32::try_from(glyf.len()).unwrap().to_be_bytes());
            glyf.extend_from_slice(g);
        }
        loca.extend_from_slice(&u32::try_from(glyf.len()).unwrap().to_be_bytes());
        let tables: [(&[u8; 4], Vec<u8>); 7] = [
            (b"cmap", cmap),
            (b"glyf", glyf),
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", hmtx),
            (b"loca", loca),
            (b"maxp", maxp),
        ];
        let mut v = vec![0, 1, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0];
        let mut at = 12 + 16 * tables.len();
        for (tag, data) in &tables {
            v.extend_from_slice(*tag);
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

    /// V7 (audit, constat « police piégée ») : une police à glyphes composés en
    /// cascade est REFUSÉE avant `fontdue` (avant V7 : `parse_monospace`
    /// l'acceptait comme police à chasse fixe ; le pré-contrôle n'existait pas).
    #[test]
    fn v7_bomb_font_refused_before_fontdue() {
        let t = std::time::Instant::now();
        assert_eq!(parse_monospace(&bomb_font(21, 200), 0).err(), Some(FontError::Refused));
        assert_eq!(parse_monospace(&bomb_font(31, 200), 0).err(), Some(FontError::Refused));
        assert!(t.elapsed() < std::time::Duration::from_secs(2), "refus rapide");
        // Témoin : la même police SANS cascade est une police valide à chasse fixe.
        assert!(parse_monospace(&bomb_font(1, 200), 0).is_ok());
    }
}
