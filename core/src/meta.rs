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
use crate::display::{lang, plural, tr, Lang};
use crate::limits::{
    MAX_APP_FILE_BYTES, MAX_META_ENTRIES, MAX_NAME_CHARS, MAX_SPLIT_RATIO, MAX_TAGS, MAX_TAG_CHARS,
    MIN_SPLIT_RATIO,
};
use crate::ports::FileReplacer;
use crate::tr_fmt;

/// V4 H : disposition des groupes d'onglets mémorisée pour une session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Disposition {
    /// Un seul groupe.
    #[serde(rename = "un")]
    Un,
    /// Groupes côte à côte.
    #[serde(rename = "cote")]
    Cote,
    /// Groupes superposés.
    #[serde(rename = "superpose")]
    Superpose,
}

impl Disposition {
    /// Valeur du fichier → disposition ; inconnue : `None`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Disposition> {
        match s {
            "un" => Some(Disposition::Un),
            "cote" => Some(Disposition::Cote),
            "superpose" => Some(Disposition::Superpose),
            _ => None,
        }
    }

    /// Code de l'interface (0 un groupe, 1 côte à côte, 2 superposé).
    #[must_use]
    pub fn code(self) -> i32 {
        match self {
            Disposition::Un => 0,
            Disposition::Cote => 1,
            Disposition::Superpose => 2,
        }
    }

    #[must_use]
    pub fn from_code(code: i32) -> Option<Disposition> {
        match code {
            0 => Some(Disposition::Un),
            1 => Some(Disposition::Cote),
            2 => Some(Disposition::Superpose),
            _ => None,
        }
    }
}

/// Lecture TOLÉRANTE d'une disposition : valeur inconnue ou d'un autre type →
/// `None` (jamais une erreur qui ferait perdre l'entrée).
fn lenient_disposition<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Disposition>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(v.as_ref().and_then(serde_json::Value::as_str).and_then(Disposition::parse))
}

/// Ratio valide : fini et dans `[MIN_SPLIT_RATIO, MAX_SPLIT_RATIO]`.
#[must_use]
pub fn ratio_ok(r: f64) -> bool {
    r.is_finite() && (f64::from(MIN_SPLIT_RATIO)..=f64::from(MAX_SPLIT_RATIO)).contains(&r)
}

/// Lecture TOLÉRANTE d'un ratio : non numérique, non fini ou hors bornes → `None`.
fn lenient_ratio<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f32>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    #[allow(clippy::cast_possible_truncation)]
    Ok(v.as_ref().and_then(serde_json::Value::as_f64).filter(|r| ratio_ok(*r)).map(|r| r as f32))
}

/// Métadonnées d'une session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionMeta {
    pub favori: bool,
    pub groupe: String,
    pub tags: Vec<String>,
    /// V4 H : disposition mémorisée (facultative).
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient_disposition")]
    pub disposition: Option<Disposition>,
    /// V4 H : partage entre les deux groupes (facultatif, borné).
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lenient_ratio")]
    pub ratio: Option<f32>,
}

impl SessionMeta {
    pub fn is_empty(&self) -> bool {
        !self.favori
            && self.groupe.is_empty()
            && self.tags.is_empty()
            && self.disposition.is_none()
            && self.ratio.is_none()
    }
}

#[derive(Debug, Serialize)]
struct RawFile<'a> {
    version: u32,
    sessions: &'a BTreeMap<String, SessionMeta>,
}

/// Fichier lu : chaque entrée reste une valeur JSON brute, convertie et validée
/// une par une (une entrée invalide n'emporte pas les autres).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawFileIn {
    #[allow(dead_code)]
    // V4 J : type quelconque toléré (« "1" », -1…) : jamais une quarantaine.
    version: serde_json::Value,
    sessions: BTreeMap<String, serde_json::Value>,
}

/// Champ de disposition présent mais ignoré (valeur inconnue, hors bornes…).
fn layout_field_ignored(raw: &serde_json::Value, m: &SessionMeta) -> usize {
    let present = |k: &str| raw.get(k).is_some_and(|v| !v.is_null());
    usize::from(present("disposition") && m.disposition.is_none())
        + usize::from(present("ratio") && m.ratio.is_none())
}

/// Valide un nom (groupe, action, tunnel) : espaces de bord retirés,
/// ≤ `MAX_NAME_CHARS` caractères, aucun caractère de contrôle. Vide accepté.
pub fn clean_name(s: &str) -> Result<String, String> {
    let t = s.trim();
    if t.chars().any(char::is_control) {
        return Err(tr("caractères de contrôle interdits", "control characters not allowed").into());
    }
    if t.chars().count() > MAX_NAME_CHARS {
        return Err(tr_fmt!("{MAX_NAME_CHARS} caractères au plus", "{MAX_NAME_CHARS} characters at most"));
    }
    Ok(t.to_owned())
}

/// Valide un tag : non vide, ≤ `MAX_TAG_CHARS`, sans contrôle, sans virgule ni `#`.
pub fn clean_tag(s: &str) -> Result<String, String> {
    let t = s.trim().trim_start_matches('#').trim();
    if t.is_empty() {
        return Err(tr("tag vide", "empty tag").into());
    }
    if t.chars().any(|c| c.is_control() || c == ',' || c == '#') {
        return Err(tr_fmt!(
            "tag « {} » : caractère interdit",
            "tag “{}”: forbidden character",
            t.chars().take(MAX_TAG_CHARS).collect::<String>()
        ));
    }
    if t.chars().count() > MAX_TAG_CHARS {
        return Err(tr_fmt!(
            "tag trop long ({MAX_TAG_CHARS} caractères au plus)",
            "tag too long ({MAX_TAG_CHARS} characters at most)"
        ));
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
            return Err(tr_fmt!("{MAX_TAGS} tags au plus", "{MAX_TAGS} tags at most"));
        }
    }
    Ok(out)
}

/// Valide une entrée complète (groupe, tags) ; renvoie la forme nettoyée.
pub fn validate(m: &SessionMeta) -> Result<SessionMeta, String> {
    let groupe = clean_name(&m.groupe).map_err(|e| tr_fmt!("groupe : {e}", "group: {e}"))?;
    if m.tags.len() > MAX_TAGS {
        return Err(tr_fmt!("{MAX_TAGS} tags au plus", "{MAX_TAGS} tags at most"));
    }
    let mut tags: Vec<String> = Vec::new();
    for t in &m.tags {
        let t = clean_tag(t)?;
        if !tags.iter().any(|o| o.to_lowercase() == t.to_lowercase()) {
            tags.push(t);
        }
    }
    // Champs de disposition : invalides → retirés (jamais une erreur).
    let ratio = m.ratio.filter(|r| ratio_ok(f64::from(*r)));
    Ok(SessionMeta { favori: m.favori, groupe, tags, disposition: m.disposition, ratio })
}

/// Clé d'alias acceptable dans le fichier (le rattachement réel se fait aux
/// sessions de `ssh_config`) : non vide, ≤ 256 octets, sans contrôle.
fn alias_key_ok(a: &str) -> bool {
    !a.is_empty() && a.len() <= 256 && !a.chars().any(char::is_control)
}

/// Rejets d'un chargement.
#[derive(Debug, Default)]
struct LoadCounts {
    /// Entrées écartées (alias ou champ invalide, surnombre).
    rejected: usize,
    /// V4 H : champs `disposition`/`ratio` ignorés (entrée conservée).
    layout_ignored: usize,
}

impl LoadCounts {
    fn warning(&self) -> Option<String> {
        let mut parts = Vec::new();
        let n = |v: usize| u64::try_from(v).unwrap_or(u64::MAX);
        if self.rejected > 0 {
            let what =
                plural(lang(), n(self.rejected), "invalid or excess entry", "invalid or excess entries");
            let quoi = plural(
                Lang::Fr,
                n(self.rejected),
                "entrée invalide ou en surnombre ignorée",
                "entrées invalides ou en surnombre ignorées",
            );
            parts.push(tr_fmt!("{} {quoi}", "{} {what} ignored", self.rejected));
        }
        if self.layout_ignored > 0 {
            let what = plural(lang(), n(self.layout_ignored), "invalid layout", "invalid layouts");
            let quoi = plural(
                Lang::Fr,
                n(self.layout_ignored),
                "disposition invalide ignorée",
                "dispositions invalides ignorées",
            );
            parts.push(tr_fmt!("{} {quoi}", "{} {what} ignored", self.layout_ignored));
        }
        (!parts.is_empty()).then(|| tr_fmt!("meta.json : {}.", "meta.json: {}.", parts.join(", ")))
    }
}

/// Métadonnées de toutes les sessions.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Meta {
    map: BTreeMap<String, SessionMeta>,
    /// V4 J : fichier illisible au chargement : jamais réécrit (`save` refuse).
    read_only: bool,
}

impl Meta {
    /// Charge `meta.json` (absent → vide ; corrompu → quarantaine ; entrées
    /// invalides ou en surnombre → écartées, avertissement).
    pub fn load(path: &Path) -> (Meta, Option<String>) {
        let l = appfile::load_json_tolerant::<RawFileIn>(path, MAX_APP_FILE_BYTES);
        let (mut meta, counts) = Meta::from_raw(l.value.sessions);
        // Avertissement de lecture ET fichier toujours en place : illisible (et non
        // corrompu, qui aurait été mis en quarantaine) : protégé en écriture.
        meta.read_only = l.warning.is_some() && path.exists();
        let mut warning = l.warning;
        if warning.is_none() {
            warning = counts.warning();
        }
        (meta, warning)
    }

    /// Conversion entrée par entrée (lecture du fichier) avec comptage des rejets.
    fn from_raw(raw: BTreeMap<String, serde_json::Value>) -> (Meta, LoadCounts) {
        let mut map = BTreeMap::new();
        let mut c = LoadCounts::default();
        for (alias, v) in raw {
            if map.len() >= MAX_META_ENTRIES {
                c.rejected = c.rejected.saturating_add(1);
                continue;
            }
            let parsed = serde_json::from_value::<SessionMeta>(v.clone()).ok();
            match (alias_key_ok(&alias), parsed.as_ref().map(validate)) {
                (true, Some(Ok(m))) => {
                    c.layout_ignored = c.layout_ignored.saturating_add(layout_field_ignored(&v, &m));
                    if !m.is_empty() {
                        map.insert(alias, m);
                    }
                }
                _ => c.rejected = c.rejected.saturating_add(1),
            }
        }
        (Meta { map, read_only: false }, c)
    }

    /// V4 H : nombre de champs de disposition ignorés au dernier chargement d'un
    /// texte JSON (tests et sauvegarde importée).
    #[must_use]
    pub fn from_json_counted(bytes: &[u8]) -> (Meta, usize, usize) {
        let raw = serde_json::from_slice::<RawFileIn>(bytes).unwrap_or_default();
        let (m, c) = Meta::from_raw(raw.sessions);
        (m, c.rejected, c.layout_ignored)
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
            return Err(tr("alias invalide", "invalid alias").into());
        }
        let m = validate(m)?;
        if m.is_empty() {
            self.map.remove(alias);
            return Ok(());
        }
        if !self.map.contains_key(alias) && self.map.len() >= MAX_META_ENTRIES {
            return Err(tr_fmt!(
                "{MAX_META_ENTRIES} sessions au plus",
                "{MAX_META_ENTRIES} sessions at most"
            ));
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

    /// V4 H : mémorise (ou efface avec `None`) la disposition d'une session ;
    /// ratio hors bornes ignoré. Les autres métadonnées sont conservées.
    pub fn set_layout(
        &mut self,
        alias: &str,
        disposition: Option<Disposition>,
        ratio: Option<f32>,
    ) -> Result<(), String> {
        let mut m = self.get(alias);
        m.disposition = disposition;
        m.ratio = ratio.filter(|r| ratio_ok(f64::from(*r)));
        self.set(alias, &m)
    }

    pub fn to_json(&self) -> Vec<u8> {
        let raw = RawFile { version: 1, sessions: &self.map };
        serde_json::to_vec_pretty(&raw).unwrap_or_default()
    }

    /// Purge les alias disparus puis écrit atomiquement.
    pub fn save<'a>(
        &mut self,
        path: &Path,
        replacer: &dyn FileReplacer,
        live: impl IntoIterator<Item = &'a str>,
    ) -> io::Result<()> {
        // V4 J : un fichier illisible au chargement (verrou, droits) n'est jamais
        // écrasé par une carte vide ou partielle.
        if self.read_only {
            return Err(io::Error::other(tr(
                "meta.json était illisible au démarrage : non réécrit",
                "meta.json was unreadable at startup: not rewritten",
            )));
        }
        // V4 J : aucune session vivante connue (configuration illisible ou vide) :
        // pas de purge (sinon toutes les métadonnées seraient effacées).
        let live: Vec<&str> = live.into_iter().collect();
        if !live.is_empty() {
            self.purge(live);
        }
        appfile::write_atomic(path, &self.to_json(), replacer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RenameReplacer;
    use crate::testutil::{Rng, TempDir};

    fn m(fav: bool, g: &str, tags: &[&str]) -> SessionMeta {
        SessionMeta {
            favori: fav,
            groupe: g.into(),
            tags: tags.iter().map(|s| s.to_string()).collect(),
            ..SessionMeta::default()
        }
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

        // V4 H : la disposition suit le renommage, la suppression et la purge.
        let mut meta = Meta::default();
        meta.set_layout("a", Some(Disposition::Cote), Some(0.3)).unwrap();
        meta.set_layout("b", Some(Disposition::Superpose), None).unwrap();
        meta.set_layout("c", Some(Disposition::Un), Some(0.7)).unwrap();
        meta.rename("a", "a2");
        meta.remove("b");
        meta.save(&p, &RenameReplacer, ["a2"]).unwrap();
        let (l, w) = Meta::load(&p);
        assert!(w.is_none());
        assert_eq!(l.get("a2").disposition, Some(Disposition::Cote));
        assert!((l.get("a2").ratio.unwrap() - 0.3).abs() < 1e-6);
        assert!(l.get("b").is_empty() && l.get("c").is_empty());
        // Effacement : entrée retirée si rien d'autre.
        let mut l = l;
        l.set_layout("a2", None, None).unwrap();
        assert!(l.is_empty());
        // Effacement de la disposition seule : favori conservé.
        l.set("f", &m(true, "G", &[])).unwrap();
        l.set_layout("f", Some(Disposition::Cote), Some(0.5)).unwrap();
        l.set_layout("f", None, None).unwrap();
        assert_eq!(l.get("f"), m(true, "G", &[]));
    }

    /// V4 J (revue) : une écriture automatique ne vide jamais `meta.json` :
    /// aucune purge sans session vivante connue ; fichier illisible au
    /// chargement (verrou) jamais réécrit.
    #[test]
    fn save_never_purges_all_nor_overwrites_unreadable() {
        let d = TempDir::new("meta-protect");
        let p = d.path().join("meta.json");
        let mut meta = Meta::default();
        meta.set("a", &m(true, "G", &[])).unwrap();
        meta.set("b", &m(false, "H", &[])).unwrap();
        // Configuration illisible : liste des sessions vide → pas de purge.
        meta.save(&p, &RenameReplacer, std::iter::empty()).unwrap();
        assert_eq!(Meta::load(&p).0.len(), 2);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let before = std::fs::read(&p).unwrap();
            // Fichier verrouillé (aucun partage) pendant le chargement.
            let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&p).unwrap();
            let (mut l, w) = Meta::load(&p);
            assert!(w.unwrap().contains("illisible"));
            assert!(l.is_empty());
            drop(lock);
            l.set_layout("a", Some(Disposition::Cote), None).unwrap();
            assert!(l.save(&p, &RenameReplacer, ["a"]).is_err(), "jamais réécrit");
            assert_eq!(std::fs::read(&p).unwrap(), before);
        }
    }

    /// V4 H : champs `disposition` / `ratio` : valides, inconnus, hors bornes,
    /// énormes, aléatoires → ignorés et comptés, jamais une erreur de chargement,
    /// les autres champs de l'entrée conservés.
    #[test]
    fn layout_fields_validation() {
        let json = br#"{"version":1,"sessions":{
            "ok":{"favori":true,"disposition":"cote","ratio":0.4},
            "sup":{"disposition":"superpose"},
            "inconnue":{"favori":true,"disposition":"diagonale","ratio":0.5},
            "type":{"groupe":"G","disposition":5,"ratio":"large"},
            "bornes":{"favori":true,"ratio":0.9},
            "neg":{"favori":true,"ratio":-1},
            "enorme":{"favori":true,"ratio":1e300},
            "nul":{"favori":true,"disposition":null,"ratio":null},
            "vide":{"disposition":"zzz"}
        }}"#;
        let (m, rejected, ignored) = Meta::from_json_counted(json);
        assert_eq!(rejected, 0, "aucune entrée perdue pour une disposition invalide");
        assert_eq!(ignored, 7);
        assert_eq!(m.get("ok").disposition, Some(Disposition::Cote));
        assert!((m.get("ok").ratio.unwrap() - 0.4).abs() < 1e-6);
        assert_eq!(m.get("sup").disposition, Some(Disposition::Superpose));
        let i = m.get("inconnue");
        assert!(i.favori && i.disposition.is_none());
        assert!((i.ratio.unwrap() - 0.5).abs() < 1e-6);
        assert_eq!(m.get("type").groupe, "G");
        assert!(m.get("type").disposition.is_none() && m.get("type").ratio.is_none());
        for a in ["bornes", "neg", "enorme", "nul"] {
            assert!(m.get(a).favori && m.get(a).ratio.is_none(), "{a}");
        }
        // Entrée réduite à une disposition invalide : vide, non conservée.
        assert!(m.get("vide").is_empty());
        // Avertissement explicite au chargement.
        let d = TempDir::new("meta-layout");
        let p = d.path().join("meta.json");
        std::fs::write(&p, json).unwrap();
        let (_, w) = Meta::load(&p);
        assert!(w.unwrap().contains("7 dispositions invalides ignorées"));
        // Énorme et aléatoire : aucune panique, toujours dans les bornes.
        let huge =
            format!(r#"{{"sessions":{{"x":{{"favori":true,"disposition":"{}"}}}}}}"#, "c".repeat(500_000));
        let (m, _, ignored) = Meta::from_json_counted(huge.as_bytes());
        assert!(m.get("x").favori && ignored == 1);
        let mut rng = Rng::new(11);
        for _ in 0..300 {
            let junk = String::from_utf8_lossy(&rng.texty(200, b"{}[]\":,.0123456789eE-+untrfalscoeps "))
                .into_owned();
            let doc =
                format!(r#"{{"sessions":{{"x":{{"favori":true,"disposition":{junk},"ratio":{junk}}}}}}}"#);
            let (m, _, _) = Meta::from_json_counted(doc.as_bytes());
            let x = m.get("x");
            assert!(x.ratio.is_none_or(|r| (MIN_SPLIT_RATIO..=MAX_SPLIT_RATIO).contains(&r)));
        }
        // `set_layout` : ratio hors bornes ou non fini refusé (champ ignoré).
        let mut mm = Meta::default();
        for r in [f32::NAN, f32::INFINITY, -0.5, 2.0] {
            mm.set_layout("z", Some(Disposition::Cote), Some(r)).unwrap();
            assert!(mm.get("z").ratio.is_none());
        }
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
        // Types inattendus dans une entrée → CETTE entrée écartée et comptée, les
        // autres conservées (V4 H : lecture entrée par entrée ; avant : tout le
        // fichier en quarantaine).
        std::fs::write(&p, br#"{"sessions":{"a":{"favori":"oui"},"b":{"favori":true}}}"#).unwrap();
        let (l, w) = Meta::load(&p);
        assert_eq!(l.len(), 1);
        assert!(l.get("b").favori);
        assert!(w.unwrap().contains("1 entrée"));
        // V4 J : `version` d'un type inattendu : toléré.
        std::fs::write(&p, br#"{"version":"1","sessions":{"b":{"favori":true}}}"#).unwrap();
        assert!(Meta::load(&p).0.get("b").favori);
        // Structure illisible → quarantaine (inchangé).
        std::fs::write(&p, br#"{"sessions":["a"]}"#).unwrap();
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
