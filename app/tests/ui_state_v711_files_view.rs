//! 7.1.1 — vue Fichiers adaptative : menu « Affichage » (vue étroite), choix
//! « Local » / « Distant » et lien « Tous les raccourcis… » : état de
//! l'interface RÉELLE (UI Slint + contrôleur) en headless, sur un onglet
//! Fichiers d'une connexion fictive (aucune tâche réseau). Un seul banc par
//! processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::Model;
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::ui::IconName;

/// (identifiant, icône) des lignes du menu ouvert.
fn entries(h: &Harness) -> Vec<(String, IconName)> {
    h.ui.get_ctx_menu_entries().iter().map(|e| (e.id.to_string(), e.icon)).collect()
}

fn open_view_menu(h: &Harness) -> Vec<(String, IconName)> {
    h.app.files_view_menu(0, 300.0, 120.0);
    h.pump(30);
    entries(h)
}

#[test]
fn v711_files_view_menu() {
    let h = Harness::new("ui-state-v711-files");
    let tab = h.app.create_tab(900_001, "demo", NewTab::Files, 0);
    h.app.refresh_tabs();
    h.pump(60);
    let st = || h.ui.get_files_a();
    assert!(!st().hide_local, "départ : deux panneaux");

    // 1. Menu « Affichage » : les deux cases de la barre d'outils, état lu à
    //    l'ouverture (coche = icône), dans cet ordre.
    let hidden0 = st().show_hidden;
    let e = open_view_menu(&h);
    let ids: Vec<&str> = e.iter().map(|(i, _)| i.as_str()).collect();
    assert_eq!(ids, ["hide-local", "show-hidden"]);
    assert_eq!(e[0].1, IconName::None, "panneau local affiché : pas de coche");
    assert_eq!(e[1].1, if hidden0 { IconName::Check } else { IconName::None });

    // 2. « Masquer le panneau local » : même action que la case (panneau
    //    distant actif), menu vidé ; rouvert : coché ; décoché ensuite.
    h.app.menu_activated("hide-local");
    h.pump(30);
    assert!(st().hide_local, "panneau local masqué");
    assert_eq!(st().active_side, 1, "le panneau distant devient actif");
    assert_eq!(h.ui.get_ctx_menu_entries().row_count(), 0, "menu vidé après activation");
    assert_eq!(open_view_menu(&h)[0].1, IconName::Check, "coché à la réouverture");
    h.app.menu_activated("hide-local");
    h.pump(30);
    assert!(!st().hide_local, "bascule : panneau local réaffiché");

    // 3. « Fichiers cachés » : bascule ET réglage enregistré, comme Ctrl+Alt+H.
    let _ = open_view_menu(&h);
    h.app.menu_activated("show-hidden");
    h.pump(30);
    assert_eq!(st().show_hidden, !hidden0, "fichiers cachés basculés");
    assert_eq!(h.app.settings_snapshot().show_hidden, !hidden0, "réglage enregistré");
    let _ = open_view_menu(&h);
    h.app.menu_activated("show-hidden");
    h.pump(30);
    assert_eq!(st().show_hidden, hidden0, "retour à l'état initial");

    // 4. Choix « Local » / « Distant » (vue étroite) : comme Tab ; panneau
    //    local masqué : il reste masqué et le distant reste actif.
    h.app.files_action(0, "side", 0, "");
    h.pump(20);
    assert_eq!(st().active_side, 0, "Local");
    h.app.files_action(0, "side", 1, "");
    h.pump(20);
    assert_eq!(st().active_side, 1, "Distant");
    h.app.files_action(0, "hide-local", 1, "1");
    h.app.files_action(0, "side", 0, "");
    h.pump(20);
    assert_eq!(st().active_side, 1, "panneau local masqué : jamais actif");
    h.app.files_action(0, "hide-local", 1, "0");
    h.pump(20);

    // 5. « Tous les raccourcis… » : la fenêtre des raccourcis existante ; sous
    //    cette fenêtre modale, le menu « Affichage » ne s'ouvre pas.
    h.app.files_action(0, "shortcuts", 0, "");
    h.pump(30);
    assert!(h.ui.get_shortcuts_visible(), "fenêtre des raccourcis ouverte");
    assert!(open_view_menu(&h).is_empty(), "jamais de menu sous une fenêtre modale");
    h.app.shortcuts_close();
    h.pump(30);
    assert!(!h.ui.get_shortcuts_visible());

    // 6. Cible périmée : l'onglet disparaît entre l'ouverture et l'activation :
    //    aucune action (et aucune panique).
    assert_eq!(open_view_menu(&h).len(), 2);
    h.app.remove_tab(tab);
    h.app.refresh_tabs();
    h.pump(30);
    h.app.menu_activated("hide-local");
    h.pump(30);
    assert!(open_view_menu(&h).is_empty(), "plus d'onglet Fichiers : aucun menu");

    // 7. Verrouillé : refusé.
    let _ = h.app.create_tab(900_002, "demo", NewTab::Files, 0);
    h.app.refresh_tabs();
    h.pump(60);
    assert_eq!(open_view_menu(&h).len(), 2, "nouvel onglet : menu disponible");
    h.app.menu_close();
    h.app.lock_now();
    h.pump(60);
    assert!(open_view_menu(&h).is_empty(), "verrouillé : aucun menu");
}
