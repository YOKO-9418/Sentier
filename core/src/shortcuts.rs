//! Raccourcis clavier personnalisables (V2-F3), fenêtre seulement (aucun
//! raccourci global, pas de `RegisterHotKey` pour déclencher).
//!
//! - Représentation canonique `Ctrl+Alt+Maj+Win+<Touche>` ⇄ `Combo`.
//! - Conflits : (1) déjà assigné, (2) raccourci fixe de l'application,
//!   (3) combinaison qui produit un caractère, (4) réservé par Windows ou un
//!   autre programme (sonde fournie par l'appelant, voir `platform::hotkey`).
//! - Déclenchement : dans un terminal ou un champ de saisie, seules les
//!   combinaisons avec Ctrl (hors AltGr = Ctrl+Alt) ou une touche F.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::appfile;
use crate::display::tr;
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

/// 7.1.5 : ce qu'une frappe désigne, sans rien du codage de l'interface qui la
/// livre (traduction à la frontière : `app/src/slint_keys.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pressed<'a> {
    /// Touche sans caractère propre : navigation, F1 à F24, Tab, Échap, Entrée,
    /// Retour arrière, Suppr, Inser.
    Named(Key),
    /// Maj+Tab, livrée comme une touche à part.
    BackTab,
    /// Touche de modificateur SEULE (Ctrl droit compris) : ne déclenche ni
    /// n'envoie jamais rien.
    Modifier,
    /// Touche sans signification pour l'application : ignorée.
    Unknown,
    /// Un caractère, tel que livré (casse gardée ; Ctrl+lettre parfois déjà sous
    /// forme de caractère de contrôle).
    Char(char),
    /// Texte composé (touches mortes, IME).
    Text(&'a str),
}

/// 7.1.5 : une frappe et les modificateurs tenus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPress<'a> {
    pub key: Pressed<'a>,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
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

/// V5.2 : noms ANGLAIS (affichage en anglais, et acceptés à la saisie et au
/// chargement). La forme ENREGISTRÉE reste la française (`NAMED`, `Display`).
const NAMED_EN: [(Key, &str); 16] = [
    (Key::Tab, "Tab"),
    (Key::Escape, "Esc"),
    (Key::Enter, "Enter"),
    (Key::Space, "Space"),
    (Key::Backspace, "Backspace"),
    (Key::Delete, "Del"),
    (Key::Insert, "Ins"),
    (Key::Home, "Home"),
    (Key::End, "End"),
    (Key::PageUp, "PgUp"),
    (Key::PageDown, "PgDn"),
    (Key::Up, "Up"),
    (Key::Down, "Down"),
    (Key::Left, "Left"),
    (Key::Right, "Right"),
    (Key::Char('+'), "Plus"),
];

/// V5.2 : autres écritures acceptées à la saisie (ASCII sans accents, formes longues).
const ALIASES: [(Key, &str); 10] = [
    (Key::Escape, "echap"),
    (Key::Escape, "escape"),
    (Key::Enter, "entree"),
    (Key::Delete, "delete"),
    (Key::Insert, "insert"),
    (Key::Home, "debut"),
    (Key::PageUp, "pgprec"),
    (Key::PageUp, "pageup"),
    (Key::PageDown, "pagedown"),
    (Key::Backspace, "retour arriere"),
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
            return Err(
                crate::display::tr("raccourci vide ou trop long", "shortcut empty or too long").into()
            );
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
                    other => {
                        return Err(crate::tr_fmt!(
                            "modificateur inconnu « {other} »",
                            "unknown modifier “{other}”"
                        ))
                    }
                };
                if *slot {
                    return Err(crate::display::tr("modificateur répété", "repeated modifier").into());
                }
                *slot = true;
            }
        }
        c.key = parse_key(key_part.trim())?;
        Ok(c)
    }

    /// Combinaison d'une frappe (`None` : modificateur seul, texte composé ou
    /// touche ignorée).
    pub fn from_press(p: &KeyPress<'_>) -> Option<Combo> {
        let (key, shift) = match p.key {
            Pressed::Named(k) => (k, p.shift),
            Pressed::BackTab => (Key::Tab, true),
            // V7 : modificateur seul : jamais une combinaison (avant : Ctrl tenu
            // puis Maj était lu « Ctrl+Maj+P »).
            Pressed::Modifier | Pressed::Unknown | Pressed::Text(_) => return None,
            Pressed::Char('\r') => (Key::Enter, p.shift),
            Pressed::Char(' ') => (Key::Space, p.shift),
            // Ctrl+lettre peut arriver comme caractère de contrôle 1..26.
            Pressed::Char(c @ '\u{1}'..='\u{1a}') if p.ctrl => {
                let n = u8::try_from(u32::from(c)).ok()?;
                (Key::Char(char::from(b'A'.saturating_add(n.saturating_sub(1)))), p.shift)
            }
            Pressed::Char(c) if c.is_control() => return None,
            Pressed::Char(c) => (Key::Char(c.to_uppercase().next().unwrap_or(c)), p.shift),
        };
        Some(Combo { ctrl: p.ctrl, alt: p.alt, shift, win: p.win, key })
    }
}

fn parse_key(k: &str) -> Result<Key, String> {
    if k.is_empty() {
        return Err(crate::display::tr(
            "touche manquante (au moins une touche non modificatrice)",
            "missing key (at least one non-modifier key)",
        )
        .into());
    }
    // V5.2 : noms français (accents compris), anglais et écritures ASCII sans
    // accents, casse ignorée : tous désignent la MÊME touche.
    let lower = k.to_lowercase();
    for (key, name) in NAMED.iter().chain(NAMED_EN.iter()).chain(ALIASES.iter()) {
        if name.to_lowercase() == lower {
            return Ok(*key);
        }
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        if (1..=24).contains(&n) {
            return Ok(Key::F(n));
        }
        return Err(crate::display::tr("touche F1 à F24", "F1 to F24 key").into());
    }
    let mut it = k.chars();
    match (it.next(), it.next()) {
        (Some(c), None) if !c.is_control() && !c.is_whitespace() => {
            Ok(Key::Char(c.to_uppercase().next().unwrap_or(c)))
        }
        _ => Err(crate::tr_fmt!("touche inconnue « {k} »", "unknown key “{k}”")),
    }
}

impl Key {
    /// V5.2 : nom AFFICHÉ dans la langue donnée (la forme enregistrée reste `Display`).
    pub fn label(&self, lang: crate::display::Lang) -> String {
        if lang == crate::display::Lang::EnUs {
            if let Some((_, n)) = NAMED_EN.iter().find(|(k, _)| k == self) {
                return (*n).to_owned();
            }
        }
        self.to_string()
    }
}

impl Combo {
    /// V5.2 : combinaison AFFICHÉE dans la langue donnée (« Ctrl+Shift+Enter »
    /// en anglais) ; la forme ENREGISTRÉE reste `Display` (« Ctrl+Maj+Entrée »).
    pub fn label(&self, lang: crate::display::Lang) -> String {
        let shift = match lang {
            crate::display::Lang::Fr => "Maj+",
            crate::display::Lang::EnUs => "Shift+",
        };
        let mut s = String::new();
        for (on, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, shift), (self.win, "Win+")]
        {
            if on {
                s.push_str(name);
            }
        }
        s.push_str(&self.key.label(lang));
        s
    }

    /// V5.2 : combinaison affichée dans la langue courante.
    pub fn display_label(&self) -> String {
        self.label(crate::display::lang())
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
    /// V7 : plein écran (bascule ; F11 par défaut ; jamais enregistré).
    #[serde(rename = "plein-ecran")]
    ToggleFullscreen,
    /// V7 : mode épuré (bascule ; Ctrl+Maj+F11 par défaut, choix de
    /// l'utilisateur ; jamais enregistré) : seules les sessions (consoles CLI
    /// et vues Fichiers GUI, avec leurs onglets) restent affichées, en plein
    /// écran (un seul raccourci pour tout) ; la sortie rétablit l'état d'avant.
    #[serde(rename = "mode-epure")]
    ToggleCleanView,
    /// V7 F : session suivante / précédente : UN ordre unique des sessions
    /// (onglets de console ET vues Fichiers), dans l'ordre d'affichage
    /// (groupe 1 puis groupe 2 en côte à côte), avec bouclage. Ctrl+Tab et
    /// Ctrl+Maj+Tab par défaut (raccourcis FIXES « onglet suivant/précédent »
    /// du groupe actif jusqu'à la V6.1).
    #[serde(rename = "session-suivante")]
    NextSession,
    #[serde(rename = "session-precedente")]
    PrevSession,
    /// V7 F : aller à la session N (1 à 9) de cet ordre ; Ctrl+F1 à Ctrl+F9
    /// par défaut (choix de l'utilisateur : Ctrl+Alt+chiffre = AltGr).
    #[serde(rename = "session-1")]
    GoSession1,
    #[serde(rename = "session-2")]
    GoSession2,
    #[serde(rename = "session-3")]
    GoSession3,
    #[serde(rename = "session-4")]
    GoSession4,
    #[serde(rename = "session-5")]
    GoSession5,
    #[serde(rename = "session-6")]
    GoSession6,
    #[serde(rename = "session-7")]
    GoSession7,
    #[serde(rename = "session-8")]
    GoSession8,
    #[serde(rename = "session-9")]
    GoSession9,
    /// V7 F : pour la connexion de la session active, bascule entre sa
    /// console (CLI) et sa vue Fichiers (GUI) ; Ctrl+Maj+F par défaut.
    #[serde(rename = "console-fichiers")]
    ToggleConsoleFiles,
}

impl Command {
    pub const ALL: [Command; 19] = [
        Command::LockNow,
        Command::RefreshStatuses,
        Command::NewSession,
        Command::Connect,
        Command::OpenSftp,
        Command::ToggleFullscreen,
        Command::ToggleCleanView,
        Command::NextSession,
        Command::PrevSession,
        Command::GoSession1,
        Command::GoSession2,
        Command::GoSession3,
        Command::GoSession4,
        Command::GoSession5,
        Command::GoSession6,
        Command::GoSession7,
        Command::GoSession8,
        Command::GoSession9,
        Command::ToggleConsoleFiles,
    ];

    /// V7 F : commande « aller à la session `n` » (1 à 9 ; `None` sinon).
    pub fn go_session(n: usize) -> Option<Command> {
        Command::ALL.iter().copied().find(|c| c.session_number() == Some(n))
    }

    /// V7 F : rang (1 à 9) d'une commande « aller à la session N ».
    pub fn session_number(self) -> Option<usize> {
        Some(match self {
            Command::GoSession1 => 1,
            Command::GoSession2 => 2,
            Command::GoSession3 => 3,
            Command::GoSession4 => 4,
            Command::GoSession5 => 5,
            Command::GoSession6 => 6,
            Command::GoSession7 => 7,
            Command::GoSession8 => 8,
            Command::GoSession9 => 9,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Command::LockNow => tr("Verrouiller maintenant", "Lock now"),
            Command::RefreshStatuses => tr("Actualiser les statuts", "Refresh statuses"),
            Command::NewSession => tr("Nouvelle session", "New session"),
            Command::Connect => tr("Connecter (session sélectionnée)", "Connect (selected session)"),
            Command::OpenSftp => tr("Ouvrir SFTP (session sélectionnée)", "Open SFTP (selected session)"),
            Command::ToggleFullscreen => tr("Plein écran (activer / quitter)", "Full screen (enter / leave)"),
            Command::ToggleCleanView => tr(
                "Mode épuré : plein écran, sessions seules (activer / quitter)",
                "Clean view: full screen, sessions only (enter / leave)",
            ),
            Command::NextSession => tr("Session suivante", "Next session"),
            Command::PrevSession => tr("Session précédente", "Previous session"),
            Command::GoSession1 => tr("Aller à la session 1", "Go to session 1"),
            Command::GoSession2 => tr("Aller à la session 2", "Go to session 2"),
            Command::GoSession3 => tr("Aller à la session 3", "Go to session 3"),
            Command::GoSession4 => tr("Aller à la session 4", "Go to session 4"),
            Command::GoSession5 => tr("Aller à la session 5", "Go to session 5"),
            Command::GoSession6 => tr("Aller à la session 6", "Go to session 6"),
            Command::GoSession7 => tr("Aller à la session 7", "Go to session 7"),
            Command::GoSession8 => tr("Aller à la session 8", "Go to session 8"),
            Command::GoSession9 => tr("Aller à la session 9", "Go to session 9"),
            Command::ToggleConsoleFiles => tr(
                "Basculer console / Fichiers (connexion active)",
                "Switch console / Files (active connection)",
            ),
        }
    }

    /// Raccourci par défaut (V7 : appliqué aussi quand la clé est ABSENTE de
    /// `raccourcis.json` ; `""` = non assigné, choix de l'utilisateur).
    pub fn default_combo(self) -> Option<Combo> {
        match self {
            Command::RefreshStatuses => Some(Combo::new(false, false, false, Key::F(5))),
            Command::ToggleFullscreen => Some(Combo::new(false, false, false, Key::F(11))),
            Command::ToggleCleanView => Some(Combo::new(true, false, true, Key::F(11))),
            Command::NextSession => Some(Combo::new(true, false, false, Key::Tab)),
            Command::PrevSession => Some(Combo::new(true, false, true, Key::Tab)),
            Command::ToggleConsoleFiles => Some(Combo::new(true, false, true, Key::Char('F'))),
            Command::LockNow | Command::NewSession | Command::Connect | Command::OpenSftp => None,
            other => {
                let n = other.session_number()?;
                Some(Combo::new(true, false, false, Key::F(u8::try_from(n).ok()?)))
            }
        }
    }

    /// V7 : remarque affichée quand la commande est sélectionnée dans la
    /// fenêtre « Raccourcis » (touche consommée par Sentier, jamais envoyée
    /// au distant).
    pub fn note(self) -> Option<&'static str> {
        match self {
            Command::ToggleFullscreen => Some(tr(
                "Cette touche est consommée par Sentier, y compris dans un terminal : elle n'est plus envoyée aux programmes du distant (F11 par défaut). Échap ne quitte pas le plein écran. Le plein écran n'est pas enregistré : Sentier démarre toujours en fenêtre.",
                "This key is consumed by Sentier, including in a terminal: it is no longer sent to remote programs (F11 by default). Esc does not leave full screen. Full screen is not saved: Sentier always starts windowed.",
            )),
            Command::ToggleCleanView => Some(tr(
                "Un seul raccourci pour tout : plein écran ET seules les sessions (consoles et vues Fichiers, avec leurs onglets) ; menu, barre d'outils, liste des sessions, panneaux, barre d'actions, barre d'état et icônes masqués. Le même raccourci (Ctrl+Maj+F11 par défaut) ou la palette (Ctrl+Maj+P) rétablit tout comme avant. Touche consommée par Sentier, y compris dans un terminal. Non enregistré.",
                "One shortcut for everything: full screen AND only sessions (consoles and Files views, with their tabs); menu, toolbar, session list, panels, action bar, status bar and icons hidden. The same shortcut (Ctrl+Shift+F11 by default) or the palette (Ctrl+Shift+P) restores everything as before. Key consumed by Sentier, including in a terminal. Not saved.",
            )),
            Command::NextSession | Command::PrevSession => Some(tr(
                "Parcourt TOUTES les sessions (consoles et vues Fichiers) dans l'ordre des onglets, des deux groupes en côte à côte, avec bouclage ; le clavier suit la session choisie. Ctrl+Tab et Ctrl+Maj+Tab n'ont aucun encodage dans un terminal : rien n'est envoyé au distant. Dans les Réglages, Ctrl+Tab change d'onglet.",
                "Cycles through ALL sessions (consoles and Files views) in tab order, across both side-by-side groups, wrapping around; the keyboard follows the chosen session. Ctrl+Tab and Ctrl+Shift+Tab have no encoding in a terminal: nothing is sent to the remote. In Settings, Ctrl+Tab switches tabs.",
            )),
            Command::ToggleConsoleFiles => Some(tr(
                "Pour la connexion de la session active : passe de sa console à sa vue Fichiers et inversement ; ouvre l'autre vue si elle n'existe pas (connexion active seulement, jamais de nouvelle connexion). Ctrl+Maj+F par défaut : Ctrl+F reste envoyé au distant.",
                "For the connection of the active session: switches from its console to its Files view and back; opens the other view if missing (active connection only, never a new connection). Ctrl+Shift+F by default: Ctrl+F is still sent to the remote.",
            )),
            c if c.session_number().is_some() => Some(tr(
                "Session N dans l'ordre des onglets (consoles et vues Fichiers, groupe 1 puis groupe 2) ; sans effet s'il n'y a pas de session N. Ctrl+F1 à Ctrl+F9 par défaut : ces touches ne sont plus envoyées au distant (byobu les utilise : réassignez-les ou effacez-les ici si besoin).",
                "Session N in tab order (consoles and Files views, group 1 then group 2); no effect if there is no session N. Ctrl+F1 to Ctrl+F9 by default: these keys are no longer sent to the remote (byobu uses them: reassign or clear them here if needed).",
            )),
            _ => None,
        }
    }

    /// Identifiant stable enregistré (`raccourcis.json`).
    pub fn id(self) -> String {
        serde_json::to_value(self).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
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
        (Combo::new(true, false, true, Char('T')), tr("nouveau terminal", "new terminal"), Global),
        (Combo::new(true, false, true, Char('W')), tr("fermer l'onglet", "close tab"), Global),
        (Combo::new(true, false, true, Char('D')), tr("côte à côte", "side by side"), Global),
        (Combo::new(true, false, true, Char('P')), tr("palette de commandes", "command palette"), Global),
        (Combo::new(true, false, true, Char('C')), tr("copier (terminal)", "copy (terminal)"), Terminal),
        (Combo::new(true, false, true, Char('V')), tr("coller (terminal)", "paste (terminal)"), Terminal),
        (Combo::new(false, false, true, Insert), tr("coller (terminal)", "paste (terminal)"), Terminal),
        // 7.1.3 : Ctrl+V colle (ou part au distant si le réglage `ctrl_v_remote` le demande) :
        // le terminal a priorité dans les deux cas.
        (Combo::new(true, false, false, Char('V')), tr("coller (terminal)", "paste (terminal)"), Terminal),
        // V6 : taille du texte par défaut (zoom à la molette actif).
        (
            Combo::new(true, false, false, Char('0')),
            tr("taille du texte par défaut (terminal)", "reset text size (terminal)"),
            Terminal,
        ),
        (Combo::new(false, false, false, F(2)), tr("renommer (Fichiers)", "rename (Files)"), Files),
        (Combo::new(false, false, false, F(5)), tr("copier (Fichiers)", "copy (Files)"), Files),
        (Combo::new(false, false, false, F(6)), tr("déplacer (Fichiers)", "move (Files)"), Files),
        (
            Combo::new(false, false, false, F(7)),
            tr("nouveau dossier (Fichiers)", "new folder (Files)"),
            Files,
        ),
        (Combo::new(false, false, false, F(8)), tr("supprimer (Fichiers)", "delete (Files)"), Files),
        (Combo::new(false, false, false, Delete), tr("supprimer (Fichiers)", "delete (Files)"), Files),
        (Combo::new(false, true, false, Enter), tr("propriétés (Fichiers)", "properties (Files)"), Files),
        (
            Combo::new(true, true, false, Char('H')),
            tr("fichiers cachés (Fichiers)", "hidden files (Files)"),
            Files,
        ),
        (
            Combo::new(true, false, false, Char('A')),
            tr("tout sélectionner (Fichiers)", "select all (Files)"),
            Files,
        ),
        (Combo::new(true, false, false, Char('R')), tr("actualiser (Fichiers)", "refresh (Files)"), Files),
    ]
}

/// 7.1.3 : Ctrl+V SEUL (la lettre, ni Alt ni Maj) colle dans un terminal, comme
/// Ctrl+Maj+V. `to_remote` (réglage `ctrl_v_remote`, désactivé par défaut) le
/// rend au distant (^V, 0x16). Audit Ra-1 : JAMAIS la touche Ctrl droit seule
/// (`Pressed::Modifier`, livrée par Slint comme U+0016).
#[must_use]
pub fn ctrl_v_pastes(p: &KeyPress<'_>, to_remote: bool) -> bool {
    p.ctrl && !p.alt && !p.shift && !to_remote && matches!(p.key, Pressed::Char('v' | 'V'))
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
            Conflict::Assigned(o) => {
                let who = owner_name(*o);
                crate::tr_fmt!("Déjà assigné à « {who} ».", "Already assigned to “{who}”.")
            }
            Conflict::Fixed { what, scope: FixedScope::Files } => {
                crate::tr_fmt!(
                    "Raccourci fixe de la vue Fichiers ({what}) : il y garde son rôle.",
                    "Built-in shortcut of the Files view ({what}): it keeps its role there."
                )
            }
            Conflict::Fixed { what, .. } => crate::tr_fmt!(
                "Raccourci fixe de l'application ({what}) : prioritaire.",
                "Built-in application shortcut ({what}): takes priority."
            ),
            Conflict::ProducesInput => {
                tr(
                "Cette combinaison produit un caractère : elle ne se déclenchera pas dans un terminal ou un champ de saisie.",
                "This combination types a character: it will not trigger in a terminal or a text field.",
            )
            .into()
            }
            Conflict::System => {
                tr("Combinaison réservée par Windows ou par un autre programme.", "Combination reserved by Windows or by another program.").into()
            }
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
    /// V7 : commandes dont le raccourci vient du DÉFAUT (clé absente du
    /// fichier, ou fichier absent) : ce défaut s'efface devant une assignation
    /// de l'utilisateur (action ou autre commande), jamais l'inverse
    /// (`ActionsState::recheck_all`).
    pub defaulted: BTreeSet<Command>,
}

impl Default for Bindings {
    fn default() -> Self {
        Self::from_entries(std::iter::empty::<(String, String)>()).0
    }
}

impl Bindings {
    /// V7 : construction commune (fichier, import de sauvegarde) : entrée
    /// valide → assignée ; `""` → non assignée ; clé ABSENTE → défaut ;
    /// clé inconnue ou combinaison invalide → écartée (comptée). Au plus
    /// `MAX_SHORTCUTS` entrées examinées.
    pub fn from_entries<K: AsRef<str>, V: AsRef<str>>(
        entries: impl IntoIterator<Item = (K, V)>,
    ) -> (Bindings, usize) {
        let mut map = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let mut rejected = 0usize;
        let mut n = 0usize;
        for (k, v) in entries {
            n = n.saturating_add(1);
            if n > MAX_SHORTCUTS {
                rejected = rejected.saturating_add(1);
                continue;
            }
            let (k, v) = (k.as_ref(), v.as_ref());
            let cmd = serde_json::from_value::<Command>(serde_json::Value::String(k.to_owned()));
            match (cmd, Combo::parse(v)) {
                (Ok(c), Ok(combo)) => {
                    map.insert(c, combo);
                    seen.insert(c);
                }
                (Ok(c), Err(_)) if v.trim().is_empty() => {
                    seen.insert(c);
                }
                _ if v.trim().is_empty() => {}
                _ => rejected = rejected.saturating_add(1),
            }
        }
        let mut defaulted = BTreeSet::new();
        for c in Command::ALL {
            if !seen.contains(&c) {
                if let Some(d) = c.default_combo() {
                    map.insert(c, d);
                    defaulted.insert(c);
                }
            }
        }
        (Bindings { map, defaulted }, rejected)
    }

    /// Charge ; entrées invalides écartées (message). Absent → défauts ;
    /// V7 : clé absente → défaut de cette commande.
    pub fn load(path: &Path) -> (Bindings, Option<String>) {
        if !path.exists() {
            return (Bindings::default(), None);
        }
        let l = appfile::load_json_tolerant::<RawFile>(path, MAX_APP_FILE_BYTES);
        let mut warning = l.warning;
        let (b, rejected) = Bindings::from_entries(&l.value.raccourcis);
        if rejected > 0 && warning.is_none() {
            let fr =
                crate::display::fr_n(rejected, "raccourci invalide ignoré", "raccourcis invalides ignorés");
            warning = Some(crate::tr_fmt!(
                "raccourcis.json : {rejected} {fr}.",
                "raccourcis.json: invalid shortcuts ignored: {rejected}."
            ));
        }
        (b, warning)
    }

    pub fn to_json(&self) -> Vec<u8> {
        let mut raw = RawFile { version: 1, raccourcis: BTreeMap::new() };
        for c in Command::ALL {
            raw.raccourcis.insert(c.id(), self.map.get(&c).map(ToString::to_string).unwrap_or_default());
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
            let c = c.display_label();
            let why = match b {
                Conflict::Assigned(_) => crate::tr_fmt!("{c} : déjà utilisé", "{c}: already in use"),
                Conflict::Fixed { what, .. } => {
                    crate::tr_fmt!("{c} : raccourci fixe ({what})", "{c}: built-in shortcut ({what})")
                }
                _ => crate::tr_fmt!("{c} : conflit", "{c}: conflict"),
            };
            cleared.push((o, why));
        } else {
            kept.push((o, c));
        }
    }
    *assigned = kept;
    cleared
}

/// Traduction des touches de Slint, incluse pour les tests seulement (`core` ne
/// connaît pas ce codage).
#[cfg(test)]
#[path = "../../app/src/slint_keys.rs"]
mod slint_keys;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RenameReplacer;
    use crate::testutil::{Rng, TempDir};

    /// Frappe telle que Slint la livre → combinaison.
    fn from_slint(text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<Combo> {
        Combo::from_press(&slint_keys::key_press(text, ctrl, alt, shift, win))
    }

    /// Frappe telle que Slint la livre → « Ctrl+V colle ».
    fn ctrl_v(text: &str, ctrl: bool, alt: bool, shift: bool, to_remote: bool) -> bool {
        ctrl_v_pastes(&slint_keys::key_press(text, ctrl, alt, shift, false), to_remote)
    }

    #[test]
    fn v713_ctrl_v_pastes_never_sends_ctrl_v() {
        // Avant 7.1.3 : Ctrl+V seul partait au distant (^V, 0x16).
        for t in ["v", "V"] {
            assert!(ctrl_v(t, true, false, false, false), "{t:?}");
            // Réglage « Ctrl+V au distant » : la touche n'est plus un collage.
            assert!(!ctrl_v(t, true, false, false, true), "{t:?}");
        }
        // Ctrl+Maj+V (collage fixe), AltGr, Alt, touche seule, autre lettre : pas ce raccourci.
        for (t, c, a, s) in [
            ("v", true, false, true),
            ("v", true, true, false),
            ("v", false, true, false),
            ("v", false, false, false),
        ] {
            assert!(!ctrl_v(t, c, a, s, false), "{t:?} {c} {a} {s}");
        }
        for t in ["c", "\u{3}", "vv", "", "\u{11}"] {
            assert!(!ctrl_v(t, true, false, false, false), "{t:?}");
        }
        // Audit 7.1.3 Ra-1 : U+0016 est, pour Slint, la touche Ctrl DROIT
        // (`Key::ControlR`), livrée avec ctrl = vrai : l'appuyer seule (avant Ctrl+C)
        // ne doit jamais coller. Ctrl+V arrive toujours comme la lettre « v ».
        assert!(!ctrl_v("\u{16}", true, false, false, false), "Ctrl droit seul");
        // Ctrl+V est un raccourci fixe du terminal : jamais assigné à une commande en silence.
        let combo = Combo::new(true, false, false, Key::Char('V'));
        assert!(fixed_in_context(&combo, true, false));
        assert!(!fixed_in_context(&combo, false, false));
        let c = classify(&combo, &[], Owner::Action(1), None);
        assert!(c.iter().any(|x| matches!(x, Conflict::Fixed { scope: FixedScope::Terminal, .. })));
        assert!(c.iter().any(Conflict::is_blocking));
    }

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
        let c = from_slint("\u{F708}", false, false, false, false).unwrap();
        assert_eq!(c.to_string(), "F5");
        assert_eq!(from_slint("\u{F71B}", false, false, false, false).unwrap().to_string(), "F24");
        assert_eq!(from_slint("a", true, true, false, false).unwrap().to_string(), "Ctrl+Alt+A");
        assert_eq!(from_slint("\u{1}", true, false, false, false).unwrap().to_string(), "Ctrl+A");
        assert_eq!(from_slint("\t", false, false, false, false).unwrap().to_string(), "Tab");
        assert_eq!(from_slint("\u{19}", false, false, true, false).unwrap().to_string(), "Maj+Tab");
        assert_eq!(from_slint("\u{1b}", false, false, false, false).unwrap().to_string(), "Échap");
        assert_eq!(from_slint("\n", false, false, false, false).unwrap().to_string(), "Entrée");
        assert_eq!(from_slint("e", false, false, false, true).unwrap().to_string(), "Win+E");
        // AltGr+é (AZERTY) : Ctrl+Alt+É.
        assert_eq!(from_slint("é", true, true, false, false).unwrap().to_string(), "Ctrl+Alt+É");
        // Modificateur seul / touches spéciales ignorées.
        assert!(from_slint("\u{F8FF}", true, false, false, false).is_none());
        // V7 : codes Slint des touches de modificateur seules (U+0010 à U+0018),
        // sous toute combinaison : jamais une combinaison (ni capturée, ni
        // déclenchée) ; les Ctrl+lettre hors de cette plage restent lues.
        for code in 0x10_u32..=0x18 {
            let k = char::from_u32(code).unwrap().to_string();
            for m in 0..16_u8 {
                let (c, a, s, w) = (m & 1 != 0, m & 2 != 0, m & 4 != 0, m & 8 != 0);
                assert!(from_slint(&k, c, a, s, w).is_none(), "{code:#x} {m}");
            }
        }
        assert_eq!(from_slint("\u{f}", true, false, false, false).unwrap().to_string(), "Ctrl+O");
        assert_eq!(from_slint("\u{19}", true, false, true, false).unwrap().to_string(), "Ctrl+Maj+Tab");
        assert!(from_slint("", true, false, false, false).is_none());
        assert!(from_slint("ab", false, false, false, false).is_none());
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
        assert_eq!(Bindings::load(&path).0.map, b.map);
        std::fs::write(
            &path,
            r#"{"raccourcis":{"verrouiller":"Ctrl+Hyper+L","inconnu":"F3","connecter":"F4"}}"#,
        )
        .unwrap();
        let (b, w) = Bindings::load(&path);
        // « connecter » + V7 : défauts des clés absentes (F5, F11, Ctrl+Maj+F11,
        // sessions : Ctrl+Tab, Ctrl+Maj+Tab, Ctrl+F1…F9, Ctrl+Maj+F).
        let with_default: BTreeSet<Command> =
            Command::ALL.iter().copied().filter(|c| c.default_combo().is_some()).collect();
        assert_eq!(with_default.len(), 15);
        assert_eq!(b.map.len(), 16);
        assert_eq!(b.defaulted, with_default);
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

    /// V7 : identifiants STABLES (aucune clé renommée) ; clé absente → défaut
    /// (fichier V6.1 relu sans migration : F11 = plein écran) ; `""` → non
    /// assignée et gardée telle ; valeur invalide → défaut ; un fichier
    /// réécrit contient toutes les clés ; entrées hostiles bornées.
    /// V7 F : commandes de session : défauts distincts, aucun ne recouvre un
    /// raccourci fixe ni ne produit un caractère ; tous se déclenchent dans un
    /// terminal (Ctrl ou touche F) ; Ctrl+Tab / Ctrl+Maj+Tab ne sont plus des
    /// raccourcis fixes (réassignables) ; les évènements Slint réels (Tab,
    /// « backtab » U+0019) donnent les combinaisons par défaut ; rang N borné.
    #[test]
    fn v7f_session_commands() {
        let defaults: Vec<(Command, Combo)> =
            Command::ALL.iter().filter_map(|c| c.default_combo().map(|k| (*c, k))).collect();
        for (i, (c, k)) in defaults.iter().enumerate() {
            for (c2, k2) in defaults.iter().skip(i + 1) {
                assert_ne!(k, k2, "{c:?} et {c2:?} : même défaut");
            }
            assert!(!fixed_in_context(k, true, false), "{c:?} : recouvre un raccourci fixe bloquant");
            assert!(!k.produces_input(), "{c:?} : produit un caractère");
            assert!(k.should_trigger(true), "{c:?} : ne se déclencherait pas dans un terminal");
        }
        let d = |c: Command| c.default_combo().unwrap().to_string();
        assert_eq!(d(Command::NextSession), "Ctrl+Tab");
        assert_eq!(d(Command::PrevSession), "Ctrl+Maj+Tab");
        assert_eq!(d(Command::GoSession1), "Ctrl+F1");
        assert_eq!(d(Command::GoSession9), "Ctrl+F9");
        assert_eq!(d(Command::ToggleConsoleFiles), "Ctrl+Maj+F");
        let ctab = from_slint("\t", true, false, false, false).unwrap();
        assert_eq!(Some(ctab), Command::NextSession.default_combo());
        let cstab = from_slint("\u{19}", true, false, true, false).unwrap();
        assert_eq!(Some(cstab), Command::PrevSession.default_combo());
        assert_eq!(from_slint("\t", true, false, true, false), Command::PrevSession.default_combo());
        // Plus de conflit « fixe » : seulement « déjà assigné » s'il l'est.
        let me = Owner::Action(7);
        assert!(classify(&ctab, &[], me, None).is_empty());
        let taken = [(Owner::Command(Command::NextSession), ctab)];
        assert_eq!(
            classify(&ctab, &taken, me, None),
            [Conflict::Assigned(Owner::Command(Command::NextSession))]
        );
        // Rang : 1..=9 seulement ; aucune autre commande n'en a.
        let ranks: Vec<usize> = Command::ALL.iter().filter_map(|c| c.session_number()).collect();
        assert_eq!(ranks, (1..=9).collect::<Vec<_>>());
        assert_eq!(Command::go_session(1), Some(Command::GoSession1));
        assert_eq!(Command::go_session(9), Some(Command::GoSession9));
        assert_eq!(Command::go_session(0), None);
        assert_eq!(Command::go_session(10), None);
        assert!(Command::NextSession.note().is_some_and(|n| n.contains("Ctrl+Tab")));
        assert!(Command::GoSession3.note().is_some_and(|n| n.contains("byobu")));
        assert!(Command::ToggleConsoleFiles.note().is_some_and(|n| n.contains("Ctrl+F")));
        assert_eq!(Command::GoSession4.label(), "Aller à la session 4");
        // Anglais.
        {
            use crate::display::{set_thread_override, Lang, LangPref, Prefs};
            set_thread_override(Some(Prefs { lang: LangPref::EnUs, ..Prefs::default() }.resolve(Lang::EnUs)));
            assert_eq!(Command::NextSession.label(), "Next session");
            assert_eq!(Command::PrevSession.label(), "Previous session");
            assert_eq!(Command::GoSession4.label(), "Go to session 4");
            assert_eq!(Command::ToggleConsoleFiles.label(), "Switch console / Files (active connection)");
            assert!(Command::NextSession.note().is_some_and(|n| n.contains("Ctrl+Tab")));
            assert_eq!(Command::PrevSession.default_combo().unwrap().label(Lang::EnUs), "Ctrl+Shift+Tab");
            set_thread_override(None);
        }
    }

    #[test]
    fn v7_absent_key_default_and_stable_ids() {
        let ids: Vec<String> = Command::ALL.iter().map(|c| c.id()).collect();
        assert_eq!(
            ids,
            [
                "verrouiller",
                "actualiser-statuts",
                "nouvelle-session",
                "connecter",
                "ouvrir-sftp",
                "plein-ecran",
                "mode-epure",
                "session-suivante",
                "session-precedente",
                "session-1",
                "session-2",
                "session-3",
                "session-4",
                "session-5",
                "session-6",
                "session-7",
                "session-8",
                "session-9",
                "console-fichiers"
            ]
        );
        let d = TempDir::new("shortcuts-v7");
        let path = d.path().join("raccourcis.json");
        let f11 = Combo::parse("F11").unwrap();
        // Fichier absent : défauts (F5, F11, Ctrl+Maj+F11), tous « par défaut ».
        let (b, _) = Bindings::load(&path);
        assert_eq!(b.map.get(&Command::ToggleFullscreen), Some(&f11));
        assert_eq!(b.defaulted.len(), 15);
        assert_eq!(b.map.get(&Command::ToggleCleanView), Combo::parse("Ctrl+Maj+F11").ok().as_ref());
        assert_eq!(b, Bindings::default());
        // Fichier écrit par la V6.1 (5 clés, F5 retiré par l'utilisateur).
        std::fs::write(
            &path,
            r#"{"version":1,"raccourcis":{"actualiser-statuts":"","connecter":"","nouvelle-session":"Ctrl+Alt+N","ouvrir-sftp":"","verrouiller":"Ctrl+Alt+L"}}"#,
        )
        .unwrap();
        let (b, w) = Bindings::load(&path);
        assert!(w.is_none());
        assert_eq!(b.map.get(&Command::RefreshStatuses), None, "\"\" = non assigné, gardé");
        assert_eq!(b.map.get(&Command::ToggleFullscreen), Some(&f11), "clé absente → défaut");
        assert_eq!(b.defaulted.len(), 14, "toutes les commandes V7 (absentes du fichier V6.1)");
        assert!(!b.defaulted.contains(&Command::RefreshStatuses));
        assert_eq!(b.map.get(&Command::NewSession), Combo::parse("Ctrl+Alt+N").ok().as_ref());
        // Réécrit : toutes les clés, F11 explicite ; relu : plus « par défaut ».
        let text = String::from_utf8(b.to_json()).unwrap();
        assert!(text.contains("\"plein-ecran\": \"F11\"") && text.contains("\"actualiser-statuts\": \"\""));
        b.save(&path, &RenameReplacer).unwrap();
        let (b2, _) = Bindings::load(&path);
        assert_eq!(b2.map, b.map);
        assert!(b2.defaulted.is_empty());
        // Plein écran retiré par l'utilisateur : reste retiré.
        std::fs::write(&path, r#"{"raccourcis":{"plein-ecran":""}}"#).unwrap();
        let (b, _) = Bindings::load(&path);
        assert_eq!(b.map.get(&Command::ToggleFullscreen), None);
        assert!(!b.defaulted.contains(&Command::ToggleFullscreen));
        // Valeur invalide : écartée (comptée), défaut appliqué.
        std::fs::write(&path, r#"{"raccourcis":{"plein-ecran":"Hyper+F11"}}"#).unwrap();
        let (b, w) = Bindings::load(&path);
        assert_eq!(b.map.get(&Command::ToggleFullscreen), Some(&f11));
        assert!(w.is_some());
        // Entrées hostiles : au plus MAX_SHORTCUTS examinées, jamais de panique.
        let many: Vec<(String, String)> = (0..10_000).map(|i| (format!("k{i}"), "F3".to_owned())).collect();
        let (b, rejected) = Bindings::from_entries(many);
        assert_eq!(rejected, 10_000);
        assert_eq!(b, Bindings::default());
        // Remarque de la fenêtre « Raccourcis » : seulement pour le plein écran.
        assert!(Command::ToggleFullscreen.note().is_some_and(|n| n.contains("F11")));
        assert!(Command::ToggleCleanView.note().is_some_and(|n| n.contains("Ctrl+Maj+P")));
        assert!(Command::LockNow.note().is_none());
        // F11 n'est pas un raccourci fixe : réassignable, aucun conflit bloquant.
        assert!(classify(&f11, &[], Owner::Command(Command::LockNow), None).iter().all(|c| !c.is_blocking()));
        let csf11 = Combo::parse("Ctrl+Maj+F11").unwrap();
        assert!(
            classify(&csf11, &[], Owner::Command(Command::LockNow), None).is_empty(),
            "libre, ne produit rien"
        );
    }

    /// V5.2 : écritures française, anglaise et ASCII sans accents d'une même
    /// combinaison ; forme ENREGISTRÉE inchangée (française) ; réservé Ctrl+Maj+P
    /// refusé quelle que soit l'écriture ; affichage par langue ; entrées hostiles.
    #[test]
    fn v52_synonyms_same_combo_and_reserved_refused() {
        use crate::display::Lang;
        let p = |s: &str| Combo::parse(s).unwrap();
        for (a, b) in [
            ("Ctrl+Shift+P", "Ctrl+Maj+P"),
            ("ctrl+shift+enter", "Ctrl+Maj+Entrée"),
            ("Ctrl+Entree", "Ctrl+Entrée"),
            ("Esc", "Échap"),
            ("ESCAPE", "echap"),
            ("Ctrl+Del", "Ctrl+Suppr"),
            ("Shift+Ins", "Maj+Inser"),
            ("Alt+Home", "Alt+Début"),
            ("Alt+debut", "Alt+Début"),
            ("Ctrl+PgUp", "Ctrl+PgPréc"),
            ("Ctrl+pgprec", "Ctrl+PgPréc"),
            ("Ctrl+PgDn", "Ctrl+PgSuiv"),
            ("Ctrl+Backspace", "Ctrl+Retour"),
            ("Ctrl+Space", "Ctrl+Espace"),
            ("Win+Up", "Win+Haut"),
            ("Win+Down", "Win+Bas"),
            ("Win+Left", "Win+Gauche"),
            ("Win+Right", "Win+Droite"),
            ("Ctrl+End", "Ctrl+Fin"),
        ] {
            assert_eq!(p(a), p(b), "{a} = {b}");
            // Forme enregistrée : toujours la française.
            assert_eq!(p(a).to_string(), p(b).to_string());
        }
        assert_eq!(p("Ctrl+Shift+Enter").to_string(), "Ctrl+Maj+Entrée");
        assert_eq!(p("Ctrl+Maj+Entrée").label(Lang::EnUs), "Ctrl+Shift+Enter");
        assert_eq!(p("Ctrl+Maj+Entrée").label(Lang::Fr), "Ctrl+Maj+Entrée");
        assert_eq!(p("Alt+PgSuiv").label(Lang::EnUs), "Alt+PgDn");
        assert_eq!(p("Ctrl+F9").label(Lang::EnUs), "Ctrl+F9");
        assert_eq!(p("Ctrl+É").label(Lang::EnUs), "Ctrl+É");
        // Réservé (palette) : refusé à l'assignation dans les deux écritures.
        let a1 = Owner::Action(1);
        for s in ["Ctrl+Shift+P", "Ctrl+Maj+P", "ctrl+SHIFT+p", "Shift+Ctrl+P"] {
            let c = classify(&p(s), &[], a1, None);
            assert!(c.iter().any(Conflict::is_blocking), "{s} doit être refusé");
        }
        // Chargement : un fichier aux noms anglais donne la même combinaison, réécrite en français.
        let d = crate::testutil::TempDir::new("shortcuts-v52");
        let f = d.path().join("raccourcis.json");
        std::fs::write(
            &f,
            r#"{"version":1,"raccourcis":{"verrouiller":"Ctrl+Shift+Enter","connecter":"Ctrl+Alt+Del"}}"#,
        )
        .unwrap();
        let (b, w) = Bindings::load(&f);
        assert!(w.is_none());
        assert_eq!(b.map.get(&Command::LockNow), Some(&p("Ctrl+Maj+Entrée")));
        let text = String::from_utf8(b.to_json()).unwrap();
        assert!(text.contains("\"Ctrl+Maj+Entrée\"") && text.contains("\"Ctrl+Alt+Suppr\""));
        // Entrées hostiles : jamais de panique.
        let mut rng = crate::testutil::Rng::new(52);
        for bad in
            ["Shift+", "Maj+Shift+A", "Ctrl+Entrée+", "\u{202E}Esc", "Ctrl+\u{0}", "Ctrl+Retour arrière"]
        {
            let _ = Combo::parse(bad);
        }
        for _ in 0..2000 {
            let s =
                String::from_utf8_lossy(&rng.texty(16, b"CtrlAltShiftMajWinEnterEsc+ \xc3\xa9")).into_owned();
            if let Ok(c) = Combo::parse(&s) {
                assert_eq!(Combo::parse(&c.to_string()).ok(), Some(c));
                assert_eq!(Combo::parse(&c.label(Lang::EnUs)).ok(), Some(c), "{s:?}");
            }
        }
    }
}
