//! Fenêtre « Tunnels » (V2-F4) : liste, formulaire, Démarrer/Arrêter.
//! Démarrage manuel uniquement ; la connexion de la session est réutilisée
//! ou ouverte au besoin (mêmes règles d'authentification, Hello compris).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use slint::{ModelRc, SharedString, VecModel};
use sshclient_core::ssh::Connection;
use sshclient_core::tunnel::{start, RunningTunnel, TunnelKind, TunnelSpec, Tunnels};

use super::dialogs::DialogSpec;
use super::{post, App};
use crate::i18n::common;
use crate::i18n::tunnels as tx;
use crate::ui::TunnelRow;

/// État des tunnels (thread UI).
#[derive(Default)]
pub struct TunnelsState {
    pub list: Tunnels,
    /// Tunnels en marche : id → (connexion utilisée, tunnel).
    pub running: HashMap<u64, (u64, RunningTunnel)>,
    /// Démarrages en cours (évite un double démarrage) : tunnel, connexion utilisée.
    pub starting: Vec<(u64, u64)>,
    pub editing: Option<u64>,
    /// V5 : identifiants SOCKS révélés pour CE tunnel (« Afficher ») ; masqués
    /// par défaut, remis à `None` à la fermeture, au changement de tunnel ou
    /// de panneau, à l'arrêt, au verrouillage et à la fermeture de la fenêtre.
    pub revealed: Option<u64>,
}

/// V5 : masque affiché à la place des identifiants SOCKS (longueur FIXE, ne
/// révèle pas la longueur réelle) ; la valeur n'est jamais dans une propriété
/// Slint tant qu'elle est masquée.
pub const CRED_MASK: &str = "••••••••";

impl TunnelsState {
    /// Une connexion est-elle utilisée par un tunnel en marche ou qui démarre ?
    pub fn uses_conn(&self, conn_id: u64) -> bool {
        self.running.values().any(|(c, _)| *c == conn_id) || self.starting.iter().any(|(_, c)| *c == conn_id)
    }

    fn is_starting(&self, id: u64) -> bool {
        self.starting.iter().any(|(t, _)| *t == id)
    }

    /// En marche ou en train de démarrer : ni relancé, ni supprimé.
    fn is_active(&self, id: u64) -> bool {
        self.running.contains_key(&id) || self.is_starting(id)
    }
}

fn describe(t: &TunnelSpec) -> String {
    match t.kind {
        TunnelKind::Local => {
            format!("Local · {} · 127.0.0.1:{} → {}:{}", t.session, t.port_local, t.cible, t.port_cible)
        }
        TunnelKind::Socks => format!("SOCKS5 · {} · 127.0.0.1:{}", t.session, t.port_local),
    }
}

impl App {
    fn tunnels_path(&self) -> std::path::PathBuf {
        self.ctx.data_dir.join(crate::datafiles::TUNNELS)
    }

    fn save_tunnels(self: &Rc<Self>) {
        let bytes = self.st.borrow().tun.list.to_json();
        let (p, ctx) = (self.tunnels_path(), self.ctx.clone());
        self.blocking(
            move || sshclient_core::appfile::write_atomic(&p, &bytes, ctx.replacer.as_ref()),
            |app, r| {
                if let Err(e) = r {
                    app.status(tx::not_saved(&e.to_string()), true);
                }
            },
        );
    }

    /// Libellés d'état (ports écoutés, connexions) : lus à l'ouverture et sur « Actualiser ».
    pub fn refresh_tunnels_window(&self) {
        // V4 J (revue) : panneau fermé ou application verrouillée (évènement de
        // tunnel en arrière-plan) : seul le compteur de la barre d'état est mis à
        // jour ; aucune liste ni aucun identifiant SOCKS n'est réécrit.
        if !self.ui.get_tunnels_visible() || !self.ui.get_unlocked() || self.st.borrow().locked_now {
            self.clear_tunnel_credentials();
            self.update_tunnel_status();
            return;
        }
        let st = self.st.borrow();
        let rows: Vec<TunnelRow> = st
            .tun
            .list
            .list
            .iter()
            .map(|t| {
                let (state, running) = match st.tun.running.get(&t.id) {
                    Some((_, r)) if !r.is_stopped() => (
                        tx::state_active(
                            r.port,
                            r.stats.active.load(Ordering::Relaxed),
                            r.stats.total.load(Ordering::Relaxed),
                            r.stats.refused.load(Ordering::Relaxed),
                        ),
                        true,
                    ),
                    _ if st.tun.is_starting(t.id) => (tx::state_starting().to_owned(), false),
                    _ => (tx::state_stopped().to_owned(), false),
                };
                TunnelRow {
                    name: t.nom.as_str().into(),
                    detail: describe(t).into(),
                    state: state.into(),
                    running,
                }
            })
            .collect();
        let sel = st.tun.editing.and_then(|id| st.tun.running.get(&id));
        let sel_running = sel.is_some();
        // Identifiants SOCKS du tunnel sélectionné EN MARCHE seulement (V3) ;
        // vidés dès qu'il s'arrête ou n'est plus sélectionné. Jamais copiés.
        // V5 : masqués (masque de longueur fixe) sauf « Afficher » sur CE tunnel.
        let creds = sel.and_then(|(_, r)| if r.is_stopped() { None } else { r.credentials.as_ref() });
        let revealed = creds.is_some() && st.tun.revealed.is_some() && st.tun.revealed == st.tun.editing;
        let (user, pass): (SharedString, SharedString) = match creds {
            Some(c) if revealed => (c.user().into(), c.pass().into()),
            Some(_) => (CRED_MASK.into(), CRED_MASK.into()),
            None => (SharedString::default(), SharedString::default()),
        };
        drop(st);
        if !revealed {
            self.st.borrow_mut().tun.revealed = None;
        }
        self.ui.set_tunnels_rows(ModelRc::new(VecModel::from(rows)));
        self.ui.set_tf_running(sel_running);
        self.ui.set_tf_cred_user(user);
        self.ui.set_tf_cred_pass(pass);
        self.ui.set_tf_cred_revealed(revealed);
        self.update_tunnel_status();
    }

    /// V5 : « Afficher » / « Masquer » les identifiants SOCKS du tunnel
    /// sélectionné en marche (aucun minuteur : pas de remasquage temporisé).
    pub fn tunnels_reveal_toggle(self: &Rc<Self>) {
        if !self.can_run_background() || !self.ui.get_tunnels_visible() {
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            st.tun.revealed = if st.tun.revealed.is_some() { None } else { st.tun.editing };
        }
        self.refresh_tunnels_window();
    }

    /// Efface les identifiants affichés et remasque (verrouillage, fermeture,
    /// arrêt, changement de panneau, fermeture de la fenêtre).
    pub fn clear_tunnel_credentials(&self) {
        self.st.borrow_mut().tun.revealed = None;
        self.ui.set_tf_cred_user(SharedString::default());
        self.ui.set_tf_cred_pass(SharedString::default());
        self.ui.set_tf_cred_revealed(false);
    }

    fn update_tunnel_status(&self) {
        let n = self.st.borrow().tun.running.len();
        self.ui.set_status_tunnels(if n == 0 { SharedString::default() } else { tx::active_count(n).into() });
    }

    fn load_tunnel_form(&self, t: Option<&TunnelSpec>) {
        let d = TunnelSpec {
            port_local: 10000,
            cible: "127.0.0.1".into(),
            port_cible: 22,
            ..TunnelSpec::default()
        };
        let t = t.unwrap_or(&d);
        let ui = &self.ui;
        ui.set_tf_name(t.nom.as_str().into());
        ui.set_tf_kind(if t.kind == TunnelKind::Socks { 1 } else { 0 });
        ui.set_tf_session(t.session.as_str().into());
        ui.set_tf_port_local(i32::from(t.port_local.max(1)));
        ui.set_tf_target(if t.cible.is_empty() { "127.0.0.1".into() } else { t.cible.as_str().into() });
        ui.set_tf_port_target(i32::from(t.port_cible.max(1)));
        ui.set_tf_no_auth(!t.auth);
        ui.set_tf_error(SharedString::default());
        ui.set_tf_editing(t.id != 0);
    }

    pub fn tunnels_open(self: &Rc<Self>) {
        self.panel_prepare(super::panel::Panel::Tunnels);
        self.ui.set_tunnels_selected(-1);
        let mut fresh = TunnelSpec {
            port_local: 10000,
            cible: "127.0.0.1".into(),
            port_cible: 22,
            ..TunnelSpec::default()
        };
        if let Some(s) = self.session_at(self.ui.get_selected_session()) {
            fresh.session = s.alias;
        }
        self.load_tunnel_form(Some(&fresh));
        self.st.borrow_mut().tun.editing = None;
        self.ui.set_tunnels_visible(true);
        self.refresh_tunnels_window();
    }

    pub fn tunnels_select(self: &Rc<Self>, i: i32) {
        let t = usize::try_from(i).ok().and_then(|i| self.st.borrow().tun.list.list.get(i).cloned());
        if let Some(t) = t {
            self.ui.set_tunnels_selected(i);
            self.load_tunnel_form(Some(&t));
            {
                let mut st = self.st.borrow_mut();
                st.tun.editing = Some(t.id);
                st.tun.revealed = None;
            }
            self.refresh_tunnels_window();
        }
    }

    pub fn tunnels_new(self: &Rc<Self>) {
        self.ui.set_tunnels_selected(-1);
        self.load_tunnel_form(None);
        self.st.borrow_mut().tun.editing = None;
        self.refresh_tunnels_window();
    }

    fn tunnel_from_form(&self) -> TunnelSpec {
        let ui = &self.ui;
        let kind = if ui.get_tf_kind() == 1 { TunnelKind::Socks } else { TunnelKind::Local };
        TunnelSpec {
            id: self.st.borrow().tun.editing.unwrap_or(0),
            nom: ui.get_tf_name().to_string(),
            session: ui.get_tf_session().to_string(),
            kind,
            port_local: u16::try_from(ui.get_tf_port_local()).unwrap_or(0),
            cible: if kind == TunnelKind::Local { ui.get_tf_target().to_string() } else { String::new() },
            port_cible: if kind == TunnelKind::Local {
                u16::try_from(ui.get_tf_port_target()).unwrap_or(0)
            } else {
                0
            },
            // Case « Sans authentification » décochée par défaut.
            auth: kind == TunnelKind::Local || !ui.get_tf_no_auth(),
        }
    }

    pub fn tunnels_save(self: &Rc<Self>) {
        let t = self.tunnel_from_form();
        let r = self.st.borrow_mut().tun.list.upsert(&t);
        match r {
            Ok(id) => {
                self.st.borrow_mut().tun.editing = Some(id);
                self.save_tunnels();
                let pos = self.st.borrow().tun.list.list.iter().position(|x| x.id == id);
                self.ui.set_tunnels_selected(pos.and_then(|p| i32::try_from(p).ok()).unwrap_or(-1));
                self.ui.set_tf_editing(true);
                self.ui.set_tf_error(SharedString::default());
                self.refresh_tunnels_window();
                self.status(tx::saved(), false);
            }
            Err(e) => self.ui.set_tf_error(e.into()),
        }
    }

    pub fn tunnels_delete(self: &Rc<Self>) {
        let Some(id) = self.st.borrow().tun.editing else { return };
        if self.st.borrow().tun.is_active(id) {
            return;
        }
        let spec = DialogSpec {
            title: tx::delete_title().into(),
            danger: true,
            buttons: vec![common::delete().into(), common::cancel().into()],
            ..DialogSpec::default()
        };
        self.dialog(spec, move |app, r| {
            if r.button == 0 && !app.st.borrow().tun.is_active(id) {
                app.st.borrow_mut().tun.list.remove(id);
                app.save_tunnels();
                app.tunnels_new();
            }
        });
    }

    pub fn tunnels_start(self: &Rc<Self>) {
        if !self.can_run_background() {
            return;
        }
        let Some(id) = self.st.borrow().tun.editing else { return };
        let Some(spec) = self.st.borrow().tun.list.get(id).cloned() else { return };
        if self.st.borrow().tun.is_active(id) {
            return;
        }
        if !self.st.borrow().sessions.iter().any(|s| s.alias == spec.session) {
            self.ui.set_tf_error(tx::session_not_found(&spec.session).into());
            return;
        }
        let alias = spec.session.clone();
        let go = move |app: &Rc<App>, conn: Arc<Connection>, conn_id: u64| {
            let spec2 = spec.clone();
            app.ctx.rt.spawn(async move {
                let r = start(conn, &spec2).await;
                post(move |app| app.tunnel_started(id, conn_id, r));
            });
        };
        match self.live_conn(&alias) {
            Some((conn_id, conn)) => {
                self.st.borrow_mut().tun.starting.push((id, conn_id));
                go(self, conn, conn_id);
            }
            None => {
                let cell = Rc::new(std::cell::Cell::new(0u64));
                let c2 = Rc::clone(&cell);
                let conn_id =
                    self.connect_background(&alias, Box::new(move |app, conn| go(app, conn, c2.get())));
                cell.set(conn_id);
                self.st.borrow_mut().tun.starting.push((id, conn_id));
            }
        }
        self.refresh_tunnels_window();
    }

    fn tunnel_started(self: &Rc<Self>, id: u64, conn_id: u64, r: Result<RunningTunnel, String>) {
        self.st.borrow_mut().tun.starting.retain(|(t, _)| *t != id);
        let name = self.st.borrow().tun.list.get(id).map(|t| t.nom.clone()).unwrap_or_default();
        let alias = self.st.borrow().tun.list.get(id).map(|t| t.session.clone()).unwrap_or_default();
        match r {
            Ok(t) => {
                let mut w = t.watch_stopped();
                self.ctx.rt.spawn(async move {
                    while !*w.borrow() {
                        if w.changed().await.is_err() {
                            break;
                        }
                    }
                    post(move |app| app.tunnel_ended(id));
                });
                self.status(tx::started(&name, t.port), false);
                self.journal("tunnel", &alias, &format!("{name} : démarré (127.0.0.1:{})", t.port));
                self.st.borrow_mut().tun.running.insert(id, (conn_id, t));
            }
            Err(e) => {
                self.status(tx::error(&name, &e), true);
                self.ui.set_tf_error(e.into());
                self.release_conn_if_unused(conn_id);
            }
        }
        self.refresh_tunnels_window();
    }

    fn tunnel_ended(self: &Rc<Self>, id: u64) {
        let entry = self.st.borrow_mut().tun.running.remove(&id);
        if let Some((conn_id, _t)) = entry {
            let name = self.st.borrow().tun.list.get(id).map(|t| t.nom.clone()).unwrap_or_default();
            let alias = self.st.borrow().tun.list.get(id).map(|t| t.session.clone()).unwrap_or_default();
            self.journal("tunnel", &alias, &format!("{name} : arrêté"));
            self.status(tx::stopped(&name), false);
            self.release_conn_if_unused(conn_id);
        }
        self.refresh_tunnels_window();
    }

    pub fn tunnels_stop(self: &Rc<Self>) {
        let Some(id) = self.st.borrow().tun.editing else { return };
        if let Some((_, t)) = self.st.borrow().tun.running.get(&id) {
            t.stop();
        }
    }

    /// Arrêt de tous les tunnels (fermeture de l'application).
    pub fn tunnels_stop_all(&self) {
        for (_, t) in self.st.borrow().tun.running.values() {
            t.stop();
        }
    }

    pub fn tunnels_close(self: &Rc<Self>) {
        self.ui.set_tunnels_visible(false);
        // V4 J (revue) : plus de tunnel « sélectionné » : rien ne peut réafficher
        // ses identifiants tant que le panneau est fermé.
        self.st.borrow_mut().tun.editing = None;
        self.clear_tunnel_credentials();
    }
}
