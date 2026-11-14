//! Vue Fichiers (SFTP) — provisoire : complétée à l'étape G.

use std::rc::Rc;
use std::sync::Arc;

use sshclient_core::ssh::Connection;

use super::App;
use crate::settings::Settings;

pub struct FilesTab {
    pub show_hidden: bool,
}

impl FilesTab {
    pub fn new(s: &Settings) -> Self {
        Self { show_hidden: s.show_hidden }
    }
}

impl App {
    pub fn start_files(self: &Rc<Self>, tab_id: u64, _conn: Arc<Connection>) {
        self.set_tab_info(tab_id, "Vue Fichiers : étape G");
    }

    pub fn refresh_files_views(self: &Rc<Self>) {}

    pub fn transfers_summary(&self) -> String {
        String::new()
    }

    pub fn files_active_transfers(&self, _tab_id: u64) -> usize {
        0
    }

    pub fn files_action(self: &Rc<Self>, _group: usize, _action: &str, _side: i32, _arg: &str) {}

    pub fn files_key(
        self: &Rc<Self>,
        _group: usize,
        _text: &str,
        _ctrl: bool,
        _alt: bool,
        _shift: bool,
    ) -> bool {
        false
    }

    pub fn files_row(
        self: &Rc<Self>,
        _group: usize,
        _side: i32,
        _index: i32,
        _ctrl: bool,
        _shift: bool,
        _dbl: bool,
    ) {
    }

    pub fn files_sort(self: &Rc<Self>, _group: usize, _side: i32, _col: i32) {}

    pub fn confirm_close(self: &Rc<Self>) -> bool {
        true
    }
}
