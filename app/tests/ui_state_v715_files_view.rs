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
    close_refreshes(&h);
    hidden_file_is_not_a_target(&h, &da);
    path_field_follows(&h, &da);
    double_click_leaves_the_cursor_alone(&h, &da);
    hidden_files_box_follows(&h);
}

/// Deux actualisations de suite : curseur et sélection gardés. Un choix fait pendant la
/// lecture l'emporte.
fn close_refreshes(h: &Harness) {
    let row = |n: &str| i32::try_from(names(h).iter().position(|x| x == n).unwrap()).unwrap();
    h.app.files_row(0, 0, row("a2"), false, false, false);
    h.app.files_row(0, 0, row("a3"), true, false, false);
    h.app.files_action(0, "refresh", 0, "");
    h.app.files_action(0, "refresh", 0, "");
    assert!(h.wait_for(5000, || !h.ui.get_files_a().loading_local));
    let mut kept = selected(h);
    kept.sort();
    assert_eq!((current(h).as_str(), kept), ("a3", vec!["a2".to_owned(), "a3".to_owned()]));
}

/// Fichier caché choisi, puis fichiers cachés masqués : il n'est plus visé.
fn hidden_file_is_not_a_target(h: &Harness, dir: &std::path::Path) {
    std::fs::write(dir.join(".cache"), b"1").unwrap();
    h.app.files_action(0, "show-hidden", 0, "1");
    h.app.files_action(0, "refresh", 0, "");
    assert!(h.wait_for(5000, || names(h).iter().any(|n| n == ".cache")));
    let i = names(h).iter().position(|n| n == ".cache").unwrap();
    h.app.files_row(0, 0, i32::try_from(i).unwrap(), false, false, false);
    h.app.files_action(0, "show-hidden", 0, "0");
    h.pump(60);
    h.app.files_key(0, &slint::SharedString::from(Key::DownArrow), false, false, false);
    h.pump(60);
    let target = current(h);
    h.app.files_action(0, "delete", 0, "");
    assert!(h.wait_for(3000, || h.ui.get_dialog_visible()));
    let asked = format!("{} {}", h.ui.get_dialog_text(), h.ui.get_dialog_detail());
    assert!(!asked.contains(".cache") && asked.contains(&target), "{target} : {asked}");
    h.key(Key::Escape);
    h.pump(60);
    assert!(!h.ui.get_dialog_visible());
}

fn click(h: &Harness, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    send(h, WindowEvent::PointerMoved { position });
    send(h, WindowEvent::PointerPressed { position, button: LEFT });
    send(h, WindowEvent::PointerReleased { position, button: LEFT });
}

/// Chemin tapé dans la barre, puis dossier changé autrement : la barre suit (avant, Entrée
/// sans rien changer y renvoyait dans l'ancien dossier).
fn path_field_follows(h: &Harness, dir: &std::path::Path) {
    let sub = dir.join("sous");
    std::fs::create_dir_all(&sub).unwrap();
    for i in 0..9 {
        std::fs::write(sub.join(format!("s{i}")), b"1").unwrap();
    }
    let path = || h.ui.get_files_a().local_path.to_string();
    let typed = sub.to_string_lossy().into_owned();
    // Barre trouvée en balayant, sans toucher à la liste (Entrée y ouvrirait une ligne).
    let y = (130..200).step_by(6).map(|y| y as f32).find(|y| {
        click(h, 400.0, *y);
        h.chord(&[Key::Control], "a");
        for c in typed.chars() {
            h.ui.window().dispatch_event(WindowEvent::KeyPressed { text: c.to_string().into() });
        }
        h.key(Key::Return);
        h.wait_for(600, || path() == typed)
    });
    let y = y.expect("barre de chemin atteinte");
    assert!(h.wait_for(5000, || names(h).iter().any(|n| n == "s1")));
    h.key(Key::Backspace);
    let parent = dir.to_string_lossy().into_owned();
    assert!(h.wait_for(5000, || path() == parent && names(h).iter().any(|n| n == "a1")));
    click(h, 400.0, y);
    h.key(Key::Return);
    h.pump(500);
    assert_eq!(path(), parent, "la barre affichait encore l'ancien dossier");
}

/// Double-clic sur un dossier : curseur sur la première ligne du dossier ouvert, pas sur celle
/// qui se trouve sous la souris.
fn double_click_leaves_the_cursor_alone(h: &Harness, dir: &std::path::Path) {
    go(h, dir, "sous");
    let only = |h: &Harness| current(h) == "sous" && selected(h) == ["sous"];
    let y = (180..420).step_by(11).map(|y| y as f32).find(|y| {
        click(h, 400.0, *y);
        only(h)
    });
    let y = y.expect("ligne du dossier atteinte");
    h.pump(700);
    click(h, 400.0, y);
    click(h, 400.0, y);
    assert!(h.wait_for(5000, || names(h).iter().any(|n| n == "s1")));
    h.pump(100);
    assert_eq!((current(h), selected(h).len()), ("..".into(), 0));
}

/// Case cochée à la souris, puis changée au clavier : le clic suivant la coche de nouveau.
fn hidden_files_box_follows(h: &Harness) {
    h.ui.window().set_size(slint::LogicalSize::new(1700.0, 900.0));
    h.pump(100);
    let shown = || h.ui.get_files_a().show_hidden;
    assert!(!shown());
    let x = (700..1400).step_by(15).map(|x| x as f32).find(|x| {
        click(h, *x, 122.0);
        h.key(Key::Escape);
        shown()
    });
    let x = x.expect("case des fichiers cachés atteinte");
    h.chord(&[Key::Control, Key::Alt], "h");
    assert!(!shown(), "raccourci juste après le clic");
    click(h, x, 122.0);
    assert!(shown(), "la case affichait l'ancien état");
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
