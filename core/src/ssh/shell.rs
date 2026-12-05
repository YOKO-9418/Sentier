//! Canal shell (PTY) : lecture des octets reçus, écriture des saisies,
//! redimensionnement (`window-change`).

use std::sync::Arc;

use russh::client::Msg;
use russh::{Channel, ChannelMsg, ChannelReadHalf, ChannelWriteHalf};

use super::ConnError;

/// Événement reçu sur le canal shell.
#[derive(Debug, PartialEq, Eq)]
pub enum ShellEvent {
    Data(Vec<u8>),
    /// Fin du shell (avec code de sortie si connu).
    Closed(Option<u32>),
}

/// Côté écriture, partageable entre tâches.
#[derive(Clone)]
pub struct ShellWriter(Arc<ChannelWriteHalf<Msg>>);

impl ShellWriter {
    pub async fn send(&self, bytes: &[u8]) -> Result<(), ConnError> {
        if bytes.is_empty() {
            return Ok(());
        }
        self.0.data_bytes(bytes.to_vec()).await.map_err(|e| ConnError::Channel(e.to_string()))
    }

    pub async fn resize(&self, cols: u16, rows: u16) -> Result<(), ConnError> {
        self.0
            .window_change(u32::from(cols), u32::from(rows), 0, 0)
            .await
            .map_err(|e| ConnError::Channel(e.to_string()))
    }

    pub async fn close(&self) {
        let _ = self.0.eof().await;
        let _ = self.0.close().await;
    }
}

pub struct ShellChannel {
    reader: ChannelReadHalf,
    pub writer: ShellWriter,
    exit: Option<u32>,
    /// Octets reçus avant la confirmation du shell (rejoués ensuite).
    early: Vec<Vec<u8>>,
}

impl ShellChannel {
    /// Attend la confirmation du shell (`want_reply`) puis sépare le canal.
    pub(crate) async fn start(ch: Channel<Msg>) -> Result<Self, ConnError> {
        let (mut reader, writer) = ch.split();
        let mut early = Vec::new();
        let mut early_bytes = 0usize;
        loop {
            match reader.wait().await {
                Some(ChannelMsg::Success) => break,
                Some(ChannelMsg::Failure) | Some(ChannelMsg::Close) | None => {
                    return Err(ConnError::Channel(
                        crate::display::tr("shell refusé par le serveur", "shell refused by the server")
                            .into(),
                    ))
                }
                Some(ChannelMsg::Data { data }) => {
                    // V7 (audit) : tampon borné (sinon un serveur pouvait remplir la
                    // mémoire pendant 30 s avant de confirmer le shell).
                    early_bytes = early_bytes.saturating_add(data.len());
                    if early_bytes > crate::limits::MAX_SHELL_EARLY_BYTES {
                        return Err(ConnError::Channel(
                            crate::display::tr(
                                "trop de données reçues avant l'ouverture du shell",
                                "too much data received before the shell opened",
                            )
                            .into(),
                        ));
                    }
                    early.push(data.to_vec());
                }
                Some(_) => {}
            }
        }
        early.reverse();
        Ok(Self { reader, writer: ShellWriter(Arc::new(writer)), exit: None, early })
    }

    /// Prochain événement (annulable : sûr dans un `select!`).
    pub async fn next(&mut self) -> ShellEvent {
        if let Some(d) = self.early.pop() {
            return ShellEvent::Data(d);
        }
        loop {
            match self.reader.wait().await {
                Some(ChannelMsg::Data { data }) => return ShellEvent::Data(data.to_vec()),
                // stderr d'un PTY : affiché comme la sortie standard.
                Some(ChannelMsg::ExtendedData { data, .. }) => return ShellEvent::Data(data.to_vec()),
                Some(ChannelMsg::ExitStatus { exit_status }) => self.exit = Some(exit_status),
                Some(ChannelMsg::Close) | None => return ShellEvent::Closed(self.exit),
                Some(_) => {}
            }
        }
    }
}
