//! 7.1.5 : mot de passe Windows préféré, appareil SANS Windows Hello ; et passphrase
//! d'une clé créée. Interface RÉELLE (UI Slint + contrôleur) en headless, clés et
//! coffre dans le bac à sable du banc. Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use sshclient_app::settings::Settings;
use sshclient_core::access::PassphraseSource;
use sshclient_core::ports::fake::ScriptedAuthenticator;
use sshclient_core::ports::{PasswordOutcome, VerifyOutcome};

/// Crée une clé pour la session « demo » en demandant d'enregistrer sa passphrase ;
/// rend le texte affiché et si la passphrase est dans le coffre.
fn create_key(h: &Harness, name: &str) -> (String, bool) {
    h.ui.set_selected_session(0);
    h.app.keygen_open();
    assert_eq!(h.ui.get_kg_session(), "demo");
    h.ui.set_kg_name(name.into());
    h.ui.set_kg_comment("user@example.com".into());
    h.ui.set_kg_pass1("phrase-de-test".into());
    h.ui.set_kg_pass2("phrase-de-test".into());
    h.ui.set_kg_set_identity(true);
    h.ui.set_kg_store_pass(true);
    h.app.keygen_generate();
    assert!(h.wait_for(30_000, || !h.ui.get_kg_busy()), "clé créée");
    assert_eq!(h.ui.get_kg_error(), "");
    assert!(h.wait_for(3000, || h.ui.get_dialog_visible()));
    let text = h.ui.get_dialog_text().to_string();
    h.app.dialog_button(0);
    h.pump(300);
    let path = h.app.ctx.ssh_dir.join(name).to_string_lossy().replace('\\', "/");
    (text, h.app.ctx.vault.as_ref().available(&path))
}

#[test]
fn v715_ui_state_password_only() {
    let auth = ScriptedAuthenticator::new(
        vec![VerifyOutcome::Unavailable],
        vec![
            PasswordOutcome::Cancelled,
            PasswordOutcome::Valid,
            PasswordOutcome::Failed("raison de test".into()),
            PasswordOutcome::Valid,
        ],
    );
    // Compte connu avec un mot de passe : pas de vérification d'office (7.1.2).
    let settings =
        Settings { verify_password_first: true, windows_account_blank: Some(false), ..Settings::default() };
    let h = Harness::locked("ui-state-v715-password-only", settings, auth);

    // Boîte annulée : aucun bouton Hello (mode 2).
    assert!(h.wait_for(5000, || h.ui.get_lock_mode() == 2 && !h.ui.get_lock_busy()), "Hello jamais proposé");
    assert!(!h.ui.get_unlocked() && h.ui.get_lock_password_allowed());
    assert!(!h.ui.get_lock_message().contains("Hello"), "{}", h.ui.get_lock_message());
    // Bonne réponse : ouvert, puis présence de Hello relue pour le reverrouillage.
    h.app.st.borrow_mut().hello_absent = false;
    h.app.lock_password();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()), "ouvert par le mot de passe");
    assert!(h.wait_for(5000, || h.app.st.borrow().hello_absent), "absence de Hello retenue");

    // Clé créée : vérification impossible → rien d'enregistré, raison affichée.
    let (text, stored) = create_key(&h, "id_refusee");
    assert!(!stored && text.contains("raison de test"), "{text}");
    // Mot de passe Windows vérifié → enregistrée.
    let (text, stored) = create_key(&h, "id_acceptee");
    assert!(stored, "{text}");

    h.app.lock_now();
    assert_eq!(h.ui.get_lock_mode(), 2, "reverrouillage sans bouton Hello");
}
