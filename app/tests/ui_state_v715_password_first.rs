//! 7.1.5 (demande de l'utilisateur) : « Vérification préférée » = mot de passe Windows :
//! interface RÉELLE (UI Slint + contrôleur) en headless. Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use sshclient_app::settings::Settings;
use sshclient_core::access::{FallbackChoice, FallbackPrompt, FirstCheck};
use sshclient_core::ports::fake::ScriptedAuthenticator;
use sshclient_core::ports::{PasswordOutcome, VerifyOutcome};

#[test]
fn v715_ui_state_password_first() {
    // Hello réussirait à chaque fois : toute ouverture non voulue le trahirait.
    let auth = ScriptedAuthenticator::new(
        vec![VerifyOutcome::Verified],
        vec![PasswordOutcome::Cancelled, PasswordOutcome::Valid, PasswordOutcome::Cancelled],
    );
    let settings = Settings { verify_password_first: true, ..Settings::default() };
    let h = Harness::locked("ui-state-v715-password-first", settings, auth);

    // Démarrage : la boîte s'ouvre d'office ; annulée : rien d'ouvert, Hello non lancé
    // mais proposé (présent sur l'appareil), mot de passe mis en avant.
    assert!(h.wait_for(5000, || h.ui.get_lock_mode() == 1 && !h.ui.get_lock_busy()));
    assert!(!h.ui.get_unlocked(), "Hello n'est jamais lancé d'office");
    assert!(h.ui.get_lock_password_first() && h.ui.get_lock_password_allowed());
    h.app.lock_password();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()), "ouvert par le mot de passe");

    // Reverrouillage : aucune boîte d'office (personne n'est peut-être devant l'écran).
    h.app.lock_now();
    h.pump(400);
    assert!(!h.ui.get_unlocked() && !h.ui.get_lock_busy());
    assert_eq!(h.ui.get_lock_mode(), 1);
    // Boîte annulée, puis Hello en secours.
    h.app.lock_password();
    assert!(h.wait_for(5000, || !h.ui.get_lock_busy()));
    assert!(!h.ui.get_unlocked());
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()), "Hello reste un secours");

    connection_dialog(&h);

    // Connexion : boîte directe, sauf pendant une frappe dans un terminal (le mot de
    // passe ne doit pas recevoir la suite d'une commande).
    assert_eq!(h.app.first_check(), FirstCheck::Password);
    h.app.st.borrow_mut().last_term_key = Some(std::time::Instant::now());
    assert_eq!(h.app.first_check(), FirstCheck::AskThenPassword);
    h.app.st.borrow_mut().last_term_key = None;

    // Réglages : relu, annulé, appliqué ; rang hostile → Hello d'abord.
    h.app.prefs_open();
    h.pump(30);
    assert_eq!(h.ui.get_prefs_verify_first(), 1);
    h.ui.set_prefs_verify_first(0);
    h.app.prefs_cancel();
    h.pump(30);
    assert!(h.app.settings_snapshot().verify_password_first, "annulé");
    for (index, want) in [(0, false), (1, true), (99, false), (-1, false)] {
        h.app.prefs_open();
        h.pump(30);
        h.ui.set_prefs_verify_first(index);
        h.app.prefs_apply();
        h.pump(30);
        assert_eq!(h.app.settings_snapshot().verify_password_first, want, "{index}");
    }
    assert_eq!(h.app.first_check(), FirstCheck::Hello);
    h.app.lock_now();
    assert!(!h.ui.get_lock_password_first(), "réglage suivi au verrouillage suivant");
}

/// Dialogue de la connexion, boîte du mot de passe annulée : quatre boutons, dans
/// l'ordre des choix, et le dernier tient dans la carte (560 px).
fn connection_dialog(h: &Harness) {
    use FallbackChoice::{Cancel, WindowsHello, WindowsPassword, WithoutStored};
    let open = |hello_offered: bool| {
        let (tx, rx) = std::sync::mpsc::channel();
        let message = "annulée".to_owned();
        let p = FallbackPrompt { message, password_allowed: true, blank_refused: false, hello_offered };
        h.app.fallback_dialog(0, p, tx);
        h.pump(300);
        assert!(h.ui.get_dialog_visible());
        rx
    };
    for (i, want) in [WindowsPassword, WindowsHello, WithoutStored, Cancel].into_iter().enumerate() {
        let rx = open(true);
        let (w, height, px) = h.render_rgba();
        let at = |x: usize, y: usize| (px[y * w + x].red, px[y * w + x].green, px[y * w + x].blue);
        // Fond de la carte : blanc (thème clair) ; tout le reste est assombri.
        let left = (w - 560) / 2;
        let rows: Vec<usize> = (0..height).filter(|y| at(left + 8, *y) == (255, 255, 255)).collect();
        assert!(rows.len() > 80, "carte trouvée ({})", rows.len());
        // Marge droite (20 px) : du fond de la carte seulement, sur toute sa hauteur.
        for y in rows {
            for x in left + 546..left + 552 {
                assert_eq!(at(x, y), (255, 255, 255), "bouton hors de la carte en ({x}, {y})");
            }
        }
        h.app.dialog_button(i32::try_from(i).unwrap());
        h.pump(200);
        assert_eq!(rx.try_recv(), Ok(want));
    }
    // Sans Hello en secours : trois boutons, comme avant.
    let rx = open(false);
    h.app.dialog_button(1);
    h.pump(200);
    assert_eq!(rx.try_recv(), Ok(WithoutStored));
}
