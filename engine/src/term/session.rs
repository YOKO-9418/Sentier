//! Tâche réseau d'un terminal : lit le canal shell, alimente l'émulateur
//! (analyse HORS du thread UI), renvoie les réponses du terminal au
//! distant, transmet saisies et redimensionnements. Une écriture en attente (fenêtre
//! du serveur pleine : programme qui ne lit pas) n'arrête JAMAIS la lecture.
//!
//! La tâche appartient à l'onglet : elle s'arrête quand l'onglet envoie
//! `Close` ou que l'émetteur de commandes est détruit.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use sshclient_core::limits::CHANNEL_CLOSE_TIMEOUT;
use sshclient_core::ssh::shell::{ShellChannel, ShellEvent, ShellWriter};
use sshclient_core::ssh::ConnError;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::emu::{GridSize, MAX_PENDING_REPLY};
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

/// 7.1.5 (audit S-8) : au plus un titre par intervalle vers l'interface : un programme qui en
/// change sans arrêt ne doit pas occuper la fenêtre. Le dernier titre arrive toujours.
const TITLE_INTERVAL: Duration = Duration::from_millis(100);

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
        // À envoyer, dans l'ordre, après l'écriture en cours. Borné : au-delà, les saisies
        // restent dans la file et les réponses du terminal sont abandonnées.
        let mut out: Vec<u8> = Vec::new();
        let mut sending: Option<Sending> = None;
        let mut title: Option<Option<String>> = None;
        let mut title_due = tokio::time::Instant::now();
        // Le titre en attente part avant la fin (relecture R1-E).
        let events_end = |title: Option<Option<String>>, end: TermEvent| {
            if let Some(t) = title {
                events(TermEvent::Title(t));
            }
            events(end);
        };
        loop {
            if sending.is_none() && !out.is_empty() {
                sending = Some(send(&writer, std::mem::take(&mut out)));
            }
            // Échéance d'une mise à jour synchronisée en cours (DEC 2026).
            let deadline = shared.lock().sync_deadline();
            tokio::select! {
                r = sent(&mut sending) => {
                    sending = None;
                    if let Err(e) = r {
                        events_end(title.take(), TermEvent::Error(e.to_string()));
                        break;
                    }
                }
                ev = shell.next() => match ev {
                    ShellEvent::Data(d) => {
                        let got = shared.feed_full(&d, &on_frame);
                        if out.len().saturating_add(got.reply.len()) <= MAX_PENDING_REPLY {
                            out.extend(got.reply);
                        }
                        if got.title.is_some() {
                            title = got.title;
                        }
                        if got.bell {
                            events(TermEvent::Bell);
                        }
                    }
                    ShellEvent::Closed(code) => {
                        shared.notify(&on_frame);
                        events_end(title.take(), TermEvent::Closed(code));
                        break;
                    }
                },
                cmd = rx.recv(), if out.len() < MAX_PENDING_REPLY => match cmd {
                    Some(TermCmd::Input(b)) => out.extend(b),
                    Some(TermCmd::Resize(s)) => {
                        let _ = writer.resize(s.cols, s.rows).await;
                    }
                    Some(TermCmd::Close) | None => {
                        // Saisies déjà acceptées : envoyées avant de fermer, si le serveur lit.
                        let rest = async {
                            if let Some(s) = sending.as_mut() {
                                s.await?;
                            }
                            writer.send(&out).await
                        };
                        let _ = tokio::time::timeout(CHANNEL_CLOSE_TIMEOUT, rest).await;
                        break;
                    }
                },
                () = tokio::time::sleep_until(title_due), if title.is_some() => {
                    if let Some(t) = title.take() {
                        events(TermEvent::Title(t));
                    }
                    title_due = tokio::time::Instant::now() + TITLE_INTERVAL;
                }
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

/// Écriture en cours, gardée d'un tour de boucle à l'autre (jamais recommencée).
type Sending = Pin<Box<dyn Future<Output = Result<(), ConnError>> + Send>>;

fn send(writer: &ShellWriter, bytes: Vec<u8>) -> Sending {
    let writer = writer.clone();
    Box::pin(async move { writer.send(&bytes).await })
}

/// Fin de l'écriture en cours ; attend sans fin s'il n'y en a pas.
async fn sent(sending: &mut Option<Sending>) -> Result<(), ConnError> {
    match sending {
        Some(s) => s.await,
        None => std::future::pending().await,
    }
}

async fn sleep_until(d: Option<std::time::Instant>) {
    if let Some(d) = d {
        tokio::time::sleep_until(tokio::time::Instant::from_std(d)).await;
    }
}
