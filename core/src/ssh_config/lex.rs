//! Découpage d'une ligne de `ssh_config` en mot-clé et arguments, au sens
//! d'OpenSSH (séparateur espace ou `=`, guillemets, commentaires `#`).

/// Ligne analysée (sans sa fin de ligne).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed {
    /// Ligne vide ou blancs uniquement.
    Blank,
    /// Commentaire (`#` en premier caractère non blanc).
    Comment,
    /// Directive : mot-clé en minuscules, arguments décodés, indentation.
    Directive { key: String, args: Vec<String>, indent: String },
    /// Ligne non analysable (guillemet non fermé, mot-clé invalide…).
    Invalid(String),
}

/// Analyse une ligne déjà décodée (fin de ligne retirée).
pub fn parse_line(line: &str) -> Parsed {
    let trimmed = line.trim_start_matches([' ', '\t', '\u{0c}']);
    if trimmed.trim_end().is_empty() {
        return Parsed::Blank;
    }
    if trimmed.starts_with('#') {
        return Parsed::Comment;
    }
    let indent = line.get(..line.len().saturating_sub(trimmed.len())).unwrap_or("").to_owned();
    // Mot-clé : lettres et chiffres, commence par une lettre.
    let key_len = trimmed
        .char_indices()
        .find(|(_, c)| !c.is_ascii_alphanumeric())
        .map(|(i, _)| i)
        .unwrap_or(trimmed.len());
    let key = trimmed.get(..key_len).unwrap_or("");
    if key.is_empty() || !key.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Parsed::Invalid("mot-clé invalide".into());
    }
    let mut rest = trimmed.get(key_len..).unwrap_or("");
    // Séparateur : blancs, éventuellement un seul `=` entouré de blancs.
    let before = rest.len();
    rest = rest.trim_start_matches([' ', '\t']);
    if let Some(r) = rest.strip_prefix('=') {
        rest = r.trim_start_matches([' ', '\t']);
    } else if rest.len() == before && !rest.trim_end().is_empty() {
        return Parsed::Invalid("séparateur manquant après le mot-clé".into());
    }
    match split_args(rest) {
        Ok(args) => Parsed::Directive { key: key.to_ascii_lowercase(), args, indent },
        Err(e) => Parsed::Invalid(e.into()),
    }
}

/// Découpe les arguments : blancs séparateurs, guillemets doubles ou simples,
/// `\` échappe un guillemet, un `\` ou un blanc ; un `#` en début d'argument
/// (hors guillemets) termine la ligne.
pub fn split_args(s: &str) -> Result<Vec<String>, &'static str> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    loop {
        while matches!(chars.peek(), Some(' ' | '\t' | '\r' | '\u{0c}')) {
            chars.next();
        }
        match chars.peek() {
            None => break,
            Some('#') => break,
            _ => {}
        }
        let mut arg = String::new();
        let mut quote: Option<char> = None;
        while let Some(&c) = chars.peek() {
            match (quote, c) {
                (None, ' ' | '\t' | '\r' | '\u{0c}') => break,
                (None, '"' | '\'') => {
                    quote = Some(c);
                    chars.next();
                }
                (Some(q), c) if c == q => {
                    quote = None;
                    chars.next();
                }
                (_, '\\') => {
                    chars.next();
                    match chars.peek() {
                        Some(&n @ ('"' | '\'' | '\\' | ' ')) => {
                            arg.push(n);
                            chars.next();
                        }
                        _ => arg.push('\\'),
                    }
                }
                _ => {
                    arg.push(c);
                    chars.next();
                }
            }
        }
        if quote.is_some() {
            return Err("guillemet non fermé");
        }
        out.push(arg);
    }
    Ok(out)
}

/// Met une valeur entre guillemets si nécessaire pour l'écriture.
/// Refuse les valeurs contenant un guillemet ou un caractère de contrôle
/// (validées en amont ; ceinture et bretelles).
pub fn quote_value(v: &str) -> Option<String> {
    if v.is_empty() || v.contains(['"', '\r', '\n']) || v.chars().any(char::is_control) {
        return None;
    }
    if v.contains([' ', '\t', '#', '\'', '=']) {
        Some(format!("\"{v}\""))
    } else {
        Some(v.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(key: &str, args: &[&str], indent: &str) -> Parsed {
        Parsed::Directive {
            key: key.into(),
            args: args.iter().map(|s| s.to_string()).collect(),
            indent: indent.into(),
        }
    }

    #[test]
    fn lines() {
        assert_eq!(parse_line(""), Parsed::Blank);
        assert_eq!(parse_line("   \t"), Parsed::Blank);
        assert_eq!(parse_line("  # hello"), Parsed::Comment);
        assert_eq!(parse_line("Host a b"), d("host", &["a", "b"], ""));
        assert_eq!(parse_line("  Port=22"), d("port", &["22"], "  "));
        assert_eq!(parse_line("\tPort = 22 "), d("port", &["22"], "\t"));
        assert_eq!(
            parse_line("IdentityFile \"C:/Users/a b/k\" # c"),
            d("identityfile", &["C:/Users/a b/k"], "")
        );
        assert_eq!(parse_line("IdentityFile C:\\Users\\k"), d("identityfile", &["C:\\Users\\k"], ""));
        assert_eq!(parse_line("User 'x y'"), d("user", &["x y"], ""));
        assert!(matches!(parse_line("User \"x"), Parsed::Invalid(_)));
        assert!(matches!(parse_line("=x"), Parsed::Invalid(_)));
        assert!(matches!(parse_line("Hostx\"a\""), Parsed::Invalid(_)));
        assert_eq!(parse_line("Compression"), d("compression", &[], ""));
    }

    #[test]
    fn quoting() {
        assert_eq!(quote_value("a b").as_deref(), Some("\"a b\""));
        assert_eq!(quote_value("ab").as_deref(), Some("ab"));
        assert!(quote_value("a\"b").is_none());
        assert!(quote_value("a\nb").is_none());
        assert!(quote_value("").is_none());
    }
}
