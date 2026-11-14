//! Actions en un clic (V2-F3) : `<data>\actions.json`.
//!
//! - Créées par l'utilisateur uniquement, toujours silencieuses : résultat
//!   résumé (code + première ligne nettoyée ≤ 200 caractères) et détails
//!   nettoyés ≤ 4 Kio.
//! - Distante : canal `exec` (voir `ssh::exec`). JAMAIS de mot de passe sudo.
//! - Locale : exécutable + arguments (champs séparés), sans shell, fenêtre
//!   cachée, tuée au délai ; aucune sortie lue (seul le code de retour).

use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::appfile;
use crate::limits::{
    DEFAULT_ACTION_TIMEOUT_S, MAX_ACTIONS, MAX_ACTION_COMMAND_BYTES, MAX_ACTION_OUTPUT_BYTES,
    MAX_ACTION_SUMMARY_CHARS, MAX_ACTION_TIMEOUT_S, MAX_APP_FILE_BYTES, MIN_ACTION_TIMEOUT_S,
};
use crate::meta::clean_name;
use crate::ports::FileReplacer;

/// Type d'action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ActionKind {
    #[serde(rename = "distante")]
    #[default]
    Remote,
    #[serde(rename = "locale")]
    Local,
}

fn default_true() -> bool {
    true
}
fn default_delay() -> u32 {
    DEFAULT_ACTION_TIMEOUT_S
}

/// Une action (format de `actions.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub id: u64,
    pub nom: String,
    #[serde(rename = "type")]
    pub kind: ActionKind,
    /// Alias de session (distante).
    #[serde(default)]
    pub session: String,
    /// Commande distante, ou exécutable (locale).
    pub commande: String,
    /// Arguments (locale uniquement), un par élément : jamais concaténés en shell.
    #[serde(default)]
    pub arguments: Vec<String>,
    #[serde(default = "default_delay")]
    pub delai_s: u32,
    #[serde(default = "default_true")]
    pub confirmer: bool,
    /// Raccourci canonique (`Ctrl+Alt+F5`) ou vide.
    #[serde(default)]
    pub raccourci: String,
}

impl Default for Action {
    fn default() -> Self {
        Self {
            id: 0,
            nom: String::new(),
            kind: ActionKind::Remote,
            session: String::new(),
            commande: String::new(),
            arguments: Vec::new(),
            delai_s: DEFAULT_ACTION_TIMEOUT_S,
            confirmer: true,
            raccourci: String::new(),
        }
    }
}

/// Valide et nettoie une action ; message en français sinon.
pub fn validate(a: &Action) -> Result<Action, String> {
    let nom = clean_name(&a.nom).map_err(|e| format!("nom : {e}"))?;
    if nom.is_empty() {
        return Err("nom : obligatoire".into());
    }
    let commande = a.commande.trim().to_owned();
    if commande.is_empty() {
        return Err("commande : obligatoire".into());
    }
    if commande.len() > MAX_ACTION_COMMAND_BYTES {
        return Err(format!("commande : {MAX_ACTION_COMMAND_BYTES} octets au plus"));
    }
    if commande.contains('\0') {
        return Err("commande : caractère nul interdit".into());
    }
    let mut session = String::new();
    let mut arguments = Vec::new();
    match a.kind {
        ActionKind::Remote => {
            session = a.session.trim().to_owned();
            if session.is_empty() || session.len() > 256 || session.chars().any(char::is_control) {
                return Err("session : alias invalide".into());
            }
        }
        ActionKind::Local => {
            if commande.chars().any(char::is_control) {
                return Err("exécutable : caractères de contrôle interdits".into());
            }
            let total: usize = a.arguments.iter().map(String::len).fold(0, usize::saturating_add);
            if total > MAX_ACTION_COMMAND_BYTES || a.arguments.len() > 64 {
                return Err(format!("arguments : {MAX_ACTION_COMMAND_BYTES} octets et 64 arguments au plus"));
            }
            if a.arguments.iter().any(|x| x.contains('\0')) {
                return Err("arguments : caractère nul interdit".into());
            }
            arguments = a.arguments.clone();
        }
    }
    Ok(Action {
        id: a.id,
        nom,
        kind: a.kind,
        session,
        commande,
        arguments,
        delai_s: a.delai_s.clamp(MIN_ACTION_TIMEOUT_S, MAX_ACTION_TIMEOUT_S),
        confirmer: a.confirmer,
        raccourci: a.raccourci.trim().to_owned(),
    })
}

/// Découpe une saisie d'arguments « un par ligne » (champ séparé de l'exécutable).
pub fn split_arguments(input: &str) -> Vec<String> {
    input.lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect()
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct RawFile {
    version: u32,
    actions: Vec<serde_json::Value>,
}

/// Liste des actions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Actions {
    pub list: Vec<Action>,
}

impl Actions {
    /// Charge (absent → vide ; corrompu → quarantaine ; actions invalides ou
    /// en surnombre écartées et comptées).
    pub fn load(path: &Path) -> (Actions, Option<String>) {
        let l = appfile::load_json_tolerant::<RawFile>(path, MAX_APP_FILE_BYTES);
        let mut warning = l.warning;
        let mut list: Vec<Action> = Vec::new();
        let mut rejected = 0usize;
        for v in l.value.actions {
            let parsed = serde_json::from_value::<Action>(v).ok().and_then(|a| validate(&a).ok());
            match parsed {
                Some(a) if list.len() < MAX_ACTIONS && !list.iter().any(|x| x.id == a.id) => list.push(a),
                _ => rejected = rejected.saturating_add(1),
            }
        }
        if rejected > 0 && warning.is_none() {
            warning =
                Some(format!("actions.json : {rejected} action(s) invalide(s) ou en surnombre ignorée(s)."));
        }
        (Actions { list }, warning)
    }

    pub fn get(&self, id: u64) -> Option<&Action> {
        self.list.iter().find(|a| a.id == id)
    }

    fn next_id(&self) -> u64 {
        self.list.iter().map(|a| a.id).max().unwrap_or(0).saturating_add(1)
    }

    /// Ajoute (id attribué, `confirmer` TOUJOURS activé) ou remplace.
    pub fn upsert(&mut self, a: &Action) -> Result<u64, String> {
        let mut a = validate(a)?;
        if let Some(slot) = self.list.iter_mut().find(|x| x.id == a.id && a.id != 0) {
            *slot = a.clone();
            return Ok(a.id);
        }
        if self.list.len() >= MAX_ACTIONS {
            return Err(format!("{MAX_ACTIONS} actions au plus"));
        }
        a.id = self.next_id();
        a.confirmer = true;
        self.list.push(a.clone());
        Ok(a.id)
    }

    /// Duplique (nouvel id, nom suffixé, raccourci vide, confirmation activée).
    pub fn duplicate(&mut self, id: u64) -> Result<u64, String> {
        let mut a = self.get(id).cloned().ok_or("action introuvable")?;
        a.id = 0;
        let base: String = a.nom.chars().take(56).collect();
        a.nom = format!("{base} (copie)");
        a.raccourci.clear();
        self.upsert(&a)
    }

    pub fn remove(&mut self, id: u64) {
        self.list.retain(|a| a.id != id);
    }

    pub fn to_json(&self) -> Vec<u8> {
        let v = serde_json::json!({ "version": 1, "actions": self.list });
        serde_json::to_vec_pretty(&v).unwrap_or_default()
    }

    pub fn save(&self, path: &Path, replacer: &dyn FileReplacer) -> io::Result<()> {
        appfile::write_atomic(path, &self.to_json(), replacer)
    }
}

/// Nettoie une sortie : séquences d'échappement et contrôles retirés (sauf
/// saut de ligne et tabulation), UTF-8 invalide remplacé, ≤ 4 Kio.
pub fn clean_output(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw.get(..MAX_ACTION_OUTPUT_BYTES.min(raw.len())).unwrap_or(&[]));
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // CSI : ESC [ … lettre finale ; OSC : ESC ] … BEL/ST ; autre : 1 caractère.
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for d in chars.by_ref() {
                        if ('@'..='~').contains(&d) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(d) = chars.next() {
                        if d == '\u{7}' {
                            break;
                        }
                        if d == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {
                    chars.next();
                }
            }
        } else if c == '\n' || c == '\t' || !c.is_control() {
            out.push(c);
        }
    }
    out
}

/// Résumé pour la barre d'état : code + première ligne non vide, ≤ 200 caractères.
pub fn summary(name: &str, exit: Option<i64>, details: &str, truncated: bool) -> String {
    let code = match exit {
        Some(c) => format!("code {c}"),
        None => "sans code de retour".to_owned(),
    };
    let first = details.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let mut s = if first.is_empty() {
        format!("« {name} » : {code}")
    } else {
        format!("« {name} » : {code} — {first}")
    };
    if truncated {
        s.push_str(" (sortie tronquée)");
    }
    if s.chars().count() > MAX_ACTION_SUMMARY_CHARS {
        s = s.chars().take(MAX_ACTION_SUMMARY_CHARS.saturating_sub(1)).collect();
        s.push('…');
    }
    s
}

/// Exécution locale : sans shell (sauf si l'exécutable EST un shell),
/// fenêtre cachée, sorties ignorées, tuée au délai ou à l'annulation.
pub async fn run_local(
    exe: &str,
    args: &[String],
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<Option<i64>, String> {
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    {
        /// CREATE_NO_WINDOW : aucune console visible.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("lancement impossible : {e}"))?;
    tokio::select! {
        biased;
        () = cancel.cancelled() => {
            let _ = child.kill().await;
            Err("annulée".into())
        }
        r = tokio::time::timeout(timeout, child.wait()) => match r {
            Ok(Ok(st)) => Ok(st.code().map(i64::from)),
            Ok(Err(e)) => Err(format!("attente impossible : {e}")),
            Err(_) => {
                let _ = child.kill().await;
                Err(format!("délai dépassé ({} s) : processus arrêté", timeout.as_secs()))
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RenameReplacer;
    use crate::testutil::{Rng, TempDir};

    fn remote(nom: &str, cmd: &str) -> Action {
        Action { nom: nom.into(), session: "web".into(), commande: cmd.into(), ..Action::default() }
    }

    #[test]
    fn validation_bounds() {
        assert!(validate(&remote("ok", "uptime")).is_ok());
        assert!(validate(&remote("", "uptime")).is_err());
        assert!(validate(&remote(&"n".repeat(65), "uptime")).is_err());
        assert!(validate(&remote("a\nb", "uptime")).is_err());
        assert!(validate(&remote("ok", "")).is_err());
        assert!(validate(&remote("ok", &"x".repeat(4097))).is_err());
        assert!(validate(&remote("ok", &"x".repeat(4096))).is_ok());
        assert!(validate(&remote("ok", "a\0b")).is_err());
        assert!(validate(&Action { session: String::new(), ..remote("ok", "x") }).is_err());
        let d = validate(&Action { delai_s: 1, ..remote("ok", "x") }).unwrap();
        assert_eq!(d.delai_s, 5);
        let d = validate(&Action { delai_s: 100_000, ..remote("ok", "x") }).unwrap();
        assert_eq!(d.delai_s, 600);
        let l = Action {
            kind: ActionKind::Local,
            commande: "cmd.exe".into(),
            arguments: vec!["x".repeat(5000)],
            ..Action::default()
        };
        assert!(validate(&Action { nom: "l".into(), ..l.clone() }).is_err());
        assert_eq!(split_arguments(" /c \n\n exit 3 \n"), vec!["/c", "exit 3"]);
    }

    #[test]
    fn new_actions_always_confirm_and_roundtrip() {
        let d = TempDir::new("actions");
        let p = d.path().join("actions.json");
        let mut a = Actions::default();
        let id = a
            .upsert(&Action { confirmer: false, ..remote("redémarrer", "sudo systemctl restart x") })
            .unwrap();
        assert!(a.get(id).unwrap().confirmer, "toute nouvelle action est confirmée");
        // Modification explicite : l'utilisateur peut décocher.
        let mut m = a.get(id).unwrap().clone();
        m.confirmer = false;
        a.upsert(&m).unwrap();
        assert!(!a.get(id).unwrap().confirmer);
        let dup = a.duplicate(id).unwrap();
        assert_ne!(dup, id);
        assert!(a.get(dup).unwrap().confirmer);
        assert!(a.get(dup).unwrap().nom.ends_with("(copie)"));
        a.save(&p, &RenameReplacer).unwrap();
        let (l, w) = Actions::load(&p);
        assert!(w.is_none());
        assert_eq!(l, a);
        a.remove(id);
        assert!(a.get(id).is_none());
        // Borne : 64 actions.
        let mut b = Actions::default();
        for i in 0..MAX_ACTIONS {
            b.upsert(&remote(&format!("a{i}"), "x")).unwrap();
        }
        assert!(b.upsert(&remote("trop", "x")).is_err());
    }

    #[test]
    fn corrupt_hostile_files() {
        let d = TempDir::new("actions2");
        let p = d.path().join("actions.json");
        let json = r#"{"actions":[
            {"id":1,"nom":"ok","type":"distante","session":"web","commande":"uptime"},
            {"id":2,"nom":"","type":"distante","session":"web","commande":"x"},
            {"id":3,"nom":"t","type":"inconnu","session":"web","commande":"x"},
            {"id":1,"nom":"doublon","type":"distante","session":"web","commande":"x"},
            "chaine"
        ]}"#;
        std::fs::write(&p, json).unwrap();
        let (l, w) = Actions::load(&p);
        assert_eq!(l.list.len(), 1);
        assert!(l.list[0].confirmer, "confirmer par défaut");
        assert!(w.unwrap().contains("4 action"));
        std::fs::write(&p, vec![b'{'; 2 * 1024 * 1024]).unwrap();
        let (l, w) = Actions::load(&p);
        assert!(l.list.is_empty() && w.unwrap().contains("corrompu"));
        let mut rng = Rng::new(11);
        for _ in 0..50 {
            std::fs::write(&p, rng.texty(300, b"{}[]\":,actionsidnomtypecommande")).unwrap();
            let _ = Actions::load(&p);
        }
    }

    #[test]
    fn output_cleaning_and_summary() {
        let raw = b"\x1b[31mrouge\x1b[0m\r\nligne 2\x07\x1b]0;titre\x07fin\n";
        let c = clean_output(raw);
        assert_eq!(c, "rouge\nligne 2fin\n");
        assert!(clean_output(&vec![b'a'; 10_000]).len() <= MAX_ACTION_OUTPUT_BYTES);
        assert!(clean_output(&[0xff, 0xfe, b'a']).ends_with('a'));
        let s = summary("n", Some(3), "\n  erreur grave \nsuite", false);
        assert_eq!(s, "« n » : code 3 — erreur grave");
        let s = summary("n", Some(0), &"z".repeat(500), true);
        assert_eq!(s.chars().count(), MAX_ACTION_SUMMARY_CHARS);
        assert_eq!(summary("n", None, "", false), "« n » : sans code de retour");
    }

    #[tokio::test]
    async fn local_exit_code_timeout_and_cancel() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let c = CancellationToken::new();
        // Exécutable inoffensif, shell explicitement choisi par l'utilisateur.
        let r = run_local("cmd.exe", &args(&["/c", "exit 3"]), Duration::from_secs(20), &c).await;
        assert_eq!(r, Ok(Some(3)));
        // Délai : processus tué.
        let t0 = std::time::Instant::now();
        let r =
            run_local("cmd.exe", &args(&["/c", "ping -n 30 127.0.0.1 >nul"]), Duration::from_millis(500), &c)
                .await;
        assert!(r.unwrap_err().contains("délai"));
        assert!(t0.elapsed() < Duration::from_secs(10));
        // Annulation.
        let c2 = CancellationToken::new();
        c2.cancel();
        let r =
            run_local("cmd.exe", &args(&["/c", "ping -n 30 127.0.0.1 >nul"]), Duration::from_secs(20), &c2)
                .await;
        assert_eq!(r, Err("annulée".into()));
        // Introuvable : erreur propre.
        assert!(run_local("introuvable-xyz.exe", &[], Duration::from_secs(5), &c).await.is_err());
    }
}
