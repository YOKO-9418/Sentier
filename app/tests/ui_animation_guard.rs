//! 7.1.1 — exception ENCADRÉE à « aucune animation » (CLAUDE.md) : animation
//! d'OUVERTURE (~150 ms) et de FERMETURE « Miroir » (100 ms), réglable, rien au
//! repos, jamais au verrouillage ni sur un dialogue de sécurité. Garde-fou
//! statique (lecture des `.slint`, sans plateforme Slint) : il échoue si une
//! animation ou un minuteur apparaît ailleurs, si un minuteur peut se répéter,
//! si un dialogue de sécurité s'anime, ou si une copie de fermeture échappe au
//! réglage ou au verrouillage.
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
        if name == "app.slint" {
            // Seul minuteur de la fenêtre : celui des fermetures (voir plus bas).
            assert!(!text.contains("animate "), "app.slint : aucune animation directe");
            assert_eq!(text.matches("Timer {").count(), 1, "app.slint : un seul minuteur");
        } else if !ANIMATED.contains(&name.as_str()) {
            assert!(!animates, "{name} : animation ou minuteur hors exception");
        }
        // Chaque minuteur : UN déclenchement (arrêté dès l'ouverture faite, ou
        // dès les copies de fermeture désarmées).
        for (i, _) in text.match_indices("Timer {") {
            let block = &text[i..text[i..].find('}').map_or(text.len(), |e| i + e)];
            assert!(
                block.contains("running: !root.opened;") || block.contains("running: root.closing-any;"),
                "{name} : minuteur répétitif"
            );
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
    // Fermeture « Miroir » : seulement avec `animate-open` (jamais un dialogue de
    // sécurité), 100 ms.
    let dframe = component(&frame, "DialogFrame");
    assert!(
        dframe.contains("root.closing && root.animate-open"),
        "fermeture : dialogues ordinaires seulement"
    );
    assert!(dframe.contains("duration: 100ms"), "fermeture : 100 ms");
    assert!(component(&frame, "PanelFrame").contains("duration: 100ms"), "panneau : 100 ms");

    // Copies de fermeture (app.slint) : réglage respecté, verrouillage immédiat,
    // dialogues ordinaires et palette seulement, minuteur qui désarme tout.
    let app =
        code(&std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/app.slint")).unwrap());
    let lines: Vec<&str> = app.lines().collect();
    let mut keyed = 0;
    for (i, line) in lines.iter().enumerate().filter(|(_, l)| {
        l.trim_start().starts_with("if ") && l.contains("-ghost") && l.trim_end().ends_with('{')
    }) {
        assert!(line.contains("Theme.animations"), "copie hors réglage : {line}");
        let mut comp = line.rsplit(':').next().unwrap_or("").trim().trim_end_matches('{').trim().to_owned();
        // Instance NUMÉROTÉE par ouverture (`for k in [root.X-opens]`) : la copie
        // qui se ferme garde son instance, une réouverture en crée une neuve ; le
        // crochet qui incrémente le numéro précède l'instance.
        if comp == "Rectangle" {
            // Seule la géométrie (panneaux : `x`, `width`) précède l'instance.
            let next = lines[i + 1..]
                .iter()
                .map(|l| l.trim())
                .find(|l| !l.starts_with("x: ") && !l.starts_with("width: "))
                .unwrap_or("");
            let name =
                next.strip_prefix("for k in [root.").and_then(|r| r.split("-opens]").next()).unwrap_or("");
            assert!(!name.is_empty(), "instance non numérotée : {next}");
            let hook = format!("init => {{ root.{name}-opens += 1; }}");
            let h = lines.iter().position(|l| l.contains(&hook)).unwrap_or_else(|| panic!("crochet {name}"));
            assert!(h + 1 == i, "crochet de {name} juste avant l'instance");
            comp = next.rsplit(':').next().unwrap_or("").trim().trim_end_matches('{').trim().to_owned();
            keyed += 1;
        }
        if !line.contains("panel-ghost") {
            assert!(line.contains("root.unlocked &&"), "copie visible verrouillé : {line}");
            assert!(
                OPT_IN.contains(&comp.as_str()) || comp == "CommandPalette" || comp == "MenuPanel",
                "copie de fermeture sur un dialogue non autorisé : {comp}"
            );
        }
    }
    assert_eq!(keyed, 9, "4 dialogues, palette, 4 panneaux : instances numérotées");
    for c in ["GenericDialog", "KeygenDialog", "BackupDialog", "ImportDialog"] {
        let line = app.lines().find(|l| l.contains(&format!(": {c} {{"))).unwrap_or_else(|| panic!("{c}"));
        assert!(!line.contains("ghost"), "{c} : dialogue de sécurité jamais animé à la fermeture");
    }
    let timer = &app[app.find("closing-timer := Timer {").expect("minuteur des fermetures")..];
    let timer = &timer[..timer.find("\n    }").unwrap_or(timer.len())];
    assert!(timer.contains("interval: 100ms;"), "fermeture : 100 ms");
    for flag in ["form", "perms", "prefs", "shortcuts", "palette", "menu"] {
        assert!(timer.contains(&format!("root.{flag}-ghost = false;")), "{flag} désarmé");
    }
    assert!(timer.contains("root.panel-ghost = 0;"), "panneau désarmé");

    // Verrouillage : écran jamais animé.
    let dialogs = code(
        &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/dialogs.slint")).unwrap(),
    );
    let lock = component(&dialogs, "LockScreen");
    assert!(!lock.contains("animate") && !lock.contains("Timer"), "écran de verrouillage instantané");
}

/// 7.1.4 — ouverture UNIFORME et fiable : toute propriété animée qui dépend de
/// `opened` est LUE à la création (`root.X-start = root.X;` dans `init`) : Slint
/// n'anime que depuis une valeur déjà lue, et un élément créé pendant un clic
/// pouvait voir son minuteur partir avant la première image (ouverture d'un
/// coup). Ouverture (150 ms) : courbe miroir exact de la fermeture. Panneaux :
/// image de préparation sous un cache opaque avant le glissement.
#[test]
fn v714_opening_start_read_and_mirror_curve() {
    let mut driven = 0;
    for name in ANIMATED {
        let text = code(
            &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("ui").join(name)).unwrap(),
        );
        for line in text.lines().map(str::trim).filter(|l| l.starts_with("animate ")) {
            if line.contains("duration: 150ms") {
                assert!(
                    line.contains("easing: cubic-bezier(0, 0, 0.4, 1);"),
                    "{name} : courbe d'ouverture {line}"
                );
            } else {
                assert!(line.contains("duration: 100ms"), "{name} : durée {line}");
                assert!(
                    line.contains("easing: cubic-bezier(0.6, 0, 1, 1);"),
                    "{name} : courbe de fermeture {line}"
                );
            }
            let props = line["animate ".len()..].split('{').next().unwrap_or("");
            for p in props.split(',').map(str::trim) {
                let decl = text
                    .lines()
                    .map(str::trim)
                    .find(|l| l.starts_with("property <") && l.contains(&format!("> {p}: ")))
                    .unwrap_or_else(|| panic!("{name} : {p} sans déclaration"));
                if decl.contains("root.opened") {
                    assert!(
                        init_blocks(&text).contains(&format!("root.{p}-start = root.{p};")),
                        "{name} : départ de {p} non lu dans `init`"
                    );
                    driven += 1;
                }
            }
        }
    }
    // Dialogue (rise, fade), panneau (slide), palette (drop, fade), menu (reveal, fold).
    assert_eq!(driven, 7, "propriétés d'ouverture trouvées");

    let frame =
        code(&std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/frame.slint")).unwrap());
    let panel = component(&frame, "PanelFrame");
    assert!(
        panel.contains("x: root.opened ? root.width * (root.slide + root.slide-out) : 0;"),
        "préparation en place"
    );
    // Cache : un Rectangle VIDE (ni zone tactile ni enfant), plein cadre, opaque,
    // visible seulement avant `opened`, dessiné APRÈS (au-dessus de) la feuille.
    let cover = panel
        .find("    Rectangle {\n        visible: !root.opened;\n        background: Theme.bg;\n    }\n")
        .expect("cache de préparation (Rectangle vide)");
    assert!(cover > panel.find("sheet := Rectangle").expect("feuille"), "cache AU-DESSUS du contenu");
    assert_eq!(panel.matches("visible: !root.opened;").count(), 1, "un seul cache");
}

/// 7.1.4 (audit) : blocs `init` des composants animés (au niveau du composant,
/// après `property <bool> opened;`), où le départ doit être lu.
fn init_blocks(text: &str) -> String {
    let mut out = String::new();
    for (i, _) in text.match_indices("property <bool> opened;") {
        // Limité au composant courant (jamais l'`init` d'un composant suivant).
        let rest = &text[i..];
        let next = ["\ncomponent ", "\nexport component "].iter().filter_map(|k| rest.find(k)).min();
        let rest = &rest[..next.unwrap_or(rest.len())];
        let Some(start) = rest.find("\n    init => {") else { continue };
        let block = &rest[start..];
        let end = block[1..].find("\n    }").map_or(block.len(), |e| e + 1);
        out.push_str(&block[..end]);
    }
    out
}
