//! V4 G — classement de la palette de commandes (pur, sans état, sans E/S).
//!
//! Comparaison insensible à la casse et aux accents (table de repli écrite à la
//! main pour les lettres accentuées courantes, aucune dépendance) ; d'abord les
//! éléments qui CONTIENNENT la requête (début de libellé, puis début de mot,
//! puis ailleurs), ensuite ceux qui la contiennent en SOUS-SÉQUENCE (lettres
//! dans l'ordre, la plus compacte d'abord). À score égal, l'ordre d'origine est
//! conservé : résultat stable et déterministe. Bornes (`limits`) : requête ≤
//! `MAX_PALETTE_QUERY_CHARS` caractères utiles (contrôles et caractères de
//! mise en forme retirés), ≤ `MAX_PALETTE_ITEMS` éléments examinés, ≤
//! `MAX_PALETTE_RESULTS` résultats. Aucun historique : rien n'est conservé.

use crate::limits::{MAX_PALETTE_ITEMS, MAX_PALETTE_QUERY_CHARS, MAX_PALETTE_RESULTS};

/// Repli d'un caractère (déjà en minuscule) : lettres accentuées courantes du
/// français et des langues voisines → lettres de base ; ligatures développées.
fn fold_char(c: char, out: &mut String) {
    let base = match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'š' | 'ş' => 's',
        'ť' | 'ţ' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        'œ' => {
            out.push_str("oe");
            return;
        }
        'æ' => {
            out.push_str("ae");
            return;
        }
        'ß' => {
            out.push_str("ss");
            return;
        }
        // Point suscrit combinant (minuscule de « İ ») : ignoré.
        '\u{307}' => return,
        other => other,
    };
    out.push(base);
}

/// Caractère retiré d'une requête : contrôle, ou mise en forme invisible
/// (largeur nulle, marques et isolats bidirectionnels, BOM).
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// Forme comparable d'un texte : minuscules, accents repliés, invisibles retirés,
/// au plus `max_chars` caractères source pris en compte.
#[must_use]
pub fn fold(text: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max_chars.saturating_mul(4)));
    for c in text.chars().filter(|c| !is_invisible(*c)).take(max_chars) {
        for l in c.to_lowercase() {
            fold_char(l, &mut out);
        }
    }
    out
}

/// Requête nettoyée et repliée (≤ `MAX_PALETTE_QUERY_CHARS` caractères utiles,
/// espaces de bord retirés).
#[must_use]
pub fn normalize_query(query: &str) -> String {
    fold(query, MAX_PALETTE_QUERY_CHARS).trim().to_owned()
}

/// Score (plus petit = meilleur) ; `None` : aucune correspondance.
fn score(q: &str, label: &str) -> Option<(u8, usize, usize)> {
    if let Some(pos) = label.find(q) {
        let word_start = pos == 0
            || label.get(..pos).and_then(|s| s.chars().next_back()).is_some_and(|p| !p.is_alphanumeric());
        let class = if pos == 0 {
            0
        } else if word_start {
            1
        } else {
            2
        };
        return Some((class, pos, label.len()));
    }
    // Sous-séquence : étendue de la correspondance gloutonne (la plus courte d'abord).
    let mut qi = q.chars().peekable();
    let (mut first, mut last) = (None, 0usize);
    for (i, c) in label.char_indices() {
        match qi.peek() {
            Some(&qc) if qc == c => {
                first.get_or_insert(i);
                last = i;
                qi.next();
            }
            Some(_) => {}
            None => break,
        }
    }
    if qi.peek().is_some() {
        return None;
    }
    let first = first?;
    Some((3, last.saturating_sub(first), label.len()))
}

/// Classe `items` pour `query` : indices des éléments retenus, meilleurs
/// d'abord, au plus `min(limit, MAX_PALETTE_RESULTS)`. Requête vide (après
/// nettoyage) : les premiers éléments dans l'ordre fourni. Seuls les
/// `MAX_PALETTE_ITEMS` premiers éléments sont examinés.
#[must_use]
pub fn rank<S: AsRef<str>>(query: &str, items: &[S], limit: usize) -> Vec<usize> {
    let limit = limit.min(MAX_PALETTE_RESULTS);
    let n = items.len().min(MAX_PALETTE_ITEMS);
    let q = normalize_query(query);
    if q.is_empty() {
        return (0..n.min(limit)).collect();
    }
    // Libellé examiné sur une longueur bornée (un libellé hostile énorme ne coûte rien de plus).
    let mut scored: Vec<((u8, usize, usize), usize)> = items
        .iter()
        .take(n)
        .enumerate()
        .filter_map(|(i, it)| score(&q, &fold(it.as_ref(), 512)).map(|s| (s, i)))
        .collect();
    // Tri stable par (score, indice d'origine) : déterministe.
    scored.sort_unstable();
    scored.into_iter().take(limit).map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names<'a>(items: &[&'a str], idx: &[usize]) -> Vec<&'a str> {
        idx.iter().map(|i| items[*i]).collect()
    }

    #[test]
    fn ranking_and_accents() {
        let items = [
            "Connecter : prod-web",
            "Fichiers (SFTP) : prod-web",
            "Réglages",
            "Hôtes connus",
            "Exécuter : Redémarrer nginx",
            "Générer une clé SSH",
            "Verrouiller",
            "Côte à côte",
        ];
        // Insensible aux accents et à la casse, dans les deux sens.
        assert_eq!(names(&items, &rank("reglages", &items, 10)), ["Réglages"]);
        assert_eq!(names(&items, &rank("RÉGLAGES", &items, 10)), ["Réglages"]);
        assert_eq!(names(&items, &rank("hotes", &items, 10)), ["Hôtes connus"]);
        assert_eq!(names(&items, &rank("cote a cote", &items, 10)), ["Côte à côte"]);
        assert_eq!(names(&items, &rank("generer cle", &items, 10)), ["Générer une clé SSH"]);
        // Début de libellé avant début de mot avant ailleurs.
        // (à égalité de position : le libellé le plus court d'abord).
        let r = names(&items, &rank("co", &items, 10));
        assert_eq!(r.get(..2), Some(&["Côte à côte", "Connecter : prod-web"][..]));
        assert!(r.contains(&"Hôtes connus"));
        let pos_cote = r.iter().position(|x| *x == "Côte à côte").unwrap();
        let pos_hotes = r.iter().position(|x| *x == "Hôtes connus").unwrap();
        assert!(pos_cote < pos_hotes, "début de libellé avant début de mot : {r:?}");
        // Sous-chaîne avant sous-séquence.
        let r = names(&items, &rank("prod", &items, 10));
        assert_eq!(r, ["Connecter : prod-web", "Fichiers (SFTP) : prod-web"]);
        let r = names(&items, &rank("vrl", &items, 10));
        assert_eq!(r, ["Verrouiller"]);
        // Requête vide : ordre fourni, borné.
        assert_eq!(rank("", &items, 3), [0, 1, 2]);
        assert_eq!(rank("   ", &items, 100).len(), items.len());
        // Déterministe et stable (doublons : ordre d'origine).
        let dup = ["alpha", "alpha", "beta", "alpha"];
        assert_eq!(rank("alpha", &dup, 10), [0, 1, 3]);
        assert_eq!(rank("alpha", &dup, 10), rank("alpha", &dup, 10));
        // Aucune correspondance.
        assert!(rank("zzzz", &items, 10).is_empty());
        // Ligatures et eszett.
        assert_eq!(rank("oeuvre", &["Œuvre"], 5), [0]);
        assert_eq!(rank("strasse", &["Straße"], 5), [0]);
    }

    #[test]
    fn bounds() {
        let many: Vec<String> = (0..10_000).map(|i| format!("session-{i:05}")).collect();
        // ≤ 50 résultats, quelle que soit la limite demandée.
        assert_eq!(rank("session", &many, 1000).len(), MAX_PALETTE_RESULTS);
        assert_eq!(rank("", &many, usize::MAX).len(), MAX_PALETTE_RESULTS);
        assert_eq!(rank("session", &many, 7).len(), 7);
        assert!(rank("session", &many, 0).is_empty());
        // Au-delà de 5 000 éléments : ignorés.
        assert!(rank("session-09999", &many, 10).is_empty());
        assert_eq!(rank("session-04999", &many, 10), [4999]);
        // Requête : 128 caractères utiles, le reste ignoré.
        let long = "a".repeat(200);
        assert_eq!(normalize_query(&long).chars().count(), MAX_PALETTE_QUERY_CHARS);
        let item = "a".repeat(128);
        assert_eq!(rank(&long, &[item.as_str()], 5), [0]);
        assert!(rank(&long, &["a".repeat(127).as_str()], 5).is_empty());
    }

    /// Microbanc (release, ignoré) : classement de 4 096 sessions × 3 libellés.
    /// `cargo test --release -p sshclient-core --lib palette::tests::bench_4096 -- --ignored --nocapture`
    #[test]
    #[ignore = "microbanc manuel"]
    fn bench_4096_sessions() {
        let mut items = Vec::new();
        for i in 0..4096 {
            items.push(format!("Connecter : serveur-{i:04}.exemple.fr"));
        }
        for q in ["", "serv", "4095", "srvxmpl", "zzz", "é"] {
            let t = std::time::Instant::now();
            let mut n = 0;
            for _ in 0..20 {
                n = rank(q, &items, 50).len();
            }
            let ms = t.elapsed().as_secs_f64() * 1000.0 / 20.0;
            eprintln!("requête {q:?} : {ms:.2} ms, {n} résultat(s)");
            assert!(ms < 50.0);
        }
    }

    #[test]
    fn hostile_queries() {
        let items = ["Verrouiller", "Réglages", "Journal"];
        // Contrôles, bidi, largeur nulle, NUL : retirés de la requête.
        assert_eq!(normalize_query("ver\u{0}\u{1b}[31m\u{202E}\u{200B}rou"), "ver[31mrou");
        assert_eq!(rank("verr\u{7}ou\u{200D}", &items, 10), [0]);
        assert_eq!(rank("\u{0}\u{1}\u{7f}", &items, 10), [0, 1, 2]);
        // Énorme : borné, sans panique.
        let huge = "é".repeat(10_000);
        assert!(rank(&huge, &items, 10).is_empty());
        let huge_item = "x".repeat(1_000_000);
        assert!(rank("y", &[huge_item.as_str()], 10).is_empty());
        // Aléatoire (graine fixe) : aucune panique, résultats bornés et valides.
        let mut x: u32 = 0x1234_5678;
        for _ in 0..2000 {
            let mut q = String::new();
            for _ in 0..(x % 40) {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                q.push(char::from_u32(x % 0x3_0000).unwrap_or('?'));
            }
            let r = rank(&q, &items, 10);
            assert!(r.len() <= items.len() && r.iter().all(|i| *i < items.len()));
        }
        // Libellés hostiles (vides, contrôles, bidi).
        let weird = ["", "\u{202E}gpj.exe", "\u{0}\u{0}", "İstanbul"];
        assert_eq!(rank("istanbul", &weird, 10), [3]);
        assert_eq!(rank("gpj", &weird, 10), [1]);
    }
}
