//! 7.1.5 : le clavier n'est JAMAIS perdu. Après chaque geste qui détruit ou remplace la vue
//! active (onglets, groupes, mode épuré, panneaux, verrouillage…), la frappe suivante doit
//! arriver à la console visible et les raccourcis répondre, sans clic préalable.
//! Avant : plus aucune touche, palette comprise, jusqu'à un clic au bon endroit.
//!
//! Vraies frappes Slint (jamais d'appel direct à `term_key`). Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model};
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::settings::Settings;
use sshclient_app::term::session::TermCmd;
use tokio::sync::mpsc;

struct Term {
    id: u64,
    rx: mpsc::Receiver<TermCmd>,
}

fn term(h: &Harness, title: &str, group: usize) -> Term {
    let id = h.app.create_tab(930_010, title, NewTab::Terminal, group);
    h.app.refresh_tabs();
    let (tx, rx) = mpsc::channel(256);
    h.app.with_term(id, |t| t.tx = Some(tx)).unwrap();
    h.pump(60);
    Term { id, rx }
}

fn sent(t: &mut Term) -> Vec<u8> {
    let mut out = Vec::new();
    while let Ok(c) = t.rx.try_recv() {
        if let TermCmd::Input(b) = c {
            out.extend(b);
        }
    }
    out
}

/// Le raccourci de la palette répond (palette refermée aussitôt).
fn shortcuts_work(h: &Harness, when: &str) {
    h.chord(&[Key::Control, Key::Shift], "P");
    assert!(h.ui.get_palette_visible(), "{when} : raccourcis sans effet");
    h.key(Key::Escape);
    h.pump(60);
    assert!(!h.ui.get_palette_visible(), "{when}");
}

/// « z » arrive à `t`, à lui seul, et les raccourcis répondent.
fn keys_reach(h: &Harness, t: &mut Term, others: &mut [&mut Term], when: &str) {
    h.pump(60);
    for o in others.iter_mut() {
        sent(o);
    }
    sent(t);
    h.key("z");
    assert_eq!(sent(t), b"z", "{when} : frappe perdue");
    for o in others.iter_mut() {
        assert!(sent(o).is_empty(), "{when} : frappe reçue par une autre console");
    }
    shortcuts_work(h, when);
    h.key("z");
    assert_eq!(sent(t), b"z", "{when} : frappe perdue après la palette");
}

#[test]
fn v715_keyboard_is_never_lost() {
    let settings = Settings { ui_animations: false, autolock_min: 0, ..Settings::default() };
    let h = Harness::with_settings("v715-focus", settings);
    shortcuts_work(&h, "aucun onglet");

    let mut a = term(&h, "aaa", 0);
    keys_reach(&h, &mut a, &mut [], "premier onglet");
    let mut b = term(&h, "bbb", 0);
    keys_reach(&h, &mut b, &mut [&mut a], "second onglet");

    // Changement d'onglet par clic (la barre prend le clic, jamais le clavier) ou raccourci.
    h.app.tab_select(0, 0);
    keys_reach(&h, &mut a, &mut [&mut b], "clic sur un onglet");
    h.chord(&[Key::Control], Key::Tab);
    keys_reach(&h, &mut b, &mut [&mut a], "Ctrl+Tab");

    // Vue Fichiers puis retour à une console.
    h.app.create_tab(930_010, "demo", NewTab::Files, 0);
    h.app.refresh_tabs();
    h.pump(60);
    shortcuts_work(&h, "vue Fichiers");
    h.app.tab_select(0, 1);
    keys_reach(&h, &mut b, &mut [&mut a], "Fichiers vers console");
    h.app.tab_close(0, 2);
    keys_reach(&h, &mut b, &mut [&mut a], "onglet Fichiers masqué fermé");

    // Deux groupes.
    let mut c = term(&h, "ccc", 1);
    keys_reach(&h, &mut c, &mut [&mut a, &mut b], "onglet du second groupe");
    h.app.tab_select(0, 0);
    keys_reach(&h, &mut a, &mut [&mut b, &mut c], "clic sur un onglet de l'autre groupe");
    h.app.layout_changed(0);
    h.pump(60);
    shortcuts_work(&h, "un seul groupe");
    // « Un seul groupe » a tout ramené à gauche : `c` repart à droite.
    let place = |id: u64| {
        let st = h.app.st.borrow();
        let at = |g: usize| st.groups[g].order.iter().position(|x| *x == id).map(|i| (g, i));
        at(0).or_else(|| at(1)).unwrap()
    };
    let (g, i) = place(c.id);
    assert_eq!(g, 0);
    h.app.layout_changed(1);
    h.app.tab_move(g, i);
    keys_reach(&h, &mut c, &mut [&mut a, &mut b], "onglet déplacé à droite");
    let (g, i) = place(a.id);
    h.app.tab_move(g, i);
    keys_reach(&h, &mut a, &mut [&mut b, &mut c], "second onglet déplacé à droite");
    let (g, i) = place(a.id);
    h.app.tab_move(g, i);
    keys_reach(&h, &mut a, &mut [&mut b, &mut c], "onglet ramené à gauche");

    // Groupe de gauche vidé : celui de droite prend la place ET le clavier.
    for id in [a.id, b.id] {
        let (g, i) = place(id);
        assert_eq!(g, 0);
        h.app.tab_close(g, i);
    }
    h.pump(100);
    assert_eq!(h.ui.get_tabs_a().row_count(), 1);
    keys_reach(&h, &mut c, &mut [], "groupe de gauche vidé");
    drop((a, b));

    // Mode épuré, puis verrouillage.
    h.chord(&[Key::Control, Key::Shift], Key::F11);
    assert!(h.ui.get_clean_view());
    keys_reach(&h, &mut c, &mut [], "mode épuré");
    h.chord(&[Key::Control, Key::Shift], Key::F11);
    keys_reach(&h, &mut c, &mut [], "mode épuré quitté");
    unlock_again(&h);
    keys_reach(&h, &mut c, &mut [], "déverrouillage");

    // Panneau des sessions masqué pendant une recherche : le champ détruit avait le clavier.
    click(&h, 130.0, 92.0);
    h.key("d");
    assert_eq!(h.ui.get_search(), "d", "le champ de recherche a le clavier");
    h.ui.set_sidebar_visible(false);
    h.ui.invoke_sidebar_toggled();
    keys_reach(&h, &mut c, &mut [], "liste des sessions masquée");

    display_follows_the_keyboard(&h, &mut c);
    mouse_released_elsewhere(&h, &c);

    // Plus aucun onglet.
    h.chord(&[Key::Control, Key::Shift], "W");
    h.pump(100);
    assert_eq!(h.ui.get_tabs_a().row_count() + h.ui.get_tabs_b().row_count(), 0);
    shortcuts_work(&h, "dernier onglet fermé");
    unlock_again(&h);
    shortcuts_work(&h, "déverrouillage sans onglet");
}

fn click(h: &Harness, x: f32, y: f32) {
    let w = h.ui.window();
    let position = LogicalPosition::new(x, y);
    w.dispatch_event(WindowEvent::PointerMoved { position });
    w.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
    w.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
    h.pump(40);
}

fn unlock_again(h: &Harness) {
    h.app.lock_now();
    h.pump(100);
    assert!(!h.ui.get_unlocked());
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()));
    h.pump(100);
}

/// Remonté dans l'historique : la frappe ramène en bas ET redessine (avant : l'écran restait
/// sur l'historique, la console semblait bloquée).
fn display_follows_the_keyboard(h: &Harness, t: &mut Term) {
    let text: String = (0..200).map(|i| format!("ligne {i}\r\n")).collect();
    h.app.with_term(t.id, |x| {
        let mut e = x.shared.lock();
        e.feed(text.as_bytes());
        e.scroll_lines(50);
    });
    h.app.render_tab(t.id);
    h.pump(60);
    let screen = || {
        let (_, _, px) = h.render_rgba();
        px.iter().map(|p| [p.red, p.green, p.blue]).collect::<Vec<_>>()
    };
    let history = screen();
    h.key("z");
    h.pump(60);
    assert_eq!(sent(t), b"z");
    assert_eq!(h.app.with_term(t.id, |x| x.shared.lock().display_offset()), Some(0));
    assert!(history != screen(), "l'écran montre encore l'historique");
}

/// Bouton relâché alors que la console n'est plus là : la sélection ne suit plus la souris.
fn mouse_released_elsewhere(h: &Harness, t: &Term) {
    let selection = || h.app.with_term(t.id, |x| x.shared.lock().selection_text()).flatten();
    let size = h.window_size().to_logical(h.ui.window().scale_factor());
    let at = |dx: f32| LogicalPosition::new(size.width / 2.0 + dx, size.height / 2.0);
    let w = h.ui.window();
    let button = PointerEventButton::Left;
    w.dispatch_event(WindowEvent::PointerMoved { position: at(0.0) });
    w.dispatch_event(WindowEvent::PointerPressed { position: at(0.0), button });
    w.dispatch_event(WindowEvent::PointerMoved { position: at(60.0) });
    h.pump(40);
    let other = term(h, "autre", 0);
    w.dispatch_event(WindowEvent::PointerReleased { position: at(60.0), button });
    h.pump(40);
    h.chord(&[Key::Control, Key::Shift], "W");
    h.pump(60);
    drop(other);
    let before = selection();
    w.dispatch_event(WindowEvent::PointerMoved { position: at(150.0) });
    h.pump(40);
    assert_eq!(selection(), before, "sélection sans bouton appuyé");
}
