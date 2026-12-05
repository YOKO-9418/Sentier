//! Noms et chemins : protection contre un serveur malveillant.
//!
//! Un nom reçu du serveur n'est JAMAIS écrit hors du dossier de destination :
//! séparateurs, `.`/`..`, préfixes de lecteur, flux NTFS (`a:b`), noms de
//! périphériques Windows et caractères interdits sont refusés.

use std::path::{Path, PathBuf};

use crate::limits::{MAX_FILE_NAME_BYTES, MAX_PATH_BYTES};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    Empty,
    Dot,
    TooLong,
    PathTooLong,
    Separator(String),
    Control,
    Forbidden(String, char),
    Reserved(String),
    Trailing(String),
    Escapes,
    Format(String),
    ShortName(String),
    NonUtf8(String),
}

/// V5.2 : messages en paire FR/EN (langue effective au moment de l'affichage).
impl std::fmt::Display for NameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::display::tr;
        use crate::tr_fmt;
        let s = match self {
            Self::Empty => tr("nom vide", "empty name").to_owned(),
            Self::Dot => tr("nom « . » ou « .. » refusé", "name “.” or “..” rejected").to_owned(),
            Self::TooLong => tr_fmt!(
                "nom trop long (> {MAX_FILE_NAME_BYTES} octets)",
                "name too long (> {MAX_FILE_NAME_BYTES} bytes)"
            ),
            Self::PathTooLong => {
                tr_fmt!(
                    "chemin trop long (> {MAX_PATH_BYTES} octets)",
                    "path too long (> {MAX_PATH_BYTES} bytes)"
                )
            }
            Self::Separator(n) => tr_fmt!(
                "nom contenant un séparateur de chemin refusé : {n}",
                "name containing a path separator rejected: {n}"
            ),
            Self::Control => tr(
                "nom contenant un caractère de contrôle refusé",
                "name containing a control character rejected",
            )
            .to_owned(),
            Self::Forbidden(n, c) => {
                tr_fmt!(
                    "caractère « {c} » interdit sous Windows : {n}",
                    "character “{c}” not allowed on Windows: {n}"
                )
            }
            Self::Reserved(n) => tr_fmt!("nom réservé par Windows : {n}", "name reserved by Windows: {n}"),
            Self::Trailing(n) => tr_fmt!(
                "nom terminé par un point ou une espace refusé : {n}",
                "name ending with a period or a space rejected: {n}"
            ),
            Self::Escapes => tr(
                "chemin hors du dossier de destination refusé",
                "path outside the destination folder rejected",
            )
            .to_owned(),
            Self::Format(n) => tr_fmt!(
                "nom contenant un caractère invisible de mise en forme (bidi…) refusé : {n}",
                "name containing an invisible formatting character (bidi…) rejected: {n}"
            ),
            Self::ShortName(n) => tr_fmt!(
                "nom de la forme courte 8.3 (« NOM~1.EXT ») refusé : {n}",
                "8.3 short name form (“NAME~1.EXT”) rejected: {n}"
            ),
            Self::NonUtf8(n) => tr_fmt!(
                "nom non UTF-8 : opérations impossibles ({n})",
                "non-UTF-8 name: operations not possible ({n})"
            ),
        };
        f.write_str(&s)
    }
}

/// V3 B6 : forme courte 8.3 (`PROGRA~1`, `LONGFI~1.TXT`) : sous NTFS, elle peut
/// désigner un AUTRE fichier existant au nom long. Nom de 12 caractères au
/// plus contenant `~` suivi d'un chiffre.
fn is_short_alias(name: &str) -> bool {
    name.chars().count() <= 12
        && name.char_indices().any(|(i, c)| {
            c == '~'
                && name
                    .get(i.saturating_add(1)..)
                    .and_then(|r| r.chars().next())
                    .is_some_and(|d| d.is_ascii_digit())
        })
}

/// Caractères interdits dans un nom de fichier Windows (hors contrôles et séparateurs).
const FORBIDDEN: &[char] = &['<', '>', ':', '"', '|', '?', '*'];

/// Noms de périphériques Windows (avec ou sans extension, casse indifférente).
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM0", "LPT0", "COM1", "COM2", "COM3", "COM4", "COM5",
    "COM6", "COM7", "COM8", "COM9", "COM¹", "COM²", "COM³", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6",
    "LPT7", "LPT8", "LPT9", "LPT¹", "LPT²", "LPT³",
];

/// Affichage sûr d'un nom hostile dans un message (contrôles masqués, tronqué).
pub fn display_name(name: &str) -> String {
    // V7 (audit) : caractères bidi/invisibles masqués aussi (« \u{202E}gpj.exe »
    // s'affichait « exe.jpg » dans le volet distant et les messages).
    let mut s: String = name
        .chars()
        .take(80)
        .map(|c| if c.is_control() || crate::sanitize::is_format_char(c) { '\u{FFFD}' } else { c })
        .collect();
    if name.chars().count() > 80 {
        s.push('…');
    }
    s
}

fn is_control(c: char) -> bool {
    // C0, DEL et C1.
    c.is_control()
}

fn is_reserved(name: &str) -> bool {
    // Windows ignore l'extension et les espaces/points finaux : « nul .txt » = NUL.
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches([' ', '.']);
    RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem))
}

/// Valide un nom reçu du serveur pour l'écrire dans un dossier local.
pub fn safe_local_name(remote: &str) -> Result<String, NameError> {
    if remote.is_empty() {
        return Err(NameError::Empty);
    }
    if remote == "." || remote == ".." {
        return Err(NameError::Dot);
    }
    if remote.len() > MAX_FILE_NAME_BYTES {
        return Err(NameError::TooLong);
    }
    if remote.contains(is_control) {
        return Err(NameError::Control);
    }
    let shown = display_name(remote);
    if remote.contains(['/', '\\']) {
        return Err(NameError::Separator(shown));
    }
    if let Some(c) = remote.chars().find(|c| FORBIDDEN.contains(c)) {
        return Err(NameError::Forbidden(shown, c));
    }
    if remote.ends_with(['.', ' ']) {
        return Err(NameError::Trailing(shown));
    }
    if is_reserved(remote) {
        return Err(NameError::Reserved(shown));
    }
    // V3 B6 : « \u{202E}gpj.exe » s'afficherait « exe.jpg » dans l'Explorateur.
    if remote.chars().any(crate::sanitize::is_format_char) {
        return Err(NameError::Format(shown));
    }
    if is_short_alias(remote) {
        return Err(NameError::ShortName(shown));
    }
    Ok(remote.to_owned())
}

/// Propose un nom de remplacement explicite (l'interface le soumet à
/// l'utilisateur). `None` pour `.`, `..`, un nom vide ou contenant un
/// séparateur : ceux-là sont toujours refusés.
pub fn sanitize_local_name(remote: &str) -> Option<String> {
    if remote.is_empty() || remote == "." || remote == ".." || remote.contains(['/', '\\']) {
        return None;
    }
    let mut s: String = remote
        .chars()
        .map(|c| {
            if is_control(c) || FORBIDDEN.contains(&c) || crate::sanitize::is_format_char(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    if is_short_alias(&s) {
        s = s.replace('~', "_");
    }
    // Longueur bornée, coupée sur une frontière de caractère.
    if s.len() > MAX_FILE_NAME_BYTES {
        let mut cut = MAX_FILE_NAME_BYTES;
        while !s.is_char_boundary(cut) {
            cut = cut.saturating_sub(1);
        }
        s.truncate(cut);
    }
    // Points et espaces finaux remplacés (sans changer la longueur).
    let kept = s.trim_end_matches(['.', ' ']).len();
    let trailing = s.len().saturating_sub(kept);
    if trailing > 0 {
        s.truncate(kept);
        s.extend(std::iter::repeat_n('_', trailing));
    }
    if is_reserved(&s) {
        s.insert(0, '_');
        if s.len() > MAX_FILE_NAME_BYTES {
            return None;
        }
    }
    safe_local_name(&s).ok()
}

/// Chemin local `dest_dir/name`, après validation ; le parent du résultat
/// est exactement `dest_dir`.
pub fn join_local(dest_dir: &Path, name: &str) -> Result<PathBuf, NameError> {
    let name = safe_local_name(name)?;
    let p = dest_dir.join(&name);
    if p.parent() != Some(dest_dir) || p.file_name().and_then(|n| n.to_str()) != Some(name.as_str()) {
        return Err(NameError::Escapes);
    }
    if p.as_os_str().len() > MAX_PATH_BYTES {
        return Err(NameError::PathTooLong);
    }
    Ok(p)
}

/// Nom distant acceptable (listing, chemins distants) : non vide, ni `.`
/// ni `..`, sans `/` ni caractère de contrôle, longueur bornée. Les noms
/// valides côté Unix mais pas sous Windows (`CON`, `a<b`) sont acceptés ici
/// et refusés au moment d'écrire en local.
pub fn valid_remote_name(name: &str) -> Result<(), NameError> {
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name == "." || name == ".." {
        return Err(NameError::Dot);
    }
    if name.len() > MAX_FILE_NAME_BYTES {
        return Err(NameError::TooLong);
    }
    if name.contains(is_control) {
        return Err(NameError::Control);
    }
    if name.contains('/') {
        return Err(NameError::Separator(display_name(name)));
    }
    Ok(())
}

/// `dir/name` côté serveur (séparateur `/`).
pub fn remote_join(dir: &str, name: &str) -> Result<String, NameError> {
    valid_remote_name(name)?;
    let p = if dir.is_empty() {
        name.to_owned()
    } else if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    };
    check_remote_path(&p)?;
    Ok(p)
}

/// Longueur et caractères d'un chemin distant.
pub fn check_remote_path(path: &str) -> Result<(), NameError> {
    if path.is_empty() {
        return Err(NameError::Empty);
    }
    if path.len() > MAX_PATH_BYTES {
        return Err(NameError::PathTooLong);
    }
    if path.contains(is_control) {
        return Err(NameError::Control);
    }
    // V3 F : U+FFFD = octets non UTF-8 perdus au décodage : le chemin ne
    // désigne plus le fichier du serveur (peut-être un autre) → refusé.
    if path.contains('\u{FFFD}') {
        return Err(NameError::NonUtf8(display_name(&path.replace('\u{FFFD}', "\\x??"))));
    }
    Ok(())
}

/// Dossier parent d'un chemin distant (`/a/b` → `/a`, `/a` → `/`, `/` → `None`).
pub fn remote_parent(path: &str) -> Option<String> {
    let t = path.trim_end_matches('/');
    if t.is_empty() {
        return None;
    }
    match t.rfind('/') {
        None => Some(".".to_owned()),
        Some(i) => {
            let p = t.get(..i)?.trim_end_matches('/');
            Some(if p.is_empty() { "/" } else { p }.to_owned())
        }
    }
}

/// Dernier composant d'un chemin distant.
pub fn remote_file_name(path: &str) -> Option<&str> {
    let t = path.trim_end_matches('/');
    let n = t.rsplit('/').next()?;
    (!n.is_empty()).then_some(n)
}

/// Normalisation lexicale (`//`, `.`) ; `None` si le chemin contient `..`
/// (refusé pour les opérations destructrices) ou ne désigne rien
/// (`""`, `/`, `.`).
pub fn remote_normalize_for_delete(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for c in path.split('/') {
        match c {
            "" | "." => {}
            ".." => return None,
            c => parts.push(c),
        }
    }
    if parts.is_empty() {
        return None;
    }
    let joined = parts.join("/");
    Some(if path.starts_with('/') { format!("/{joined}") } else { joined })
}

/// Nom libre « nom (k).ext » pour le renommage automatique.
pub fn numbered_name(name: &str, k: u32) -> String {
    // Extension : dernier point, sauf en tête (« .bashrc » n'a pas d'extension).
    match name.rfind('.') {
        Some(i) if i > 0 => {
            let (stem, ext) = name.split_at(i);
            format!("{stem} ({k}){ext}")
        }
        _ => format!("{name} ({k})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Rng;

    const HOSTILE: &[&str] = &[
        "",
        ".",
        "..",
        "../evil",
        "..\\evil",
        "a/b",
        "a\\b",
        "/etc/passwd",
        "\\\\server\\share",
        "C:",
        "C:\\x",
        "c:x",
        "file:stream",
        "CON",
        "con",
        "Con.txt",
        "nul.txt",
        "NUL.tar.gz",
        "nul .txt",
        "AUX ",
        "PRN.",
        "COM1",
        "com9.log",
        "LPT1",
        "lpt9.x",
        "COM¹",
        "CONIN$",
        "a<b",
        "a>b",
        "a\"b",
        "a|b",
        "a?b",
        "a*b",
        "trailing.",
        "trailing ",
        "...",
        "a\0b",
        "a\nb",
        "a\rb",
        "\x1b[31m",
        "a\x7fb",
        "a\u{85}b",
    ];

    #[test]
    fn hostile_names_rejected() {
        for n in HOSTILE {
            assert!(safe_local_name(n).is_err(), "accepté à tort : {n:?}");
            let dest = Path::new("C:\\dest");
            assert!(join_local(dest, n).is_err(), "join accepté : {n:?}");
        }
        assert!(safe_local_name(&"a".repeat(MAX_FILE_NAME_BYTES + 1)).is_err());
    }

    /// V3 B6 : COM0/LPT0, caractères bidi/format, formes courtes 8.3.
    #[test]
    fn v3_reserved_bidi_and_short_names() {
        for n in [
            "COM0",
            "lpt0.txt",
            "\u{202E}gpj.exe",
            "a\u{200B}b",
            "x\u{2066}y",
            "PROGRA~1",
            "longfi~1.txt",
            "A~9",
        ] {
            assert!(safe_local_name(n).is_err(), "accepté à tort : {n:?}");
            let s = sanitize_local_name(n).unwrap();
            assert!(safe_local_name(&s).is_ok(), "{n:?} → {s:?}");
        }
        assert!(matches!(safe_local_name("\u{202E}gpj.exe"), Err(NameError::Format(_))));
        assert!(matches!(safe_local_name("PROGRA~1"), Err(NameError::ShortName(_))));
        for ok in ["a~b", "x~", "~", "nom-long-de-plus-de-12~1.txt", "~1-mais-long-nom.txt"] {
            assert_eq!(safe_local_name(ok).as_deref(), Ok(ok), "refusé à tort : {ok:?}");
        }
    }

    #[test]
    fn normal_names_accepted() {
        for n in [
            "a",
            ".bashrc",
            "fichier.txt",
            "été 2024.tar.gz",
            "CONSOLE",
            "com10",
            "LPT",
            "nul_",
            "a.b.c",
            " lead",
            "日本語",
        ] {
            assert_eq!(safe_local_name(n).as_deref(), Ok(n), "refusé à tort : {n:?}");
            let p = join_local(Path::new("C:\\dest"), n).unwrap();
            assert_eq!(p.parent(), Some(Path::new("C:\\dest")));
        }
    }

    #[test]
    fn sanitize_proposals() {
        assert_eq!(sanitize_local_name("CON").as_deref(), Some("_CON"));
        assert_eq!(sanitize_local_name("nul.txt").as_deref(), Some("_nul.txt"));
        assert_eq!(sanitize_local_name("a<b>c").as_deref(), Some("a_b_c"));
        assert_eq!(sanitize_local_name("x.").as_deref(), Some("x_"));
        assert_eq!(sanitize_local_name("a:b").as_deref(), Some("a_b"));
        assert_eq!(sanitize_local_name("a\nb").as_deref(), Some("a_b"));
        assert_eq!(sanitize_local_name("ok.txt").as_deref(), Some("ok.txt"));
        for n in ["", ".", "..", "a/b", "a\\b", "../x", "C:\\x"] {
            assert_eq!(sanitize_local_name(n), None, "{n:?}");
        }
        let long = "é".repeat(MAX_FILE_NAME_BYTES);
        let s = sanitize_local_name(&long).unwrap();
        assert!(s.len() <= MAX_FILE_NAME_BYTES);
    }

    #[test]
    fn remote_paths() {
        assert_eq!(remote_join("/a", "b").unwrap(), "/a/b");
        assert_eq!(remote_join("/", "b").unwrap(), "/b");
        assert_eq!(remote_join("/a/", "b").unwrap(), "/a/b");
        assert_eq!(remote_join("/a", "CON").unwrap(), "/a/CON");
        for n in ["", ".", "..", "a/b", "../x", "a\0b"] {
            assert!(remote_join("/a", n).is_err(), "{n:?}");
        }
        assert!(remote_join(&"/a".repeat(MAX_PATH_BYTES), "b").is_err());
        assert_eq!(remote_parent("/a/b").as_deref(), Some("/a"));
        assert_eq!(remote_parent("/a/b/").as_deref(), Some("/a"));
        assert_eq!(remote_parent("/a").as_deref(), Some("/"));
        assert_eq!(remote_parent("//a").as_deref(), Some("/"));
        assert_eq!(remote_parent("/"), None);
        assert_eq!(remote_parent("a").as_deref(), Some("."));
        assert_eq!(remote_file_name("/a/b/"), Some("b"));
        assert_eq!(remote_file_name("/"), None);
        for p in ["", "/", "//", ".", "/./", "/a/..", "a/../..", "/a/../b"] {
            assert_eq!(remote_normalize_for_delete(p), None, "{p:?}");
        }
        assert_eq!(remote_normalize_for_delete("//a/./b/").as_deref(), Some("/a/b"));
        assert_eq!(numbered_name("a.txt", 1), "a (1).txt");
        assert_eq!(numbered_name(".bashrc", 2), ".bashrc (2)");
        assert_eq!(numbered_name("noext", 3), "noext (3)");
    }

    #[test]
    fn random_names_never_escape() {
        let mut rng = Rng::new(0x5f7a_11ce);
        let alphabet = "./\\:<>|?*\"\0 \nCONULPTAUX1¹é$abc".as_bytes();
        let dest = Path::new("C:\\base\\dest");
        for _ in 0..20_000 {
            let len = usize::try_from(rng.below(12)).unwrap();
            let bytes = rng.texty(len, alphabet);
            let name = String::from_utf8_lossy(&bytes).into_owned();
            for candidate in [Some(name.clone()), sanitize_local_name(&name)].into_iter().flatten() {
                if let Ok(p) = join_local(dest, &candidate) {
                    assert_eq!(p.parent(), Some(dest), "{candidate:?}");
                    assert_eq!(p.components().count(), dest.components().count() + 1);
                    assert!(safe_local_name(&candidate).is_ok());
                }
            }
            if let Some(s) = sanitize_local_name(&name) {
                assert!(safe_local_name(&s).is_ok(), "proposition invalide {s:?} pour {name:?}");
            }
            let _ = remote_join("/x", &name);
            let _ = remote_parent(&name);
            let _ = remote_normalize_for_delete(&name);
        }
    }
}
