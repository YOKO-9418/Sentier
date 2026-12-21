//! 7.1.4 (retour de l'utilisateur) : onglets en trop et liste des onglets.
//!
//! - Places de la barre RAPPORTÉES par l'interface (vraie fenêtre de test) ;
//!   valeurs hostiles bornées.
//! - « Rangés dans la liste » (défaut) : seuls les onglets qui tiennent sont
//!   affichés, l'onglet actif toujours ; le nombre d'onglets rangés est publié ;
//!   le bouton liste montre TOUS les onglets du groupe (actif marqué), une ligne
//!   rend l'onglet actif (il prend une place de la barre) ; glisser : la place
//!   de dépôt devient un rang du groupe.
//! - Trop d'onglets pour la hauteur de la fenêtre : lignes autour de l'actif
//!   puis « Tous les onglets… » (palette).
//! - Réglage (Réglages > Interface · Apparence) : aperçu immédiat, « Annuler »
//!   rétablit ; « Regroupés par session » : un onglet par session et nombre ;
//!   « Réduits jusqu'aux icônes » : rien n'est rangé.
//! - Négatifs : ligne d'un onglet fermé entre-temps (rien), verrouillé (aucun
//!   menu), groupe ou places hors bornes.
//!
//! Connexions fictives (aucune tâche réseau). Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::Model;
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::ui::TabRow;

fn bar(h: &Harness) -> Vec<TabRow> {
    h.ui.get_tabs_a().iter().collect()
}

fn order(h: &Harness) -> Vec<u64> {
    h.app.st.borrow().groups[0].order.clone()
}

fn menu_ids(h: &Harness) -> Vec<String> {
    let m = h.ui.get_ctx_menu_entries();
    m.iter().map(|e| e.id.to_string()).collect()
}

#[test]
fn v714_tab_overflow_and_tab_list() {
    let h = Harness::new("ui-state-v714-tablist");
    h.app.layout_changed(0);

    // 1. Places rapportées par l'interface (création de la barre, nombre
    //    d'onglets changé), traitées au tour suivant de la boucle.
    let aliases = ["rpi", "web", "rpi", "db", "web", "rpi", "backup", "rpi", "db", "web"];
    for (i, a) in aliases.iter().enumerate() {
        let kind = if i % 3 == 1 { NewTab::Files } else { NewTab::Terminal };
        h.app.create_tab(900_001 + u64::try_from(i).unwrap(), a, kind, 0);
    }
    assert!(h.wait_for(2000, || h.app.st.borrow().tab_capacity[0].is_some()), "places rapportées");
    let cap = h.app.st.borrow().tab_capacity[0].unwrap();
    assert!((2..aliases.len()).contains(&cap), "fenêtre de test : {cap} places");
    let n = aliases.len();

    // 2. Rangés dans la liste (défaut) : `cap` places, l'actif (dernier créé)
    //    affiché à la dernière place, les autres rangés.
    assert_eq!(h.app.settings_snapshot().ui_tab_overflow, "list");
    h.app.refresh_tabs();
    assert_eq!(h.ui.get_tab_mode(), 0);
    let rows = bar(&h);
    assert_eq!(rows.len(), n, "le modèle garde tous les onglets (rangs inchangés)");
    let active = usize::try_from(h.ui.get_active_a()).unwrap();
    assert_eq!(active, n - 1);
    assert_eq!(rows[active].slot, i32::try_from(cap - 1).unwrap(), "actif à la dernière place");
    assert_eq!(rows.iter().filter(|r| r.slot >= 0).count(), cap);
    assert!(rows.iter().all(|r| r.members == i32::from(r.slot >= 0)));
    assert_eq!(h.ui.get_tabs_shown_a(), i32::try_from(cap).unwrap());
    assert_eq!(h.ui.get_tabs_hidden_a(), i32::try_from(n - cap).unwrap());

    // 3. Liste : tous les onglets, dans l'ordre, actif marqué ; un onglet rangé
    //    choisi devient actif et prend une place.
    h.app.tab_list_menu(0, 300.0, 100.0);
    assert_eq!(menu_ids(&h), (0..n).map(|i| i.to_string()).collect::<Vec<_>>());
    let m = h.ui.get_ctx_menu_entries();
    let marked: Vec<usize> = (0..n).filter(|i| !m.row_data(*i).unwrap().shortcut.is_empty()).collect();
    assert_eq!(marked, [n - 1], "seul l'actif est marqué");
    let hidden = rows.iter().position(|r| r.slot < 0).unwrap();
    h.app.menu_activated(&hidden.to_string());
    assert_eq!(h.ui.get_active_a(), i32::try_from(hidden).unwrap());
    assert!(bar(&h)[hidden].slot >= 0, "onglet choisi affiché");
    assert!(h.ui.get_ctx_menu_entries().row_count() == 0, "menu vidé");

    // 4. Glisser : place de dépôt après la dernière place → juste après
    //    l'onglet qui l'occupe (l'actif épinglé), pas en fin de groupe.
    let before = order(&h);
    let last_shown = bar(&h).iter().position(|r| r.slot == i32::try_from(cap - 1).unwrap()).unwrap();
    h.app.tab_reorder_slot(0, 0, cap);
    let after = order(&h);
    assert_eq!(after.len(), n);
    let moved = after.iter().position(|id| *id == before[0]).unwrap();
    assert_eq!(moved, last_shown, "déposé juste après le dernier onglet affiché");

    // 5. Négatifs : onglet fermé entre l'ouverture et le choix : rien ; places et
    //    groupe hostiles : bornés ou ignorés.
    h.app.tab_list_menu(0, 300.0, 100.0);
    let victim = order(&h)[2];
    let active_id = h.app.active_tab(0);
    assert_ne!(active_id, Some(victim));
    h.app.remove_tab(victim);
    h.app.menu_activated("2");
    assert_eq!(order(&h).len(), n - 1);
    assert!(!order(&h).contains(&victim));
    assert_eq!(h.app.active_tab(0), active_id, "ligne d'un onglet fermé : rien");
    h.app.menu_activated("999999999999999999999");
    h.app.tab_capacity(7, 3);
    h.app.tab_capacity(0, -5);
    assert_eq!(h.app.st.borrow().tab_capacity[0], Some(1), "places négatives → 1");
    assert_eq!(bar(&h).iter().filter(|r| r.slot >= 0).count(), 1, "seul l'actif");
    h.app.tab_capacity(0, i32::try_from(cap).unwrap());

    // 6. Plus d'onglets que la fenêtre ne peut en montrer : lignes autour de
    //    l'actif, puis séparateur et « Tous les onglets… » (palette).
    for i in 0..30u64 {
        h.app.create_tab(900_100 + i, "bulk", NewTab::Terminal, 0);
    }
    h.pump(20);
    h.app.tab_list_menu(0, 300.0, 100.0);
    let ids = menu_ids(&h);
    assert_eq!(ids.last().map(String::as_str), Some("all"));
    assert!(ids.len() < order(&h).len(), "liste tronquée : {}", ids.len());
    let m = h.ui.get_ctx_menu_entries();
    assert!(m.row_data(ids.len() - 2).unwrap().separator);
    assert!((0..ids.len() - 2).any(|i| !m.row_data(i).unwrap().shortcut.is_empty()), "actif dans la plage");
    h.app.menu_activated("all");
    assert!(h.wait_for(2000, || h.ui.get_palette_visible()), "palette ouverte");
    h.app.palette_close();
    h.pump(30);
    let extra: Vec<u64> = order(&h).into_iter().filter(|id| !before.contains(id)).collect();
    for id in extra {
        h.app.remove_tab(id);
    }
    h.pump(20);

    // 7. Réglage : aperçu immédiat, « Annuler » rétablit ; regroupés par session.
    h.app.prefs_open();
    h.pump(30);
    assert_eq!(h.ui.get_prefs_ui_tab_overflow(), 0);
    h.ui.set_prefs_ui_tab_overflow(2);
    h.app.appearance_preview();
    assert_eq!(h.ui.get_tab_mode(), 2);
    let rows = bar(&h);
    let groups: Vec<i32> = rows.iter().filter(|r| r.slot >= 0).map(|r| r.members).collect();
    assert!(groups.iter().any(|m| *m > 1), "au moins une session regroupée : {groups:?}");
    let represented: i32 = groups.iter().sum();
    assert_eq!(
        represented + h.ui.get_tabs_hidden_a(),
        i32::try_from(rows.len()).unwrap(),
        "chaque onglet représenté ou rangé"
    );
    h.app.prefs_cancel();
    h.pump(30);
    assert_eq!(h.ui.get_tab_mode(), 0, "annulé");
    assert_eq!(h.app.settings_snapshot().ui_tab_overflow, "list");
    // Réduits jusqu'aux icônes : rien n'est rangé ; enregistré par « Appliquer ».
    h.app.prefs_open();
    h.pump(30);
    h.ui.set_prefs_ui_tab_overflow(1);
    h.app.appearance_preview();
    h.app.prefs_apply();
    h.pump(30);
    assert_eq!(h.app.settings_snapshot().ui_tab_overflow, "compact");
    assert_eq!(h.ui.get_tab_mode(), 1);
    assert!(bar(&h).iter().all(|r| r.slot >= 0 && r.members == 1));
    assert_eq!(h.ui.get_tabs_hidden_a(), 0);
    // Réinitialisation de l'apparence de l'interface : de nouveau la liste.
    h.app.prefs_open();
    h.pump(30);
    h.app.appearance_reset_ui();
    assert_eq!(h.ui.get_prefs_ui_tab_overflow(), 0);
    h.app.prefs_apply();
    h.pump(30);
    assert_eq!(h.app.settings_snapshot().ui_tab_overflow, "list");

    // 8. Verrouillé : aucun menu de liste.
    h.app.lock_now();
    h.pump(30);
    h.app.tab_list_menu(0, 300.0, 100.0);
    assert_eq!(h.ui.get_ctx_menu_entries().row_count(), 0, "aucun menu verrouillé");
}
