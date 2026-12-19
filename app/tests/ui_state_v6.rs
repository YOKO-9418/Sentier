//! V6 — apparence du terminal : état de l'interface RÉELLE (UI Slint +
//! contrôleur) en headless. Un seul banc par processus (plateforme Slint globale).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::{ComponentHandle, Model};
use sshclient_app::controller::dialogs::DialogSpec;
use sshclient_app::ui::TermLook;
use sshclient_core::schemes;

#[test]
fn v6_ui_state() {
    let h = Harness::new("ui-state-v6");
    appearance_live_cancel_apply_reset(&h);
    hostile_ui_values_bounded(&h);
    main_menu_bar(&h);
    see_through_only_under_prefs_alone(&h);
}

fn look_bg(h: &Harness) -> slint::Color {
    h.ui.global::<TermLook>().get_bg()
}

/// Réglages > Apparence : aperçu EN DIRECT, « Annuler » rétablit, « Appliquer »
/// garde, « Réinitialiser » = défauts ; listes vidées à la fermeture.
fn appearance_live_cancel_apply_reset(h: &Harness) {
    let before = look_bg(h);
    h.app.prefs_open();
    h.pump(50);
    assert_eq!(h.ui.get_prefs_scheme(), 0, "« Sentier » par défaut");
    assert_eq!(h.ui.get_prefs_scheme_names().row_count(), 17);
    assert_eq!(h.ui.get_prefs_scheme_preview().row_count(), 18, "fond, texte, 16 couleurs");
    assert!(h.ui.get_prefs_font_names().row_count() >= 1, "police intégrée proposée");
    assert!((h.ui.get_prefs_opacity() - 100.0).abs() < f32::EPSILON);
    assert!(h.ui.get_prefs_wheel_zoom() && !h.ui.get_prefs_wheel_plain());
    // Aperçu en direct : Campbell Powershell (fond #012456).
    h.ui.set_prefs_scheme(i32::try_from(schemes::index_of("campbell-ps")).unwrap());
    h.app.appearance_preview();
    h.pump(30);
    assert_eq!(look_bg(h), slint::Color::from_rgb_u8(0x01, 0x24, 0x56));
    assert_eq!(h.app.settings_snapshot().term_scheme, "campbell-ps");
    // Fond « celui de Sentier » : le fond revient, le jeu reste.
    h.ui.set_prefs_term_bg(1);
    h.app.appearance_preview();
    assert_eq!(look_bg(h), before);
    assert_eq!(h.app.settings_snapshot().term_scheme, "campbell-ps");
    // Annuler : tout rétabli, listes vidées (7.1.1 : juste après la fermeture animée).
    h.app.prefs_cancel();
    assert!(
        h.wait_for(5000, || h.ui.get_prefs_scheme_names().row_count() == 0
            && h.ui.get_prefs_font_names().row_count() == 0),
        "listes vidées après la fermeture"
    );
    let s = h.app.settings_snapshot();
    assert_eq!((s.term_scheme.as_str(), s.term_bg.as_str()), ("sentier", "scheme"));
    assert_eq!(look_bg(h), before);
    // Appliquer : opacité arrondie au pas, options de zoom gardées.
    h.app.prefs_open();
    h.pump(30);
    h.ui.set_prefs_scheme(i32::try_from(schemes::index_of("tango-light")).unwrap());
    h.ui.set_prefs_opacity(52.0);
    h.ui.set_prefs_wheel_plain(true);
    h.app.appearance_preview();
    assert!((h.ui.get_prefs_opacity() - 50.0).abs() < f32::EPSILON, "pas de 5 %");
    // 7.1.3 : « Ctrl+V colle » coché par défaut, décoché puis appliqué.
    assert!(h.ui.get_prefs_ctrl_v_paste(), "Ctrl+V colle par défaut");
    h.ui.set_prefs_ctrl_v_paste(false);
    h.app.prefs_apply();
    h.pump(30);
    let s = h.app.settings_snapshot();
    assert_eq!((s.term_scheme.as_str(), s.term_opacity, s.wheel_zoom_plain), ("tango-light", 50, true));
    assert!(!s.ctrl_v_paste, "réglage appliqué");
    h.app.prefs_open();
    h.pump(30);
    assert!(!h.ui.get_prefs_ctrl_v_paste(), "relu à la réouverture");
    h.ui.set_prefs_ctrl_v_paste(true);
    h.app.prefs_apply();
    h.pump(30);
    assert!(h.app.settings_snapshot().ctrl_v_paste);
    let look = h.ui.global::<TermLook>();
    assert!((look.get_opacity() - 0.5).abs() < 1e-6);
    // Headless : pas de fenêtre Windows → DWM non réglé → fond opaque (repli sûr).
    assert!(!look.get_clear(), "jamais transparent sans accord de DWM");
    // V7 : « Réinitialiser l'apparence de la console » : jeu, fond, police,
    // opacité, taille aux défauts ; acrylique (fenêtre) et molette
    // (Comportement) gardés ; puis « … de l'interface » : acrylique.
    h.app.prefs_open();
    h.pump(30);
    h.ui.set_prefs_acrylic_ok(true);
    h.ui.set_prefs_acrylic(true);
    h.ui.set_prefs_font(20);
    h.app.appearance_reset();
    assert_eq!(h.ui.get_prefs_scheme(), 0);
    assert!((h.ui.get_prefs_opacity() - 100.0).abs() < f32::EPSILON);
    assert_eq!(h.ui.get_prefs_font(), 14, "taille de police par défaut");
    assert!(h.ui.get_prefs_acrylic(), "acrylique : réglage de l'interface, gardé");
    assert!(h.ui.get_prefs_wheel_plain(), "molette : Comportement, gardée");
    h.app.appearance_reset_ui();
    assert!(!h.ui.get_prefs_acrylic(), "interface réinitialisée");
    assert_eq!(h.ui.get_prefs_scheme(), 0, "console inchangée par la réinitialisation de l'interface");
    h.ui.set_prefs_wheel_plain(false);
    h.app.appearance_preview();
    h.app.prefs_apply();
    h.pump(30);
    let s = h.app.settings_snapshot();
    let d = sshclient_app::settings::Settings::default();
    assert_eq!(
        (
            &s.term_scheme,
            &s.term_bg,
            s.term_opacity,
            s.term_acrylic,
            &s.term_font,
            s.wheel_zoom,
            s.wheel_zoom_plain
        ),
        (
            &d.term_scheme,
            &d.term_bg,
            d.term_opacity,
            d.term_acrylic,
            &d.term_font,
            d.wheel_zoom,
            d.wheel_zoom_plain
        )
    );
    assert_eq!(look_bg(h), before);
}

/// Valeurs d'interface hostiles (UI contournée) : bornées ou défaut.
fn hostile_ui_values_bounded(h: &Harness) {
    h.app.prefs_open();
    h.pump(30);
    h.ui.set_prefs_scheme(-7);
    h.ui.set_prefs_term_bg(99);
    h.ui.set_prefs_opacity(f32::NAN);
    h.ui.set_prefs_font_family(i32::MAX);
    h.app.appearance_preview();
    h.app.prefs_apply();
    h.pump(30);
    let s = h.app.settings_snapshot();
    assert_eq!((s.term_scheme.as_str(), s.term_bg.as_str(), s.term_font.as_str()), ("sentier", "scheme", ""));
    assert!((30..=100).contains(&s.term_opacity));
    for v in [-1.0e9_f32, 0.0, 7.0, 1.0e9, f32::INFINITY] {
        h.app.prefs_open();
        h.pump(10);
        h.ui.set_prefs_opacity(v);
        h.app.prefs_apply();
        h.pump(10);
        let o = h.app.settings_snapshot().term_opacity;
        assert!((30..=100).contains(&o) && o.is_multiple_of(5), "{v} → {o}");
    }
    h.app.prefs_open();
    h.pump(10);
    h.app.appearance_reset();
    h.app.prefs_apply();
    h.pump(10);
}

/// Barre de menus dessinée par Sentier : Fichier / Affichage / Outils ouvrent
/// leurs lignes ; indice inconnu, dialogue ouvert ou verrouillage : rien.
fn main_menu_bar(h: &Harness) {
    let ids = |h: &Harness| -> Vec<String> {
        let e = h.ui.get_ctx_menu_entries();
        (0..e.row_count()).map(|i| e.row_data(i).unwrap().id.to_string()).collect()
    };
    h.app.main_menu(0, 10.0, 30.0);
    h.pump(20);
    let f = ids(h);
    assert_eq!(f.first().map(String::as_str), Some("session-new"));
    assert!(f.iter().any(|i| i == "quit") && f.iter().any(|i| i == "backup-import"));
    h.app.menu_close();
    h.app.main_menu(1, 60.0, 30.0);
    assert!(ids(h).iter().any(|i| i == "palette"));
    h.app.menu_close();
    h.app.main_menu(2, 120.0, 30.0);
    let o = ids(h);
    assert!(o.iter().any(|i| i == "prefs") && o.iter().any(|i| i == "journal"));
    // « Réglages… » depuis le menu : même fonction que l'ancien menu.
    h.app.menu_activated("prefs");
    h.pump(30);
    assert!(h.ui.get_prefs_visible());
    h.app.prefs_cancel();
    h.pump(20);
    for bad in [-1, 3, i32::MAX] {
        h.app.main_menu(bad, 0.0, 0.0);
        assert!(ids(h).is_empty(), "indice {bad}");
    }
    // Sous un dialogue : aucun menu.
    let _ = h.open_dialog(DialogSpec {
        title: "t".into(),
        text: "x".into(),
        buttons: vec!["OK".into()],
        ..DialogSpec::default()
    });
    h.app.main_menu(0, 0.0, 0.0);
    assert!(ids(h).is_empty(), "jamais sous un dialogue");
}

/// V7 (audit) : fond transparent seulement si les Réglages sont le SEUL modal ;
/// tout autre modal (génération de clé, sauvegarde, formulaire, dialogue…) ouvert
/// en même temps → fenêtre opaque. Avant V7, seul `dialog-visible` était exclu.
fn see_through_only_under_prefs_alone(h: &Harness) {
    h.ui.global::<TermLook>().set_clear(true);
    h.pump(5);
    let unlocked = h.ui.get_unlocked();
    h.ui.set_unlocked(true);
    // Point de départ : aucun modal (les sections précédentes en laissent parfois un).
    h.ui.set_dialog_visible(false);
    h.ui.set_form_visible(false);
    h.ui.set_prefs_visible(false);
    h.ui.set_perms_visible(false);
    h.ui.set_shortcuts_visible(false);
    h.ui.set_keygen_visible(false);
    h.ui.set_backup_visible(false);
    h.ui.set_import_visible(false);
    h.ui.set_palette_visible(false);
    assert!(!h.ui.get_modal_open());
    assert!(h.ui.get_term_see_through(), "aucun modal : transparent");
    h.ui.set_prefs_visible(true);
    assert!(h.ui.get_term_see_through(), "Réglages seuls : aperçu transparent");
    h.ui.set_keygen_visible(true);
    assert!(!h.ui.get_term_see_through(), "Réglages + génération de clé : opaque");
    h.ui.set_keygen_visible(false);
    h.ui.set_backup_visible(true);
    assert!(!h.ui.get_term_see_through(), "Réglages + sauvegarde : opaque");
    h.ui.set_backup_visible(false);
    h.ui.set_dialog_visible(true);
    assert!(!h.ui.get_term_see_through(), "Réglages + dialogue : opaque");
    h.ui.set_dialog_visible(false);
    h.ui.set_prefs_visible(false);
    h.ui.set_keygen_visible(true);
    assert!(!h.ui.get_term_see_through(), "autre modal seul : opaque");
    h.ui.set_keygen_visible(false);
    h.ui.set_unlocked(false);
    assert!(!h.ui.get_term_see_through(), "verrouillé : opaque");
    h.ui.set_unlocked(unlocked);
    h.ui.global::<TermLook>().set_clear(false);
    h.pump(5);
}
