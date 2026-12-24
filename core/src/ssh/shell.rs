//! Canal shell (PTY) : lecture des octets reçus, écriture des saisies,
//! redimensionnement (`window-change`).

use std::sync::Arc;

use russh::client::Msg;
use russh::{Channel, ChannelMsg, ChannelWriteHalf};

use super::drain::Reader;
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
    reader: Reader,
    pub writer: ShellWriter,
    exit: Option<u32>,
    /// Octets reçus avant la confirmation du shell (rejoués ensuite, en un bloc).
    early: Vec<u8>,
    /// Données reçues, remises par morceaux (`MAX_SHELL_CHUNK_BYTES`).
    pending: Pending,
}

/// Bloc de données en cours de remise et position du prochain morceau (sans copie du
/// bloc : seul chaque morceau est copié).
#[derive(Default)]
struct Pending(Option<(ChannelMsg, usize)>);

impl Pending {
    /// Prochain morceau, jamais vide ; `None` (et bloc libéré) quand tout est remis.
    fn next(&mut self) -> Option<Vec<u8>> {
        let (msg, pos) = self.0.as_mut()?;
        // stderr d'un PTY : affiché comme la sortie standard.
        let (ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) = msg else {
            self.0 = None;
            return None;
        };
        let end = pos.saturating_add(crate::limits::MAX_SHELL_CHUNK_BYTES).min(data.len());
        let chunk = data.get(*pos..end).unwrap_or_default().to_vec();
        *pos = end;
        if end >= data.len() {
            self.0 = None;
        }
        (!chunk.is_empty()).then_some(chunk)
    }
}

impl ShellChannel {
    /// Attend la confirmation du shell (`want_reply`). Le canal reste à
    /// l'appelant : en cas d'échec, il le ferme (`client::close_abandoned`).
    /// Renvoie les octets reçus avant la confirmation, en UN bloc borné.
    pub(crate) async fn confirm(ch: &mut Channel<Msg>) -> Result<Vec<u8>, ConnError> {
        let mut early = Vec::new();
        let mut cost = 0usize;
        loop {
            match ch.wait().await {
                Some(ChannelMsg::Success) => return Ok(early),
                Some(ChannelMsg::Failure) | Some(ChannelMsg::Close) | None => {
                    return Err(ConnError::Channel(
                        crate::display::tr("shell refusé par le serveur", "shell refused by the server")
                            .into(),
                    ))
                }
                Some(ChannelMsg::Data { data }) => {
                    // V7 (audit) : tampon borné (sinon un serveur pouvait remplir la
                    // mémoire pendant 30 s avant de confirmer le shell). 7.1.4 (audit) :
                    // un coût FIXE par paquet (une pluie de paquets minuscules ou vides
                    // ne contourne plus la borne) et un seul tampon contigu.
                    cost = cost
                        .saturating_add(data.len())
                        .saturating_add(crate::limits::SHELL_EARLY_PACKET_COST);
                    if cost > crate::limits::MAX_SHELL_EARLY_BYTES {
                        return Err(ConnError::Channel(
                            crate::display::tr(
                                "trop de données reçues avant l'ouverture du shell",
                                "too much data received before the shell opened",
                            )
                            .into(),
                        ));
                    }
                    early.extend_from_slice(&data);
                }
                Some(_) => {}
            }
        }
    }

    /// Shell confirmé : sépare le canal (lecture / écriture partageable).
    pub(crate) fn from_confirmed(ch: Channel<Msg>, early: Vec<u8>) -> Self {
        let (reader, writer) = ch.split();
        Self {
            reader: Reader(reader),
            writer: ShellWriter(Arc::new(writer)),
            exit: None,
            early,
            pending: Pending::default(),
        }
    }

    /// Prochain événement (annulable : sûr dans un `select!`).
    pub async fn next(&mut self) -> ShellEvent {
        if !self.early.is_empty() {
            return ShellEvent::Data(std::mem::take(&mut self.early));
        }
        loop {
            if let Some(chunk) = self.pending.next() {
                return ShellEvent::Data(chunk);
            }
            match self.reader.wait().await {
                Some(msg @ (ChannelMsg::Data { .. } | ChannelMsg::ExtendedData { .. })) => {
                    self.pending = Pending(Some((msg, 0)));
                }
                Some(ChannelMsg::ExitStatus { exit_status }) => self.exit = Some(exit_status),
                Some(ChannelMsg::Close) | None => return ShellEvent::Closed(self.exit),
                Some(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::MAX_SHELL_CHUNK_BYTES as MAX;

    fn chunks(msg: ChannelMsg) -> Vec<Vec<u8>> {
        let mut p = Pending(Some((msg, 0)));
        let out = std::iter::from_fn(|| p.next()).collect();
        assert!(p.0.is_none(), "bloc libéré");
        out
    }

    /// Un gros bloc est remis entier, dans l'ordre, par morceaux d'un paquet au plus.
    #[test]
    fn v715_large_blocks_are_split_without_loss() {
        for len in [1, MAX - 1, MAX, MAX + 1, 2 * MAX, 2 * 1024 * 1024 + 7] {
            let sent: Vec<u8> = (0u8..251).cycle().take(len).collect();
            for msg in [
                ChannelMsg::Data { data: sent.clone().into() },
                ChannelMsg::ExtendedData { data: sent.clone().into(), ext: 1 },
            ] {
                let got = chunks(msg);
                assert!(got.iter().all(|c| !c.is_empty() && c.len() <= MAX), "{len}");
                assert_eq!(got.len(), len.div_ceil(MAX));
                assert_eq!(got.concat(), sent);
            }
        }
        assert!(chunks(ChannelMsg::Data { data: Vec::new().into() }).is_empty(), "bloc vide : rien");
        assert!(chunks(ChannelMsg::Eof).is_empty());
    }
}
