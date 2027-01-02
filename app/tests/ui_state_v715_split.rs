//! 7.1.5 (relectures R1-B, R2-1) : session à disposition partagée mémorisée : la seconde vue
//! s'ouvre à la connexion, pendant que l'utilisateur tape. Le clavier reste où il était ;
//! avant, la suite d'une recherche (Entrée comprise) partait au serveur, et une console
//! ouverte restait muette. Serveur de test en boucle locale. Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, dead_code)]

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "harness/mod.rs"]
mod harness;

use common::{ServerOpts, TestServer};
use harness::Harness;
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition};
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::settings::Settings;
use sshclient_core::meta::Disposition;

#[test]
fn v715_second_view_never_takes_the_keyboard() {
    let settings = Settings { ui_animations: false, autolock_min: 0, ..Settings::default() };
    let h = Harness::with_settings("v715-split", settings);
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let srv = rt.block_on(TestServer::start(ServerOpts { none_auth: true, ..Default::default() }));
    let config = format!(
        "Host demo\r\n    HostName 127.0.0.1\r\n    Port {}\r\n    User alice\r\n    IdentityAgent none\r\n",
        srv.port
    );
    std::fs::write(h.app.ctx.ssh_dir.join("config"), config).unwrap();
    h.app.load_sessions();
    h.pump(300);
    // Clé du serveur acceptée une fois.
    h.app.open_session("demo", NewTab::Terminal, false, 0);
    assert!(h.wait_for(8000, || h.ui.get_dialog_visible()));
    h.app.dialog_button(0);
    assert!(h.wait_for(8000, || h.app.st.borrow().conns.iter().any(|c| c.is_live())));

    // Recherche en cours de frappe quand la connexion aboutit.
    open(&h, NewTab::Files);
    click(&h, 130.0, 92.0);
    h.key("d");
    assert_eq!(h.ui.get_search(), "d", "champ de recherche atteint");
    both_views(&h);
    for k in ["e", "m", "o"] {
        h.key(k);
    }
    h.key(Key::Return);
    h.pump(300);
    assert_eq!(h.ui.get_search(), "demo");
    // Le serveur renvoie ce qu'il reçoit, après son message d'accueil.
    assert!(console(&h, 1).contains("bienvenue"), "console ouverte");
    assert!(!console(&h, 1).contains("emo"), "parti au serveur : {:?}", console(&h, 1));
    assert_eq!(h.ui.get_active_group(), 0, "la vue demandée reste active");

    // Console demandée : c'est elle qui reçoit la frappe, pas la vue Fichiers ouverte à côté.
    h.ui.set_search("".into());
    open(&h, NewTab::Terminal);
    both_views(&h);
    h.key("l");
    h.key("s");
    assert!(h.wait_for(4000, || console(&h, 0).ends_with("ls")), "console : {:?}", console(&h, 0));
    assert_eq!(h.ui.get_active_group(), 0);

    // Au clavier (Ctrl+Maj+D), l'autre vue est au contraire demandée : elle a le clavier.
    h.app.side_by_side();
    h.pump(100);
    h.app.side_by_side();
    h.pump(100);
    assert_eq!((h.ui.get_layout(), h.ui.get_active_group()), (1, 1));
}

/// Nouvelle connexion, rien d'autre d'ouvert, disposition « côte à côte » mémorisée.
fn open(h: &Harness, kind: NewTab) {
    h.app.layout_changed(0);
    while h.app.active_tab(0).is_some() {
        h.app.tab_close(0, 0);
        h.pump(50);
    }
    assert!(h.wait_for(8000, || h.app.st.borrow().conns.is_empty()), "connexion libérée");
    let layout = Disposition::from_code(1);
    h.app.ctx.meta.lock().unwrap().set_layout("demo", layout, Some(0.5)).unwrap();
    h.app.open_session("demo", kind, false, 0);
    h.pump(1);
    assert_eq!(h.ui.get_layout(), 0, "pas encore connecté (sinon essai sans objet)");
}

fn both_views(h: &Harness) {
    assert!(h.wait_for(8000, || h.ui.get_layout() == 1), "disposition appliquée");
    h.pump(600);
}

/// Texte de la console active du groupe (le serveur de test renvoie ce qu'il reçoit).
fn console(h: &Harness, group: usize) -> String {
    let id = h.app.active_tab(group).unwrap();
    let text = h.app.with_term(id, |t| {
        let mut e = t.shared.lock();
        e.select_all();
        let s = e.selection_text().unwrap_or_default();
        e.clear_selection();
        s
    });
    text.expect("console").trim().to_owned()
}

fn click(h: &Harness, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    let w = h.ui.window();
    w.dispatch_event(WindowEvent::PointerMoved { position });
    w.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
    w.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
}
