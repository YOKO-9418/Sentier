//! 7.1.1 — vue Fichiers : sélection glissée sur une AUTRE ligne du même
//! panneau = action `drop-into` (ligne visée ; le contrôleur ne retient qu'un
//! dossier et demande confirmation). Interface RÉELLE en headless, vrais
//! événements souris ; clic simple et relâché hors de la liste : rien.
//! Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, VecModel};
use sshclient_app::ui::{FileRow, FilesState, TabRow};
use std::cell::RefCell;
use std::rc::Rc;

const X: f32 = 150.0;

fn press(h: &Harness, y: f32) {
    let position = LogicalPosition::new(X, y);
    h.ui.window().dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
}

fn release(h: &Harness, y: f32) {
    let position = LogicalPosition::new(X, y);
    h.ui.window().dispatch_event(WindowEvent::PointerMoved { position });
    h.ui.window().dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
    // Au-delà du délai de double clic de Slint : chaque geste reste isolé.
    h.pump(600);
}

#[test]
fn v711_drag_onto_row_of_same_pane() {
    let h = Harness::new("v711-drop");
    let ui = &h.ui;
    ui.set_sidebar_visible(false);
    let tab = TabRow { id: 1, title: "f".into(), kind: 1, connected: true, state: 1 };
    ui.set_tabs_a(ModelRc::new(VecModel::from(vec![tab])));
    ui.set_active_a(0);
    let rows: Vec<FileRow> = (0..8)
        .map(|i| FileRow { name: format!("d{i}").into(), is_dir: true, ..Default::default() })
        .collect();
    ui.set_local_a(ModelRc::new(VecModel::from(rows)));
    ui.set_files_a(FilesState { local_path: "C:\\x".into(), ..Default::default() });
    // Callbacks remplacés : seul l'émis de l'interface est observé ici.
    let hit = Rc::new(RefCell::new(None::<(i32, i32)>));
    let acts = Rc::new(RefCell::new(Vec::<String>::new()));
    let r = Rc::clone(&hit);
    ui.on_files_row(move |_, s, i, _, _, _| *r.borrow_mut() = Some((s, i)));
    let a = Rc::clone(&acts);
    ui.on_files_action(move |_, act, s, arg| a.borrow_mut().push(format!("{act}|{s}|{arg}")));
    h.pump(50);

    // Ligne 0 du panneau local : premier y où un clic la désigne (+5 px).
    // Départ SOUS la barre de menus et la barre d'outils (≈ 70 px).
    let mut y = 84.0;
    let y0 = loop {
        assert!(y < 700.0, "ligne 0 introuvable");
        *hit.borrow_mut() = None;
        press(&h, y);
        release(&h, y);
        assert!(h.ui.get_unlocked() && !h.ui.get_dialog_visible(), "balayage sorti de la vue (y = {y})");
        if *hit.borrow() == Some((0, 0)) {
            break y + 5.0;
        }
        y += 4.0;
    };
    acts.borrow_mut().clear();

    press(&h, y0);
    release(&h, y0);
    assert!(acts.borrow().is_empty(), "clic simple : {:?}", acts.borrow());

    press(&h, y0);
    release(&h, y0 + 44.0);
    assert_eq!(acts.borrow().as_slice(), ["drop-into|0|2"], "ligne 0 vers ligne 2");
    acts.borrow_mut().clear();

    press(&h, y0 + 66.0);
    release(&h, y0 + 22.0);
    assert_eq!(acts.borrow().as_slice(), ["drop-into|0|1"], "ligne 3 vers ligne 1");
    acts.borrow_mut().clear();

    press(&h, y0);
    release(&h, y0 - 30.0);
    assert!(acts.borrow().is_empty(), "relâché sur les en-têtes : {:?}", acts.borrow());
}
