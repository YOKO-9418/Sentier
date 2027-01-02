//! Raccourcis clavier personnalisables (V2-F3), fenêtre seulement (aucun
//! raccourci global, pas de `RegisterHotKey` pour déclencher).
//!
//! - Représentation canonique `Ctrl+Alt+Maj+Win+<Touche>` ⇄ `Combo`.
//! - 7.1.5 : plus aucun raccourci fixe : tous sont des `Command` modifiables,
//!   chacun avec sa portée (`Scope` : partout, console, vue Fichiers).
//! - Conflits : (1) déjà assigné dans une portée qui se recouvre, (2) refusé
//!   (raccourci de la palette, ou qui ne se déclencherait jamais), (3)
//!   combinaison qui produit un caractère, (4) réservé par Windows ou un autre
//!   programme (sonde fournie par l'appelant, voir `platform::hotkey`), (5)
//!   partagé avec la vue Fichiers (permis, avec avertissement).
//! - Déclenchement : dans un terminal ou un champ de saisie, seules les
//!   combinaisons avec Ctrl (hors AltGr = Ctrl+Alt), une touche F ou Maj+Inser.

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
        self.is_f_key()
            || (self.ctrl && !self.is_altgr())
            // 7.1.5 : Maj+Inser (collage) ne produit aucun caractère.
            || (self.shift && !self.alt && self.key == Key::Insert)
    }

    /// 7.1.5 : touches de navigation de la vue Fichiers (avec ou sans Maj) : non
    /// modifiables.
    fn is_navigation(&self) -> bool {
        !self.ctrl
            && !self.alt
            && matches!(
                self.key,
                Key::Tab
                    | Key::Enter
                    | Key::Backspace
                    | Key::Up
                    | Key::Down
                    | Key::PageUp
                    | Key::PageDown
                    | Key::Home
                    | Key::End
            )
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
            Pressed::Char(c) => (Key::Char(upper(c)), p.shift),
        };
        Some(Combo { ctrl: p.ctrl, alt: p.alt, shift, win: p.win, key })
    }
}

/// Majuscule d'une lettre. 7.1.5 : gardée telle quelle si sa majuscule compte
/// plusieurs caractères (« ß » → « SS ») : avant, Ctrl+ß était lu « Ctrl+S ».
fn upper(c: char) -> char {
    let mut u = c.to_uppercase();
    match (u.next(), u.next()) {
        (Some(one), None) => one,
        _ => c,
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
        (Some(c), None) if !c.is_control() && !c.is_whitespace() => Ok(Key::Char(upper(c))),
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
    // 7.1.5 : anciens raccourcis FIXES, devenus modifiables (mêmes défauts), et
    // nouveaux raccourcis de la console (Ctrl+C, Ctrl+X, Ctrl+A, Ctrl+Maj+A).
    // Clés AJOUTÉES : une version antérieure les ignore, sans rien perdre d'autre.
    #[serde(rename = "nouveau-terminal")]
    NewTerminal,
    #[serde(rename = "fermer-onglet")]
    CloseTab,
    #[serde(rename = "cote-a-cote")]
    SideBySide,
    /// Toujours pourvue d'un raccourci : c'est la sortie du mode épuré.
    #[serde(rename = "palette")]
    Palette,
    /// Sélection copiée et retirée ; sans sélection, la touche part au serveur
    /// (Ctrl+C interrompt).
    #[serde(rename = "console-copier")]
    TermCopy,
    /// Copie seulement ; sans sélection : rien (jamais envoyé au serveur).
    #[serde(rename = "console-copier-2")]
    TermCopyOnly,
    /// Copie ; efface seulement la commande en cours de frappe, sélectionnée en entier.
    #[serde(rename = "console-couper")]
    TermCut,
    #[serde(rename = "console-coller")]
    TermPaste,
    #[serde(rename = "console-coller-2")]
    TermPaste2,
    #[serde(rename = "console-coller-3")]
    TermPaste3,
    #[serde(rename = "console-tout-selectionner")]
    TermSelectAll,
    /// La commande en cours de frappe, sans l'invite (aucun raccourci au départ).
    #[serde(rename = "console-selectionner-commande")]
    TermSelectCommand,
    /// Envoie ^A au serveur (ce que Ctrl+A faisait jusqu'à la 7.1.4).
    #[serde(rename = "console-debut-ligne")]
    TermLineStart,
    #[serde(rename = "console-taille-texte")]
    TermTextSize,
    #[serde(rename = "fichiers-renommer")]
    FilesRename,
    #[serde(rename = "fichiers-copier")]
    FilesCopy,
    #[serde(rename = "fichiers-deplacer")]
    FilesMove,
    #[serde(rename = "fichiers-nouveau-dossier")]
    FilesMkdir,
    #[serde(rename = "fichiers-supprimer")]
    FilesDelete,
    #[serde(rename = "fichiers-supprimer-2")]
    FilesDelete2,
    #[serde(rename = "fichiers-proprietes")]
    FilesProps,
    #[serde(rename = "fichiers-caches")]
    FilesHidden,
    #[serde(rename = "fichiers-tout-selectionner")]
    FilesSelectAll,
    #[serde(rename = "fichiers-actualiser")]
    FilesRefresh,
}

/// 7.1.5 : où un raccourci se déclenche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Partout dans la fenêtre (commandes de l'application, actions).
    Global,
    /// Dans une console.
    Terminal,
    /// Dans la vue Fichiers (prioritaire sur `Global`).
    Files,
}

impl Command {
    pub const ALL: [Command; 43] = [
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
        Command::NewTerminal,
        Command::CloseTab,
        Command::SideBySide,
        Command::Palette,
        Command::TermCopy,
        Command::TermCopyOnly,
        Command::TermCut,
        Command::TermPaste,
        Command::TermPaste2,
        Command::TermPaste3,
        Command::TermSelectAll,
        Command::TermSelectCommand,
        Command::TermLineStart,
        Command::TermTextSize,
        Command::FilesRename,
        Command::FilesCopy,
        Command::FilesMove,
        Command::FilesMkdir,
        Command::FilesDelete,
        Command::FilesDelete2,
        Command::FilesProps,
        Command::FilesHidden,
        Command::FilesSelectAll,
        Command::FilesRefresh,
    ];

    /// 7.1.5 : portée du raccourci.
    #[must_use]
    pub fn scope(self) -> Scope {
        use Command as C;
        match self {
            C::TermCopy
            | C::TermCopyOnly
            | C::TermCut
            | C::TermPaste
            | C::TermPaste2
            | C::TermPaste3
            | C::TermSelectAll
            | C::TermSelectCommand
            | C::TermLineStart
            | C::TermTextSize => Scope::Terminal,
            C::FilesRename
            | C::FilesCopy
            | C::FilesMove
            | C::FilesMkdir
            | C::FilesDelete
            | C::FilesDelete2
            | C::FilesProps
            | C::FilesHidden
            | C::FilesSelectAll
            | C::FilesRefresh => Scope::Files,
            _ => Scope::Global,
        }
    }

    /// 7.1.5 : une combinaison qui ne déclencherait JAMAIS cette commande est
    /// refusée : dans une console, sans Ctrl ni touche F ; dans la vue Fichiers, une
    /// touche de navigation. La touche Windows n'est pas transmise aux deux vues.
    /// La palette doit pouvoir s'ouvrir partout et sur tout clavier (audit S-1) :
    /// jamais une combinaison prise par Windows (Alt+F4, Ctrl+Échap) ou introuvable
    /// (chiffres compris : sur un AZERTY, il faut Maj ou le pavé numérique).
    #[must_use]
    pub fn accepts(self, combo: &Combo) -> bool {
        match (self, self.scope()) {
            (Command::Palette, _) => {
                !combo.alt
                    && !combo.win
                    && match combo.key {
                        Key::Char(c) => combo.ctrl && c.is_ascii_uppercase(),
                        Key::F(n) => (1..=12).contains(&n),
                        _ => false,
                    }
            }
            (_, Scope::Terminal) => !combo.win && combo.should_trigger(true),
            (_, Scope::Files) => !combo.win && !combo.is_navigation(),
            (_, Scope::Global) => true,
        }
    }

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
            Command::NewTerminal => tr("Nouveau terminal", "New terminal"),
            Command::CloseTab => tr("Fermer l'onglet", "Close tab"),
            Command::SideBySide => tr("Côte à côte (activer / quitter)", "Side by side (enter / leave)"),
            Command::Palette => tr("Palette de commandes", "Command palette"),
            Command::TermCopy => tr(
                "Console : copier la sélection (sans sélection : interrompre)",
                "Console: copy the selection (no selection: interrupt)",
            ),
            Command::TermCopyOnly => tr(
                "Console : copier la sélection (second raccourci)",
                "Console: copy the selection (second shortcut)",
            ),
            Command::TermCut => tr("Console : couper la commande tapée", "Console: cut the typed command"),
            Command::TermPaste => tr("Console : coller", "Console: paste"),
            Command::TermPaste2 => {
                tr("Console : coller (deuxième raccourci)", "Console: paste (second shortcut)")
            }
            Command::TermPaste3 => {
                tr("Console : coller (troisième raccourci)", "Console: paste (third shortcut)")
            }
            Command::TermSelectAll => tr(
                "Console : tout sélectionner (historique compris)",
                "Console: select all (including history)",
            ),
            Command::TermSelectCommand => {
                tr("Console : sélectionner la commande tapée", "Console: select the typed command")
            }
            Command::TermLineStart => {
                tr("Console : aller au début de la ligne", "Console: go to the start of the line")
            }
            Command::TermTextSize => tr("Console : taille du texte par défaut", "Console: default text size"),
            Command::FilesRename => tr("Fichiers : renommer", "Files: rename"),
            Command::FilesCopy => {
                tr("Fichiers : copier vers l'autre panneau", "Files: copy to the other pane")
            }
            Command::FilesMove => {
                tr("Fichiers : déplacer vers l'autre panneau", "Files: move to the other pane")
            }
            Command::FilesMkdir => tr("Fichiers : nouveau dossier", "Files: new folder"),
            Command::FilesDelete => tr("Fichiers : supprimer", "Files: delete"),
            Command::FilesDelete2 => {
                tr("Fichiers : supprimer (second raccourci)", "Files: delete (second shortcut)")
            }
            Command::FilesProps => tr("Fichiers : propriétés", "Files: properties"),
            Command::FilesHidden => {
                tr("Fichiers : afficher / masquer les fichiers cachés", "Files: show / hide hidden files")
            }
            Command::FilesSelectAll => tr("Fichiers : tout sélectionner", "Files: select all"),
            Command::FilesRefresh => tr("Fichiers : actualiser", "Files: refresh"),
        }
    }

    /// Raccourci par défaut (V7 : appliqué aussi quand la clé est ABSENTE de
    /// `raccourcis.json` ; `""` = non assigné, choix de l'utilisateur).
    pub fn default_combo(self) -> Option<Combo> {
        let plain = |k: Key| Some(Combo::new(false, false, false, k));
        let ctrl = |c: char| Some(Combo::new(true, false, false, Key::Char(c)));
        let ctrl_shift = |c: char| Some(Combo::new(true, false, true, Key::Char(c)));
        match self {
            Command::NewTerminal => ctrl_shift('T'),
            Command::CloseTab => ctrl_shift('W'),
            Command::SideBySide => ctrl_shift('D'),
            Command::Palette => ctrl_shift('P'),
            Command::TermCopy => ctrl('C'),
            Command::TermCopyOnly => ctrl_shift('C'),
            Command::TermCut => ctrl('X'),
            Command::TermPaste => ctrl('V'),
            Command::TermPaste2 => ctrl_shift('V'),
            Command::TermPaste3 => Some(Combo::new(false, false, true, Key::Insert)),
            Command::TermSelectAll | Command::FilesSelectAll => ctrl('A'),
            Command::TermLineStart => ctrl_shift('A'),
            Command::TermTextSize => ctrl('0'),
            Command::FilesRename => plain(Key::F(2)),
            Command::FilesCopy => plain(Key::F(5)),
            Command::FilesMove => plain(Key::F(6)),
            Command::FilesMkdir => plain(Key::F(7)),
            Command::FilesDelete => plain(Key::F(8)),
            Command::FilesDelete2 => plain(Key::Delete),
            Command::FilesProps => Some(Combo::new(false, true, false, Key::Enter)),
            Command::FilesHidden => Some(Combo::new(true, true, false, Key::Char('H'))),
            Command::FilesRefresh => ctrl('R'),
            Command::RefreshStatuses => Some(Combo::new(false, false, false, Key::F(5))),
            Command::ToggleFullscreen => Some(Combo::new(false, false, false, Key::F(11))),
            Command::ToggleCleanView => Some(Combo::new(true, false, true, Key::F(11))),
            Command::NextSession => Some(Combo::new(true, false, false, Key::Tab)),
            Command::PrevSession => Some(Combo::new(true, false, true, Key::Tab)),
            Command::ToggleConsoleFiles => Some(Combo::new(true, false, true, Key::Char('F'))),
            Command::LockNow
            | Command::NewSession
            | Command::Connect
            | Command::OpenSftp
            | Command::TermSelectCommand => None,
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
                "Un seul raccourci pour tout : plein écran ET seules les sessions (consoles et vues Fichiers, avec leurs onglets) ; menu, barre d'outils, liste des sessions, panneaux, barre d'actions, barre d'état et icônes masqués. Le même raccourci (Ctrl+Maj+F11 par défaut) ou la palette (Ctrl+Maj+P par défaut) rétablit tout comme avant. Touche consommée par Sentier, y compris dans un terminal. Non enregistré.",
                "One shortcut for everything: full screen AND only sessions (consoles and Files views, with their tabs); menu, toolbar, session list, panels, action bar, status bar and icons hidden. The same shortcut (Ctrl+Shift+F11 by default) or the palette (Ctrl+Shift+P by default) restores everything as before. Key consumed by Sentier, including in a terminal. Not saved.",
            )),
            Command::NextSession | Command::PrevSession => Some(tr(
                "Parcourt TOUTES les sessions (consoles et vues Fichiers) dans l'ordre des onglets, des deux groupes en côte à côte, avec bouclage ; le clavier suit la session choisie. Ctrl+Tab et Ctrl+Maj+Tab n'ont aucun encodage dans un terminal : rien n'est envoyé au distant. Dans les Réglages, Ctrl+Tab change d'onglet.",
                "Cycles through ALL sessions (consoles and Files views) in tab order, across both side-by-side groups, wrapping around; the keyboard follows the chosen session. Ctrl+Tab and Ctrl+Shift+Tab have no encoding in a terminal: nothing is sent to the remote. In Settings, Ctrl+Tab switches tabs.",
            )),
            Command::ToggleConsoleFiles => Some(tr(
                "Pour la connexion de la session active : passe de sa console à sa vue Fichiers et inversement ; ouvre l'autre vue si elle n'existe pas (connexion active seulement, jamais de nouvelle connexion). Ctrl+Maj+F par défaut : Ctrl+F reste envoyé au distant.",
                "For the connection of the active session: switches from its console to its Files view and back; opens the other view if missing (active connection only, never a new connection). Ctrl+Shift+F by default: Ctrl+F is still sent to the remote.",
            )),
            Command::Palette => Some(tr(
                "Modifiable, mais jamais vide : la palette est la sortie du mode épuré. Il lui faut Ctrl ou une touche F, pour s'ouvrir aussi depuis une console.",
                "Can be changed, but never left empty: the palette is the way out of clean view. It needs Ctrl or an F key, so that it also opens from a console.",
            )),
            Command::TermCopy => Some(tr(
                "Avec une sélection : copie, puis retire la sélection ; rien n'est envoyé au serveur. Sans sélection : la touche part au serveur (Ctrl+C interrompt le programme en cours).",
                "With a selection: copies, then clears the selection; nothing is sent to the server. Without a selection: the key is sent to the server (Ctrl+C interrupts the running program).",
            )),
            Command::TermCopyOnly => Some(tr(
                "Copie la sélection et la garde ; sans sélection, rien n'est envoyé au serveur.",
                "Copies the selection and keeps it; without a selection, nothing is sent to the server.",
            )),
            Command::TermCut => Some(tr(
                "Copie la commande que vous tapez, sélectionnée en entier, puis l'efface (un Retour arrière par caractère, envoyé au serveur). Toute autre sélection est seulement copiée : le texte déjà affiché ne peut pas être retiré. Sans sélection : coupe le texte que vous venez de coller, s'il est en surbrillance ; sinon, rien n'est envoyé. Dans un programme plein écran, la touche part au serveur (Ctrl+X quitte nano).",
                "Copies the command you are typing, when fully selected, then erases it (one Backspace per character, sent to the server). Any other selection is only copied: text already displayed cannot be removed. Without a selection: cuts the text you have just pasted, if it is highlighted; otherwise, nothing is sent. In a full-screen program, the key is sent to the server (Ctrl+X exits nano).",
            )),
            Command::TermPaste | Command::TermPaste2 | Command::TermPaste3 => Some(tr(
                "Trois raccourcis pour la même commande. La case « Ctrl+V envoyé au distant » (page Comportement) a la priorité sur Ctrl+V.",
                "Three shortcuts for the same command. The “Ctrl+V sent to the remote” box (Behavior page) takes priority over Ctrl+V.",
            )),
            Command::TermSelectAll => Some(tr(
                "Sélectionne d'abord la commande que vous tapez, puis tout le texte au second appui, historique compris ; tout dès le premier appui si la case de la page Comportement est décochée. Dans un programme plein écran (vim, nano, tmux), la touche part au serveur. Début de ligne : touche Début, ou « aller au début de la ligne ».",
                "Selects the command you are typing first, then all the text on the second press, including history; everything on the first press if the box on the Behavior page is cleared. In a full-screen program (vim, nano, tmux), the key is sent to the server. Start of line: Home key, or “go to the start of the line”.",
            )),
            Command::TermSelectCommand => Some(tr(
                "Toujours la commande que vous tapez, sans l'invite, quel que soit le réglage de la page Comportement ; la ligne entière si Sentier ne reconnaît pas l'invite. Dans un programme plein écran, la touche part au serveur.",
                "Always the command you are typing, without the prompt, whatever the setting on the Behavior page; the whole line if Sentier does not recognize the prompt. In a full-screen program, the key is sent to the server.",
            )),
            Command::TermLineStart => Some(tr(
                "Envoie Ctrl+A au serveur, comme la touche Début dans un shell ; sert aussi au préfixe Ctrl+A de GNU screen.",
                "Sends Ctrl+A to the server, like the Home key in a shell; also useful for GNU screen's Ctrl+A prefix.",
            )),
            Command::TermTextSize => Some(tr(
                "Seulement si le zoom à la molette est actif (page Comportement) ; sinon la touche part au serveur.",
                "Only when wheel zoom is on (Behavior page); otherwise the key is sent to the server.",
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

impl Owner {
    /// Portée : une action se déclenche partout.
    #[must_use]
    pub fn scope(self) -> Scope {
        match self {
            Owner::Command(c) => c.scope(),
            Owner::Action(_) => Scope::Global,
        }
    }

    fn is_palette(self) -> bool {
        self == Owner::Command(Command::Palette)
    }

    /// Deux propriétaires d'une MÊME combinaison se gênent-ils ? Même portée, ou
    /// console et partout. La palette ne partage avec personne (elle doit
    /// s'ouvrir de partout) ; la vue Fichiers partage avec le reste.
    #[must_use]
    pub fn excludes(self, other: Owner) -> bool {
        let files = |o: Owner| o.scope() == Scope::Files;
        self.is_palette() || other.is_palette() || files(self) == files(other)
    }
}

/// Conflit détecté pour une assignation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conflict {
    /// (1) Déjà assigné ailleurs : proposer « Réaffecter ».
    Assigned(Owner),
    /// (2) Combinaison de la palette, qui ne peut pas rester sans raccourci.
    Palette,
    /// (2) Ne déclencherait jamais la commande (`Command::accepts`).
    Unusable(Scope),
    /// (3) Produit un caractère : ne se déclenchera pas dans un terminal ou un champ.
    ProducesInput,
    /// (4) Réservé par Windows ou un autre programme (sonde).
    System,
    /// (5) Aussi celle d'une commande de la vue Fichiers, qui y garde la priorité.
    KeptInFiles(Owner),
    /// (5) Aussi celle d'une commande générale, masquée dans la vue Fichiers.
    HiddenInFiles(Owner),
}

impl Conflict {
    /// Refusé sans recours (rien à réaffecter).
    #[must_use]
    pub fn is_refusal(&self) -> bool {
        matches!(self, Conflict::Palette | Conflict::Unusable(_))
    }

    /// Bloquant : l'assignation est refusée telle quelle (« Réaffecter » pour 1).
    pub fn is_blocking(&self) -> bool {
        self.is_refusal() || matches!(self, Conflict::Assigned(_))
    }

    pub fn explain(&self, owner_name: impl Fn(Owner) -> String) -> String {
        match self {
            Conflict::Assigned(o) => {
                let who = owner_name(*o);
                crate::tr_fmt!("Déjà assigné à « {who} ».", "Already assigned to “{who}”.")
            }
            Conflict::Palette => tr(
                "C'est le raccourci de la palette de commandes, qui doit toujours en garder un : donnez-lui d'abord une autre combinaison.",
                "This is the command palette's shortcut, and the palette must always keep one: give it another combination first.",
            )
            .into(),
            Conflict::Unusable(Scope::Files) => tr(
                "Touche de navigation de la vue Fichiers : elle ne peut pas être modifiée.",
                "Navigation key of the Files view: it cannot be changed.",
            )
            .into(),
            // Seule la palette (portée générale) est dans ce cas.
            Conflict::Unusable(Scope::Global) => tr(
                "La palette de commandes doit pouvoir s'ouvrir partout : choisissez Ctrl avec une lettre, ou F1 à F12, sans Alt.",
                "The command palette must open from anywhere: choose Ctrl with a letter, or F1 to F12, without Alt.",
            )
            .into(),
            Conflict::Unusable(Scope::Terminal) => tr(
                "Cette combinaison ne se déclencherait jamais dans une console : il faut Ctrl (sans Alt) ou une touche F, sans la touche Windows.",
                "This combination would never trigger in a console: it needs Ctrl (without Alt) or an F key, without the Windows key.",
            )
            .into(),
            Conflict::ProducesInput => tr(
                "Cette combinaison produit un caractère : elle ne se déclenchera pas dans un terminal ou un champ de saisie.",
                "This combination types a character: it will not trigger in a terminal or a text field.",
            )
            .into(),
            Conflict::System => tr(
                "Combinaison réservée par Windows ou par un autre programme.",
                "Combination reserved by Windows or by another program.",
            )
            .into(),
            Conflict::KeptInFiles(o) => {
                let who = owner_name(*o);
                crate::tr_fmt!(
                    "Aussi utilisé par « {who} », qui garde la priorité dans la vue Fichiers.",
                    "Also used by “{who}”, which keeps priority in the Files view."
                )
            }
            Conflict::HiddenInFiles(o) => {
                let who = owner_name(*o);
                crate::tr_fmt!(
                    "Aussi utilisé par « {who} », qui ne se déclenchera pas dans la vue Fichiers.",
                    "Also used by “{who}”, which will not trigger in the Files view."
                )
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
    if let Owner::Command(c) = me {
        if !c.accepts(combo) {
            out.push(Conflict::Unusable(c.scope()));
        }
    }
    for o in assigned.iter().filter(|(o, c)| *o != me && c == combo).map(|(o, _)| *o) {
        match (o.scope(), me.scope()) {
            _ if o.is_palette() => out.push(Conflict::Palette),
            _ if me.excludes(o) => out.push(Conflict::Assigned(o)),
            (Scope::Files, Scope::Global) => out.push(Conflict::KeptInFiles(o)),
            (Scope::Global, Scope::Files) => out.push(Conflict::HiddenInFiles(o)),
            // Console et vue Fichiers : jamais actives en même temps.
            _ => {}
        }
    }
    if me.scope() != Scope::Files && combo.produces_input() {
        out.push(Conflict::ProducesInput);
    }
    if os_free == Some(false) {
        out.push(Conflict::System);
    }
    out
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
    /// clé inconnue ou combinaison invalide → écartée (comptée) ; 7.1.5 :
    /// combinaison qui ne déclencherait jamais la commande → écartée (défaut) ;
    /// palette vide → défaut (elle garde toujours un raccourci). Au plus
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
                (Ok(c), Ok(combo)) if c.accepts(&combo) => {
                    map.insert(c, combo);
                    seen.insert(c);
                }
                (Ok(c), Err(_)) if v.trim().is_empty() && c != Command::Palette => {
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

    /// 7.1.5 : commande de la portée `scope` assignée à `combo`.
    #[must_use]
    pub fn command_for(&self, combo: &Combo, scope: Scope) -> Option<Command> {
        self.map.iter().find(|(c, k)| *k == combo && c.scope() == scope).map(|(c, _)| *c)
    }

    /// 7.1.5 : commande de la CONSOLE pour une frappe (avant tout envoi au
    /// serveur). Le réglage `ctrl_v_remote` rend Ctrl+V au serveur (^V, 0x16).
    /// Audit 7.1.3 Ra-1 : une touche de modificateur seule (Ctrl droit, livré
    /// comme U+0016) n'est jamais une combinaison.
    #[must_use]
    pub fn terminal_command(&self, p: &KeyPress<'_>, ctrl_v_remote: bool) -> Option<Command> {
        let combo = Combo::from_press(p)?;
        if !combo.should_trigger(true) {
            return None;
        }
        let c = self.command_for(&combo, Scope::Terminal)?;
        let paste = matches!(c, Command::TermPaste | Command::TermPaste2 | Command::TermPaste3);
        let ctrl_v = combo == Combo::new(true, false, false, Key::Char('V'));
        (!(ctrl_v_remote && paste && ctrl_v)).then_some(c)
    }

    /// 7.1.5 : commande de la VUE FICHIERS pour une frappe exacte.
    #[must_use]
    pub fn files_command(&self, p: &KeyPress<'_>) -> Option<Command> {
        self.command_for(&Combo::from_press(p)?, Scope::Files)
    }

    /// Charge ; entrées invalides écartées (message). Absent → défauts ;
    /// V7 : clé absente → défaut de cette commande.
    pub fn load(path: &Path) -> (Bindings, Option<String>) {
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
/// bloquants (doublon dans une même portée, raccourci de la palette, texte
/// invalide) sont vidés. La palette passe la première : jamais vidée.
/// Renvoie les propriétaires vidés avec la raison.
pub fn recheck(assigned: &mut Vec<(Owner, Combo)>) -> Vec<(Owner, String)> {
    assigned.sort_by_key(|(o, _)| !o.is_palette());
    let mut cleared = Vec::new();
    let mut kept: Vec<(Owner, Combo)> = Vec::new();
    for (o, c) in assigned.drain(..) {
        let conflicts = classify(&c, &kept, o, None);
        if let Some(b) = conflicts.iter().find(|x| x.is_blocking()) {
            let c = c.display_label();
            let why = match b {
                Conflict::Assigned(_) => crate::tr_fmt!("{c} : déjà utilisé", "{c}: already in use"),
                Conflict::Palette => {
                    crate::tr_fmt!("{c} : raccourci de la palette", "{c}: command palette shortcut")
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

    /// 7.1.5 (audit S-4) : illisible au démarrage seulement : jamais écrasé ensuite.
    #[test]
    fn v715_unreadable_file_is_never_overwritten() {
        let d = TempDir::new("raccourcis-v715");
        let p = d.path().join("raccourcis.json");
        let kept = b"contenu de l'utilisateur";
        let (v, w) = crate::testutil::unreadable_while(&p, kept, || Bindings::load(&p)).unwrap();
        assert!(w.unwrap().contains("illisible"));
        assert!(v.save(&p, &RenameReplacer).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), kept);
    }

    /// Frappe telle que Slint la livre → combinaison.
    fn from_slint(text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<Combo> {
        Combo::from_press(&slint_keys::key_press(text, ctrl, alt, shift, win))
    }

    /// Frappe telle que Slint la livre → « Ctrl+V colle » (raccourcis par défaut).
    fn ctrl_v(text: &str, ctrl: bool, alt: bool, shift: bool, to_remote: bool) -> bool {
        let p = slint_keys::key_press(text, ctrl, alt, shift, false);
        Bindings::default().terminal_command(&p, to_remote) == Some(Command::TermPaste)
    }

    /// Assignations par défaut (ce que voit `classify` au premier démarrage).
    fn defaults() -> Vec<(Owner, Combo)> {
        Bindings::default().map.iter().map(|(c, k)| (Owner::Command(*c), *k)).collect()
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
        // Ctrl+V est pris par la console : jamais assigné à une commande en silence.
        let combo = Combo::new(true, false, false, Key::Char('V'));
        assert_eq!(Command::TermPaste.scope(), Scope::Terminal);
        let c = classify(&combo, &defaults(), Owner::Action(1), None);
        assert_eq!(c, [Conflict::Assigned(Owner::Command(Command::TermPaste))]);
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
        // Portée générale ou console : bloquant (« Réaffecter ») ; Fichiers : avertissement.
        let d = defaults();
        let c = classify(&p("Ctrl+Maj+T"), &d, a1, None);
        assert_eq!(c, [Conflict::Assigned(Owner::Command(Command::NewTerminal))]);
        // V4 G : Ctrl+Maj+P (palette) : assignation refusée, sans « Réaffecter ».
        let c = classify(&p("Ctrl+Maj+P"), &d, a1, None);
        assert_eq!(c, [Conflict::Palette]);
        assert!(c[0].is_blocking() && c[0].is_refusal());
        let c = classify(&p("Ctrl+Maj+C"), &d, a1, None);
        assert_eq!(c, [Conflict::Assigned(Owner::Command(Command::TermCopyOnly))]);
        assert!(c[0].is_blocking() && !c[0].is_refusal());
        let c = classify(&p("F6"), &d, a1, None);
        assert_eq!(c, [Conflict::KeptInFiles(Owner::Command(Command::FilesMove))]);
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
        // Maj+Inser colle dans une console (aucun caractère produit).
        assert!(p("Maj+Inser").should_trigger(true));
        for s in ["Inser", "Alt+Maj+Inser", "Maj+Suppr"] {
            assert!(!p(s).should_trigger(true), "{s}");
        }
        // Chaque portée ne voit que ses commandes.
        let b = Bindings::default();
        let in_scope = |s: &str, sc: Scope| b.command_for(&p(s), sc);
        assert_eq!(in_scope("Ctrl+Maj+T", Scope::Global), Some(Command::NewTerminal));
        assert_eq!(in_scope("Ctrl+Maj+T", Scope::Terminal), None);
        assert_eq!(in_scope("Ctrl+Maj+C", Scope::Terminal), Some(Command::TermCopyOnly));
        assert_eq!(in_scope("Ctrl+Maj+C", Scope::Files), None);
        assert_eq!(in_scope("F5", Scope::Files), Some(Command::FilesCopy));
        assert_eq!(in_scope("F5", Scope::Global), Some(Command::RefreshStatuses));
        assert_eq!(in_scope("F5", Scope::Terminal), None);
        assert_eq!(in_scope("Ctrl+A", Scope::Terminal), Some(Command::TermSelectAll));
        assert_eq!(in_scope("Ctrl+A", Scope::Files), Some(Command::FilesSelectAll));
    }

    /// 7.1.5 : demande de l'utilisateur : Ctrl+A, C, X, V dans la console ; Ctrl+Maj+A
    /// pour le début de ligne. Table : (touche, Ctrl, Alt, Maj) → commande.
    #[test]
    fn v715_console_defaults_table() {
        let b = Bindings::default();
        let at =
            |t: &str, c, a, s, remote| b.terminal_command(&slint_keys::key_press(t, c, a, s, false), remote);
        for (t, shift, want) in [
            ("a", false, Command::TermSelectAll),
            ("c", false, Command::TermCopy),
            ("x", false, Command::TermCut),
            ("v", false, Command::TermPaste),
            ("0", false, Command::TermTextSize),
            ("A", true, Command::TermLineStart),
            ("C", true, Command::TermCopyOnly),
            ("V", true, Command::TermPaste2),
        ] {
            assert_eq!(at(t, true, false, shift, false), Some(want), "{t}");
            // AltGr, Alt ou la touche seule : jamais un raccourci.
            assert_eq!(at(t, true, true, shift, false), None, "AltGr+{t}");
            assert_eq!(at(t, false, true, shift, false), None, "Alt+{t}");
            assert_eq!(at(t, false, false, shift, false), None, "{t} seule");
        }
        assert_eq!(at("\u{F727}", false, false, true, false), Some(Command::TermPaste3));
        // « Ctrl+V envoyé au distant » : seulement Ctrl+V.
        assert_eq!(at("v", true, false, false, true), None);
        assert_eq!(at("V", true, false, true, true), Some(Command::TermPaste2));
        assert_eq!(at("\u{F727}", false, false, true, true), Some(Command::TermPaste3));
        assert_eq!(at("c", true, false, false, true), Some(Command::TermCopy));
        // Modificateurs seuls (Ctrl droit = U+0016) et texte composé : rien.
        for t in ["\u{16}", "\u{10}", "\u{11}", "^a", ""] {
            for m in 0..8_u8 {
                assert_eq!(at(t, m & 1 != 0, m & 2 != 0, m & 4 != 0, false), None, "{t:?} {m}");
            }
        }
    }

    /// 7.1.5 : portées. Console / vue Fichiers : même combinaison permise ;
    /// partout / Fichiers : avertissement ; partout / console : bloquant.
    #[test]
    fn v715_scopes_and_refusals() {
        let p = |s: &str| Combo::parse(s).unwrap();
        let d = defaults();
        let o = Owner::Command;
        // Les défauts ne se gênent pas entre eux.
        let mut v = d.clone();
        assert!(recheck(&mut v).is_empty());
        assert_eq!(v.len(), d.len());
        for (me, combo, want) in [
            (Command::TermSelectAll, "F6", vec![]),
            (Command::FilesMove, "Ctrl+C", vec![]),
            (Command::FilesCopy, "Ctrl+Maj+F", vec![Conflict::HiddenInFiles(o(Command::ToggleConsoleFiles))]),
            (Command::LockNow, "Ctrl+R", vec![Conflict::KeptInFiles(o(Command::FilesRefresh))]),
            (Command::LockNow, "Ctrl+C", vec![Conflict::Assigned(o(Command::TermCopy))]),
            (Command::TermCopy, "Ctrl+Maj+T", vec![Conflict::Assigned(o(Command::NewTerminal))]),
            (Command::FilesCopy, "Ctrl+Maj+P", vec![Conflict::Palette]),
            (Command::TermPaste, "Ctrl+Maj+P", vec![Conflict::Palette]),
            // La palette ne partage avec personne, pas même la vue Fichiers.
            (
                Command::Palette,
                "Ctrl+A",
                vec![
                    Conflict::Assigned(o(Command::TermSelectAll)),
                    Conflict::Assigned(o(Command::FilesSelectAll)),
                ],
            ),
            (Command::Palette, "Ctrl+R", vec![Conflict::Assigned(o(Command::FilesRefresh))]),
            // Lettre seule : permise dans la vue Fichiers (aucun champ de saisie).
            (Command::FilesCopy, "K", vec![]),
        ] {
            assert_eq!(classify(&p(combo), &d, o(me), None), want, "{me:?} {combo}");
        }
        // Jamais déclenchables : refus, sans « Réaffecter ».
        for (me, combo) in [
            (Command::TermCopy, "C"),
            (Command::TermCopy, "Alt+K"),
            (Command::TermPaste, "Ctrl+Alt+K"),
            (Command::TermPaste, "Ctrl+Win+K"),
            (Command::Palette, "Échap"),
            (Command::Palette, "Alt+K"),
            (Command::Palette, "Win+F9"),
            (Command::FilesCopy, "Haut"),
            (Command::FilesCopy, "Maj+Tab"),
            (Command::FilesDelete, "Entrée"),
        ] {
            let c = classify(&p(combo), &[], o(me), None);
            assert_eq!(c.first(), Some(&Conflict::Unusable(me.scope())), "{me:?} {combo}");
            assert!(c[0].is_refusal() && c[0].is_blocking());
            // Un fichier écrit à la main ne l'impose pas non plus : défaut gardé.
            let (b, rejected) = Bindings::from_entries([(me.id(), combo)]);
            assert_eq!((b, rejected), (Bindings::default(), 1), "{me:?} {combo}");
        }
        // La palette n'est jamais vide, quoi que dise le fichier.
        for v in ["", "  ", "Hyper+P"] {
            let (b, _) = Bindings::from_entries([("palette", v)]);
            assert_eq!(b.map.get(&Command::Palette), Some(&p("Ctrl+Maj+P")), "{v:?}");
        }
        let (b, _) = Bindings::from_entries([("palette", "Ctrl+Maj+K")]);
        assert_eq!(b.map.get(&Command::Palette), Some(&p("Ctrl+Maj+K")));
        // Doublon écrit à la main : c'est l'autre qui est vidé, même placé avant.
        let mut v = vec![(o(Command::LockNow), p("Ctrl+Maj+P")), (o(Command::Palette), p("Ctrl+Maj+P"))];
        let cleared = recheck(&mut v);
        assert_eq!(v, [(o(Command::Palette), p("Ctrl+Maj+P"))]);
        assert_eq!(cleared.len(), 1);
        assert!(cleared[0].0 == o(Command::LockNow) && cleared[0].1.contains("palette"));
        // Une commande vidée par l'utilisateur ne revient pas.
        let (b, _) = Bindings::from_entries([("console-tout-selectionner", "")]);
        assert_eq!(b.command_for(&p("Ctrl+A"), Scope::Terminal), None);
        assert_eq!(b.command_for(&p("Ctrl+A"), Scope::Files), Some(Command::FilesSelectAll));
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
        // 7.1.5 : + les 23 anciens raccourcis fixes et nouveaux de la console.
        assert_eq!(with_default.len(), 15 + 23);
        assert_eq!(b.map.len(), 16 + 23);
        assert_eq!(b.defaulted, with_default);
        assert!(w.unwrap().contains("2 raccourci"));
        // Revérification : doublons vidés, le reste gardé (F5 est partagé avec
        // la vue Fichiers).
        let p = |s: &str| Combo::parse(s).unwrap();
        let mut v = vec![
            (Owner::Command(Command::CloseTab), p("Ctrl+Maj+W")),
            (Owner::Command(Command::FilesCopy), p("F5")),
            (Owner::Command(Command::LockNow), p("Ctrl+F9")),
            (Owner::Action(1), p("Ctrl+F9")),
            (Owner::Action(2), p("Ctrl+Maj+W")),
            (Owner::Action(3), p("F5")),
        ];
        let cleared = recheck(&mut v);
        assert_eq!(cleared.len(), 2);
        assert_eq!(v.len(), 4);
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
                // 7.1.5 : seule la vue Fichiers partage (F5, Ctrl+A).
                let clash = Owner::Command(*c).excludes(Owner::Command(*c2));
                assert!(k != k2 || !clash, "{c:?} et {c2:?} : même défaut");
            }
            assert!(c.accepts(k), "{c:?} : défaut refusé à la saisie");
            // Alt+Entrée et Ctrl+Alt+H : vue Fichiers seulement, comme avant.
            if c.scope() != Scope::Files {
                assert!(!k.produces_input(), "{c:?} : produit un caractère");
                assert!(k.should_trigger(true), "{c:?} : ne se déclencherait pas dans un terminal");
            }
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
                "console-fichiers",
                "nouveau-terminal",
                "fermer-onglet",
                "cote-a-cote",
                "palette",
                "console-copier",
                "console-copier-2",
                "console-couper",
                "console-coller",
                "console-coller-2",
                "console-coller-3",
                "console-tout-selectionner",
                "console-selectionner-commande",
                "console-debut-ligne",
                "console-taille-texte",
                "fichiers-renommer",
                "fichiers-copier",
                "fichiers-deplacer",
                "fichiers-nouveau-dossier",
                "fichiers-supprimer",
                "fichiers-supprimer-2",
                "fichiers-proprietes",
                "fichiers-caches",
                "fichiers-tout-selectionner",
                "fichiers-actualiser"
            ]
        );
        let d = TempDir::new("shortcuts-v7");
        let path = d.path().join("raccourcis.json");
        let f11 = Combo::parse("F11").unwrap();
        // Fichier absent : défauts (F5, F11, Ctrl+Maj+F11), tous « par défaut ».
        let (b, _) = Bindings::load(&path);
        assert_eq!(b.map.get(&Command::ToggleFullscreen), Some(&f11));
        assert_eq!(b.defaulted.len(), 15 + 23);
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
        assert_eq!(b.defaulted.len(), 14 + 23, "toutes les commandes V7 et 7.1.5 (absentes du fichier V6.1)");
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
            let c = classify(&p(s), &defaults(), a1, None);
            assert!(c.iter().any(Conflict::is_refusal), "{s} doit être refusé");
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

    /// Audit S-1 : la palette garde un raccourci que l'on peut VRAIMENT taper.
    #[test]
    fn v715_palette_combo_is_always_typable() {
        let palette = |v: &str| Bindings::from_entries([("palette", v), ("mode-epure", "")]);
        for v in [
            "Alt+F4",
            "Alt+Maj+F4",
            "Ctrl+Échap",
            "Ctrl+Maj+Échap",
            "Ctrl+漢",
            "F24",
            "Ctrl+Alt+P",
            "Ctrl+Win+P",
            "Ctrl+0",
            "Ctrl+6",
            "Ctrl+Maj+0",
            "Ctrl+~",
            "P",
        ] {
            let (b, rejected) = palette(v);
            assert_eq!(b.map.get(&Command::Palette), Command::Palette.default_combo().as_ref(), "{v}");
            assert_eq!(rejected, 1, "{v} : signalée");
            let c = Combo::parse(v).unwrap();
            let refused = classify(&c, &[], Owner::Command(Command::Palette), None);
            assert_eq!(refused.first(), Some(&Conflict::Unusable(Scope::Global)), "{v}");
        }
        for v in ["Ctrl+K", "Ctrl+Maj+K", "F1", "Maj+F12", "Ctrl+F4"] {
            let (b, rejected) = palette(v);
            assert_eq!((b.map.get(&Command::Palette).copied(), rejected), (Combo::parse(v).ok(), 0), "{v}");
        }
    }
}
