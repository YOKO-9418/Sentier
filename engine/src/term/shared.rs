//! État d'un terminal partagé entre la tâche réseau et l'interface.
//!
//! Notification : après chaque lot d'octets, [`TermShared::notify`] appelle le
//! rappel fourni par l'interface UNE fois, puis plus jamais tant que
//! l'interface n'a pas commencé l'image demandée ([`TermShared::frame_due`]).
//! Le rappel ne fait que PLANIFIER cette image (il est appelé depuis n'importe
//! quel fil) : à l'interface de limiter la cadence, sans réveil au repos.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use super::emu::Emulator;

/// État partagé entre la tâche réseau et le thread UI.
pub struct TermShared {
    pub emu: Mutex<Emulator>,
    frame_pending: AtomicBool,
    /// Compteur de rendus effectués (mesures et tests).
    pub frames: AtomicU64,
    /// Compteur de minuteurs armés par l'interface (test « zéro réveil au repos »).
    pub timers_armed: AtomicU64,
}

impl TermShared {
    pub fn new(emu: Emulator) -> Arc<Self> {
        Arc::new(Self {
            emu: Mutex::new(emu),
            frame_pending: AtomicBool::new(false),
            frames: AtomicU64::new(0),
            timers_armed: AtomicU64::new(0),
        })
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, Emulator> {
        self.emu.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Analyse des octets puis demande de rendu (appelé hors thread UI).
    pub fn feed_and_notify(&self, bytes: &[u8], on_frame: &FrameCallback) -> Vec<u8> {
        self.feed_full(bytes, on_frame).reply
    }

    /// Analyse des octets ; renvoie réponses, titre et cloche, et demande un rendu.
    pub fn feed_full(&self, bytes: &[u8], on_frame: &FrameCallback) -> FeedOut {
        let (reply, title, bell) = {
            let mut e = self.lock();
            e.feed(bytes);
            e.take_pending()
        };
        self.notify(on_frame);
        FeedOut { reply, title, bell }
    }

    /// Demande une image, si aucune n'est déjà demandée.
    pub fn notify(&self, on_frame: &FrameCallback) {
        if !self.frame_pending.swap(true, Ordering::AcqRel) {
            on_frame();
        }
    }

    /// L'interface commence l'image demandée : une nouvelle demande est
    /// possible. À appeler AVANT de lire l'émulateur, sinon des octets arrivés
    /// entre-temps ne seraient jamais dessinés.
    pub fn frame_due(&self) {
        self.frame_pending.store(false, Ordering::Release);
    }

    /// Pour le thread UI : un rendu immédiat a été fait, la demande en
    /// attente (s'il y en a une) reste valide.
    pub fn frames_done(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }
}

/// Résultat d'une analyse.
pub struct FeedOut {
    pub reply: Vec<u8>,
    pub title: Option<Option<String>>,
    pub bell: bool,
}

/// Rappel de l'interface : planifier une image (n'importe quel fil).
pub type FrameCallback = Arc<dyn Fn() + Send + Sync>;

impl Emulator {
    /// Réponses à renvoyer au distant (vide le tampon).
    pub fn take_pending_reply(&self) -> Vec<u8> {
        self.take_pending().0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::emu::GridSize;

    /// Une seule demande tant que l'image n'a pas commencé ; aucune sans octets ;
    /// interface arrêtée (jamais de `frame_due`) : jamais plus d'une demande.
    #[test]
    fn v715_one_request_until_the_frame_starts() {
        let shared = TermShared::new(Emulator::with_defaults(GridSize { cols: 80, rows: 24 }));
        let asked = Arc::new(AtomicU64::new(0));
        let n = Arc::clone(&asked);
        let cb: FrameCallback = Arc::new(move || {
            n.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(asked.load(Ordering::Relaxed), 0);
        for _ in 0..100 {
            shared.feed_full(b"abc\r\n", &cb);
        }
        assert_eq!(asked.load(Ordering::Relaxed), 1);
        shared.frame_due();
        assert_eq!(asked.load(Ordering::Relaxed), 1, "aucune demande sans octets");
        // Octets arrivés APRÈS le début de l'image : nouvelle demande, rien de perdu.
        assert_eq!(shared.feed_and_notify(b"\x1b[6n", &cb), b"\x1b[24;1R".as_slice().to_vec());
        shared.notify(&cb);
        assert_eq!(asked.load(Ordering::Relaxed), 2);
    }

    /// Demandes concurrentes de plusieurs fils : une seule image planifiée.
    #[test]
    fn v715_concurrent_requests_ask_once() {
        let shared = TermShared::new(Emulator::with_defaults(GridSize { cols: 80, rows: 24 }));
        let asked = Arc::new(AtomicU64::new(0));
        let n = Arc::clone(&asked);
        let cb: FrameCallback = Arc::new(move || {
            n.fetch_add(1, Ordering::Relaxed);
        });
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| (0..200).for_each(|_| shared.notify(&cb)));
            }
        });
        assert_eq!(asked.load(Ordering::Relaxed), 1);
    }
}
