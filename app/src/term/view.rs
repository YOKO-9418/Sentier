//! Colle entre l'émulateur (alimenté par la tâche réseau, `engine`) et l'UI Slint.
//!
//! Planification du rendu : la tâche réseau appelle [`TermShared::notify`]
//! après chaque lot d'octets. Un seul minuteur monocoup (~16 ms) est armé
//! dans la boucle UI tant qu'un rendu est en attente : jamais de minuteur
//! répétitif, donc aucun réveil au repos, et 60 images/s au plus.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use slint::Image;

use sshclient_core::limits::FRAME_INTERVAL;
pub use sshclient_engine::term::shared::{FeedOut, FrameCallback, TermShared};

use super::emu::GridSize;
use super::render::Renderer;

/// Rappel de `shared` pour Slint : arme UN minuteur monocoup dans la boucle UI,
/// puis appelle `draw` (thread UI) pour produire l'image.
pub fn frame_scheduler(shared: &Arc<TermShared>, draw: impl Fn() + Send + Sync + 'static) -> FrameCallback {
    let shared = Arc::clone(shared);
    let draw = Arc::new(draw);
    Arc::new(move || {
        let (me, draw) = (Arc::clone(&shared), Arc::clone(&draw));
        // Erreur seulement si la boucle UI est arrêtée : rien à dessiner.
        let _ = slint::invoke_from_event_loop(move || {
            me.timers_armed.fetch_add(1, Ordering::Relaxed);
            slint::Timer::single_shot(FRAME_INTERVAL, move || {
                me.frame_due();
                draw();
            });
        });
    })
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
        // 7.1.3 : image qui PARTAGE le tampon du rendu (avant : copie complète à chaque image).
        Some(self.renderer.frame.image())
    }
}
