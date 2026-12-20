//! 7.1.2 — écran de verrouillage d'un compte Windows SANS mot de passe, sur un
//! appareil sans Windows Hello : interface RÉELLE (UI Slint + contrôleur) en
//! headless. Un seul banc par processus (plateforme Slint unique).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::Model;
use sshclient_app::prefs_tabs::TAB_SECURITY;
use sshclient_app::settings::Settings;
use sshclient_core::ports::fake::ScriptedAuthenticator;
use sshclient_core::ports::{PasswordOutcome, VerifyOutcome};

/// Demandes de l'utilisateur (2026-12-17) : session sans mot de passe →
/// [Déverrouiller] à la place de [Mot de passe Windows], qui ne fait que
/// cette vérification ; Hello absent de l'appareil → jamais affiché ; conseil
/// une seule fois, gardé dans Réglages > Sécurité ; « Ouvrir en mode
/// verrouillé » jamais au reverrouillage.
#[test]
fn v712_ui_state_blank_account() {
    let auth = ScriptedAuthenticator::new(
        vec![VerifyOutcome::Unavailable],
        vec![PasswordOutcome::BlankAccount { hello_possible: false }],
    );
    let h = Harness::locked("ui-state-v712-blank", Settings::default(), auth);
    // Hello inutilisable, état inconnu : UNE vérification d'office → [Déverrouiller].
    assert!(h.wait_for(5000, || h.ui.get_lock_blank() && !h.ui.get_lock_busy()), "[Déverrouiller] attendu");
    assert!(!h.ui.get_unlocked(), "la vérification d'office n'ouvre rien");
    assert_eq!(h.ui.get_lock_mode(), 2, "aucun bouton Hello");
    assert!(!h.ui.get_lock_message().contains("Hello"), "{}", h.ui.get_lock_message());
    assert_eq!(h.app.settings_snapshot().windows_account_blank, Some(true), "état retenu");

    // [Déverrouiller] : ouvert ; conseil affiché une fois, sans Hello.
    h.app.lock_blank();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()), "ouvert");
    assert!(h.wait_for(3000, || h.ui.get_dialog_visible()), "conseil affiché");
    assert!(!h.ui.get_dialog_text().contains("Hello"), "{}", h.ui.get_dialog_text());
    h.app.dialog_button(0);
    h.pump(100);
    assert!(h.app.settings_snapshot().blank_account_warned, "affiché une seule fois");

    // Réglages > Sécurité : conseil permanent en tête.
    h.app.prefs_open();
    h.pump(60);
    h.ui.set_prefs_tab(TAB_SECURITY);
    assert!(h.wait_for(5000, || h.ui.get_prefs_sec_findings().row_count() > 0 && !h.ui.get_prefs_sec_busy()));
    let first = h.ui.get_prefs_sec_findings().row_data(0).unwrap();
    assert_eq!(first.title.as_str(), sshclient_app::i18n::lock::blank_account_title());
    h.app.prefs_cancel();
    h.pump(200);

    // Verrouiller : Hello jamais proposé, [Déverrouiller], pas de mode verrouillé
    // (`relock` : le bouton est masqué et le cœur le refuse).
    h.app.lock_now();
    assert!(!h.ui.get_unlocked());
    assert_eq!(h.ui.get_lock_mode(), 2, "reverrouillage sans bouton Hello");
    assert!(h.ui.get_lock_relock() && h.ui.get_lock_blank());
    h.app.lock_open_locked();
    assert!(!h.ui.get_unlocked(), "mode verrouillé refusé au reverrouillage");
    h.app.lock_blank();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()), "déverrouillé");
    // 7.1.3 : attente FIXE voulue : vérifie que RIEN n'arrive pendant ce délai (une attente sur condition n'a rien à attendre).
    h.pump(100);
    assert!(!h.ui.get_dialog_visible(), "conseil jamais répété");
}
