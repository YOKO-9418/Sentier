//! V4 G — palette de commandes (Ctrl+Maj+P) : sessions, actions, onglets ouverts
//! et commandes de l'application, classés par `core::palette::rank`.
//!
//! - Ouverte seulement déverrouillée et sans fenêtre modale ; instanciée par un
//!   `if` Slint (détruite à la fermeture) ; fermée et VIDÉE au verrouillage.
//! - Aucun historique : ni la requête ni la sélection ne sont enregistrées ou
//!   journalisées ; les éléments sont reconstruits à chaque ouverture (raccourcis
//!   lus à ce moment-là) et détruits à la fermeture.
//! - L'exécution appelle EXACTEMENT les fonctions des boutons et menus existants
//!   (confirmation d'une action, vérification Windows Hello d'une passphrase
//!   stockée à la connexion, confirmation de fermeture avec transferts…).

use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};
use sshclient_core::limits::{MAX_PALETTE_ITEMS, MAX_PALETTE_RESULTS};
use sshclient_core::shortcuts::{Command, Owner};

use super::panel::Panel;
use super::tabs::NewTab;
use super::App;
use crate::i18n::actions::combo_label;
use crate::i18n::menu::{kbd_close_tab, kbd_new_terminal, kbd_side_by_side};
use crate::i18n::palette as tx;
use crate::term::input::Shortcut;
use crate::ui::{IconName, PaletteRow};

/// Commande de l'application exécutable depuis la palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCmd {
    NewSession,
    Lock,
    Prefs,
    Panel(Panel),
    SideBySide,
    NewTerminal,
    CloseTab,
    RefreshStatuses,
    Keygen,
    BackupExport,
    BackupImport,
    Shortcuts,
    CancelActions,
    /// V7 : plein écran (bascule).
    Fullscreen,
    /// V7 : mode épuré (bascule).
    CleanView,
    /// V7 F : sessions.
    NextSession,
    PrevSession,
    ToggleConsoleFiles,
}

/// Ce que fait un élément de la palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PCmd {
    Connect(String),
    Files(String),
    Wt(String),
    Action(u64),
    Tab(u64),
    App(AppCmd),
}

pub struct PItem {
    pub label: String,
    pub icon: IconName,
    pub shortcut: String,
    pub cmd: PCmd,
}

/// État de la palette ouverte (vide quand elle est fermée).
#[derive(Default)]
pub struct PaletteState {
    pub items: Vec<PItem>,
    /// Indices (dans `items`) des lignes affichées, dans l'ordre.
    pub shown: Vec<usize>,
}

impl App {
    /// Éléments de la palette, dans l'ordre de la requête vide : favoris, commandes,
    /// actions, onglets ouverts, puis sessions (V4 J : commandes et actions toujours
    /// dans les `MAX_PALETTE_ITEMS` examinés, même avec des milliers de sessions).
    fn palette_items(&self) -> Vec<PItem> {
        let st = self.st.borrow();
        let combo = |o: Owner| st.act.combo_of(o).map(|c| combo_label(&c)).unwrap_or_default();
        let app = |label: &str, icon: IconName, shortcut: String, c: AppCmd| PItem {
            label: label.to_owned(),
            icon,
            shortcut,
            cmd: PCmd::App(c),
        };
        let meta = self.ctx.meta.lock().ok();
        let fav = |alias: &str| meta.as_ref().is_some_and(|m| m.get(alias).favori);
        let mut out = Vec::new();
        // Favoris d'abord.
        for s in st.sessions.iter().filter(|s| fav(&s.alias)) {
            out.push(PItem {
                label: tx::connect(&s.alias),
                icon: IconName::StarFilled,
                shortcut: String::new(),
                cmd: PCmd::Connect(s.alias.clone()),
            });
        }
        // Commandes courantes.
        out.push(app(
            tx::new_session(),
            IconName::Plus,
            combo(Owner::Command(Command::NewSession)),
            AppCmd::NewSession,
        ));
        out.push(app(tx::lock(), IconName::Lock, combo(Owner::Command(Command::LockNow)), AppCmd::Lock));
        out.push(app(
            tx::side_by_side(),
            IconName::SideBySide,
            kbd_side_by_side().into(),
            AppCmd::SideBySide,
        ));
        out.push(app(tx::new_terminal(), IconName::Terminal, kbd_new_terminal().into(), AppCmd::NewTerminal));
        out.push(app(tx::close_tab(), IconName::Close, kbd_close_tab().into(), AppCmd::CloseTab));
        out.push(app(tx::settings(), IconName::Settings, String::new(), AppCmd::Prefs));
        out.push(app(tx::journal(), IconName::Journal, String::new(), AppCmd::Panel(Panel::Journal)));
        out.push(app(tx::tunnels(), IconName::Tunnel, String::new(), AppCmd::Panel(Panel::Tunnels)));
        out.push(app(tx::actions(), IconName::Actions, String::new(), AppCmd::Panel(Panel::Actions)));
        out.push(app(tx::known_hosts(), IconName::Shield, String::new(), AppCmd::Panel(Panel::KnownHosts)));
        out.push(app(
            tx::fullscreen(),
            IconName::Fullscreen,
            combo(Owner::Command(Command::ToggleFullscreen)),
            AppCmd::Fullscreen,
        ));
        out.push(app(
            tx::clean_view(),
            IconName::CleanView,
            combo(Owner::Command(Command::ToggleCleanView)),
            AppCmd::CleanView,
        ));
        for a in &st.act.actions.list {
            out.push(PItem {
                label: tx::run(&a.nom),
                icon: IconName::Actions,
                shortcut: combo(Owner::Action(a.id)),
                cmd: PCmd::Action(a.id),
            });
        }
        // Autres commandes.
        out.push(app(
            tx::refresh_statuses(),
            IconName::Refresh,
            combo(Owner::Command(Command::RefreshStatuses)),
            AppCmd::RefreshStatuses,
        ));
        out.push(app(tx::keygen(), IconName::Key, String::new(), AppCmd::Keygen));
        out.push(app(tx::backup_export(), IconName::Backup, String::new(), AppCmd::BackupExport));
        out.push(app(tx::backup_import(), IconName::Backup, String::new(), AppCmd::BackupImport));
        out.push(app(tx::shortcuts(), IconName::Actions, String::new(), AppCmd::Shortcuts));
        out.push(app(tx::cancel_actions(), IconName::Cancel, String::new(), AppCmd::CancelActions));
        // V7 F : navigation entre sessions.
        out.push(app(
            tx::next_session(),
            IconName::ChevronRight,
            combo(Owner::Command(Command::NextSession)),
            AppCmd::NextSession,
        ));
        out.push(app(
            tx::prev_session(),
            IconName::ChevronLeft,
            combo(Owner::Command(Command::PrevSession)),
            AppCmd::PrevSession,
        ));
        out.push(app(
            tx::toggle_console_files(),
            IconName::Files,
            combo(Owner::Command(Command::ToggleConsoleFiles)),
            AppCmd::ToggleConsoleFiles,
        ));
        // Onglets ouverts, dans l'ordre des sessions (V7 F : rang N → son
        // raccourci « aller à la session N »).
        let orders: Vec<&[u64]> = st.groups.iter().map(|g| g.order.as_slice()).collect();
        for (rank, (_, _, id)) in
            super::taborder::session_order(&orders, self.ui.get_layout() != 0).into_iter().enumerate()
        {
            if let Some(t) = st.tabs.iter().find(|t| t.id == id) {
                out.push(PItem {
                    label: tx::go_to(&t.title),
                    icon: if t.is_term() { IconName::Terminal } else { IconName::Files },
                    shortcut: Command::go_session(rank + 1)
                        .map(|c| combo(Owner::Command(c)))
                        .unwrap_or_default(),
                    cmd: PCmd::Tab(t.id),
                });
            }
        }
        // Sessions (non favorites), puis leurs autres vues.
        for s in st.sessions.iter().filter(|s| !fav(&s.alias)).take(MAX_PALETTE_ITEMS) {
            out.push(PItem {
                label: tx::connect(&s.alias),
                icon: IconName::Connect,
                shortcut: String::new(),
                cmd: PCmd::Connect(s.alias.clone()),
            });
        }
        for s in st.sessions.iter().take(MAX_PALETTE_ITEMS) {
            out.push(PItem {
                label: tx::files(&s.alias),
                icon: IconName::Files,
                shortcut: String::new(),
                cmd: PCmd::Files(s.alias.clone()),
            });
        }
        for s in st.sessions.iter().take(MAX_PALETTE_ITEMS) {
            out.push(PItem {
                label: tx::open_in_wt(&s.alias),
                icon: IconName::External,
                shortcut: String::new(),
                cmd: PCmd::Wt(s.alias.clone()),
            });
        }
        // V4 J (revue) : jamais plus que ce que le classement examine.
        out.truncate(MAX_PALETTE_ITEMS);
        out
    }

    /// 7.1.4 : bouton « + » > « Autre session… » : sessions seulement
    /// (terminal, fichiers), dans l'ordre de la liste, bornées.
    fn palette_session_items(&self) -> Vec<PItem> {
        let st = self.st.borrow();
        let mut out = Vec::new();
        for s in st.sessions.iter().take(MAX_PALETTE_ITEMS / 2) {
            out.push(PItem {
                label: tx::connect(&s.alias),
                icon: IconName::Terminal,
                shortcut: String::new(),
                cmd: PCmd::Connect(s.alias.clone()),
            });
            out.push(PItem {
                label: tx::files(&s.alias),
                icon: IconName::Files,
                shortcut: String::new(),
                cmd: PCmd::Files(s.alias.clone()),
            });
        }
        out
    }

    /// Ctrl+Maj+P, menu Affichage : ouvre la palette (jamais verrouillée ni
    /// par-dessus une fenêtre modale).
    pub fn palette_open(self: &Rc<Self>) {
        self.palette_open_with(false);
    }

    /// 7.1.4 : palette réduite aux sessions (bouton « + » > « Autre session… »).
    pub fn palette_open_sessions(self: &Rc<Self>) {
        self.palette_open_with(true);
    }

    fn palette_open_with(self: &Rc<Self>, sessions_only: bool) {
        if !self.ui.get_unlocked() || self.st.borrow().locked_now || self.modal_open() {
            return;
        }
        self.tidy_before_open(super::closing::Tidy::Palette);
        let items = if sessions_only { self.palette_session_items() } else { self.palette_items() };
        self.st.borrow_mut().pal = PaletteState { items, shown: Vec::new() };
        self.ui.set_palette_query(SharedString::default());
        self.palette_query("");
        self.ui.set_palette_visible(true);
    }

    /// Requête modifiée : reclassement (borné, aucun minuteur).
    pub fn palette_query(self: &Rc<Self>, query: &str) {
        let rows: Vec<PaletteRow> = {
            let mut st = self.st.borrow_mut();
            let labels: Vec<&str> = st.pal.items.iter().map(|i| i.label.as_str()).collect();
            let shown = sshclient_core::palette::rank(query, &labels, MAX_PALETTE_RESULTS);
            let rows = shown
                .iter()
                .filter_map(|i| st.pal.items.get(*i))
                .map(|it| PaletteRow {
                    icon: it.icon,
                    label: it.label.as_str().into(),
                    shortcut: it.shortcut.as_str().into(),
                })
                .collect();
            st.pal.shown = shown;
            rows
        };
        self.ui.set_palette_rows(ModelRc::new(VecModel::from(rows)));
        self.ui.set_palette_selected(0);
    }

    /// Ferme la palette et détruit son contenu (requête, lignes, éléments).
    pub fn palette_close(&self) {
        self.ui.set_palette_visible(false);
        self.st.borrow_mut().pal = PaletteState::default();
        // 7.1.1 : requête et lignes vidées après la fermeture animée (`closing`).
        self.tidy_later(super::closing::Tidy::Palette);
    }

    /// Requête et lignes affichées vidées (palette fermée).
    pub(crate) fn palette_clear(&self) {
        self.ui.set_palette_query(SharedString::default());
        self.ui.set_palette_rows(ModelRc::default());
        self.ui.set_palette_selected(0);
    }

    /// Entrée ou clic sur la ligne `row` : la palette se ferme, puis la commande
    /// s'exécute par la fonction existante. Rien verrouillé.
    pub fn palette_run(self: &Rc<Self>, row: i32) {
        let cmd = {
            let st = self.st.borrow();
            usize::try_from(row)
                .ok()
                .and_then(|r| st.pal.shown.get(r))
                .and_then(|i| st.pal.items.get(*i))
                .map(|it| it.cmd.clone())
        };
        self.palette_close();
        let Some(cmd) = cmd else { return };
        if !self.ui.get_unlocked() || self.st.borrow().locked_now || self.modal_open() {
            return;
        }
        self.palette_exec(cmd);
    }

    fn palette_exec(self: &Rc<Self>, cmd: PCmd) {
        let exists = |alias: &str| self.st.borrow().sessions.iter().any(|s| s.alias == alias);
        let g = self.st.borrow().active_group;
        match cmd {
            // Mêmes appels que le double-clic et le menu de la session.
            PCmd::Connect(a) if exists(&a) => self.open_session(&a, NewTab::Terminal, false, g),
            PCmd::Files(a) if exists(&a) => self.open_session(&a, NewTab::Files, false, g),
            PCmd::Wt(a) if exists(&a) => self.open_in_wt(&a),
            PCmd::Connect(_) | PCmd::Files(_) | PCmd::Wt(_) => self.status(tx::session_not_found(), true),
            // Bouton de la barre d'actions : confirmation si l'action l'exige.
            PCmd::Action(id) => {
                if let Ok(id) = i32::try_from(id) {
                    self.action_run(id);
                }
            }
            PCmd::Tab(id) => {
                let pos = self
                    .st
                    .borrow()
                    .groups
                    .iter()
                    .enumerate()
                    .find_map(|(gi, gr)| gr.order.iter().position(|x| *x == id).map(|i| (gi, i)));
                if let Some((gi, i)) = pos {
                    self.tab_select(gi, i);
                }
            }
            PCmd::App(c) => match c {
                AppCmd::NewSession => self.session_new(),
                AppCmd::Lock => self.lock_now(),
                AppCmd::Prefs => self.prefs_open(),
                AppCmd::Panel(p) => self.panel_open(p),
                AppCmd::SideBySide => self.shortcut(Shortcut::SideBySide),
                AppCmd::NewTerminal => self.shortcut(Shortcut::NewTerminal),
                AppCmd::CloseTab => self.shortcut(Shortcut::CloseTab),
                AppCmd::RefreshStatuses => self.refresh_statuses(),
                AppCmd::Keygen => self.keygen_open(),
                AppCmd::BackupExport => self.backup_export_open(),
                AppCmd::BackupImport => self.backup_import_open(),
                AppCmd::Shortcuts => self.shortcuts_open(),
                AppCmd::CancelActions => self.actions_cancel_all(),
                AppCmd::Fullscreen => self.fullscreen_toggle(),
                AppCmd::CleanView => self.clean_view_toggle(),
                AppCmd::NextSession => self.session_step(true),
                AppCmd::PrevSession => self.session_step(false),
                AppCmd::ToggleConsoleFiles => self.session_toggle_view(),
            },
        }
    }
}
