//! Sessions = blocs Host gérables de `ssh_config` (F1) et passphrases (F2).
//! Toute lecture/écriture de fichier se fait hors du thread UI.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use slint::SharedString;
use sshclient_core::meta::{parse_tags, validate as validate_meta, Meta, SessionMeta};
use sshclient_core::secret::SecretString;
use sshclient_core::ssh_config::{
    resolve, ConfigError, ConfigStore, Field, FieldError, IdentityAgent, ResolveContext, Session,
    SessionInput,
};

use super::dialogs::DialogSpec;
use super::{App, Ctx};
use crate::i18n::common;
use crate::i18n::sessions as tx;
use crate::ui::FormErrors;

/// Contexte du formulaire ouvert.
pub struct FormCtx {
    /// Alias d'origine (modification) ou `None` (ajout).
    pub original: Option<String>,
    pub original_identity: Option<String>,
}

fn store(ctx: &Ctx) -> ConfigStore {
    ConfigStore::new(ctx.config_path(), Arc::clone(&ctx.replacer))
}

pub fn resolve_ctx(ctx: &Ctx) -> ResolveContext {
    ResolveContext {
        ssh_dir: ctx.ssh_dir.clone(),
        home_dir: ctx.home.clone(),
        local_user: ctx.local_user.clone(),
    }
}

impl App {
    /// (Re)charge `ssh_config` hors du thread UI.
    pub fn load_sessions(self: &Rc<Self>) {
        let ctx = self.ctx.clone();
        self.blocking(
            move || store(&ctx).load(),
            |app, r| match r {
                Ok(loaded) => {
                    {
                        let mut st = app.st.borrow_mut();
                        st.sessions = loaded.file.sessions();
                        st.config = Some(loaded);
                    }
                    app.refresh_session_list();
                    app.initial_statuses();
                    app.refresh_action_bar();
                }
                Err(e) => {
                    app.st.borrow_mut().sessions.clear();
                    app.refresh_session_list();
                    app.message(tx::config_unreadable(), e.to_string(), true);
                }
            },
        );
    }

    pub fn session_new(self: &Rc<Self>) {
        self.open_form(None);
    }

    pub fn session_edit(self: &Rc<Self>, i: i32) {
        if let Some(s) = self.session_at(i) {
            self.open_form(Some(s));
        }
    }

    fn open_form(self: &Rc<Self>, s: Option<Session>) {
        let ui = &self.ui;
        let editing = s.is_some();
        let s = s.unwrap_or_else(|| Session {
            alias: String::new(),
            host_name: None,
            port: Some(22),
            user: None,
            identity_file: None,
            other_directives: Vec::new(),
        });
        let has_stored = s.identity_file.as_deref().is_some_and(|k| match self.ctx.vault.lock() {
            Ok(v) => v.has(k),
            Err(p) => p.into_inner().has(k),
        });
        ui.set_form_editing(editing);
        ui.set_form_alias(s.alias.as_str().into());
        ui.set_form_host(s.host_name.clone().unwrap_or_default().into());
        ui.set_form_port(s.port.unwrap_or(22).to_string().into());
        ui.set_form_user(s.user.clone().unwrap_or_default().into());
        ui.set_form_identity(s.identity_file.clone().unwrap_or_default().into());
        ui.set_form_passphrase(SharedString::default());
        ui.set_form_forget(false);
        ui.set_form_has_stored(has_stored);
        let m = self.ctx.meta.lock().map(|m| m.get(&s.alias)).unwrap_or_default();
        ui.set_form_favorite(m.favori);
        ui.set_form_group(m.groupe.as_str().into());
        ui.set_form_tags(m.tags.join(", ").into());
        ui.set_form_errors(FormErrors::default());
        self.st.borrow_mut().form = Some(FormCtx {
            original: editing.then(|| s.alias.clone()),
            original_identity: s.identity_file.clone(),
        });
        ui.set_form_visible(true);
    }

    pub fn form_cancel(self: &Rc<Self>) {
        self.ui.set_form_passphrase(SharedString::default());
        self.ui.set_form_visible(false);
        self.st.borrow_mut().form = None;
    }

    pub fn form_browse(self: &Rc<Self>) {
        let ctx = self.ctx.clone();
        let start = self.ctx.ssh_dir.clone();
        self.blocking(
            move || {
                sshclient_platform::filedialog::pick_file(ctx.window(), tx::pick_private_key(), Some(&start))
            },
            |app, p| {
                if let Some(p) = p {
                    app.ui.set_form_identity(p.to_string_lossy().replace('\\', "/").into());
                }
            },
        );
    }

    pub fn form_save(self: &Rc<Self>) {
        let ui = &self.ui;
        let mut errors = FormErrors::default();
        let port = match ui.get_form_port().trim().parse::<u16>() {
            Ok(p) if p > 0 => p,
            _ => {
                errors.port = tx::port_invalid().into();
                0
            }
        };
        let opt = |s: SharedString| Some(s.trim().to_owned()).filter(|v| !v.is_empty());
        let input = SessionInput {
            alias: ui.get_form_alias().trim().to_owned(),
            host_name: ui.get_form_host().trim().to_owned(),
            port,
            user: opt(ui.get_form_user()),
            identity_file: opt(ui.get_form_identity()),
        };
        // La passphrase quitte l'UI tout de suite (copie effaçable).
        let pass = SecretString::new(ui.get_form_passphrase().to_string());
        ui.set_form_passphrase(SharedString::default());
        let forget = ui.get_form_forget();
        let Some((original, original_identity)) =
            self.st.borrow().form.as_ref().map(|f| (f.original.clone(), f.original_identity.clone()))
        else {
            return;
        };
        if !pass.is_empty() && input.identity_file.is_none() {
            errors.identity = tx::passphrase_needs_key().into();
        }
        // Validation (sans I/O) sur la configuration chargée.
        if let Some(cfg) = self.st.borrow().config.as_ref() {
            if let Err(list) = cfg.file.validate(&input, original.as_deref()) {
                apply_field_errors(&mut errors, &list);
            }
        }
        let meta = match parse_tags(&ui.get_form_tags()).and_then(|tags| {
            validate_meta(&SessionMeta {
                favori: ui.get_form_favorite(),
                groupe: ui.get_form_group().to_string(),
                tags,
                ..SessionMeta::default()
            })
        }) {
            Ok(m) => m,
            Err(e) => {
                errors.meta = e.into();
                SessionMeta::default()
            }
        };
        if has_errors(&errors) {
            ui.set_form_errors(errors);
            return;
        }
        let locked = self.st.borrow().locked_mode;
        let ctx = self.ctx.clone();
        let renamed = original.clone().map(|o| (o, input.alias.clone()));
        self.blocking(
            move || save_session(&ctx, original, original_identity, input, pass, forget, locked, &meta),
            move |app, r| match r {
                Ok(note) => {
                    if let Some((old, new)) = renamed {
                        app.selection_follows(&old, &new);
                    }
                    app.ui.set_form_visible(false);
                    app.st.borrow_mut().form = None;
                    app.status(note, false);
                    app.load_sessions();
                }
                Err(e) => {
                    let mut errs = FormErrors::default();
                    match e {
                        SaveError::Fields(list) => apply_field_errors(&mut errs, &list),
                        SaveError::Identity(m) => errs.identity = m.into(),
                        SaveError::Other(m) => errs.general = m.into(),
                    }
                    app.ui.set_form_errors(errs);
                }
            },
        );
    }

    pub fn session_delete(self: &Rc<Self>, i: i32) {
        let Some(s) = self.session_at(i) else { return };
        let spec = DialogSpec {
            title: tx::delete_title(&s.alias),
            text: tx::delete_text().into(),
            danger: true,
            buttons: vec![common::delete().into(), common::cancel().into()],
            ..DialogSpec::default()
        };
        self.dialog(spec, move |app, r| {
            if r.button != 0 {
                return;
            }
            let ctx = app.ctx.clone();
            let locked = app.st.borrow().locked_mode;
            app.blocking(
                move || delete_session(&ctx, &s, locked),
                |app, r| {
                    match r {
                        Ok(m) => app.status(m, false),
                        Err(m) => app.message(tx::delete_failed(), m, true),
                    }
                    app.load_sessions();
                },
            );
        });
    }

    /// Détails : valeurs résolues, avertissements (Match ignoré…), directives ignorées.
    /// 7.1.1 : Espace dans la liste des sessions = aperçu « Détails » (lecture
    /// seule). Refusé (faux) verrouillé, sous un modal ou sur un en-tête de section.
    pub fn session_preview(self: &Rc<Self>, i: i32) -> bool {
        if self.keys_blocked() || self.st.borrow().locked_now || self.session_at(i).is_none() {
            return false;
        }
        self.session_details(i);
        true
    }

    pub fn session_details(self: &Rc<Self>, i: i32) {
        let Some(s) = self.session_at(i) else { return };
        let ctx = self.ctx.clone();
        self.blocking(
            move || {
                let chain =
                    sshclient_core::jump::resolve_chain(&resolve_ctx(&ctx), &s.alias).map(|(_, h)| {
                        h.iter()
                            .map(|x| format!("{}@{}:{}", x.user, x.host_name, x.port))
                            .collect::<Vec<_>>()
                            .join(" → ")
                    });
                resolve(&resolve_ctx(&ctx), &s.alias).map(|r| (s.alias.clone(), r, chain))
            },
            |app, r| match r {
                // 7.1.1 : verrouillé pendant la résolution : rien n'est affiché.
                _ if !app.ui.get_unlocked() || app.st.borrow().locked_now => {}
                Ok((alias, r, chain)) => {
                    let line = tx::detail_line;
                    let mut d = line("HostName", &r.host_name);
                    d.push_str(&line("Port", &r.port.to_string()));
                    d.push_str(&line("User", &r.user));
                    for f in &r.identity_files {
                        d.push_str(&line("IdentityFile", &f.display().to_string()));
                    }
                    if let Some(k) = &r.user_known_hosts_file {
                        d.push_str(&line("UserKnownHostsFile", &k.display().to_string()));
                    }
                    if let Some(s) = &r.strict_host_key_checking {
                        d.push_str(&line("StrictHostKeyChecking", &format!("{s:?}")));
                    }
                    if let (Some(i), c) = (r.server_alive_interval, r.server_alive_count_max) {
                        d.push_str(&line(
                            "ServerAliveInterval",
                            &format!("{i} (CountMax {})", c.unwrap_or(3)),
                        ));
                    }
                    if r.identity_agent != IdentityAgent::Default {
                        d.push_str(&line("IdentityAgent", &format!("{:?}", r.identity_agent)));
                    }
                    if let Some(p) = &r.proxy_jump {
                        match &chain {
                            Ok(c) => d.push_str(&tx::proxy_jump_hops(p, c)),
                            Err(e) => {
                                d.push_str(&line("ProxyJump", p));
                                d.push_str(&format!("  ⚠ {e}\n"));
                            }
                        }
                    }
                    if let Some(p) = &r.proxy_command {
                        d.push_str(&tx::proxy_command(p));
                    }
                    let mut text = String::new();
                    for w in &r.warnings {
                        text.push_str(&format!("⚠ {w}\n"));
                    }
                    if !r.ignored_directives.is_empty() {
                        text.push_str(&tx::ignored_directives(&r.ignored_directives.join(", ")));
                    }
                    let spec = DialogSpec {
                        title: tx::session_title(&alias),
                        text,
                        detail: d,
                        buttons: vec![common::close().into()],
                        ..DialogSpec::default()
                    };
                    app.dialog(spec, |_, _| {});
                }
                Err(e) => app.message(tx::resolve_failed(), e.to_string(), true),
            },
        );
    }

    /// « Ouvrir dans Windows Terminal » (ssh.exe d'OpenSSH pour Windows).
    pub fn session_wt(self: &Rc<Self>, i: i32) {
        let Some(s) = self.session_at(i) else { return };
        self.open_in_wt(&s.alias);
    }

    pub fn open_in_wt(self: &Rc<Self>, alias: &str) {
        // Alias géré : validé `^[A-Za-z0-9._-]+$`, sans `-` initial (pas d'injection d'option).
        if !crate::wt::alias_ok(alias) {
            self.message("Windows Terminal", tx::alias_unsupported(), true);
            return;
        }
        // Chemins absolus uniquement (aucune recherche dans le PATH).
        let (wt, ssh) = match crate::wt::plan_from_env() {
            Ok(p) => p,
            Err(e) => {
                self.message("Windows Terminal", e, true);
                return;
            }
        };
        let config = (!self.ctx.default_ssh_dir).then(|| self.ctx.config_path());
        // 7.1.2 : `;` = séparateur de commandes de wt.exe : refusé dans tout argument.
        let args = match crate::wt::wt_args(alias, &ssh, config.as_deref()) {
            Ok(a) => a,
            Err(e) => {
                self.message("Windows Terminal", e, true);
                return;
            }
        };
        match std::process::Command::new(&wt).args(&args).spawn() {
            Ok(_) => self.status(tx::opened_in_wt(alias), false),
            Err(e) => self.message(tx::wt_not_found(), e.to_string(), true),
        }
    }
}

fn has_errors(e: &FormErrors) -> bool {
    !(e.alias.is_empty()
        && e.host.is_empty()
        && e.port.is_empty()
        && e.user.is_empty()
        && e.identity.is_empty()
        && e.meta.is_empty()
        && e.general.is_empty())
}

fn apply_field_errors(e: &mut FormErrors, list: &[FieldError]) {
    for f in list {
        let m: SharedString = f.message.as_str().into();
        match f.field {
            Field::Alias => e.alias = m,
            Field::HostName => e.host = m,
            Field::Port => e.port = m,
            Field::User => e.user = m,
            Field::IdentityFile => e.identity = m,
        }
    }
}

#[derive(Debug)]
pub(crate) enum SaveError {
    Fields(Vec<FieldError>),
    Identity(&'static str),
    Other(String),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fields(l) => {
                f.write_str(&l.iter().map(|e| e.message.as_str()).collect::<Vec<_>>().join(" "))
            }
            Self::Identity(m) => f.write_str(m),
            Self::Other(m) => f.write_str(m),
        }
    }
}

/// Chemin de la clé saisie ; V5 : chemin réseau refusé (`None`) AVANT le test
/// d'existence (qui, sur un chemin UNC, contacterait déjà le serveur).
fn identity_path(ctx: &Ctx, s: &str) -> Option<PathBuf> {
    use sshclient_core::localpath::{join_relative, resolve_under};
    let p = s.trim();
    let r = match p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
        Some(rest) => join_relative(&ctx.home, rest),
        None => resolve_under(&ctx.home, p),
    };
    r.ok()
}

/// Enregistrement (thread bloquant) : config, puis coffre.
#[allow(clippy::too_many_arguments)]
pub(crate) fn save_session(
    ctx: &Ctx,
    original: Option<String>,
    original_identity: Option<String>,
    input: SessionInput,
    pass: SecretString,
    forget: bool,
    locked: bool,
    meta: &SessionMeta,
) -> Result<String, SaveError> {
    if let Some(id) = &input.identity_file {
        match identity_path(ctx, id) {
            None => return Err(SaveError::Identity(tx::key_path_refused())),
            Some(p) if !p.is_file() => return Err(SaveError::Identity(tx::key_file_not_found())),
            Some(_) => {}
        }
    }
    if locked && (!pass.is_empty() || forget) {
        return Err(SaveError::Other(tx::locked_passphrase().into()));
    }
    let st = store(ctx);
    let loaded = st.load().map_err(|e| SaveError::Other(e.to_string()))?;
    let mut new = loaded.file.clone();
    new.upsert(original.as_deref(), &input).map_err(|e| match e {
        ConfigError::Invalid(list) => SaveError::Fields(list),
        other => SaveError::Other(other.to_string()),
    })?;
    let mut changed = vec![input.alias.clone()];
    if let Some(o) = &original {
        if *o != input.alias {
            changed.push(o.clone());
        }
    }
    let report = st.save(&loaded, &new, &changed).map_err(|e| SaveError::Other(e.to_string()))?;
    let mut note = match report.backup {
        Some(b) => tx::saved_with_backup(
            &input.alias,
            &b.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        ),
        None => tx::saved(&input.alias),
    };
    // Métadonnées (même opération) : renommage suivi, alias disparus purgés.
    let live = new.sessions();
    let r = update_meta(ctx, &live, |m| {
        if let Some(o) = &original {
            m.rename(o, &input.alias);
        }
        // V4 H : le formulaire ne porte pas la disposition mémorisée : conservée.
        let prev = m.get(&input.alias);
        let meta = SessionMeta { disposition: prev.disposition, ratio: prev.ratio, ..meta.clone() };
        m.set(&input.alias, &meta)
    });
    if let Err(e) = r {
        note.push_str(&tx::warning(&e));
    }
    // Coffre : seulement hors mode verrouillé.
    if !locked {
        let mut v = ctx.vault.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(id) = &input.identity_file {
            if !pass.is_empty() {
                v.set(id, &pass)
                    .map_err(|e| SaveError::Other(tx::config_saved_but_passphrase(&e.to_string())))?;
                note.push_str(tx::passphrase_saved());
            } else if forget {
                let _ = v.remove(id).map_err(|e| SaveError::Other(e.to_string()))?;
                note.push_str(tx::passphrase_forgotten());
            }
        }
        // Clé changée : l'ancienne passphrase n'est retirée que si plus aucune session n'utilise la clé.
        if let Some(old) = original_identity.filter(|o| Some(o) != input.identity_file.as_ref()) {
            let remaining: Vec<String> = new.sessions().into_iter().filter_map(|s| s.identity_file).collect();
            let _ = v.remove_if_unused(&old, remaining.iter().map(String::as_str));
        }
    }
    Ok(note)
}

fn delete_session(ctx: &Ctx, s: &Session, locked: bool) -> Result<String, String> {
    let st = store(ctx);
    let loaded = st.load().map_err(|e| e.to_string())?;
    let mut new = loaded.file.clone();
    new.delete(&s.alias).map_err(|e| e.to_string())?;
    st.save(&loaded, &new, std::slice::from_ref(&s.alias)).map_err(|e| e.to_string())?;
    let mut note = tx::deleted(&s.alias);
    if let Err(e) = update_meta(ctx, &new.sessions(), |m| {
        m.remove(&s.alias);
        Ok(())
    }) {
        note.push_str(&tx::warning(&e));
    }
    if let (Some(id), false) = (&s.identity_file, locked) {
        let remaining: Vec<String> = new.sessions().into_iter().filter_map(|x| x.identity_file).collect();
        let mut v = ctx.vault.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if v.remove_if_unused(id, remaining.iter().map(String::as_str)).unwrap_or(false) {
            note.push_str(tx::passphrase_deleted());
        }
    }
    Ok(note)
}

/// Modifie `meta.json` (verrou tenu le temps de l'écriture, en tâche bloquante)
/// puis l'enregistre en purgeant les alias disparus.
fn update_meta(
    ctx: &Ctx,
    live: &[Session],
    f: impl FnOnce(&mut Meta) -> Result<(), String>,
) -> Result<(), String> {
    let mut m = ctx.meta.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    f(&mut m).map_err(|e| tx::metadata(&e))?;
    m.save(&ctx.meta_path(), ctx.replacer.as_ref(), live.iter().map(|s| s.alias.as_str()))
        .map_err(|e| tx::meta_not_saved(&e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sshclient_core::ports::fake::{FakeSecretStore, ScriptedAuthenticator};
    use sshclient_core::ports::RenameReplacer;
    use sshclient_core::testutil::TempDir;
    use sshclient_core::vault::Vault;

    fn ctx(d: &TempDir, rt: &tokio::runtime::Runtime) -> Ctx {
        let ssh = d.path().join("ssh");
        let data = d.path().join("data");
        std::fs::create_dir_all(&ssh).unwrap();
        let (vault, _) = Vault::load(
            data.join("secrets.json"),
            d.path().to_path_buf(),
            Arc::new(FakeSecretStore),
            Arc::new(RenameReplacer),
        );
        Ctx::new(
            ssh,
            data,
            "alice".into(),
            Arc::new(ScriptedAuthenticator::new(vec![], vec![])),
            vault,
            Arc::new(RenameReplacer),
            rt.handle().clone(),
            false,
            Meta::default(),
            sshclient_core::journal::Journal::disabled(),
        )
    }

    fn input(alias: &str) -> SessionInput {
        SessionInput {
            alias: alias.into(),
            host_name: "h.example".into(),
            port: 22,
            user: None,
            identity_file: None,
        }
    }

    #[test]
    fn meta_follows_rename_and_delete() {
        let d = TempDir::new("sess-meta");
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let c = ctx(&d, &rt);
        let m = SessionMeta {
            favori: true,
            groupe: "=Prod".into(),
            tags: vec!["@a".into(), "-x".into()],
            ..SessionMeta::default()
        };
        let none = || SecretString::new(String::new());
        save_session(&c, None, None, input("web"), none(), false, false, &m).unwrap();
        save_session(&c, None, None, input("db"), none(), false, false, &SessionMeta::default()).unwrap();
        let (l, _) = Meta::load(&c.meta_path());
        assert_eq!(l.get("web"), m);
        // Renommage : les métadonnées suivent dans la même opération.
        save_session(&c, Some("web".into()), None, input("web2"), none(), false, false, &m).unwrap();
        let (l, _) = Meta::load(&c.meta_path());
        assert!(l.get("web").is_empty());
        assert_eq!(l.get("web2"), m);
        // Suppression : entrée retirée.
        let s = store(&c).load().unwrap().file.sessions().into_iter().find(|s| s.alias == "web2").unwrap();
        delete_session(&c, &s, false).unwrap();
        let (l, _) = Meta::load(&c.meta_path());
        assert!(l.is_empty());
        // Entrée d'un alias disparu (fichier modifié à la main) : purgée au prochain enregistrement.
        std::fs::write(c.meta_path(), br#"{"sessions":{"fantome":{"favori":true}}}"#).unwrap();
        *c.meta.lock().unwrap() = Meta::load(&c.meta_path()).0;
        save_session(&c, Some("db".into()), None, input("db"), none(), false, false, &m).unwrap();
        let (l, _) = Meta::load(&c.meta_path());
        assert!(l.get("fantome").is_empty());
        assert_eq!(l.get("db"), m);
        // Aucune passphrase dans meta.json.
        let raw = std::fs::read_to_string(c.meta_path()).unwrap();
        assert!(!raw.to_lowercase().contains("pass"));
    }
}
