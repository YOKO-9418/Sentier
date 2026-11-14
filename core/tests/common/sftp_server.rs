//! Serveur SFTP de test sur un dossier temporaire (provisoire : complété à l'étape G).

use std::path::PathBuf;

use russh_sftp::protocol::StatusCode;

use super::Events;

pub struct FsHandler {
    #[allow(dead_code)]
    root: PathBuf,
    #[allow(dead_code)]
    limits: bool,
    #[allow(dead_code)]
    events: Events,
}

impl FsHandler {
    pub fn new(root: PathBuf, limits: bool, events: Events) -> Self {
        Self { root, limits, events }
    }
}

impl russh_sftp::server::Handler for FsHandler {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }
}
