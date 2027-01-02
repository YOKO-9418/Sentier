//! Onglets (vues Terminal ou Fichiers d'une connexion), deux groupes au
//! plus (A et B), côte à côte, raccourcis, et interaction avec le terminal.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::index::Side;
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::term::TermMode;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use sshclient_core::limits::{tab_overflow_index, CHANNEL_CLOSE_TIMEOUT};
use sshclient_core::panes::{SessionId, TabId, TabRef, ViewKind};
use sshclient_core::sanitize::{arms_literal_insert, paste_plan, PastePlan};
use sshclient_core::shortcuts::{Command, Key, KeyPress, Pressed};
use sshclient_core::ssh::{ConnError, Connection};
use sshclient_core::tabstrip::{self, Overflow, Strip};
use sshclient_core::usercmd::UserCommand;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::dialogs::DialogSpec;
use super::files::FilesTab;
use super::paneadapter;
use super::{f32_to_u32, post, with_app, App};
use crate::i18n::tabs as tr;
use crate::slint_keys::key_press;
use crate::term::emu::{Emulator, GridSize};
use crate::term::font::GlyphRaster;
use crate::term::input::{
    encode_mouse, map_key_by_layout, mouse_reporting, KeyAction, Mods, MouseButton, MouseKind,
};
use crate::term::palette::Palette;
use crate::term::render::Renderer;
use crate::term::session::{self, TermCmd, TermEvent};
use crate::term::view::{frame_scheduler, FrameCallback, TermShared, TermView};
use crate::ui::TabRow;

/// Type de vue à ouvrir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewTab {
    Terminal,
    Files,
}

pub struct TermTab {
    pub shared: Arc<TermShared>,
    pub view: Option<TermView>,
    pub tx: Option<mpsc::Sender<TermCmd>>,
    pub task: Option<JoinHandle<()>>,
    /// 7.1.4 (audit) : côté écriture du shell, pour fermer le canal si la tâche
    /// doit être interrompue (file de commandes pleine).
    writer: Option<sshclient_core::ssh::shell::ShellWriter>,
    pub on_frame: FrameCallback,
    mouse_down: Option<MouseButton>,
    last_click: Option<(Instant, usize, usize, u8)>,
    selecting: bool,
    /// Taille de police physique utilisée par le rendu.
    px: f32,
    rt: tokio::runtime::Handle,
    /// 7.1.3 : la dernière saisie RÉELLEMENT transmise arme une insertion littérale
    /// du shell (^V, ^Q, Échap, ^X, ^]) : le collage suivant ne part pas encadré
    /// (`sanitize::paste_plan`). Public pour les tests (lecture).
    pub literal_armed: bool,
    /// 7.1.5 : le dernier raccourci de la console était une copie (Ctrl+C tenu).
    copied_by_key: bool,
}

impl Drop for TermTab {
    fn drop(&mut self) {
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(TermCmd::Close);
        }
        // La tâche se termine sur `Close` (ou quand l'émetteur disparaît) ;
        // filet de sécurité si l'envoi reste bloqué (contrôle de flux) : tâche
        // interrompue, puis canal fermé (7.1.4 : sinon la session restait
        // ouverte sur le serveur ; une seconde fermeture est sans effet).
        if let Some(t) = self.task.take() {
            let h = t.abort_handle();
            let w = self.writer.take();
            self.rt.spawn(async move {
                tokio::time::sleep(Duration::from_secs(5)).await;
                h.abort();
                if let Some(w) = w {
                    let _ = tokio::time::timeout(CHANNEL_CLOSE_TIMEOUT, w.close()).await;
                }
            });
        }
    }
}

pub enum TabKind {
    Term(Box<TermTab>),
    Files(Box<FilesTab>),
}

pub struct Tab {
    pub id: u64,
    pub conn_id: u64,
    pub alias: String,
    pub title: String,
    pub banner: String,
    /// Bandeau d'information (neutre) plutôt que d'erreur.
    pub banner_info: bool,
    pub kind: TabKind,
}

impl Tab {
    /// 7.1.4 (audit) : la vue tient une session sur le serveur (terminal relié
    /// à son shell, ou session SFTP ouverte).
    pub fn has_session(&self) -> bool {
        match &self.kind {
            TabKind::Term(t) => t.tx.is_some(),
            TabKind::Files(f) => f.sftp.is_some(),
        }
    }

    pub fn is_term(&self) -> bool {
        matches!(self.kind, TabKind::Term(_))
    }
}

#[derive(Default)]
pub struct Group {
    pub order: Vec<u64>,
    pub active: Option<u64>,
    /// Taille logique de la zone d'affichage (dernier redimensionnement).
    pub pane: (f32, f32),
}

const DOUBLE_CLICK: Duration = Duration::from_millis(450);

/// 7.1.4 : état des groupes A/B tel que l'adaptateur le lit (identifiant,
/// session = connexion, type de chaque onglet ; onglet et groupe actifs ;
/// disposition et partage de l'interface). Lecture seule, rien de conservé.
pub fn tabs_state(st: &super::State, layout: i32, ratio: f32) -> paneadapter::TabsState {
    let group = |g: &Group| paneadapter::GroupState {
        tabs: g
            .order
            .iter()
            .filter_map(|id| st.tabs.iter().find(|t| t.id == *id))
            .map(|t| TabRef {
                id: TabId::new(t.id),
                session: SessionId::new(t.conn_id),
                kind: if t.is_term() { ViewKind::Terminal } else { ViewKind::Files },
            })
            .collect(),
        active: g.active.map(TabId::new),
    };
    let [a, b] = &st.groups;
    paneadapter::TabsState {
        groups: [group(a), group(b)],
        active_group: st.active_group,
        layout: paneadapter::Layout::from_ui(layout, ratio),
    }
}

/// 7.1.4 : places d'une barre d'onglets (`core::tabstrip`) : regroupement par
/// session (alias), places rapportées par l'interface (inconnues : aucune
/// limite), mode du réglage.
fn strip_of(st: &super::State, group: usize, tabs: &[&Tab], active: Option<usize>) -> Strip {
    let keys: Vec<&str> = tabs.iter().map(|t| t.alias.as_str()).collect();
    let cap = st.tab_capacity.get(group).copied().flatten().unwrap_or(usize::MAX);
    tabstrip::strip(&keys, active, cap, Overflow::from_id(&st.settings.ui_tab_overflow))
}

/// Met à jour les lignes d'un modèle sans le remplacer ; rend un modèle neuf seulement si
/// `current` n'est pas modifiable (valeur de départ de Slint).
pub(crate) fn sync_rows<T: Clone + PartialEq + 'static>(
    current: &ModelRc<T>,
    rows: Vec<T>,
) -> Option<ModelRc<T>> {
    let Some(m) = current.as_any().downcast_ref::<VecModel<T>>() else {
        return Some(ModelRc::new(VecModel::from(rows)));
    };
    if m.row_count() != rows.len() {
        m.set_vec(rows);
        return None;
    }
    for (i, r) in rows.into_iter().enumerate() {
        if m.row_data(i).as_ref() != Some(&r) {
            m.set_row_data(i, r);
        }
    }
    None
}

fn to_i32(v: usize) -> i32 {
    i32::try_from(v).unwrap_or(i32::MAX)
}

impl App {
    /// V6 : palette du jeu de couleurs choisi, selon le thème de Windows.
    pub(crate) fn palette(&self) -> Palette {
        let st = self.st.borrow();
        Palette::effective(&st.settings.term_scheme, &st.settings.term_bg, st.dark)
    }

    /// Crée un onglet dans `group` et l'active. Renvoie son identifiant.
    pub fn create_tab(self: &Rc<Self>, conn_id: u64, alias: &str, kind: NewTab, group: usize) -> u64 {
        let id = self.add_tab(conn_id, alias, kind, group);
        self.st.borrow_mut().active_group = group.min(1);
        self.refresh_tabs();
        self.focus_active_view();
        id
    }

    /// Ajoute un onglet à `group` sans toucher au groupe actif ni au clavier.
    fn add_tab(self: &Rc<Self>, conn_id: u64, alias: &str, kind: NewTab, group: usize) -> u64 {
        let group = group.min(1);
        let id = self.st.borrow_mut().new_id();
        let kind = match kind {
            NewTab::Terminal => {
                let (scrollback, _) = {
                    let st = self.st.borrow();
                    (st.settings.scrollback, st.settings.font_px)
                };
                let emu = Emulator::new(GridSize { cols: 80, rows: 24 }, scrollback, self.palette());
                let shared = TermShared::new(emu);
                let on_frame = frame_scheduler(&shared, move || with_app(|app| app.render_tab(id)));
                TabKind::Term(Box::new(TermTab {
                    shared,
                    view: None,
                    tx: None,
                    task: None,
                    writer: None,
                    on_frame,
                    mouse_down: None,
                    last_click: None,
                    selecting: false,
                    px: 0.0,
                    rt: self.ctx.rt.clone(),
                    literal_armed: false,
                    copied_by_key: false,
                }))
            }
            NewTab::Files => TabKind::Files(Box::new(FilesTab::new(&self.st.borrow().settings))),
        };
        {
            let mut st = self.st.borrow_mut();
            st.tabs.push(Tab {
                id,
                conn_id,
                alias: alias.to_owned(),
                title: alias.to_owned(),
                banner: String::new(),
                banner_info: false,
                kind,
            });
            if let Some(g) = st.groups.get_mut(group) {
                g.order.push(id);
                g.active = Some(id);
            }
        }
        if group == 1 && self.ui.get_layout() == 0 {
            self.ui.set_layout(1);
        }
        id
    }

    /// Démarre la vue sur une connexion établie (shell ou SFTP).
    pub fn start_tab(self: &Rc<Self>, tab_id: u64, conn: Arc<Connection>) {
        let is_term = self.st.borrow().tabs.iter().find(|t| t.id == tab_id).map(Tab::is_term);
        match is_term {
            Some(true) => self.start_shell(tab_id, conn),
            Some(false) => self.start_files(tab_id, conn),
            None => {}
        }
    }

    fn start_shell(self: &Rc<Self>, tab_id: u64, conn: Arc<Connection>) {
        let size =
            self.with_term(tab_id, |t| t.shared.lock().size()).unwrap_or(GridSize { cols: 80, rows: 24 });
        self.ctx.rt.spawn(async move {
            let r = conn.open_shell(size.cols, size.rows).await;
            post(move |app| match r {
                Ok(shell) => app.attach_shell(tab_id, shell),
                // 7.1.4 : refus faute de place : vue rouverte sur une autre connexion.
                Err(e) => {
                    if !(matches!(e, ConnError::SessionRefused(_)) && app.reopen_elsewhere(tab_id)) {
                        app.set_tab_banner(tab_id, &tr::terminal_failed(&e.to_string()));
                    }
                }
            });
        });
    }

    fn attach_shell(self: &Rc<Self>, tab_id: u64, shell: sshclient_core::ssh::shell::ShellChannel) {
        let Some((shared, on_frame)) =
            self.with_term(tab_id, |t| (Arc::clone(&t.shared), Arc::clone(&t.on_frame)))
        else {
            // Onglet fermé entre-temps : canal FERMÉ (7.1.4 : simplement détruit, il
            // restait ouvert sur le serveur, jusqu'à `MaxSessions`).
            // 7.1.5 (audit) : détruit dans la tâche, jamais sur le fil de l'interface
            // (la file de réception est vidée à la destruction).
            self.ctx.rt.spawn(async move {
                let shell = shell; // capture entière : sinon seul `writer` part dans la tâche
                let _ = tokio::time::timeout(CHANNEL_CLOSE_TIMEOUT, shell.writer.close()).await;
            });
            return;
        };
        let events: session::EventSink = Arc::new(move |ev| post(move |app| app.term_event(tab_id, ev)));
        let writer = shell.writer.clone();
        let (tx, task) = session::spawn(&self.ctx.rt, shell, shared, on_frame, events);
        let size = self.with_term(tab_id, |t| {
            t.tx = Some(tx.clone());
            t.task = Some(task);
            t.writer = Some(writer);
            t.shared.lock().size()
        });
        if let Some(s) = size {
            let _ = tx.try_send(TermCmd::Resize(s));
        }
        self.set_tab_banner(tab_id, "");
        self.refresh_tabs();
    }

    fn term_event(self: &Rc<Self>, tab_id: u64, ev: TermEvent) {
        match ev {
            TermEvent::Title(t) => {
                {
                    let mut st = self.st.borrow_mut();
                    if let Some(tab) = st.tabs.iter_mut().find(|x| x.id == tab_id) {
                        tab.title = match t {
                            Some(t) => format!("{} — {t}", tab.alias),
                            None => tab.alias.clone(),
                        };
                    }
                }
                self.refresh_tabs();
            }
            TermEvent::Bell => {}
            TermEvent::Closed(code) => {
                let m = match code {
                    Some(c) => tr::session_ended_code(c),
                    None => tr::session_ended().to_owned(),
                };
                self.with_term(tab_id, |t| t.tx = None);
                self.session_released(tab_id);
                self.set_tab_banner(tab_id, &m);
            }
            TermEvent::Error(e) => {
                self.with_term(tab_id, |t| t.tx = None);
                self.session_released(tab_id);
                self.set_tab_banner(tab_id, &tr::disconnected(&e.to_string()));
            }
        }
    }

    /// 7.1.4 (ré-audit) : le shell de l'onglet est terminé (canal fermé) : sa
    /// connexion a de nouveau de la place pour une vue.
    fn session_released(&self, tab_id: u64) {
        let mut st = self.st.borrow_mut();
        if let Some(c) = st.tabs.iter().find(|t| t.id == tab_id).map(|t| t.conn_id) {
            st.full_conns.remove(&c);
        }
    }

    pub fn with_term<R>(&self, tab_id: u64, f: impl FnOnce(&mut TermTab) -> R) -> Option<R> {
        let mut st = self.st.borrow_mut();
        let tab = st.tabs.iter_mut().find(|t| t.id == tab_id)?;
        match &mut tab.kind {
            TabKind::Term(t) => Some(f(t)),
            TabKind::Files(_) => None,
        }
    }

    pub fn set_tab_banner(self: &Rc<Self>, tab_id: u64, banner: &str) {
        self.set_banner_kind(tab_id, banner, false);
    }

    /// Bandeau d'information (connexion en cours…), sans bouton Reconnecter.
    pub fn set_tab_info(self: &Rc<Self>, tab_id: u64, banner: &str) {
        self.set_banner_kind(tab_id, banner, true);
    }

    fn set_banner_kind(self: &Rc<Self>, tab_id: u64, banner: &str, info: bool) {
        {
            let mut st = self.st.borrow_mut();
            if let Some(t) = st.tabs.iter_mut().find(|t| t.id == tab_id) {
                t.banner = banner.to_owned();
                t.banner_info = info;
            }
        }
        self.refresh_tabs();
    }

    fn group_of(&self, tab_id: u64) -> Option<usize> {
        self.st.borrow().groups.iter().position(|g| g.order.contains(&tab_id))
    }

    pub fn active_tab(&self, group: usize) -> Option<u64> {
        self.st.borrow().groups.get(group).and_then(|g| g.active)
    }

    /// Met à jour toute l'UI des onglets (modèles, onglet actif, visibilité).
    pub fn refresh_tabs(self: &Rc<Self>) {
        // V4 I : segments de la barre d'état (onglet fermé, déverrouillage…).
        self.status_segments_refresh();
        let layout = self.ui.get_layout();
        let ratio = self.ui.get_ratio();
        let (rows, actives, banners, visible_terms, active_group, infos, places) = {
            let st = self.st.borrow();
            let mut rows: [Vec<TabRow>; 2] = [Vec::new(), Vec::new()];
            // 7.1.4 : (places affichées, onglets non affichés) de chaque barre.
            let mut places = [(0i32, 0i32); 2];
            let mut actives = [-1i32; 2];
            let mut banners = [String::new(), String::new()];
            let mut infos = [false; 2];
            let mut visible = Vec::new();
            // 7.1.4 : affichage dérivé de l'arbre de volets (adaptateur, pur) :
            // volet A, puis volet B présent seulement avec deux groupes (B masqué
            // en disposition « un », comme avant). Rendu A/B identique.
            let tree = paneadapter::to_tree(&tabs_state(&st, layout, ratio));
            for pane in tree.panes() {
                let gi = usize::from(pane.id() == paneadapter::PANE_B);
                let here: Vec<&Tab> =
                    pane.tabs().iter().filter_map(|r| st.tabs.iter().find(|t| t.id == r.id.get())).collect();
                let active = pane.active().and_then(|a| here.iter().position(|t| t.id == a.get()));
                // 7.1.4 : places de la barre (onglets en trop rangés ou regroupés).
                let strip = strip_of(&st, gi, &here, active);
                if let Some(p) = places.get_mut(gi) {
                    *p = (to_i32(strip.shown), to_i32(strip.hidden()));
                }
                for (i, t) in here.iter().enumerate() {
                    let live = st.conns.iter().any(|c| c.id == t.conn_id && c.is_live());
                    if let Some(r) = rows.get_mut(gi) {
                        r.push(TabRow {
                            id: i32::try_from(t.id % 1_000_000).unwrap_or(0),
                            title: t.title.as_str().into(),
                            kind: if t.is_term() { 0 } else { 1 },
                            connected: live && t.banner.is_empty(),
                            // Pastille : connecté (1), en cours (bandeau d'information, 0),
                            // déconnecté ou erreur (2).
                            state: if live && t.banner.is_empty() {
                                1
                            } else if t.banner_info {
                                0
                            } else {
                                2
                            },
                            slot: strip.slots.get(i).copied().flatten().map_or(-1, to_i32),
                            members: strip.members.get(i).copied().map_or(1, to_i32),
                        });
                    }
                    if active == Some(i) {
                        if let Some(a) = actives.get_mut(gi) {
                            *a = i32::try_from(i).unwrap_or(-1);
                        }
                        if let Some(b) = banners.get_mut(gi) {
                            b.clone_from(&t.banner);
                        }
                        if let Some(f) = infos.get_mut(gi) {
                            *f = t.banner_info;
                        }
                        // Volet de l'arbre = groupe affiché.
                        if t.is_term() {
                            visible.push(t.id);
                        }
                    }
                }
            }
            (rows, actives, banners, visible, usize::from(tree.focus() == paneadapter::PANE_B), infos, places)
        };
        let [ra, rb] = rows;
        let [(shown_a, hidden_a), (shown_b, hidden_b)] = places;
        self.ui.set_tabs_shown_a(shown_a);
        self.ui.set_tabs_shown_b(shown_b);
        self.ui.set_tabs_hidden_a(hidden_a);
        self.ui.set_tabs_hidden_b(hidden_b);
        let mode = tab_overflow_index(&self.st.borrow().settings.ui_tab_overflow);
        self.ui.set_tab_mode(to_i32(mode));
        self.ui.set_banner_info_a(infos[0]);
        self.ui.set_banner_info_b(infos[1]);
        // En place : un modèle neuf recréerait chaque onglet, et couperait un clic ou un
        // glisser en cours (le clavier restait alors bloqué).
        if let Some(m) = sync_rows(&self.ui.get_tabs_a(), ra) {
            self.ui.set_tabs_a(m);
        }
        if let Some(m) = sync_rows(&self.ui.get_tabs_b(), rb) {
            self.ui.set_tabs_b(m);
        }
        self.ui.set_active_a(actives[0]);
        self.ui.set_active_b(actives[1]);
        self.ui.set_banner_a(banners[0].as_str().into());
        self.ui.set_banner_b(banners[1].as_str().into());
        self.ui.set_active_group(i32::try_from(active_group).unwrap_or(0));
        // Visibilité des terminaux : un onglet masqué ne fait aucun rendu.
        let ids: Vec<u64> = self.st.borrow().tabs.iter().filter(|t| t.is_term()).map(|t| t.id).collect();
        for id in ids {
            let vis = visible_terms.contains(&id);
            let needs = self.with_term(id, |t| {
                let was = t.view.as_ref().is_some_and(|v| v.visible);
                if let Some(v) = t.view.as_mut() {
                    v.set_visible(vis);
                }
                if !vis {
                    // Masqué bouton appuyé : le relâchement n'arrivera pas ici.
                    t.mouse_down = None;
                    t.selecting = false;
                }
                vis && !was
            });
            if needs == Some(true) || (vis && self.with_term(id, |t| t.view.is_none()) == Some(true)) {
                self.fit_tab(id);
            }
        }
        self.refresh_files_views();
        self.update_status_right();
    }

    /// 7.1.3 : connexion VIVANTE de l'onglet actif (barre d'état, Réglages > Connexion SSH).
    pub(super) fn active_live_conn(st: &super::State) -> Option<(&str, &Arc<Connection>)> {
        st.groups
            .get(st.active_group)
            .and_then(|g| g.active)
            .and_then(|id| st.tabs.iter().find(|t| t.id == id))
            .and_then(|t| st.conns.iter().find(|c| c.id == t.conn_id && c.is_live()))
            .and_then(|c| c.conn.as_ref().map(|conn| (c.alias.as_str(), conn)))
    }

    pub(super) fn update_status_right(&self) {
        let st = self.st.borrow();
        // 7.1.2 : échange de clés de la session de l'onglet actif (connexion vivante seulement).
        let kex_pq = Self::active_live_conn(&st).map(|(_, c)| c.post_quantum());
        let (kex, kex_label) = super::statusbar::kex_segment(kex_pq);
        self.ui.set_status_kex(kex.into());
        self.ui.set_status_kex_label(kex_label.into());
        self.ui.set_status_kex_pq(kex_pq == Some(true));
        let live = st.conns.iter().filter(|c| c.is_live()).count();
        let transfers = self.transfers_summary();
        let mut s = crate::i18n::statusbar::connections(live);
        if !transfers.is_empty() {
            s.push_str(" — ");
            s.push_str(&transfers);
        }
        self.ui.set_status_right(s.into());
    }

    /// Recalcule la grille d'un terminal visible pour la taille de son groupe.
    pub(crate) fn fit_tab(self: &Rc<Self>, tab_id: u64) {
        let Some(g) = self.group_of(tab_id) else { return };
        let (w, h) = self.st.borrow().groups.get(g).map(|g| g.pane).unwrap_or((0.0, 0.0));
        let sf = self.ui.window().scale_factor();
        let (font, font_px, pal, clear) = {
            let st = self.st.borrow();
            (st.font.clone(), st.settings.font_px, self.palette(), st.term_clear)
        };
        let Some(font) = font else {
            // Police pas encore chargée : nouvel essai bientôt (unique).
            let weak = Rc::downgrade(self);
            slint::Timer::single_shot(Duration::from_millis(200), move || {
                if let Some(app) = weak.upgrade() {
                    app.fit_tab(tab_id);
                }
            });
            return;
        };
        let px = f32::from(font_px) * sf;
        let resized = self.with_term(tab_id, |t| {
            // V6 : aussi quand la police a changé (une seule police en mémoire).
            let same_face = t.view.as_ref().is_some_and(|v| Arc::ptr_eq(v.renderer.raster.face(), &font));
            if !same_face || (t.px - px).abs() > 0.01 {
                let raster = GlyphRaster::new(Arc::clone(&font), px);
                let mut renderer = Renderer::new(raster, pal.clone());
                renderer.clear_bg = clear;
                match t.view.as_mut() {
                    Some(v) => {
                        v.renderer = renderer;
                        t.shared.lock().force_full = true;
                    }
                    None => t.view = Some(TermView::new(Arc::clone(&t.shared), renderer)),
                }
                t.px = px;
            }
            let v = t.view.as_mut()?;
            v.set_visible(true);
            let size = v.fit(w * sf, h * sf);
            if let (Some(s), Some(tx)) = (size, t.tx.as_ref()) {
                let _ = tx.try_send(TermCmd::Resize(s));
            }
            Some(Arc::clone(&t.on_frame))
        });
        if let Some(Some(cb)) = resized {
            if let Some(shared) = self.with_term(tab_id, |t| Arc::clone(&t.shared)) {
                shared.notify(&cb);
            }
        }
    }

    /// Rendu d'un terminal (appelé par le minuteur monocoup).
    pub fn render_tab(self: &Rc<Self>, tab_id: u64) {
        // Verrouillé : vues masquées, aucun rendu (refait au déverrouillage).
        if self.st.borrow().locked_now {
            return;
        }
        let Some(g) = self.group_of(tab_id) else { return };
        if self.active_tab(g) != Some(tab_id) {
            return;
        }
        let focused = self.st.borrow().active_group == g;
        let img = self.with_term(tab_id, |t| {
            let v = t.view.as_mut()?;
            v.focused = focused;
            v.frame()
        });
        if let Some(Some(img)) = img {
            if g == 0 {
                self.ui.set_term_image_a(img);
            } else {
                self.ui.set_term_image_b(img);
            }
        }
    }

    /// Applique la palette courante (thème de Windows, V6 : jeu de couleurs) à
    /// tous les terminaux ouverts : un seul rendu chacun, sans reconstruire la grille.
    pub fn retheme_terminals(self: &Rc<Self>) {
        let pal = self.palette();
        self.ui
            .global::<crate::ui::TermLook>()
            .set_bg(slint::Color::from_rgb_u8(pal.bg.r, pal.bg.g, pal.bg.b));
        let ids: Vec<u64> = self.st.borrow().tabs.iter().filter(|t| t.is_term()).map(|t| t.id).collect();
        for id in ids {
            let cb = self.with_term(id, |t| {
                if let Some(v) = t.view.as_mut() {
                    v.renderer.palette = pal.clone();
                }
                t.shared.lock().set_palette(pal.clone());
                Arc::clone(&t.on_frame)
            });
            if let (Some(cb), Some(sh)) = (cb, self.with_term(id, |t| Arc::clone(&t.shared))) {
                sh.notify(&cb);
            }
        }
    }

    // --- Événements de l'UI ---

    pub fn tab_select(self: &Rc<Self>, group: usize, index: usize) {
        {
            let mut st = self.st.borrow_mut();
            let Some(g) = st.groups.get_mut(group) else { return };
            let Some(id) = g.order.get(index).copied() else { return };
            g.active = Some(id);
            st.active_group = group;
        }
        self.refresh_tabs();
        self.focus_active_view();
    }

    pub fn tab_id_at(&self, group: usize, index: usize) -> Option<u64> {
        self.st.borrow().groups.get(group).and_then(|g| g.order.get(index).copied())
    }

    /// Fermeture demandée par l'utilisateur (confirmation si transferts actifs).
    pub fn tab_close(self: &Rc<Self>, group: usize, index: usize) {
        let Some(id) = self.tab_id_at(group, index) else { return };
        let active = self.files_active_transfers(id);
        if active > 0 {
            let spec = DialogSpec {
                title: tr::close_tab_title().into(),
                text: crate::i18n::files::transfers_will_cancel(active),
                danger: true,
                buttons: vec![tr::close_and_cancel().into(), tr::keep_tab().into()],
                ..DialogSpec::default()
            };
            self.dialog(spec, move |app, r| {
                if r.button == 0 {
                    app.remove_tab(id);
                }
            });
        } else {
            self.remove_tab(id);
            self.focus_active_view();
        }
    }

    pub fn remove_tab(self: &Rc<Self>, id: u64) {
        let (conn_id, tab) = {
            let mut st = self.st.borrow_mut();
            let Some(pos) = st.tabs.iter().position(|t| t.id == id) else { return };
            let tab = st.tabs.remove(pos);
            for g in st.groups.iter_mut() {
                if let Some(i) = g.order.iter().position(|x| *x == id) {
                    g.order.remove(i);
                    if g.active == Some(id) {
                        g.active = g.order.get(i.min(g.order.len().saturating_sub(1))).copied();
                    }
                }
            }
            // 7.1.4 : une session se libère sur cette connexion : de nouveau
            // proposée (audit : seulement si la vue en tenait réellement une).
            if tab.has_session() {
                st.full_conns.remove(&tab.conn_id);
            }
            // Un groupe vide : l'autre prend toute la place (toujours dans A).
            if st.groups[0].order.is_empty() {
                st.groups.swap(0, 1);
                let pane = std::mem::take(&mut st.groups[1].pane);
                st.groups[0].pane = pane;
            }
            if st.groups[1].order.is_empty() {
                st.active_group = 0;
            }
            (tab.conn_id, tab)
        };
        drop(tab); // ferme le canal / annule les transferts
        if self.st.borrow().groups[1].order.is_empty() && self.ui.get_layout() != 0 {
            self.ui.set_layout(0);
        }
        self.release_conn_if_unused(conn_id);
        self.refresh_tabs();
    }

    pub fn tab_move(self: &Rc<Self>, group: usize, index: usize) {
        let Some(id) = self.tab_id_at(group, index) else { return };
        self.move_to_group_at(id, 1 - group.min(1), None);
    }

    /// 7.1.4 : places de la barre du groupe `group` rapportées par l'interface
    /// (largeur changée) ; réaffichage seulement si elles changent.
    pub fn tab_capacity(self: &Rc<Self>, group: usize, capacity: i32) {
        let cap = usize::try_from(capacity).unwrap_or(1).max(1);
        let changed = {
            let mut st = self.st.borrow_mut();
            let Some(c) = st.tab_capacity.get_mut(group) else { return };
            let changed = *c != Some(cap);
            *c = Some(cap);
            changed
        };
        if changed {
            self.refresh_tabs();
        }
    }

    /// 7.1.4 : glisser dans la barre : la place de dépôt (`0..=places
    /// affichées`) devient un rang du groupe (onglets rangés ou regroupés sautés).
    pub fn tab_reorder_slot(self: &Rc<Self>, group: usize, from: usize, slot: usize) {
        let to = {
            let st = self.st.borrow();
            let Some(g) = st.groups.get(group) else { return };
            let here: Vec<&Tab> =
                g.order.iter().filter_map(|id| st.tabs.iter().find(|t| t.id == *id)).collect();
            let active = g.active.and_then(|a| here.iter().position(|t| t.id == a));
            strip_of(&st, group, &here, active).insert_index(slot)
        };
        self.tab_reorder(group, from, to);
    }

    /// V4 F : glisser-déposer dans la barre d'un groupe : l'onglet `from` passe
    /// avant l'onglet `to` (`to` = nombre d'onglets : à la fin). Hors bornes : rien.
    pub fn tab_reorder(self: &Rc<Self>, group: usize, from: usize, to: usize) {
        let changed = {
            let mut st = self.st.borrow_mut();
            let Some(g) = st.groups.get_mut(group) else { return };
            super::taborder::reorder(&mut g.order, from, to)
        };
        if changed {
            self.refresh_tabs();
        }
    }

    /// V4 F : onglet `from` déposé sur la barre de l'AUTRE groupe, en position
    /// `at` : même effet que « Déplacer vers l'autre groupe », à cet endroit.
    pub fn tab_drop_other(self: &Rc<Self>, group: usize, from: usize, at: usize) {
        let Some(id) = self.tab_id_at(group, from) else { return };
        self.move_to_group_at(id, 1 - group.min(1), Some(at));
    }

    fn move_to_group(self: &Rc<Self>, id: u64, to: usize) {
        self.move_to_group_at(id, to, None);
    }

    fn move_to_group_at(self: &Rc<Self>, id: u64, to: usize, at: Option<usize>) {
        self.place_in_group(id, to, at);
        self.refresh_tabs();
        self.focus_active_view();
    }

    fn place_in_group(self: &Rc<Self>, id: u64, to: usize, at: Option<usize>) {
        {
            let mut st = self.st.borrow_mut();
            for g in st.groups.iter_mut() {
                super::taborder::remove_id(&mut g.order, &mut g.active, id);
            }
            if let Some(g) = st.groups.get_mut(to) {
                super::taborder::insert_id(&mut g.order, &mut g.active, id, at);
            }
            st.active_group = to;
        }
        if to == 1 && self.ui.get_layout() == 0 {
            self.ui.set_layout(1);
        }
        if self.st.borrow().groups[1].order.is_empty() {
            self.ui.set_layout(0);
            self.st.borrow_mut().active_group = 0;
        }
    }

    /// Ctrl+Maj+D : affiche l'autre vue de la même connexion dans le groupe B ;
    /// un nouvel appui revient à un seul groupe.
    pub fn side_by_side(self: &Rc<Self>) {
        if self.ui.get_layout() != 0 {
            let b: Vec<u64> = self.st.borrow().groups[1].order.clone();
            for id in b {
                self.move_to_group(id, 0);
            }
            self.ui.set_layout(0);
            self.st.borrow_mut().active_group = 0;
            self.refresh_tabs();
            self.focus_active_view();
            return;
        }
        if self.open_beside() {
            self.st.borrow_mut().active_group = 1;
            self.refresh_tabs();
            self.focus_active_view();
        }
    }

    /// L'autre vue de la connexion active, dans le groupe B ; `false` si impossible.
    /// 7.1.5 (relectures R1-B, R2-1) : ni groupe actif changé, ni clavier pris : à l'ouverture
    /// d'une session, cela arrive pendant que l'utilisateur tape, ici ou ailleurs.
    pub(crate) fn open_beside(self: &Rc<Self>) -> bool {
        let g = self.st.borrow().active_group;
        let Some(id) = self.active_tab(g) else { return false };
        let (conn_id, alias, is_term) = {
            let st = self.st.borrow();
            let Some(t) = st.tabs.iter().find(|t| t.id == id) else { return false };
            (t.conn_id, t.alias.clone(), t.is_term())
        };
        let want_term = !is_term;
        let existing = self
            .st
            .borrow()
            .tabs
            .iter()
            .find(|t| t.conn_id == conn_id && t.is_term() == want_term)
            .map(|t| t.id);
        // La disposition ne change que si l'autre vue existe ou s'ouvre (groupe B jamais vide).
        match existing {
            Some(other) => {
                self.place_in_group(other, 1, None);
                self.st.borrow_mut().active_group = g;
            }
            None => {
                let conn = self
                    .st
                    .borrow()
                    .conns
                    .iter()
                    .find(|c| c.id == conn_id && c.is_live())
                    .and_then(|c| c.conn.clone());
                match conn {
                    Some(c) => {
                        let kind = if want_term { NewTab::Terminal } else { NewTab::Files };
                        let t = self.add_tab(conn_id, &alias, kind, 1);
                        self.refresh_tabs();
                        self.start_tab(t, c);
                    }
                    None => {
                        self.status(tr::other_view_unavailable(), true);
                        return false;
                    }
                }
            }
        }
        self.refresh_tabs();
        true
    }

    pub fn layout_changed(self: &Rc<Self>, layout: i32) {
        let layout = layout.clamp(0, 2);
        if layout == 0 {
            let b: Vec<u64> = self.st.borrow().groups[1].order.clone();
            for id in b {
                self.move_to_group(id, 0);
            }
            // 7.1.4 (audit) : un seul groupe : A est le groupe actif, même si B
            // (vide) l'était ; sinon la vue suivante s'ouvrait dans B et
            // rebasculait en deux groupes.
            self.st.borrow_mut().active_group = 0;
        }
        self.ui.set_layout(layout);
        self.refresh_tabs();
        self.focus_active_view();
        self.settings_changed();
    }

    /// Nouvel onglet sur la connexion de l'onglet `index` du groupe.
    pub fn tab_new_view(self: &Rc<Self>, group: usize, index: usize, kind: NewTab, force_new: bool) {
        let Some(id) = self.tab_id_at(group, index) else { return };
        let (alias, conn_id) = {
            let st = self.st.borrow();
            let Some(t) = st.tabs.iter().find(|t| t.id == id) else { return };
            (t.alias.clone(), t.conn_id)
        };
        // 7.1.4 : connexion pleine (le serveur a refusé une session faute de
        // place) : la vue va sur une autre connexion de la session qui a de la
        // place, sinon sur une nouvelle.
        let full = self.st.borrow().full_conns.contains(&conn_id);
        let conn = if force_new || full {
            None
        } else {
            self.st
                .borrow()
                .conns
                .iter()
                .find(|c| c.id == conn_id && c.is_live())
                .and_then(|c| c.conn.clone())
        };
        match conn {
            Some(c) => {
                let t = self.create_tab(conn_id, &alias, kind, group);
                self.start_tab(t, c);
            }
            None => self.open_session(&alias, kind, force_new || !full, group),
        }
    }

    pub fn reconnect(self: &Rc<Self>, group: usize) {
        let Some(id) = self.active_tab(group) else { return };
        let (alias, is_term, at) = {
            let st = self.st.borrow();
            let Some(t) = st.tabs.iter().find(|t| t.id == id) else { return };
            let at = st.groups.get(group).and_then(|g| g.order.iter().position(|x| *x == id));
            (t.alias.clone(), t.is_term(), at.unwrap_or(0))
        };
        // Reconnexion explicite = nouvelle connexion et nouvelle authentification. L'onglet
        // neuf prend la place de l'ancien AVANT son retrait : disposition et ordre gardés.
        self.open_session(&alias, if is_term { NewTab::Terminal } else { NewTab::Files }, true, group);
        if let Some(g) = self.st.borrow_mut().groups.get_mut(group) {
            let last = g.order.len().saturating_sub(1);
            super::taborder::reorder(&mut g.order, last, at);
        }
        self.remove_tab(id);
    }

    pub fn group_activated(self: &Rc<Self>, group: usize) {
        let changed = {
            let mut st = self.st.borrow_mut();
            let c = st.active_group != group;
            st.active_group = group;
            c
        };
        if changed {
            self.ui.set_active_group(i32::try_from(group).unwrap_or(0));
            // Curseur plein/creux selon le focus : redessiner les deux terminaux visibles.
            for g in 0..2 {
                if let Some(id) = self.active_tab(g) {
                    let n = self.with_term(id, |t| (Arc::clone(&t.shared), Arc::clone(&t.on_frame)));
                    if let Some((sh, cb)) = n {
                        sh.lock().force_full = true;
                        sh.notify(&cb);
                    }
                }
            }
        }
    }

    /// Collage nettoyé ; confirmation si plusieurs lignes hors bracketed paste.
    /// 7.1.3 : décision pure `sanitize::paste_plan` (jamais encadré quand une
    /// insertion littérale est armée : ^V, ^Q, Échap, ^X ou ^], voir `literal_armed`).
    pub(crate) fn paste(self: &Rc<Self>, tab_id: u64) {
        let Some(raw) = sshclient_platform::clipboard::get_text() else {
            self.status(tr::nothing_to_paste(), false);
            return;
        };
        // Affichage suspendu (Ctrl+S) : ^Q partira devant le collage. Un shell sans contrôle
        // de flux le lirait comme une insertion littérale : mêmes précautions.
        let Some((mode, armed)) = self.with_term(tab_id, |t| {
            let e = t.shared.lock();
            (e.mode(), t.literal_armed || e.output_stopped(Instant::now()))
        }) else {
            return;
        };
        let (text, lines, literal) = match paste_plan(&raw, mode.contains(TermMode::BRACKETED_PASTE), armed) {
            PastePlan::Nothing => {
                self.status(tr::nothing_to_paste(), false);
                return;
            }
            PastePlan::Send { bytes, newline_removed } => {
                // V7 (audit) : jamais d'exécution automatique d'une ligne collée.
                if !bytes.is_empty() {
                    self.send_input(tab_id, bytes);
                }
                if newline_removed {
                    self.status(tr::paste_newline_removed(), false);
                }
                return;
            }
            PastePlan::Confirm { text, lines, literal } => (text, lines, literal),
        };
        // 7.1.2 (audit Rb-1, Rc, Rd) : chaque ligne montrée et marquée, coupures comptées, rien de caché.
        let preview = sshclient_core::sanitize::paste_preview(&text);
        let spec = DialogSpec {
            title: tr::paste_title(lines),
            text: if literal { tr::paste_text_literal() } else { tr::paste_text() }.into(),
            detail: preview,
            danger: true,
            buttons: vec![tr::paste().into(), crate::i18n::common::cancel().into()],
            ..DialogSpec::default()
        };
        self.dialog(spec, move |app, r| {
            if r.button == 0 {
                app.send_input(tab_id, text.into_bytes());
            }
        });
    }

    pub(crate) fn send_input(self: &Rc<Self>, tab_id: u64, mut bytes: Vec<u8>) {
        let mut resumed = false;
        // Remonté dans l'historique, ou texte sélectionné : l'image change tout de suite,
        // sans attendre une réponse (un mot de passe tapé n'en a aucune).
        let redraw = self.with_term(tab_id, |t| {
            let mut e = t.shared.lock();
            let changed = e.display_offset() != 0 || e.selection_range().is_some();
            e.scroll_to_bottom();
            e.clear_selection();
            changed.then(|| (Arc::clone(&t.shared), Arc::clone(&t.on_frame)))
        });
        if let Some(Some((sh, cb))) = redraw {
            sh.notify(&cb);
        }
        let sent = self.with_term(tab_id, |t| {
            let mut e = t.shared.lock();
            let Some(tx) = t.tx.as_ref() else { return true };
            // Audit 7.1.3 Ra-3 : l'état ne suit que ce qui part vraiment (une saisie
            // refusée, file pleine, laisse le shell dans l'état précédent).
            let Ok(place) = tx.try_reserve() else { return false };
            // Affichage suspendu par un Ctrl+S antérieur : cette touche le reprend (^Q devant).
            resumed = !matches!(bytes[..], [0x11 | 0x13]) && e.resume_output(Instant::now());
            e.note_input(&bytes);
            t.literal_armed = arms_literal_insert(&bytes);
            if resumed {
                bytes.insert(0, 0x11);
            }
            place.send(TermCmd::Input(bytes));
            true
        });
        if sent == Some(false) {
            self.status(tr::input_ignored(), true);
        } else if resumed {
            self.status(tr::output_resumed(), false);
        }
    }

    /// Clavier du terminal. Renvoie `true` si la touche est consommée.
    pub fn term_key(self: &Rc<Self>, group: usize, text: &str, ctrl: bool, alt: bool, shift: bool) -> bool {
        // V4 D : fenêtre modale ouverte (ou application verrouillée) : la touche est
        // consommée et JAMAIS envoyée au distant (un dialogue sans champ laissait le
        // focus au terminal).
        if self.keys_blocked() {
            return true;
        }
        self.group_activated(group);
        self.st.borrow_mut().last_term_key = Some(std::time::Instant::now());
        let Some(id) = self.active_tab(group) else { return false };
        let Some(mode) = self.with_term(id, |t| t.shared.lock().mode()) else { return false };
        let press = key_press(text, ctrl, alt, shift, false);
        // 7.1.5 : raccourcis de la console, tous modifiables. Ceux qui n'ont rien à
        // faire (Ctrl+C sans sélection…) laissent la touche partir au serveur.
        if self.term_shortcut(id, &press, mode) {
            return true;
        }
        // V6 : Maj+PgPréc/PgSuiv = historique quand la molette seule zoome.
        let plain_zoom = {
            let s = &self.st.borrow().settings;
            s.wheel_zoom && s.wheel_zoom_plain
        };
        if plain_zoom && shift && !ctrl && !alt && !mode.contains(TermMode::ALT_SCREEN) {
            let page = match press.key {
                Pressed::Named(Key::PageUp) => 1,
                Pressed::Named(Key::PageDown) => -1,
                _ => 0,
            };
            if page != 0 {
                let rows = i32::from(self.with_term(id, |t| t.shared.lock().size().rows).unwrap_or(24));
                self.term_update(id, |e| e.scroll_lines(page * rows.saturating_sub(1).max(1)));
                return true;
            }
        }
        // Commandes générales et actions (Ctrl ou touche F seulement dans un
        // terminal), sinon la touche part au distant.
        if self.user_shortcut(&press, true) {
            return true;
        }
        // 7.1.5 : puis la même touche, lue selon la disposition du clavier.
        let layout = self.layout_press(&press);
        if layout.as_ref().is_some_and(|l| self.term_shortcut(id, l, mode) || self.user_shortcut(l, true)) {
            return true;
        }
        match map_key_by_layout(&press, layout.as_ref(), mode) {
            KeyAction::Send(b) => {
                self.send_input(id, b);
                true
            }
            KeyAction::Ignore => false,
        }
    }

    /// Raccourci de la console pour cette frappe, s'il a quelque chose à faire.
    fn term_shortcut(self: &Rc<Self>, id: u64, press: &KeyPress<'_>, mode: TermMode) -> bool {
        let command = {
            let st = self.st.borrow();
            st.act.bindings.terminal_command(press, st.settings.ctrl_v_remote)
        };
        command.is_some_and(|c| self.term_command(id, c, mode))
    }

    /// Modifie l'affichage de la console `id`, puis la redessine.
    fn term_update(&self, id: u64, f: impl FnOnce(&mut Emulator)) {
        let cb = self.with_term(id, |t| {
            f(&mut t.shared.lock());
            (Arc::clone(&t.shared), Arc::clone(&t.on_frame))
        });
        if let Some((sh, cb)) = cb {
            sh.notify(&cb);
        }
    }

    /// 7.1.5 : raccourci de la console (portée `Terminal`). Renvoie `false` quand
    /// la touche doit suivre son cours normal, vers le serveur.
    fn term_command(self: &Rc<Self>, id: u64, c: Command, mode: TermMode) -> bool {
        // Touche tenue après une copie : la répétition ne doit pas interrompre le
        // programme (la sélection, elle, vient d'être retirée).
        let held = self.ui.global::<crate::ui::KeyHints>().get_repeat();
        let copied = self.with_term(id, |t| std::mem::take(&mut t.copied_by_key)).unwrap_or(false);
        match c {
            Command::TermCopyOnly => self.run_command(UserCommand::Copy),
            Command::TermCopy | Command::TermCut => {
                let (selected, cut) = self
                    .with_term(id, |t| {
                        let mut e = t.shared.lock();
                        let mut text = e.selection_text();
                        // Tout juste collé, en surbrillance (bash, zsh) : l'œil le croit sélectionné,
                        // et ^X serait sans effet visible. Touche en attente : ^X part.
                        if c == Command::TermCut && text.is_none() && !held && !t.literal_armed {
                            e.select_highlighted();
                            text = e.selection_text();
                        }
                        (text, e.cut_keys(t.literal_armed))
                    })
                    .unwrap_or_default();
                match selected {
                    // Rien à couper : ^X armerait le shell (touche suivante avalée, éditeur
                    // ouvert par ^X^E) sans rien montrer. Il n'est utile qu'en plein écran (nano).
                    None if c == Command::TermCut && !mode.contains(TermMode::ALT_SCREEN) => {
                        if !held {
                            self.status(tr::nothing_to_cut(), false);
                        }
                    }
                    None if !(held && copied) => return false,
                    None => {}
                    // Copie refusée par Windows : sélection gardée (et montrée), rien d'envoyé.
                    Some(text) if !self.clipboard_put(&text) => {
                        self.term_update(id, |_| {});
                        return true;
                    }
                    Some(_) => match cut {
                        // Commande en cours de frappe : coupée pour de bon, par le shell.
                        Some(keys) if c == Command::TermCut => self.send_input(id, keys),
                        _ => {
                            self.term_update(id, Emulator::clear_selection);
                            if c == Command::TermCut {
                                self.status(tr::cut_copied_only(), false);
                            }
                        }
                    },
                }
                self.with_term(id, |t| t.copied_by_key = true);
            }
            Command::TermPaste | Command::TermPaste2 | Command::TermPaste3 => {
                self.run_command(UserCommand::Paste);
            }
            // Programme plein écran (vim, nano, tmux) : la touche est à lui.
            Command::TermSelectAll | Command::TermSelectCommand if mode.contains(TermMode::ALT_SCREEN) => {
                return false;
            }
            // Touche tenue : la commande, puis tout, une fois chacune.
            Command::TermSelectAll | Command::TermSelectCommand if held => {}
            // Second appui, ou rien de tapé : tout.
            Command::TermSelectAll => {
                let command_first = self.st.borrow().settings.select_command_first;
                self.term_update(id, |e| {
                    if !(command_first && e.select_command()) {
                        e.select_all();
                    }
                });
            }
            Command::TermSelectCommand => {
                self.term_update(id, |e| {
                    e.clear_selection();
                    e.select_command();
                });
                if self.with_term(id, |t| t.shared.lock().selection_text()).flatten().is_none() {
                    self.status(tr::no_command_typed(), false);
                }
            }
            Command::TermLineStart => self.send_input(id, vec![0x01]),
            Command::TermTextSize if self.st.borrow().settings.wheel_zoom => self.zoom_reset(),
            _ => return false,
        }
        true
    }

    /// Raccourcis hors terminal : commandes générales et actions.
    pub fn global_key(self: &Rc<Self>, text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> bool {
        if self.keys_blocked() {
            return true;
        }
        let press = key_press(text, ctrl, alt, shift, win);
        self.user_shortcut(&press, false)
            || self.layout_press(&press).is_some_and(|l| self.user_shortcut(&l, false))
    }

    pub fn term_resized(self: &Rc<Self>, group: usize, w: f32, h: f32) {
        if let Some(g) = self.st.borrow_mut().groups.get_mut(group) {
            g.pane = (w, h);
        }
        if let Some(id) = self.active_tab(group) {
            if self.with_term(id, |_| ()).is_some() {
                self.fit_tab(id);
            }
        }
    }

    fn cell_at(&self, tab_id: u64, x: f32, y: f32) -> Option<(usize, usize)> {
        let sf = self.ui.window().scale_factor();
        self.with_term(tab_id, |t| {
            let m = t.view.as_ref()?.renderer.raster.metrics;
            let col = f32_to_u32(x * sf) / m.width.max(1);
            let line = f32_to_u32(y * sf) / m.height.max(1);
            Some((usize::try_from(col).ok()?, usize::try_from(line).ok()?))
        })
        .flatten()
    }

    /// Souris : rapportée au distant s'il l'a demandé (Maj = sélection locale),
    /// sinon sélection (double clic = mot, triple = ligne).
    #[allow(clippy::too_many_arguments)]
    pub fn term_mouse(
        self: &Rc<Self>,
        group: usize,
        kind: i32,
        button: i32,
        x: f32,
        y: f32,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) {
        // 7.1.4 : seul un appui rend le groupe actif (survol et relâchement : rien).
        if kind == 0 {
            self.group_activated(group);
        }
        let Some(id) = self.active_tab(group) else { return };
        let Some((col, line)) = self.cell_at(id, x, y) else { return };
        let Some(mode) = self.with_term(id, |t| t.shared.lock().mode()) else { return };
        let kind = match kind {
            0 => MouseKind::Press,
            1 => MouseKind::Release,
            _ => MouseKind::Motion,
        };
        let held = self.with_term(id, |t| t.mouse_down).flatten();
        // Relâchement sans appui dans cette console (onglet changé entre-temps) : rien.
        if kind == MouseKind::Release && held.is_none() {
            return;
        }
        let btn = match (kind, button) {
            (MouseKind::Motion, _) => held.unwrap_or(MouseButton::None),
            (_, 0) => MouseButton::Left,
            (_, 1) => MouseButton::Middle,
            (_, 2) => MouseButton::Right,
            _ => return,
        };
        self.with_term(id, |t| match kind {
            MouseKind::Press => t.mouse_down = Some(btn),
            MouseKind::Release => t.mouse_down = None,
            MouseKind::Motion => {}
        });
        if mouse_reporting(mode) && !shift {
            let c = u16::try_from(col).unwrap_or(u16::MAX);
            let l = u16::try_from(line).unwrap_or(u16::MAX);
            if let Some(bytes) =
                encode_mouse(btn, kind, c, l, Mods { ctrl, alt, shift }, mode, held.is_some())
            {
                self.send_input_raw(id, bytes);
            }
            return;
        }
        let cb = self.with_term(id, |t| {
            match (kind, btn) {
                (MouseKind::Press, MouseButton::Left) => {
                    let now = Instant::now();
                    let count = match t.last_click {
                        Some((at, c, l, n))
                            if now.duration_since(at) < DOUBLE_CLICK && c == col && l == line =>
                        {
                            n % 3 + 1
                        }
                        _ => 1,
                    };
                    t.last_click = Some((now, col, line, count));
                    let ty = match count {
                        2 => SelectionType::Semantic,
                        3 => SelectionType::Lines,
                        _ => SelectionType::Simple,
                    };
                    let mut e = t.shared.lock();
                    if count == 1 {
                        e.clear_selection();
                    }
                    e.start_selection(ty, col, line, Side::Left);
                    if count > 1 {
                        e.update_selection(col, line, Side::Right);
                    }
                    t.selecting = true;
                }
                (MouseKind::Motion, MouseButton::Left) if t.selecting => {
                    t.shared.lock().update_selection(col, line, Side::Right);
                }
                (MouseKind::Release, _) => t.selecting = false,
                _ => return None,
            }
            Some((Arc::clone(&t.shared), Arc::clone(&t.on_frame)))
        });
        if let Some(Some((sh, cb))) = cb {
            sh.notify(&cb);
        }
    }

    fn send_input_raw(&self, tab_id: u64, bytes: Vec<u8>) {
        let _ = self.with_term(tab_id, |t| t.tx.as_ref().map(|tx| tx.try_send(TermCmd::Input(bytes))));
    }

    /// Molette : au distant (souris), en flèches (écran alternatif), ou historique.
    #[allow(clippy::too_many_arguments)]
    pub fn term_wheel(
        self: &Rc<Self>,
        group: usize,
        dy: f32,
        x: f32,
        y: f32,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) {
        let Some(id) = self.active_tab(group) else { return };
        let Some(mode) = self.with_term(id, |t| t.shared.lock().mode()) else { return };
        // V6 : zoom à la molette (règles : `term::zoom::wheel_use`).
        let (zoom_enabled, plain_zoom) = {
            let s = &self.st.borrow().settings;
            (s.wheel_zoom, s.wheel_zoom_plain)
        };
        let wc = crate::term::zoom::WheelCtx {
            zoom_enabled,
            plain_zoom,
            ctrl,
            shift,
            alt,
            mouse_mode: mouse_reporting(mode),
            alt_screen: mode.contains(TermMode::ALT_SCREEN),
        };
        if crate::term::zoom::wheel_use(wc) == crate::term::zoom::WheelUse::Zoom {
            self.zoom_push(dy);
            return;
        }
        let lines = (dy / 40.0).round();
        let lines = if lines == 0.0 && dy != 0.0 { dy.signum() } else { lines };
        let n = super::f32_to_i32(lines).clamp(-20, 20);
        if n == 0 {
            return;
        }
        if mouse_reporting(mode) && !shift {
            let Some((col, line)) = self.cell_at(id, x, y) else { return };
            let btn = if n > 0 { MouseButton::WheelUp } else { MouseButton::WheelDown };
            let (c, l) = (u16::try_from(col).unwrap_or(u16::MAX), u16::try_from(line).unwrap_or(u16::MAX));
            for _ in 0..n.unsigned_abs() {
                if let Some(b) =
                    encode_mouse(btn, MouseKind::Press, c, l, Mods { ctrl, alt, shift }, mode, false)
                {
                    self.send_input_raw(id, b);
                }
            }
            return;
        }
        if mode.contains(TermMode::ALT_SCREEN) && mode.contains(TermMode::ALTERNATE_SCROLL) {
            let app_cursor = mode.contains(TermMode::APP_CURSOR);
            let seq: &[u8] = match (n > 0, app_cursor) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            let bytes: Vec<u8> = seq.repeat(usize::try_from(n.unsigned_abs()).unwrap_or(1));
            self.send_input_raw(id, bytes);
            return;
        }
        let cb = self.with_term(id, |t| {
            t.shared.lock().scroll_lines(n * 3);
            (Arc::clone(&t.shared), Arc::clone(&t.on_frame))
        });
        if let Some((sh, cb)) = cb {
            sh.notify(&cb);
        }
    }
}
