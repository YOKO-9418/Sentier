//! 7.1.5 : Actions, Tunnels et liste des sessions : supprimer une action ne ferme plus
//! l'application, un tunnel dont la connexion échoue se relance, la session choisie reste la
//! même quand la liste change. Aucune connexion réussie : port local fermé. Un seul banc par
//! processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::platform::Key;
use slint::Model;
use sshclient_app::settings::Settings;
use sshclient_core::actions::{Action, ActionKind};
use sshclient_core::tunnel::{TunnelKind, TunnelSpec};

#[test]
fn v715_panels_recover_from_failures() {
    let settings = Settings { ui_animations: false, autolock_min: 0, ..Settings::default() };
    let h = Harness::with_settings("v715-panels", settings);
    write_sessions(&h, &["bravo", "charlie", "delta"]);

    selected_session_follows(&h);
    action_is_deleted(&h);
    failed_tunnel_can_start_again(&h);
    failed_action_is_counted_out(&h);
}

fn write_sessions(h: &Harness, names: &[&str]) {
    let host = |a: &&str| {
        format!(
            "Host {a}\r\n    HostName 127.0.0.1\r\n    Port 1\r\n    User alice\r\n    IdentityAgent none\r\n"
        )
    };
    let config: String = names.iter().map(host).collect();
    std::fs::write(h.app.ctx.ssh_dir.join("config"), config).unwrap();
    h.app.load_sessions();
    assert!(h.wait_for(5000, || h.ui.get_sessions().row_count() == names.len()));
    h.pump(60);
}

/// Session ajoutée avant elle, filtre : la session CHOISIE reste la même (avant : le rang
/// restait, « Terminal » ouvrait une autre session que celle choisie).
fn selected_session_follows(h: &Harness) {
    let index = |a: &str| h.ui.get_sessions().iter().position(|r| r.alias == a).unwrap();
    let chosen = || h.app.session_at(h.ui.get_selected_session()).map(|s| s.alias);
    h.ui.set_selected_session(i32::try_from(index("charlie")).unwrap());
    write_sessions(h, &["alpha", "bravo", "charlie", "delta"]);
    assert_eq!(chosen().as_deref(), Some("charlie"), "après un ajout");
    h.app.session_toggle_favorite(h.ui.get_selected_session());
    h.pump(400);
    assert_eq!(chosen().as_deref(), Some("charlie"), "après « favori »");
}

fn action(session: &str) -> Action {
    Action {
        nom: "essai".into(),
        kind: ActionKind::Remote,
        session: session.into(),
        commande: "uptime".into(),
        delai_s: 10,
        confirmer: false,
        ..Action::default()
    }
}

/// Avant : double emprunt, donc fermeture immédiate de l'application.
fn action_is_deleted(h: &Harness) {
    h.app.st.borrow_mut().act.actions.upsert(&action("alpha")).unwrap();
    h.app.actions_open(None);
    h.app.actions_select(0);
    h.pump(60);
    h.app.actions_delete();
    h.pump(60);
    assert!(h.ui.get_dialog_visible(), "confirmation");
    h.app.dialog_button(0);
    h.pump(60);
    assert!(h.app.st.borrow().act.actions.list.is_empty());
    h.app.actions_close();
    h.pump(60);
}

fn failed_tunnel_can_start_again(h: &Harness) {
    let spec = TunnelSpec {
        nom: "t1".into(),
        session: "alpha".into(),
        kind: TunnelKind::Socks,
        port_local: 10_123,
        auth: true,
        ..TunnelSpec::default()
    };
    h.app.st.borrow_mut().tun.list.upsert(&spec).unwrap();
    h.app.tunnels_open();
    h.app.tunnels_select(0);
    h.pump(60);
    let state = || h.ui.get_tunnels_rows().row_data(0).unwrap().state.to_string();
    let stopped = state();
    for attempt in 1..=2 {
        h.app.tunnels_start();
        assert!(h.wait_for(20_000, || h.ui.get_dialog_visible()), "échec annoncé ({attempt})");
        h.key(Key::Escape);
        h.pump(60);
        assert!(!h.ui.get_dialog_visible());
        assert_eq!(state(), stopped, "essai {attempt} : état resté en démarrage");
        assert!(h.app.st.borrow().tun.starting.is_empty());
    }
    h.app.tunnels_close();
    h.pump(60);
}

/// Connexion refusée : l'action n'est plus comptée « en cours ».
fn failed_action_is_counted_out(h: &Harness) {
    let idle = h.ui.get_status_actions();
    h.app.run_action_value(action("bravo"));
    assert!(h.wait_for(20_000, || h.ui.get_dialog_visible()));
    h.key(Key::Escape);
    h.pump(60);
    assert_eq!(h.ui.get_status_actions(), idle);
}
