//! 7.1.1 — exception ENCADRÉE à « aucune animation » (CLAUDE.md) : animation
//! d'OUVERTURE seulement, réglable, rien au repos, jamais au verrouillage ni sur
//! un dialogue de sécurité. Garde-fou statique (lecture des `.slint`, sans
//! plateforme Slint) : il échoue si une animation ou un minuteur apparaît
//! ailleurs, si un minuteur peut se répéter, ou si un dialogue de sécurité
//! active l'animation.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

/// Seuls fichiers autorisés à animer : cadres des dialogues ordinaires et des
/// panneaux, palette, menus.
const ANIMATED: [&str; 3] = ["frame.slint", "menu.slint", "palette.slint"];

/// Dialogues ordinaires qui activent l'animation (les autres restent
/// instantanés : empreinte d'hôte, phrase de passe, confirmations, « À propos »
/// (`GenericDialog`), sauvegarde, import, génération de clé).
const OPT_IN: [&str; 4] = ["PrefsDialog", "SessionForm", "PermsDialog", "ShortcutsDialog"];

fn ui_files() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "slint"))
        .collect();
    v.sort();
    assert!(v.len() > 10, "dossier ui lu");
    v
}

/// Texte sans les commentaires `//` (fin de ligne).
fn code(text: &str) -> String {
    text.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n")
}

/// Bloc du composant `name` (de sa déclaration à la suivante).
fn component<'a>(text: &'a str, name: &str) -> &'a str {
    let start = text.find(&format!("component {name} ")).unwrap_or_else(|| panic!("{name} absent"));
    let rest = &text[start + 1..];
    let end = rest
        .find("\nexport component ")
        .or_else(|| rest.find("\ncomponent "))
        .map_or(text.len(), |e| start + 1 + e);
    &text[start..end]
}

#[test]
fn v711_animations_bounded() {
    let mut opt_in_seen = Vec::new();
    for path in ui_files() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = code(&std::fs::read_to_string(&path).unwrap());
        let animates = text.contains("animate ") || text.contains("Timer {");
        if !ANIMATED.contains(&name.as_str()) {
            assert!(!animates, "{name} : animation ou minuteur hors exception");
        }
        // Chaque minuteur : UN déclenchement (arrêté dès l'ouverture faite).
        for (i, _) in text.match_indices("Timer {") {
            let block = &text[i..text[i..].find('}').map_or(text.len(), |e| i + e)];
            assert!(block.contains("running: !root.opened;"), "{name} : minuteur répétitif");
        }
        // Chaque composant animé : animations coupées par le réglage.
        for (i, _) in text.match_indices("property <bool> opened;") {
            let after = &text[i..];
            assert!(after.contains("Theme.animations"), "{name} : réglage ignoré");
        }
        for c in OPT_IN {
            if text.contains(&format!("component {c} inherits DialogFrame")) {
                assert!(component(&text, c).contains("animate-open: true;"), "{c}");
                opt_in_seen.push(c);
            }
        }
        // Aucun autre dialogue n'active l'animation (défaut faux).
        let count = text.matches("animate-open: true;").count();
        let allowed =
            OPT_IN.iter().filter(|c| text.contains(&format!("component {c} inherits DialogFrame"))).count();
        assert_eq!(count, allowed, "{name} : animation activée hors des dialogues ordinaires");
    }
    opt_in_seen.sort_unstable();
    let mut want = OPT_IN.to_vec();
    want.sort_unstable();
    assert_eq!(opt_in_seen, want, "les 4 dialogues ordinaires trouvés");

    let frame =
        code(&std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/frame.slint")).unwrap());
    assert!(
        component(&frame, "DialogFrame").contains("in property <bool> animate-open: false;"),
        "défaut sûr : un nouveau dialogue n'est pas animé"
    );
    assert!(
        component(&frame, "DialogFrame").contains("Theme.animations && root.animate-open"),
        "dialogue : réglage ET choix du dialogue"
    );
    // Verrouillage : écran jamais animé.
    let dialogs = code(
        &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/dialogs.slint")).unwrap(),
    );
    let lock = component(&dialogs, "LockScreen");
    assert!(!lock.contains("animate") && !lock.contains("Timer"), "écran de verrouillage instantané");
}
