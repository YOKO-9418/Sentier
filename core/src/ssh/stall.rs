//! 7.1.5 (audit S-3) : flux dont l'ÉCRITURE échoue si le pair ne lit plus rien.
//!
//! Pendant une écriture bloquée, russh ne compte plus ses keepalives : une connexion
//! figée restait « connectée » sans fin, clavier compris. Le délai ne court que tant
//! que le système n'accepte RIEN. Il n'accepte de nouveau qu'après avoir vidé une bonne
//! part de son tampon : sur un lien lent, cela prend du temps, d'où `MIN_LIMIT`.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::task::{ready, Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::Sleep;

use crate::display::tr;

/// Délai le plus court, même avec des keepalives rapprochés (relecture R1-C).
const MIN_LIMIT: Duration = Duration::from_secs(120);

/// Sursis unique à l'échéance (relecture R1-D) : au réveil du PC, le délai est déjà passé
/// alors que le serveur n'a pas eu le temps de lire.
const GRACE: Duration = Duration::from_secs(30);

/// Délai pour ces keepalives ; `None` : aucune limite (`ServerAliveInterval 0`).
pub(super) fn limit_for(keepalive: Option<(Duration, u32)>) -> Option<Duration> {
    keepalive.map(|(d, n)| d.saturating_mul(n.saturating_add(1)).max(MIN_LIMIT))
}

pub(super) struct StallGuard<S> {
    inner: S,
    limit: Option<Duration>,
    blocked: Option<Blocked>,
}

struct Blocked {
    sleep: Pin<Box<Sleep>>,
    grace: bool,
}

impl<S> StallGuard<S> {
    pub(super) fn new(inner: S, limit: Option<Duration>) -> Self {
        Self { inner, limit, blocked: None }
    }

    /// Résultat d'une écriture : le délai part au premier blocage, s'annule au premier octet.
    fn watch<T>(&mut self, cx: &mut Context<'_>, r: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        let (true, Some(limit)) = (r.is_pending(), self.limit) else {
            self.blocked = None;
            return r;
        };
        let b = self
            .blocked
            .get_or_insert_with(|| Blocked { sleep: Box::pin(tokio::time::sleep(limit)), grace: false });
        ready!(b.sleep.as_mut().poll(cx));
        if !b.grace {
            b.grace = true;
            b.sleep.set(tokio::time::sleep(GRACE));
            ready!(b.sleep.as_mut().poll(cx));
        }
        Poll::Ready(Err(io::Error::new(
            io::ErrorKind::TimedOut,
            tr("le serveur ne répond plus", "the server stopped responding"),
        )))
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for StallGuard<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for StallGuard<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, b: &[u8]) -> Poll<io::Result<usize>> {
        let r = Pin::new(&mut self.inner).poll_write(cx, b);
        self.watch(cx, r)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let r = Pin::new(&mut self.inner).poll_flush(cx);
        self.watch(cx, r)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let r = Pin::new(&mut self.inner).poll_shutdown(cx);
        self.watch(cx, r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test(start_paused = true)]
    async fn v715_slow_reader_is_kept_and_stalled_one_is_cut() {
        let (a, mut b) = tokio::io::duplex(4);
        let mut g = StallGuard::new(a, Some(Duration::from_secs(10)));
        // Lent mais vivant : bien plus de 10 s en tout, jamais 10 s sans rien.
        let slow = async {
            let mut one = [0u8; 4];
            for _ in 0..5 {
                tokio::time::sleep(Duration::from_secs(8)).await;
                b.read_exact(&mut one).await.unwrap();
            }
        };
        let (w, ()) = tokio::join!(g.write_all(&[1; 20]), slow);
        w.unwrap();
        // Plus rien n'est lu : erreur au bout du délai.
        let t0 = tokio::time::Instant::now();
        let e = g.write_all(&[1; 20]).await.unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::TimedOut);
        assert_eq!(t0.elapsed(), Duration::from_secs(10) + GRACE);
        // Sans limite : attend.
        let (a, _b) = tokio::io::duplex(4);
        let mut g = StallGuard::new(a, None);
        assert!(tokio::time::timeout(Duration::from_secs(9999), g.write_all(&[1; 20])).await.is_err());
    }

    /// Relecture R1-D : PC en veille pendant une écriture ; au réveil, le serveur lit encore.
    #[tokio::test(start_paused = true)]
    async fn v715_wake_from_sleep_is_not_a_stall() {
        let (a, mut b) = tokio::io::duplex(4);
        let mut g = StallGuard::new(a, Some(Duration::from_secs(120)));
        let w = tokio::spawn(async move { g.write_all(&[1; 20]).await });
        tokio::time::sleep(Duration::from_millis(50)).await;
        tokio::time::advance(Duration::from_secs(3600)).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        b.read_exact(&mut [0u8; 20]).await.unwrap();
        w.await.unwrap().unwrap();
    }

    /// Relecture R1-C : keepalives rapprochés : jamais moins de deux minutes.
    #[test]
    fn v715_limit_has_a_floor() {
        let s = Duration::from_secs;
        assert_eq!(limit_for(None), None);
        assert_eq!(limit_for(Some((s(5), 1))), Some(s(120)));
        assert_eq!(limit_for(Some((s(60), 3))), Some(s(240)));
    }
}
