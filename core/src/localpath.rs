//! V5 : refus des chemins RÉSEAU venant d'un fichier ou d'un import
//! (`ssh_config`, sauvegarde, `actions.json`…).
//!
//! Sous Windows, le simple fait de tester un chemin UNC (`exists`,
//! `metadata`, `read_dir`, ouverture) déclenche une connexion SMB et l'envoi
//! du hachage NTLM de l'utilisateur à l'hôte nommé. Le contrôle porte donc sur
//! la chaîne TELLE QU'ÉCRITE (après expansion des jetons `%x` et de `~`),
//! AVANT toute jonction avec un dossier de base et avant tout accès disque.
//!
//! Règle (fail-closed, `/` et `\` équivalents) : refus d'une chaîne vide,
//! trop longue, contenant un caractère de contrôle, commençant par un espace,
//! commençant par DEUX séparateurs quelconques (`\\hôte`, `//hôte`, `\/`,
//! `/\`, donc aussi `\\?\UNC\…`, `\\?\C:\…`, `\\.\…`) ou par le préfixe de
//! l'espace de noms NT (`\??\`). Acceptés : chemins relatifs, `~/…`, `C:\…`,
//! `C:/…`, `D:rel`, un seul séparateur en tête (racine du lecteur courant).
//!
//! Piège : `Path::join` avec un chemin enraciné REMPLACE la base
//! (`C:\ssh` joint à `\\evil\x` donne `\\evil\x`) ; [`resolve_under`] et
//! [`join_relative`] contrôlent la chaîne brute avant la jonction et le
//! résultat après.

use std::fmt;
use std::path::{Component, Path, PathBuf};

use crate::limits::MAX_PATH_BYTES;

/// Raison d'un refus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathRefused {
    /// Chaîne vide.
    Empty,
    /// Plus de `MAX_PATH_BYTES` octets.
    TooLong,
    /// Caractère de contrôle (NUL compris) ou espace en tête.
    Control,
    /// Deux séparateurs en tête : partage réseau ou espace de noms `\\?\`, `\\.\`.
    Network,
    /// Préfixe de l'espace de noms NT (`\??\`).
    NtNamespace,
    /// La jonction aurait remplacé ou quitté le dossier de base.
    OutsideBase,
}

impl PathRefused {
    /// Message court dans la langue courante (sans le chemin).
    pub fn reason(self) -> &'static str {
        use crate::display::tr;
        match self {
            Self::Empty => tr("chemin vide", "empty path"),
            Self::TooLong => tr("chemin trop long", "path too long"),
            Self::Control => {
                tr("caractère de contrôle ou espace en tête", "control character or leading space")
            }
            Self::Network | Self::NtNamespace => tr("chemin réseau refusé", "network path refused"),
            Self::OutsideBase => tr("chemin hors du dossier de base", "path outside the base folder"),
        }
    }
}

impl fmt::Display for PathRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason())
    }
}

fn is_sep(c: char) -> bool {
    c == '/' || c == '\\'
}

/// Contrôle d'un chemin brut (fonction pure : AUCUN accès disque).
pub fn check_local(raw: &str) -> Result<(), PathRefused> {
    if raw.is_empty() {
        return Err(PathRefused::Empty);
    }
    if raw.len() > MAX_PATH_BYTES {
        return Err(PathRefused::TooLong);
    }
    check_form(raw)
}

/// Forme du chemin (contrôles, espace en tête, réseau, NT), sans borne de
/// longueur : sert aussi au résultat d'une jonction (base + chemin borné).
fn check_form(raw: &str) -> Result<(), PathRefused> {
    let mut chars = raw.chars();
    let (c0, c1, c2, c3) = (chars.next(), chars.next(), chars.next(), chars.next());
    if c0.is_some_and(char::is_whitespace) || raw.chars().any(char::is_control) {
        return Err(PathRefused::Control);
    }
    if c0.is_some_and(is_sep) && c1.is_some_and(is_sep) {
        return Err(PathRefused::Network);
    }
    if c0.is_some_and(is_sep) && c1 == Some('?') && c2 == Some('?') && c3.is_some_and(is_sep) {
        return Err(PathRefused::NtNamespace);
    }
    Ok(())
}

/// Adaptateur pour un `Path` (conversion avec perte acceptable : les
/// préfixes examinés sont ASCII).
pub fn check_local_path(p: &Path) -> Result<(), PathRefused> {
    check_local(&p.to_string_lossy())
}

/// Résultat d'une jonction (ou base seule) : forme contrôlée, longueur non
/// bornée ici (la partie venant du fichier l'a déjà été ; la base vient du
/// système ou de la ligne de commande).
fn check_joined(p: &Path) -> Result<(), PathRefused> {
    let s = p.to_string_lossy();
    if s.is_empty() {
        return Err(PathRefused::Empty);
    }
    check_form(&s)
}

/// Vrai si le chemin n'a ni préfixe (`C:`, `\\?\…`) ni racine.
fn is_pure_relative(p: &Path) -> bool {
    !matches!(p.components().next(), Some(Component::Prefix(_) | Component::RootDir))
}

/// Chemin `rest` relatif SOUS `base` (expansion de `~/…`) : `rest` doit être
/// purement relatif (ni racine ni lecteur), et le résultat commencer
/// LEXICALEMENT par `base` (la jonction ne la remplace jamais ; `..` reste
/// permis et ne sort que vers un chemin LOCAL du même lecteur) et être local.
/// `rest` vide → `base`.
pub fn join_relative(base: &Path, rest: &str) -> Result<PathBuf, PathRefused> {
    if rest.is_empty() {
        check_joined(base)?;
        return Ok(base.to_path_buf());
    }
    check_local(rest)?;
    let p = Path::new(rest);
    if !is_pure_relative(p) {
        return Err(PathRefused::OutsideBase);
    }
    let joined = base.join(p);
    if !joined.starts_with(base) {
        return Err(PathRefused::OutsideBase);
    }
    check_joined(&joined)?;
    Ok(joined)
}

/// Chemin écrit dans un fichier, résolu par rapport à `base` comme avant la
/// V5 (relatif → sous `base` ; absolu → tel quel ; `\x` → lecteur de `base` ;
/// `D:x` → tel quel), mais contrôlé AVANT la jonction (chaîne brute) et
/// APRÈS (résultat, qui peut venir d'une base réseau). Un chemin purement
/// relatif est joint à `base` sans pouvoir la remplacer (voir `join_relative`).
pub fn resolve_under(base: &Path, raw: &str) -> Result<PathBuf, PathRefused> {
    check_local(raw)?;
    let p = Path::new(raw);
    if is_pure_relative(p) {
        return join_relative(base, raw);
    }
    let joined = if p.is_absolute() { p.to_path_buf() } else { base.join(p) };
    check_joined(&joined)?;
    Ok(joined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Rng;

    const REFUSED: &[&str] = &[
        r"\\evil\share\k",
        "//evil/share/k",
        r"\/evil/k",
        r"/\evil\k",
        r"\\?\UNC\evil\share\k",
        r"\\?\C:\k",
        r"\\.\pipe\x",
        r"\??\UNC\evil\k",
        r"/??/UNC/evil/k",
        r"\??/C:\k",
        r" \\evil\k",
        "\t\\\\evil\\k",
        "\u{a0}\\\\evil\\k",
        "k\0",
        "C:\\k\u{1}",
        "\r\n",
        r"\\",
        "//",
    ];

    const ACCEPTED: &[&str] = &[
        r"C:\Users\u\.ssh\id_ed25519",
        "C:/Users/u/k",
        "~/.ssh/id",
        r".ssh\id",
        "k",
        "D:k",
        r"\Users\u\k",
        "/Users/u/k",
        r"C:\\evil\x",
        r"a\\b",
        "?",
        r"\?\x",
        "Clé Zoé ü",
    ];

    #[test]
    fn v5_network_forms_refused() {
        for raw in REFUSED {
            assert!(check_local(raw).is_err(), "devrait être refusé : {raw:?}");
            assert!(check_local_path(Path::new(raw)).is_err(), "{raw:?}");
        }
        assert_eq!(check_local(r"\\evil\x"), Err(PathRefused::Network));
        assert_eq!(check_local(r"\\?\UNC\e\s"), Err(PathRefused::Network));
        assert_eq!(check_local(r"\\.\pipe\openssh-ssh-agent"), Err(PathRefused::Network));
        assert_eq!(check_local(r"\??\UNC\e\s"), Err(PathRefused::NtNamespace));
        assert_eq!(check_local(r" \\e\s"), Err(PathRefused::Control));
        assert_eq!(check_local("\t\\\\e"), Err(PathRefused::Control));
        assert_eq!(check_local("a\0b"), Err(PathRefused::Control));
        assert_eq!(PathRefused::Network.to_string(), "chemin réseau refusé");
    }

    #[test]
    fn v5_local_forms_accepted() {
        for raw in ACCEPTED {
            assert_eq!(check_local(raw), Ok(()), "devrait être accepté : {raw:?}");
        }
    }

    #[test]
    fn v5_empty_and_huge_refused() {
        assert_eq!(check_local(""), Err(PathRefused::Empty));
        let huge = "a".repeat(MAX_PATH_BYTES + 1);
        assert_eq!(check_local(&huge), Err(PathRefused::TooLong));
        assert_eq!(check_local(&"a".repeat(MAX_PATH_BYTES)), Ok(()));
        // Énorme ET réseau : refusé (quelle que soit la raison).
        assert!(check_local(&format!(r"\\{}", "e".repeat(10_000))).is_err());
    }

    /// Piège de `Path::join` : un chemin enraciné remplace la base.
    #[test]
    #[allow(clippy::join_absolute_paths)] // démonstration volontaire du piège
    #[cfg(windows)] // 7.1.2 : test Windows (chemins C:\ et UNC)
    fn v5_join_never_replaces_base() {
        let base = Path::new(r"C:\ssh");
        // Le piège existe bien dans la bibliothèque standard…
        assert_eq!(base.join(r"\\evil\x"), PathBuf::from(r"\\evil\x"));
        // … et il est fermé ici.
        assert_eq!(resolve_under(base, r"\\evil\x"), Err(PathRefused::Network));
        assert_eq!(join_relative(base, r"\\evil\x"), Err(PathRefused::Network));
        assert_eq!(join_relative(base, r"\x"), Err(PathRefused::OutsideBase));
        assert_eq!(join_relative(base, "D:x"), Err(PathRefused::OutsideBase));
        assert_eq!(join_relative(base, r"C:\x"), Err(PathRefused::OutsideBase));
        assert_eq!(join_relative(base, r"cfg\x"), Ok(PathBuf::from(r"C:\ssh\cfg\x")));
        assert_eq!(join_relative(base, ""), Ok(base.to_path_buf()));
        // Comportement d'avant la V5 conservé pour les formes locales.
        assert_eq!(resolve_under(base, "k"), Ok(PathBuf::from(r"C:\ssh\k")));
        assert_eq!(resolve_under(base, r"D:\k"), Ok(PathBuf::from(r"D:\k")));
        assert_eq!(resolve_under(base, r"\k"), Ok(PathBuf::from(r"C:\k")));
        assert_eq!(resolve_under(base, "D:k"), Ok(PathBuf::from("D:k")));
        // Base réseau (profil itinérant) : refusée même pour un chemin relatif.
        let unc = Path::new(r"\\srv\home\u");
        assert_eq!(resolve_under(unc, "k"), Err(PathRefused::Network));
        assert_eq!(join_relative(unc, ""), Err(PathRefused::Network));
        assert_eq!(join_relative(unc, ".ssh/id"), Err(PathRefused::Network));
        assert_eq!(resolve_under(unc, r"\k"), Err(PathRefused::Network));
    }

    #[test]
    fn v5_random_never_panics() {
        let mut rng = Rng::new(0x5e47_1e12);
        let alphabet: Vec<char> = r"\/?.:~ CUNa%".chars().chain(['\0', '\t', 'é', '\u{202e}']).collect();
        let base = Path::new(r"C:\base");
        let n = u64::try_from(alphabet.len()).unwrap();
        for _ in 0..20_000 {
            let len = rng.below(12);
            let s: String = (0..len).map(|_| alphabet[usize::try_from(rng.below(n)).unwrap()]).collect();
            let ok = check_local(&s).is_ok();
            // Toute chaîne acceptée ne commence jamais par deux séparateurs.
            if ok {
                let mut c = s.chars();
                assert!(!(c.next().is_some_and(is_sep) && c.next().is_some_and(is_sep)), "{s:?}");
            }
            if let Ok(p) = resolve_under(base, &s) {
                assert!(check_local_path(&p).is_ok(), "{s:?} → {p:?}");
            }
            if let Ok(p) = join_relative(base, &s) {
                assert!(p.starts_with(base), "{s:?} → {p:?}");
            }
        }
    }
}
