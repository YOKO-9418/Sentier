//! 7.1.1 (retour de test du 2026-12-13) — Slint 1.18 : un élément qui CONTIENT
//! une disposition (`Rectangle { VerticalLayout { … } }`) n'en reprend que la
//! hauteur MINIMALE ; un texte sur plusieurs lignes y est sous-estimé : les
//! dernières cartes du bilan de sécurité étaient inaccessibles et le détail du
//! dialogue générique (empreintes, avertissements) coupé. Garde-fou statique
//! (lecture des `.slint`) : tout `Rectangle` qui contient une disposition et un
//! texte à retour à la ligne, sans hauteur fixe, annonce comme minimum la hauteur
//! PRÉFÉRÉE de sa disposition (`min-height: x.preferred-height;`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::Path;

fn indent(l: &str) -> usize {
    l.len() - l.trim_start().len()
}

/// Identifiant d'une disposition ouverte sur cette ligne (`x := VerticalLayout {`).
fn layout_id(l: &str) -> Option<&str> {
    let t = l.trim();
    let (id, rest) = t.split_once(" := ")?;
    ["VerticalLayout {", "HorizontalLayout {", "GridLayout {"].contains(&rest).then_some(id)
}

fn is_layout(l: &str) -> bool {
    let t = l.trim();
    layout_id(l).is_some() || ["VerticalLayout {", "HorizontalLayout {", "GridLayout {"].contains(&t)
}

/// Lignes (1-based) des `Rectangle` fautifs, et nombre de `Rectangle` concernés.
fn check(text: &str) -> (Vec<usize>, usize) {
    let lines: Vec<&str> = text.lines().map(|l| l.split("//").next().unwrap_or("")).collect();
    let (mut bad, mut seen) = (Vec::new(), 0);
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        if !(t == "Rectangle {" || t.ends_with(": Rectangle {") || t.ends_with(":= Rectangle {")) {
            continue;
        }
        let ind = indent(l);
        let block: Vec<&str> =
            lines[i + 1..].iter().take_while(|x| x.trim().is_empty() || indent(x) > ind).copied().collect();
        let direct: Vec<&str> = block.iter().copied().filter(|x| indent(x) == ind + 4).collect();
        let has_layout = direct.iter().any(|x| is_layout(x));
        let wraps = block.iter().any(|x| x.contains("wrap: word-wrap"));
        let fixed = direct.iter().any(|x| x.trim().starts_with("height:"));
        if !has_layout || !wraps || fixed {
            continue;
        }
        seen += 1;
        let ids: Vec<&str> = direct.iter().filter_map(|x| layout_id(x)).collect();
        let ok = direct.iter().any(|x| {
            x.trim()
                .strip_prefix("min-height: ")
                .and_then(|r| r.strip_suffix(".preferred-height;"))
                .is_some_and(|id| ids.contains(&id))
        });
        if !ok {
            bad.push(i + 1);
        }
    }
    (bad, seen)
}

#[test]
fn wrapped_cards_announce_their_preferred_height() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut total = 0;
    let mut files = 0;
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|x| x != "slint") {
            continue;
        }
        files += 1;
        let (bad, seen) = check(&std::fs::read_to_string(&p).unwrap());
        assert!(
            bad.is_empty(),
            "{} : Rectangle sans `min-height: x.preferred-height;` aux lignes {bad:?}",
            p.display()
        );
        total += seen;
    }
    assert!(files > 10, "dossier ui lu");
    // Cartes du bilan de sécurité (prefs) et détail du dialogue générique.
    assert!(total >= 2, "garde-fou inopérant : {total} cas trouvés");
}

#[test]
fn guard_rejects_a_card_without_min_height() {
    let bad = "    for f in m: Rectangle {\n        border-width: 1px;\n        HorizontalLayout {\n            Text { text: f.a; wrap: word-wrap; }\n        }\n    }\n";
    assert_eq!(check(bad), (vec![1], 1));
    let wrong_id = "    Rectangle {\n        min-height: other.preferred-height;\n        card := VerticalLayout {\n            Text { wrap: word-wrap; }\n        }\n    }\n";
    assert_eq!(check(wrong_id), (vec![1], 1));
    let good = "    Rectangle {\n        min-height: card.preferred-height;\n        card := VerticalLayout {\n            Text { wrap: word-wrap; }\n        }\n    }\n";
    assert_eq!(check(good), (vec![], 1));
    let fixed = "    Rectangle {\n        height: 40px;\n        VerticalLayout {\n            Text { wrap: word-wrap; }\n        }\n    }\n";
    assert_eq!(check(fixed), (vec![], 0));
}
