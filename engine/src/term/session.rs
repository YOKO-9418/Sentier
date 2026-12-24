//! Tâche réseau d'un terminal : lit le canal shell, alimente l'émulateur
//! (analyse HORS du thread UI), renvoie les réponses du terminal au
//! distant, transmet saisies et redimensionnements.
//!
//! La tâche appartient à l'onglet : elle s'arrête quand l'onglet envoie
//! `Close` ou que l'émetteur de commandes est détruit.

use std::sync::Arc;

use sshclient_core::limits::CHANNEL_CLOSE_TIMEOUT;
use sshclient_core::ssh::shell::{ShellChannel, ShellEvent};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::emu::GridSize;
use super::shared::{FrameCallback, TermShared};

/// Commandes de l'UI vers la tâche.
#[derive(Debug)]
pub enum TermCmd {
    Input(Vec<u8>),
    Resize(GridSize),
    Close,
}

/// Événements de la tâche vers l'UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TermEvent {
    Title(Option<String>),
    Bell,
    /// Le shell s'est terminé (code de sortie) ou le canal a été fermé.
    Closed(Option<u32>),
    /// Erreur d'écriture sur le canal (connexion perdue).
    Error(String),
}

pub type EventSink = Arc<dyn Fn(TermEvent) + Send + Sync>;

/// Nombre maximal de commandes en attente (saisies) : borne la mémoire.
pub const CMD_QUEUE: usize = 256;

pub fn spawn(
    rt: &tokio::runtime::Handle,
    mut shell: ShellChannel,
    shared: Arc<TermShared>,
    on_frame: FrameCallback,
    events: EventSink,
) -> (mpsc::Sender<TermCmd>, JoinHandle<()>) {
    let (tx, mut rx) = mpsc::channel::<TermCmd>(CMD_QUEUE);
    let task = rt.spawn(async move {
        let writer = shell.writer.clone();
        loop {
            // Échéance d'une mise à jour synchronisée en cours (DEC 2026).
            let deadline = shared.lock().sync_deadline();
            tokio::select! {
                ev = shell.next() => match ev {
                    ShellEvent::Data(d) => {
                        let out = shared.feed_full(&d, &on_frame);
                        if !out.reply.is_empty() {
                            if let Err(e) = writer.send(&out.reply).await {
                                events(TermEvent::Error(e.to_string()));
                                break;
                            }
                        }
                        if let Some(t) = out.title {
                            events(TermEvent::Title(t));
                        }
                        if out.bell {
                            events(TermEvent::Bell);
                        }
                    }
                    ShellEvent::Closed(code) => {
                        shared.notify(&on_frame);
                        events(TermEvent::Closed(code));
                        break;
                    }
                },
                cmd = rx.recv() => match cmd {
                    Some(TermCmd::Input(b)) => {
                        if let Err(e) = writer.send(&b).await {
                            events(TermEvent::Error(e.to_string()));
                            break;
                        }
                    }
                    Some(TermCmd::Resize(s)) => {
                        let _ = writer.resize(s.cols, s.rows).await;
                    }
                    Some(TermCmd::Close) | None => break,
                },
                _ = sleep_until(deadline), if deadline.is_some() => {
                    shared.lock().flush_sync();
                    shared.notify(&on_frame);
                }
            }
        }
        // 7.1.4 (audit) : canal fermé à TOUTE sortie (fermeture demandée, erreur
        // d'écriture, fin du shell : une seconde fermeture est sans effet), borné.
        let _ = tokio::time::timeout(CHANNEL_CLOSE_TIMEOUT, writer.close()).await;
    });
    (tx, task)
}

async fn sleep_until(d: Option<std::time::Instant>) {
    if let Some(d) = d {
        tokio::time::sleep_until(tokio::time::Instant::from_std(d)).await;
    }
}
