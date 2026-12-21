//! V5.2 C — complétude de la traduction anglaise des textes Slint
//! (`app/lang/en_US/LC_MESSAGES/sshclient.po`), sans crate : lecteur `.po`
//! minimal (chaînes multilignes, échappements) et repérage minimal des
//! `@tr(` des fichiers `.slint`.
//!
//! Vérifie : tout `msgid` du code est traduit ; aucun `msgstr` vide ; aucune
//! entrée « fuzzy » ; mêmes marqueurs de substitution, dans le même ordre ;
//! `msgstr` ≠ `msgid` sauf liste blanche ; aucun `msgid` périmé dans le `.po`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::path::Path;

/// Identique dans les deux langues (noms propres, termes techniques, formats).
const SAME: &[&str] = &[
    "Sentier",
    "Actions",
    "Type",
    "Session (alias)",
    "Terminal",
    "Tunnels",
    "Sessions",
    "HostName",
    "Port",
    "Production",
    "linux, web",
    "Local",
    "Interface (GUI)",
    "Console (CLI)",
    // 7.1.4 : cible des boutons de la liste (« Terminal → droite »).
    "Terminal → {}",
];

/// Une entrée du `.po` : (contexte, msgid, pluriel) → (msgstr…, fuzzy).
#[derive(Debug, Default)]
struct Entry {
    msgstr: Vec<String>,
    fuzzy: bool,
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

/// Chaîne entre guillemets d'une ligne `mot-clé "…"` ou d'une ligne de suite `"…"`.
fn quoted(line: &str) -> Option<String> {
    let start = line.find('"')?;
    let end = line.rfind('"')?;
    (end > start).then(|| unescape(&line[start + 1..end]))
}

/// Lecteur `.po` minimal : `msgctxt`, `msgid`, `msgid_plural`, `msgstr`,
/// `msgstr[n]`, lignes de suite, commentaire de drapeaux `#, fuzzy`.
fn read_po(text: &str) -> BTreeMap<(String, String, String), Entry> {
    let mut out = BTreeMap::new();
    let (mut ctx, mut id, mut plural) = (String::new(), None::<String>, String::new());
    let mut strs: Vec<String> = Vec::new();
    let mut fuzzy = false;
    let mut cur: Option<&str> = None;
    let mut flush = |ctx: &mut String,
                     id: &mut Option<String>,
                     plural: &mut String,
                     strs: &mut Vec<String>,
                     fuzzy: &mut bool| {
        if let Some(i) = id.take() {
            if !i.is_empty() {
                let e = Entry { msgstr: std::mem::take(strs), fuzzy: *fuzzy };
                assert!(out.insert((ctx.clone(), i.clone(), plural.clone()), e).is_none(), "doublon : {i}");
            }
        }
        ctx.clear();
        plural.clear();
        strs.clear();
        *fuzzy = false;
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(flags) = line.strip_prefix("#,") {
            flush(&mut ctx, &mut id, &mut plural, &mut strs, &mut fuzzy);
            fuzzy = flags.split(',').any(|f| f.trim() == "fuzzy");
            cur = None;
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with("msgctxt") {
            flush(&mut ctx, &mut id, &mut plural, &mut strs, &mut fuzzy);
            ctx = quoted(line).unwrap();
            cur = Some("ctx");
        } else if line.starts_with("msgid_plural") {
            plural = quoted(line).unwrap();
            cur = Some("plural");
        } else if line.starts_with("msgid") {
            if id.is_some() {
                let keep = fuzzy;
                flush(&mut ctx, &mut id, &mut plural, &mut strs, &mut fuzzy);
                fuzzy = keep;
            }
            id = Some(quoted(line).unwrap());
            cur = Some("id");
        } else if line.starts_with("msgstr") {
            strs.push(quoted(line).unwrap());
            cur = Some("str");
        } else if line.starts_with('"') {
            let more = quoted(line).unwrap();
            match cur {
                Some("ctx") => ctx.push_str(&more),
                Some("id") => id.get_or_insert_with(String::new).push_str(&more),
                Some("plural") => plural.push_str(&more),
                Some("str") => strs.last_mut().unwrap().push_str(&more),
                _ => panic!("ligne de suite orpheline : {raw}"),
            }
        } else {
            panic!("ligne .po inattendue : {raw}");
        }
    }
    flush(&mut ctx, &mut id, &mut plural, &mut strs, &mut fuzzy);
    out
}

/// Littéral Slint à la position `i` (après le guillemet ouvrant) → (texte, fin).
fn slint_string(s: &str, mut i: usize) -> (String, usize) {
    let b = s.as_bytes();
    let mut out = String::new();
    while i < b.len() {
        match b[i] {
            b'"' => return (out, i + 1),
            b'\\' => {
                match b.get(i + 1) {
                    Some(b'n') => out.push('\n'),
                    Some(b'"') => out.push('"'),
                    Some(b'\\') => out.push('\\'),
                    Some(b'{') => out.push('{'),
                    other => panic!("échappement Slint non géré : {other:?}"),
                }
                i += 2;
            }
            _ => {
                let ch = s[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    panic!("chaîne Slint non terminée");
}

fn skip_ws(s: &str, mut i: usize) -> usize {
    while s.as_bytes().get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

/// Tous les `@tr(…)` : (contexte, msgid, pluriel).
fn scan_slint(dir: &Path) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for f in std::fs::read_dir(dir).unwrap() {
        let p = f.unwrap().path();
        if p.extension().and_then(|e| e.to_str()) != Some("slint") {
            continue;
        }
        let s = std::fs::read_to_string(&p).unwrap();
        let mut from = 0;
        while let Some(k) = s[from..].find("@tr(") {
            let mut i = skip_ws(&s, from + k + 4);
            assert_eq!(s.as_bytes()[i], b'"', "{}: @tr sans littéral", p.display());
            let (first, end) = slint_string(&s, i + 1);
            i = skip_ws(&s, end);
            let (ctx, id) = if s[i..].starts_with("=>") {
                i = skip_ws(&s, i + 2);
                let (id, end) = slint_string(&s, i + 1);
                i = skip_ws(&s, end);
                (first, id)
            } else {
                (String::new(), first)
            };
            let plural = if s.as_bytes()[i] == b'|' {
                i = skip_ws(&s, i + 1);
                let (pl, end) = slint_string(&s, i + 1);
                i = end;
                pl
            } else {
                String::new()
            };
            out.push((ctx, id, plural));
            from = i;
        }
    }
    out
}

/// Marqueurs de substitution `{}`, `{0}`, `{n}` dans l'ordre.
fn placeholders(s: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut rest = s;
    while let Some(a) = rest.find('{') {
        let Some(b) = rest[a..].find('}') else { break };
        v.push(rest[a..a + b + 1].to_owned());
        rest = &rest[a + b + 1..];
    }
    v
}

#[test]
fn v52_slint_translations_complete() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let po = std::fs::read_to_string(root.join("lang/en_US/LC_MESSAGES/sshclient.po")).unwrap();
    assert!(po.contains("Plural-Forms: nplurals=2; plural=(n != 1);"));
    let entries = read_po(&po);
    let used = scan_slint(&root.join("ui"));
    assert!(used.len() > 200, "repérage des @tr : {}", used.len());
    let mut errors = Vec::new();
    for key in &used {
        match entries.get(key) {
            None => errors.push(format!("non traduit : {key:?}")),
            Some(e) => {
                if e.fuzzy {
                    errors.push(format!("fuzzy : {key:?}"));
                }
                if e.msgstr.is_empty() || e.msgstr.iter().any(String::is_empty) {
                    errors.push(format!("msgstr vide : {key:?}"));
                }
                let want = placeholders(&key.1);
                for s in &e.msgstr {
                    if placeholders(s) != want {
                        errors.push(format!("marqueurs différents : {key:?} → {s:?}"));
                    }
                    if *s == key.1 && !SAME.contains(&key.1.as_str()) {
                        errors.push(format!("non traduit (identique) : {key:?}"));
                    }
                }
            }
        }
    }
    for key in entries.keys() {
        if !used.contains(key) {
            errors.push(format!("msgid périmé dans le .po : {key:?}"));
        }
    }
    for s in SAME {
        if !used.iter().any(|k| k.1 == *s) {
            errors.push(format!("liste blanche périmée : {s:?}"));
        }
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

/// Le lecteur lui-même : multilignes, échappements, pluriels, fuzzy.
#[test]
fn v52_po_reader_handles_multiline_escapes_and_flags() {
    let po = "msgid \"\"\nmsgstr \"\"\n\"Language: en_US\\n\"\n\n#, fuzzy\nmsgid \"a\"\nmsgstr \"b\"\n\n\
              msgctxt \"c\"\nmsgid \"\"\n\"long \"\n\"texte \\\"x\\\" \\\\ {}\"\nmsgstr \"\"\n\"long text {}\"\n\n\
              msgid \"un\"\nmsgid_plural \"plusieurs\"\nmsgstr[0] \"one\"\nmsgstr[1] \"many\"\n";
    let e = read_po(po);
    assert!(e[&(String::new(), "a".into(), String::new())].fuzzy);
    let k = ("c".to_owned(), "long texte \"x\" \\ {}".to_owned(), String::new());
    assert_eq!(e[&k].msgstr, vec!["long text {}".to_owned()]);
    assert!(!e[&k].fuzzy);
    let p = (String::new(), "un".to_owned(), "plusieurs".to_owned());
    assert_eq!(e[&p].msgstr, vec!["one".to_owned(), "many".to_owned()]);
    assert_eq!(placeholders("a {} b {0} c {n}"), vec!["{}", "{0}", "{n}"]);
}
