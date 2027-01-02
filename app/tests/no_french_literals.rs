//! V5.2 D — garde-fou : aucun texte visible en dur. Échoue sur un littéral de
//! chaîne contenant une lettre accentuée française (ou « ») dans `app/src` ou `engine/src`
//! hors des tables de traduction (`app/src/i18n/`), ou dans `app/ui` hors de
//! `@tr(…)`. Commentaires et modules de test exclus ; liste blanche justifiée.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

/// Lettres trahissant un texte français.
const FRENCH: &[char] =
    &['é', 'è', 'ê', 'ë', 'à', 'â', 'ç', 'ù', 'û', 'ô', 'î', 'ï', 'œ', 'É', 'È', 'Ê', 'À', 'Ç', '«', '»'];

/// Littéraux autorisés hors des tables, avec leur raison.
const ALLOWED: &[(&str, &str)] = &[
    // Nom de la langue dans sa propre langue (liste « Langue » des Réglages).
    ("Français", "endonyme, identique dans les deux langues"),
    // Formats STOCKÉS (jamais traduits) : résultats écrits au journal.
    ("échec", "journal.log : résultat stocké"),
    ("refusée", "journal.log : résultat stocké"),
    ("acceptée", "journal.log : résultat stocké"),
    ("exportée", "journal.log : résultat stocké"),
    ("importée", "journal.log : résultat stocké"),
    ("ouverture en mode verrouillé", "journal.log : résultat stocké (appel multiligne)"),
    ("automatique (inactivité)", "journal.log : raison de verrouillage stockée"),
];

/// Lignes de code qui écrivent un format stocké (journal) : jamais traduites.
const STORED_CALLS: &[&str] = &[".journal(", "journal.log("];

fn files(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            files(&p, ext, out);
        } else if p.extension().and_then(|x| x.to_str()) == Some(ext) {
            out.push(p);
        }
    }
}

/// Littéraux `"…"` d'un texte (hors commentaires `//`), échappements et
/// chaînes sur plusieurs lignes compris : (numéro de la ligne d'ouverture, texte).
fn literals(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut cur: Option<(usize, String)> = None;
    let mut chars = text.chars().peekable();
    let mut prev = ' ';
    let mut line = 1;
    let mut in_comment = false;
    while let Some(c) = chars.next() {
        if c == '\n' {
            line += 1;
            in_comment = false;
        }
        if in_comment {
            prev = c;
            continue;
        }
        match &mut cur {
            None => {
                if c == '/' && chars.peek() == Some(&'/') {
                    in_comment = true;
                } else if c == '"' && prev != '\'' {
                    // `'"'` (caractère) n'ouvre pas de chaîne.
                    cur = Some((line, String::new()));
                }
            }
            Some((_, s)) => {
                if c == '\\' {
                    if let Some(n) = chars.next() {
                        if n == '\n' {
                            line += 1;
                        }
                        s.push(n);
                    }
                } else if c == '"' {
                    if let Some(done) = cur.take() {
                        out.push(done);
                    }
                } else {
                    s.push(c);
                }
            }
        }
        prev = c;
    }
    out
}

/// Partie d'une ligne `.slint` hors des `@tr("…")` (contexte et pluriel compris).
fn strip_tr(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(i) = rest.find("@tr(") {
        out.push_str(&rest[..i]);
        // Saute jusqu'à la parenthèse fermante hors chaîne.
        let mut in_str = false;
        let mut esc = false;
        let mut end = rest.len();
        for (k, c) in rest[i + 4..].char_indices() {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = !in_str;
            } else if c == ')' && !in_str {
                end = i + 4 + k + 1;
                break;
            }
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

#[test]
fn v52_no_french_literal_outside_tables() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut errors = Vec::new();
    let mut rs = Vec::new();
    files(&root.join("src"), "rs", &mut rs);
    // 7.1.5 : `engine` (modules sortis de l'application) : même règle.
    let engine = root.join("../engine");
    let before = rs.len();
    files(&engine.join("src"), "rs", &mut rs);
    assert!(rs.len() > before, "sources d'engine lues");
    for p in rs {
        let rel = match p.strip_prefix(&engine) {
            Ok(r) => format!("engine/{}", r.to_string_lossy()),
            Err(_) => p.strip_prefix(root).unwrap().to_string_lossy().into_owned(),
        };
        let rel = rel.replace('\\', "/");
        // Tables de traduction ; code généré ; fichier de tests seulement.
        if rel.starts_with("src/i18n/") || rel == "src/ui.rs" || rel == "src/stored_formats.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        // Convention du dépôt : les tests sont en fin de fichier.
        let code = match text.find("\n#[cfg(test)]") {
            Some(i) => &text[..i],
            None => text.as_str(),
        };
        let lines: Vec<&str> = code.lines().collect();
        for (n, lit) in literals(code) {
            let line = lines.get(n - 1).copied().unwrap_or("");
            if STORED_CALLS.iter().any(|c| line.contains(c)) {
                continue;
            }
            if lit.contains(FRENCH) && !ALLOWED.iter().any(|(a, _)| *a == lit) {
                errors.push(format!("{rel}:{n} : {lit:?}"));
            }
        }
    }
    let mut slint = Vec::new();
    files(&root.join("ui"), "slint", &mut slint);
    for p in slint {
        let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(&p).unwrap();
        let stripped: String = text.lines().map(strip_tr).collect::<Vec<_>>().join("\n");
        for (n, lit) in literals(&stripped) {
            if lit.contains(FRENCH) && !ALLOWED.iter().any(|(a, _)| *a == lit) {
                errors.push(format!("{rel}:{n} : {lit:?}"));
            }
        }
    }
    assert!(
        errors.is_empty(),
        "{} littéral(aux) français hors des tables :\n{}",
        errors.len(),
        errors.join("\n")
    );
}

#[test]
fn v52_literal_scanner() {
    assert_eq!(literals(r#"let a = "é" ; // "commentaire""#), vec![(1, "é".to_owned())]);
    assert_eq!(literals(r#"f("a\"b", 'x', '"')"#), vec![(1, "a\"b".to_owned())]);
    assert_eq!(literals("x\nf(\"ab\\\n  cé\")"), vec![(2, "ab\n  cé".to_owned())]);
    assert_eq!(strip_tr(r#"text: @tr("Réglages (\"x\")") + "é";"#), r#"text:  + "é";"#);
}
