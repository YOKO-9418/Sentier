//! Clés SSH et hôtes connus (V2-F5) : génération ed25519, installation de
//! la clé publique sur un serveur, gestion de `known_hosts`.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use slint::{ModelRc, SharedString, VecModel};
use sshclient_core::keygen::{generate, install_script, validate_public_line, write_pair};
use sshclient_core::known_hosts_edit::{self, KhEntry, KhSource, Removal};
use sshclient_core::ports::VerifyOutcome;
use sshclient_core::secret::SecretString;
use sshclient_core::ssh::Connection;
use sshclient_core::ssh_config::{resolve, SessionInput};
use tokio_util::sync::CancellationToken;

use super::dialogs::DialogSpec;
use super::sessions::{resolve_ctx, save_session};
use super::{post, App};
use crate::i18n::common;
use crate::i18n::keys as tx;
use crate::ui::KnownHostRow;

/// État de la fenêtre « Hôtes connus ».
#[derive(Default)]
pub struct KeysState {
    pub entries: Vec<KhEntry>,
    /// Lignes affichées (après filtre) → index dans `entries`.
    pub shown: Vec<usize>,
    /// Contenu lu (pour la vérification avant suppression).
    pub bytes: Vec<u8>,
    /// Session ciblée par la génération de clé.
    pub keygen_session: Option<String>,
    /// V3 C : fichiers proposés et fichier affiché.
    pub sources: Vec<KhSource>,
    pub path: Option<std::path::PathBuf>,
}

impl App {
    /// Fichier affiché dans « Hôtes connus » (défaut : celui du dossier ssh).
    fn known_hosts_path(&self) -> std::path::PathBuf {
        self.st.borrow().keys.path.clone().unwrap_or_else(|| self.ctx.ssh_dir.join("known_hosts"))
    }

    // ----- Génération -----

    pub fn keygen_open(self: &Rc<Self>) {
        let session = self.session_at(self.ui.get_selected_session()).map(|s| s.alias);
        let ui = &self.ui;
        ui.set_kg_name("id_ed25519_sshclient".into());
        ui.set_kg_comment(format!("{}@sshclient", self.ctx.local_user).into());
        ui.set_kg_pass1(SharedString::default());
        ui.set_kg_pass2(SharedString::default());
        ui.set_kg_session(session.clone().unwrap_or_default().into());
        ui.set_kg_set_identity(false);
        ui.set_kg_store_pass(false);
        ui.set_kg_error(SharedString::default());
        ui.set_kg_busy(false);
        self.st.borrow_mut().keys.keygen_session = session;
        ui.set_keygen_visible(true);
    }

    pub fn keygen_cancel(self: &Rc<Self>) {
        self.ui.set_kg_pass1(SharedString::default());
        self.ui.set_kg_pass2(SharedString::default());
        self.ui.set_keygen_visible(false);
    }

    pub fn keygen_generate(self: &Rc<Self>) {
        let ui = &self.ui;
        // Les passphrases quittent l'UI tout de suite (copies effaçables).
        let p1 = SecretString::new(ui.get_kg_pass1().to_string());
        let p2 = SecretString::new(ui.get_kg_pass2().to_string());
        ui.set_kg_pass1(SharedString::default());
        ui.set_kg_pass2(SharedString::default());
        if p1.expose() != p2.expose() {
            ui.set_kg_error(tx::passphrases_differ().into());
            return;
        }
        drop(p2);
        let name = ui.get_kg_name().to_string();
        let comment = ui.get_kg_comment().to_string();
        let session =
            if ui.get_kg_set_identity() { self.st.borrow().keys.keygen_session.clone() } else { None };
        let store = session.is_some() && ui.get_kg_store_pass() && !p1.is_empty();
        let locked = self.st.borrow().locked_mode;
        let found =
            session.as_ref().and_then(|a| self.st.borrow().sessions.iter().find(|s| &s.alias == a).cloned());
        let meta =
            session.as_ref().and_then(|a| self.ctx.meta.lock().ok().map(|m| m.get(a))).unwrap_or_default();
        ui.set_kg_busy(true);
        let ctx = self.ctx.clone();
        let password_first = self.st.borrow().settings.password_first();
        self.blocking(
            move || -> Result<String, String> {
                let g = generate(&comment, Some(&p1))?;
                let (private, _) =
                    write_pair(&ctx.ssh_dir, &name, &g, &sshclient_platform::secfile::create_private_file)?;
                let mut note = tx::key_created(&name, &g.fingerprint);
                if let Some(s) = found {
                    let ident = private.to_string_lossy().replace('\\', "/");
                    let input = SessionInput {
                        alias: s.alias.clone(),
                        host_name: s.host_name.clone().unwrap_or_else(|| s.alias.clone()),
                        port: s.port.unwrap_or(22),
                        user: s.user.clone(),
                        identity_file: Some(ident),
                    };
                    // Passphrase enregistrée seulement après vérification : Windows Hello,
                    // ou (7.1.5) mot de passe Windows s'il est demandé d'abord.
                    let pass = if store && !locked {
                        let why = tx::why_store_passphrase();
                        let verified = if password_first {
                            super::backup::verify_identity(&ctx, why, true)
                        } else if ctx.auth.verify(ctx.window(), why) == VerifyOutcome::Verified {
                            Ok(())
                        } else {
                            Err(String::new())
                        };
                        match verified {
                            Ok(()) => p1,
                            Err(reason) => {
                                note.push_str(tx::passphrase_not_saved());
                                if !reason.is_empty() {
                                    note.push_str(&format!(" {reason}"));
                                }
                                SecretString::new(String::new())
                            }
                        }
                    } else {
                        SecretString::new(String::new())
                    };
                    match save_session(
                        &ctx,
                        Some(s.alias.clone()),
                        s.identity_file.clone(),
                        input,
                        pass,
                        false,
                        locked,
                        &meta,
                    ) {
                        Ok(n) => note.push_str(&format!(" {n}")),
                        Err(e) => note.push_str(&tx::session_not_modified(&e.to_string())),
                    }
                }
                Ok(note)
            },
            |app, r| {
                app.ui.set_kg_busy(false);
                match r {
                    Ok(note) => {
                        app.ui.set_keygen_visible(false);
                        app.journal("cle-generee", "-", "ok");
                        app.message(tx::key_generated(), note, false);
                        app.load_sessions();
                    }
                    Err(e) => app.ui.set_kg_error(e.into()),
                }
            },
        );
    }

    // ----- Installation de la clé publique -----

    pub fn session_install_key(self: &Rc<Self>, i: i32) {
        let Some(s) = self.session_at(i) else { return };
        if !self.can_run_background() {
            return;
        }
        let ctx = self.ctx.clone();
        let start = self.ctx.ssh_dir.clone();
        self.blocking(
            move || {
                let p = sshclient_platform::filedialog::pick_file(
                    ctx.window(),
                    tx::pick_public_key(),
                    Some(&start),
                )?;
                let bytes = sshclient_core::appfile::read_bounded(&p, 8 * 1024).ok()?;
                Some(String::from_utf8_lossy(&bytes).trim().to_owned())
            },
            move |app, line| {
                let Some(line) = line else { return };
                let line = match validate_public_line(&line) {
                    Ok(l) => l,
                    Err(e) => {
                        app.message(tx::public_key_refused(), e, true);
                        return;
                    }
                };
                let fp = ssh_key_fingerprint(&line);
                let spec = DialogSpec {
                    title: tx::install_title(&s.alias),
                    text: tx::install_text().into(),
                    detail: tx::fingerprint(&fp),
                    buttons: vec![tx::install().into(), common::cancel().into()],
                    ..DialogSpec::default()
                };
                let alias = s.alias.clone();
                app.dialog(spec, move |app, r| {
                    if r.button == 0 {
                        app.install_key_run(alias, line);
                    }
                });
            },
        );
    }

    fn install_key_run(self: &Rc<Self>, alias: String, line: String) {
        let Ok(script) = install_script(&line) else { return };
        self.status(tx::installing(&alias), false);
        let a = alias.clone();
        let run = move |app: &Rc<App>, conn: Arc<Connection>, oneshot: Option<u64>| {
            let a = a.clone();
            app.ctx.rt.spawn(async move {
                let r = conn.exec(&script, Duration::from_secs(30), &CancellationToken::new(), 4096).await;
                post(move |app| {
                    match r {
                        Ok(o) if o.exit == Some(0) => {
                            app.status(tx::installed(&a), false);
                            app.journal("cle-installee", &a, "ok");
                        }
                        Ok(o) => {
                            let out = sshclient_core::actions::clean_output(&o.output);
                            let first = out.lines().next().unwrap_or("").to_owned();
                            let code = o.exit.map_or_else(|| "?".to_owned(), |c| c.to_string());
                            app.status(tx::install_code(&a, &code, &first), true);
                            app.journal("cle-installee", &a, "échec");
                        }
                        Err(e) => {
                            app.status(tx::install_error(&a, &e.to_string()), true);
                            app.journal("cle-installee", &a, "échec");
                        }
                    }
                    if let Some(id) = oneshot {
                        app.release_conn_if_unused(id);
                    }
                });
            });
        };
        // Session déjà authentifiée si ouverte, sinon connexion à usage unique.
        match self.live_conn(&alias) {
            Some((_, conn)) => run(self, conn, None),
            None => {
                let cell = Rc::new(std::cell::Cell::new(0u64));
                let c2 = Rc::clone(&cell);
                let id = self
                    .connect_background(&alias, Box::new(move |app, conn| run(app, conn, Some(c2.get()))));
                cell.set(id);
            }
        }
    }

    // ----- Hôtes connus -----

    pub fn kh_open(self: &Rc<Self>) {
        self.panel_prepare(super::panel::Panel::KnownHosts);
        self.ui.set_kh_filter(SharedString::default());
        self.ui.set_kh_selected(-1);
        self.ui.set_kh_source_index(0);
        self.st.borrow_mut().keys.path = None;
        self.kh_refresh();
        self.ui.set_kh_visible(true);
    }

    /// Recalcule les sources (V3 C : `known_hosts` du dossier ssh + chaque
    /// `UserKnownHostsFile` EXISTANT d'une session résolue, ≤ 16) et lit le
    /// fichier choisi. Hors du thread UI.
    pub fn kh_refresh(self: &Rc<Self>) {
        let ctx = self.ctx.clone();
        let wanted = self
            .st
            .borrow()
            .keys
            .sources
            .get(usize::try_from(self.ui.get_kh_source_index()).unwrap_or(0))
            .map(|s| known_hosts_edit::source_key(&s.path));
        let aliases: Vec<String> = self.st.borrow().sessions.iter().map(|s| s.alias.clone()).collect();
        self.blocking(
            move || {
                let rc = resolve_ctx(&ctx);
                let default = ctx.ssh_dir.join("known_hosts");
                // (alias, hôte, port, fichier propre éventuel)
                let resolved: Vec<(String, String, u16, Option<std::path::PathBuf>)> = aliases
                    .iter()
                    .filter_map(|a| {
                        resolve(&rc, a).ok().map(|r| {
                            (
                                a.clone(),
                                r.host_key_alias.unwrap_or(r.host_name),
                                r.port,
                                r.user_known_hosts_file,
                            )
                        })
                    })
                    .collect();
                let per: Vec<(String, Option<std::path::PathBuf>)> =
                    resolved.iter().map(|(a, _, _, f)| (a.clone(), f.clone())).collect();
                let (sources, ignored) = known_hosts_edit::sources(&default, &per);
                // Fichier précédemment choisi s'il existe encore, sinon le défaut.
                let idx = wanted
                    .and_then(|k| sources.iter().position(|s| known_hosts_edit::source_key(&s.path) == k))
                    .unwrap_or(0);
                let src = sources.get(idx).cloned().ok_or(tx::no_source())?;
                let bytes = known_hosts_edit::read(&src.path)?;
                // Rattachement : sessions qui utilisent CE fichier.
                let targets: Vec<(String, String, u16)> = resolved
                    .into_iter()
                    .filter(|(a, ..)| src.aliases.contains(a))
                    .map(|(a, h, p, _)| (a, h, p))
                    .collect();
                let entries = known_hosts_edit::list(&bytes, &targets);
                Ok::<_, String>((sources, ignored, idx, bytes, entries))
            },
            |app, r| match r {
                // V4 E : panneau fermé (ou verrouillé) entre-temps : rien n'est réaffiché.
                _ if !app.ui.get_kh_visible() || !app.ui.get_unlocked() => {}
                Ok((sources, ignored, idx, bytes, entries)) => {
                    let labels: Vec<SharedString> = sources
                        .iter()
                        .map(|s| {
                            // Sessions d'abord : le chemin, long, est coupé à droite.
                            let mut a: Vec<&str> = s.aliases.iter().map(String::as_str).take(6).collect();
                            if s.aliases.len() > 6 {
                                a.push("…");
                            }
                            let who = if s.default {
                                tx::ssh_folder().to_owned()
                            } else {
                                tx::sessions(&a.join(", "))
                            };
                            format!("{who} — {}", s.path.display()).into()
                        })
                        .collect();
                    {
                        let mut st = app.st.borrow_mut();
                        st.keys.path = sources.get(idx).map(|s| s.path.clone());
                        st.keys.sources = sources;
                        st.keys.bytes = bytes;
                        st.keys.entries = entries;
                    }
                    app.ui.set_kh_sources(ModelRc::new(VecModel::from(labels)));
                    app.ui.set_kh_source_index(i32::try_from(idx).unwrap_or(0));
                    app.kh_apply_filter();
                    if ignored > 0 {
                        app.status(tx::ignored_files(ignored), false);
                    }
                }
                Err(e) => app.message(tx::known_hosts(), e, true),
            },
        );
    }

    pub fn kh_apply_filter(self: &Rc<Self>) {
        let f = self.ui.get_kh_filter().to_lowercase();
        let (rows, shown, total, protected) = {
            let st = self.st.borrow();
            let mut rows = Vec::new();
            let mut shown = Vec::new();
            for (i, e) in st.keys.entries.iter().enumerate() {
                let hosts = if e.hashed { tx::hashed_name().to_owned() } else { e.hosts.join(", ") };
                let aliases =
                    if e.aliases.is_empty() { String::new() } else { tx::sessions(&e.aliases.join(", ")) };
                let hay = format!("{hosts} {} {aliases}", e.fingerprint).to_lowercase();
                if !f.is_empty() && !hay.contains(&f) {
                    continue;
                }
                let marker = if e.marker.is_empty() { String::new() } else { format!("{} · ", e.marker) };
                rows.push(KnownHostRow {
                    hosts: hosts.into(),
                    detail: tx::entry_detail(&marker, e.line.saturating_add(1), &e.key_type, &e.fingerprint)
                        .into(),
                    aliases: aliases.into(),
                    protected: !e.deletable(),
                });
                shown.push(i);
            }
            let protected = st.keys.entries.iter().filter(|e| !e.deletable()).count();
            (rows, shown, st.keys.entries.len(), protected)
        };
        self.st.borrow_mut().keys.shown = shown;
        self.ui.set_kh_rows(ModelRc::new(VecModel::from(rows)));
        self.ui.set_kh_selected(-1);
        self.ui
            .set_kh_info(tx::info(&self.known_hosts_path().display().to_string(), total, protected).into());
    }

    pub fn kh_select(self: &Rc<Self>, i: i32) {
        self.ui.set_kh_selected(i);
    }

    pub fn kh_delete(self: &Rc<Self>) {
        let e = {
            let st = self.st.borrow();
            usize::try_from(self.ui.get_kh_selected())
                .ok()
                .and_then(|i| st.keys.shown.get(i))
                .and_then(|i| st.keys.entries.get(*i))
                .cloned()
        };
        let Some(e) = e else { return };
        if !e.deletable() {
            self.message(tx::protected_entry(), tx::protected_text(&e.marker), true);
            return;
        }
        let text = known_hosts_edit::line_text(&self.st.borrow().keys.bytes, e.line);
        let multi = !e.hashed && e.hosts.len() > 1;
        // Hôte proposé : celui rattaché à une session, sinon le premier.
        let host = e.hosts.first().cloned().unwrap_or_default();
        let mut buttons = Vec::new();
        if multi {
            buttons.push(tx::remove_only(&host));
        }
        buttons.push(if multi { tx::delete_whole_line().to_owned() } else { common::delete().to_owned() });
        buttons.push(common::cancel().into());
        let spec = DialogSpec {
            title: tx::delete_title().into(),
            text: if multi {
                tx::delete_multi_text(&e.hosts.join(", "))
            } else {
                tx::delete_single_text().into()
            },
            detail: format!("{} {}", e.key_type, e.fingerprint),
            danger: true,
            buttons,
            ..DialogSpec::default()
        };
        let n = spec.buttons.len();
        self.dialog(spec, move |app, r| {
            if r.button + 1 == n {
                return;
            }
            let only = if multi && r.button == 0 { Some(host.clone()) } else { None };
            let (path, ctx) = (app.known_hosts_path(), app.ctx.clone());
            let (line, text) = (e.line, text.clone());
            app.blocking(
                move || {
                    known_hosts_edit::remove_in_file(
                        &path,
                        line,
                        &text,
                        only.as_deref(),
                        ctx.replacer.as_ref(),
                    )
                },
                |app, r| {
                    match r {
                        Ok((Removal::HostRemoved, b)) => {
                            app.status(tx::host_removed(&b.display().to_string()), false)
                        }
                        Ok((Removal::LineRemoved, b)) => {
                            app.status(tx::entry_deleted(&b.display().to_string()), false)
                        }
                        Err(e) => app.message(tx::delete_failed(), e, true),
                    }
                    app.kh_refresh();
                },
            );
        });
    }

    pub fn kh_close(self: &Rc<Self>) {
        self.ui.set_kh_visible(false);
        let mut st = self.st.borrow_mut();
        st.keys.bytes.clear();
        st.keys.entries.clear();
    }
}

fn ssh_key_fingerprint(line: &str) -> String {
    sshclient_core::keygen::fingerprint_of_line(line)
}
