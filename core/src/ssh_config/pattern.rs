//! Motifs OpenSSH : jokers `*` (toute suite, même vide) et `?` (un
//! caractère), comparaison insensible à la casse ASCII, négation `!` sur les
//! lignes `Host`.

/// `true` si `text` correspond entièrement à `pattern` (insensible à la
/// casse ASCII). Algorithme itératif à retour arrière borné : temps
/// O(len(pattern) × len(text)) au pire, pas de récursion.
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().map(|c| c.to_ascii_lowercase()).collect();
    let t: Vec<char> = text.chars().map(|c| c.to_ascii_lowercase()).collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    // Position du dernier `*` rencontré et position du texte associée.
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        match (p.get(pi), t.get(ti)) {
            (Some('*'), _) => {
                star = Some((pi, ti));
                pi = pi.saturating_add(1);
            }
            (Some(&pc), Some(&tc)) if pc == '?' || pc == tc => {
                pi = pi.saturating_add(1);
                ti = ti.saturating_add(1);
            }
            _ => match star {
                // Le `*` absorbe un caractère de plus et on réessaie.
                Some((sp, st)) => {
                    let st = st.saturating_add(1);
                    star = Some((sp, st));
                    pi = sp.saturating_add(1);
                    ti = st;
                }
                None => return false,
            },
        }
    }
    while p.get(pi) == Some(&'*') {
        pi = pi.saturating_add(1);
    }
    pi == p.len()
}

/// `true` si `pattern` contient un joker.
pub(crate) fn has_wildcard(pattern: &str) -> bool {
    pattern.contains(['*', '?'])
}

/// Évalue une ligne `Host` pour `host` (alias tel que saisi) : le bloc
/// s'applique si au moins un motif positif correspond ET aucun motif nié
/// (`!motif`) ne correspond. Liste vide : ne s'applique pas.
pub(crate) fn host_matches(patterns: &[String], host: &str) -> bool {
    let mut matched = false;
    for p in patterns {
        match p.strip_prefix('!') {
            Some(neg) => {
                if wildcard_match(neg, host) {
                    return false;
                }
            }
            None => {
                if wildcard_match(p, host) {
                    matched = true;
                }
            }
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(p: &[&str]) -> Vec<String> {
        p.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn wildcards() {
        assert!(wildcard_match("*", ""));
        assert!(wildcard_match("*", "abc"));
        assert!(wildcard_match("a*c", "abbbc"));
        assert!(wildcard_match("a*c", "ac"));
        assert!(!wildcard_match("a*c", "acb"));
        assert!(wildcard_match("?b?", "abc"));
        assert!(!wildcard_match("?", ""));
        assert!(!wildcard_match("?", "ab"));
        assert!(wildcard_match("*.EXAMPLE.com", "srv.example.COM"));
        assert!(wildcard_match("web-??", "WEB-01"));
        assert!(!wildcard_match("web", "web1"));
        assert!(wildcard_match("**a**", "xxaxx"));
        assert!(wildcard_match("é*", "éa"));
        // Pire cas : reste rapide.
        let text = "a".repeat(5000);
        assert!(!wildcard_match(&format!("{}b", "*a".repeat(50)), &text));
    }

    #[test]
    fn host_lines() {
        assert!(host_matches(&v(&["a", "b"]), "b"));
        assert!(host_matches(&v(&["*.lan", "!secret.lan"]), "x.lan"));
        assert!(!host_matches(&v(&["*.lan", "!secret.lan"]), "secret.lan"));
        assert!(!host_matches(&v(&["!secret.lan", "*.lan"]), "SECRET.lan"));
        // Une négation seule ne fait jamais correspondre.
        assert!(!host_matches(&v(&["!x"]), "y"));
        assert!(!host_matches(&[], "y"));
    }
}
