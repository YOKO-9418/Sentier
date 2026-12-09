//! 7.1.1 — touche Espace dans la liste des sessions = aperçu « Détails » :
//! état de l'interface RÉELLE (UI Slint + contrôleur) en headless, par de
//! vrais événements clavier et souris. Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model, SharedString};
use sshclient_app::controller::dialogs::DialogSpec;

fn esc(h: &Harness) {
    h.key(SharedString::from(Key::Escape));
}

fn click(h: &Harness, x: f32, y: f32) {
    let w = h.ui.window();
    let position = LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    w.dispatch_event(WindowEvent::PointerPressed { position, button });
    w.dispatch_event(WindowEvent::PointerReleased { position, button });
    h.pump(30);
}

fn modal(h: &Harness) -> bool {
    h.ui.get_dialog_visible() || h.ui.get_form_visible() || h.ui.get_prefs_visible()
}

/// Clique dans le panneau des sessions, de haut en bas (pas de 12 px : au-delà
/// du seuil de double clic de Slint, 10 px), jusqu'à sélectionner la session
/// `demo` du banc (ligne 0 : ni favori ni groupe, donc aucun en-tête).
fn click_demo_row(h: &Harness) {
    h.ui.set_selected_session(-1);
    // Départ SOUS la barre de menus et la barre d'outils (≈ 70 px) : un clic sur
    // « Sessions » masquerait le panneau, sur « Verrouiller » verrouillerait.
    let mut y = 84.0;
    while y < 600.0 {
        click(h, 120.0, y);
        if modal(h) {
            esc(h);
        }
        assert!(h.ui.get_unlocked() && h.ui.get_sidebar_visible(), "balayage sorti du panneau (y = {y})");
        if h.ui.get_selected_session() == 0 {
            return;
        }
        y += 12.0;
    }
    panic!("ligne de la session introuvable dans le panneau");
}

#[test]
fn v711_ui_state() {
    let h = Harness::new("ui-state-v711");
    assert_eq!(h.ui.get_sessions().row_count(), 1, "banc : une seule session, aucun en-tête");

    // 1. Liste NON focalisée (le clavier n'y est pas) : Espace n'ouvre rien.
    //    Focus remis à zéro par un clic sur le fond de la barre d'outils (non
    //    focalisable), comme le banc V5.
    click(&h, 1000.0, 20.0);
    h.ui.set_selected_session(0);
    h.key(" ");
    assert!(!h.ui.get_dialog_visible(), "Espace hors de la liste : aucun aperçu");
    assert!(h.ui.get_search().trim().is_empty(), "recherche intacte");

    // 2. Clic sur la session : la liste prend le clavier ; Espace = aperçu.
    click_demo_row(&h);
    h.key(" ");
    assert!(h.wait_for(3000, || h.ui.get_dialog_visible()), "Espace : aperçu ouvert");
    assert!(h.ui.get_dialog_title().contains("demo"), "aperçu de la session sélectionnée");
    assert!(h.ui.get_dialog_detail().contains("127.0.0.1"), "réglages effectifs (HostName)");

    // 3. Espace referme (bouton focalisé), le clavier revient à la LISTE :
    //    Espace rouvre (bascule), Échap referme.
    h.key(" ");
    assert!(h.wait_for(1000, || !h.ui.get_dialog_visible()), "Espace referme l'aperçu");
    h.key(" ");
    assert!(h.wait_for(3000, || h.ui.get_dialog_visible()), "clavier rendu à la liste : Espace rouvre");
    esc(&h);
    assert!(h.wait_for(1000, || !h.ui.get_dialog_visible()), "Échap referme l'aperçu");

    // 4. Espace AVEC un modificateur : rien (Maj, Ctrl, Alt).
    for m in [Key::Shift, Key::Control, Key::Alt] {
        h.chord(&[m], " ");
        h.pump(100);
        assert!(!h.ui.get_dialog_visible(), "Espace + modificateur : aucun aperçu");
    }

    // 5. Contrôle Rust : refusé sous un modal, sur une ligne invalide, verrouillé.
    let _ =
        h.open_dialog(DialogSpec { title: "x".into(), buttons: vec!["OK".into()], ..DialogSpec::default() });
    assert!(!h.app.session_preview(0), "sous un modal : refusé");
    esc(&h);
    assert!(!h.ui.get_dialog_visible());
    assert!(!h.app.session_preview(-1), "aucune sélection : refusé");
    assert!(!h.app.session_preview(99), "ligne hors liste : refusé");
    h.app.lock_now();
    h.pump(60);
    assert!(!h.ui.get_unlocked());
    assert!(!h.app.session_preview(0), "verrouillé : refusé");
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()));
    h.pump(100);
    assert!(!h.ui.get_dialog_visible());

    // 6. Course : verrouillage PENDANT la résolution (le résultat arrive après) :
    //    l'aperçu n'est jamais affiché, ni verrouillé ni après le déverrouillage.
    assert!(h.app.session_preview(0), "déverrouillé, sans modal : accepté");
    h.app.lock_now();
    h.pump(300);
    assert!(!h.ui.get_dialog_visible(), "verrouillé pendant la résolution : rien affiché");
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()));
    h.pump(300);
    assert!(!h.ui.get_dialog_visible(), "après déverrouillage : aucun aperçu fantôme");
}
