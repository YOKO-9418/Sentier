//! Canal `exec` (V2-F3 actions distantes, V2-F5 installation de clé) :
//! commande unique, sortie bornée, délai global, annulation.

use std::time::Duration;

use russh::ChannelMsg;
use tokio_util::sync::CancellationToken;

use super::{ConnError, Connection};
use crate::limits::CHANNEL_OPEN_TIMEOUT;

/// Résultat d'une commande distante.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecOutcome {
    /// Code de retour (`None` : le serveur n'en a pas envoyé, ou signal).
    pub exit: Option<u32>,
    /// stdout puis stderr entremêlés dans l'ordre d'arrivée, ≤ `max_output`.
    pub output: Vec<u8>,
    /// La sortie dépassait `max_output` (le reste a été lu puis jeté).
    pub truncated: bool,
}

impl Connection {
    /// Exécute `command` (sans PTY). Délai GLOBAL `timeout` (ouverture
    /// comprise) ; annulable ; la sortie conservée est bornée à `max_output`.
    pub async fn exec(
        &self,
        command: &str,
        timeout: Duration,
        cancel: &CancellationToken,
        max_output: usize,
    ) -> Result<ExecOutcome, ConnError> {
        // 7.1.4 (audit) : durée plafonnée (jamais de dépassement d'`Instant`).
        let now = tokio::time::Instant::now();
        let deadline = now + timeout.min(crate::limits::EXEC_TIMEOUT_CEILING);
        let timed_out = || ConnError::Timeout(crate::display::tr("commande distante", "remote command"));
        // Ouverture : au plus 30 s, dans le délai global.
        let open_deadline = deadline.min(now + CHANNEL_OPEN_TIMEOUT);
        let open_timed_out = || {
            if open_deadline < deadline {
                ConnError::Timeout(crate::display::tr(
                    "ouverture du canal (30 s)",
                    "opening the channel (30 s)",
                ))
            } else {
                timed_out()
            }
        };
        let mut ch = self.open_session_until(open_deadline, cancel, open_timed_out).await?;
        let run = async {
            ch.exec(true, command.as_bytes()).await.map_err(|e| ConnError::Channel(e.to_string()))?;
            let mut out = ExecOutcome { exit: None, output: Vec::new(), truncated: false };
            let keep = |data: &[u8], out: &mut ExecOutcome| {
                let room = max_output.saturating_sub(out.output.len());
                if data.len() > room {
                    out.truncated = true;
                }
                out.output.extend_from_slice(data.get(..room.min(data.len())).unwrap_or(&[]));
            };
            loop {
                match ch.wait().await {
                    Some(ChannelMsg::Failure) => {
                        return Err(ConnError::Channel(
                            crate::display::tr(
                                "commande refusée par le serveur",
                                "command refused by the server",
                            )
                            .into(),
                        ))
                    }
                    Some(ChannelMsg::Data { data }) => keep(&data, &mut out),
                    Some(ChannelMsg::ExtendedData { data, .. }) => keep(&data, &mut out),
                    Some(ChannelMsg::ExitStatus { exit_status }) => out.exit = Some(exit_status),
                    Some(ChannelMsg::Close) | None => break,
                    Some(_) => {}
                }
            }
            Ok(out)
        };
        let r = tokio::select! {
            biased;
            () = cancel.cancelled() => Err(ConnError::Cancelled),
            r = tokio::time::timeout_at(deadline, run) => r.unwrap_or_else(|_| Err(timed_out())),
        };
        // 7.1.4 : canal TOUJOURS fermé, y compris sur annulation, délai ou refus
        // (avant : seule la fin normale le fermait ; la session restait ouverte
        // sur le serveur, jusqu'à `MaxSessions`). Fin normale : le serveur a déjà
        // fermé, la tâche se termine aussitôt.
        super::client::close_abandoned(ch);
        r
    }
}
