//! 7.1.1 (demande de l'utilisateur, 2026-12-12 : « Le pluriel au total (tu
//! vérifieras pour toutes les langues) ») : plus AUCUNE forme « élément(s) »
//! dans les textes visibles. Garde sur les sources : chaque littéral de chaîne
//! Rust (`app/src`, `core/src`) et Slint (`app/ui`), et chaque ligne des
//! traductions (`app/lang`), est examiné ; une lettre suivie de « (s) » est
//! refusée (« Délai (s) », unité de temps, reste admis : espace avant). Les
//! commentaires ne sont pas examinés. Std seule (aucune dépendance).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

/// Contenus des littéraux de chaîne d'une source Rust ou Slint (commentaires,
/// caractères et durées de vie ignorés ; chaînes brutes `r#"…"#` comprises).
fn string_literals(src: &str) -> Vec<(usize, String)> {
    let c: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line = 1;
    let ident = |ch: char| ch.is_alphanumeric() || ch == '_';
    while i < c.len() {
        let ch = c[i];
        let next = c.get(i + 1).copied();
        if ch == '\n' {
            line += 1;
            i += 1;
        } else if ch == '/' && next == Some('/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && next == Some('*') {
            i += 2;
            while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                if c[i] == '\n' {
                    line += 1;
                }
                i += 1;
            }
            i += 2;
        } else if ch == '\'' {
            // Caractère ('x', '\n', '\u{..}') ou durée de vie ('a) : ignorés.
            if next == Some('\\') {
                // Apostrophe, barre oblique, caractère échappé : '\'' compris.
                i += 3;
                while i < c.len() && c[i] != '\'' {
                    i += 1;
                }
                i += 1;
            } else if c.get(i + 2) == Some(&'\'') {
                i += 3;
            } else {
                i += 1;
            }
        } else if ch == 'r' && (i == 0 || !ident(c[i - 1])) && matches!(next, Some('"') | Some('#')) {
            let mut j = i + 1;
            let mut hashes = 0;
            while c.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if c.get(j) != Some(&'"') {
                i += 1;
                continue;
            }
            let start_line = line;
            let mut s = String::new();
            j += 1;
            while j < c.len() {
                if c[j] == '"' && (1..=hashes).all(|k| c.get(j + k) == Some(&'#')) {
                    break;
                }
                if c[j] == '\n' {
                    line += 1;
                }
                s.push(c[j]);
                j += 1;
            }
            out.push((start_line, s));
            i = j + 1 + hashes;
        } else if ch == '"' {
            let start_line = line;
            let mut s = String::new();
            i += 1;
            while i < c.len() && c[i] != '"' {
                if c[i] == '\\' {
                    i += 1;
                }
                if let Some(&x) = c.get(i) {
                    if x == '\n' {
                        line += 1;
                    }
                    s.push(x);
                }
                i += 1;
            }
            out.push((start_line, s));
            i += 1;
        } else {
            i += 1;
        }
    }
    out
}

/// Vrai si le texte contient une lettre immédiatement suivie de « (s) ».
fn has_paren_plural(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    c.windows(4).any(|w| w[0].is_alphabetic() && w[1] == '(' && w[2] == 's' && w[3] == ')')
}

fn files(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            files(&p, ext, out);
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
}

#[test]
fn literal_scanner_works() {
    let src = "// commentaire élément(s)\nlet a = 'x'; fn f<'a>() {}\nlet s = \"un élément(s) \\\" ici\";\n\
               let r = r#\"brut fichier(s)\"#; /* bloc dossier(s) */ let d = \"Délai (s)\"; Some(s)";
    let lits = string_literals(src);
    let texts: Vec<&str> = lits.iter().map(|(_, s)| s.as_str()).collect();
    assert_eq!(texts, ["un élément(s) \" ici", "brut fichier(s)", "Délai (s)"]);
    assert_eq!(lits[0].0, 3);
    assert!(has_paren_plural("1 élément(s)") && has_paren_plural("key(s)"));
    assert!(!has_paren_plural("Délai (s)") && !has_paren_plural("1 élément") && !has_paren_plural("(s)"));
}

#[test]
fn v711_no_paren_plural_in_visible_texts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut bad = Vec::new();
    for (dir, ext) in [("app/src", "rs"), ("core/src", "rs"), ("app/ui", "slint")] {
        let mut list = Vec::new();
        files(&root.join(dir), ext, &mut list);
        assert!(!list.is_empty(), "{dir} : aucun fichier");
        for p in list {
            let src = std::fs::read_to_string(&p).unwrap();
            for (line, s) in string_literals(&src) {
                if has_paren_plural(&s) {
                    bad.push(format!("{}:{line} : {s}", p.display()));
                }
            }
        }
    }
    let mut po = Vec::new();
    files(&root.join("app/lang"), "po", &mut po);
    assert!(!po.is_empty(), "aucune traduction");
    for p in po {
        let src = std::fs::read_to_string(&p).unwrap();
        for (n, l) in src.lines().enumerate() {
            if !l.starts_with('#') && has_paren_plural(l) {
                bad.push(format!("{}:{} : {l}", p.display(), n + 1));
            }
        }
    }
    assert!(bad.is_empty(), "formes « (s) » restantes :\n{}", bad.join("\n"));
}
