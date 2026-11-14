//! Exports CSV et JSON de la liste des sessions.
//!
//! Colonnes : `alias, hostname, port, user, identityfile, groupe, tags, favori`.
//! Aucune passphrase ni secret : seules ces colonnes existent.
//!
//! CSV : RFC 4180 (CRLF, guillemets doublés), UTF-8 avec BOM, et
//! neutralisation de l'injection de formules (valeur commençant par `=`,
//! `+`, `-`, `@`, tabulation ou retour chariot préfixée d'une apostrophe).

use serde::Serialize;

/// Une ligne exportée.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ExportRow {
    pub alias: String,
    pub hostname: String,
    pub port: u16,
    pub user: String,
    pub identityfile: String,
    pub groupe: String,
    pub tags: Vec<String>,
    pub favori: bool,
}

const HEADER: [&str; 8] = ["alias", "hostname", "port", "user", "identityfile", "groupe", "tags", "favori"];

/// Neutralise une valeur interprétable comme formule par un tableur.
pub fn neutralize(v: &str) -> String {
    match v.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{v}"),
        _ => v.to_owned(),
    }
}

/// Champ CSV (RFC 4180) : neutralisé puis entre guillemets si nécessaire.
pub fn csv_field(v: &str) -> String {
    let v = neutralize(v);
    if v.contains([',', '"', '\r', '\n', ';']) || v.starts_with(' ') || v.ends_with(' ') {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v
    }
}

/// CSV complet (BOM UTF-8, en-tête, lignes CRLF).
pub fn to_csv(rows: &[ExportRow]) -> Vec<u8> {
    let mut out = String::from("\u{feff}");
    out.push_str(&HEADER.join(","));
    out.push_str("\r\n");
    for r in rows {
        let fields = [
            csv_field(&r.alias),
            csv_field(&r.hostname),
            r.port.to_string(),
            csv_field(&r.user),
            csv_field(&r.identityfile),
            csv_field(&r.groupe),
            csv_field(&r.tags.join(", ")),
            if r.favori { "oui".into() } else { "non".into() },
        ];
        out.push_str(&fields.join(","));
        out.push_str("\r\n");
    }
    out.into_bytes()
}

/// JSON (tableau d'objets, UTF-8 sans BOM).
pub fn to_json(rows: &[ExportRow]) -> Vec<u8> {
    serde_json::to_vec_pretty(rows).unwrap_or_else(|_| b"[]".to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(alias: &str, g: &str, tags: &[&str]) -> ExportRow {
        ExportRow {
            alias: alias.into(),
            hostname: "h.example".into(),
            port: 22,
            user: "u".into(),
            identityfile: "~/.ssh/id".into(),
            groupe: g.into(),
            tags: tags.iter().map(|s| s.to_string()).collect(),
            favori: true,
        }
    }

    /// Analyseur CSV RFC 4180 minimal (tests) : renvoie les lignes de champs.
    fn parse_csv(s: &str) -> Vec<Vec<String>> {
        let mut rows = Vec::new();
        let mut row = Vec::new();
        let mut f = String::new();
        let mut q = false;
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            if q {
                if c == '"' {
                    if it.peek() == Some(&'"') {
                        f.push('"');
                        it.next();
                    } else {
                        q = false;
                    }
                } else {
                    f.push(c);
                }
            } else {
                match c {
                    '"' => q = true,
                    ',' => row.push(std::mem::take(&mut f)),
                    '\r' => {}
                    '\n' => {
                        row.push(std::mem::take(&mut f));
                        rows.push(std::mem::take(&mut row));
                    }
                    c => f.push(c),
                }
            }
        }
        rows
    }

    #[test]
    fn csv_formula_injection_and_quoting() {
        let traps = ["=cmd|' /C calc'!A0", "+1", "-x", "@a", "\tz", "\rr", "a\"b", "l1\nl2", "a;b", "a,b"];
        let rows: Vec<ExportRow> = traps.iter().map(|t| row(t, t, &[t])).collect();
        let bytes = to_csv(&rows);
        assert!(bytes.starts_with(&[0xef, 0xbb, 0xbf]), "BOM UTF-8");
        let s = String::from_utf8(bytes).unwrap();
        let parsed = parse_csv(s.trim_start_matches('\u{feff}'));
        assert_eq!(parsed.len(), traps.len() + 1);
        assert_eq!(parsed[0], HEADER.map(String::from).to_vec());
        for (t, r) in traps.iter().zip(&parsed[1..]) {
            assert_eq!(r.len(), 8, "{t:?} → {r:?}");
            let expect = neutralize(t);
            assert_eq!(r[0], expect);
            assert_eq!(r[5], expect);
            assert_eq!(r[6], expect);
            // Aucune cellule exploitable ne commence par un déclencheur de formule.
            for cell in r {
                assert!(!cell.starts_with(['=', '+', '-', '@', '\t', '\r']), "{cell:?}");
            }
        }
        assert!(s.contains("\r\n"));
    }

    #[test]
    fn json_is_valid_and_has_no_secret_fields() {
        let rows = vec![row("=a", "g\"1", &["x", "y"]), row("b\nc", "", &[])];
        let v: serde_json::Value = serde_json::from_slice(&to_json(&rows)).unwrap();
        let arr = v.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["alias"], "=a");
        assert_eq!(arr[0]["tags"][1], "y");
        let keys: Vec<&String> = arr[0].as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 8);
        for k in keys {
            assert!(!k.contains("pass") && !k.contains("secret"));
        }
    }
}
