//! 7.1.0 — logo choisi dans les Réglages : état de l'interface RÉELLE (UI
//! Slint + contrôleur) en headless. Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::ComponentHandle;
use sshclient_app::settings::Settings;
use sshclient_app::ui::{Brand, TermLook};
use sshclient_core::schemes;

#[test]
fn v71_ui_state() {
    // Réglage relu au démarrage : dessiné dès l'écran de verrouillage.
    let h = Harness::with_settings(
        "ui-state-v71",
        Settings { ui_logo: "symbole".to_owned(), ..Settings::default() },
    );
    assert_eq!(h.ui.global::<Brand>().get_logo(), 1, "logo du réglage appliqué au démarrage");
    logo_live_cancel_apply_reset(&h);
    hostile_logo_index_bounded(&h);
    about_shows_logo(&h);
    terminal_logo_background(&h);
}

fn brand(h: &Harness) -> i32 {
    h.ui.global::<Brand>().get_logo()
}

/// Interface · Apparence : aperçu EN DIRECT, « Annuler » rétablit, « Appliquer »
/// garde, « Réinitialiser l'apparence de l'interface » remet l'original.
fn logo_live_cancel_apply_reset(h: &Harness) {
    h.app.prefs_open();
    h.pump(30);
    assert_eq!(h.ui.get_prefs_ui_logo(), 1);
    h.ui.set_prefs_ui_logo(2);
    h.app.appearance_preview();
    h.pump(30);
    assert_eq!(brand(h), 2, "aperçu en direct");
    assert_eq!(h.app.settings_snapshot().ui_logo, "mono-noir");
    h.app.prefs_cancel();
    h.pump(30);
    assert_eq!((brand(h), h.app.settings_snapshot().ui_logo.as_str()), (1, "symbole"), "annulé");
    h.app.prefs_open();
    h.pump(30);
    h.ui.set_prefs_ui_logo(3);
    h.app.appearance_preview();
    h.app.prefs_apply();
    h.pump(30);
    assert_eq!((brand(h), h.app.settings_snapshot().ui_logo.as_str()), (3, "mono-blanc"), "appliqué");
    h.app.prefs_open();
    h.pump(30);
    h.app.appearance_reset_ui();
    h.pump(30);
    assert_eq!(h.ui.get_prefs_ui_logo(), 0);
    h.app.prefs_apply();
    h.pump(30);
    assert_eq!((brand(h), h.app.settings_snapshot().ui_logo.as_str()), (0, "original"), "réinitialisé");
}

/// Rang hostile (UI contournée) : original, jamais hors de la liste fermée.
fn hostile_logo_index_bounded(h: &Harness) {
    for bad in [-1, 4, 99, i32::MIN, i32::MAX] {
        h.app.prefs_open();
        h.pump(10);
        h.ui.set_prefs_ui_logo(1);
        h.app.appearance_preview();
        h.ui.set_prefs_ui_logo(bad);
        h.app.appearance_preview();
        h.app.prefs_apply();
        h.pump(10);
        assert_eq!((brand(h), h.app.settings_snapshot().ui_logo.as_str()), (0, "original"), "{bad}");
    }
}

/// « À propos » : logo en tête ; les autres dialogues n'en ont pas.
fn about_shows_logo(h: &Harness) {
    h.app.about_open();
    assert!(h.wait_for(3000, || h.ui.get_dialog_visible()));
    assert!(h.ui.get_dialog_logo());
    h.app.dialog_button(0);
    h.pump(30);
    assert!(!h.ui.get_dialog_visible());
    let _ = h.open_dialog(sshclient_app::controller::dialogs::DialogSpec {
        title: "x".into(),
        buttons: vec!["OK".into()],
        ..Default::default()
    });
    assert!(h.wait_for(3000, || h.ui.get_dialog_visible()));
    assert!(!h.ui.get_dialog_logo());
    h.app.dialog_button(0);
    h.pump(30);
}

/// Console · Apparence : 3e fond « logo » = #172634 exact, en direct ; Annuler
/// rétablit ; rang hostile → fond du jeu.
fn terminal_logo_background(h: &Harness) {
    let look_bg = |h: &Harness| h.ui.global::<TermLook>().get_bg();
    let before = look_bg(h);
    h.app.prefs_open();
    h.pump(30);
    assert_eq!(h.ui.get_prefs_term_bg(), 0);
    h.ui.set_prefs_term_bg(2);
    h.app.appearance_preview();
    h.pump(30);
    assert_eq!(look_bg(h), slint::Color::from_rgb_u8(0x17, 0x26, 0x34), "fond exact du logo");
    assert_eq!(h.app.settings_snapshot().term_bg, schemes::BG_LOGO);
    h.app.prefs_cancel();
    h.pump(30);
    assert_eq!((look_bg(h), h.app.settings_snapshot().term_bg.as_str()), (before, schemes::BG_SCHEME));
    h.app.prefs_open();
    h.pump(30);
    h.ui.set_prefs_term_bg(2);
    h.app.appearance_preview();
    h.app.prefs_apply();
    h.pump(30);
    assert_eq!(h.app.settings_snapshot().term_bg, schemes::BG_LOGO, "appliqué");
    h.app.prefs_open();
    h.pump(30);
    assert_eq!(h.ui.get_prefs_term_bg(), 2, "relu dans la liste");
    h.ui.set_prefs_term_bg(3);
    h.app.appearance_preview();
    h.app.prefs_apply();
    h.pump(30);
    assert_eq!(h.app.settings_snapshot().term_bg, schemes::BG_SCHEME, "rang hostile → fond du jeu");
}
