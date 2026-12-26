//! V4 I — menus contextuels de l'application (`MenuPopup`) : sessions,
//! onglets, boutons d'action, listes de fichiers, terminal (copier/coller),
//! segment « actions en cours » de la barre d'état.
//!
//! - Lignes ET raccourcis affichés construits À L'OUVERTURE (fixes + assignés
//!   lus à ce moment ; aucune observation permanente) ; menu vidé à la fermeture
//!   et au verrouillage, jamais ouvert verrouillé ni sous une fenêtre modale.
//! - Chaque entrée appelle EXACTEMENT la fonction du bouton ou du menu existant
//!   (confirmations comprises). La cible est mémorisée par identité (alias,
//!   onglet, action), jamais par un indice qui pourrait avoir changé.

use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};
use sshclient_core::shortcuts::{Command, Owner};
use sshclient_core::usercmd::{
    ActionCmd, FilesViewCmd, MenuKind, NewTabCmd, SessionCmd, TabCmd, UserCommand,
};

use super::tabs::NewTab;
use super::App;
use crate::i18n::actions::combo_label;
use crate::i18n::common;
use crate::i18n::menu as tx;
use crate::ui::{IconName, MenuEntry};

/// Cible du menu ouvert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuTarget {
    Session(String),
    Tab(u64),
    Action(u64),
    Files {
        group: usize,
        tab: u64,
        side: i32,
    },
    Term {
        group: usize,
        tab: u64,
    },
    RunningActions,
    /// V6 : barre de menus de la fenêtre (Fichier, Affichage, Outils).
    Main,
    /// 7.1.1 : menu « Affichage » de la vue Fichiers (vue étroite).
    FilesView {
        group: usize,
        tab: u64,
    },
    /// 7.1.4 : bouton « + » d'une barre d'onglets : nouvel onglet dans `group`,
    /// sur la session `alias` (lue à l'ouverture du menu).
    NewTab {
        group: usize,
        alias: Option<String>,
    },
    /// 7.1.4 : liste des onglets d'un groupe : identifiants relevés à
    /// l'ouverture (ligne `n` = `ids[n]`, retrouvé à l'activation).
    TabList {
        ids: Vec<u64>,
    },
}

impl MenuTarget {
    /// Menu d'où viennent les identifiants de ses lignes.
    fn kind(&self) -> MenuKind {
        match self {
            MenuTarget::Session(_) => MenuKind::Session,
            MenuTarget::Tab(_) => MenuKind::Tab,
            MenuTarget::Action(_) => MenuKind::Action,
            MenuTarget::Files { .. } => MenuKind::Files,
            MenuTarget::Term { .. } => MenuKind::Term,
            MenuTarget::RunningActions => MenuKind::RunningActions,
            MenuTarget::Main => MenuKind::Main,
            MenuTarget::FilesView { .. } => MenuKind::FilesView,
            MenuTarget::NewTab { .. } => MenuKind::NewTab,
            MenuTarget::TabList { .. } => MenuKind::TabList,
        }
    }
}

#[derive(Default)]
pub struct MenuState {
    pub target: Option<MenuTarget>,
    /// (activable, séparateur) par ligne : navigation ↑/↓.
    pub flags: Vec<(bool, bool)>,
}

/// Ligne suivante activable depuis `from` dans la direction `dir` (±1), en
/// boucle ; `from` hors bornes = avant le début (↓) ou après la fin (↑).
/// Aucune ligne activable : -1.
#[must_use]
pub fn next_entry(flags: &[(bool, bool)], from: i32, dir: i32) -> i32 {
    let n = i32::try_from(flags.len()).unwrap_or(i32::MAX);
    if n == 0 {
        return -1;
    }
    let dir = if dir < 0 { -1 } else { 1 };
    let mut i = if (0..n).contains(&from) {
        from
    } else if dir > 0 {
        -1
    } else {
        n
    };
    for _ in 0..n {
        i = (i + dir).rem_euclid(n);
        let ok = usize::try_from(i).ok().and_then(|u| flags.get(u)).is_some_and(|(en, sep)| *en && !*sep);
        if ok {
            return i;
        }
    }
    -1
}

fn entry(id: &str, icon: IconName, label: &str, shortcut: String) -> MenuEntry {
    MenuEntry {
        id: id.into(),
        icon,
        label: label.into(),
        shortcut: shortcut.into(),
        enabled: true,
        separator: false,
    }
}

fn separator() -> MenuEntry {
    MenuEntry { separator: true, ..MenuEntry::default() }
}

/// 7.1.4 : lignes `start..end` de la liste des onglets (`n` onglets, actif
/// `active`) pour une fenêtre de `fit` lignes : toutes si elles tiennent ;
/// sinon `fit - 2` (3 au moins) autour de l'actif, la place restante étant
/// pour un séparateur et « Tous les onglets… ».
fn list_window(n: usize, active: usize, fit: usize) -> (usize, usize) {
    if n <= fit.max(3) {
        return (0, n);
    }
    let keep = fit.saturating_sub(2).max(3);
    let start = active.saturating_sub(keep / 2).min(n.saturating_sub(keep));
    (start, start.saturating_add(keep).min(n))
}

impl App {
    fn combo_text(&self, o: Owner) -> String {
        self.st.borrow().act.combo_of(o).map(|c| combo_label(&c)).unwrap_or_default()
    }

    /// Premier raccourci assigné parmi `commands` (aucun : vide).
    fn keys(&self, commands: &[Command]) -> String {
        self.st.borrow().act.first_label(commands)
    }

    fn menu_show(self: &Rc<Self>, target: MenuTarget, entries: Vec<MenuEntry>, x: f32, y: f32) {
        if self.menu_set(target, entries, x, y) {
            self.ui.invoke_open_ctx_menu();
        }
    }

    /// Lignes, cible et position du menu ; `false` (rien changé) si verrouillé
    /// ou sous une fenêtre modale.
    fn menu_set(&self, target: MenuTarget, entries: Vec<MenuEntry>, x: f32, y: f32) -> bool {
        if !self.ui.get_unlocked() || self.st.borrow().locked_now || self.modal_open() {
            return false;
        }
        {
            let mut st = self.st.borrow_mut();
            st.menu.flags = entries.iter().map(|e| (e.enabled, e.separator)).collect();
            st.menu.target = Some(target);
        }
        self.ui.set_ctx_menu_entries(ModelRc::new(VecModel::from(entries)));
        self.ui.set_ctx_menu_x(if x.is_finite() { x.max(0.0) } else { 0.0 });
        self.ui.set_ctx_menu_y(if y.is_finite() { y.max(0.0) } else { 0.0 });
        true
    }

    /// Ferme et vide le menu (verrouillage, fermeture).
    pub fn menu_close(&self) {
        self.ui.invoke_close_ctx_menu();
        self.ui.set_ctx_menu_entries(ModelRc::default());
        self.st.borrow_mut().menu = MenuState::default();
    }

    pub fn menu_step(&self, from: i32, dir: i32) -> i32 {
        next_entry(&self.st.borrow().menu.flags, from, dir)
    }

    // --- Constructeurs (à l'ouverture) ---

    pub fn session_menu(self: &Rc<Self>, row: i32, x: f32, y: f32) {
        let Some(s) = self.session_at(row) else { return };
        let fav = self.ctx.meta.lock().map(|m| m.get(&s.alias).favori).unwrap_or(false);
        let e = vec![
            entry(
                "terminal",
                IconName::Terminal,
                tx::terminal(),
                self.combo_text(Owner::Command(Command::Connect)),
            ),
            entry(
                "files",
                IconName::Files,
                tx::files_sftp(),
                self.combo_text(Owner::Command(Command::OpenSftp)),
            ),
            entry("new-conn", IconName::Connect, tx::new_connection(), String::new()),
            entry("wt", IconName::External, tx::open_in_wt(), String::new()),
            separator(),
            if fav {
                entry("fav", IconName::Star, tx::remove_favorite(), String::new())
            } else {
                entry("fav", IconName::StarFilled, tx::add_favorite(), String::new())
            },
            entry("install-key", IconName::Key, tx::install_key(), String::new()),
            entry("details", IconName::Info, tx::details(), String::new()),
            entry("edit", IconName::Edit, tx::edit(), String::new()),
            entry("reset-layout", IconName::Stacked, tx::reset_layout(), String::new()),
            separator(),
            entry("delete", IconName::Delete, common::delete(), String::new()),
        ];
        self.menu_show(MenuTarget::Session(s.alias), e, x, y);
    }

    pub fn tab_menu(self: &Rc<Self>, group: usize, index: usize, x: f32, y: f32) {
        let Some(id) = self.tab_id_at(group, index) else { return };
        let e = vec![
            entry(
                "new-term",
                IconName::Terminal,
                tx::new_terminal_here(),
                self.keys(&[Command::NewTerminal]),
            ),
            entry("files", IconName::Files, tx::files_here(), String::new()),
            entry("new-conn", IconName::Connect, tx::new_connection(), String::new()),
            entry("move", IconName::MoveGroup, tx::move_group(), String::new()),
            separator(),
            entry("close", IconName::Close, tx::close_tab(), self.keys(&[Command::CloseTab])),
        ];
        self.menu_show(MenuTarget::Tab(id), e, x, y);
    }

    /// 7.1.4 : bouton « + » d'une barre d'onglets : nouvel onglet DANS CE
    /// GROUPE, sur la session de son onglet actif (groupe vide : celle de
    /// l'onglet actif de l'autre groupe), ou sur une autre session (palette
    /// réduite aux sessions). Mêmes fonctions que le double-clic et la palette.
    pub fn tab_add_menu(self: &Rc<Self>, group: usize, x: f32, y: f32) {
        let group = group.min(1);
        let alias = {
            let st = self.st.borrow();
            let of = |g: usize| {
                let id = st.groups.get(g).and_then(|g| g.active)?;
                st.tabs.iter().find(|t| t.id == id).map(|t| t.alias.clone())
            };
            of(group).or_else(|| of(1 - group))
        };
        let mut e = Vec::new();
        if let Some(a) = &alias {
            e.push(entry("terminal", IconName::Terminal, &tx::add_terminal(a), String::new()));
            e.push(entry("files", IconName::Files, &tx::add_files(a), String::new()));
            e.push(separator());
        }
        e.push(entry("other", IconName::Connect, tx::other_session(), String::new()));
        self.menu_show(MenuTarget::NewTab { group, alias }, e, x, y);
    }

    /// 7.1.4 : bouton « liste » d'une barre : tous les onglets du groupe, dans
    /// l'ordre (icône Terminal / Fichiers, titre, « actif ») ; une ligne rend
    /// l'onglet actif (affiché à la place de son voisin si besoin). Plus
    /// d'onglets que la fenêtre ne peut en montrer : ceux autour de l'actif,
    /// puis « Tous les onglets… » (palette, qui les liste tous).
    pub fn tab_list_menu(self: &Rc<Self>, group: usize, x: f32, y: f32) {
        let rows: Vec<(u64, MenuEntry)> = {
            let st = self.st.borrow();
            let Some(g) = st.groups.get(group.min(1)) else { return };
            g.order
                .iter()
                .filter_map(|id| st.tabs.iter().find(|t| t.id == *id))
                .map(|t| {
                    let icon = if t.is_term() { IconName::Terminal } else { IconName::Files };
                    let mark = if g.active == Some(t.id) { tx::tab_active() } else { "" };
                    (t.id, entry("", icon, &t.title, mark.to_owned()))
                })
                .collect()
        };
        let active = rows.iter().position(|(_, e)| !e.shortcut.is_empty()).unwrap_or(0);
        let (start, end) = list_window(rows.len(), active, self.menu_rows_fit());
        let truncated = end.saturating_sub(start) < rows.len();
        let mut ids = Vec::new();
        let mut e = Vec::new();
        for (id, mut row) in rows.into_iter().skip(start).take(end.saturating_sub(start)) {
            row.id = ids.len().to_string().into();
            ids.push(id);
            e.push(row);
        }
        if e.is_empty() {
            return;
        }
        if truncated {
            e.push(separator());
            e.push(entry("all", IconName::Palette, tx::all_tabs(), String::new()));
        }
        self.menu_show(MenuTarget::TabList { ids }, e, x, y);
    }

    /// 7.1.4 : lignes de menu (28 px) que la fenêtre peut montrer (0 à 10 000).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
    fn menu_rows_fit(&self) -> usize {
        let w = self.ui.window();
        let scale = w.scale_factor();
        let h = w.size().height as f32 / if scale > 0.0 { scale } else { 1.0 };
        if !h.is_finite() || h <= 12.0 {
            return 0;
        }
        // Fini, positif et borné : conversion exacte.
        ((h - 12.0) / 28.0).floor().min(10_000.0) as usize
    }

    pub fn action_menu(self: &Rc<Self>, id: i32, x: f32, y: f32) {
        let Ok(id) = u64::try_from(id) else { return };
        if self.st.borrow().act.actions.get(id).is_none() {
            return;
        }
        let e = vec![
            entry("run", IconName::Actions, tx::run(), self.combo_text(Owner::Action(id))),
            entry("edit", IconName::Edit, tx::edit(), String::new()),
            entry("duplicate", IconName::Copy, tx::duplicate(), String::new()),
            separator(),
            entry("delete", IconName::Delete, common::delete(), String::new()),
        ];
        self.menu_show(MenuTarget::Action(id), e, x, y);
    }

    /// Clic droit sur une ligne de la vue Fichiers : la ligne devient la
    /// sélection si elle n'en faisait pas partie, puis menu.
    pub fn files_menu(self: &Rc<Self>, group: usize, side: i32, row: i32, selected: bool, x: f32, y: f32) {
        // Le panneau cliqué devient TOUJOURS le panneau actif (les opérations
        // portent sur le panneau actif) ; la ligne devient la sélection si elle
        // n'en faisait pas partie.
        if !selected && row >= 0 {
            self.files_row(group, side, row, false, false, false);
        } else {
            self.files_activate_side(group, side, row);
        }
        let e = vec![
            entry("copy", IconName::Copy, tx::copy_other_pane(), self.keys(&[Command::FilesCopy])),
            entry("move", IconName::MoveGroup, tx::move_other_pane(), self.keys(&[Command::FilesMove])),
            entry("rename", IconName::Rename, tx::rename(), self.keys(&[Command::FilesRename])),
            entry("mkdir", IconName::NewFolder, tx::new_folder(), self.keys(&[Command::FilesMkdir])),
            entry("props", IconName::Info, tx::properties(), self.keys(&[Command::FilesProps])),
            entry("refresh", IconName::Refresh, tx::refresh(), self.keys(&[Command::FilesRefresh])),
            separator(),
            entry(
                "delete",
                IconName::Delete,
                common::delete(),
                self.keys(&[Command::FilesDelete, Command::FilesDelete2]),
            ),
        ];
        let Some(tab) = self.files_tab_of(group) else { return };
        self.menu_show(MenuTarget::Files { group, tab, side }, e, x, y);
    }

    /// 7.1.1 : bouton « Affichage » de la vue Fichiers (vue étroite) : les deux
    /// cases de la barre d'outils, état coché lu À L'OUVERTURE (coche = icône).
    pub fn files_view_menu(self: &Rc<Self>, group: usize, x: f32, y: f32) {
        let Some(tab) = self.files_tab_of(group) else { return };
        let Some((hide, hidden)) = self.with_files(tab, |f| (f.hide_local, f.show_hidden)) else { return };
        let mark = |on: bool| if on { IconName::Check } else { IconName::None };
        let e = vec![
            entry("hide-local", mark(hide), tx::files_hide_local(), String::new()),
            entry("show-hidden", mark(hidden), tx::files_show_hidden(), self.keys(&[Command::FilesHidden])),
        ];
        self.menu_show(MenuTarget::FilesView { group, tab }, e, x, y);
    }

    /// Clic droit dans un terminal : menu Copier/Coller, sauf si le programme
    /// distant a demandé la souris (Maj+clic droit force le menu). Renvoie vrai
    /// si le menu est ouvert (le clic n'est alors PAS envoyé au distant).
    pub fn term_menu(self: &Rc<Self>, group: usize, shift: bool, x: f32, y: f32) -> bool {
        let Some(id) = self.active_tab(group) else { return false };
        let Some(mode) = self.with_term(id, |t| t.shared.lock().mode()) else { return false };
        if crate::term::input::mouse_reporting(mode) && !shift {
            return false;
        }
        let has_sel = self.with_term(id, |t| t.shared.lock().selection_text().is_some()).unwrap_or(false);
        let copy_keys = self.keys(&[Command::TermCopy, Command::TermCopyOnly]);
        let mut copy = entry("copy", IconName::Copy, tx::copy(), copy_keys);
        copy.enabled = has_sel;
        // « Ctrl+V envoyé au distant » : le premier raccourci qui colle vraiment.
        let ctrl_v_remote = self.st.borrow().settings.ctrl_v_remote;
        let pastes = [Command::TermPaste, Command::TermPaste2, Command::TermPaste3];
        let paste_keys = self.keys(pastes.get(usize::from(ctrl_v_remote)..).unwrap_or_default());
        let e = vec![copy, entry("paste", IconName::Paste, tx::paste(), paste_keys)];
        self.menu_show(MenuTarget::Term { group, tab: id }, e, x, y);
        true
    }

    /// V6 : barre de menus dessinée par Sentier (la barre native de Windows,
    /// sans canal alpha, devenait transparente avec le fond du terminal) :
    /// 0 Fichier, 1 Affichage, 2 Outils ; mêmes commandes que l'ancien menu.
    pub fn main_menu(self: &Rc<Self>, which: i32, x: f32, y: f32) {
        if let Some(e) = self.main_entries(which) {
            if self.menu_set(MenuTarget::Main, e, x, y) {
                self.ui.invoke_open_main_menu();
            }
        }
    }

    /// 7.1.1 : barre de menus OUVERTE, un autre titre survolé : ses lignes
    /// remplacent celles du menu ouvert (même popup, aucune réouverture).
    /// Seulement si la barre est la cible du menu ; sinon (ou verrouillé, modal,
    /// indice inconnu) : menu fermé et vidé.
    pub fn main_menu_switch(self: &Rc<Self>, which: i32, x: f32, y: f32) {
        let open = self.st.borrow().menu.target == Some(MenuTarget::Main);
        let switched =
            open && self.main_entries(which).is_some_and(|e| self.menu_set(MenuTarget::Main, e, x, y));
        if !switched {
            self.menu_close();
        }
    }

    fn main_entries(&self, which: i32) -> Option<Vec<MenuEntry>> {
        let cmd = |c: Command| self.keys(&[c]);
        let e = match which {
            0 => vec![
                entry("session-new", IconName::Plus, tx::main_new_session(), cmd(Command::NewSession)),
                entry("lock", IconName::Lock, tx::main_lock(), cmd(Command::LockNow)),
                separator(),
                entry("export-csv", IconName::External, tx::main_export_csv(), String::new()),
                entry("export-json", IconName::External, tx::main_export_json(), String::new()),
                separator(),
                entry("backup-export", IconName::Backup, tx::main_backup_export(), String::new()),
                entry("backup-import", IconName::Backup, tx::main_backup_import(), String::new()),
                separator(),
                entry("quit", IconName::Close, tx::main_quit(), String::new()),
            ],
            1 => vec![
                entry(
                    "refresh-statuses",
                    IconName::Refresh,
                    tx::main_refresh_statuses(),
                    cmd(Command::RefreshStatuses),
                ),
                entry("palette", IconName::Palette, tx::main_palette(), cmd(Command::Palette)),
                separator(),
                entry(
                    "fullscreen",
                    IconName::Fullscreen,
                    if self.ui.window().is_fullscreen() {
                        tx::main_fullscreen_leave()
                    } else {
                        tx::main_fullscreen()
                    },
                    cmd(Command::ToggleFullscreen),
                ),
                entry(
                    "clean-view",
                    IconName::CleanView,
                    tx::main_clean_view(),
                    cmd(Command::ToggleCleanView),
                ),
                // V7 F : sessions (consoles et vues Fichiers, ordre des onglets).
                separator(),
                entry(
                    "session-next",
                    IconName::ChevronRight,
                    tx::main_next_session(),
                    cmd(Command::NextSession),
                ),
                entry(
                    "session-prev",
                    IconName::ChevronLeft,
                    tx::main_prev_session(),
                    cmd(Command::PrevSession),
                ),
                entry(
                    "console-files",
                    IconName::Files,
                    tx::main_toggle_console_files(),
                    cmd(Command::ToggleConsoleFiles),
                ),
            ],
            2 => vec![
                entry("prefs", IconName::Settings, tx::main_prefs(), String::new()),
                entry("actions", IconName::Actions, tx::main_actions(), String::new()),
                entry("keygen", IconName::Key, tx::main_keygen(), String::new()),
                entry("known-hosts", IconName::Shield, tx::main_known_hosts(), String::new()),
                entry("tunnels", IconName::Tunnel, tx::main_tunnels(), String::new()),
                entry("shortcuts", IconName::Edit, tx::main_shortcuts(), String::new()),
                entry("actions-cancel", IconName::Cancel, tx::main_cancel_actions(), String::new()),
                separator(),
                entry("journal", IconName::Journal, tx::main_journal(), String::new()),
                separator(),
                entry("about", IconName::Info, tx::main_about(), String::new()),
            ],
            _ => return None,
        };
        Some(e)
    }

    /// Barre d'état, segment « actions en cours ».
    pub fn running_actions_menu(self: &Rc<Self>, x: f32, y: f32) {
        let e = vec![entry("cancel", IconName::Cancel, tx::cancel_running(), String::new())];
        self.menu_show(MenuTarget::RunningActions, e, x, y);
    }

    // --- Exécution (fonctions existantes) ---

    fn row_of_alias(&self, alias: &str) -> Option<i32> {
        let n = i32::try_from(self.st.borrow().rows.len()).ok()?;
        (0..n).find(|i| self.session_at(*i).is_some_and(|s| s.alias == alias))
    }

    fn tab_pos(&self, id: u64) -> Option<(usize, usize)> {
        let st = self.st.borrow();
        st.groups
            .iter()
            .enumerate()
            .find_map(|(g, gr)| gr.order.iter().position(|x| *x == id).map(|i| (g, i)))
    }

    pub fn menu_activated(self: &Rc<Self>, id: &str) {
        let target = self.st.borrow_mut().menu.target.take();
        self.ui.set_ctx_menu_entries(ModelRc::default());
        self.st.borrow_mut().menu.flags.clear();
        // V4 J (revue) : rien sous un dialogue apparu entre-temps, rien verrouillé.
        if !self.ui.get_unlocked() || self.st.borrow().locked_now || self.modal_open() {
            return;
        }
        let Some(target) = target else { return };
        let Some(cmd) = UserCommand::from_menu(target.kind(), id) else { return };
        self.menu_run(target, cmd);
    }

    /// Exécute `cmd` sur la cible du menu, relue maintenant : disparue ou
    /// changée entre-temps, rien n'est fait.
    fn menu_run(self: &Rc<Self>, target: MenuTarget, cmd: UserCommand) {
        let g = self.st.borrow().active_group;
        match (target, cmd) {
            (MenuTarget::Session(alias), UserCommand::Session(c)) => {
                let Some(row) = self.row_of_alias(&alias) else {
                    self.status(tx::session_not_found(), true);
                    return;
                };
                match c {
                    SessionCmd::Terminal => self.open_session(&alias, NewTab::Terminal, false, g),
                    SessionCmd::Files => self.open_session(&alias, NewTab::Files, false, g),
                    SessionCmd::NewConnection => self.open_session(&alias, NewTab::Terminal, true, g),
                    SessionCmd::WindowsTerminal => self.session_wt(row),
                    SessionCmd::ToggleFavorite => self.session_toggle_favorite(row),
                    SessionCmd::InstallKey => self.session_install_key(row),
                    SessionCmd::Details => self.session_details(row),
                    SessionCmd::Edit => self.session_edit(row),
                    SessionCmd::ResetLayout => self.layout_reset(&alias),
                    SessionCmd::Delete => self.session_delete(row),
                }
            }
            (MenuTarget::Tab(tab), UserCommand::Tab(c)) => {
                let Some((gr, i)) = self.tab_pos(tab) else { return };
                match c {
                    TabCmd::NewTerminal => self.tab_new_view(gr, i, NewTab::Terminal, false),
                    TabCmd::Files => self.tab_new_view(gr, i, NewTab::Files, false),
                    TabCmd::NewConnection => self.tab_new_view(gr, i, NewTab::Terminal, true),
                    TabCmd::Move => self.tab_move(gr, i),
                    TabCmd::Close => self.tab_close(gr, i),
                }
            }
            (MenuTarget::NewTab { group, alias }, UserCommand::NewTab(c)) => {
                let kind = match c {
                    NewTabCmd::Terminal => NewTab::Terminal,
                    NewTabCmd::Files => NewTab::Files,
                    NewTabCmd::OtherSession => {
                        // La palette ouvre dans le groupe actif : celui du « + ».
                        self.group_activated(group);
                        self.palette_open_sessions();
                        return;
                    }
                };
                let Some(alias) = alias else { return };
                // Session supprimée entre-temps : rien n'est ouvert (liste
                // complète, pas seulement les lignes filtrées affichées).
                if !self.st.borrow().sessions.iter().any(|s| s.alias == alias) {
                    self.status(tx::session_not_found(), true);
                    return;
                }
                self.open_session(&alias, kind, false, group);
            }
            // Onglet fermé entre-temps : rien ; déplacé : choisi dans son groupe.
            (MenuTarget::TabList { ids }, UserCommand::SelectTab(n)) => {
                if let Some((gr, i)) = ids.get(n).and_then(|t| self.tab_pos(*t)) {
                    self.tab_select(gr, i);
                }
            }
            (MenuTarget::Action(aid), UserCommand::Action(c)) => {
                let Ok(i) = i32::try_from(aid) else { return };
                match c {
                    ActionCmd::Run => self.action_run(i),
                    ActionCmd::Edit => self.actions_open(Some(aid)),
                    ActionCmd::Duplicate => self.action_duplicate(i),
                    ActionCmd::Delete => self.action_remove(i),
                }
            }
            // L'onglet visé doit toujours être la vue Fichiers de ce groupe.
            (MenuTarget::Files { group, tab, side }, UserCommand::Files(c)) => {
                if self.files_tab_of(group) == Some(tab) {
                    self.files_action(group, c.action(), side, "");
                }
            }
            (MenuTarget::FilesView { group, tab }, UserCommand::FilesView(c)) => {
                // Mêmes actions que les cases de la barre d'outils (bascule de
                // l'état COURANT, relu à l'activation).
                if self.files_tab_of(group) != Some(tab) {
                    return;
                }
                let Some((hide, hidden)) = self.with_files(tab, |f| (f.hide_local, f.show_hidden)) else {
                    return;
                };
                let flag = |on: bool| if on { "0" } else { "1" };
                match c {
                    FilesViewCmd::ToggleLocal => self.files_action(group, "hide-local", 1, flag(hide)),
                    FilesViewCmd::ToggleHidden => self.files_action(group, "show-hidden", 0, flag(hidden)),
                }
            }
            // L'onglet visé doit toujours être l'onglet actif de ce groupe.
            (MenuTarget::Term { group, tab }, c) => {
                if self.active_tab(group) == Some(tab) {
                    self.group_activated(group);
                    self.run_command(c);
                }
            }
            // Commandes sans cible (barre de menus, « Tous les onglets », actions en cours).
            (_, c) => self.run_command(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{list_window, next_entry};

    /// 7.1.4 : liste des onglets trop longue pour la fenêtre : l'actif est
    /// toujours dans la plage, jamais plus de `fit - 2` lignes (3 au moins),
    /// bornes valides même pour des valeurs hostiles.
    #[test]
    fn v714_tab_list_window() {
        assert_eq!(list_window(5, 2, 20), (0, 5));
        assert_eq!(list_window(0, 0, 0), (0, 0));
        assert_eq!(list_window(3, 9, 0), (0, 3));
        assert_eq!(list_window(30, 0, 12), (0, 10));
        assert_eq!(list_window(30, 29, 12), (20, 30));
        assert_eq!(list_window(30, 15, 12), (10, 20));
        assert_eq!(list_window(30, 99, 12), (20, 30), "actif hors bornes");
        assert_eq!(list_window(30, 5, 0), (4, 7), "fenêtre minuscule : 3 lignes");
        for n in 0..40 {
            for fit in 0..45 {
                for active in 0..n {
                    let (a, b) = list_window(n, active, fit);
                    assert!(a <= b && b <= n, "{n} {fit} {active}");
                    assert!((a..b).contains(&active), "actif montré : {n} {fit} {active}");
                    if b - a < n {
                        assert!(b - a <= fit.saturating_sub(2).max(3), "{n} {fit} {active}");
                    }
                }
            }
        }
        assert_eq!(list_window(usize::MAX, usize::MAX, usize::MAX), (0, usize::MAX));
    }

    #[test]
    fn navigation_skips_separators_and_disabled() {
        let f = [(true, false), (true, true), (false, false), (true, false)];
        assert_eq!(next_entry(&f, -1, 1), 0);
        assert_eq!(next_entry(&f, 0, 1), 3);
        assert_eq!(next_entry(&f, 3, 1), 0);
        assert_eq!(next_entry(&f, -1, -1), 3);
        assert_eq!(next_entry(&f, 0, -1), 3);
        assert_eq!(next_entry(&f, 3, -1), 0);
        // Hors bornes, direction hostile.
        assert_eq!(next_entry(&f, 99, 1), 0);
        assert_eq!(next_entry(&f, i32::MIN, i32::MIN), 3);
        assert_eq!(next_entry(&f, 1, i32::MAX), 3);
        // Rien d'activable / vide.
        assert_eq!(next_entry(&[(false, false), (true, true)], -1, 1), -1);
        assert_eq!(next_entry(&[], 0, 1), -1);
    }
}
