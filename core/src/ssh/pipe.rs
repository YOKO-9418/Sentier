//! Flux d'octets sur un canal `direct-tcpip` (tunnels, ProxyJump).
//!
//! Pourquoi pas `Channel::into_stream()` : avec russh (0.65 à 0.67), le flux ferme le
//! canal à sa destruction ; si cette fermeture locale part AVANT le
//! `CHANNEL_CLOSE` du serveur, russh ignore ensuite ce dernier (canal déjà
//! retiré de sa table chiffrée) et ne retire jamais l'entrée du canal de sa
//! table côté client : environ 1 Kio perdu par connexion (mesuré : MESURES.md).
//!
//! Ici le relais attend le `CHANNEL_CLOSE` du serveur (au plus
//! `CLOSE_WAIT`) avant de fermer : russh nettoie alors tout. Tampon de relais
//! FIXE (`tokio::io::duplex`), jamais croissant ; si le programme local ne lit pas, les
//! données déjà reçues attendent dans la file de russh, bornée par la fenêtre (2 Mio).

use std::time::Duration;

use russh::client::Msg;
use russh::{Channel, ChannelMsg};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

/// Tampon du relais par sens (fixe).
const PIPE_BUFFER: usize = 32 * 1024;
/// Attente maximale du `CHANNEL_CLOSE` du serveur après la fin des données.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// Transforme le canal en flux bidirectionnel.
pub fn channel_duplex(ch: Channel<Msg>) -> DuplexStream {
    let (ours, theirs) = tokio::io::duplex(PIPE_BUFFER);
    tokio::spawn(async move {
        let (rd, wr) = ch.split();
        let mut rd = super::drain::Reader(rd);
        let (mut dr, mut dw) = tokio::io::split(theirs);
        let up = async {
            let mut buf = vec![0u8; PIPE_BUFFER];
            loop {
                match dr.read(&mut buf).await {
                    Ok(0) | Err(_) => {
                        let _ = wr.eof().await;
                        break;
                    }
                    Ok(n) => {
                        let chunk = buf.get(..n).unwrap_or(&[]).to_vec();
                        if wr.data_bytes(chunk).await.is_err() {
                            break;
                        }
                    }
                }
            }
        };
        // Sens serveur → local : jusqu'au CLOSE du serveur (l'EOF ne fait que
        // fermer l'écriture locale).
        let down = async {
            let mut closed_by_server = false;
            let mut eof = false;
            loop {
                let msg = if eof {
                    match tokio::time::timeout(CLOSE_WAIT, rd.wait()).await {
                        Ok(m) => m,
                        Err(_) => break,
                    }
                } else {
                    rd.wait().await
                };
                match msg {
                    Some(ChannelMsg::Data { data }) => {
                        if !eof && dw.write_all(&data).await.is_err() {
                            eof = true;
                            let _ = dw.shutdown().await;
                        }
                    }
                    Some(ChannelMsg::Eof) => {
                        eof = true;
                        let _ = dw.shutdown().await;
                    }
                    Some(ChannelMsg::Close) | None => {
                        closed_by_server = true;
                        break;
                    }
                    Some(_) => {}
                }
            }
            let _ = dw.shutdown().await;
            closed_by_server
        };
        tokio::pin!(up);
        tokio::pin!(down);
        // Serveur fermé : on cesse de relayer vers lui. Côté local terminé :
        // on attend encore le CLOSE (le serveur peut répondre après notre EOF).
        let closed_by_server = tokio::select! {
            c = &mut down => c,
            () = &mut up => down.await,
        };
        if !closed_by_server {
            // Serveur muet : fermeture locale (cas rare, voir l'en-tête).
            let _ = wr.close().await;
        }
    });
    ours
}
