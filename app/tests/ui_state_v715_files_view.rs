//! 7.1.5 : vue Fichiers et droits : curseur qui reste sur SON fichier, listes jamais celles
//! d'un autre dossier, droits tapés en octal réellement appliqués. Dossiers locaux du bac à
//! sable seulement. Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model};
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::controller::App;
use sshclient_app::settings::Settings;
use sshclient_core::testutil::TempDir;

const LEFT: PointerEventButton = PointerEventButton::Left;

fn send(h: &Harness, e: WindowEvent) {
    h.ui.window().dispatch_event(e);
    h.pump(20);
}

fn names(h: &Harness) -> Vec<String> {
    h.ui.get_local_a().iter().map(|r| r.name.to_string()).collect()
}

fn selected(h: &Harness) -> Vec<String> {
    h.ui.get_local_a().iter().filter(|r| r.selected).map(|r| r.name.to_string()).collect()
}

/// Nom de la ligne du curseur.
fn current(h: &Harness) -> String {
    let i = usize::try_from(h.ui.get_files_a().local_cursor).unwrap();
    names(h)[i].clone()
}

fn go(h: &Harness, dir: &std::path::Path, expect: &str) {
    h.app.files_action(0, "cd", 0, &dir.to_string_lossy());
    assert!(h.wait_for(5000, || names(h).iter().any(|n| n == expect)), "{expect} : {:?}", names(h));
}

#[test]
fn v715_files_view_keeps_its_place() {
    let settings = Settings { ui_animations: false, autolock_min: 0, ..Settings::default() };
    let h = Harness::with_settings("v715-files-view", settings);
    let d = TempDir::new("v715-files-view");
    let (da, db) = (d.path().join("A"), d.path().join("B"));
    std::fs::create_dir_all(&da).unwrap();
    std::fs::create_dir_all(&db).unwrap();
    for (n, size) in [("a1", 30), ("a2", 20), ("a3", 10)] {
        std::fs::write(da.join(n), vec![0; size]).unwrap();
    }
    std::fs::write(db.join("b1"), b"x").unwrap();
    h.app.create_tab(930_020, "demo", NewTab::Files, 0);
    h.app.refresh_tabs();
    h.pump(60);
    go(&h, &da, "a1");

    // Tri puis actualisation : le curseur suit le fichier, pas le rang.
    let row = |n: &str| i32::try_from(names(&h).iter().position(|x| x == n).unwrap()).unwrap();
    h.app.files_row(0, 0, row("a1"), false, false, false);
    assert_eq!(current(&h), "a1");
    let before = row("a1");
    h.app.files_sort(0, 0, 1);
    h.pump(60);
    assert_ne!(row("a1"), before, "le tri par taille déplace la ligne");
    assert_eq!(current(&h), "a1", "après un tri");
    std::fs::write(da.join("a0"), b"").unwrap();
    h.app.files_action(0, "refresh", 0, "");
    assert!(h.wait_for(5000, || names(&h).iter().any(|n| n == "a0")));
    assert_eq!(current(&h), "a1", "après une actualisation");

    // Deux dossiers coup sur coup : chemin et contenu du DERNIER, jamais mélangés.
    for _ in 0..5 {
        h.app.files_action(0, "cd", 0, &da.to_string_lossy());
        h.app.files_action(0, "cd", 0, &db.to_string_lossy());
        h.pump(400);
        assert!(h.ui.get_files_a().local_path.ends_with('B'));
        assert!(names(&h).iter().any(|n| n == "b1") && !names(&h).iter().any(|n| n == "a1"));
    }

    // Plusieurs fichiers choisis : l'appui qui commence un glisser ne les désélectionne pas.
    go(&h, &da, "a1");
    h.app.files_row(0, 0, row("a1"), false, false, false);
    h.app.files_row(0, 0, row("a2"), true, false, false);
    h.app.files_row(0, 0, row("a3"), true, false, false);
    h.pump(40);
    assert_eq!(selected(&h).len(), 3);
    press_on_a_selected_row_keeps_the_selection(&h);

    octal_field(&h);
}

fn press_on_a_selected_row_keeps_the_selection(h: &Harness) {
    // Ligne trouvée en balayant la colonne : indépendant des polices et de la mise en page.
    let mut found = None;
    for y in (180..420).step_by(11) {
        let position = LogicalPosition::new(400.0, y as f32);
        send(h, WindowEvent::PointerMoved { position });
        send(h, WindowEvent::PointerPressed { position, button: LEFT });
        let kept = selected(h).len();
        // Le glisser commence, puis est abandonné sur place.
        let away = LogicalPosition::new(430.0, y as f32);
        send(h, WindowEvent::PointerMoved { position: away });
        let during = selected(h).len();
        send(h, WindowEvent::PointerReleased { position: away, button: LEFT });
        if kept == 3 && during == 3 {
            found = Some(y);
            break;
        }
        // Hors des lignes choisies : sélection refaite pour l'essai suivant.
        for (i, n) in names(h).iter().enumerate() {
            let choose = n.starts_with('a') && n != "a0";
            if choose != selected(h).contains(n) {
                h.app.files_row(0, 0, i32::try_from(i).unwrap(), true, false, false);
            }
        }
        h.pump(20);
    }
    assert!(found.is_some(), "aucune ligne choisie ne garde la sélection à l'appui");
}

/// Droits tapés : pris à chaque frappe, sans Entrée ; valeur impossible : sans effet.
fn octal_field(h: &Harness) {
    for (typed, want) in [("755", 0o755), ("700", 0o700), ("000", 0), ("888", -1), ("7.5", -1), ("75", -1)] {
        assert_eq!(App::perms_octal(typed), want, "{typed}");
    }
    for bad in ["", "-644", "+644", "0644", "6 4", "６４４", "1e2", "nan"] {
        assert_eq!(App::perms_octal(bad), -1, "{bad:?}");
    }
    let (typed, want) = ("751", 0o751);
    h.ui.set_perms_title("x".into());
    h.ui.set_perms_editable(true);
    h.ui.set_perms_mode(0o644);
    h.ui.set_perms_visible(true);
    h.pump(150);
    // Maj+Tab depuis « Annuler » : champ octal atteint au clavier.
    let mut reached = false;
    for _ in 0..16 {
        h.chord(&[Key::Shift], Key::Backtab);
        h.chord(&[Key::Control], "a");
        for c in typed.chars() {
            h.key(c.to_string());
        }
        if h.ui.get_perms_mode() == want {
            reached = true;
            break;
        }
    }
    assert!(reached, "droits tapés jamais pris : {:o}", h.ui.get_perms_mode());
    h.app.perms_cancel();
    h.pump(60);
}
