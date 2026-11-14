//! Budget de temps « réseau » qui exclut le temps passé à attendre
//! l'utilisateur (dialogue de clé d'hôte, invites de passphrase…).
//!
//! Exemple : handshake + authentification limités à 30 s de temps réseau,
//! même si l'utilisateur met 2 minutes à saisir sa passphrase.

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

#[derive(Debug)]
struct Inner {
    deadline: Instant,
    paused: u32,
    paused_at: Option<Instant>,
}

/// Délai réseau dépassé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Elapsed;

#[derive(Debug)]
pub struct TimeBudget {
    inner: Mutex<Inner>,
    changed: Notify,
}

/// Tant que ce garde existe, le budget est suspendu.
pub struct PauseGuard {
    budget: Arc<TimeBudget>,
}

impl Drop for PauseGuard {
    fn drop(&mut self) {
        self.budget.resume();
    }
}

impl TimeBudget {
    pub fn new(limit: Duration) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner { deadline: Instant::now() + limit, paused: 0, paused_at: None }),
            changed: Notify::new(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Suspend le décompte (attente de l'utilisateur).
    pub fn pause(self: &Arc<Self>) -> PauseGuard {
        {
            let mut i = self.lock();
            if i.paused == 0 {
                i.paused_at = Some(Instant::now());
            }
            i.paused = i.paused.saturating_add(1);
        }
        self.changed.notify_waiters();
        PauseGuard { budget: Arc::clone(self) }
    }

    fn resume(&self) {
        {
            let mut i = self.lock();
            i.paused = i.paused.saturating_sub(1);
            if i.paused == 0 {
                if let Some(at) = i.paused_at.take() {
                    // Le temps passé en pause est rendu au budget.
                    i.deadline += at.elapsed();
                }
            }
        }
        self.changed.notify_waiters();
    }

    /// Exécute `fut` dans la limite du budget.
    pub async fn run<F: Future>(&self, fut: F) -> Result<F::Output, Elapsed> {
        tokio::pin!(fut);
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let (deadline, paused) = {
                let i = self.lock();
                (i.deadline, i.paused > 0)
            };
            tokio::select! {
                out = &mut fut => return Ok(out),
                _ = tokio::time::sleep_until(deadline), if !paused => {
                    let i = self.lock();
                    if i.paused == 0 && Instant::now() >= i.deadline {
                        return Err(Elapsed);
                    }
                }
                _ = &mut notified => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn times_out_without_pause() {
        let b = TimeBudget::new(Duration::from_secs(30));
        let r = b.run(tokio::time::sleep(Duration::from_secs(31))).await;
        assert_eq!(r, Err(Elapsed));
        let b = TimeBudget::new(Duration::from_secs(30));
        assert!(b.run(tokio::time::sleep(Duration::from_secs(29))).await.is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn pause_extends_deadline() {
        let b = TimeBudget::new(Duration::from_secs(30));
        let b2 = Arc::clone(&b);
        let work = async move {
            tokio::time::sleep(Duration::from_secs(20)).await;
            let g = b2.pause();
            // L'utilisateur réfléchit 2 minutes.
            tokio::time::sleep(Duration::from_secs(120)).await;
            drop(g);
            tokio::time::sleep(Duration::from_secs(9)).await;
            7
        };
        assert_eq!(b.run(work).await, Ok(7));
    }
}
