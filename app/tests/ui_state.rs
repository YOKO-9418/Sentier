//! V4 — tests d'état de l'interface RÉELLE (UI Slint + contrôleur) en headless,
//! sans serveur : évènements clavier envoyés à la fenêtre, état du contrôleur
//! vérifié. Chaque test installe sa propre plateforme (contexte Slint par thread).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, SharedString};
use sshclient_app::controller::dialogs::DialogSpec;

fn two(first: &str, danger: bool) -> DialogSpec {
    DialogSpec {
        title: "Test".into(),
        text: "Texte".into(),
        danger,
        buttons: vec![first.into(), "Annuler".into()],
        ..DialogSpec::default()
    }
}

/// Un seul banc par processus (la plateforme Slint est globale) : sections en séquence.
#[test]
fn v4_ui_state() {
    let h = Harness::new("ui-state");
    dialog_enter_escape_safe_defaults(&h);
    keys_blocked_under_modal_and_escape_closes_frames(&h);
    side_panel_exclusive_non_modal_and_lock(&h);
    tabs_reorder_and_drop_other(&h);
    palette_keyboard_confirmation_and_lock(&h);
    menus_and_status_bar(&h);
}

/// V4 I : menus contextuels (raccourcis lus à l'ouverture, fonctions existantes,
/// fermés au verrouillage, jamais sous un dialogue) et segments de la barre d'état.
fn menus_and_status_bar(h: &Harness) {
    use slint::Model;
    use sshclient_core::shortcuts::{Combo, Command, Owner};
    let app = &h.app;
    let ui = &h.ui;
    let esc = SharedString::from(Key::Escape);
    let row = (0..i32::try_from(app.st.borrow().rows.len()).unwrap())
        .find(|i| app.session_at(*i).is_some_and(|s| s.alias == "demo"))
        .unwrap();

    // Raccourci assigné APRÈS le démarrage : lu à l'ouverture du menu.
    app.st
        .borrow_mut()
        .act
        .set_combo(Owner::Command(Command::Connect), Some(Combo::parse("Ctrl+F2").unwrap()));
    app.session_menu(row, 100.0, 200.0);
    h.pump(60);
    let entries = ui.get_ctx_menu_entries();
    assert!(entries.row_count() >= 10);
    let first = entries.row_data(0).unwrap();
    assert_eq!((first.label.as_str(), first.shortcut.as_str()), ("Terminal", "Ctrl+F2"));
    assert!(matches!(
        app.st.borrow().menu.target,
        Some(sshclient_app::controller::menu::MenuTarget::Session(ref a)) if a == "demo"
    ));
    // Échap : fermé, rien d'exécuté.
    h.key(esc.clone());
    assert!(!ui.get_dialog_visible());
    // Entrée « Détails » : la fonction existante (dialogue de détails).
    app.session_menu(row, 100.0, 200.0);
    h.pump(30);
    app.menu_activated("details");
    // Détails calculés en tâche de fond : attendre le dialogue (runner de la CI lent).
    assert!(h.wait_for(5000, || ui.get_dialog_visible()), "{}", ui.get_status_left());
    assert!(ui.get_dialog_title().contains("demo"));
    // Sous un dialogue : aucun menu.
    app.session_menu(row, 100.0, 200.0);
    assert!(app.st.borrow().menu.target.is_none());
    h.key(esc.clone());
    assert!(!ui.get_dialog_visible());

    // Bouton d'action : « Exécuter » passe par la confirmation exigée.
    let aid = app.st.borrow().act.actions.list.first().map(|a| a.id).unwrap();
    app.action_menu(i32::try_from(aid).unwrap(), 300.0, 600.0);
    h.pump(30);
    assert_eq!(ui.get_ctx_menu_entries().row_data(0).unwrap().label, sshclient_app::i18n::menu::run());
    app.menu_activated("run");
    h.pump(60);
    assert!(ui.get_dialog_visible(), "confirmation de l'action");
    h.key(esc.clone());
    assert!(app.st.borrow().act.running.is_empty());

    // Terminal absent : pas de menu (le clic irait au distant).
    assert!(!app.term_menu(0, false, 10.0, 10.0));

    // Barre d'état : segments sur évènement, masqués à zéro.
    app.status_segments_refresh();
    assert_eq!(ui.get_status_transfers(), "");
    assert_eq!(ui.get_status_actions(), "");
    assert_eq!(ui.get_status_autolock(), sshclient_app::i18n::statusbar::autolock(10));
    app.st.borrow_mut().act.running.push(tokio_util::sync::CancellationToken::new());
    app.status_segments_refresh();
    assert_eq!(ui.get_status_actions(), sshclient_app::i18n::statusbar::actions_running(1));
    // Segment « actions » : menu « Annuler les actions en cours ».
    app.status_segment("actions", 500.0, 690.0);
    h.pump(30);
    assert_eq!(
        ui.get_ctx_menu_entries().row_data(0).unwrap().label,
        sshclient_app::i18n::menu::cancel_running()
    );
    app.menu_activated("cancel");
    assert!(app.st.borrow().act.running.is_empty());
    assert_eq!(ui.get_status_actions(), "");
    // Segment « verrouillage » : Réglages ; « tunnels » : panneau.
    app.status_segment("autolock", 0.0, 0.0);
    h.pump(30);
    assert!(ui.get_prefs_visible());
    app.prefs_cancel();
    h.pump(30);
    app.status_segment("tunnels", 0.0, 0.0);
    assert!(ui.get_tunnels_visible());
    app.panel_close();

    // Verrouillage : menu fermé et vidé ; verrouillé, aucun menu.
    app.session_menu(row, 100.0, 200.0);
    h.pump(30);
    app.lock_now();
    h.pump(30);
    assert!(app.st.borrow().menu.target.is_none());
    assert_eq!(ui.get_ctx_menu_entries().row_count(), 0);
    app.session_menu(row, 100.0, 200.0);
    app.status_segment("tunnels", 0.0, 0.0);
    assert!(app.st.borrow().menu.target.is_none() && !ui.get_tunnels_visible());
    app.lock_hello();
    assert!(h.wait_for(5000, || ui.get_unlocked()));
    h.pump(60);
}

/// V4 G : palette : Ctrl+Maj+P, saisie et Entrée au clavier, exécution par les
/// fonctions existantes (une action confirmée affiche sa confirmation), fermée et
/// vidée au verrouillage, inutilisable verrouillée.
fn palette_keyboard_confirmation_and_lock(h: &Harness) {
    use slint::Model;
    let app = &h.app;
    let ui = &h.ui;
    let enter = SharedString::from(Key::Return);
    let esc = SharedString::from(Key::Escape);

    // Ctrl+Maj+P (raccourci fixe global) ouvre la palette.
    assert!(app.global_key("P", true, false, true, false));
    h.pump(60);
    assert!(ui.get_palette_visible());
    assert!(ui.get_palette_rows().row_count() > 0);
    // Sous la palette, aucune touche ne part au terminal.
    assert!(app.keys_blocked());
    // Saisie au clavier (champ focalisé) puis Entrée : « Réglages » s'ouvre.
    // V5.2 : requête et libellé dans la langue du banc.
    let (query, label) = match sshclient_core::display::lang() {
        sshclient_core::display::Lang::Fr => ("reglages", "Réglages"),
        sshclient_core::display::Lang::EnUs => ("settings", "Settings"),
    };
    for c in query.chars() {
        h.key(c.to_string());
    }
    assert_eq!(ui.get_palette_query(), query);
    assert_eq!(ui.get_palette_rows().row_data(0).unwrap().label, label);
    h.key(enter.clone());
    assert!(!ui.get_palette_visible());
    assert!(ui.get_prefs_visible(), "Réglages ouverts par la palette");
    h.key(esc.clone());
    assert!(!ui.get_prefs_visible());
    // Pas d'ouverture par-dessus une fenêtre modale.
    app.prefs_open();
    h.pump(30);
    app.palette_open();
    assert!(!ui.get_palette_visible());
    app.prefs_cancel();
    h.pump(30);

    // Action confirmée : la palette affiche la confirmation, rien n'est exécuté.
    {
        let mut st = app.st.borrow_mut();
        let a = sshclient_core::actions::Action {
            nom: "Redémarrer nginx".into(),
            session: "demo".into(),
            commande: "sudo systemctl restart nginx".into(),
            confirmer: true,
            ..sshclient_core::actions::Action::default()
        };
        st.act.actions.upsert(&a).unwrap();
    }
    app.palette_open();
    h.pump(30);
    // V5.2 : verbe de la palette dans la langue du banc.
    app.palette_query(match sshclient_core::display::lang() {
        sshclient_core::display::Lang::Fr => "executer nginx",
        sshclient_core::display::Lang::EnUs => "run nginx",
    });
    assert_eq!(ui.get_palette_rows().row_count(), 1);
    app.palette_run(0);
    h.pump(60);
    assert!(!ui.get_palette_visible());
    assert!(ui.get_dialog_visible(), "confirmation de l'action attendue");
    assert!(ui.get_dialog_title().contains("nginx"));
    h.key(esc.clone());
    assert!(!ui.get_dialog_visible());
    assert!(app.st.borrow().act.running.is_empty(), "aucune action lancée");

    // V4 J (revue) : 6 000 sessions : commandes et actions restent trouvables
    // (placées avant les sessions, construction bornée à 5 000 éléments).
    let saved = std::mem::take(&mut app.st.borrow_mut().sessions);
    app.st.borrow_mut().sessions = (0..6000)
        .map(|i| sshclient_core::ssh_config::Session { alias: format!("s{i:04}"), ..Default::default() })
        .collect();
    app.palette_open();
    h.pump(30);
    assert!(app.st.borrow().pal.items.len() <= sshclient_core::limits::MAX_PALETTE_ITEMS);
    let fr = sshclient_core::display::lang() == sshclient_core::display::Lang::Fr;
    app.palette_query(if fr { "generer une cle" } else { "generate ssh key" });
    let want = if fr { "Générer une clé SSH" } else { "Generate an SSH key" };
    assert_eq!(ui.get_palette_rows().row_data(0).unwrap().label, want);
    app.palette_query(if fr { "executer nginx" } else { "run nginx" });
    assert_eq!(ui.get_palette_rows().row_count(), 1);
    app.palette_close();
    app.st.borrow_mut().sessions = saved;

    // Échap ferme ; ↓/↑ bornés.
    app.palette_open();
    h.pump(60);
    for _ in 0..200 {
        h.ui.window().dispatch_event(WindowEvent::KeyPressed { text: Key::DownArrow.into() });
    }
    h.pump(30);
    let n = i32::try_from(ui.get_palette_rows().row_count()).unwrap();
    assert_eq!(ui.get_palette_selected(), n - 1);
    h.key(esc.clone());
    assert!(!ui.get_palette_visible());

    // Verrouillage : palette fermée, requête et éléments vidés.
    app.palette_open();
    h.pump(60);
    h.key("s");
    h.key("e");
    assert_eq!(ui.get_palette_query(), "se");
    app.lock_now();
    h.pump(30);
    assert!(!ui.get_palette_visible());
    assert_eq!(ui.get_palette_query(), "");
    assert_eq!(ui.get_palette_rows().row_count(), 0);
    assert!(app.st.borrow().pal.items.is_empty());
    // Verrouillée : ni ouverture (raccourci, menu), ni exécution par Entrée.
    assert!(app.global_key("P", true, false, true, false));
    app.palette_open();
    app.menu("palette");
    assert!(!ui.get_palette_visible());
    app.palette_run(0);
    h.key(enter);
    assert!(!ui.get_prefs_visible() && !ui.get_dialog_visible());
    app.lock_hello();
    assert!(h.wait_for(5000, || ui.get_unlocked()));
    h.pump(60);
    app.panel_close();
}

/// V4 F : réordonner et déposer sur l'autre groupe passent par la logique pure
/// (`taborder`) ; indices hors bornes sans effet ; groupe vidé → un seul groupe.
fn tabs_reorder_and_drop_other(h: &Harness) {
    let app = &h.app;
    {
        let mut st = app.st.borrow_mut();
        st.groups[0].order = vec![10, 11, 12];
        st.groups[0].active = Some(10);
    }
    app.tab_reorder(0, 0, 3);
    assert_eq!(app.st.borrow().groups[0].order, [11, 12, 10]);
    app.tab_reorder(0, 2, 0);
    assert_eq!(app.st.borrow().groups[0].order, [10, 11, 12]);
    for (f, t) in [(3, 0), (0, 4), (usize::MAX, 0), (1, usize::MAX)] {
        app.tab_reorder(0, f, t);
        assert_eq!(app.st.borrow().groups[0].order, [10, 11, 12], "hors bornes ({f}, {t})");
    }
    app.tab_reorder(5, 0, 1);
    // Dépôt sur l'autre groupe : « Déplacer vers l'autre groupe », côte à côte.
    app.tab_drop_other(0, 1, 0);
    {
        let st = app.st.borrow();
        assert_eq!(st.groups[0].order, [10, 12]);
        assert_eq!(st.groups[1].order, [11]);
        assert_eq!(st.groups[1].active, Some(11));
        assert_eq!(st.active_group, 1);
    }
    assert_eq!(h.ui.get_layout(), 1);
    app.tab_drop_other(0, 9, 0);
    assert_eq!(app.st.borrow().groups[1].order, [11]);
    // Retour : groupe B vidé → un seul groupe.
    app.tab_drop_other(1, 0, 0);
    assert!(app.st.borrow().groups[1].order.is_empty());
    assert_eq!(h.ui.get_layout(), 0);
    let mut st = app.st.borrow_mut();
    st.groups[0].order.clear();
    st.groups[0].active = None;
}

/// V4 E : panneau latéral : un seul à la fois, non modal (clavier du terminal
/// libre), fermé et VIDÉ au verrouillage, rouvert au déverrouillage, largeur bornée.
fn side_panel_exclusive_non_modal_and_lock(h: &Harness) {
    use slint::Model;
    use sshclient_app::controller::panel::Panel;
    let app = &h.app;
    let ui = &h.ui;

    // Journal puis Hôtes connus : le premier est fermé et vidé.
    app.panel_toggle(Panel::Journal);
    assert!(h.wait_for(2000, || ui.get_journal_visible()));
    app.panel_toggle(Panel::KnownHosts);
    h.pump(200);
    assert!(ui.get_kh_visible());
    assert!(!ui.get_journal_visible());
    assert_eq!(ui.get_journal_lines().row_count(), 0);
    assert_eq!(app.current_panel(), Some(Panel::KnownHosts));
    // Non modal : le clavier de l'interface principale n'est pas bloqué.
    assert!(!app.keys_blocked());
    // Bascule : un second clic ferme.
    app.panel_toggle(Panel::KnownHosts);
    assert_eq!(app.current_panel(), None);
    assert_eq!(ui.get_kh_rows().row_count(), 0);

    // Tunnels ouvert, identifiants SOCKS « affichés », puis verrouillage.
    app.panel_toggle(Panel::Tunnels);
    h.pump(60);
    ui.set_tf_cred_user("utilisateur-test".into());
    ui.set_tf_cred_pass("motdepasse-test".into());
    ui.set_af_command("commande".into());
    app.lock_now();
    h.pump(60);
    assert!(!ui.get_unlocked());
    assert_eq!(app.current_panel(), None, "panneau fermé au verrouillage");
    assert_eq!(ui.get_tf_cred_user(), "");
    assert_eq!(ui.get_tf_cred_pass(), "");
    assert_eq!(ui.get_af_command(), "");
    assert_eq!(ui.get_tunnels_rows().row_count(), 0);
    // V4 J (revue) : un évènement de tunnel en arrière-plan pendant le
    // verrouillage ne réécrit ni la liste ni des identifiants.
    app.st
        .borrow_mut()
        .tun
        .list
        .upsert(&sshclient_core::tunnel::TunnelSpec {
            nom: "Proxy".into(),
            session: "demo".into(),
            kind: sshclient_core::tunnel::TunnelKind::Socks,
            port_local: 1080,
            ..Default::default()
        })
        .unwrap();
    app.refresh_tunnels_window();
    assert_eq!(ui.get_tunnels_rows().row_count(), 0);
    assert_eq!(ui.get_tf_cred_user(), "");
    // Verrouillé : aucune ouverture possible (menu, bande, palette).
    app.panel_toggle(Panel::Journal);
    app.panel_open(Panel::Actions);
    assert_eq!(app.current_panel(), None);
    // Déverrouillage (faux authentificateur) : le dernier panneau rouvre.
    app.lock_hello();
    assert!(h.wait_for(5000, || ui.get_unlocked()), "déverrouillage attendu");
    h.pump(100);
    assert_eq!(app.current_panel(), Some(Panel::Tunnels));
    app.panel_close();
    assert_eq!(app.current_panel(), None);

    // Largeur : bornée 20–50 % (valeurs hostiles comprises).
    for (v, want) in [(0.35_f32, 0.35_f32), (5.0, 0.5), (-1.0, 0.2), (f32::NAN, 0.3)] {
        app.panel_ratio_committed(v);
        assert!((ui.get_panel_ratio() - want).abs() < 1e-6, "{v}");
        assert!((app.st.borrow().settings.panel_ratio - want).abs() < 1e-6);
    }
}

/// V4 D : Entrée = bouton SÛR (le dernier par défaut), Échap = dernier, saisie :
/// Entrée valide, Échap annule et vide le champ ; défaut explicite respecté.
fn dialog_enter_escape_safe_defaults(h: &Harness) {
    let enter = SharedString::from(Key::Return);
    let esc = SharedString::from(Key::Escape);

    // Choix destructif : Entrée → Annuler (dernier), jamais « Supprimer ».
    let got = h.open_dialog(two("Supprimer", true));
    assert_eq!(h.ui.get_dialog_default(), "1");
    h.key(enter.clone());
    assert_eq!(got.get(), Some(1), "Entrée doit choisir Annuler");
    assert!(!h.ui.get_dialog_visible());

    // Clé d'hôte inconnue (risque accepté) : même règle, sans `danger`.
    let got = h.open_dialog(two("Accepter et enregistrer", false));
    h.key(enter.clone());
    assert_eq!(got.get(), Some(1));

    // Échap = dernier bouton.
    let got = h.open_dialog(two("Coller", true));
    h.key(esc.clone());
    assert_eq!(got.get(), Some(1));

    // Conflit de transfert à 4 boutons : Entrée → « Ignorer » (dernier).
    let got = h.open_dialog(DialogSpec {
        title: "« a » existe déjà".into(),
        buttons: vec!["Écraser".into(), "Renommer".into(), "Reprendre".into(), "Ignorer".into()],
        ..DialogSpec::default()
    });
    h.key(enter.clone());
    assert_eq!(got.get(), Some(3));

    // Défaut explicite sans risque (copier) : Entrée → bouton 0.
    let got = h.open_dialog(DialogSpec { default: Some(0), ..two("Copier", false) });
    h.key(enter.clone());
    assert_eq!(got.get(), Some(0));

    // Défaut hors bornes : ramené au dernier.
    let got = h.open_dialog(DialogSpec { default: Some(99), ..two("Supprimer", true) });
    h.key(enter.clone());
    assert_eq!(got.get(), Some(1));

    // Saisie masquée (passphrase) : Entrée dans le champ valide la saisie.
    let mk = || DialogSpec {
        input: Some(("Passphrase".into(), true, String::new())),
        buttons: vec!["OK".into(), "Annuler".into()],
        ..DialogSpec::default()
    };
    let got = h.open_dialog(mk());
    h.key("s");
    h.key("3");
    h.key(enter.clone());
    assert_eq!(got.get(), Some(0));
    assert_eq!(h.ui.get_dialog_input(), "", "saisie retirée de l'UI");
    // Échap : annule et vide le champ.
    let got = h.open_dialog(mk());
    h.key("x");
    assert_eq!(h.ui.get_dialog_input(), "x");
    h.key(esc.clone());
    assert_eq!(got.get(), Some(1));
    assert_eq!(h.ui.get_dialog_input(), "");

    // V4 J (revue) : invite surgissant pendant une frappe de terminal : le champ ne
    // prend pas le focus ; la suite de la frappe n'y entre pas, Entrée = Annuler.
    h.app.st.borrow_mut().last_term_key = Some(std::time::Instant::now());
    let got = h.open_dialog(mk());
    assert!(!h.ui.get_dialog_focus_input());
    h.key("m");
    h.key("d");
    h.key("p");
    assert_eq!(h.ui.get_dialog_input(), "", "frappe non captée par l'invite");
    h.key(enter.clone());
    assert_eq!(got.get(), Some(1), "Entrée = Annuler");
    h.app.st.borrow_mut().last_term_key = None;

    // Message à un bouton : Entrée = OK.
    let got = h.open_dialog(DialogSpec { buttons: vec!["OK".into()], ..DialogSpec::default() });
    h.key(enter);
    assert_eq!(got.get(), Some(0));
}

/// V4 D : sous une fenêtre modale, aucune touche n'atteint le terminal ni les
/// raccourcis ; les fenêtres du cadre commun se ferment par Échap.
fn keys_blocked_under_modal_and_escape_closes_frames(h: &Harness) {
    let esc = SharedString::from(Key::Escape);
    let enter = SharedString::from(Key::Return);

    // Dialogue ouvert : terminal, vue Fichiers et raccourcis globaux consomment
    // la touche sans effet (aucun onglet créé par Ctrl+Maj+T).
    let got = h.open_dialog(two("Supprimer", true));
    assert!(h.app.term_key(0, "a", false, false, false));
    assert!(h.app.files_key(0, "\u{F708}", false, false, false));
    // 7.1.1 : presse-papiers de la vue Fichiers (Ctrl+Maj+C/V) : consommé sans effet.
    assert!(h.app.files_key(0, "C", true, false, true));
    assert!(h.app.files_key(0, "V", true, false, true));
    assert!(h.app.global_key("T", true, false, true, false));
    assert!(h.app.st.borrow().tabs.is_empty());
    h.key(esc.clone());
    assert_eq!(got.get(), Some(1));

    // Réglages : Échap ferme sans appliquer.
    h.app.prefs_open();
    h.pump(60);
    assert!(h.ui.get_prefs_visible());
    h.key(esc.clone());
    assert!(!h.ui.get_prefs_visible());

    // V4 E : le Journal est un panneau NON modal : il ne prend pas le focus,
    // Échap tapé ailleurs ne le ferme pas (et n'est pas bloqué).
    h.app.journal_open();
    assert!(h.wait_for(2000, || h.ui.get_journal_visible()));
    h.pump(60);
    assert!(!h.app.keys_blocked());
    h.app.panel_close();
    assert!(!h.ui.get_journal_visible());

    // Aperçu d'import (remplacement) : Entrée = Annuler (jamais « Importer »).
    h.ui.set_import_visible(true);
    h.pump(60);
    h.key(enter);
    assert!(!h.ui.get_import_visible(), "Entrée doit annuler l'aperçu d'import");

    // Formulaire de session : Échap annule.
    h.app.session_new();
    h.pump(60);
    assert!(h.ui.get_form_visible());
    h.key(esc);
    assert!(!h.ui.get_form_visible());
}

/// Défaut sûr : règle pure.
#[test]
fn safe_default_rule() {
    use sshclient_app::controller::dialogs::safe_default;
    assert_eq!(safe_default(&DialogSpec::default()), 0);
    assert_eq!(safe_default(&two("Supprimer", true)), 1);
    assert_eq!(safe_default(&DialogSpec { default: Some(0), ..two("Copier", false) }), 0);
    assert_eq!(safe_default(&DialogSpec { default: Some(7), ..two("Supprimer", true) }), 1);
}
