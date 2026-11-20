//! V5 D — tests d'état de l'interface RÉELLE (UI Slint + contrôleur) en
//! headless, avec de VRAIS évènements clavier : clavier des panneaux non
//! modaux, historique d'annulation des champs de dialogue, identifiants SOCKS
//! masqués par défaut. Un seul banc par processus (plateforme Slint globale).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

#[path = "harness/mod.rs"]
mod harness;

use std::sync::Arc;

use harness::Harness;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, SharedString};
use sshclient_app::controller::dialogs::DialogSpec;
use sshclient_app::controller::panel::Panel;
use sshclient_app::controller::tunnels::CRED_MASK;
use sshclient_core::actions::Action;
use sshclient_core::shortcuts::{Combo, Owner};

#[test]
fn v5_ui_state() {
    let h = Harness::new("ui-state-v5");
    panel_field_keys_never_trigger_shortcuts(&h);
    dialog_fields_undo_history_never_restores(&h);
    socks_credentials_masked_by_default(&h);
}

fn key_of(k: Key) -> SharedString {
    SharedString::from(k)
}

/// Combinaison réelle : modificateurs appuyés, touche, puis relâchés.
fn chord(h: &Harness, mods: &[Key], text: impl Into<SharedString>) {
    let w = h.ui.window();
    for m in mods {
        w.dispatch_event(WindowEvent::KeyPressed { text: key_of(*m) });
    }
    let text: SharedString = text.into();
    w.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    w.dispatch_event(WindowEvent::KeyReleased { text });
    for m in mods.iter().rev() {
        w.dispatch_event(WindowEvent::KeyReleased { text: key_of(*m) });
    }
    h.pump(40);
}

/// Confirmation d'action affichée ? (puis fermée par Échap).
fn confirmation_shown(h: &Harness, name: &str) -> bool {
    let shown = h.ui.get_dialog_visible() && h.ui.get_dialog_title().contains(name);
    if h.ui.get_dialog_visible() {
        h.key(key_of(Key::Escape));
    }
    shown
}

/// Amène le focus dans le champ dont `get` lit le texte : Tab jusqu'à ce qu'un
/// caractère sonde (non assigné) y apparaisse ; la sonde est effacée (le Tab
/// sélectionne tout le champ : son contenu peut être remplacé, puis vidé).
fn focus_field(h: &Harness, get: impl Fn() -> SharedString) -> bool {
    // Banc sans onglet ouvert : après une fenêtre modale, le focus reste sur
    // l'élément détruit (Tab sans effet) ; un clic sur le fond de la barre
    // d'outils (non focalisable) le remet à zéro.
    let w = h.ui.window();
    let at = slint::LogicalPosition::new(1000.0, 20.0);
    let button = slint::platform::PointerEventButton::Left;
    w.dispatch_event(WindowEvent::PointerPressed { position: at, button });
    w.dispatch_event(WindowEvent::PointerReleased { position: at, button });
    h.pump(30);
    for _ in 0..120 {
        let before = get();
        h.key("µ");
        let now = get();
        // La sonde est effacée du champ qui l'a reçue (recherche des sessions…).
        h.key(key_of(Key::Backspace));
        if now != before && now.ends_with('µ') {
            return true;
        }
        h.key(key_of(Key::Tab));
    }
    false
}

/// V5 D.1 : dans un champ de panneau, une touche SANS Ctrl/Alt/Méta non
/// consommée ne déclenche aucun raccourci ; hors champ, si ; Ctrl garde son
/// effet ; Ctrl+Maj+P ouvre la palette ; Tab déplace le focus ; Échap ferme.
fn panel_field_keys_never_trigger_shortcuts(h: &Harness) {
    let app = &h.app;
    let ui = &h.ui;
    let ids: Vec<u64> = ["Lettre", "ToucheF", "AvecCtrl"]
        .iter()
        .map(|n| {
            let a = Action {
                nom: (*n).into(),
                session: "demo".into(),
                commande: "uptime".into(),
                confirmer: true,
                ..Action::default()
            };
            app.st.borrow_mut().act.actions.upsert(&a).unwrap()
        })
        .collect();
    for (id, c) in ids.iter().zip(["Q", "F9", "Ctrl+F11"]) {
        app.st.borrow_mut().act.set_combo(Owner::Action(*id), Some(Combo::parse(c).unwrap()));
    }

    // Hors champ : les mêmes touches déclenchent l'action, avec sa confirmation.
    // (Banc sans élément focalisé : on appelle le point d'entrée du FocusScope
    // racine, `global_key`, comme une touche remontée d'une liste ou d'un bouton.)
    assert!(app.global_key("q", false, false, false, false));
    h.pump(40);
    assert!(confirmation_shown(h, "Lettre"), "lettre hors champ");
    assert!(app.global_key(&key_of(Key::F9), false, false, false, false));
    h.pump(40);
    assert!(confirmation_shown(h, "ToucheF"), "F9 hors champ");

    for panel in [Panel::Actions, Panel::Tunnels] {
        app.panel_open(panel);
        h.pump(80);
        let get = |p: Panel| match p {
            Panel::Tunnels => ui.get_tf_name(),
            _ => ui.get_af_name(),
        };
        if panel == Panel::Actions {
            ui.set_af_name(SharedString::default());
        }
        assert!(focus_field(h, || get(panel)), "focus dans le champ Nom ({panel:?})");
        let before = get(panel);
        // Lettre : saisie dans le champ, aucune action.
        h.key("q");
        assert_eq!(get(panel).as_str(), format!("{before}q"), "la frappe arrive dans le champ");
        assert!(!ui.get_dialog_visible(), "aucune action pendant la frappe ({panel:?})");
        // Touche F non consommée par le champ : avalée par le panneau.
        h.key(key_of(Key::F9));
        assert!(!ui.get_dialog_visible(), "F9 dans un champ : aucun raccourci ({panel:?})");
        // Maj seule, navigation : aucun effet.
        chord(h, &[Key::Shift], key_of(Key::F9));
        h.key(key_of(Key::Home));
        assert!(!ui.get_dialog_visible());
        // Avec Ctrl : effet inchangé (confirmation).
        chord(h, &[Key::Control], key_of(Key::F11));
        assert!(confirmation_shown(h, "AvecCtrl"), "Ctrl+F11 dans un champ ({panel:?})");
        assert!(app.st.borrow().act.running.is_empty(), "rien n'est exécuté");
        // Ctrl+Maj+P : palette (raccourci fixe), puis Échap.
        assert!(focus_field(h, || get(panel)));
        chord(h, &[Key::Control, Key::Shift], "P");
        assert!(ui.get_palette_visible(), "Ctrl+Maj+P depuis un champ ({panel:?})");
        h.key(key_of(Key::Escape));
        assert!(!ui.get_palette_visible());
        // Tab déplace le focus : la frappe suivante ne va plus dans le champ.
        assert!(focus_field(h, || get(panel)));
        let before = get(panel);
        h.key(key_of(Key::Tab));
        h.key("z");
        assert_eq!(get(panel), before, "Tab a déplacé le focus ({panel:?})");
        // Échap (dans le panneau) : fermeture.
        assert!(focus_field(h, || get(panel)));
        h.key(key_of(Key::Escape));
        assert_eq!(app.current_panel(), None, "Échap ferme le panneau ({panel:?})");
    }
    assert!(app.st.borrow().act.running.is_empty(), "aucune action lancée");
    assert!(app.st.borrow().tabs.is_empty(), "aucun terminal : rien n'est envoyé");
}

/// V5 D.2 : un champ de dialogue réutilisé par des dialogues enchaînés ne
/// restaure jamais le texte précédent (secret compris) par Ctrl+Z, Ctrl+Y ou
/// Ctrl+Maj+Z ; champs masqués et non masqués ; aussi après verrouillage.
fn dialog_fields_undo_history_never_restores(h: &Harness) {
    let ui = &h.ui;
    let spec = |masked: bool| DialogSpec {
        title: "Mot de passe".into(),
        text: "Saisie".into(),
        input: Some(("Mot de passe".into(), masked, String::new())),
        buttons: vec!["Valider".into(), "Annuler".into()],
        ..DialogSpec::default()
    };
    let undo_all = || {
        chord(h, &[Key::Control], "z");
        chord(h, &[Key::Control], "y");
        chord(h, &[Key::Control, Key::Shift], "Z");
    };
    for masked in [true, false] {
        for validate in [true, false] {
            // Premier dialogue : saisie puis Entrée (valider) ou Échap (annuler).
            let got = h.open_dialog(spec(masked));
            for c in "SECRET-V5".chars() {
                h.key(c.to_string());
            }
            assert_eq!(ui.get_dialog_input(), "SECRET-V5");
            // Second dialogue demandé AVANT la fermeture du premier (chaîne
            // ProxyJump : invites enchaînées dans la même tâche).
            let got2 = std::rc::Rc::new(std::cell::Cell::new(None));
            let g2 = std::rc::Rc::clone(&got2);
            h.app.dialog(spec(masked), move |_, r| g2.set(Some(r.button)));
            h.key(key_of(if validate { Key::Return } else { Key::Escape }));
            assert!(got.get().is_some());
            h.pump(60);
            assert!(ui.get_dialog_visible(), "second dialogue affiché");
            assert_eq!(ui.get_dialog_input(), "", "second champ vide");
            undo_all();
            assert_eq!(ui.get_dialog_input(), "", "annulation : rien de restauré (masqué={masked})");
            // Témoin : l'annulation fonctionne bien dans ce champ (le test est probant).
            h.key("a");
            assert_eq!(ui.get_dialog_input(), "a");
            chord(h, &[Key::Control], "z");
            assert_eq!(ui.get_dialog_input(), "", "Ctrl+Z annule la frappe « a » (masqué={masked})");
            undo_all();
            assert!(!ui.get_dialog_input().contains("SECRET"), "masqué={masked}");
            h.key(key_of(Key::Escape));
            assert!(got2.get().is_some() && !ui.get_dialog_visible());
            // Dialogue rouvert plus tard : vide aussi.
            let _ = h.open_dialog(spec(masked));
            undo_all();
            assert_eq!(ui.get_dialog_input(), "");
            h.key(key_of(Key::Escape));
        }
        // V5 I (revue) : secret tapé PUIS effacé au Retour arrière avant de
        // valider : le champ revient à "" sans changement externe détecté ; le
        // dialogue enchaîné ne doit pas pouvoir le restaurer par Ctrl+Z.
        let _ = h.open_dialog(spec(masked));
        for c in "SECRET-EFF".chars() {
            h.key(c.to_string());
        }
        for _ in 0..10 {
            h.key(key_of(Key::Backspace));
        }
        assert_eq!(ui.get_dialog_input(), "");
        let got2 = std::rc::Rc::new(std::cell::Cell::new(None));
        let g2 = std::rc::Rc::clone(&got2);
        h.app.dialog(spec(masked), move |_, r| g2.set(Some(r.button)));
        h.key(key_of(Key::Return));
        h.pump(60);
        assert!(ui.get_dialog_visible(), "dialogue enchaîné");
        undo_all();
        chord(h, &[Key::Control], "z");
        chord(h, &[Key::Control], "z");
        assert!(!ui.get_dialog_input().contains("SECRET"), "secret effacé restauré (masqué={masked})");
        assert_eq!(ui.get_dialog_input(), "");
        h.key(key_of(Key::Escape));
        assert!(got2.get().is_some());
    }
    // Après verrouillage / déverrouillage.
    let _ = h.open_dialog(spec(true));
    for c in "SECRET-LOCK".chars() {
        h.key(c.to_string());
    }
    h.app.lock_now();
    h.pump(60);
    assert_eq!(ui.get_dialog_input(), "", "saisie vidée au verrouillage");
    h.app.lock_hello();
    assert!(h.wait_for(5000, || ui.get_unlocked()), "déverrouillage attendu");
    h.pump(100);
    if ui.get_dialog_visible() {
        h.key(key_of(Key::Escape));
    }
    let _ = h.open_dialog(spec(true));
    undo_all();
    assert_eq!(ui.get_dialog_input(), "", "après verrouillage : rien de restauré");
    h.key(key_of(Key::Escape));
}

/// V5 D.3 : identifiants SOCKS masqués par défaut (aucune propriété ne
/// contient la valeur tant qu'elle est masquée), révélés sur « Afficher »,
/// remasqués à chaque remise à zéro ; aucun bouton « Copier ».
fn socks_credentials_masked_by_default(h: &Harness) {
    use sshclient_core::socks::SocksAuth;
    use sshclient_core::tunnel::{RunningTunnel, TunnelKind, TunnelSpec};
    let app = &h.app;
    let ui = &h.ui;
    let socks = |nom: &str, port| TunnelSpec {
        nom: nom.into(),
        session: "demo".into(),
        kind: TunnelKind::Socks,
        port_local: port,
        auth: true,
        ..TunnelSpec::default()
    };
    let id1 = app.st.borrow_mut().tun.list.upsert(&socks("Proxy1", 1081)).unwrap();
    let id2 = app.st.borrow_mut().tun.list.upsert(&socks("Proxy2", 1082)).unwrap();
    let auth = Arc::new(SocksAuth::generate().unwrap());
    let (user, pass) = (auth.user().to_owned(), auth.pass().to_owned());
    let start = |id: u64, a: Option<Arc<SocksAuth>>| {
        app.st.borrow_mut().tun.running.insert(id, (0, RunningTunnel::fake(1081, a, false)));
    };
    start(id1, Some(Arc::clone(&auth)));
    start(id2, Some(Arc::new(SocksAuth::generate().unwrap())));
    let pos = |id: u64| {
        i32::try_from(app.st.borrow().tun.list.list.iter().position(|t| t.id == id).unwrap()).unwrap()
    };
    let masked = || {
        ui.get_tf_cred_user() == CRED_MASK
            && ui.get_tf_cred_pass() == CRED_MASK
            && !ui.get_tf_cred_revealed()
            && !ui.get_tf_cred_pass().contains(pass.as_str())
    };
    let cleared =
        || ui.get_tf_cred_user().is_empty() && ui.get_tf_cred_pass().is_empty() && !ui.get_tf_cred_revealed();
    let revealed = || ui.get_tf_cred_user() == user.as_str() && ui.get_tf_cred_pass() == pass.as_str();
    let open_reveal = || {
        app.panel_open(Panel::Tunnels);
        h.pump(40);
        app.tunnels_select(pos(id1));
        h.pump(40);
        assert!(masked(), "masqué par défaut");
        app.tunnels_reveal_toggle();
        h.pump(40);
        assert!(revealed() && ui.get_tf_cred_revealed(), "« Afficher »");
    };

    // Masqué par défaut ; masque de longueur fixe (ne révèle pas la longueur).
    open_reveal();
    assert_ne!(CRED_MASK.chars().count(), pass.chars().count());
    // « Masquer » : la valeur disparaît des propriétés.
    app.tunnels_reveal_toggle();
    h.pump(40);
    assert!(masked(), "« Masquer »");
    // Changement de tunnel sélectionné.
    app.tunnels_reveal_toggle();
    app.tunnels_select(pos(id2));
    h.pump(40);
    assert!(masked() && !ui.get_tf_cred_pass().contains(pass.as_str()), "autre tunnel : masqué");
    app.tunnels_select(pos(id1));
    h.pump(40);
    assert!(masked(), "retour au premier tunnel : toujours masqué");
    // Fermeture du panneau.
    app.tunnels_reveal_toggle();
    h.pump(40);
    assert!(revealed());
    app.panel_close();
    h.pump(40);
    assert!(cleared(), "panneau fermé");
    open_reveal();
    // Changement de panneau.
    app.panel_open(Panel::Journal);
    h.pump(80);
    assert!(cleared(), "autre panneau");
    app.panel_close();
    open_reveal();
    // Arrêt du tunnel (le tunnel s'arrête : entrée retirée, comme `tunnel_ended`).
    app.st
        .borrow_mut()
        .tun
        .running
        .insert(id1, (0, RunningTunnel::fake(1081, Some(Arc::clone(&auth)), true)));
    app.refresh_tunnels_window();
    h.pump(40);
    assert!(cleared(), "tunnel arrêté");
    app.st.borrow_mut().tun.running.remove(&id1);
    app.refresh_tunnels_window();
    assert!(cleared());
    start(id1, Some(Arc::clone(&auth)));
    app.refresh_tunnels_window();
    h.pump(40);
    assert!(masked(), "redémarré : masqué (pas de révélation héritée)");
    // Verrouillage avec révélation active : vide, rien d'interrogeable ; au
    // déverrouillage, le panneau rouvert est MASQUÉ.
    app.tunnels_reveal_toggle();
    h.pump(40);
    assert!(revealed());
    app.lock_now();
    h.pump(60);
    assert!(cleared(), "verrouillé");
    assert_eq!(app.st.borrow().tun.revealed, None);
    app.tunnels_reveal_toggle();
    h.pump(40);
    assert!(cleared(), "« Afficher » sans effet verrouillé");
    app.lock_hello();
    assert!(h.wait_for(5000, || ui.get_unlocked()), "déverrouillage attendu");
    h.pump(100);
    assert_eq!(app.current_panel(), Some(Panel::Tunnels));
    assert!(masked(), "rouvert après déverrouillage : masqué");
    app.panel_close();
    app.st.borrow_mut().tun.running.clear();
}
