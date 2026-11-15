//! Raccourcis clavier personnalisables (V2-F3), fenêtre seulement (aucun
//! raccourci global, pas de `RegisterHotKey` pour déclencher).
//!
//! - Représentation canonique `Ctrl+Alt+Maj+Win+<Touche>` ⇄ `Combo`.
//! - Conflits : (1) déjà assigné, (2) raccourci fixe de l'application,
//!   (3) combinaison qui produit un caractère, (4) réservé par Windows ou un
//!   autre programme (sonde fournie par l'appelant, voir `platform::hotkey`).
//! - Déclenchement : dans un terminal ou un champ de saisie, seules les
//!   combinaisons avec Ctrl (hors AltGr = Ctrl+Alt) ou une touche F.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::appfile;
use crate::limits::{MAX_APP_FILE_BYTES, MAX_SHORTCUTS};
use crate::ports::FileReplacer;

/// Touche non modificatrice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    /// Caractère imprimable (lettres en majuscule).
    Char(char),
    /// F1 à F24.
    F(u8),
    Tab,
    Escape,
    Enter,
    Space,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
}

const NAMED: [(Key, &str); 16] = [
    (Key::Tab, "Tab"),
    (Key::Escape, "Échap"),
    (Key::Enter, "Entrée"),
    (Key::Space, "Espace"),
    (Key::Backspace, "Retour"),
    (Key::Delete, "Suppr"),
    (Key::Insert, "Inser"),
    (Key::Home, "Début"),
    (Key::End, "Fin"),
    (Key::PageUp, "PgPréc"),
    (Key::PageDown, "PgSuiv"),
    (Key::Up, "Haut"),
    (Key::Down, "Bas"),
    (Key::Left, "Gauche"),
    (Key::Right, "Droite"),
    (Key::Char('+'), "Plus"),
];

/// Combinaison (modificateurs + une touche non modificatrice).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: Key,
}

impl Combo {
    pub const fn new(ctrl: bool, alt: bool, shift: bool, key: Key) -> Self {
        Self { ctrl, alt, shift, win: false, key }
    }

    pub fn is_f_key(&self) -> bool {
        matches!(self.key, Key::F(_))
    }

    /// AltGr (claviers AZERTY…) = Ctrl+Alt sous Windows.
    pub fn is_altgr(&self) -> bool {
        self.ctrl && self.alt && !self.win
    }

    /// La combinaison produit-elle un caractère saisi (touche seule, Maj+touche,
    /// Ctrl+Alt+touche = AltGr) ? Les touches F et la navigation ne saisissent rien.
    pub fn produces_input(&self) -> bool {
        let typing_key =
            matches!(self.key, Key::Char(_) | Key::Space | Key::Tab | Key::Enter | Key::Backspace);
        if !typing_key || self.win {
            return false;
        }
        (!self.ctrl && !self.alt) || self.is_altgr()
    }

    /// Règle de déclenchement d'un raccourci ASSIGNÉ.
    pub fn should_trigger(&self, in_text_context: bool) -> bool {
        if !in_text_context {
            return true;
        }
        self.is_f_key() || (self.ctrl && !self.is_altgr())
    }

    /// Analyse la forme canonique (casse ignorée pour les noms).
    pub fn parse(text: &str) -> Result<Combo, String> {
        let text = text.trim();
        if text.is_empty() || text.len() > 64 {
            return Err("raccourci vide ou trop long".into());
        }
        // `Ctrl++` : la touche « + » écrite telle quelle.
        let (mods_part, key_part) = match text.strip_suffix("++") {
            Some(m) => (m, "+"),
            None => match text.rsplit_once('+') {
                Some((m, k)) => (m, k),
                None => ("", text),
            },
        };
        let mut c = Combo { ctrl: false, alt: false, shift: false, win: false, key: Key::Escape };
        if !mods_part.is_empty() {
            for m in mods_part.split('+') {
                let slot = match m.trim().to_lowercase().as_str() {
                    "ctrl" => &mut c.ctrl,
                    "alt" => &mut c.alt,
                    "maj" | "shift" => &mut c.shift,
                    "win" => &mut c.win,
                    other => return Err(format!("modificateur inconnu « {other} »")),
                };
                if *slot {
                    return Err("modificateur répété".into());
                }
                *slot = true;
            }
        }
        c.key = parse_key(key_part.trim())?;
        Ok(c)
    }

    /// Combinaison à partir d'un évènement clavier Slint (`None` : modificateur seul ou touche ignorée).
    pub fn from_slint(text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<Combo> {
        let mut it = text.chars();
        let ch = it.next()?;
        if it.next().is_some() {
            return None;
        }
        let (key, shift) = match ch {
            '\t' => (Key::Tab, shift),
            '\u{19}' => (Key::Tab, true), // Maj+Tab (« backtab »)
            '\u{1b}' => (Key::Escape, shift),
            '\n' | '\r' => (Key::Enter, shift),
            ' ' => (Key::Space, shift),
            '\u{8}' => (Key::Backspace, shift),
            '\u{7f}' => (Key::Delete, shift),
            '\u{F700}' => (Key::Up, shift),
            '\u{F701}' => (Key::Down, shift),
            '\u{F702}' => (Key::Left, shift),
            '\u{F703}' => (Key::Right, shift),
            '\u{F727}' => (Key::Insert, shift),
            '\u{F729}' => (Key::Home, shift),
            '\u{F72B}' => (Key::End, shift),
            '\u{F72C}' => (Key::PageUp, shift),
            '\u{F72D}' => (Key::PageDown, shift),
            c if ('\u{F704}'..='\u{F71B}').contains(&c) => {
                let n = u32::from(c).saturating_sub(0xF704).saturating_add(1);
                (Key::F(u8::try_from(n).ok()?), shift)
            }
            // Autres touches spéciales (modificateurs seuls, etc.) : ignorées.
            c if ('\u{F700}'..='\u{F8FF}').contains(&c) => return None,
            // Ctrl+lettre peut arriver comme caractère de contrôle 1..26.
            c if (c as u32) >= 1 && (c as u32) <= 26 && ctrl => (
                Key::Char(char::from(b'A'.saturating_add(u8::try_from(c as u32).ok()?.saturating_sub(1)))),
                shift,
            ),
            c if c.is_control() => return None,
            c => (Key::Char(c.to_uppercase().next().unwrap_or(c)), shift),
        };
        Some(Combo { ctrl, alt, shift, win, key })
    }
}

fn parse_key(k: &str) -> Result<Key, String> {
    if k.is_empty() {
        return Err("touche manquante (au moins une touche non modificatrice)".into());
    }
    for (key, name) in NAMED {
        if name.eq_ignore_ascii_case(k) || name.to_lowercase() == k.to_lowercase() {
            return Ok(key);
        }
    }
    let lower = k.to_lowercase();
    if lower == "esc" || lower == "echap" {
        return Ok(Key::Escape);
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        if (1..=24).contains(&n) {
            return Ok(Key::F(n));
        }
        return Err("touche F1 à F24".into());
    }
    let mut it = k.chars();
    match (it.next(), it.next()) {
        (Some(c), None) if !c.is_control() && !c.is_whitespace() => {
            Ok(Key::Char(c.to_uppercase().next().unwrap_or(c)))
        }
        _ => Err(format!("touche inconnue « {k} »")),
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((_, n)) = NAMED.iter().find(|(k, _)| k == self) {
            return f.write_str(n);
        }
        match self {
            Key::F(n) => write!(f, "F{n}"),
            Key::Char(c) => write!(f, "{c}"),
            _ => f.write_str("?"),
        }
    }
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Maj+"), (self.win, "Win+")]
        {
            if on {
                f.write_str(name)?;
            }
        }
        write!(f, "{}", self.key)
    }
}

/// Commandes internes assignables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Command {
    #[serde(rename = "verrouiller")]
    LockNow,
    #[serde(rename = "actualiser-statuts")]
    RefreshStatuses,
    #[serde(rename = "nouvelle-session")]
    NewSession,
    #[serde(rename = "connecter")]
    Connect,
    #[serde(rename = "ouvrir-sftp")]
    OpenSftp,
}

impl Command {
    pub const ALL: [Command; 5] = [
        Command::LockNow,
        Command::RefreshStatuses,
        Command::NewSession,
        Command::Connect,
        Command::OpenSftp,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Command::LockNow => "Verrouiller maintenant",
            Command::RefreshStatuses => "Actualiser les statuts",
            Command::NewSession => "Nouvelle session",
            Command::Connect => "Connecter (session sélectionnée)",
            Command::OpenSftp => "Ouvrir SFTP (session sélectionnée)",
        }
    }
}

/// Propriétaire d'un raccourci assigné.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Owner {
    Command(Command),
    Action(u64),
}

/// Portée d'un raccourci fixe de la V1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedScope {
    /// Partout (onglets, disposition) : bloquant.
    Global,
    /// Dans un terminal : bloquant (le terminal a priorité).
    Terminal,
    /// Dans la vue Fichiers seulement : avertissement.
    Files,
}

/// Raccourcis fixes de la V1 (prioritaires).
pub fn fixed_shortcuts() -> Vec<(Combo, &'static str, FixedScope)> {
    use FixedScope::*;
    use Key::*;
    vec![
        (Combo::new(true, false, true, Char('T')), "nouveau terminal", Global),
        (Combo::new(true, false, true, Char('W')), "fermer l'onglet", Global),
        (Combo::new(true, false, false, Tab), "onglet suivant", Global),
        (Combo::new(true, false, true, Tab), "onglet précédent", Global),
        (Combo::new(true, false, true, Char('D')), "côte à côte", Global),
        (Combo::new(true, false, true, Char('P')), "palette de commandes", Global),
        (Combo::new(true, false, true, Char('C')), "copier (terminal)", Terminal),
        (Combo::new(true, false, true, Char('V')), "coller (terminal)", Terminal),
        (Combo::new(false, false, true, Insert), "coller (terminal)", Terminal),
        (Combo::new(false, false, false, F(2)), "renommer (Fichiers)", Files),
        (Combo::new(false, false, false, F(5)), "copier (Fichiers)", Files),
        (Combo::new(false, false, false, F(6)), "déplacer (Fichiers)", Files),
        (Combo::new(false, false, false, F(7)), "nouveau dossier (Fichiers)", Files),
        (Combo::new(false, false, false, F(8)), "supprimer (Fichiers)", Files),
        (Combo::new(false, false, false, Delete), "supprimer (Fichiers)", Files),
        (Combo::new(false, true, false, Enter), "propriétés (Fichiers)", Files),
        (Combo::new(true, true, false, Char('H')), "fichiers cachés (Fichiers)", Files),
        (Combo::new(true, false, false, Char('A')), "tout sélectionner (Fichiers)", Files),
        (Combo::new(true, false, false, Char('R')), "actualiser (Fichiers)", Files),
    ]
}

/// Conflit détecté pour une assignation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conflict {
    /// (1) Déjà assigné ailleurs : proposer « Réaffecter ».
    Assigned(Owner),
    /// (2) Raccourci fixe de l'application.
    Fixed { what: &'static str, scope: FixedScope },
    /// (3) Produit un caractère : ne se déclenchera pas dans un terminal ou un champ.
    ProducesInput,
    /// (4) Réservé par Windows ou un autre programme (sonde).
    System,
}

impl Conflict {
    /// Bloquant : l'assignation est refusée telle quelle (« Réaffecter » pour 1).
    pub fn is_blocking(&self) -> bool {
        match self {
            Conflict::Assigned(_) => true,
            Conflict::Fixed { scope, .. } => *scope != FixedScope::Files,
            Conflict::ProducesInput | Conflict::System => false,
        }
    }

    pub fn explain(&self, owner_name: impl Fn(Owner) -> String) -> String {
        match self {
            Conflict::Assigned(o) => format!("Déjà assigné à « {} ».", owner_name(*o)),
            Conflict::Fixed { what, scope: FixedScope::Files } => {
                format!("Raccourci fixe de la vue Fichiers ({what}) : il y garde son rôle.")
            }
            Conflict::Fixed { what, .. } => format!("Raccourci fixe de l'application ({what}) : prioritaire."),
            Conflict::ProducesInput => {
                "Cette combinaison produit un caractère : elle ne se déclenchera pas dans un terminal ou un champ de saisie.".into()
            }
            Conflict::System => "Combinaison réservée par Windows ou par un autre programme.".into(),
        }
    }
}

/// Classe les conflits d'une assignation `combo` pour `me`. `os_free` : résultat
/// de la sonde système (`Some(false)` = réservée), `None` si non sondée.
pub fn classify(
    combo: &Combo,
    assigned: &[(Owner, Combo)],
    me: Owner,
    os_free: Option<bool>,
) -> Vec<Conflict> {
    let mut out = Vec::new();
    for (o, c) in assigned {
        if *o != me && c == combo {
            out.push(Conflict::Assigned(*o));
        }
    }
    for (c, what, scope) in fixed_shortcuts() {
        if c == *combo {
            out.push(Conflict::Fixed { what, scope });
        }
    }
    if combo.produces_input() {
        out.push(Conflict::ProducesInput);
    }
    if os_free == Some(false) {
        out.push(Conflict::System);
    }
    out
}

/// Raccourci fixe (prioritaire) correspondant à `combo` dans le contexte donné.
pub fn fixed_in_context(combo: &Combo, in_terminal: bool, in_files: bool) -> bool {
    fixed_shortcuts().iter().any(|(c, _, scope)| {
        c == combo
            && match scope {
                FixedScope::Global => true,
                FixedScope::Terminal => in_terminal,
                FixedScope::Files => in_files,
            }
    })
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct RawFile {
    version: u32,
    raccourcis: BTreeMap<String, String>,
}

/// Raccourcis des commandes internes (`raccourcis.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bindings {
    pub map: BTreeMap<Command, Combo>,
}

impl Default for Bindings {
    fn default() -> Self {
        let mut map = BTreeMap::new();
        map.insert(Command::RefreshStatuses, Combo::new(false, false, false, Key::F(5)));
        Self { map }
    }
}

impl Bindings {
    /// Charge ; entrées invalides écartées (message). Absent → défauts.
    pub fn load(path: &Path) -> (Bindings, Option<String>) {
        if !path.exists() {
            return (Bindings::default(), None);
        }
        let l = appfile::load_json_tolerant::<RawFile>(path, MAX_APP_FILE_BYTES);
        let mut warning = l.warning;
        let mut map = BTreeMap::new();
        let mut rejected = 0usize;
        for (k, v) in l.value.raccourcis.iter().take(MAX_SHORTCUTS) {
            let cmd = serde_json::from_value::<Command>(serde_json::Value::String(k.clone()));
            match (cmd, Combo::parse(v)) {
                (Ok(c), Ok(combo)) => {
                    map.insert(c, combo);
                }
                _ if v.trim().is_empty() => {}
                _ => rejected = rejected.saturating_add(1),
            }
        }
        rejected = rejected.saturating_add(l.value.raccourcis.len().saturating_sub(MAX_SHORTCUTS));
        if rejected > 0 && warning.is_none() {
            warning = Some(format!("raccourcis.json : {rejected} raccourci(s) invalide(s) ignoré(s)."));
        }
        (Bindings { map }, warning)
    }

    pub fn to_json(&self) -> Vec<u8> {
        let mut raw = RawFile { version: 1, raccourcis: BTreeMap::new() };
        for c in Command::ALL {
            let key =
                serde_json::to_value(c).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
            raw.raccourcis.insert(key, self.map.get(&c).map(ToString::to_string).unwrap_or_default());
        }
        serde_json::to_vec_pretty(&raw).unwrap_or_default()
    }

    pub fn save(&self, path: &Path, replacer: &dyn FileReplacer) -> io::Result<()> {
        appfile::write_atomic(path, &self.to_json(), replacer)
    }
}

/// Revérifie un ensemble d'assignations (au chargement) : les conflits
/// bloquants (doublon, fixe global/terminal, texte invalide) sont vidés.
/// Renvoie les propriétaires vidés avec la raison.
pub fn recheck(assigned: &mut Vec<(Owner, Combo)>) -> Vec<(Owner, String)> {
    let mut cleared = Vec::new();
    let mut kept: Vec<(Owner, Combo)> = Vec::new();
    for (o, c) in assigned.drain(..) {
        let conflicts = classify(&c, &kept, o, None);
        if let Some(b) = conflicts.iter().find(|x| x.is_blocking()) {
            let why = match b {
                Conflict::Assigned(_) => format!("{c} : déjà utilisé"),
                Conflict::Fixed { what, .. } => format!("{c} : raccourci fixe ({what})"),
                _ => format!("{c} : conflit"),
            };
            cleared.push((o, why));
        } else {
            kept.push((o, c));
        }
    }
    *assigned = kept;
    cleared
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RenameReplacer;
    use crate::testutil::{Rng, TempDir};

    #[test]
    fn text_roundtrip() {
        for s in [
            "A",
            "F1",
            "F12",
            "F13",
            "F24",
            "Ctrl+Alt+F5",
            "Ctrl+Alt+Maj+Win+K",
            "Win+E",
            "Maj+Tab",
            "Échap",
            "Ctrl+Entrée",
            "Alt+Espace",
            "Ctrl+Plus",
            "Ctrl+Suppr",
            "PgPréc",
            "Ctrl+É",
            "Ctrl+1",
        ] {
            let c = Combo::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"));
            assert_eq!(c.to_string(), s, "{s}");
        }
        // Ordre et casse normalisés.
        assert_eq!(Combo::parse("maj+ctrl+a").unwrap().to_string(), "Ctrl+Maj+A");
        assert_eq!(Combo::parse("Shift+Esc").unwrap().to_string(), "Maj+Échap");
        assert_eq!(Combo::parse("Ctrl++").unwrap().to_string(), "Ctrl+Plus");
        for bad in ["", "Ctrl+", "Ctrl+Alt", "Ctrl+Ctrl+A", "F25", "F0", "Hyper+A", "AB", &"x".repeat(80)] {
            assert!(Combo::parse(bad).is_err(), "{bad}");
        }
        let mut rng = Rng::new(5);
        for _ in 0..500 {
            let s = String::from_utf8_lossy(&rng.texty(12, b"CtrlAltMajWin+F12abc")).into_owned();
            if let Ok(c) = Combo::parse(&s) {
                assert_eq!(Combo::parse(&c.to_string()), Ok(c));
            }
        }
    }

    #[test]
    fn from_slint_events() {
        let c = Combo::from_slint("\u{F708}", false, false, false, false).unwrap();
        assert_eq!(c.to_string(), "F5");
        assert_eq!(Combo::from_slint("\u{F71B}", false, false, false, false).unwrap().to_string(), "F24");
        assert_eq!(Combo::from_slint("a", true, true, false, false).unwrap().to_string(), "Ctrl+Alt+A");
        assert_eq!(Combo::from_slint("\u{1}", true, false, false, false).unwrap().to_string(), "Ctrl+A");
        assert_eq!(Combo::from_slint("\t", false, false, false, false).unwrap().to_string(), "Tab");
        assert_eq!(Combo::from_slint("\u{19}", false, false, true, false).unwrap().to_string(), "Maj+Tab");
        assert_eq!(Combo::from_slint("\u{1b}", false, false, false, false).unwrap().to_string(), "Échap");
        assert_eq!(Combo::from_slint("\n", false, false, false, false).unwrap().to_string(), "Entrée");
        assert_eq!(Combo::from_slint("e", false, false, false, true).unwrap().to_string(), "Win+E");
        // AltGr+é (AZERTY) : Ctrl+Alt+É.
        assert_eq!(Combo::from_slint("é", true, true, false, false).unwrap().to_string(), "Ctrl+Alt+É");
        // Modificateur seul / touches spéciales ignorées.
        assert!(Combo::from_slint("\u{F8FF}", true, false, false, false).is_none());
        assert!(Combo::from_slint("", true, false, false, false).is_none());
        assert!(Combo::from_slint("ab", false, false, false, false).is_none());
    }

    #[test]
    fn conflict_classification() {
        let p = |s: &str| Combo::parse(s).unwrap();
        let a1 = Owner::Action(1);
        let assigned = vec![(Owner::Command(Command::LockNow), p("Ctrl+Alt+L")), (a1, p("Ctrl+F9"))];
        // (1) déjà assigné, bloquant ; pas de conflit avec soi-même.
        let c = classify(&p("Ctrl+F9"), &assigned, Owner::Command(Command::NewSession), Some(true));
        assert_eq!(c, vec![Conflict::Assigned(a1)]);
        assert!(c[0].is_blocking());
        assert!(classify(&p("Ctrl+F9"), &assigned, a1, None).is_empty());
        // (2) fixe global / terminal bloquant ; Fichiers : avertissement.
        let c = classify(&p("Ctrl+Maj+T"), &[], a1, None);
        assert!(matches!(c[0], Conflict::Fixed { scope: FixedScope::Global, .. }) && c[0].is_blocking());
        // V4 G : Ctrl+Maj+P (palette) est un fixe global : assignation refusée.
        let c = classify(&p("Ctrl+Maj+P"), &[], a1, None);
        assert!(matches!(c[0], Conflict::Fixed { scope: FixedScope::Global, .. }) && c[0].is_blocking());
        let c = classify(&p("Ctrl+Maj+C"), &[], a1, None);
        assert!(c.iter().any(|x| matches!(x, Conflict::Fixed { scope: FixedScope::Terminal, .. })));
        let c = classify(&p("F5"), &[], a1, None);
        assert_eq!(c.len(), 1);
        assert!(!c[0].is_blocking());
        // (3) produit un caractère : touche seule, Maj+touche, AltGr.
        for s in ["A", "Maj+A", "Ctrl+Alt+É", "Tab", "Espace", "Entrée"] {
            let c = classify(&p(s), &[], a1, None);
            assert!(c.contains(&Conflict::ProducesInput), "{s}");
        }
        for s in ["Ctrl+A", "F9", "Alt+F4", "Win+E", "Ctrl+Maj+K", "Échap", "Haut"] {
            assert!(!classify(&p(s), &[], a1, None).contains(&Conflict::ProducesInput), "{s}");
        }
        // (4) sonde système.
        assert_eq!(classify(&p("Ctrl+Alt+Maj+F11"), &[], a1, Some(false)), vec![Conflict::System]);
        assert!(!Conflict::System.is_blocking());
    }

    #[test]
    fn trigger_rule_and_priority() {
        let p = |s: &str| Combo::parse(s).unwrap();
        // Hors terminal/champ : tout se déclenche.
        for s in ["A", "Maj+A", "Alt+K", "Ctrl+Alt+É", "F3"] {
            assert!(p(s).should_trigger(false), "{s}");
        }
        // Dans un terminal ou un champ : Ctrl (hors AltGr) ou touche F seulement.
        for s in ["Ctrl+K", "Ctrl+Maj+K", "F3", "Alt+F3", "Ctrl+Alt+F3", "Ctrl+Win+K"] {
            assert!(p(s).should_trigger(true), "{s}");
        }
        for s in ["A", "Maj+A", "Alt+K", "Ctrl+Alt+K", "Échap", "Tab"] {
            assert!(!p(s).should_trigger(true), "{s}");
        }
        // Les fixes gardent la priorité selon le contexte.
        assert!(fixed_in_context(&p("Ctrl+Maj+T"), false, false));
        assert!(fixed_in_context(&p("Ctrl+Maj+C"), true, false));
        assert!(!fixed_in_context(&p("Ctrl+Maj+C"), false, true));
        assert!(fixed_in_context(&p("F5"), false, true));
        assert!(!fixed_in_context(&p("F5"), true, false));
    }

    #[test]
    fn bindings_file_and_recheck() {
        let d = TempDir::new("shortcuts");
        let path = d.path().join("raccourcis.json");
        let (b, w) = Bindings::load(&path);
        assert!(w.is_none());
        assert_eq!(b.map.get(&Command::RefreshStatuses).unwrap().to_string(), "F5");
        let mut b = Bindings::default();
        b.map.insert(Command::LockNow, Combo::parse("Ctrl+Alt+L").unwrap());
        b.save(&path, &RenameReplacer).unwrap();
        assert_eq!(Bindings::load(&path).0, b);
        std::fs::write(
            &path,
            r#"{"raccourcis":{"verrouiller":"Ctrl+Hyper+L","inconnu":"F3","connecter":"F4"}}"#,
        )
        .unwrap();
        let (b, w) = Bindings::load(&path);
        assert_eq!(b.map.len(), 1);
        assert!(w.unwrap().contains("2 raccourci"));
        // Revérification : doublon et fixe global vidés, le reste gardé.
        let p = |s: &str| Combo::parse(s).unwrap();
        let mut v = vec![
            (Owner::Command(Command::LockNow), p("Ctrl+F9")),
            (Owner::Action(1), p("Ctrl+F9")),
            (Owner::Action(2), p("Ctrl+Maj+W")),
            (Owner::Action(3), p("F5")),
        ];
        let cleared = recheck(&mut v);
        assert_eq!(cleared.len(), 2);
        assert_eq!(v.len(), 2);
        assert!(cleared.iter().any(|(o, _)| *o == Owner::Action(1)));
        assert!(cleared.iter().any(|(o, _)| *o == Owner::Action(2)));
    }
}
