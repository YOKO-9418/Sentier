//! 7.1.5 (relecture R2) : le clavier ne meurt pas dans une fenêtre ou un panneau resté ouvert
//! quand l'élément qui l'avait est remplacé (bouton recréé, page ou panneau changé), ni après
//! un menu fermé par Échap ; listes et sélection restent justes. Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model};
use sshclient_app::controller::panel::Panel;
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::settings::Settings;
use sshclient_app::term::session::TermCmd;
use tokio::sync::mpsc;

#[test]
fn v715_keyboard_survives_replaced_elements() {
    let settings = Settings { ui_animations: false, autolock_min: 0, ..Settings::default() };
    let h = Harness::with_settings("v715-frames", settings);
    let id = h.app.create_tab(1, "demo", NewTab::Terminal, 0);
    let (tx, mut rx) = mpsc::channel(256);
    h.app.with_term(id, |t| t.tx = Some(tx)).unwrap();
    h.pump(60);

    key_generation_error(&h);
    settings_pages(&h);
    replaced_panel(&h);
    saved_action(&h);
    action_kind(&h);
    dismissed_menu(&h, &mut rx);
    layout_list(&h);
    renamed_session(&h);
}

/// « Générer » au clavier, puis une erreur : Échap ferme toujours la fenêtre.
fn key_generation_error(h: &Harness) {
    std::fs::write(h.app.ctx.ssh_dir.join("id_ed25519_sshclient"), b"x").unwrap();
    for tabs in 1..12 {
        h.app.keygen_open();
        h.pump(100);
        // Depuis le champ du nom, Entrée y validerait : au moins un Tab.
        for _ in 0..tabs {
            h.key(Key::Tab);
        }
        h.key(" ");
        h.pump(60);
        if h.ui.get_kg_busy() || !h.ui.get_kg_error().is_empty() {
            assert!(h.wait_for(9000, || !h.ui.get_kg_busy() && !h.ui.get_kg_error().is_empty()));
            h.pump(60);
            h.key(Key::Escape);
            assert!(!h.ui.get_keygen_visible(), "Échap sans effet après l'erreur");
            return;
        }
        h.app.keygen_cancel();
        h.pump(40);
    }
    panic!("bouton « Générer » jamais atteint");
}

/// Champ d'une page focalisé, page changée : Ctrl+Tab et Échap restent actifs.
fn settings_pages(h: &Harness) {
    // Une valeur de la page change à la flèche : le clavier est dans un champ de CETTE page.
    let values = || (h.ui.get_prefs_refresh(), h.ui.get_prefs_parallel());
    let reached = (2..20).any(|tabs| {
        h.app.prefs_cancel();
        h.pump(60);
        h.app.prefs_open();
        h.ui.set_prefs_tab(0);
        h.pump(100);
        let before = values();
        for _ in 0..tabs {
            h.key(Key::Tab);
        }
        h.key(Key::UpArrow);
        h.ui.get_prefs_tab() == 0 && values() != before
    });
    assert!(reached, "champ numérique atteint");
    h.ui.set_prefs_tab(2);
    h.pump(80);
    h.chord(&[Key::Control], Key::Tab);
    assert_eq!(h.ui.get_prefs_tab(), 3, "Ctrl+Tab");
    h.key(Key::Escape);
    assert!(!h.ui.get_prefs_visible(), "Échap");
}

/// Frappe dans un champ d'un panneau, puis autre panneau : les raccourcis marchent.
fn replaced_panel(h: &Harness) {
    type_in_action_name(h);
    h.app.panel_toggle(Panel::Tunnels);
    h.pump(150);
    assert!(h.ui.get_tunnels_visible() && !h.ui.get_actions_visible());
    assert!(palette_opens(h), "palette après un changement de panneau");
    h.app.panel_close();
    h.pump(60);
}

/// Clic dans le champ « Nom » du panneau Actions, trouvé en balayant.
fn type_in_action_name(h: &Harness) {
    h.app.panel_toggle(Panel::Actions);
    h.pump(150);
    for y in (200..600).step_by(12) {
        click(h, 900.0, y as f32);
        h.key("q");
        if h.ui.get_af_name().contains('q') {
            return;
        }
    }
    panic!("champ du nom jamais atteint");
}

/// « Enregistrer » au clavier : le pied change (« Supprimer » apparaît), Échap ferme encore.
fn saved_action(h: &Harness) {
    for tabs in 1..20 {
        type_in_action_name(h);
        h.ui.set_af_name("essai".into());
        h.ui.set_af_session("demo".into());
        h.ui.set_af_command("uptime".into());
        h.pump(40);
        for _ in 0..tabs {
            h.key(Key::Tab);
        }
        h.key(" ");
        h.pump(80);
        if h.ui.get_af_editing() {
            h.key(Key::Escape);
            assert!(!h.ui.get_actions_visible(), "Échap sans effet après « Enregistrer »");
            return;
        }
        if h.ui.get_dialog_visible() {
            h.app.dialog_button(9);
            h.pump(60);
        }
        h.app.actions_close();
        h.pump(60);
    }
    panic!("bouton « Enregistrer » jamais atteint");
}

/// Champ propre au type « distante », puis choix d'une action locale dans la liste.
fn action_kind(h: &Harness) {
    type_in_action_name(h);
    h.ui.set_af_kind(0);
    h.ui.set_af_session("".into());
    h.pump(40);
    let reached = (0..6).any(|_| {
        h.key(Key::Tab);
        h.key("s");
        h.ui.get_af_session() == "s"
    });
    assert!(reached, "champ de la session atteint");
    h.ui.set_af_kind(1);
    h.pump(80);
    h.key(Key::Escape);
    assert!(!h.ui.get_actions_visible(), "Échap sans effet après un changement de type");
}

/// Menu fermé par Échap : une vue créée ensuite sans geste prend bien le clavier.
fn dismissed_menu(h: &Harness, rx: &mut mpsc::Receiver<TermCmd>) {
    h.app.create_tab(1, "demo", NewTab::Files, 0);
    h.pump(100);
    h.app.main_menu(0, 20.0, 20.0);
    h.pump(60);
    assert!(h.ui.get_ctx_menu_entries().row_count() > 0, "menu ouvert");
    h.key(Key::Escape);
    h.pump(150);
    h.app.tab_select(0, 0);
    h.pump(100);
    while rx.try_recv().is_ok() {}
    h.key("z");
    let got = std::iter::from_fn(|| rx.try_recv().ok()).any(|c| matches!(c, TermCmd::Input(b) if b == b"z"));
    assert!(got, "console sans clavier après un menu fermé par Échap");
    h.app.tab_close(0, 1);
    h.pump(60);
}

/// Disposition choisie dans la liste, puis changée autrement : la liste suit. Son contenu se
/// lit à la touche Bas : elle passe au choix suivant celui AFFICHÉ.
fn layout_list(h: &Harness) {
    // Le clavier quitte la liste après un choix : clic (liste ouverte), Échap, Bas.
    let next = |x: f32| {
        click(h, x, 48.0);
        h.key(Key::Escape);
        h.key(Key::DownArrow);
        h.pump(60);
        h.ui.get_layout()
    };
    let x = (300..900).rev().step_by(15).map(|x| x as f32).find(|x| next(*x) != 0);
    let x = x.expect("liste des dispositions atteinte");
    assert_eq!(next(x), 2);
    h.app.layout_changed(0);
    h.pump(60);
    assert_eq!(next(x), 1, "la liste affichait encore « superposés »");
    h.app.layout_changed(0);
    h.pump(60);
}

/// Session choisie puis renommée : c'est toujours elle (avant : la première de la liste).
fn renamed_session(h: &Harness) {
    let host = |a: &str| {
        format!("# --- geree par SshClient ---\r\nHost {a}\r\n    HostName 127.0.0.1\r\n    Port 1\r\n    User alice\r\n")
    };
    let config: String = ["alpha", "beta", "gamma"].into_iter().map(host).collect();
    std::fs::write(h.app.ctx.ssh_dir.join("config"), config).unwrap();
    h.app.load_sessions();
    assert!(h.wait_for(5000, || h.ui.get_sessions().row_count() == 3));
    h.ui.set_selected_session(1);
    h.app.session_edit(1);
    h.pump(150);
    h.ui.set_form_alias("zeta".into());
    h.app.form_save();
    assert!(h.wait_for(5000, || h.ui.get_sessions().iter().any(|r| r.alias == "zeta")));
    h.pump(100);
    let chosen = h.app.session_at(h.ui.get_selected_session()).map(|s| s.alias);
    assert_eq!(chosen.as_deref(), Some("zeta"));
}

fn palette_opens(h: &Harness) -> bool {
    h.chord(&[Key::Control, Key::Shift], "P");
    let open = h.ui.get_palette_visible();
    h.app.palette_close();
    h.pump(60);
    open
}

fn click(h: &Harness, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    let w = h.ui.window();
    w.dispatch_event(WindowEvent::PointerMoved { position });
    w.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
    h.pump(15);
    w.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
    h.pump(40);
}
