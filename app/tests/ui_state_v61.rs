//! V6.1 — Réglages en onglets et onglet « Sécurité » : état de l'interface
//! RÉELLE (UI Slint + contrôleur) en headless, bac à sable. Un seul banc par
//! processus (plateforme Slint globale).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, Model, SharedString};
use sshclient_app::prefs_tabs::{
    TAB_CONNECTION, TAB_CONSOLE_APPEARANCE, TAB_CONSOLE_BEHAVIOUR, TAB_SECURITY, TAB_UI_APPEARANCE,
    TAB_UI_GENERAL,
};

#[test]
fn v61_ui_state() {
    let h = Harness::new("ui-state-v61");
    tabs_keyboard_values_kept_and_terminal_untouched(&h);
    security_computed_only_when_tab_open(&h);
    security_with_sandbox_keys(&h);
    connection_tab_filled_only_when_open(&h);
}

fn key_of(k: Key) -> SharedString {
    SharedString::from(k)
}

/// Combinaison réelle : modificateurs appuyés, touche, puis relâchés.
fn chord(h: &Harness, mods: &[Key], text: impl Into<SharedString>) {
    let w = h.ui.window();
    for m in mods {
        w.dispatch_event(WindowEvent::KeyPressed { text: key_of(*m) });
    }
    let text: SharedString = text.into();
    w.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    w.dispatch_event(WindowEvent::KeyReleased { text });
    for m in mods.iter().rev() {
        w.dispatch_event(WindowEvent::KeyReleased { text: key_of(*m) });
    }
    h.pump(40);
}

fn runs(h: &Harness) -> u64 {
    h.app.st.borrow().security.runs
}

fn active_term_tab(h: &Harness) -> Option<u64> {
    h.app.st.borrow().groups[0].active
}

/// Ctrl+Tab / Ctrl+Maj+Tab changent l'onglet des RÉGLAGES, jamais l'onglet de
/// terminal (témoin : hors Réglages, Ctrl+Tab change bien l'onglet de
/// terminal) ; valeurs saisies et copie d'apparence gardées d'un onglet à
/// l'autre ; Annuler vaut pour tous les onglets ; onglet mémorisé.
fn tabs_keyboard_values_kept_and_terminal_untouched(h: &Harness) {
    // Deux onglets de terminal factices dans le groupe actif (ordre seulement).
    {
        let mut st = h.app.st.borrow_mut();
        st.groups[0].order = vec![101, 102];
        st.groups[0].active = Some(101);
        st.active_group = 0;
    }
    // Témoin : sans fenêtre modale, le gestionnaire global (celui de la
    // fenêtre principale) passe au terminal suivant / précédent.
    assert!(h.app.global_key("\t", true, false, false, false));
    assert_eq!(active_term_tab(h), Some(102), "témoin : Ctrl+Tab hors Réglages");
    assert!(h.app.global_key("\t", true, false, true, false));
    assert_eq!(active_term_tab(h), Some(101), "témoin : Ctrl+Maj+Tab hors Réglages");

    h.app.prefs_open();
    h.pump(60);
    assert!(h.ui.get_prefs_visible());
    assert_eq!(h.ui.get_prefs_tab(), TAB_UI_GENERAL);
    let before_runs = runs(h);
    chord(h, &[Key::Control], key_of(Key::Tab));
    assert_eq!(h.ui.get_prefs_tab(), TAB_UI_APPEARANCE);
    chord(h, &[Key::Control], key_of(Key::Tab));
    assert_eq!(h.ui.get_prefs_tab(), TAB_CONSOLE_APPEARANCE);
    chord(h, &[Key::Control, Key::Shift], key_of(Key::Tab));
    assert_eq!(h.ui.get_prefs_tab(), TAB_UI_APPEARANCE);
    // Forme Maj+Tab = Backtab (winit) avec Ctrl.
    chord(h, &[Key::Control], key_of(Key::Backtab));
    assert_eq!(h.ui.get_prefs_tab(), TAB_UI_GENERAL);
    // Bouclage : précédent depuis Général = Connexion SSH (7.1.3), puis Protection locale.
    chord(h, &[Key::Control, Key::Shift], key_of(Key::Tab));
    assert_eq!(h.ui.get_prefs_tab(), TAB_CONNECTION);
    chord(h, &[Key::Control, Key::Shift], key_of(Key::Tab));
    assert_eq!(h.ui.get_prefs_tab(), TAB_SECURITY);
    chord(h, &[Key::Control], key_of(Key::Tab));
    assert_eq!(h.ui.get_prefs_tab(), TAB_CONNECTION);
    chord(h, &[Key::Control], key_of(Key::Tab));
    assert_eq!(h.ui.get_prefs_tab(), TAB_UI_GENERAL);
    assert_eq!(active_term_tab(h), Some(101), "jamais l'onglet de terminal sous les Réglages");
    // Même si la touche atteignait le gestionnaire global : consommée sans effet.
    assert!(h.app.global_key("\t", true, false, false, false));
    assert_eq!(active_term_tab(h), Some(101));
    assert!(h.ui.get_prefs_visible(), "les Réglages restent ouverts");
    assert!(runs(h) > before_runs, "le passage par Sécurité a construit la page (calcul)");

    // Valeurs saisies dans un onglet, aperçu d'apparence dans un autre : gardés.
    h.ui.set_prefs_tab(TAB_CONSOLE_BEHAVIOUR);
    h.pump(40);
    h.ui.set_prefs_scrollback(7000);
    h.ui.set_prefs_tab(TAB_CONSOLE_APPEARANCE);
    h.pump(40);
    h.ui.set_prefs_scheme(i32::try_from(sshclient_core::schemes::index_of("campbell")).unwrap());
    h.app.appearance_preview();
    h.ui.set_prefs_tab(TAB_UI_GENERAL);
    h.pump(40);
    h.ui.set_prefs_tab(TAB_CONSOLE_BEHAVIOUR);
    h.pump(40);
    assert_eq!(h.ui.get_prefs_scrollback(), 7000, "saisie gardée au changement d'onglet");
    assert!(h.app.st.borrow().appearance_before.is_some(), "copie d'ouverture gardée");
    assert_eq!(h.app.settings_snapshot().term_scheme, "campbell", "aperçu en direct gardé");
    // Annuler : tous les onglets (scrollback non appliqué, apparence rétablie).
    h.key(key_of(Key::Escape));
    assert!(!h.ui.get_prefs_visible());
    let s = h.app.settings_snapshot();
    assert_eq!((s.scrollback, s.term_scheme.as_str()), (2000, "sentier"));
    // Onglet mémorisé pour la session : réouverture sur « Console · Comportement ».
    h.app.prefs_open();
    h.pump(60);
    assert_eq!(h.ui.get_prefs_tab(), TAB_CONSOLE_BEHAVIOUR);
    // Appliquer : vaut aussi pour un onglet non affiché.
    h.ui.set_prefs_autolock(20);
    h.app.prefs_apply();
    h.pump(30);
    assert_eq!(h.app.settings_snapshot().autolock_min, 20);
    // Valeur d'onglet hostile : aucune page, aucune panique ; puis Général.
    h.app.prefs_open();
    h.pump(30);
    h.ui.set_prefs_tab(99);
    h.pump(30);
    h.ui.set_prefs_tab(TAB_UI_GENERAL);
    h.pump(30);
    h.app.prefs_cancel();
    h.pump(30);
    let mut st = h.app.st.borrow_mut();
    st.groups[0].order.clear();
    st.groups[0].active = None;
}

/// Aucun calcul tant que l'onglet Sécurité n'est pas ouvert ; calcul à son
/// ouverture et sur « Recalculer » ; résultats vidés en le quittant, à la
/// fermeture des Réglages et au verrouillage.
fn security_computed_only_when_tab_open(h: &Harness) {
    let r0 = runs(h);
    h.app.prefs_open();
    h.pump(60);
    for t in
        [TAB_UI_GENERAL, TAB_UI_APPEARANCE, TAB_CONSOLE_APPEARANCE, TAB_CONSOLE_BEHAVIOUR, TAB_UI_GENERAL]
    {
        h.ui.set_prefs_tab(t);
        h.pump(40);
    }
    assert_eq!(runs(h), r0, "aucun calcul hors de l'onglet Sécurité");
    assert_eq!(h.ui.get_prefs_sec_findings().row_count(), 0);
    h.ui.set_prefs_tab(TAB_SECURITY);
    assert!(h.wait_for(5000, || h.ui.get_prefs_sec_findings().row_count() == 10), "bilan affiché");
    assert_eq!(runs(h), r0 + 1, "un calcul à l'ouverture de l'onglet");
    assert!(!h.ui.get_prefs_sec_busy());
    // Recalculer.
    h.app.security_open();
    assert!(h.wait_for(5000, || !h.ui.get_prefs_sec_busy()));
    assert_eq!(runs(h), r0 + 2);
    // Quitter l'onglet : vidé.
    h.ui.set_prefs_tab(TAB_UI_GENERAL);
    h.pump(40);
    assert_eq!(h.ui.get_prefs_sec_findings().row_count(), 0);
    assert!(!h.ui.get_prefs_sec_has_score());
    // Rouvert puis Réglages fermés : vidé ; aucun calcul pendant la fermeture.
    h.ui.set_prefs_tab(TAB_SECURITY);
    assert!(h.wait_for(5000, || h.ui.get_prefs_sec_findings().row_count() == 10));
    h.app.prefs_cancel();
    // 7.1.1 : vidé juste après la fermeture animée (`closing`). 7.1.2 : attente
    // jusqu'au vidage (bornée à 5 s) au lieu de 200 ms fixes : sur un runner chargé,
    // une itération de rendu lente laissait passer le minuteur de 120 ms.
    assert!(
        h.wait_for(5000, || h.ui.get_prefs_sec_findings().row_count() == 0),
        "bilan vidé après la fermeture des Réglages"
    );
    let r1 = runs(h);
    h.pump(300);
    assert_eq!(runs(h), r1, "aucun calcul Réglages fermés");
    // Verrouillage avec l'onglet ouvert : vidé ; recalculé au déverrouillage
    // (page reconstruite), jamais pendant le verrouillage.
    h.app.prefs_open();
    assert!(h.wait_for(5000, || h.ui.get_prefs_sec_findings().row_count() == 10));
    h.app.lock_now();
    h.pump(60);
    assert_eq!(h.ui.get_prefs_sec_findings().row_count(), 0, "vidé au verrouillage");
    let r2 = runs(h);
    h.pump(200);
    assert_eq!(runs(h), r2);
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()), "déverrouillage attendu");
    assert!(h.wait_for(5000, || h.ui.get_prefs_sec_findings().row_count() == 10));
    h.app.prefs_cancel();
    h.pump(30);
}

fn finding(h: &Harness, title: &str) -> sshclient_app::ui::SecFinding {
    let m = h.ui.get_prefs_sec_findings();
    (0..m.row_count()).filter_map(|i| m.row_data(i)).find(|f| f.title == title).unwrap()
}

/// Clés du bac à sable : une RSA 2048 sans passphrase (clé par défaut
/// `id_rsa`), une RSA 2048 protégée (IdentityFile d'une session stricte),
/// une clé corrompue, une absente : plafond, noms sans chemin, non évalués.
fn security_with_sandbox_keys(h: &Harness) {
    // 7.1.1 (CI rouge du 2026-12-14) : Réglages fermés puis rouverts AUSSITÔT
    // (fermeture animée en cours, vidage en attente) : l'ancien bilan est vidé
    // AVANT le nouveau calcul, jamais affiché ni lu comme s'il était à jour.
    // Sans pompage entre les deux appels : scénario déterministe.
    h.ui.set_prefs_tab(TAB_SECURITY);
    h.app.prefs_open();
    assert!(h.wait_for(5000, || h.ui.get_prefs_sec_findings().row_count() == 10));
    h.app.prefs_cancel();
    assert_ne!(h.app.tidy_pending(), 0, "fermeture animée en cours");
    assert_eq!(h.ui.get_prefs_sec_findings().row_count(), 10, "gardé pendant la fermeture");
    h.app.prefs_open();
    assert_eq!(h.ui.get_prefs_sec_findings().row_count(), 0, "ancien bilan vidé à la réouverture");
    assert!(!h.ui.get_prefs_sec_has_score(), "ancien score vidé à la réouverture");
    assert_eq!(h.app.tidy_pending(), 0);
    h.app.prefs_cancel();
    h.pump(200);
    let ssh = h.app.ctx.ssh_dir.clone();
    // Clés créées comme Sentier les crée (DACL protégée « utilisateur seul ») :
    // leurs permissions ne dépendent pas de celles du bac à sable.
    let private = |p: &std::path::Path, text: &str| {
        sshclient_platform::secfile::create_private_file(p, text.as_bytes()).unwrap();
    };
    private(&ssh.join("id_rsa"), include_str!("../../core/tests/fixtures/rsa2048_openssh"));
    let enc = ssh.join("k_enc");
    private(&enc, include_str!("../../core/tests/fixtures/rsa2048_openssh_enc"));
    let bad = ssh.join("k_bad");
    std::fs::write(&bad, "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA!!\n-----END OPENSSH PRIVATE KEY-----\n")
        .unwrap();
    let config = format!(
        "Host demo\r\n    HostName 127.0.0.1\r\n    Port 1\r\n    User alice\r\n    IdentityAgent none\r\n\
         Host strict\r\n    HostName 127.0.0.1\r\n    Port 2\r\n    User alice\r\n    StrictHostKeyChecking yes\r\n\
         \x20   IdentityFile \"{}\"\r\n    IdentityFile \"{}\"\r\n    IdentityFile \"{}\"\r\n",
        enc.display(),
        bad.display(),
        ssh.join("absente").display()
    );
    std::fs::write(ssh.join("config"), config).unwrap();
    h.app.load_sessions();
    assert!(h.wait_for(5000, || h.app.st.borrow().sessions.len() == 2), "2 sessions");
    h.ui.set_prefs_autolock(0);
    h.ui.set_prefs_tab(TAB_SECURITY);
    h.app.prefs_open();
    // `prefs_open` remet le champ au réglage enregistré (20) : le bilan suit le champ affiché.
    assert!(h.wait_for(5000, || h.ui.get_prefs_sec_findings().row_count() == 10));
    assert!(h.ui.get_prefs_sec_has_score());
    let score = h.ui.get_prefs_sec_score();
    assert!(score <= 70, "plafond : {score}");
    assert!(!h.ui.get_prefs_sec_level().is_empty(), "niveau en texte");
    let fr = sshclient_core::display::lang() == sshclient_core::display::Lang::Fr;
    let k = finding(
        h,
        if fr { "Clés protégées par une phrase secrète" } else { "Keys protected by a passphrase" },
    );
    assert_eq!(k.kind, 1);
    assert!(k.detail.contains("id_rsa"), "{}", k.detail);
    assert!(!k.detail.contains(&*ssh.to_string_lossy()), "jamais de chemin complet : {}", k.detail);
    assert!(k.detail.contains('2'), "2 clés non évaluées (corrompue, absente) : {}", k.detail);
    assert!(k.points.starts_with("13 / 25"), "1 clé sur 2 protégée : {}", k.points);
    let t = finding(h, if fr { "Type des clés" } else { "Key types" });
    assert!(t.points.starts_with("0 / 10"), "RSA refusée : {}", t.points);
    let hk = finding(h, if fr { "Vérification des clés d'hôte" } else { "Host key checking" });
    assert!(hk.points.starts_with("11 / 15"), "1 session stricte sur 2 : {}", hk.points);
    let al = finding(h, if fr { "Verrouillage automatique" } else { "Auto-lock" });
    assert_eq!((al.kind, al.fix.as_str()), (1, "autolock"), "20 min : à améliorer, bouton « Régler »");
    // Le champ affiché est pris en compte au recalcul.
    h.ui.set_prefs_autolock(10);
    h.app.security_open();
    assert!(h.wait_for(5000, || !h.ui.get_prefs_sec_busy()));
    let al = finding(h, if fr { "Verrouillage automatique" } else { "Auto-lock" });
    assert_eq!((al.kind, al.fix.as_str()), (0, ""));
    // Score brut ≥ 71 quelles que soient les permissions des fichiers de
    // données du bac à sable (qui dépendent de la machine) : plafond à 70.
    assert_eq!(h.ui.get_prefs_sec_score(), 70);
    assert!(!h.ui.get_prefs_sec_cap().is_empty(), "plafond affiché");
    // Tri : gain possible décroissant (les non évalués à la fin).
    let m = h.ui.get_prefs_sec_findings();
    assert_eq!(m.row_data(0).unwrap().title, k.title, "le plus gros gain d'abord");
    h.app.prefs_cancel();
    h.pump(30);
}

/// 7.1.3 : onglet « Connexion SSH » : rempli à son ouverture seulement (sans
/// session : les 4 familles et leurs listes) ; vidé en le quittant, à la
/// fermeture des Réglages et au verrouillage ; détail de la barre d'état sans
/// session : aucun dialogue.
fn connection_tab_filled_only_when_open(h: &Harness) {
    h.app.prefs_open();
    h.pump(60);
    for t in [TAB_UI_GENERAL, TAB_SECURITY, TAB_CONSOLE_BEHAVIOUR] {
        h.ui.set_prefs_tab(t);
        h.pump(40);
        assert_eq!(h.ui.get_prefs_conn_groups().row_count(), 0, "rien hors de l'onglet");
    }
    h.ui.set_prefs_tab(TAB_CONNECTION);
    assert!(h.wait_for(5000, || h.ui.get_prefs_conn_groups().row_count() == 4), "4 familles");
    assert!(!h.ui.get_prefs_conn_summary().is_empty());
    let kex = h.ui.get_prefs_conn_groups().row_data(0).unwrap();
    assert!(kex.others.contains("mlkem768x25519-sha256"), "liste acceptée complète");
    assert_eq!(kex.kind, 2, "aucune session : aucun algorithme utilisé");
    h.ui.set_prefs_tab(TAB_UI_GENERAL);
    h.pump(40);
    assert_eq!(h.ui.get_prefs_conn_groups().row_count(), 0, "vidé en quittant l'onglet");
    assert!(h.ui.get_prefs_conn_summary().is_empty());
    h.ui.set_prefs_tab(TAB_CONNECTION);
    assert!(h.wait_for(5000, || h.ui.get_prefs_conn_groups().row_count() == 4));
    h.app.lock_now();
    h.pump(60);
    assert_eq!(h.ui.get_prefs_conn_groups().row_count(), 0, "vidé au verrouillage");
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()), "déverrouillage attendu");
    assert!(h.wait_for(5000, || h.ui.get_prefs_conn_groups().row_count() == 4), "relu au déverrouillage");
    h.app.prefs_cancel();
    assert!(h.wait_for(5000, || h.ui.get_prefs_conn_groups().row_count() == 0), "vidé après la fermeture");
    // Indicateur sans session vivante : aucun dialogue.
    h.app.status_segment("kex", 0.0, 0.0);
    h.pump(30);
    assert!(!h.ui.get_dialog_visible(), "aucun détail sans session");
    h.ui.set_prefs_tab(TAB_UI_GENERAL);
}
