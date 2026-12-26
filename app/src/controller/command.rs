//! 7.1.5 : exécution des commandes utilisateur (`core::usercmd::UserCommand`),
//! en UN seul endroit, par les fonctions des boutons et menus existants.
//!
//! Garde-fous : chaque entrée (raccourci, palette, menu) refuse d'abord ce qui
//! arrive sous une fenêtre modale ou verrouillé ; `run_command` refuse EN PLUS
//! toute commande verrouillé, sauf « Quitter ».

use std::rc::Rc;

use sshclient_core::usercmd::UserCommand;

use super::tabs::NewTab;
use super::App;
use crate::i18n::tabs as tr;

impl App {
    /// Exécute `cmd`. Une commande qui vise la cible d'un menu ne passe que par
    /// `menu_activated`, seul à connaître cette cible.
    pub fn run_command(self: &Rc<Self>, cmd: UserCommand) {
        if cmd == UserCommand::Quit {
            if self.confirm_close() {
                let _ = slint::quit_event_loop();
            }
            return;
        }
        // Toutes les autres commandes exigent l'application déverrouillée.
        if !self.can_run_background() {
            return;
        }
        match cmd {
            UserCommand::Lock => self.lock_now(),
            UserCommand::Prefs => self.prefs_open(),
            UserCommand::About => self.about_open(),
            UserCommand::Shortcuts => self.shortcuts_open(),
            UserCommand::Palette => self.palette_open(),
            UserCommand::Keygen => self.keygen_open(),
            UserCommand::BackupExport => self.backup_export_open(),
            UserCommand::BackupImport => self.backup_import_open(),
            UserCommand::ExportCsv => self.export_list(true),
            UserCommand::ExportJson => self.export_list(false),
            UserCommand::RefreshStatuses => self.refresh_statuses(),
            UserCommand::CancelActions => self.actions_cancel_all(),
            UserCommand::OpenPanel(p) => self.panel_open(p),
            UserCommand::TogglePanel(p) => self.panel_toggle(p),
            UserCommand::Fullscreen => self.fullscreen_toggle(),
            UserCommand::CleanView => self.clean_view_toggle(),
            UserCommand::NewSession => self.session_new(),
            UserCommand::ConnectSelected => self.open_selected(NewTab::Terminal),
            UserCommand::OpenSelectedFiles => self.open_selected(NewTab::Files),
            UserCommand::NextSession => self.session_step(true),
            UserCommand::PrevSession => self.session_step(false),
            UserCommand::GoSession(n) => self.session_go(n),
            UserCommand::ToggleConsoleFiles => self.session_toggle_view(),
            UserCommand::SideBySide => {
                self.side_by_side();
                self.layout_remember();
            }
            UserCommand::NewTerminal => {
                if let Some((g, i)) = self.active_tab_pos() {
                    self.tab_new_view(g, i, NewTab::Terminal, false);
                }
            }
            UserCommand::CloseTab => {
                if let Some((g, i)) = self.active_tab_pos() {
                    self.tab_close(g, i);
                }
            }
            UserCommand::Copy => self.copy_terminal_selection(),
            UserCommand::Paste => {
                let g = self.st.borrow().active_group;
                if let Some(id) = self.active_tab(g) {
                    self.paste(id);
                }
            }
            // Cible d'un menu : `menu_activated` ; raccourci d'une vue : son clavier.
            UserCommand::Quit
            | UserCommand::Session(_)
            | UserCommand::Tab(_)
            | UserCommand::NewTab(_)
            | UserCommand::SelectTab(_)
            | UserCommand::Action(_)
            | UserCommand::Files(_)
            | UserCommand::FilesView(_)
            | UserCommand::InView(_) => {}
        }
    }

    /// Ouvre la session sélectionnée dans la liste, dans le groupe actif.
    fn open_selected(self: &Rc<Self>, kind: NewTab) {
        if let Some(s) = self.session_at(self.ui.get_selected_session()) {
            let g = self.st.borrow().active_group;
            self.open_session(&s.alias, kind, false, g);
        }
    }

    /// Onglet actif du groupe actif : (groupe, rang).
    fn active_tab_pos(&self) -> Option<(usize, usize)> {
        let g = self.st.borrow().active_group;
        let id = self.active_tab(g)?;
        let st = self.st.borrow();
        let i = st.groups.get(g)?.order.iter().position(|x| *x == id)?;
        Some((g, i))
    }

    fn copy_terminal_selection(&self) {
        let g = self.st.borrow().active_group;
        let Some(id) = self.active_tab(g) else { return };
        let text = self.with_term(id, |t| t.shared.lock().selection_text()).flatten();
        if let Some(text) = text {
            self.clipboard_put(&text);
        }
    }

    /// Écrit `text` dans le presse-papiers ; échec : message, et `false`.
    pub(super) fn clipboard_put(&self, text: &str) -> bool {
        let ok = sshclient_platform::clipboard::set_text(text);
        if !ok {
            self.status(tr::clipboard_unavailable(), true);
        }
        ok
    }
}
