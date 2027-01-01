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
use crate::display::{lang, plural, tr};
use crate::limits::{
    DEFAULT_ACTION_TIMEOUT_S, MAX_ACTIONS, MAX_ACTION_COMMAND_BYTES, MAX_ACTION_OUTPUT_BYTES,
    MAX_ACTION_SUMMARY_CHARS, MAX_ACTION_TIMEOUT_S, MAX_APP_FILE_BYTES, MIN_ACTION_TIMEOUT_S,
};
use crate::meta::clean_name;
use crate::ports::FileReplacer;
use crate::tr_fmt;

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
    let nom = clean_name(&a.nom).map_err(|e| tr_fmt!("nom : {e}", "name: {e}"))?;
    if nom.is_empty() {
        return Err(tr("nom : obligatoire", "name: required").into());
    }
    let commande = a.commande.trim().to_owned();
    if commande.is_empty() {
        return Err(tr("commande : obligatoire", "command: required").into());
    }
    if commande.len() > MAX_ACTION_COMMAND_BYTES {
        return Err(tr_fmt!(
            "commande : {MAX_ACTION_COMMAND_BYTES} octets au plus",
            "command: {MAX_ACTION_COMMAND_BYTES} bytes at most"
        ));
    }
    if commande.contains('\0') {
        return Err(tr("commande : caractère nul interdit", "command: null character not allowed").into());
    }
    let mut session = String::new();
    let mut arguments = Vec::new();
    match a.kind {
        ActionKind::Remote => {
            session = a.session.trim().to_owned();
            if session.is_empty() || session.len() > 256 || session.chars().any(char::is_control) {
                return Err(tr("session : alias invalide", "session: invalid alias").into());
            }
        }
        ActionKind::Local => {
            if commande.chars().any(char::is_control) {
                return Err(tr(
                    "exécutable : caractères de contrôle interdits",
                    "executable: control characters not allowed",
                )
                .into());
            }
            let total: usize = a.arguments.iter().map(String::len).fold(0, usize::saturating_add);
            if total > MAX_ACTION_COMMAND_BYTES || a.arguments.len() > 64 {
                return Err(tr_fmt!(
                    "arguments : {MAX_ACTION_COMMAND_BYTES} octets et 64 arguments au plus",
                    "arguments: {MAX_ACTION_COMMAND_BYTES} bytes and 64 arguments at most"
                ));
            }
            if a.arguments.iter().any(|x| x.contains('\0')) {
                return Err(tr(
                    "arguments : caractère nul interdit",
                    "arguments: null character not allowed",
                )
                .into());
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

/// V5 : chemins d'une action locale (exécutable ; il n'existe pas de dossier
/// de travail) : chemin réseau refusé (fonction commune, aucun accès disque).
/// Hors de [`validate`] : une action refusée reste CONSERVÉE au chargement
/// (non exécutable, avec un message) au lieu d'être écartée.
pub fn check_paths(a: &Action) -> Result<(), String> {
    if a.kind != ActionKind::Local {
        return Ok(());
    }
    crate::localpath::check_local(a.commande.trim()).map_err(|r| {
        tr_fmt!(
            "exécutable : {r} : « {} »",
            "executable: {r}: “{}”",
            crate::sanitize::clean_display(a.commande.trim(), crate::limits::MAX_PATH_DISPLAY_BYTES)
        )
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

/// Empreinte SHA-256 (hexadécimal minuscule) des octets de `actions.json`.
pub fn fingerprint(bytes: &[u8]) -> String {
    use sha2::Digest;
    data_encoding::HEXLOWER.encode(&sha2::Sha256::digest(bytes))
}

/// Empreinte bien formée (64 caractères hexadécimaux minuscules).
pub fn fingerprint_ok(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// Contrôle d'intégrité de `actions.json` au chargement (V3 B6).
///
/// Limite : un programme malveillant du MÊME compte peut réécrire à la fois
/// `actions.json` et l'empreinte de `settings.json` ; ce garde-fou détecte les
/// modifications accidentelles ou faites par un autre outil, pas ce programme.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Integrity {
    /// Empreinte des octets lus (`None` : fichier absent, illisible ou corrompu).
    pub fingerprint: Option<String>,
    /// Le fichier diffère de la dernière écriture de l'application (ou aucune
    /// empreinte de référence n'existe).
    pub modified: bool,
    /// Actions locales dont la confirmation a été réactivée de force.
    pub forced: Vec<String>,
}

impl Integrity {
    /// Avertissement à afficher (aucun si le fichier est intact).
    pub fn message(&self) -> Option<String> {
        if !self.modified {
            return None;
        }
        let names: Vec<String> = self.forced.iter().take(16).map(|n| tr_fmt!("« {n} »", "“{n}”")).collect();
        let more = self.forced.len().saturating_sub(names.len());
        let joined = names.join(", ");
        let list = if names.is_empty() {
            tr("aucune action locale sans confirmation", "confirmation was already on for every local action")
                .to_owned()
        } else if more > 0 {
            let others = plural(lang(), u64::try_from(more).unwrap_or(u64::MAX), "other", "others");
            let autres = crate::display::fr_n(more, "autre", "autres");
            tr_fmt!(
                "confirmation réactivée pour {joined} et {more} {autres}",
                "confirmation re-enabled for {joined} and {more} {others}"
            )
        } else {
            tr_fmt!("confirmation réactivée pour {joined}", "confirmation re-enabled for {joined}")
        };
        Some(tr_fmt!(
            "actions.json a été modifié en dehors de Sentier (ou n'a pas d'empreinte connue) : {list}.",
            "actions.json was modified outside Sentier (or has no known fingerprint): {list}."
        ))
    }
}

impl Actions {
    /// Charge (absent → vide ; corrompu → quarantaine ; actions invalides ou
    /// en surnombre écartées et comptées).
    pub fn load(path: &Path) -> (Actions, Option<String>) {
        let (l, _) = appfile::load_json_tolerant_raw::<RawFile>(path, MAX_APP_FILE_BYTES);
        Self::from_loaded(l)
    }

    /// Relecture sans remplacer la mémoire (`appfile::peek_json`).
    pub fn peek(path: &Path) -> Result<Actions, String> {
        appfile::peek_json::<RawFile>(path, MAX_APP_FILE_BYTES).map(|l| Self::from_loaded(l).0)
    }

    /// Charge et compare à l'empreinte `expected` de la dernière écriture de
    /// l'application : si le fichier diffère (ou si `expected` est vide ou mal
    /// formée alors que le fichier existe), TOUTE action locale est forcée en
    /// `confirmer = true` (échec fermé). Une seule lecture du fichier.
    pub fn load_verified(path: &Path, expected: &str) -> (Actions, Option<String>, Integrity) {
        let (l, raw) = appfile::load_json_tolerant_raw::<RawFile>(path, MAX_APP_FILE_BYTES);
        let fp = raw.as_deref().map(fingerprint);
        let (mut actions, warning) = Self::from_loaded(l);
        let modified = fp.as_deref().is_some_and(|f| !fingerprint_ok(expected) || f != expected);
        let mut forced = Vec::new();
        if modified {
            for a in actions.list.iter_mut().filter(|a| a.kind == ActionKind::Local && !a.confirmer) {
                a.confirmer = true;
                forced.push(a.nom.clone());
            }
        }
        (actions, warning, Integrity { fingerprint: fp, modified, forced })
    }

    /// Charge un fichier que l'application VIENT d'écrire (import de
    /// sauvegarde) et renvoie l'empreinte des octets lus, nouvelle référence.
    pub fn load_trusted(path: &Path) -> (Actions, Option<String>, Option<String>) {
        let (l, raw) = appfile::load_json_tolerant_raw::<RawFile>(path, MAX_APP_FILE_BYTES);
        let fp = raw.as_deref().map(fingerprint);
        let (a, w) = Self::from_loaded(l);
        (a, w, fp)
    }

    fn from_loaded(l: appfile::Loaded<RawFile>) -> (Actions, Option<String>) {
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
            let what = plural(
                lang(),
                u64::try_from(rejected).unwrap_or(u64::MAX),
                "invalid or excess action",
                "invalid or excess actions",
            );
            let fr = crate::display::fr_n(
                rejected,
                "action invalide ou en surnombre ignorée",
                "actions invalides ou en surnombre ignorées",
            );
            warning =
                Some(tr_fmt!("actions.json : {rejected} {fr}.", "actions.json: {rejected} {what} ignored."));
        }
        // V5 : conservées (fichier et empreinte intacts), refusées à l'exécution.
        let blocked: Vec<String> = list
            .iter()
            .filter(|a| check_paths(a).is_err())
            .take(8)
            .map(|a| tr_fmt!("« {} »", "“{}”", a.nom))
            .collect();
        if !blocked.is_empty() {
            let msg = tr_fmt!(
                "actions.json : exécutable sur un chemin réseau refusé ; ces actions sont conservées mais non \
                 exécutables : {}.",
                "actions.json: executable on a network path rejected; these actions are kept but not \
                 runnable: {}.",
                blocked.join(", ")
            );
            warning = Some(match warning {
                Some(w) => format!("{w} {msg}"),
                None => msg,
            });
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
        check_paths(&a)?;
        if let Some(slot) = self.list.iter_mut().find(|x| x.id == a.id && a.id != 0) {
            *slot = a.clone();
            return Ok(a.id);
        }
        if self.list.len() >= MAX_ACTIONS {
            return Err(tr_fmt!("{MAX_ACTIONS} actions au plus", "{MAX_ACTIONS} actions at most"));
        }
        a.id = self.next_id();
        a.confirmer = true;
        self.list.push(a.clone());
        Ok(a.id)
    }

    /// Duplique (nouvel id, nom suffixé, raccourci vide, confirmation activée).
    pub fn duplicate(&mut self, id: u64) -> Result<u64, String> {
        let mut a = self.get(id).cloned().ok_or(tr("action introuvable", "action not found"))?;
        a.id = 0;
        let base: String = a.nom.chars().take(56).collect();
        a.nom = tr_fmt!("{base} (copie)", "{base} (copy)");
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
        } else if (c == '\n' || c == '\t' || !c.is_control()) && !crate::sanitize::is_format_char(c) {
            // V3 B6 : caractères bidi/format retirés (texte maquillé).
            out.push(c);
        }
    }
    out
}

/// Résumé pour la barre d'état : code + première ligne non vide, ≤ 200 caractères.
pub fn summary(name: &str, exit: Option<i64>, details: &str, truncated: bool) -> String {
    let code = match exit {
        Some(c) => tr_fmt!("code {c}", "code {c}"),
        None => tr("sans code de retour", "no exit code").to_owned(),
    };
    let first = details.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let mut s = if first.is_empty() {
        tr_fmt!("« {name} » : {code}", "“{name}”: {code}")
    } else {
        tr_fmt!("« {name} » : {code} — {first}", "“{name}”: {code} — {first}")
    };
    if truncated {
        s.push_str(tr(" (sortie tronquée)", " (output truncated)"));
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
    // V3 B6 : chemin absolu exigé. Un nom nu (« cmd.exe ») serait cherché
    // d'abord dans le dossier de l'exe de SshClient (Téléchargements…), où un
    // programme homonyme pourrait avoir été déposé.
    // V5 : chemin réseau refusé avant tout lancement (troisième contrôle).
    if let Err(r) = crate::localpath::check_local(exe) {
        return Err(tr_fmt!(
            "exécutable refusé ({r}) : « {} »",
            "executable refused ({r}): “{}”",
            crate::sanitize::clean_display(exe, crate::limits::MAX_PATH_DISPLAY_BYTES)
        ));
    }
    if !Path::new(exe).is_absolute() {
        return Err(tr_fmt!(
            "chemin absolu de l'exécutable requis (ex. C:\\Windows\\System32\\{}) : « {} »",
            "absolute path of the executable required (e.g. C:\\Windows\\System32\\{}): “{}”",
            Path::new(exe).file_name().and_then(|n| n.to_str()).unwrap_or("programme.exe"),
            crate::sftp::names::display_name(exe)
        ));
    }
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    {
        /// CREATE_NO_WINDOW : aucune console visible.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| tr_fmt!("lancement impossible : {e}", "could not start: {e}"))?;
    tokio::select! {
        biased;
        () = cancel.cancelled() => {
            let _ = child.kill().await;
            Err(tr("annulée", "canceled").into())
        }
        r = tokio::time::timeout(timeout, child.wait()) => match r {
            Ok(Ok(st)) => Ok(st.code().map(i64::from)),
            Ok(Err(e)) => Err(tr_fmt!("attente impossible : {e}", "could not wait: {e}")),
            Err(_) => {
                let _ = child.kill().await;
                let secs = timeout.as_secs();
                Err(tr_fmt!(
                    "délai dépassé ({secs} s) : processus arrêté",
                    "timeout exceeded ({secs} s): process stopped"
                ))
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RenameReplacer;
    use crate::testutil::{Rng, TempDir};

    /// 7.1.5 (audit S-4) : illisible au démarrage seulement : jamais écrasé ensuite.
    #[test]
    fn v715_unreadable_file_is_never_overwritten() {
        let d = TempDir::new("actions-v715");
        let p = d.path().join("actions.json");
        let kept = b"contenu de l'utilisateur";
        let (v, w) = crate::testutil::unreadable_while(&p, kept, || Actions::load(&p)).unwrap();
        assert!(w.unwrap().contains("illisible"));
        assert!(v.save(&p, &RenameReplacer).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), kept);
    }

    /// V3 B6 : empreinte SHA-256 de la dernière écriture de l'application.
    #[test]
    fn integrity_fingerprint_forces_confirmation_when_modified() {
        let d = TempDir::new("actions-integrity");
        let p = d.path().join("actions.json");
        let local = |nom: &str| Action {
            nom: nom.into(),
            kind: ActionKind::Local,
            commande: r"C:\Windows\System32\cmd.exe".into(),
            ..Action::default()
        };
        let mut a = Actions::default();
        let l1 = a.upsert(&local("sauvegarde")).unwrap();
        let l2 = a.upsert(&local("nettoyage")).unwrap();
        let r1 = a.upsert(&remote("redémarrer", "systemctl restart x")).unwrap();
        for id in [l1, l2, r1] {
            let mut x = a.get(id).unwrap().clone();
            x.confirmer = false;
            a.upsert(&x).unwrap();
        }
        a.save(&p, &RenameReplacer).unwrap();
        let fp = fingerprint(&a.to_json());
        assert!(fingerprint_ok(&fp));
        assert_eq!(fingerprint(&std::fs::read(&p).unwrap()), fp, "empreinte des octets écrits");

        // Intact : rien de forcé, aucun message.
        let (back, w, i) = Actions::load_verified(&p, &fp);
        assert!(w.is_none() && !i.modified && i.forced.is_empty() && i.message().is_none());
        assert_eq!(i.fingerprint.as_deref(), Some(fp.as_str()));
        assert!(back.list.iter().all(|x| !x.confirmer));

        // Modifié hors de l'application (un octet) : actions LOCALES confirmées de force.
        let mut bytes = std::fs::read(&p).unwrap();
        bytes.extend_from_slice(b"\n");
        std::fs::write(&p, &bytes).unwrap();
        let (back, _, i) = Actions::load_verified(&p, &fp);
        assert!(i.modified);
        assert_eq!(i.forced, vec!["sauvegarde".to_owned(), "nettoyage".to_owned()]);
        assert!(back.list.iter().filter(|x| x.kind == ActionKind::Local).all(|x| x.confirmer));
        assert!(!back.get(r1).unwrap().confirmer, "action distante inchangée");
        let m = i.message().unwrap();
        assert!(
            m.contains("modifié en dehors") && m.contains("« sauvegarde »") && m.contains("« nettoyage »")
        );
        assert_ne!(i.fingerprint.as_deref(), Some(fp.as_str()));

        // Aucune empreinte de référence (passage de V2 à V3) ou empreinte hostile : échec fermé.
        for expected in ["", "zz", &"A".repeat(64), &fp[..63]] {
            let (_, _, i) = Actions::load_verified(&p, expected);
            assert!(i.modified && i.forced.len() == 2, "{expected:?}");
        }
        // Fichier absent : rien à protéger, pas d'alerte.
        let (l, _, i) = Actions::load_verified(&d.path().join("absent.json"), &fp);
        assert!(l.list.is_empty() && !i.modified && i.fingerprint.is_none());
        // Fichier corrompu : quarantaine (comportement existant), pas d'empreinte.
        std::fs::write(&p, b"{pas du json").unwrap();
        let (l, w, i) = Actions::load_verified(&p, &fp);
        assert!(l.list.is_empty() && w.is_some() && i.fingerprint.is_none() && !i.modified);
    }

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
    #[cfg(windows)] // 7.1.2 : test Windows (cmd.exe)
    async fn local_exit_code_timeout_and_cancel() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let c = CancellationToken::new();
        // Exécutable inoffensif, shell explicitement choisi par l'utilisateur.
        let r = run_local(CMD, &args(&["/c", "exit 3"]), Duration::from_secs(20), &c).await;
        assert_eq!(r, Ok(Some(3)));
        // Délai : processus tué.
        let t0 = std::time::Instant::now();
        let r =
            run_local(CMD, &args(&["/c", "ping -n 30 127.0.0.1 >nul"]), Duration::from_millis(500), &c).await;
        assert!(r.unwrap_err().contains("délai"));
        assert!(t0.elapsed() < Duration::from_secs(10));
        // Annulation.
        let c2 = CancellationToken::new();
        c2.cancel();
        let r =
            run_local(CMD, &args(&["/c", "ping -n 30 127.0.0.1 >nul"]), Duration::from_secs(20), &c2).await;
        assert_eq!(r, Err("annulée".into()));
        // Introuvable : erreur propre.
        assert!(run_local(r"C:\introuvable-xyz.exe", &[], Duration::from_secs(5), &c).await.is_err());
        // V3 B6 : nom nu ou chemin relatif refusé AVANT tout lancement.
        for rel in ["cmd.exe", r".\cmd.exe", r"sous\x.exe", "C:cmd.exe"] {
            let e = run_local(rel, &args(&["/c", "exit 3"]), Duration::from_secs(5), &c).await.unwrap_err();
            assert!(e.contains("chemin absolu"), "{rel} : {e}");
        }
    }

    /// V5 : exécutable sur un chemin réseau → refusé à l'enregistrement ;
    /// au chargement CONSERVÉ (empreinte intacte) avec un message ; refusé
    /// immédiatement à l'exécution (aucun lancement, aucun accès réseau).
    #[tokio::test]
    async fn v5_network_executable_kept_not_runnable() {
        let d = TempDir::new("actions-v5-unc");
        let p = d.path().join("actions.json");
        let unc = r"\\hote-v5-inexistant\partage\outil.exe";
        let net = Action {
            nom: "réseau".into(),
            kind: ActionKind::Local,
            commande: unc.into(),
            ..Action::default()
        };
        // Enregistrement refusé (formulaire, duplication, import).
        let mut a = Actions::default();
        let e = a.upsert(&net).unwrap_err();
        assert!(e.contains("chemin réseau refusé"), "{e}");
        assert!(check_paths(&net).is_err());
        for form in [r"//h/p/x.exe", r"\\?\UNC\h\p\x.exe", r"\\.\pipe\x", r"\??\UNC\h\x.exe"] {
            assert!(check_paths(&Action { commande: form.into(), ..net.clone() }).is_err(), "{form}");
        }
        // Une action distante n'a pas d'exécutable local : jamais concernée.
        assert!(check_paths(&remote("r", r"\\x")).is_ok());
        // Fichier écrit par un autre outil (ou une ancienne version) : action conservée.
        let ok = a.upsert(&Action { nom: "ok".into(), commande: CMD.into(), ..net.clone() }).unwrap();
        let mut file = a.clone();
        file.list.push(Action { id: ok + 1, ..net.clone() });
        std::fs::write(&p, file.to_json()).unwrap();
        let fp = fingerprint(&std::fs::read(&p).unwrap());
        let (back, w, integrity) = Actions::load_verified(&p, &fp);
        assert_eq!(back.list.len(), 2, "action conservée");
        assert!(!integrity.modified, "empreinte non invalidée par le marquage");
        let w = w.unwrap();
        assert!(w.contains("non exécutable") && w.contains("« réseau »"), "{w}");
        assert_eq!(fingerprint(&std::fs::read(&p).unwrap()), fp, "fichier inchangé");
        // Exécution : refus immédiat, avant tout lancement.
        let c = CancellationToken::new();
        let t0 = std::time::Instant::now();
        let e = run_local(unc, &[], Duration::from_secs(5), &c).await.unwrap_err();
        assert!(e.contains("chemin réseau refusé"), "{e}");
        assert!(t0.elapsed() < Duration::from_millis(500));
    }

    const CMD: &str = r"C:\Windows\System32\cmd.exe";
}
