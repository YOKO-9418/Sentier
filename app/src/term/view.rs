//! Colle entre l'émulateur (alimenté par la tâche réseau) et l'UI Slint.
//!
//! Planification du rendu : la tâche réseau appelle [`TermShared::notify`]
//! après chaque lot d'octets. Un seul minuteur monocoup (~16 ms) est armé
//! dans la boucle UI tant qu'un rendu est en attente : jamais de minuteur
//! répétitif, donc aucun réveil au repos, et 60 images/s au plus.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use sshclient_core::limits::FRAME_INTERVAL;

use super::emu::{Emulator, GridSize};
use super::render::Renderer;

/// État partagé entre la tâche réseau et le thread UI.
pub struct TermShared {
    pub emu: Mutex<Emulator>,
    frame_pending: AtomicBool,
    /// Compteur de rendus effectués (mesures et tests).
    pub frames: AtomicU64,
    /// Compteur de minuteurs armés (test « zéro réveil au repos »).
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
    pub fn feed_and_notify(self: &Arc<Self>, bytes: &[u8], on_frame: &FrameCallback) -> Vec<u8> {
        self.feed_full(bytes, on_frame).reply
    }

    /// Analyse des octets ; renvoie réponses, titre et cloche, et demande un rendu.
    pub fn feed_full(self: &Arc<Self>, bytes: &[u8], on_frame: &FrameCallback) -> FeedOut {
        let (reply, title, bell) = {
            let mut e = self.lock();
            e.feed(bytes);
            e.take_pending()
        };
        self.notify(on_frame);
        FeedOut { reply, title, bell }
    }

    /// Arme le minuteur monocoup si aucun rendu n'est déjà planifié.
    pub fn notify(self: &Arc<Self>, on_frame: &FrameCallback) {
        if self.frame_pending.swap(true, Ordering::AcqRel) {
            return;
        }
        let cb = Arc::clone(on_frame);
        let me = Arc::clone(self);
        // Erreur seulement si la boucle UI est arrêtée : rien à dessiner.
        let _ = slint::invoke_from_event_loop(move || {
            me.timers_armed.fetch_add(1, Ordering::Relaxed);
            slint::Timer::single_shot(FRAME_INTERVAL, move || {
                me.frame_pending.store(false, Ordering::Release);
                cb();
            });
        });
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

/// Fonction appelée dans le thread UI quand une image doit être produite.
pub type FrameCallback = Arc<dyn Fn() + Send + Sync>;

impl Emulator {
    /// Réponses à renvoyer au distant (vide le tampon).
    pub fn take_pending_reply(&self) -> Vec<u8> {
        self.take_pending().0
    }
}

/// Vue d'un terminal côté UI : rendu et conversion en `slint::Image`.
pub struct TermView {
    pub shared: Arc<TermShared>,
    pub renderer: Renderer,
    pub visible: bool,
    pub focused: bool,
    /// Un rendu complet est nécessaire au prochain affichage (onglet masqué).
    stale: bool,
}

impl TermView {
    pub fn new(shared: Arc<TermShared>, renderer: Renderer) -> Self {
        Self { shared, renderer, visible: true, focused: true, stale: true }
    }

    /// Recalcule la grille pour une zone de `w`×`h` pixels physiques.
    /// Renvoie la nouvelle taille si elle a changé (à transmettre au distant).
    pub fn fit(&mut self, w: f32, h: f32) -> Option<GridSize> {
        let m = self.renderer.raster.metrics;
        let to_cells = |v: f32, cell: u32| -> u32 {
            if !v.is_finite() || v <= 0.0 || cell == 0 {
                return 0;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let px = v.min(100_000.0) as u32;
            px / cell
        };
        let size = GridSize::clamped(to_cells(w, m.width), to_cells(h, m.height));
        let mut e = self.shared.lock();
        e.set_cell_px(m.width, m.height);
        e.resize(size).then_some(size)
    }

    pub fn set_visible(&mut self, v: bool) {
        if v && !self.visible {
            self.stale = true;
        }
        self.visible = v;
    }

    /// Produit une image si quelque chose a changé ; `None` sinon (ou si
    /// l'onglet est masqué : aucun rendu).
    pub fn frame(&mut self) -> Option<Image> {
        if !self.visible {
            return None;
        }
        let drawn = {
            let mut e = self.shared.lock();
            if self.stale {
                e.force_full = true;
                self.stale = false;
            }
            self.renderer.render(&mut e, self.focused)
        };
        if !drawn {
            return None;
        }
        self.shared.frames.fetch_add(1, Ordering::Relaxed);
        let f = &self.renderer.frame;
        let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&f.pixels, f.width, f.height);
        Some(Image::from_rgba8(buf))
    }
}
