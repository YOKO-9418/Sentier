//! 7.1.5 étape 2 : touches de la vue Fichiers, figées : chaque touche × 8
//! modificateurs a l'effet de la table, et TOUTES les autres n'en ont aucun.
//! Table validée sur le code de la 7.1.4 avant la conversion. Un seul banc par
//! processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::Model;
use sshclient_app::controller::tabs::{NewTab, TabKind};
use sshclient_app::i18n::files as tr;
use sshclient_core::shortcuts::{Combo, Command, Owner, Scope};
use sshclient_core::testutil::TempDir;

/// Ligne de départ : « .. », « dossier », puis 40 fichiers.
const START: i32 = 5;

fn ready(h: &Harness) -> bool {
    !h.ui.get_files_a().loading_local
}

fn cd(h: &Harness, path: &str) {
    h.app.files_action(0, "cd", 0, path);
    assert!(h.wait_for(5000, || ready(h)));
}

fn put_cursor(h: &Harness, row: i32) {
    h.app.files_row(0, 0, row, false, false, false);
}

fn selected(h: &Harness) -> Vec<usize> {
    let m = h.ui.get_local_a();
    (0..m.row_count()).filter(|i| m.row_data(*i).unwrap().selected).collect()
}

/// Remet la vue dans l'état de départ.
fn reset(h: &Harness, root: &str) {
    if h.ui.get_files_a().show_hidden {
        h.app.files_action(0, "show-hidden", 0, "0");
    }
    if h.ui.get_files_a().local_path != root {
        cd(h, root);
    }
    h.app.files_action(0, "side", 0, "");
    put_cursor(h, START);
    h.app.status("", false);
    for t in &mut h.app.st.borrow_mut().tabs {
        if let TabKind::Files(f) = &mut t.kind {
            f.status.clear();
        }
    }
    h.app.refresh_files_views();
}

/// Effet d'une touche : ce qui a changé ("" : rien), annulé aussitôt.
fn effect(h: &Harness, text: &str, m: u8) -> (bool, String) {
    let before = h.ui.get_files_a();
    let sel = selected(h);
    let used = h.app.files_key(0, text, m & 1 != 0, m & 2 != 0, m & 4 != 0);
    if h.ui.get_status_left() == tr::counting_delete() {
        assert!(h.wait_for(5000, || h.ui.get_dialog_visible()));
        assert_eq!(h.ui.get_dialog_title(), tr::delete_title(1));
        h.app.dialog_button(1);
        return (used, "supprimer".into());
    }
    if h.ui.get_dialog_visible() {
        let title = h.ui.get_dialog_title();
        let name = [
            (tr::rename().to_owned(), "renommer"),
            (tr::mkdir_title().to_owned(), "nouveau dossier"),
            (tr::transfer_title(false).to_owned(), "copier"),
            (tr::transfer_title(true).to_owned(), "déplacer"),
        ]
        .into_iter()
        .find(|(t, _)| title == t.as_str())
        .map(|(_, n)| n);
        h.app.dialog_button(1);
        return (used, name.unwrap_or("autre dialogue").into());
    }
    if h.ui.get_perms_visible() {
        h.app.perms_cancel();
        return (used, "propriétés".into());
    }
    let after = h.ui.get_files_a();
    if after.local_path != before.local_path {
        assert!(h.wait_for(5000, || ready(h)));
        return (used, "remonter".into());
    }
    if after.loading_local {
        assert!(h.wait_for(5000, || ready(h)));
        return (used, "actualiser".into());
    }
    if after.active_side != before.active_side {
        return (used, "autre panneau".into());
    }
    if after.show_hidden != before.show_hidden {
        return (used, "fichiers cachés".into());
    }
    let mut out = String::new();
    if after.local_cursor != before.local_cursor {
        out = format!("ligne {}", after.local_cursor);
    }
    let now = selected(h);
    if now != sel && now.len() > 1 {
        out.push_str(&format!(" sélection {}-{}", now[0], now[now.len() - 1]));
    }
    if after.status != before.status {
        out.push_str("indication");
    }
    (used, out.trim().to_owned())
}

#[test]
fn v715_files_view_keys() {
    let h = Harness::new("v715-files");
    let d = TempDir::new("v715-files-tree");
    std::fs::create_dir(d.path().join("dossier")).unwrap();
    for i in 0..40 {
        std::fs::write(d.path().join(format!("f{i:02}")), b"x").unwrap();
    }
    let root = d.path().to_string_lossy().into_owned();
    // 7.1.5 : ceux de la vue Fichiers, modifiables, gardent ici leur défaut.
    for c in Command::ALL.into_iter().filter(|c| c.scope() != Scope::Files) {
        h.app.st.borrow_mut().act.set_combo(Owner::Command(c), None);
    }
    h.app.create_tab(950_001, "demo", NewTab::Files, 0);
    h.app.refresh_tabs();
    cd(&h, &root);
    assert_eq!(h.ui.get_local_a().row_count(), 42);

    // (touche, modificateurs : 1 Ctrl, 2 Alt, 4 Maj ; effet).
    let table: Vec<(&str, u8, &str)> = vec![
        ("\u{F705}", 0, "renommer"),
        ("\u{F705}", 4, "renommer"),
        ("\u{F708}", 0, "copier"),
        ("\u{F708}", 4, "copier"),
        ("\u{F709}", 0, "déplacer"),
        ("\u{F709}", 4, "déplacer"),
        ("\u{F70A}", 0, "nouveau dossier"),
        ("\u{F70A}", 4, "nouveau dossier"),
        ("\u{F70B}", 0, "supprimer"),
        ("\u{F70B}", 4, "supprimer"),
        ("\u{7f}", 0, "supprimer"),
        ("\u{7f}", 4, "supprimer"),
        ("\n", 0, "indication"),
        ("\n", 4, "indication"),
        ("\n", 2, "propriétés"),
        ("\n", 6, "propriétés"),
        // 7.1.5 : « \r », que Slint ne livre jamais, est lu comme Entrée.
        ("\r", 2, "propriétés"),
        ("\r", 6, "propriétés"),
        ("\u{8}", 0, "remonter"),
        ("\u{8}", 4, "remonter"),
        ("\u{8}", 3, "fichiers cachés"),
        ("\u{8}", 7, "fichiers cachés"),
        ("h", 3, "fichiers cachés"),
        ("h", 7, "fichiers cachés"),
        ("H", 3, "fichiers cachés"),
        ("H", 7, "fichiers cachés"),
        ("\t", 0, "autre panneau"),
        ("\t", 4, "autre panneau"),
        ("\u{19}", 0, "autre panneau"),
        ("\u{19}", 4, "autre panneau"),
        ("a", 1, "sélection 1-41"),
        ("a", 5, "sélection 1-41"),
        ("A", 1, "sélection 1-41"),
        ("A", 5, "sélection 1-41"),
        ("\u{1}", 1, "sélection 1-41"),
        ("\u{1}", 5, "sélection 1-41"),
        ("r", 1, "actualiser"),
        ("r", 5, "actualiser"),
        ("R", 1, "actualiser"),
        ("R", 5, "actualiser"),
        ("\u{F700}", 0, "ligne 4"),
        ("\u{F700}", 4, "ligne 4 sélection 4-5"),
        ("\u{F701}", 0, "ligne 6"),
        ("\u{F701}", 4, "ligne 6 sélection 5-6"),
        ("\u{F72C}", 0, "ligne 0"),
        ("\u{F72C}", 4, "ligne 0 sélection 1-5"),
        ("\u{F72D}", 0, "ligne 25"),
        ("\u{F72D}", 4, "ligne 25 sélection 5-25"),
        ("\u{F729}", 0, "ligne 0"),
        ("\u{F729}", 4, "ligne 0 sélection 1-5"),
        ("\u{F72B}", 0, "ligne 41"),
        ("\u{F72B}", 4, "ligne 41 sélection 5-41"),
    ];
    let keys: Vec<String> = (0..=0xFF_u32)
        .chain(0xF700..=0xF736)
        .filter_map(char::from_u32)
        .map(String::from)
        .chain(["".to_owned(), "aa".to_owned()])
        .collect();
    let mut seen = 0;
    for k in &keys {
        for m in 0..8_u8 {
            // Palette, jamais sans raccourci : `ui_state_v715_commands`.
            if m == 5 && matches!(k.as_str(), "p" | "P") {
                continue;
            }
            let want = table.iter().find(|(t, n, _)| t == k && *n == m).map_or("", |(_, _, w)| *w);
            reset(&h, &root);
            assert_eq!(effect(&h, k, m), (!want.is_empty(), want.to_owned()), "{k:?} modificateurs {m}");
            seen += usize::from(!want.is_empty());
        }
    }
    assert_eq!(seen, table.len(), "table entièrement parcourue");
    // Raccourci modifié : le nouveau agit, l'ancien non.
    let rename = Owner::Command(Command::FilesRename);
    h.app.st.borrow_mut().act.set_combo(rename, Some(Combo::parse("Ctrl+E").unwrap()));
    assert_eq!(effect(&h, "e", 1), (true, "renommer".into()));
    assert_eq!(effect(&h, "\u{F705}", 0), (false, String::new()));
}
