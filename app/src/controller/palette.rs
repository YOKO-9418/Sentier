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
        let combo = |o: Owner| st.act.combo_of(o).map(|c| c.to_string()).unwrap_or_default();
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
                label: format!("Connecter : {}", s.alias),
                icon: IconName::StarFilled,
                shortcut: String::new(),
                cmd: PCmd::Connect(s.alias.clone()),
            });
        }
        // Commandes courantes.
        out.push(app(
            "Nouvelle session",
            IconName::Plus,
            combo(Owner::Command(Command::NewSession)),
            AppCmd::NewSession,
        ));
        out.push(app("Verrouiller", IconName::Lock, combo(Owner::Command(Command::LockNow)), AppCmd::Lock));
        out.push(app("Côte à côte", IconName::SideBySide, "Ctrl+Maj+D".into(), AppCmd::SideBySide));
        out.push(app(
            "Nouveau terminal (connexion active)",
            IconName::Terminal,
            "Ctrl+Maj+T".into(),
            AppCmd::NewTerminal,
        ));
        out.push(app("Fermer l'onglet", IconName::Close, "Ctrl+Maj+W".into(), AppCmd::CloseTab));
        out.push(app("Réglages", IconName::Settings, String::new(), AppCmd::Prefs));
        out.push(app("Journal", IconName::Journal, String::new(), AppCmd::Panel(Panel::Journal)));
        out.push(app("Tunnels", IconName::Tunnel, String::new(), AppCmd::Panel(Panel::Tunnels)));
        out.push(app("Actions", IconName::Actions, String::new(), AppCmd::Panel(Panel::Actions)));
        out.push(app("Hôtes connus", IconName::Shield, String::new(), AppCmd::Panel(Panel::KnownHosts)));
        for a in &st.act.actions.list {
            out.push(PItem {
                label: format!("Exécuter : {}", a.nom),
                icon: IconName::Actions,
                shortcut: combo(Owner::Action(a.id)),
                cmd: PCmd::Action(a.id),
            });
        }
        // Autres commandes.
        out.push(app(
            "Actualiser les statuts",
            IconName::Refresh,
            combo(Owner::Command(Command::RefreshStatuses)),
            AppCmd::RefreshStatuses,
        ));
        out.push(app("Générer une clé SSH", IconName::Key, String::new(), AppCmd::Keygen));
        out.push(app(
            "Sauvegarde chiffrée : exporter",
            IconName::Backup,
            String::new(),
            AppCmd::BackupExport,
        ));
        out.push(app(
            "Sauvegarde chiffrée : importer",
            IconName::Backup,
            String::new(),
            AppCmd::BackupImport,
        ));
        out.push(app("Raccourcis clavier", IconName::Actions, String::new(), AppCmd::Shortcuts));
        out.push(app("Annuler les actions en cours", IconName::Cancel, String::new(), AppCmd::CancelActions));
        // Onglets ouverts.
        for g in &st.groups {
            for id in &g.order {
                if let Some(t) = st.tabs.iter().find(|t| t.id == *id) {
                    out.push(PItem {
                        label: format!("Aller à : {}", t.title),
                        icon: if t.is_term() { IconName::Terminal } else { IconName::Files },
                        shortcut: String::new(),
                        cmd: PCmd::Tab(t.id),
                    });
                }
            }
        }
        // Sessions (non favorites), puis leurs autres vues.
        for s in st.sessions.iter().filter(|s| !fav(&s.alias)).take(MAX_PALETTE_ITEMS) {
            out.push(PItem {
                label: format!("Connecter : {}", s.alias),
                icon: IconName::Connect,
                shortcut: String::new(),
                cmd: PCmd::Connect(s.alias.clone()),
            });
        }
        for s in st.sessions.iter().take(MAX_PALETTE_ITEMS) {
            out.push(PItem {
                label: format!("Fichiers (SFTP) : {}", s.alias),
                icon: IconName::Files,
                shortcut: String::new(),
                cmd: PCmd::Files(s.alias.clone()),
            });
        }
        for s in st.sessions.iter().take(MAX_PALETTE_ITEMS) {
            out.push(PItem {
                label: format!("Ouvrir dans Windows Terminal : {}", s.alias),
                icon: IconName::External,
                shortcut: String::new(),
                cmd: PCmd::Wt(s.alias.clone()),
            });
        }
        // V4 J (revue) : jamais plus que ce que le classement examine.
        out.truncate(MAX_PALETTE_ITEMS);
        out
    }

    /// Ctrl+Maj+P, menu Affichage : ouvre la palette (jamais verrouillée ni
    /// par-dessus une fenêtre modale).
    pub fn palette_open(self: &Rc<Self>) {
        if !self.ui.get_unlocked() || self.st.borrow().locked_now || self.modal_open() {
            return;
        }
        let items = self.palette_items();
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
        self.ui.set_palette_query(SharedString::default());
        self.ui.set_palette_rows(ModelRc::default());
        self.ui.set_palette_selected(0);
        self.st.borrow_mut().pal = PaletteState::default();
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
            PCmd::Connect(_) | PCmd::Files(_) | PCmd::Wt(_) => self.status("Session introuvable.", true),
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
            },
        }
    }
}
