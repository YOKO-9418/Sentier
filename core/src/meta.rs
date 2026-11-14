//! Métadonnées des sessions (`<data>\meta.json`) : favori, groupe, tags.
//!
//! - Jamais dans `ssh_config` (qui reste standard).
//! - Clé = alias exact. Les entrées d'alias disparus sont ignorées à
//!   l'affichage et purgées à l'enregistrement.
//! - Lecture tolérante et bornée (`appfile`) ; toute entrée invalide est
//!   écartée et comptée (avertissement), jamais de panique.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::appfile;
use crate::limits::{MAX_APP_FILE_BYTES, MAX_META_ENTRIES, MAX_NAME_CHARS, MAX_TAGS, MAX_TAG_CHARS};
use crate::ports::FileReplacer;

/// Métadonnées d'une session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionMeta {
    pub favori: bool,
    pub groupe: String,
    pub tags: Vec<String>,
}

impl SessionMeta {
    pub fn is_empty(&self) -> bool {
        !self.favori && self.groupe.is_empty() && self.tags.is_empty()
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct RawFile {
    version: u32,
    sessions: BTreeMap<String, SessionMeta>,
}

/// Valide un nom (groupe, action, tunnel) : espaces de bord retirés,
/// ≤ `MAX_NAME_CHARS` caractères, aucun caractère de contrôle. Vide accepté.
pub fn clean_name(s: &str) -> Result<String, String> {
    let t = s.trim();
    if t.chars().any(char::is_control) {
        return Err("caractères de contrôle interdits".into());
    }
    if t.chars().count() > MAX_NAME_CHARS {
        return Err(format!("{MAX_NAME_CHARS} caractères au plus"));
    }
    Ok(t.to_owned())
}

/// Valide un tag : non vide, ≤ `MAX_TAG_CHARS`, sans contrôle, sans virgule ni `#`.
pub fn clean_tag(s: &str) -> Result<String, String> {
    let t = s.trim().trim_start_matches('#').trim();
    if t.is_empty() {
        return Err("tag vide".into());
    }
    if t.chars().any(|c| c.is_control() || c == ',' || c == '#') {
        return Err(format!(
            "tag « {} » : caractère interdit",
            t.chars().take(MAX_TAG_CHARS).collect::<String>()
        ));
    }
    if t.chars().count() > MAX_TAG_CHARS {
        return Err(format!("tag trop long ({MAX_TAG_CHARS} caractères au plus)"));
    }
    Ok(t.to_owned())
}

/// Analyse une saisie « a, b, c » : tags validés, doublons retirés (casse ignorée).
pub fn parse_tags(input: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for part in input.split(',') {
        if part.trim().is_empty() {
            continue;
        }
        let t = clean_tag(part)?;
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&t) || o.to_lowercase() == t.to_lowercase()) {
            out.push(t);
        }
        if out.len() > MAX_TAGS {
            return Err(format!("{MAX_TAGS} tags au plus"));
        }
    }
    Ok(out)
}

/// Valide une entrée complète (groupe, tags) ; renvoie la forme nettoyée.
pub fn validate(m: &SessionMeta) -> Result<SessionMeta, String> {
    let groupe = clean_name(&m.groupe).map_err(|e| format!("groupe : {e}"))?;
    if m.tags.len() > MAX_TAGS {
        return Err(format!("{MAX_TAGS} tags au plus"));
    }
    let mut tags: Vec<String> = Vec::new();
    for t in &m.tags {
        let t = clean_tag(t)?;
        if !tags.iter().any(|o| o.to_lowercase() == t.to_lowercase()) {
            tags.push(t);
        }
    }
    Ok(SessionMeta { favori: m.favori, groupe, tags })
}

/// Clé d'alias acceptable dans le fichier (le rattachement réel se fait aux
/// sessions de `ssh_config`) : non vide, ≤ 256 octets, sans contrôle.
fn alias_key_ok(a: &str) -> bool {
    !a.is_empty() && a.len() <= 256 && !a.chars().any(char::is_control)
}

/// Métadonnées de toutes les sessions.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Meta {
    map: BTreeMap<String, SessionMeta>,
}

impl Meta {
    /// Charge `meta.json` (absent → vide ; corrompu → quarantaine ; entrées
    /// invalides ou en surnombre → écartées, avertissement).
    pub fn load(path: &Path) -> (Meta, Option<String>) {
        let l = appfile::load_json_tolerant::<RawFile>(path, MAX_APP_FILE_BYTES);
        let mut warning = l.warning;
        let mut map = BTreeMap::new();
        let mut rejected = 0usize;
        for (alias, m) in l.value.sessions {
            if map.len() >= MAX_META_ENTRIES {
                rejected = rejected.saturating_add(1);
                continue;
            }
            match (alias_key_ok(&alias), validate(&m)) {
                (true, Ok(m)) if !m.is_empty() => {
                    map.insert(alias, m);
                }
                (true, Ok(_)) => {}
                _ => rejected = rejected.saturating_add(1),
            }
        }
        if rejected > 0 && warning.is_none() {
            warning =
                Some(format!("meta.json : {rejected} entrée(s) invalide(s) ou en surnombre ignorée(s)."));
        }
        (Meta { map }, warning)
    }

    pub fn get(&self, alias: &str) -> SessionMeta {
        self.map.get(alias).cloned().unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Remplace les métadonnées d'un alias (validées). Vide = retrait.
    pub fn set(&mut self, alias: &str, m: &SessionMeta) -> Result<(), String> {
        if !alias_key_ok(alias) {
            return Err("alias invalide".into());
        }
        let m = validate(m)?;
        if m.is_empty() {
            self.map.remove(alias);
            return Ok(());
        }
        if !self.map.contains_key(alias) && self.map.len() >= MAX_META_ENTRIES {
            return Err(format!("{MAX_META_ENTRIES} sessions au plus"));
        }
        self.map.insert(alias.to_owned(), m);
        Ok(())
    }

    /// Renommage d'une session : les métadonnées suivent l'alias.
    pub fn rename(&mut self, old: &str, new: &str) {
        if old == new {
            return;
        }
        if let Some(m) = self.map.remove(old) {
            self.map.insert(new.to_owned(), m);
        }
    }

    pub fn remove(&mut self, alias: &str) {
        self.map.remove(alias);
    }

    /// Retire les entrées dont l'alias n'existe plus.
    pub fn purge<'a>(&mut self, live: impl IntoIterator<Item = &'a str>) {
        let live: HashSet<&str> = live.into_iter().collect();
        self.map.retain(|a, _| live.contains(a.as_str()));
    }

    /// Groupes distincts (triés, sans le groupe vide).
    pub fn groups(&self) -> Vec<String> {
        let mut g: Vec<String> =
            self.map.values().map(|m| m.groupe.clone()).filter(|g| !g.is_empty()).collect();
        g.sort_by_key(|s| s.to_lowercase());
        g.dedup();
        g
    }

    pub fn to_json(&self) -> Vec<u8> {
        let raw = RawFile { version: 1, sessions: self.map.clone() };
        serde_json::to_vec_pretty(&raw).unwrap_or_default()
    }

    /// Purge les alias disparus puis écrit atomiquement.
    pub fn save<'a>(
        &mut self,
        path: &Path,
        replacer: &dyn FileReplacer,
        live: impl IntoIterator<Item = &'a str>,
    ) -> io::Result<()> {
        self.purge(live);
        appfile::write_atomic(path, &self.to_json(), replacer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RenameReplacer;
    use crate::testutil::{Rng, TempDir};

    fn m(fav: bool, g: &str, tags: &[&str]) -> SessionMeta {
        SessionMeta { favori: fav, groupe: g.into(), tags: tags.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn roundtrip_rename_delete_purge() {
        let d = TempDir::new("meta");
        let p = d.path().join("meta.json");
        let mut meta = Meta::default();
        meta.set("web", &m(true, "Prod", &["linux", "nginx"])).unwrap();
        meta.set("db", &m(false, "Prod", &["pg"])).unwrap();
        meta.set("old", &m(true, "", &[])).unwrap();
        meta.rename("web", "web2");
        meta.remove("db");
        meta.save(&p, &RenameReplacer, ["web2", "x"]).unwrap();
        let (l, w) = Meta::load(&p);
        assert!(w.is_none());
        assert_eq!(l.get("web2"), m(true, "Prod", &["linux", "nginx"]));
        assert!(l.get("old").is_empty(), "alias disparu purgé");
        assert!(l.get("db").is_empty());
        assert_eq!(l.len(), 1);
        // Vide = retrait.
        let mut l = l;
        l.set("web2", &SessionMeta::default()).unwrap();
        assert!(l.is_empty());
    }

    #[test]
    fn tags_and_names_validation() {
        assert_eq!(parse_tags(" a, #b ,, a ,A").unwrap(), vec!["a", "b"]);
        assert!(parse_tags(&"x".repeat(33)).is_err());
        assert!(parse_tags("a\u{7}").is_err());
        let many: Vec<String> = (0..17).map(|i| format!("t{i}")).collect();
        assert!(parse_tags(&many.join(",")).is_err());
        assert!(parse_tags(&many[..16].join(",")).is_ok());
        assert!(clean_name(&"é".repeat(64)).is_ok());
        assert!(clean_name(&"é".repeat(65)).is_err());
        assert!(clean_name("a\nb").is_err());
        // Valeurs piégées acceptées telles quelles (l'export les neutralise).
        for v in ["=cmd", "+1", "-x", "@a", "a\"b", "a;b"] {
            assert_eq!(clean_name(v).unwrap(), v);
            assert_eq!(parse_tags(v).unwrap(), vec![v.to_string()]);
        }
    }

    #[test]
    fn hostile_corrupt_and_huge_files() {
        let d = TempDir::new("meta2");
        let p = d.path().join("meta.json");
        // Entrées invalides écartées, valides conservées.
        let long = "x".repeat(100);
        let json = format!(
            r#"{{"version":1,"sessions":{{"ok":{{"favori":true}},"bad":{{"groupe":"{long}"}},"":{{"favori":true}},"c\u0001":{{"favori":true}},"t":{{"tags":["a\nb"]}}}}}}"#
        );
        std::fs::write(&p, json).unwrap();
        let (l, w) = Meta::load(&p);
        assert_eq!(l.len(), 1);
        assert!(l.get("ok").favori);
        assert!(w.unwrap().contains("4 entrée"));
        // Types inattendus → quarantaine.
        std::fs::write(&p, br#"{"sessions":{"a":{"favori":"oui"}}}"#).unwrap();
        let (l, w) = Meta::load(&p);
        assert!(l.is_empty());
        assert!(w.unwrap().contains("corrompu"));
        // Trop gros → quarantaine.
        std::fs::write(&p, vec![b' '; 2 * 1024 * 1024]).unwrap();
        let (l, w) = Meta::load(&p);
        assert!(l.is_empty() && w.unwrap().contains("corrompu"));
        // Trop d'entrées : 4096 gardées.
        let mut s = String::from("{\"sessions\":{");
        for i in 0..5000 {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!("\"h{i:05}\":{{\"favori\":true}}"));
        }
        s.push_str("}}");
        std::fs::write(&p, s).unwrap();
        let (l, w) = Meta::load(&p);
        assert_eq!(l.len(), MAX_META_ENTRIES);
        assert!(w.unwrap().contains("904"));
        // Octets aléatoires : jamais de panique.
        let mut rng = Rng::new(3);
        for _ in 0..50 {
            std::fs::write(&p, rng.texty(400, b"{}[]\":,sessionsfavoritagsgroupe")).unwrap();
            let _ = Meta::load(&p);
        }
    }
}
