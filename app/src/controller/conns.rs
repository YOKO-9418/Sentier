//! Connexions : une connexion SSH par session ouverte, canaux multiplexés.
//! Les questions posées pendant la connexion (clé d'hôte, invites,
//! vérification F3) passent par des dialogues de l'UI.

use std::rc::Rc;
use std::sync::Arc;

use sshclient_core::access::{
    obtain_stored_passphrase, stored_passphrase_unverified, FallbackChoice, FallbackPrompt, FirstCheck,
    StoredDecision,
};
use sshclient_core::keys::default_identity_files;
use sshclient_core::limits::PROMPT_TIMEOUT;
use sshclient_core::secret::SecretString;
use sshclient_core::ssh::{
    connect, default_agent_endpoint, ConnError, ConnState, ConnectTarget, Connection, KbdPrompt, SecretKind,
    UnknownHostPolicy, UserRequest,
};
use sshclient_core::ssh_config::{IdentityAgent, Resolved, StrictHostKeyChecking};
use tokio::sync::{mpsc, oneshot};

use super::dialogs::DialogSpec;
use super::sessions::resolve_ctx;
use super::tabs::NewTab;
use super::{post, App, Ctx};
use crate::i18n::common;
use crate::i18n::conns as tx;

pub struct ConnEntry {
    pub id: u64,
    pub alias: String,
    pub conn: Option<Arc<Connection>>,
    pub connecting: bool,
    pub disconnected: Option<String>,
    /// Tâches possédées (connexion, relais des demandes, surveillance) : annulées à la fermeture.
    pub tasks: Vec<tokio::task::AbortHandle>,

    /// Travaux en attente de la connexion (actions distantes à usage unique).
    pub on_ready: Vec<OnReady>,
}

/// Rappel exécuté quand la connexion est établie.
pub type OnReady = Box<dyn FnOnce(&Rc<App>, Arc<Connection>)>;

impl ConnEntry {
    pub fn is_live(&self) -> bool {
        self.conn.is_some() && self.disconnected.is_none()
    }
}

impl Drop for ConnEntry {
    fn drop(&mut self) {
        for t in &self.tasks {
            t.abort();
        }
    }
}

/// Cible complète : résolution, chaîne ProxyJump (≤ 4 sauts, boucles et
/// imbrication refusées), ProxyCommand refusé. Renvoie aussi les avertissements.
pub fn build_chain(ctx: &Ctx, alias: &str) -> Result<(ConnectTarget, Vec<String>), String> {
    let (r, hops) = sshclient_core::jump::resolve_chain(&resolve_ctx(ctx), alias)?;
    let mut t = build_target(ctx, alias, &r);
    t.jumps = hops.iter().map(|h| build_target(ctx, &h.host_name, h)).collect();
    Ok((t, r.warnings))
}

/// V7 (audit) : fichier `known_hosts` GLOBAL d'OpenSSH pour Windows
/// (`%ProgramData%\ssh\ssh_known_hosts`, géré par l'administrateur), lu en
/// lecture seule : une clé épinglée ou un `@revoked` qui y figure s'applique.
/// Variable d'environnement contrôlée par `localpath` (réseau refusé).
pub fn global_known_hosts() -> Vec<std::path::PathBuf> {
    let Some(pd) = std::env::var_os("ProgramData") else { return Vec::new() };
    let Some(s) = pd.to_str() else { return Vec::new() };
    if sshclient_core::localpath::check_local(s).is_err() || !std::path::Path::new(s).is_absolute() {
        return Vec::new();
    }
    vec![std::path::Path::new(s).join("ssh").join("ssh_known_hosts")]
}

/// 7.1.5 (audit S-5) : sans réglage dans le fichier, 30 s × 3 : une connexion morte (Wi-Fi
/// perdu, VPN coupé) est annoncée en 2 minutes au plus au lieu de rester figée, clavier
/// compris. `ServerAliveInterval` du fichier l'emporte, 0 désactive comme dans OpenSSH.
fn keepalive(interval: Option<u32>, max: Option<u32>) -> Option<(std::time::Duration, u32)> {
    match interval.unwrap_or(30) {
        0 => None,
        s => Some((std::time::Duration::from_secs(u64::from(s)), max.unwrap_or(3).max(1))),
    }
}

/// Construit la cible d'un hôte (cible ou saut) depuis la résolution ssh_config.
pub fn build_target(ctx: &Ctx, alias: &str, r: &Resolved) -> ConnectTarget {
    let agent = !r.identities_only && r.identity_agent == IdentityAgent::Default;
    ConnectTarget {
        alias: alias.to_owned(),
        host: r.host_name.clone(),
        port: r.port,
        user: r.user.clone(),
        known_hosts: r.user_known_hosts_file.clone().unwrap_or_else(|| ctx.ssh_dir.join("known_hosts")),
        host_key_name: r.host_key_alias.clone().unwrap_or_else(|| r.host_name.clone()),
        host_key_alias: r.host_key_alias.is_some(),
        known_hosts_extra: global_known_hosts(),
        unknown_host: if r.strict_host_key_checking == Some(StrictHostKeyChecking::Yes) {
            UnknownHostPolicy::Refuse
        } else {
            UnknownHostPolicy::Ask
        },
        identity_files: r.identity_files.clone(),
        default_identity_files: default_identity_files(&ctx.ssh_dir),
        agent_pipe: if agent { default_agent_endpoint() } else { None },
        // 7.1.2 (audit Rb-4) : propriétaire du tube contrôlé avant tout échange.
        agent_pipe_check: sshclient_platform::agentpipe::trusted,
        try_pubkey: r.pubkey_authentication.unwrap_or(true),
        try_password: r.password_authentication.unwrap_or(true),
        try_keyboard_interactive: r.kbd_interactive_authentication.unwrap_or(true),
        keepalive: keepalive(r.server_alive_interval, r.server_alive_count_max),
        jumps: Vec::new(),
    }
}

impl App {
    /// Connexion vivante pour un alias (réutilisée pour un nouvel onglet).
    pub fn live_conn(&self, alias: &str) -> Option<(u64, Arc<Connection>)> {
        let st = self.st.borrow();
        st.conns
            .iter()
            .find(|c| c.alias == alias && c.is_live() && c.conn.as_ref().is_some_and(|x| !x.is_closed()))
            .and_then(|c| c.conn.clone().map(|x| (c.id, x)))
    }

    /// Connexion sans onglet (action distante à usage unique) : mêmes règles
    /// d'authentification qu'une vue (known_hosts, dialogue TOFU, Hello pour
    /// une passphrase stockée). `on_ready` reçoit la connexion ; renvoie l'id.
    pub fn connect_background(self: &Rc<Self>, alias: &str, on_ready: OnReady) -> u64 {
        let conn_id = self.st.borrow_mut().new_id();
        self.st.borrow_mut().conns.push(ConnEntry {
            id: conn_id,
            alias: alias.to_owned(),
            conn: None,
            connecting: true,
            disconnected: None,
            tasks: Vec::new(),
            on_ready: vec![on_ready],
        });
        let ctx = self.ctx.clone();
        let a = alias.to_owned();
        self.blocking(
            move || build_chain(&ctx, &a).map(|(t, _)| t),
            move |app, r| match r {
                Ok(target) => app.spawn_connect(conn_id, target),
                Err(e) => app.on_connect_failed(conn_id, e, false),
            },
        );
        conn_id
    }

    /// Ouvre une vue (terminal ou fichiers) sur la session : réutilise la
    /// connexion existante (7.1.4 : une qui a encore de la place, sinon une en
    /// cours d'établissement), sauf si `force_new`.
    pub fn open_session(self: &Rc<Self>, alias: &str, kind: NewTab, force_new: bool, group: usize) {
        if !force_new {
            if let Some((conn_id, conn)) = self.view_conn(alias) {
                // Vue supplémentaire sur une connexion établie : pas de nouvelle vérification.
                let tab = self.create_tab(conn_id, alias, kind, group);
                self.start_tab(tab, conn);
                return;
            }
            // 7.1.4 (ré-audit) : connexion de la session en cours : la vue l'attend
            // (`on_connected` la démarre) ; une seule authentification.
            if let Some(conn_id) = self.pending_view_conn(alias) {
                let tab = self.create_tab(conn_id, alias, kind, group);
                self.set_tab_info(tab, tx::tab_connecting());
                return;
            }
        }
        let conn_id = self.new_conn_entry(alias);
        let tab = self.create_tab(conn_id, alias, kind, group);
        self.set_tab_info(tab, tx::tab_connecting());
        self.begin_connect(conn_id, alias);
    }

    /// 7.1.4 : connexion vivante pour une NOUVELLE VUE ; celles dont le serveur
    /// a refusé une session faute de place sont évitées.
    fn view_conn(&self, alias: &str) -> Option<(u64, Arc<Connection>)> {
        let st = self.st.borrow();
        st.conns
            .iter()
            .find(|c| {
                c.alias == alias
                    && !st.full_conns.contains(&c.id)
                    && c.is_live()
                    && c.conn.as_ref().is_some_and(|x| !x.is_closed())
            })
            .and_then(|c| c.conn.clone().map(|x| (c.id, x)))
    }

    /// Nouvelle connexion (en cours) pour des vues de la session : son id.
    fn new_conn_entry(&self, alias: &str) -> u64 {
        let conn_id = self.st.borrow_mut().new_id();
        self.st.borrow_mut().conns.push(ConnEntry {
            id: conn_id,
            alias: alias.to_owned(),
            conn: None,
            connecting: true,
            disconnected: None,
            tasks: Vec::new(),
            on_ready: Vec::new(),
        });
        conn_id
    }

    /// Résolution (hors du thread UI) puis connexion ; ses onglets démarrent à
    /// l'établissement (`on_connected`), sont fermés en cas d'échec.
    fn begin_connect(self: &Rc<Self>, conn_id: u64, alias: &str) {
        self.status(tx::connecting_to(alias), false);
        let ctx = self.ctx.clone();
        let a = alias.to_owned();
        self.blocking(
            move || build_chain(&ctx, &a),
            move |app, r| match r {
                Ok((target, warnings)) => {
                    if let Some(w) = warnings.first() {
                        app.status(tx::config_warning(w), false);
                    }
                    app.spawn_connect(conn_id, target);
                }
                Err(e) => app.on_connect_failed(conn_id, e, false),
            },
        );
    }

    /// 7.1.4 (constat : « SFTP impossible : canal : Failed to open channel
    /// (ConnectFailed) » avec de nombreux onglets) : le serveur a refusé la vue
    /// `tab_id` faute de place sur sa connexion (OpenSSH : `MaxSessions`, 10 par
    /// défaut). La connexion n'est plus proposée aux nouvelles vues ; la vue est
    /// rouverte sur une autre connexion vivante de la session qui a de la place,
    /// sinon rattachée à une connexion de la session EN COURS (refus simultanés :
    /// une seule nouvelle connexion, une seule authentification), sinon sur une
    /// NOUVELLE connexion (mêmes vérifications ; authentification éventuellement
    /// redemandée). `false` (le refus s'affiche, avec « Reconnecter ») si :
    /// application verrouillée (aucune connexion sans geste de l'utilisateur),
    /// session absente de la liste (jamais d'hôte non voulu), ou aucune AUTRE vue
    /// réellement ouverte sur la connexion (ce n'est alors pas un manque de
    /// place : jamais relancée, aucune boucle ; chaque refus retire en outre une
    /// connexion des candidates).
    pub(crate) fn reopen_elsewhere(self: &Rc<Self>, tab_id: u64) -> bool {
        let unlocked = self.can_run_background();
        let alias = {
            let mut st = self.st.borrow_mut();
            let Some((alias, old)) =
                st.tabs.iter().find(|t| t.id == tab_id).map(|t| (t.alias.clone(), t.conn_id))
            else {
                return false;
            };
            let live: Vec<u64> = st.conns.iter().map(|c| c.id).collect();
            st.full_conns.retain(|id| live.contains(id));
            st.full_conns.insert(old);
            let shared = st.tabs.iter().any(|t| t.id != tab_id && t.conn_id == old && t.has_session());
            let known = st.sessions.iter().any(|s| s.alias == alias);
            if !(unlocked && known && shared) {
                return false;
            }
            alias
        };
        let rebind = |app: &Self, conn_id: u64| {
            if let Some(t) = app.st.borrow_mut().tabs.iter_mut().find(|t| t.id == tab_id) {
                t.conn_id = conn_id;
            }
        };
        if let Some((conn_id, conn)) = self.view_conn(&alias) {
            rebind(self, conn_id);
            self.start_tab(tab_id, conn);
        } else if let Some(conn_id) = self.pending_view_conn(&alias) {
            // `on_connected` démarre tous les onglets de la connexion.
            rebind(self, conn_id);
            self.set_tab_info(tab_id, tx::tab_connecting());
        } else {
            let conn_id = self.new_conn_entry(&alias);
            rebind(self, conn_id);
            self.set_tab_info(tab_id, tx::tab_connecting());
            self.begin_connect(conn_id, &alias);
        }
        // Après `begin_connect` (qui affiche « Connexion à… ») : l'explication reste visible.
        self.status(tx::session_limit_reached(&alias), false);
        true
    }

    /// 7.1.4 (audit) : connexion de la session en cours d'établissement pour des
    /// vues (pas une action à usage unique), pas encore refusée.
    fn pending_view_conn(&self, alias: &str) -> Option<u64> {
        let st = self.st.borrow();
        st.conns
            .iter()
            .find(|c| {
                c.alias == alias
                    && c.connecting
                    && c.conn.is_none()
                    && c.disconnected.is_none()
                    && c.on_ready.is_empty()
                    && !st.full_conns.contains(&c.id)
            })
            .map(|c| c.id)
    }

    fn spawn_connect(self: &Rc<Self>, conn_id: u64, target: ConnectTarget) {
        let alias = target.alias.clone();
        let (tx, mut rx) = mpsc::channel::<UserRequest>(8);
        let a2 = alias.clone();
        let pump = self.ctx.rt.spawn(async move {
            while let Some(req) = rx.recv().await {
                let a = a2.clone();
                post(move |app| app.user_request(conn_id, &a, req));
            }
        });
        let replacer = Arc::clone(&self.ctx.replacer);
        let task = self.ctx.rt.spawn(async move {
            let r = connect(target, tx, replacer).await;
            post(move |app| match r {
                Ok(c) => app.on_connected(conn_id, c),
                Err(e) => {
                    if matches!(
                        e,
                        ConnError::HostKeyChanged { .. }
                            | ConnError::HostKeyRevoked { .. }
                            | ConnError::HostKeyStrict { .. }
                            | ConnError::HostCertificate
                    ) {
                        app.journal("cle-hote", &alias, "refusée");
                    }
                    app.journal("connexion", &alias, "échec");
                    let proxy = matches!(e, ConnError::ProxyUnsupported);
                    app.on_connect_failed(conn_id, e.to_string(), proxy);
                }
            });
        });
        let mut st = self.st.borrow_mut();
        if let Some(c) = st.conns.iter_mut().find(|c| c.id == conn_id) {
            c.tasks.push(pump.abort_handle());
            c.tasks.push(task.abort_handle());
        } else {
            // Onglet fermé entre-temps : tentative abandonnée.
            pump.abort();
            task.abort();
        }
    }

    fn on_connected(self: &Rc<Self>, conn_id: u64, conn: Connection) {
        self.cancel_dialogs_of(conn_id);
        let conn = Arc::new(conn);
        let alias = conn.target.alias.clone();
        // Nom de la clé seulement (pas le chemin complet) dans la barre d'état.
        let method = conn.auth_method_short();
        // Surveillance de l'état : « Déconnecté — Reconnecter ».
        let mut state = conn.state();
        let watcher = self.ctx.rt.spawn(async move {
            loop {
                if let ConnState::Disconnected(m) = state.borrow_and_update().clone() {
                    post(move |app| app.on_disconnected(conn_id, m));
                    break;
                }
                if state.changed().await.is_err() {
                    post(move |app| app.on_disconnected(conn_id, tx::connection_closed().into()));
                    break;
                }
            }
        });
        // 7.1.2 (audit Ra-1) : un rééchange classique change l'indicateur
        // post-quantique : barre d'état recalculée (évènement, aucun minuteur).
        let mut kex = conn.kex_changes();
        let kex_watcher = self.ctx.rt.spawn(async move {
            while kex.changed().await.is_ok() {
                post(|app| app.update_status_right());
            }
        });
        let (known, ready) = {
            let mut st = self.st.borrow_mut();
            match st.conns.iter_mut().find(|c| c.id == conn_id) {
                Some(c) => {
                    c.conn = Some(Arc::clone(&conn));
                    c.connecting = false;
                    c.tasks.push(watcher.abort_handle());
                    c.tasks.push(kex_watcher.abort_handle());
                    (true, std::mem::take(&mut c.on_ready))
                }
                None => (false, Vec::new()),
            }
        };
        if !known {
            watcher.abort();
            kex_watcher.abort();
            let c = Arc::clone(&conn);
            self.ctx.rt.spawn(async move { c.disconnect().await });
            return;
        }
        self.journal("connexion", &alias, "ok");
        self.status(tx::connected(&alias, &method), false);
        let tabs: Vec<u64> =
            self.st.borrow().tabs.iter().filter(|t| t.conn_id == conn_id).map(|t| t.id).collect();
        let interactive = !tabs.is_empty();
        for t in tabs {
            self.set_tab_banner(t, "");
            self.start_tab(t, Arc::clone(&conn));
        }
        for f in ready {
            f(self, Arc::clone(&conn));
        }
        self.refresh_session_list();
        self.refresh_tabs();
        // V4 H : disposition mémorisée pour cette session (première connexion).
        if interactive {
            self.layout_apply_on_connect(&alias, conn_id);
        }
    }

    fn on_connect_failed(self: &Rc<Self>, conn_id: u64, err: String, proxy: bool) {
        self.cancel_dialogs_of(conn_id);
        let alias = {
            let mut st = self.st.borrow_mut();
            let alias =
                st.conns.iter().find(|c| c.id == conn_id).map(|c| c.alias.clone()).unwrap_or_default();
            st.conns.retain(|c| c.id != conn_id);
            // Tunnels en attente de cette connexion : démarrage abandonné.
            st.tun.starting.retain(|(_, c)| *c != conn_id);
            alias
        };
        if self.ui.get_tunnels_visible() {
            self.refresh_tunnels_window();
        }
        // Action qui attendait cette connexion : elle n'est plus « en cours ».
        self.status_segments_refresh();
        // Les onglets en attente de cette connexion sont fermés.
        let tabs: Vec<u64> =
            self.st.borrow().tabs.iter().filter(|t| t.conn_id == conn_id).map(|t| t.id).collect();
        for t in tabs {
            self.remove_tab(t);
        }
        self.status(tx::connect_failed_status(&alias), true);
        let mut buttons = vec![common::close().to_owned()];
        // « ProxyCommand » figure dans le message dans les deux langues.
        let proxy = proxy || err.contains("ProxyCommand");
        if proxy {
            buttons.insert(0, tx::open_in_wt().into());
        }
        let spec = DialogSpec {
            title: tx::connect_failed_title(&alias),
            // 7.1.4 : en phrase (majuscule, point) ; la barre d'état garde le court.
            text: sshclient_core::display::sentence(&err),
            danger: true,
            buttons,
            ..DialogSpec::default()
        };
        self.dialog(spec, move |app, r| {
            if proxy && r.button == 0 {
                app.open_in_wt(&alias);
            }
        });
        self.refresh_session_list();
    }

    fn on_disconnected(self: &Rc<Self>, conn_id: u64, msg: String) {
        {
            let mut st = self.st.borrow_mut();
            if let Some(c) = st.conns.iter_mut().find(|c| c.id == conn_id) {
                if c.disconnected.is_some() {
                    return;
                }
                c.disconnected = Some(msg.clone());
                let a = c.alias.clone();
                self.ctx.journal.log("deconnexion", &a, "-");
            }
        }
        let tabs: Vec<u64> =
            self.st.borrow().tabs.iter().filter(|t| t.conn_id == conn_id).map(|t| t.id).collect();
        for t in tabs {
            self.set_tab_banner(t, &tx::reconnect_banner(&msg));
        }
        self.status(msg, true);
        self.refresh_session_list();
        self.refresh_tabs();
    }

    /// Ferme une connexion qui n'est plus utilisée par aucun onglet.
    pub fn release_conn_if_unused(self: &Rc<Self>, conn_id: u64) {
        let used = {
            let st = self.st.borrow();
            st.tabs.iter().any(|t| t.conn_id == conn_id) || st.tun.uses_conn(conn_id)
        };
        if used {
            return;
        }
        let entry = {
            let mut st = self.st.borrow_mut();
            st.conns.iter().position(|c| c.id == conn_id).map(|i| st.conns.remove(i))
        };
        self.st.borrow_mut().full_conns.remove(&conn_id);
        if let Some(e) = entry {
            if let Some(c) = e.conn.clone() {
                self.ctx.rt.spawn(async move { c.disconnect().await });
            }
            drop(e); // annule les tâches possédées
        }
        self.refresh_session_list();
    }

    /// Questions posées par la connexion en cours.
    fn user_request(self: &Rc<Self>, conn_id: u64, alias: &str, req: UserRequest) {
        match req {
            UserRequest::UnknownHost { host, port: _, algorithm, fingerprint, reply } => {
                let spec = DialogSpec {
                    title: tx::unknown_host_title(&host),
                    text: tx::unknown_host_text().into(),
                    detail: tx::unknown_host_detail(&algorithm.to_string(), &fingerprint.to_string()),
                    buttons: vec![tx::accept_and_save().into(), common::cancel().into()],
                    owner: Some(conn_id),
                    ..DialogSpec::default()
                };
                let a = alias.to_owned();
                self.dialog(spec, move |app, r| {
                    app.journal("cle-hote", &a, if r.button == 0 { "acceptée" } else { "refusée" });
                    let _ = reply.send(r.button == 0);
                });
            }
            UserRequest::StoredPassphrase { key, reply } => {
                self.stored_passphrase(conn_id, alias, key, reply)
            }
            UserRequest::Secret { kind, reply } => {
                let (title, text, label) = match &kind {
                    SecretKind::Passphrase { key, retry } => (
                        tx::key_passphrase_title().to_owned(),
                        format!("{}{}", if *retry { tx::passphrase_incorrect() } else { "" }, key.display()),
                        tx::passphrase_label().to_owned(),
                    ),
                    SecretKind::Password { user, host, retry } => (
                        tx::password_title(user, host),
                        if *retry { tx::password_refused().to_owned() } else { String::new() },
                        tx::password_label().to_owned(),
                    ),
                };
                let spec = DialogSpec {
                    title,
                    text,
                    input: Some((label, true, String::new())),
                    buttons: vec![common::ok().into(), common::cancel().into()],
                    owner: Some(conn_id),
                    ..DialogSpec::default()
                };
                self.dialog(spec, move |_, r| {
                    let s = SecretString::new(r.input);
                    let _ = reply.send((r.button == 0).then_some(s));
                });
            }
            UserRequest::KeyboardInteractive { name, instructions, prompts, reply } => {
                self.kbd_prompts(conn_id, name, instructions, prompts, Vec::new(), reply);
            }
            UserRequest::Banner(b) => {
                let first = b
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("")
                    .chars()
                    .take(200)
                    .collect::<String>();
                self.status(tx::server_message(&first), false);
            }
        }
    }

    /// Invites keyboard-interactive : une à la fois, réponses masquées sauf écho demandé.
    fn kbd_prompts(
        self: &Rc<Self>,
        conn_id: u64,
        name: String,
        instructions: String,
        mut prompts: Vec<KbdPrompt>,
        mut answers: Vec<SecretString>,
        reply: oneshot::Sender<Option<Vec<SecretString>>>,
    ) {
        if prompts.is_empty() {
            let _ = reply.send(Some(answers));
            return;
        }
        let p = prompts.remove(0);
        let spec = DialogSpec {
            // 7.1.1 (audit R2-2) : titre fixe ; le titre du serveur va dans le corps.
            title: tx::kbd_title().into(),
            text: tx::kbd_text(&name, &instructions),
            input: Some((p.text.clone(), !p.echo, String::new())),
            buttons: vec![common::ok().into(), common::cancel().into()],
            owner: Some(conn_id),
            ..DialogSpec::default()
        };
        self.dialog(spec, move |app, r| {
            // Saisie prise en charge (effacée à la destruction) même sur « Annuler ».
            let input = SecretString::new(r.input);
            if r.button != 0 {
                let _ = reply.send(None);
                return;
            }
            answers.push(input);
            app.kbd_prompts(conn_id, name, instructions, prompts, answers, reply);
        });
    }

    /// 7.1.5 : vérification demandée d'abord à la connexion ; frappe toute récente dans un
    /// terminal (`TYPING_GRACE`) : le dialogue d'abord, la boîte ne la capte pas.
    #[must_use]
    pub fn first_check(&self) -> FirstCheck {
        let st = self.st.borrow();
        if !st.settings.password_first() {
            FirstCheck::Hello
        } else if st.last_term_key.is_some_and(|t| t.elapsed() < super::dialogs::TYPING_GRACE) {
            FirstCheck::AskThenPassword
        } else {
            FirstCheck::Password
        }
    }

    /// F3 à chaque nouvelle connexion utilisant une passphrase stockée :
    /// vérification d'identité (thread bloquant) AVANT tout déchiffrement.
    fn stored_passphrase(
        self: &Rc<Self>,
        conn_id: u64,
        alias: &str,
        key: std::path::PathBuf,
        reply: oneshot::Sender<StoredDecision>,
    ) {
        let key_s = key.to_string_lossy().into_owned();
        let available = {
            use sshclient_core::access::PassphraseSource;
            self.ctx.vault.as_ref().available(&key_s)
        };
        if !available {
            let _ = reply.send(StoredDecision::PromptInstead);
            return;
        }
        // 2026-12-12 : Hello facultatif (Réglages > Sécurité) ; aucune
        // vérification depuis le dernier verrouillage → toujours exigée.
        let (must_verify, first) = {
            let st = self.st.borrow();
            let since = st.hello_verified_at.map(|t| t.elapsed());
            (st.settings.hello_policy().must_verify(since), self.first_check())
        };
        let ctx = self.ctx.clone();
        if !must_verify {
            self.blocking(
                move || stored_passphrase_unverified(ctx.vault.as_ref(), &key_s),
                move |_, decision| {
                    let _ = reply.send(decision);
                },
            );
            return;
        }
        let alias = alias.to_owned();
        self.blocking(
            move || {
                let mut choose = |p: &FallbackPrompt| -> FallbackChoice {
                    let (tx, rx) = std::sync::mpsc::channel::<FallbackChoice>();
                    let p = p.clone();
                    post(move |app| app.fallback_dialog(conn_id, p, tx));
                    rx.recv_timeout(PROMPT_TIMEOUT).unwrap_or(FallbackChoice::Cancel)
                };
                obtain_stored_passphrase(
                    ctx.auth.as_ref(),
                    ctx.vault.as_ref(),
                    &key_s,
                    ctx.window(),
                    &alias,
                    first,
                    &mut choose,
                )
            },
            move |app, decision| {
                // Identité vérifiée (Hello ou mot de passe Windows) : point de
                // départ du délai de grâce, sauf si l'application s'est
                // verrouillée entre-temps.
                if matches!(decision, StoredDecision::Use(_)) {
                    let mut st = app.st.borrow_mut();
                    if st.unlocked && !st.locked_now && !st.locked_mode {
                        st.hello_verified_at = Some(std::time::Instant::now());
                    }
                }
                let _ = reply.send(decision);
            },
        );
    }

    /// Dialogue de repli à la connexion (public : banc `ui_state_v715_password_first`).
    pub fn fallback_dialog(
        self: &Rc<Self>,
        conn_id: u64,
        p: FallbackPrompt,
        tx: std::sync::mpsc::Sender<FallbackChoice>,
    ) {
        let mut buttons = Vec::new();
        let mut choices = Vec::new();
        // Audit 7.1.3 Rb-1 : [Déverrouiller] refusé par Windows : le compte a un mot
        // de passe ; l'état retenu est corrigé (plus de [Déverrouiller] ensuite).
        if p.blank_refused {
            self.blank_known(Some(false));
        }
        // 7.1.2 : compte connu sans mot de passe : [Déverrouiller], aucune saisie
        // (Windows revérifie ; un compte qui a un mot de passe est refusé).
        if self.st.borrow().settings.windows_account_blank == Some(true) {
            buttons.push(common::unlock().to_owned());
            choices.push(FallbackChoice::BlankAccount);
        } else if p.password_allowed {
            let label = if p.hello_offered { common::password() } else { common::windows_password() };
            buttons.push(label.to_owned());
            choices.push(FallbackChoice::WindowsPassword);
        }
        if p.hello_offered {
            buttons.push(common::windows_hello().to_owned());
            choices.push(FallbackChoice::WindowsHello);
        }
        buttons.push(tx::without_stored().into());
        choices.push(FallbackChoice::WithoutStored);
        buttons.push(common::cancel().into());
        choices.push(FallbackChoice::Cancel);
        let spec = DialogSpec {
            title: tx::verify_title().into(),
            text: tx::verify_text(&p.message),
            buttons,
            owner: Some(conn_id),
            ..DialogSpec::default()
        };
        self.dialog(spec, move |_, r| {
            let _ = tx.send(choices.get(r.button).copied().unwrap_or(FallbackChoice::Cancel));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::keepalive;
    use std::time::Duration;

    #[test]
    fn v715_keepalive_is_on_unless_the_file_says_otherwise() {
        assert_eq!(keepalive(None, None), Some((Duration::from_secs(30), 3)));
        assert_eq!(keepalive(Some(0), Some(5)), None);
        assert_eq!(keepalive(Some(60), None), Some((Duration::from_secs(60), 3)));
        assert_eq!(keepalive(Some(5), Some(0)), Some((Duration::from_secs(5), 1)));
    }
}
