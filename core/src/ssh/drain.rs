//! Canal lâché : sa file de réception est vidée tout de suite.
//!
//! russh 0.67 ne vide pas la file d'un canal quand son lecteur disparaît, et un canal
//! fermé d'abord de notre côté garde son entrée jusqu'à la fin de la connexion (voir
//! `pipe.rs`) : jusqu'à une fenêtre entière (2 Mio) de données non lues y resterait
//! pour rien (audit 7.1.5, C-1). Vidage à la destruction, donc aussi quand la tâche
//! qui lit est interrompue ; sans attente ni tâche.

use std::ops::{Deref, DerefMut};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use russh::ChannelReadHalf;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// Durée maximale d'un vidage (serveur hostile qui remplirait aussi vite).
const DRAIN_MAX: Duration = Duration::from_millis(250);

/// Lecteur de canal vidé à sa destruction.
pub(crate) struct Reader(pub(crate) ChannelReadHalf);

impl Deref for Reader {
    type Target = ChannelReadHalf;
    fn deref(&self) -> &ChannelReadHalf {
        &self.0
    }
}

impl DerefMut for Reader {
    fn deref_mut(&mut self) -> &mut ChannelReadHalf {
        &mut self.0
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let start = Instant::now();
        while start.elapsed() < DRAIN_MAX && matches!(self.0.wait().now_or_never(), Some(Some(_))) {}
    }
}

/// Flux (SFTP) vidé à sa destruction ; transparent sinon.
pub(crate) struct Stream<T: AsyncRead + Unpin>(pub(crate) T);

/// Réveil demandé pendant la lecture : le flux de russh rend `Pending` et se réveille
/// aussitôt après un message sans données ; il reste alors peut-être des données.
struct Woken(AtomicBool);

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Release);
    }
}

impl<T: AsyncRead + Unpin> Drop for Stream<T> {
    fn drop(&mut self) {
        let start = Instant::now();
        let woken = Arc::new(Woken(AtomicBool::new(false)));
        let waker = Waker::from(Arc::clone(&woken));
        let mut cx = Context::from_waker(&waker);
        let mut space = [0u8; 8 * 1024];
        // Une lecture vide = EOF annoncé, des données peuvent suivre ; deux = fini.
        let mut ends = 0u8;
        while ends < 2 && start.elapsed() < DRAIN_MAX {
            let mut buf = ReadBuf::new(&mut space);
            match Pin::new(&mut self.0).poll_read(&mut cx, &mut buf) {
                Poll::Ready(Ok(())) if buf.filled().is_empty() => ends = ends.saturating_add(1),
                Poll::Ready(Ok(())) => ends = 0,
                Poll::Ready(Err(_)) => break,
                Poll::Pending if woken.0.swap(false, Ordering::AcqRel) => {}
                Poll::Pending => break,
            }
        }
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for Stream<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buf)
    }
}

impl<T: AsyncRead + AsyncWrite + Unpin> AsyncWrite for Stream<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// Imite le flux de russh : réveil immédiat sur un message sans données, lecture
    /// vide sur l'EOF.
    struct Fake {
        steps: Vec<Step>,
        read: Arc<AtomicUsize>,
    }

    #[derive(Clone, Copy)]
    enum Step {
        Data(usize),
        Control,
        Eof,
        Endless,
    }

    impl AsyncRead for Fake {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            let n = match self.steps.first().copied() {
                None => return Poll::Pending,
                Some(Step::Endless) => 1,
                Some(step) => {
                    self.steps.remove(0);
                    match step {
                        Step::Data(n) => n,
                        Step::Control => {
                            cx.waker().wake_by_ref();
                            return Poll::Pending;
                        }
                        _ => 0,
                    }
                }
            };
            buf.put_slice(&vec![b'x'; n]);
            self.read.fetch_add(n, Ordering::Relaxed);
            Poll::Ready(Ok(()))
        }
    }

    fn dropped(steps: Vec<Step>) -> usize {
        let read = Arc::new(AtomicUsize::new(0));
        drop(Stream(Fake { steps, read: Arc::clone(&read) }));
        read.load(Ordering::Relaxed)
    }

    #[test]
    fn v715_dropped_stream_is_emptied() {
        use Step::{Control, Data, Eof};
        assert_eq!(dropped(vec![]), 0);
        assert_eq!(dropped(vec![Data(8000), Control, Data(5), Eof, Data(7), Control]), 8012);
        assert_eq!(dropped(vec![Data(1), Eof, Eof, Data(9)]), 1, "canal terminé");
    }

    /// Un serveur qui remplit aussi vite qu'on vide ne retient pas la fermeture.
    #[test]
    fn v715_dropped_stream_drain_is_bounded() {
        let start = Instant::now();
        assert!(dropped(vec![Step::Endless]) > 0);
        assert!(start.elapsed() < DRAIN_MAX * 20);
    }
}
