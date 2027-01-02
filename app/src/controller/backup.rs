//! Sauvegarde chiffrée (V2-F6) : export / import.
//!
//! - Contenu : sessions gérées, `meta.json`, `actions.json`, `raccourcis.json`,
//!   `tunnels.json`, `settings.json` (sans position de fenêtre), passphrases
//!   du coffre (déchiffrées pour l'export, REPROTÉGÉES DPAPI à l'import).
//!   Les clés privées ne sont PAS exportées.
//! - Vérification Hello / mot de passe Windows avant l'export et l'import.
//! - Import : aperçu, choix par élément (ignorer / remplacer), tout repasse
//!   par les validateurs, actions importées toujours confirmées.

use std::rc::Rc;
use std::sync::Arc;

use slint::{Model, ModelRc, SharedString, VecModel};
use sshclient_core::actions::{self, Actions};
use sshclient_core::backup::{self, BackupData, BackupSecret, BackupSession, KdfParams};
use sshclient_core::meta::{Meta, SessionMeta};
use sshclient_core::ports::{PasswordOutcome, VerifyOutcome};
use sshclient_core::secret::SecretString;
use sshclient_core::shortcuts::Bindings;
use sshclient_core::ssh_config::{ConfigError, ConfigStore, SessionInput};
use sshclient_core::tunnel::{self, Tunnels};

use super::{App, Ctx};
use crate::i18n::backup as tx;
use crate::settings::Settings;
use crate::ui::ImportRow;

/// Nature d'un élément importé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemKind {
    Session(usize),
    Action(usize),
    Tunnel(usize),
    Secret(usize),
    Shortcuts,
    Settings,
}

/// Élément de l'aperçu d'import.
#[derive(Debug, Clone)]
pub struct ImportItem {
    pub kind: ItemKind,
    pub name: String,
    pub conflict: bool,
    /// `Err` : rejeté par les validateurs (jamais importé).
    pub valid: Result<(), String>,
    pub include: bool,
}

/// Vérification Windows Hello puis mot de passe Windows (3 essais), bloquante ;
/// 7.1.5 `password_first` : ordre inverse, Hello seulement si la saisie est annulée ou
/// impossible (jamais après 3 erreurs). Erreur : le message à afficher.
pub fn verify_identity(ctx: &Ctx, why: &str, password_first: bool) -> Result<(), String> {
    let hello = || ctx.auth.verify(ctx.window(), why) == VerifyOutcome::Verified;
    if !password_first && hello() {
        return Ok(());
    }
    for _ in 0..sshclient_core::limits::MAX_WINDOWS_PASSWORD_FAILURES {
        let refused = match ctx.auth.verify_windows_password(ctx.window(), why) {
            // 7.1.2 : compte sans mot de passe confirmé par Windows.
            PasswordOutcome::Valid | PasswordOutcome::BlankAccount { .. } => return Ok(()),
            PasswordOutcome::Incorrect => continue,
            // 7.1.5 : dire quoi faire (mot de passe non rendu, autre compte…).
            PasswordOutcome::Failed(m) => tx::identity_failed(&m),
            PasswordOutcome::Cancelled | PasswordOutcome::NoPassword => tx::identity_refused().into(),
        };
        let rescued = password_first && ctx.auth.hello_available() && hello();
        return if rescued { Ok(()) } else { Err(refused) };
    }
    Err(tx::identity_refused().into())
}

/// Absent ou corrompu : `Null` ; 7.1.5 (relecture R1-A) : illisible : export refusé (une
/// sauvegarde incomplète passait pour complète).
fn read_json(path: &std::path::Path) -> Result<serde_json::Value, String> {
    sshclient_core::appfile::peek_json(path, sshclient_core::limits::MAX_APP_FILE_BYTES).map(|l| l.value)
}

fn store(ctx: &Ctx) -> ConfigStore {
    ConfigStore::new(ctx.config_path(), Arc::clone(&ctx.replacer))
}

/// Rassemble le contenu (bloquant ; à appeler APRÈS vérification de l'identité).
pub fn gather(ctx: &Ctx) -> Result<BackupData, String> {
    let loaded = store(ctx).load().map_err(|e| e.to_string())?;
    let home = ctx.home.clone();
    let sessions = loaded
        .file
        .sessions()
        .into_iter()
        .map(|s| BackupSession {
            hostname: s.host_name.clone().unwrap_or_default(),
            port: s.port.unwrap_or(22),
            user: s.user.clone().unwrap_or_default(),
            identityfile: s
                .identity_file
                .as_deref()
                .map(|p| backup::relativize(p, &home))
                .unwrap_or_default(),
            alias: s.alias,
        })
        .collect();
    let settings = Settings::peek(&ctx.settings_path())?;
    // Ni position de fenêtre, ni empreinte locale de actions.json (propre à ce poste).
    let settings = Settings { window_x: None, window_y: None, actions_sha256: String::new(), ..settings };
    let mut secrets = Vec::new();
    {
        let v = ctx.vault.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // 7.1.1 (audit R2-3) : une passphrase illisible (coffre verrouillé, blob
        // abîmé) n'est plus omise en silence : l'export est refusé (avant :
        // « exportée » sans elle).
        let mut unreadable = 0usize;
        for k in v.key_paths() {
            match v.get(&k) {
                Ok(Some(p)) => secrets.push(BackupSecret {
                    key: backup::relativize(&k, &home),
                    passphrase: p.expose().to_owned(),
                }),
                Ok(None) => {}
                Err(_) => unreadable += 1,
            }
        }
        if unreadable > 0 {
            return Err(tx::vault_unreadable(unreadable));
        }
    }
    Ok(BackupData {
        version: 1,
        sessions,
        meta: read_json(&ctx.meta_path())?,
        actions: read_json(&ctx.data_dir.join(crate::datafiles::ACTIONS))?,
        raccourcis: read_json(&ctx.data_dir.join(crate::datafiles::SHORTCUTS))?,
        tunnels: read_json(&ctx.data_dir.join(crate::datafiles::TUNNELS))?,
        settings: settings_for_backup(&settings),
        secrets,
    })
}

/// V5.2 : champs d'affichage EXCLUS de la sauvegarde (format du clair
/// inchangé depuis la V5.1 ; préférence propre à ce poste).
const DISPLAY_KEYS: [&str; 5] = ["lang", "date_format", "time_format", "size_units", "decimal_separator"];

/// Réglages tels qu'écrits dans la sauvegarde (sans les champs d'affichage ni,
/// V6, ceux d'apparence : clair de la sauvegarde inchangé).
fn settings_for_backup(s: &Settings) -> serde_json::Value {
    let mut v = serde_json::to_value(s).unwrap_or(serde_json::Value::Null);
    if let Some(o) = v.as_object_mut() {
        for k in DISPLAY_KEYS
            .iter()
            .chain(crate::settings::APPEARANCE_KEYS.iter())
            .chain(crate::settings::LOCAL_SECURITY_KEYS.iter())
        {
            o.remove(*k);
        }
    }
    v
}

fn parse_actions(v: &serde_json::Value) -> Vec<Result<actions::Action, String>> {
    v.get("actions")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .take(sshclient_core::limits::MAX_ACTIONS)
                .map(|x| {
                    serde_json::from_value::<actions::Action>(x.clone())
                        .map_err(|_| tx::action_unreadable().to_owned())
                        .and_then(|a| actions::validate(&a))
                        // V5 : exécutable sur un chemin réseau → élément refusé.
                        .and_then(|a| actions::check_paths(&a).map(|()| a))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_tunnels(v: &serde_json::Value) -> Vec<Result<tunnel::TunnelSpec, String>> {
    v.get("tunnels")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .take(sshclient_core::limits::MAX_TUNNELS)
                .map(|x| {
                    serde_json::from_value::<tunnel::TunnelSpec>(x.clone())
                        .map_err(|_| tx::tunnel_unreadable().to_owned())
                        .and_then(|t| tunnel::validate(&t))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn session_input(s: &BackupSession, home: &std::path::Path) -> SessionInput {
    let opt = |v: &str| Some(v.trim().to_owned()).filter(|x| !x.is_empty());
    SessionInput {
        alias: s.alias.trim().to_owned(),
        host_name: s.hostname.trim().to_owned(),
        port: s.port,
        user: opt(&s.user),
        identity_file: opt(&s.identityfile).map(|p| backup::expand(&p, home)),
    }
}

/// Aperçu : validation de chaque élément et détection des conflits.
pub fn plan(ctx: &Ctx, d: &BackupData) -> Result<Vec<ImportItem>, String> {
    let loaded = store(ctx).load().map_err(|e| e.to_string())?;
    let existing: Vec<String> = loaded.file.sessions().into_iter().map(|s| s.alias).collect();
    let mut items = Vec::new();
    for (i, s) in d.sessions.iter().enumerate().take(sshclient_core::limits::MAX_META_ENTRIES) {
        let conflict = existing.contains(&s.alias);
        let input = session_input(s, &ctx.home);
        let valid = loaded
            .file
            .validate(&input, conflict.then_some(s.alias.as_str()))
            .map_err(|e| e.iter().map(|f| f.message.clone()).collect::<Vec<_>>().join(" ; "));
        items.push(ImportItem {
            kind: ItemKind::Session(i),
            name: s.alias.chars().take(64).collect(),
            conflict,
            include: valid.is_ok() && !conflict,
            valid,
        });
    }
    let cur_actions = Actions::peek(&ctx.data_dir.join(crate::datafiles::ACTIONS))?;
    for (i, a) in parse_actions(&d.actions).into_iter().enumerate() {
        let (name, valid) = match &a {
            Ok(a) => (a.nom.clone(), Ok(())),
            Err(e) => (tx::action_n(i.saturating_add(1)), Err(e.clone())),
        };
        let conflict = cur_actions.list.iter().any(|x| x.nom == name);
        items.push(ImportItem {
            kind: ItemKind::Action(i),
            name,
            conflict,
            include: valid.is_ok() && !conflict,
            valid,
        });
    }
    let cur_tunnels = Tunnels::peek(&ctx.data_dir.join(crate::datafiles::TUNNELS))?;
    for (i, t) in parse_tunnels(&d.tunnels).into_iter().enumerate() {
        let (name, valid) = match &t {
            Ok(t) => (t.nom.clone(), Ok(())),
            Err(e) => (tx::tunnel_n(i.saturating_add(1)), Err(e.clone())),
        };
        let conflict = cur_tunnels.list.iter().any(|x| x.nom == name);
        items.push(ImportItem {
            kind: ItemKind::Tunnel(i),
            name,
            conflict,
            include: valid.is_ok() && !conflict,
            valid,
        });
    }
    {
        let v = ctx.vault.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for (i, s) in d.secrets.iter().enumerate().take(sshclient_core::limits::MAX_SECRETS) {
            let key = backup::expand(&s.key, &ctx.home);
            let valid = if key.trim().is_empty() || key.chars().any(char::is_control) {
                Err(tx::key_path_invalid().to_owned())
            } else if let Err(r) = sshclient_core::localpath::check_local(&key) {
                // V5 : chemin de clé réseau (ou espace en tête) refusé.
                Err(tx::key_path(&r.to_string()))
            } else if s.passphrase.is_empty()
                || s.passphrase.len() > sshclient_core::limits::MAX_PROMPT_INPUT_BYTES
            {
                Err(tx::passphrase_bad().to_owned())
            } else {
                Ok(())
            };
            let conflict = v.has(&key);
            items.push(ImportItem {
                kind: ItemKind::Secret(i),
                name: tx::passphrase_of(&s.key.chars().take(80).collect::<String>()),
                conflict,
                include: valid.is_ok() && !conflict,
                valid,
            });
        }
    }
    if d.raccourcis.is_object() {
        items.push(ImportItem {
            kind: ItemKind::Shortcuts,
            name: tx::item_shortcuts().into(),
            conflict: true,
            valid: Ok(()),
            include: false,
        });
    }
    if d.settings.is_object() {
        items.push(ImportItem {
            kind: ItemKind::Settings,
            name: tx::item_settings().into(),
            conflict: true,
            valid: Ok(()),
            include: false,
        });
    }
    Ok(items)
}

/// Applique les éléments choisis. Écritures atomiques ; `config` sauvegardé
/// (`config.bak-*`) par le magasin ; passphrases reprotégées par le coffre (DPAPI).
pub fn apply(ctx: &Ctx, d: &BackupData, items: &[ImportItem], locked: bool) -> Result<String, String> {
    let chosen = |k: &ItemKind| items.iter().any(|i| i.kind == *k && i.include && i.valid.is_ok());
    let mut report = Vec::new();
    // 7.1.5 (relecture R1-A) : lus AVANT la première écriture : un fichier illisible arrête
    // l'import au lieu d'être remplacé par les seuls éléments importés.
    let mut acts = Actions::peek(&ctx.data_dir.join(crate::datafiles::ACTIONS))?;
    let mut tuns = Tunnels::peek(&ctx.data_dir.join(crate::datafiles::TUNNELS))?;
    let local = Settings::peek(&ctx.settings_path())?;
    // Sessions (+ métadonnées associées).
    let st = store(ctx);
    let loaded = st.load().map_err(|e| e.to_string())?;
    let mut new = loaded.file.clone();
    let mut changed = Vec::new();
    for (i, s) in d.sessions.iter().enumerate() {
        if !chosen(&ItemKind::Session(i)) {
            continue;
        }
        let input = session_input(s, &ctx.home);
        let original = new.sessions().iter().any(|x| x.alias == s.alias).then(|| s.alias.clone());
        match new.upsert(original.as_deref(), &input) {
            Ok(()) => changed.push(input.alias.clone()),
            Err(ConfigError::Invalid(_)) | Err(_) => report.push(tx::session_refused(&s.alias)),
        }
    }
    if !changed.is_empty() {
        st.save(&loaded, &new, &changed).map_err(|e| e.to_string())?;
        report.push(tx::report_sessions(changed.len()));
        // Métadonnées des sessions importées, revalidées.
        let src = serde_json::from_value::<serde_json::Map<String, serde_json::Value>>(
            d.meta.get("sessions").cloned().unwrap_or_default(),
        )
        .unwrap_or_default();
        let mut m = ctx.meta.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for alias in &changed {
            if let Some(v) =
                src.get(alias).and_then(|v| serde_json::from_value::<SessionMeta>(v.clone()).ok())
            {
                let _ = m.set(alias, &v);
            }
        }
        let live: Vec<String> = new.sessions().into_iter().map(|s| s.alias).collect();
        m.save(&ctx.meta_path(), ctx.replacer.as_ref(), live.iter().map(String::as_str))
            .map_err(|e| e.to_string())?;
    }
    // Actions : toujours avec confirmation.
    let parsed = parse_actions(&d.actions);
    let mut n_act = 0usize;
    for (i, a) in parsed.into_iter().enumerate() {
        let (true, Ok(mut a)) = (chosen(&ItemKind::Action(i)), a) else { continue };
        a.confirmer = true;
        a.raccourci.clear();
        acts.remove(acts.list.iter().find(|x| x.nom == a.nom).map(|x| x.id).unwrap_or(0));
        a.id = 0;
        if acts.upsert(&a).is_ok() {
            n_act = n_act.saturating_add(1);
        }
    }
    if n_act > 0 {
        acts.save(&ctx.data_dir.join(crate::datafiles::ACTIONS), ctx.replacer.as_ref())
            .map_err(|e| e.to_string())?;
        report.push(tx::report_actions(n_act));
    }
    // Tunnels.
    let mut n_tun = 0usize;
    for (i, t) in parse_tunnels(&d.tunnels).into_iter().enumerate() {
        let (true, Ok(mut t)) = (chosen(&ItemKind::Tunnel(i)), t) else { continue };
        tuns.remove(tuns.list.iter().find(|x| x.nom == t.nom).map(|x| x.id).unwrap_or(0));
        t.id = 0;
        if tuns.upsert(&t).is_ok() {
            n_tun = n_tun.saturating_add(1);
        }
    }
    if n_tun > 0 {
        tuns.save(&ctx.data_dir.join(crate::datafiles::TUNNELS), ctx.replacer.as_ref())
            .map_err(|e| e.to_string())?;
        report.push(tx::report_tunnels(n_tun));
    }
    // Raccourcis : chaque entrée revalidée.
    if chosen(&ItemKind::Shortcuts) {
        // V7 : mêmes règles que le chargement (`Bindings::from_entries`) : clé
        // absente (sauvegarde d'avant la V7) → défaut, `""` → non assigné,
        // valeur non textuelle ou invalide → écartée.
        let entries: Vec<(String, String)> = d
            .raccourcis
            .get("raccourcis")
            .and_then(|v| v.as_object())
            .map(|obj| {
                obj.iter()
                    .take(sshclient_core::limits::MAX_SHORTCUTS)
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        let (b, _) = Bindings::from_entries(entries);
        b.save(&ctx.data_dir.join(crate::datafiles::SHORTCUTS), ctx.replacer.as_ref())
            .map_err(|e| e.to_string())?;
        report.push(tx::report_shortcuts().into());
    }
    // Réglages : bornés (sanitized), position de fenêtre jamais importée.
    if chosen(&ItemKind::Settings) {
        if let Ok(s) = serde_json::from_value::<Settings>(d.settings.clone()) {
            // L'empreinte de actions.json reste celle de ce poste (jamais importée),
            // comme la langue et les formats d'affichage (V5.2 : hors sauvegarde).
            let mut s = Settings {
                window_x: None,
                window_y: None,
                actions_sha256: local.actions_sha256.clone(),
                ..s
            };
            s.set_display_prefs(local.display_prefs());
            // V6 : apparence (jeu, transparence, police, zoom) propre à ce poste.
            s.keep_appearance_of(&local);
            // 2026-12-12 : politique Windows Hello de ce poste, jamais importée.
            s.keep_local_security_of(&local);
            let s = s.sanitized();
            s.save(&ctx.settings_path(), ctx.replacer.as_ref()).map_err(|e| e.to_string())?;
            report.push(tx::report_settings().into());
        }
    }
    // Passphrases : reprotégées DPAPI par le coffre.
    if !locked {
        let mut v = ctx.vault.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut n = 0usize;
        for (i, s) in d.secrets.iter().enumerate() {
            if chosen(&ItemKind::Secret(i)) {
                let p = SecretString::from_str_copy(&s.passphrase);
                if v.set(&backup::expand(&s.key, &ctx.home), &p).is_ok() {
                    n = n.saturating_add(1);
                }
            }
        }
        if n > 0 {
            report.push(tx::report_passphrases(n));
        }
    }
    Ok(if report.is_empty() { tx::nothing_imported().into() } else { tx::imported(&report.join(", ")) })
}

/// État de l'import en cours (thread UI).
#[derive(Default)]
pub struct BackupState {
    pub data: Option<BackupData>,
    pub items: Vec<ImportItem>,
}

impl App {
    pub fn backup_export_open(self: &Rc<Self>) {
        self.ui.set_bk_import(false);
        self.ui.set_bk_pass1(SharedString::default());
        self.ui.set_bk_pass2(SharedString::default());
        self.ui.set_bk_error(SharedString::default());
        self.ui.set_bk_busy(false);
        self.ui.set_backup_visible(true);
    }

    pub fn backup_import_open(self: &Rc<Self>) {
        self.ui.set_bk_import(true);
        self.ui.set_bk_pass1(SharedString::default());
        self.ui.set_bk_pass2(SharedString::default());
        self.ui.set_bk_error(SharedString::default());
        self.ui.set_bk_busy(false);
        self.ui.set_backup_visible(true);
    }

    pub fn backup_cancel(self: &Rc<Self>) {
        self.ui.set_bk_pass1(SharedString::default());
        self.ui.set_bk_pass2(SharedString::default());
        self.ui.set_backup_visible(false);
        self.ui.set_import_visible(false);
        self.st.borrow_mut().backup = BackupState::default();
    }

    /// Bouton principal de la fenêtre de sauvegarde (export ou import).
    pub fn backup_go(self: &Rc<Self>) {
        let p1 = SecretString::new(self.ui.get_bk_pass1().to_string());
        let p2 = SecretString::new(self.ui.get_bk_pass2().to_string());
        self.ui.set_bk_pass1(SharedString::default());
        self.ui.set_bk_pass2(SharedString::default());
        let import = self.ui.get_bk_import();
        // Export : mot de passe non trivial ; import : bornes seules (anciens fichiers).
        let checked = if import { backup::check_password(&p1) } else { backup::check_new_password(&p1) };
        if let Err(e) = checked {
            self.ui.set_bk_error(e.into());
            return;
        }
        if !import && p1.expose() != p2.expose() {
            self.ui.set_bk_error(tx::passwords_differ().into());
            return;
        }
        drop(p2);
        self.ui.set_bk_busy(true);
        let ctx = self.ctx.clone();
        let password_first = self.st.borrow().settings.password_first();
        if import {
            self.blocking(
                move || -> Result<(BackupData, Vec<ImportItem>), String> {
                    let path = sshclient_platform::filedialog::pick_file(
                        ctx.window(),
                        tx::pick_title(),
                        Some(&ctx.home),
                    )
                    .ok_or(tx::import_canceled())?;
                    let bytes = sshclient_core::appfile::read_bounded(
                        &path,
                        sshclient_core::limits::MAX_BACKUP_BYTES,
                    )
                    .map_err(|e| tx::read_failed(&e.to_string()))?;
                    backup::read_params(&bytes)?;
                    verify_identity(&ctx, tx::why_import(), password_first)?;
                    let plain = backup::open(&p1, &bytes)?;
                    let data = backup::from_json(&plain)?;
                    let items = plan(&ctx, &data)?;
                    Ok((data, items))
                },
                |app, r| {
                    app.ui.set_bk_busy(false);
                    // 7.1.1 (audit R2-3) : verrouillé pendant l'import : le résultat
                    // (passphrases déchiffrées) est détruit ici, jamais réinstallé.
                    if app.is_locked_now() {
                        drop(r);
                        return;
                    }
                    match r {
                        Ok((data, items)) => {
                            app.ui.set_backup_visible(false);
                            app.st.borrow_mut().backup = BackupState { data: Some(data), items };
                            app.import_refresh();
                            app.ui.set_import_visible(true);
                        }
                        Err(e) => app.ui.set_bk_error(e.into()),
                    }
                },
            );
        } else {
            self.blocking(
                move || -> Result<String, String> {
                    verify_identity(&ctx, tx::why_export(), password_first)?;
                    let data = gather(&ctx)?;
                    let json = backup::to_json(&data)?;
                    drop(data);
                    let file = backup::seal(&p1, KdfParams::default(), json.expose())?;
                    drop(json);
                    let path = sshclient_platform::filedialog::save_file(
                        ctx.window(),
                        tx::save_title(),
                        Some(&ctx.home),
                        // Nom proposé : inchangé quelle que soit la langue.
                        "sshclient-sauvegarde.sshcbk",
                        (tx::filter_label(), "*.sshcbk"),
                        "sshcbk",
                    )
                    .ok_or(tx::export_canceled())?;
                    if path.exists() {
                        // Jamais d'écrasement silencieux : nom libre suivant.
                        return Err(tx::already_exists(&path.display().to_string()));
                    }
                    sshclient_core::appfile::write_atomic(&path, &file, ctx.replacer.as_ref())
                        .map_err(|e| e.to_string())?;
                    Ok(path.display().to_string())
                },
                |app, r| {
                    app.ui.set_bk_busy(false);
                    // 7.1.1 (audit R2-3) : verrouillé entre-temps : rien d'affiché.
                    if app.is_locked_now() {
                        return;
                    }
                    match r {
                        Ok(p) => {
                            app.ui.set_backup_visible(false);
                            app.journal("sauvegarde", "-", "exportée");
                            app.message(tx::exported_title(), tx::exported_text(&p), false);
                        }
                        Err(e) => app.ui.set_bk_error(e.into()),
                    }
                },
            );
        }
    }

    fn import_refresh(&self) {
        let rows: Vec<ImportRow> = self
            .st
            .borrow()
            .backup
            .items
            .iter()
            .map(|i| ImportRow {
                name: i.name.as_str().into(),
                status: match (&i.valid, i.conflict) {
                    (Err(e), _) => tx::row_rejected(e).into(),
                    (Ok(()), true) => tx::row_exists().into(),
                    (Ok(()), false) => tx::row_new().into(),
                },
                include: i.include,
                enabled: i.valid.is_ok(),
            })
            .collect();
        self.ui.set_import_rows(ModelRc::new(VecModel::from(rows)));
    }

    pub fn import_toggle(self: &Rc<Self>, i: i32) {
        if let Some(it) = usize::try_from(i).ok().and_then(|i| {
            self.st.borrow_mut().backup.items.get_mut(i).map(|x| {
                if x.valid.is_ok() {
                    x.include = !x.include;
                }
                x.include
            })
        }) {
            let m = self.ui.get_import_rows();
            if let Some(mut row) = m.row_data(usize::try_from(i).unwrap_or(0)) {
                row.include = it;
                m.set_row_data(usize::try_from(i).unwrap_or(0), row);
            }
        }
    }

    pub fn import_apply(self: &Rc<Self>) {
        let Some(data) = self.st.borrow_mut().backup.data.take() else { return };
        let items = std::mem::take(&mut self.st.borrow_mut().backup.items);
        let locked = self.st.borrow().locked_mode;
        let n_actions = items.iter().filter(|i| matches!(i.kind, ItemKind::Action(_)) && i.include).count();
        let shortcuts = items.iter().any(|i| matches!(i.kind, ItemKind::Shortcuts) && i.include);
        let ctx = self.ctx.clone();
        let saved = self.st.borrow().act.saved.clone();
        self.ui.set_import_visible(false);
        self.blocking(
            move || {
                // Jamais pendant un enregistrement des actions et raccourcis.
                let _one_at_a_time = saved.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                apply(&ctx, &data, &items, locked)
            },
            move |app, r| match r {
                Ok(report) => {
                    app.journal("sauvegarde", "-", "importée");
                    let warn = if n_actions > 0 { tx::actions_warning() } else { "" };
                    app.load_sessions();
                    // actions.json vient d'être écrit par l'application : son empreinte devient la référence.
                    let (acts, _, fp) =
                        Actions::load_trusted(&app.ctx.data_dir.join(crate::datafiles::ACTIONS));
                    let (tuns, _) = Tunnels::load(&app.ctx.data_dir.join(crate::datafiles::TUNNELS));
                    app.set_actions_fingerprint(fp);
                    app.st.borrow_mut().act.actions = acts;
                    // 7.1.5 : raccourcis importés actifs tout de suite (avant, ceux en
                    // mémoire les écrasaient au premier enregistrement).
                    if shortcuts {
                        let (b, _) = Bindings::load(&app.ctx.data_dir.join(crate::datafiles::SHORTCUTS));
                        app.st.borrow_mut().act.bindings = b;
                    }
                    app.st.borrow_mut().tun.list = tuns;
                    // Raccourcis retirés (déjà pris) : dits, jamais perdus en silence.
                    let lost: String =
                        app.st.borrow_mut().act.recheck_all().iter().map(|m| format!("\n{m}")).collect();
                    app.message(tx::import_done(), format!("{report}{warn}{lost}"), false);
                    app.refresh_action_bar();
                    let (m, _) = Meta::load(&app.ctx.meta_path());
                    *app.ctx.meta.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = m;
                }
                Err(e) => app.message(tx::import_failed(), e, true),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sshclient_core::ports::fake::{FakeSecretStore, ScriptedAuthenticator};
    use sshclient_core::ports::RenameReplacer;
    use sshclient_core::testutil::TempDir;
    use sshclient_core::vault::Vault;

    fn ctx(d: &TempDir, rt: &tokio::runtime::Runtime, name: &str) -> Ctx {
        let root = d.path().join(name);
        let ssh = root.join(".ssh");
        let data = root.join("data");
        std::fs::create_dir_all(&ssh).unwrap();
        let (vault, _) = Vault::load(
            data.join("secrets.json"),
            root.clone(),
            Arc::new(FakeSecretStore),
            Arc::new(RenameReplacer),
        );
        Ctx::new(
            ssh,
            data,
            "alice".into(),
            Arc::new(ScriptedAuthenticator::new(vec![VerifyOutcome::Verified], vec![])),
            vault,
            Arc::new(RenameReplacer),
            rt.handle().clone(),
            false,
            Meta::default(),
            sshclient_core::journal::Journal::disabled(),
        )
    }

    /// Relecture 7.1.5 (E-4) : la raison donnée par Windows est affichée ; annulation et
    /// 3 erreurs : refus.
    #[test]
    fn v715_identity_failure_says_why() {
        let d = TempDir::new("backup-identity");
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut a = ctx(&d, &rt, "a");
        for (answers, expected) in [
            (vec![PasswordOutcome::Failed("quoi faire".into())], Err(tx::identity_failed("quoi faire"))),
            (vec![PasswordOutcome::Cancelled], Err(tx::identity_refused().into())),
            (vec![PasswordOutcome::Incorrect; 3], Err(tx::identity_refused().into())),
            (vec![PasswordOutcome::Incorrect, PasswordOutcome::Valid], Ok(())),
        ] {
            a.auth = Arc::new(ScriptedAuthenticator::new(vec![VerifyOutcome::Unavailable], answers));
            assert_eq!(verify_identity(&a, "test", false), expected);
        }
        assert!(tx::identity_failed("quoi faire").ends_with("quoi faire"));
        // 7.1.5 : mot de passe d'abord : Hello en secours après une annulation ou une
        // réponse illisible, jamais après 3 erreurs ni s'il est absent.
        use PasswordOutcome::{Cancelled, Failed, Incorrect, Valid};
        use VerifyOutcome::{Refused, Unavailable, Verified};
        for (hello, answers, ok) in [
            (Refused, vec![Valid], true),
            (Verified, vec![Cancelled], true),
            (Verified, vec![Failed("illisible".into())], true),
            (Refused, vec![Cancelled], false),
            (Unavailable, vec![Cancelled], false),
            (Verified, vec![Incorrect; 3], false),
        ] {
            let what = format!("{hello:?} {answers:?}");
            a.auth = Arc::new(ScriptedAuthenticator::new(vec![hello], answers));
            assert_eq!(verify_identity(&a, "test", true).is_ok(), ok, "{what}");
        }
    }

    /// 7.1.1 (audit R2-3) : coffre verrouillé ou blob illisible : `gather` refuse
    /// (avant : passphrase omise en silence, sauvegarde « exportée » sans elle).
    #[test]
    fn v711_gather_refuses_unreadable_passphrases() {
        let d = TempDir::new("backup-app-v711");
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let a = ctx(&d, &rt, "a");
        std::fs::write(a.config_path(), "Host web\n  HostName web.example\n").unwrap();
        let key = format!("{}/.ssh/id", a.home.display());
        a.vault.lock().unwrap().set(&key, &SecretString::from_str_copy("PASS-DE-TEST-123")).unwrap();
        // Coffre ouvert : la passphrase est exportée.
        assert_eq!(gather(&a).unwrap().secrets.len(), 1);
        // Coffre verrouillé : refus explicite, aucune sauvegarde incomplète.
        a.vault.lock().unwrap().lock();
        let e = gather(&a).expect_err("coffre verrouillé : export refusé");
        assert!(e.contains('1'), "{e}");
        assert!(!e.contains("PASS-DE-TEST"), "aucun secret dans le message");
        a.vault.lock().unwrap().unlock();
        assert_eq!(gather(&a).unwrap().secrets.len(), 1);
    }

    #[test]
    fn export_import_with_conflicts_invalid_items_and_reprotection() {
        let d = TempDir::new("backup-app");
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let a = ctx(&d, &rt, "a");
        std::fs::write(
            a.config_path(),
            format!(
                "Host web\n  HostName web.example\n  User u\n  IdentityFile {}/.ssh/id\n\nHost db\n  HostName db.example\n",
                a.home.display().to_string().replace('\\', "/")
            ),
        )
        .unwrap();
        a.vault
            .lock()
            .unwrap()
            .set(&format!("{}/.ssh/id", a.home.display()), &SecretString::from_str_copy("PASS-DE-TEST-123"))
            .unwrap();
        std::fs::create_dir_all(&a.data_dir).unwrap();
        std::fs::write(
            a.data_dir.join("actions.json"),
            r#"{"actions":[{"id":1,"nom":"ok","type":"distante","session":"web","commande":"uptime","confirmer":false},{"id":2,"nom":"","type":"distante","session":"web","commande":"x"}]}"#,
        )
        .unwrap();
        // V4 H : disposition mémorisée valide (web) et hostile (db) : l'import revalide.
        std::fs::write(
            a.meta_path(),
            r#"{"version":1,"sessions":{"web":{"disposition":"cote","ratio":0.3},"db":{"favori":true,"disposition":"diagonale\u0000","ratio":7}}}"#,
        )
        .unwrap();
        assert_eq!(verify_identity(&a, "test", false), Ok(()));
        let data = gather(&a).unwrap();
        assert_eq!(data.sessions.len(), 2);
        assert_eq!(data.sessions[0].identityfile, "~/.ssh/id", "chemin relatif au profil");
        assert_eq!(data.secrets.len(), 1);
        // Chiffré puis relu.
        let json = backup::to_json(&data).unwrap();
        let file = backup::seal(
            &SecretString::from_str_copy("mot-de-passe-solide"),
            KdfParams { mem_kib: 8192, iterations: 1, parallelism: 1 },
            json.expose(),
        )
        .unwrap();
        let data = backup::from_json(
            &backup::open(&SecretString::from_str_copy("mot-de-passe-solide"), &file).unwrap(),
        )
        .unwrap();

        // Profil cible : « web » existe déjà (conflit), « db » est nouveau.
        let b = ctx(&d, &rt, "b");
        std::fs::write(b.config_path(), "Host web\n  HostName autre.example\n").unwrap();
        let mut items = plan(&b, &data).unwrap();
        let web = items.iter().position(|i| i.name == "web").unwrap();
        assert!(items[web].conflict && !items[web].include, "conflit : ignoré par défaut");
        let bad_action = items.iter().find(|i| matches!(i.kind, ItemKind::Action(_)) && i.valid.is_err());
        assert!(bad_action.is_none() || !bad_action.unwrap().include);
        // L'action invalide (nom vide) est rejetée dès l'aperçu ou absente.
        assert_eq!(items.iter().filter(|i| matches!(i.kind, ItemKind::Action(_))).count(), 2);
        assert!(items.iter().any(|i| matches!(i.kind, ItemKind::Action(_)) && i.valid.is_err()));
        // L'utilisateur choisit de remplacer « web ».
        items[web].include = true;
        let report = apply(&b, &data, &items, false).unwrap();
        assert!(report.contains("2 sessions"), "{report}");
        let cfg = std::fs::read_to_string(b.config_path()).unwrap();
        assert!(cfg.contains("web.example") && cfg.contains("db.example"));
        // Chemin `~` réexpansé vers le profil courant.
        assert!(cfg.contains(&b.home.display().to_string().replace('\\', "/")), "{cfg}");
        // V4 H : disposition importée revalidée (valide gardée, hostile ignorée).
        let (meta, _) = Meta::load(&b.meta_path());
        let web = meta.get("web");
        assert_eq!(web.disposition, Some(sshclient_core::meta::Disposition::Cote));
        assert!((web.ratio.unwrap() - 0.3).abs() < 1e-6);
        let db = meta.get("db");
        assert!(db.favori && db.disposition.is_none() && db.ratio.is_none());
        // Action importée : confirmation forcée.
        let (acts, _) = Actions::load(&b.data_dir.join("actions.json"));
        assert_eq!(acts.list.len(), 1);
        assert!(acts.list[0].confirmer);
        // Passphrase reprotégée par le coffre (faux coffre ici ; vrai DPAPI : test platform).
        let v = b.vault.lock().unwrap();
        assert_eq!(
            v.get(&format!("{}/.ssh/id", b.home.display())).unwrap().unwrap().expose(),
            "PASS-DE-TEST-123"
        );
        let raw = std::fs::read(b.data_dir.join("secrets.json")).unwrap();
        assert!(!raw.windows(16).any(|w| w == b"PASS-DE-TEST-123"));
    }

    /// V5 : sauvegarde contenant des chemins réseau (clé d'une session,
    /// chemin de clé d'une passphrase, exécutable d'une action locale) :
    /// chaque élément fautif est refusé dans l'aperçu (« invalide »), jamais
    /// importé ; le reste s'importe normalement.
    /// 7.1.5 (relecture R1-A) : fichier illisible : ni export incomplet, ni import qui le
    /// remplace ; lisible de nouveau, rien n'a changé.
    #[test]
    fn v715_unreadable_file_stops_export_and_import() {
        let d = TempDir::new("backup-v715");
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let b = ctx(&d, &rt, "b");
        std::fs::write(b.config_path(), "").unwrap();
        std::fs::create_dir_all(&b.data_dir).unwrap();
        let kept = br#"{"version":1,"actions":[]}"#;
        for name in ["actions.json", "tunnels.json", "settings.json"] {
            let p = b.data_dir.join(name);
            let data = gather(&b).unwrap();
            let (out, imp) = sshclient_core::testutil::unreadable_while(&p, kept, || {
                (gather(&b).map(|_| ()), apply(&b, &data, &[], false))
            })
            .unwrap();
            assert!(out.unwrap_err().contains(name) && imp.unwrap_err().contains(name));
            assert_eq!(std::fs::read(&p).unwrap(), kept);
            std::fs::remove_file(&p).unwrap();
        }
    }

    #[test]
    fn v5_import_network_paths_refused() {
        let d = TempDir::new("backup-v5-unc");
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let b = ctx(&d, &rt, "b");
        std::fs::write(b.config_path(), "").unwrap();
        let session = |alias: &str, key: &str| BackupSession {
            alias: alias.into(),
            hostname: format!("{alias}.example"),
            port: 22,
            user: "u".into(),
            identityfile: key.into(),
        };
        let secret = |key: &str| BackupSecret { key: key.into(), passphrase: "PASS-DE-TEST-456".into() };
        let data = BackupData {
            version: 1,
            sessions: vec![
                session("bonne", "~/.ssh/id"),
                session("unc", r"\\hote-v5-inexistant\partage\id"),
                session("unc2", "//hote-v5-inexistant/p/id"),
            ],
            actions: serde_json::json!({"actions": [
                {"id": 1, "nom": "locale-ok", "type": "locale", "commande": r"C:\Windows\System32\cmd.exe"},
                {"id": 2, "nom": "locale-unc", "type": "locale", "commande": r"\\hote-v5-inexistant\p\x.exe"},
            ]}),
            secrets: vec![secret("~/.ssh/id"), secret(r"\\?\UNC\hote-v5-inexistant\p\id")],
            ..BackupData::default()
        };
        let t0 = std::time::Instant::now();
        let items = plan(&b, &data).unwrap();
        assert!(t0.elapsed() < std::time::Duration::from_secs(2), "aucun accès réseau");
        let by_kind = |k: ItemKind| items.iter().find(|i| i.kind == k).unwrap();
        // Sessions 1 et 2, action 2 (affichée « action 2 », comme les autres
        // éléments invalides), passphrase 2.
        for bad in [ItemKind::Session(1), ItemKind::Session(2), ItemKind::Action(1), ItemKind::Secret(1)] {
            let i = by_kind(bad);
            assert!(i.valid.is_err() && !i.include, "{} : {:?}", i.name, i.valid);
            assert!(i.valid.as_ref().unwrap_err().contains("réseau"), "{} : {:?}", i.name, i.valid);
        }
        assert_eq!(by_kind(ItemKind::Action(1)).name, "action 2");
        for good in ["bonne", "locale-ok"] {
            assert!(items.iter().find(|i| i.name == good).unwrap().include, "{good}");
        }
        // Même si l'utilisateur coche un élément refusé, il n'est jamais importé.
        let mut items = items;
        for i in &mut items {
            i.include = true;
        }
        let report = apply(&b, &data, &items, false).unwrap();
        assert!(report.contains("1 session") && report.contains("1 action ("), "{report}");
        let cfg = std::fs::read_to_string(b.config_path()).unwrap();
        assert!(cfg.contains("bonne.example") && !cfg.contains("hote-v5"), "{cfg}");
        let (acts, _) = Actions::load(&b.data_dir.join("actions.json"));
        assert_eq!(acts.list.len(), 1);
        assert_eq!(acts.list[0].nom, "locale-ok");
        let v = b.vault.lock().unwrap();
        assert!(v.get(r"\\?\UNC\hote-v5-inexistant\p\id").unwrap().is_none());
    }
}
