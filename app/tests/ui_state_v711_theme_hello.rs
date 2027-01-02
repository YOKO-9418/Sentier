//! 7.1.1 — thèmes de l'interface (Système, Clair, Sombre, Bleu ; couleurs
//! modifiables) et Windows Hello facultatif à la connexion : état de
//! l'interface RÉELLE (UI Slint + contrôleur) en headless. Un seul banc par
//! processus (plateforme Slint unique).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::{ComponentHandle, Model};
use sshclient_app::prefs_tabs::TAB_SECURITY;
use sshclient_app::settings::Settings;
use sshclient_app::ui::Theme;

fn c(rgb: u32) -> slint::Color {
    let [_, r, g, b] = rgb.to_be_bytes();
    slint::Color::from_rgb_u8(r, g, b)
}

#[test]
fn v711_ui_state_theme_hello() {
    // Thème du réglage appliqué dès le démarrage (Windows « clair » dans le banc).
    let h = Harness::with_settings(
        "ui-state-v711-theme",
        Settings { ui_theme: "blue".to_owned(), ..Settings::default() },
    );
    let t = h.ui.global::<Theme>();
    assert_eq!(t.get_bg(), c(0x0b1a33), "fond bleu nuit");
    assert_eq!(t.get_accent(), c(0x0064ff), "accent #0064FF");
    assert_eq!(t.get_accent_text(), c(0xffffff));
    assert!(h.ui.get_dark(), "bleu = widgets sombres");
    assert!(h.app.st.borrow().dark, "jeux du terminal en variante sombre");
    theme_live_cancel_apply(&h);
    color_edit(&h);
    prefs_about_link(&h);
    animations_setting(&h);
    reopen_during_closing(&h);
    closing_keeps_content(&h);
    theme_edit_hidden_notice(&h);
    hello_settings(&h);
}

/// 2026-12-13 (retour de test : « je ne comprends pas ») : avis quand le thème
/// dont on modifie les couleurs n'est pas celui affiché ; jamais à l'ouverture
/// (le thème modifié suit le thème affiché), effacé à la fermeture.
fn theme_edit_hidden_notice(h: &Harness) {
    h.app.prefs_open();
    h.pump(30);
    let shown = h.ui.get_prefs_theme_edit();
    assert!(!h.ui.get_prefs_theme_edit_hidden(), "ouverture : thème affiché");
    h.ui.set_prefs_theme_edit((shown + 1) % 3);
    h.app.theme_edit_changed();
    h.pump(10);
    assert!(h.ui.get_prefs_theme_edit_hidden(), "autre thème : avis");
    h.ui.set_prefs_theme_edit(shown);
    h.app.theme_edit_changed();
    h.pump(10);
    assert!(!h.ui.get_prefs_theme_edit_hidden());
    h.ui.set_prefs_theme_edit((shown + 2) % 3);
    h.app.theme_edit_changed();
    h.app.prefs_cancel();
    assert!(h.wait_for(5000, || !h.ui.get_prefs_theme_edit_hidden()), "effacé à la fermeture");
}

/// 7.1.1 : « Animer l'ouverture et la fermeture… » : activé par défaut, appliqué EN DIRECT
/// (global `Theme.animations`), « Annuler » rétablit, « Appliquer » enregistre,
/// « Réinitialiser l'apparence de l'interface » réactive ; les cadres
/// s'ouvrent et se ferment normalement dans les deux cas.
fn animations_setting(h: &Harness) {
    let t = h.ui.global::<Theme>();
    assert!(t.get_animations(), "activées par défaut");
    h.app.prefs_open();
    h.pump(30);
    assert!(h.ui.get_prefs_ui_animations());
    h.ui.set_prefs_ui_animations(false);
    h.app.appearance_preview();
    h.pump(10);
    assert!(!t.get_animations(), "aperçu immédiat");
    h.app.prefs_cancel();
    h.pump(30);
    assert!(t.get_animations(), "annulé");
    assert!(h.app.settings_snapshot().ui_animations);

    h.app.prefs_open();
    h.pump(30);
    h.ui.set_prefs_ui_animations(false);
    h.app.appearance_preview();
    h.app.prefs_apply();
    h.pump(30);
    assert!(!h.app.settings_snapshot().ui_animations, "enregistré");
    assert!(!t.get_animations());
    // Désactivées : les Réglages se rouvrent normalement, case décochée.
    h.app.prefs_open();
    h.pump(10);
    assert!(h.ui.get_prefs_visible());
    assert!(!h.ui.get_prefs_ui_animations(), "case décochée à la réouverture");
    h.app.appearance_reset_ui();
    h.pump(10);
    assert!(h.ui.get_prefs_ui_animations(), "réinitialisation : réactivées");
    assert!(t.get_animations());
    h.app.prefs_apply();
    h.pump(30);
    assert!(!h.ui.get_prefs_visible());
    assert!(h.app.settings_snapshot().ui_animations);
}

/// 7.1.1 (fermeture « Miroir », retour de CI du 2026-12-13) : Réglages rouverts
/// PENDANT les 100 ms de leur fermeture : instance NEUVE, donc la page Sécurité
/// relance son bilan (une seule fois). Avant le correctif, l'instance en cours de
/// fermeture était reprise : bilan jamais relancé (`v61_ui_state` rouge en x64).
fn reopen_during_closing(h: &Harness) {
    let runs = || h.app.st.borrow().security.runs;
    let tab = h.ui.get_prefs_tab();
    assert!(h.ui.global::<Theme>().get_animations(), "fermeture animée active");
    h.ui.set_prefs_tab(TAB_SECURITY);
    h.app.prefs_open();
    assert!(h.wait_for(5000, || h.ui.get_prefs_sec_has_score()), "bilan à l'ouverture");
    let r0 = runs();
    h.app.prefs_cancel();
    h.pump(20);
    assert!(!h.ui.get_prefs_visible());
    h.app.prefs_open();
    assert!(
        h.wait_for(5000, || runs() > r0 && h.ui.get_prefs_sec_has_score()),
        "rouverts pendant la fermeture : bilan relancé"
    );
    // 7.1.3 : attente FIXE voulue : vérifie que RIEN n'arrive pendant ce délai (une attente sur condition n'a rien à attendre).
    h.pump(150);
    assert_eq!(runs(), r0 + 1, "une seule instance créée à la réouverture");
    h.app.prefs_cancel();
    h.pump(150);
    h.ui.set_prefs_tab(tab);
}

/// 7.1.1 (retour de test : clignotement à la fermeture) : la copie qui se ferme
/// garde son contenu (vidé JUSTE APRÈS l'animation), une réouverture n'est jamais
/// vidée par une fermeture précédente, le verrouillage vide tout sur-le-champ,
/// sans animation le vidage est immédiat.
fn closing_keeps_content(h: &Harness) {
    let t = h.ui.global::<Theme>();
    assert!(t.get_animations());
    // Palette : lignes gardées pendant la fermeture, vidées après.
    h.app.palette_open();
    h.pump(30);
    let n = h.ui.get_palette_rows().row_count();
    assert!(n > 0);
    h.app.palette_close();
    assert!(!h.ui.get_palette_visible());
    assert_eq!(h.ui.get_palette_rows().row_count(), n, "contenu gardé pendant la fermeture");
    assert_ne!(h.app.tidy_pending(), 0);
    assert!(
        h.wait_for(5000, || h.ui.get_palette_rows().row_count() == 0 && h.app.tidy_pending() == 0),
        "vidé après la fermeture"
    );
    // Réglages rouverts pendant la fermeture : listes NEUVES, jamais vidées.
    h.app.prefs_open();
    h.pump(30);
    assert_eq!(h.ui.get_prefs_theme_rows().row_count(), 6);
    h.app.prefs_cancel();
    assert_eq!(h.ui.get_prefs_theme_rows().row_count(), 6, "gardées pendant la fermeture");
    h.pump(20);
    h.app.prefs_open();
    h.pump(200);
    assert!(h.ui.get_prefs_visible());
    assert_eq!(h.ui.get_prefs_theme_rows().row_count(), 6, "réouverture non vidée");
    assert_eq!(h.app.tidy_pending(), 0);
    h.app.prefs_cancel();
    assert!(h.wait_for(5000, || h.ui.get_prefs_theme_rows().row_count() == 0), "vidé après la fermeture");
    // Verrouillage pendant une fermeture : tout vidé sur-le-champ.
    h.app.palette_open();
    h.pump(30);
    h.app.palette_close();
    h.app.lock_now();
    assert_eq!(h.ui.get_palette_rows().row_count(), 0, "vidé au verrouillage");
    assert_eq!(h.app.tidy_pending(), 0);
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()), "déverrouillage attendu");
    // Sans animation : vidage immédiat.
    t.set_animations(false);
    h.app.palette_open();
    h.pump(30);
    h.app.palette_close();
    assert_eq!(h.ui.get_palette_rows().row_count(), 0, "sans animation : immédiat");
    assert_eq!(h.app.tidy_pending(), 0);
    t.set_animations(true);
    h.pump(50);
}

/// 7.1.1 : version en bas de la navigation des Réglages ; le lien ouvre
/// « À propos » PAR-DESSUS les Réglages, dont la saisie en cours est gardée ;
/// refusé Réglages fermés.
fn prefs_about_link(h: &Harness) {
    h.app.prefs_open();
    h.pump(30);
    let v = h.ui.get_prefs_version().to_string();
    assert!(v.ends_with(env!("CARGO_PKG_VERSION")), "version affichée : {v}");
    h.ui.set_prefs_hello_grace(3);
    h.ui.invoke_prefs_about();
    h.pump(30);
    assert!(h.ui.get_dialog_visible(), "« À propos » ouvert");
    assert_eq!(h.ui.get_dialog_title(), sshclient_app::i18n::app::about_title());
    assert!(h.ui.get_prefs_visible(), "Réglages toujours ouverts dessous");
    h.app.dialog_button(0);
    h.pump(30);
    assert!(!h.ui.get_dialog_visible());
    assert!(h.ui.get_prefs_visible());
    assert_eq!(h.ui.get_prefs_hello_grace(), 3, "saisie en cours gardée");
    h.app.prefs_cancel();
    h.pump(30);
    // Réglages fermés : le lien n'ouvre rien.
    h.app.prefs_about();
    h.pump(30);
    assert!(!h.ui.get_dialog_visible(), "rien hors des Réglages");
}

/// Thème : aperçu EN DIRECT, « Annuler » rétablit, « Système » suit Windows,
/// rang hostile → « Système ».
fn theme_live_cancel_apply(h: &Harness) {
    let t = h.ui.global::<Theme>();
    h.app.prefs_open();
    h.pump(30);
    assert_eq!(h.ui.get_prefs_ui_theme(), 3);
    assert_eq!(h.ui.get_prefs_theme_edit(), 2, "thème modifié = thème affiché");
    let rows = h.ui.get_prefs_theme_rows();
    assert_eq!(rows.row_count(), 6);
    assert_eq!(rows.row_data(4).unwrap().hex, "#0064FF");
    h.ui.set_prefs_ui_theme(1);
    h.app.appearance_preview();
    h.pump(30);
    assert_eq!(t.get_bg(), c(0xf3f3f3), "aperçu : clair");
    assert!(!h.ui.get_dark());
    assert_eq!(h.ui.get_prefs_theme_edit(), 0, "le thème modifié suit le choix");
    h.app.prefs_cancel();
    h.pump(30);
    assert_eq!(t.get_bg(), c(0x0b1a33), "annulé");
    assert_eq!(h.app.settings_snapshot().ui_theme, "blue");
    assert!(
        h.wait_for(5000, || h.ui.get_prefs_theme_rows().row_count() == 0),
        "champs vidés après la fermeture"
    );

    h.app.prefs_open();
    h.pump(30);
    h.ui.set_prefs_ui_theme(0);
    h.app.appearance_preview();
    h.app.prefs_apply();
    h.pump(30);
    assert_eq!(h.app.settings_snapshot().ui_theme, "system");
    assert_eq!(t.get_bg(), c(0xf3f3f3), "Système + Windows clair");
    h.app.apply_theme(true);
    h.pump(30);
    assert_eq!(t.get_bg(), c(0x1c1c1c), "Windows passe en sombre : suivi");
    assert!(h.ui.get_dark());
    h.app.apply_theme(false);
    h.pump(30);
    assert_eq!(t.get_bg(), c(0xf3f3f3));

    for bad in [-1, 4, 99, i32::MIN, i32::MAX] {
        h.app.prefs_open();
        h.pump(10);
        h.ui.set_prefs_ui_theme(2);
        h.app.appearance_preview();
        h.ui.set_prefs_ui_theme(bad);
        h.app.appearance_preview();
        h.app.prefs_apply();
        h.pump(10);
        assert_eq!(h.app.settings_snapshot().ui_theme, "system", "{bad}");
        assert_eq!(t.get_bg(), c(0xf3f3f3), "{bad}");
    }
}

/// Couleurs : saisie valide appliquée en direct ; mal formée, illisible ou
/// rang hostile refusés sans effet ; « Annuler », thème non affiché,
/// « Couleurs d'origine », « Réinitialiser l'apparence de l'interface ».
fn color_edit(h: &Harness) {
    let t = h.ui.global::<Theme>();
    h.app.prefs_open();
    h.pump(30);
    assert_eq!(h.ui.get_prefs_theme_edit(), 0, "clair affiché");
    h.app.theme_color_edited(4, " #0064ff ");
    h.pump(30);
    assert_eq!(t.get_accent(), c(0x0064ff), "aperçu immédiat");
    assert_eq!(t.get_accent_text(), c(0xffffff), "texte sur l'accent déduit");
    assert_eq!(t.get_hover(), c(0xebebeb), "couleur sans rapport : d'origine");
    assert_eq!(h.ui.get_prefs_theme_rows().row_data(4).unwrap().swatch, c(0x0064ff));
    assert!(h.ui.get_prefs_theme_error().is_empty());
    let huge = "f".repeat(10_000);
    for bad in ["", "#12345", "0x0064ff", "#GGGGGG", "#0064ff0", "#\u{202E}0064ff", huge.as_str()] {
        h.app.theme_color_edited(4, bad);
        assert!(!h.ui.get_prefs_theme_error().is_empty(), "{:?}", bad.get(..20));
        assert_eq!(t.get_accent(), c(0x0064ff), "rien changé");
    }
    // 7.1.5 (relecture R2-12) : corriger un champ n'efface pas le message d'un autre.
    h.app.theme_color_edited(3, "#1b1b1b");
    assert!(!h.ui.get_prefs_theme_error().is_empty(), "accent encore mal formé");
    h.app.theme_color_edited(3, "#f3f3f3");
    assert!(!h.ui.get_prefs_theme_error().is_empty(), "texte illisible refusé");
    h.app.theme_color_edited(4, "#0064ff");
    assert!(!h.ui.get_prefs_theme_error().is_empty(), "texte encore illisible");
    h.app.theme_color_edited(3, "#1b1b1b");
    assert!(h.ui.get_prefs_theme_error().is_empty(), "tout est corrigé");
    assert_eq!(t.get_text(), c(0x1b1b1b));
    for bad in [-1, 6, 99, i32::MIN, i32::MAX] {
        h.app.theme_color_edited(bad, "#ff0000");
    }
    assert_eq!(t.get_bg(), c(0xf3f3f3), "rang hostile ignoré");
    h.app.prefs_cancel();
    h.pump(30);
    assert_eq!(t.get_accent(), c(0x005fb8), "annulé : couleurs d'origine");
    assert_eq!(h.app.settings_snapshot().ui_colors_light, "");

    // Bleu modifié depuis le thème clair : enregistré, affichage inchangé.
    h.app.prefs_open();
    h.pump(30);
    h.ui.set_prefs_theme_edit(2);
    h.app.theme_edit_changed();
    h.pump(10);
    assert_eq!(h.ui.get_prefs_theme_rows().row_data(0).unwrap().hex, "#0B1A33");
    h.app.theme_color_edited(0, "#000000");
    assert_eq!(t.get_bg(), c(0xf3f3f3), "thème non affiché : inchangé");
    h.app.prefs_apply();
    h.pump(30);
    assert_eq!(h.app.settings_snapshot().ui_colors_blue, "000000 12264a 23407a ffffff 0064ff 1d4fa8");
    // Rang hostile du thème modifié : clair.
    h.app.prefs_open();
    h.pump(30);
    h.ui.set_prefs_theme_edit(-7);
    h.app.theme_edit_changed();
    assert_eq!(h.ui.get_prefs_theme_edit(), 0);
    h.ui.set_prefs_theme_edit(2);
    h.app.theme_edit_changed();
    h.app.theme_colors_reset();
    h.pump(10);
    assert_eq!(h.ui.get_prefs_theme_rows().row_data(0).unwrap().hex, "#0B1A33", "origine");
    h.app.prefs_apply();
    h.pump(30);
    assert_eq!(h.app.settings_snapshot().ui_colors_blue, "", "couleurs d'origine");

    // « Réinitialiser l'apparence de l'interface » : thème « Système », origine.
    h.app.prefs_open();
    h.pump(30);
    h.ui.set_prefs_ui_theme(2);
    h.app.appearance_preview();
    h.app.theme_color_edited(4, "#ff8800");
    h.app.appearance_reset_ui();
    h.app.prefs_apply();
    h.pump(30);
    let s = h.app.settings_snapshot();
    assert_eq!((s.ui_theme.as_str(), s.ui_colors_dark.as_str()), ("system", ""));
    assert_eq!(t.get_bg(), c(0xf3f3f3));
}

/// Windows Hello à la connexion : réglages lus, appliqués, annulés, bornés ;
/// vérification datée au déverrouillage et oubliée au verrouillage.
fn hello_settings(h: &Harness) {
    assert!(h.app.st.borrow().hello_verified_at.is_some(), "ouverture = vérification");
    h.app.prefs_open();
    h.pump(30);
    assert!(h.ui.get_prefs_hello_each());
    assert_eq!(h.ui.get_prefs_hello_grace(), 0);
    h.ui.set_prefs_hello_grace(2);
    h.app.prefs_apply();
    h.pump(30);
    let s = h.app.settings_snapshot();
    assert_eq!((s.hello_each_connection, s.hello_grace_min), (true, 15));
    h.app.prefs_open();
    h.pump(30);
    assert_eq!(h.ui.get_prefs_hello_grace(), 2, "relu");
    h.ui.set_prefs_hello_each(false);
    h.ui.set_prefs_hello_grace(99);
    h.app.prefs_apply();
    h.pump(30);
    let s = h.app.settings_snapshot();
    assert_eq!((s.hello_each_connection, s.hello_grace_min), (false, 0), "rang hostile → aucun délai");
    h.app.prefs_open();
    h.pump(30);
    assert!(!h.ui.get_prefs_hello_each());
    h.ui.set_prefs_hello_each(true);
    h.app.prefs_cancel();
    h.pump(30);
    assert!(!h.app.settings_snapshot().hello_each_connection, "annulé");
    h.app.lock_now();
    h.pump(30);
    assert!(h.app.st.borrow().hello_verified_at.is_none(), "verrouillage : délai oublié");
}
