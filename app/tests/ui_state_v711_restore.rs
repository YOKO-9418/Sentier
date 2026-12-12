//! 7.1.1 (retour de test de l'utilisateur, 2026-12-12) : fenêtre réduite puis
//! restaurée, Réglages ouverts, fond translucide : seuls quelques contrôles étaient
//! redessinés. Rendu RÉEL de l'application en mode `ReusedBuffer` (celui de la
//! fenêtre Windows après restauration) : sans `force_full_repaint`, un rendu demandé
//! ne redessine PAS toute la fenêtre (le défaut) ; avec, toute la fenêtre l'est.
//! Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;

#[test]
fn v711_restore_forces_full_repaint() {
    // Aucun clignotement du curseur de texte : rendus déterministes.
    harness::NO_CARET_BLINK.store(true, std::sync::atomic::Ordering::Relaxed);
    let h = Harness::new("v711-restore");
    // Scénario de la capture de l'utilisateur : Réglages ouverts.
    h.app.prefs_open();
    h.pump(100);
    assert!(h.ui.get_prefs_visible(), "Réglages ouverts attendus");
    let size = h.window_size();
    let full = Some((0, 0, size.width, size.height));

    // Passage en `ReusedBuffer` (premier rendu : caches vidés, tout est dessiné).
    let _ = h.render_reused_region();
    h.pump(50);

    // Le défaut : la fenêtre restaurée demande un rendu, rien n'a changé dans
    // l'interface → la fenêtre n'est PAS redessinée en entier (Windows, lui, a
    // vidé sa surface : le fond translucide apparaît à la place).
    let without = h.render_reused_region();
    assert_ne!(without, full, "sans correctif, un rendu demandé ne redessine pas tout");

    // Le correctif : restauration détectée → `force_full_repaint` → toute la fenêtre.
    h.app.force_full_repaint();
    assert_eq!(h.render_reused_region(), full, "après restauration : toute la fenêtre");
    // Une seule fois : le rendu suivant redevient partiel (aucun coût permanent).
    h.pump(50);
    assert_ne!(h.render_reused_region(), full, "rendu complet unique");

    // Deux restaurations de suite : chacune redessine tout (bascule 0 ↔ 1).
    h.app.force_full_repaint();
    assert_eq!(h.render_reused_region(), full);
    assert_eq!(h.ui.get_repaint_epoch(), 0, "bascule 0 → 1 → 0");

    // Sans Réglages (fenêtre principale seule) : même résultat.
    h.app.prefs_cancel();
    h.pump(100);
    let _ = h.render_reused_region();
    h.app.force_full_repaint();
    assert_eq!(h.render_reused_region(), full);
}
