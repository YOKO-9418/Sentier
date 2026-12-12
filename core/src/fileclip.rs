//! 7.1.1 : presse-papiers INTERNE de la vue Fichiers (Copier, Couper, Coller)
//! et glisser sur un dossier du même panneau : règles PURES (aucun accès disque
//! ni réseau). Le presse-papiers de Windows n'est jamais utilisé : seuls des
//! noms d'entrées déjà listées (donc déjà bornés) sont retenus, au plus
//! `MAX_CLIP_ITEMS`.

use crate::limits::MAX_CLIP_ITEMS;

/// Ce que fait « Coller ».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paste {
    /// Autre panneau : transfert (envoi ou téléchargement) ; déplacement si coupé.
    Transfer { mv: bool },
    /// Même panneau, coupé, autre dossier : renommage SANS écrasement.
    MoveHere,
    /// Même panneau, même dossier : rien à faire.
    SameFolder,
    /// Même panneau, copié : refusé (copie locale → locale ou distante →
    /// distante non prise en charge : coller dans l'autre panneau).
    CopySameSide,
}

/// Décide l'effet de « Coller » : `src_side`/`dst_side` (0 local, 1 distant),
/// `cut` (Couper), dossiers source et destination (même panneau : comparés
/// après normalisation lexicale).
pub fn plan(src_side: usize, dst_side: usize, cut: bool, src_dir: &str, dst_dir: &str) -> Paste {
    if src_side != dst_side {
        return Paste::Transfer { mv: cut };
    }
    if !cut {
        return Paste::CopySameSide;
    }
    let remote = src_side != 0;
    if components(src_dir, remote) == components(dst_dir, remote) {
        Paste::SameFolder
    } else {
        Paste::MoveHere
    }
}

/// Nombre d'éléments admis dans le presse-papiers (au-delà : refusé, rien retenu).
pub fn check_count(n: usize) -> Result<(), usize> {
    if n == 0 || n > MAX_CLIP_ITEMS {
        Err(MAX_CLIP_ITEMS)
    } else {
        Ok(())
    }
}

/// Composants normalisés d'un chemin (lexicalement : `.` retiré, `..` remonte,
/// séparateurs multiples ignorés). Local (Windows) : `\` et `/` séparent, casse
/// ignorée ; distant (POSIX) : `/` seul, casse respectée. Le premier composant
/// marque l'absolu (`/`) ou le lecteur (`c:`).
fn components(path: &str, remote: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let is_sep = |c: char| c == '/' || (!remote && c == '\\');
    let root = if remote && path.starts_with('/') { Some("/".to_owned()) } else { None };
    let base = usize::from(root.is_some());
    if let Some(r) = root {
        out.push(r);
    }
    for part in path.split(is_sep) {
        match part {
            "" | "." => {}
            ".." => {
                if out.len() > base {
                    out.pop();
                }
            }
            p => out.push(if remote { p.to_owned() } else { p.to_lowercase() }),
        }
    }
    out
}

/// Vrai si `dest_dir` est `src` lui-même ou l'un de ses descendants : déplacer
/// `src` dans `dest_dir` est alors refusé (un dossier dans lui-même).
pub fn is_same_or_inside(src: &str, dest_dir: &str, remote: bool) -> bool {
    let s = components(src, remote);
    let d = components(dest_dir, remote);
    // Racine (ou chemin vide) : tout est dedans, refus par prudence.
    let root = usize::from(remote && src.starts_with('/'));
    s.len() <= root || d.starts_with(&s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v711_paste_plan() {
        assert_eq!(plan(0, 1, false, "C:\\a", "/b"), Paste::Transfer { mv: false });
        assert_eq!(plan(1, 0, true, "/b", "C:\\a"), Paste::Transfer { mv: true });
        assert_eq!(plan(0, 0, false, "C:\\a", "C:\\b"), Paste::CopySameSide);
        assert_eq!(plan(1, 1, false, "/a", "/a"), Paste::CopySameSide);
        assert_eq!(plan(1, 1, true, "/a/b", "/a"), Paste::MoveHere);
        assert_eq!(plan(0, 0, true, "C:\\a", "c:/A/"), Paste::SameFolder);
        assert_eq!(plan(1, 1, true, "/a/./b/", "/a/b"), Paste::SameFolder);
        // Distant : la casse compte.
        assert_eq!(plan(1, 1, true, "/A", "/a"), Paste::MoveHere);
    }

    /// Négatif : un dossier n'est jamais déplacé dans lui-même ni dans un
    /// descendant, quelle que soit l'écriture du chemin.
    #[test]
    fn v711_never_move_folder_into_itself() {
        assert!(is_same_or_inside("/home/u/d", "/home/u/d", true));
        assert!(is_same_or_inside("/home/u/d", "/home/u/d/sous/x", true));
        assert!(is_same_or_inside("/home/u/d", "/home/u/autre/../d/sous", true));
        assert!(is_same_or_inside("/home/u/d/", "//home//u/d/./sous", true));
        assert!(is_same_or_inside("C:\\U\\d", "c:/u/D/sous", false));
        assert!(is_same_or_inside("C:\\U\\d", "C:\\U\\x\\..\\d", false));
        // Racine ou chemin vide : refus.
        assert!(is_same_or_inside("/", "/tmp", true));
        assert!(is_same_or_inside("", "/tmp", true));
        assert!(is_same_or_inside("", "C:\\", false));
        // Distant relatif (rare) : jugé comme les autres.
        assert!(!is_same_or_inside("d", "e", true));
        assert!(is_same_or_inside("d", "d/x", true));
        // Admis : frère, parent, préfixe de nom sans séparateur.
        assert!(!is_same_or_inside("/home/u/d", "/home/u", true));
        assert!(!is_same_or_inside("/home/u/d", "/home/u/d2", true));
        assert!(!is_same_or_inside("/home/u/d", "/home/u/e/d", true));
        assert!(!is_same_or_inside("C:\\U\\d", "C:\\U\\dd", false));
        assert!(!is_same_or_inside("C:\\U\\d", "D:\\U\\d", false));
        // `..` ne remonte jamais au-dessus de la racine distante.
        assert!(is_same_or_inside("/d", "/../../d/x", true));
    }

    /// Négatif : presse-papiers vide ou au-delà de la borne refusé.
    #[test]
    fn v711_clip_count_bounded() {
        assert_eq!(check_count(0), Err(MAX_CLIP_ITEMS));
        assert_eq!(check_count(MAX_CLIP_ITEMS + 1), Err(MAX_CLIP_ITEMS));
        assert_eq!(check_count(1), Ok(()));
        assert_eq!(check_count(MAX_CLIP_ITEMS), Ok(()));
    }
}
