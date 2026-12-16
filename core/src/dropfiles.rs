//! Glisser-déposer ENTRANT depuis l'Explorateur Windows (V3 G) : fichiers et
//! dossiers déposés sur la vue Fichiers = envoi vers le dossier distant courant.
//!
//! - Les évènements d'un même dépôt (un par chemin) sont regroupés : seul le
//!   PREMIER arme un minuteur monocoup (jamais de minuteur répétitif).
//! - Au plus `MAX_DROP_ITEMS` éléments ; au-delà, le dépôt entier est refusé.
//! - Chaque chemin est validé : existe, fichier ou dossier ordinaire, ni lien
//!   ni point d'analyse (jonction, fichier « à la demande »…), nom valide côté
//!   distant ; les refus sont comptés et signalés.
//! - Rien n'est mis en file sans confirmation (décision de l'interface).
//! - Aucun glisser-déposer SORTANT (il exigerait des fichiers temporaires en clair).

use std::path::{Path, PathBuf};

use crate::display::tr;
use crate::limits::MAX_DROP_ITEMS;
use crate::sanitize::is_format_char;
use crate::sftp::names::{display_name, valid_remote_name};

/// Regroupement des évènements `DroppedFile` d'un même dépôt.
#[derive(Debug, Default)]
pub struct DropCollector {
    paths: Vec<PathBuf>,
    overflow: bool,
    armed: bool,
}

impl DropCollector {
    /// Ajoute un chemin déposé. Vrai si le minuteur monocoup doit être armé
    /// (premier évènement du lot) ; au-delà de `MAX_DROP_ITEMS`, le chemin
    /// n'est pas conservé (mémoire bornée) et le lot est marqué « trop grand ».
    pub fn push(&mut self, p: PathBuf) -> bool {
        let arm = !self.armed;
        self.armed = true;
        if self.paths.len() < MAX_DROP_ITEMS {
            self.paths.push(p);
        } else {
            self.overflow = true;
        }
        arm
    }

    /// Fin du lot (minuteur échu) : chemins reçus et dépassement éventuel.
    pub fn take(&mut self) -> (Vec<PathBuf>, bool) {
        self.armed = false;
        (std::mem::take(&mut self.paths), std::mem::replace(&mut self.overflow, false))
    }

    pub fn armed(&self) -> bool {
        self.armed
    }
}

/// Le dépôt est-il accepté ? `Err(raison)` sinon (application verrouillée :
/// raison vide, le dépôt est ignoré sans message).
pub fn gate(unlocked: bool, files_view_connected: bool, modal_open: bool) -> Result<(), &'static str> {
    if !unlocked {
        return Err("");
    }
    if modal_open {
        return Err(tr(
            "Dépôt ignoré : fermez d'abord la fenêtre ouverte.",
            "Drop ignored: close the open window first.",
        ));
    }
    if !files_view_connected {
        return Err(tr(
            "Dépôt ignoré : ouvrez une vue Fichiers connectée pour envoyer des fichiers.",
            "Drop ignored: open a connected Files view to upload files.",
        ));
    }
    Ok(())
}

/// Résultat de la validation d'un dépôt.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DropPlan {
    pub accepted: Vec<PathBuf>,
    /// Refus (nom affiché, raison) : les 20 premiers.
    pub refused: Vec<(String, String)>,
    pub refused_count: usize,
}

/// `FILE_ATTRIBUTE_REPARSE_POINT` (Win32).
#[cfg(windows)]
const REPARSE_POINT: u32 = 0x400;

fn check_one(p: &Path) -> Result<(), String> {
    let Some(name) = p.file_name() else {
        return Err(tr("racine de lecteur ou chemin sans nom", "drive root or path without a name").into());
    };
    let Some(name) = name.to_str() else {
        return Err(tr("nom non représentable", "name cannot be represented").into());
    };
    valid_remote_name(name).map_err(|e| e.to_string())?;
    if name.chars().any(is_format_char) {
        return Err(tr(
            "caractère invisible de mise en forme (bidi…)",
            "invisible formatting character (bidi…)",
        )
        .into());
    }
    let md = std::fs::symlink_metadata(p).map_err(|_| tr("introuvable", "not found").to_owned())?;
    if md.file_type().is_symlink() {
        return Err(tr("lien symbolique ou jonction", "symbolic link or junction").into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if md.file_attributes() & REPARSE_POINT != 0 {
            return Err(tr(
                "point d'analyse (lien, jonction, fichier à la demande…)",
                "reparse point (link, junction, on-demand file…)",
            )
            .into());
        }
    }
    if !md.is_file() && !md.is_dir() {
        return Err(tr("ni fichier ni dossier", "neither a file nor a folder").into());
    }
    Ok(())
}

/// Valide chaque chemin déposé (bloquant : accès disque, hors thread UI).
pub fn validate(paths: &[PathBuf]) -> DropPlan {
    let mut plan = DropPlan::default();
    for p in paths {
        match check_one(p) {
            Ok(()) => plan.accepted.push(p.clone()),
            Err(why) => {
                plan.refused_count = plan.refused_count.saturating_add(1);
                if plan.refused.len() < 20 {
                    plan.refused.push((display_name(&p.to_string_lossy()), why));
                }
            }
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use crate::testutil::TempDir;

    #[test]
    fn collector_groups_events_and_arms_once() {
        let mut c = DropCollector::default();
        assert!(c.push(PathBuf::from("a")), "premier évènement : arme le minuteur");
        assert!(!c.push(PathBuf::from("b")));
        assert!(!c.push(PathBuf::from("c")));
        assert!(c.armed());
        let (p, over) = c.take();
        assert_eq!(p.len(), 3);
        assert!(!over && !c.armed());
        // Nouveau dépôt : un nouvel armement.
        assert!(c.push(PathBuf::from("d")));
        // 0 élément : rien.
        let mut e = DropCollector::default();
        assert_eq!(e.take(), (Vec::new(), false));
    }

    #[test]
    fn collector_limits_10000_and_10001() {
        let mut c = DropCollector::default();
        let mut arms = 0;
        for i in 0..MAX_DROP_ITEMS {
            arms += usize::from(c.push(PathBuf::from(format!("f{i}"))));
        }
        assert_eq!(arms, 1, "un seul minuteur armé pour tout le lot");
        let (p, over) = c.take();
        assert_eq!((p.len(), over), (MAX_DROP_ITEMS, false));
        for i in 0..=MAX_DROP_ITEMS {
            c.push(PathBuf::from(format!("f{i}")));
        }
        let (p, over) = c.take();
        assert_eq!(p.len(), MAX_DROP_ITEMS, "mémoire bornée");
        assert!(over, "10 001 éléments : dépôt refusé");
    }

    #[test]
    fn gate_rules() {
        assert_eq!(gate(false, true, false), Err(""), "verrouillé : ignoré sans message");
        assert!(gate(true, false, false).unwrap_err().contains("vue Fichiers"));
        assert!(gate(true, true, true).unwrap_err().contains("fenêtre"));
        assert!(gate(true, true, false).is_ok());
    }

    #[test]
    #[cfg(windows)] // 7.1.2 : test Windows (jonction mklink /J, racine C:\)
    fn validation_refuses_reparse_hostile_and_missing() {
        let d = TempDir::new("dropfiles");
        let file = d.path().join("rapport.txt");
        std::fs::write(&file, "x").unwrap();
        let dir = d.path().join("dossier");
        std::fs::create_dir_all(&dir).unwrap();
        let bidi = d.path().join("\u{202E}gpj.exe");
        std::fs::write(&bidi, "x").unwrap();
        let junction = d.path().join("jonction");
        let st = std::process::Command::new(r"C:\Windows\System32\cmd.exe")
            .args(["/c", "mklink", "/J"])
            .arg(&junction)
            .arg(&dir)
            .output()
            .unwrap();
        assert!(st.status.success(), "mklink /J");
        let missing = d.path().join("absent.txt");
        let root = PathBuf::from("C:\\");
        let plan = validate(&[file.clone(), dir.clone(), bidi, junction, missing, root]);
        assert_eq!(plan.accepted, vec![file, dir]);
        assert_eq!(plan.refused_count, 4);
        let why: Vec<&str> = plan.refused.iter().map(|(_, w)| w.as_str()).collect();
        assert!(why.iter().any(|w| w.contains("mise en forme")), "{why:?}");
        assert!(why.iter().any(|w| w.contains("jonction")), "{why:?}");
        assert!(why.iter().any(|w| w.contains("introuvable")), "{why:?}");
        assert!(why.iter().any(|w| w.contains("racine")), "{why:?}");
        // 0 élément.
        assert_eq!(validate(&[]), DropPlan::default());
    }
}
