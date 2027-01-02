//! 7.1.5 étape 1 : tout ce que le verrouillage vide, figé. Chaque contenu est
//! d'abord REMPLI, puis vérifié vide À L'INSTANT du verrouillage (aucun tour de
//! boucle entre les deux) ; ce qui doit rester l'est aussi. Un seul banc par
//! processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::{Model, ModelRc, SharedString, VecModel};
use sshclient_app::controller::backup::{ImportItem, ItemKind};
use sshclient_app::controller::dialogs::DialogSpec;
use sshclient_app::controller::panel::Panel;
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::ui::AppWindow;

type TextProp = (&'static str, fn(&AppWindow, SharedString), fn(&AppWindow) -> SharedString);
type ListProp = (&'static str, fn(&AppWindow), fn(&AppWindow) -> usize);
type FlagProp = (&'static str, fn(&AppWindow, bool), fn(&AppWindow) -> bool);

macro_rules! texts {
    ($($set:ident $get:ident),* $(,)?) => {
        vec![$((stringify!($get), AppWindow::$set as fn(&AppWindow, SharedString),
                AppWindow::$get as fn(&AppWindow) -> SharedString)),*]
    };
}
macro_rules! flags {
    ($($set:ident $get:ident),* $(,)?) => {
        vec![$((stringify!($get), AppWindow::$set as fn(&AppWindow, bool),
                AppWindow::$get as fn(&AppWindow) -> bool)),*]
    };
}
/// Listes : remplies d'une ligne par défaut, puis comptées.
macro_rules! lists {
    ($($set:ident $get:ident),* $(,)?) => {
        vec![$((stringify!($get), (|ui| ui.$set(one())) as fn(&AppWindow),
                (|ui| ui.$get().row_count()) as fn(&AppWindow) -> usize)),*]
    };
}

fn one<T: Clone + Default + 'static>() -> ModelRc<T> {
    ModelRc::new(VecModel::from(vec![T::default()]))
}

/// Secrets et saisies sensibles, puis contenus non secrets des éléments fermés.
fn emptied_texts() -> Vec<TextProp> {
    texts![
        // Phrases de passe et mots de passe saisis.
        set_form_passphrase get_form_passphrase,
        set_dialog_input get_dialog_input,
        set_bk_pass1 get_bk_pass1,
        set_bk_pass2 get_bk_pass2,
        set_kg_pass1 get_kg_pass1,
        set_kg_pass2 get_kg_pass2,
        // Identifiants SOCKS affichés.
        set_tf_cred_user get_tf_cred_user,
        set_tf_cred_pass get_tf_cred_pass,
        // Panneaux : journal, tunnels, actions, hôtes connus.
        set_journal_info get_journal_info,
        set_tf_name get_tf_name,
        set_tf_session get_tf_session,
        set_tf_error get_tf_error,
        set_af_name get_af_name,
        set_af_session get_af_session,
        set_af_command get_af_command,
        set_af_args get_af_args,
        set_af_shortcut get_af_shortcut,
        set_af_error get_af_error,
        set_kh_info get_kh_info,
        set_kh_filter get_kh_filter,
        // Palette.
        set_palette_query get_palette_query,
        // Bilan de sécurité et connexion SSH (Réglages).
        set_prefs_sec_level get_prefs_sec_level,
        set_prefs_sec_cap get_prefs_sec_cap,
        set_prefs_sec_summary get_prefs_sec_summary,
        set_prefs_conn_alias get_prefs_conn_alias,
        set_prefs_conn_kex get_prefs_conn_kex,
        set_prefs_conn_host_key get_prefs_conn_host_key,
        set_prefs_conn_cipher get_prefs_conn_cipher,
        set_prefs_conn_mac get_prefs_conn_mac,
    ]
}

fn emptied_lists() -> Vec<ListProp> {
    lists![
        set_journal_lines get_journal_lines,
        set_tunnels_rows get_tunnels_rows,
        set_actions_items get_actions_items,
        set_kh_rows get_kh_rows,
        set_kh_sources get_kh_sources,
        set_palette_rows get_palette_rows,
        set_ctx_menu_entries get_ctx_menu_entries,
        set_prefs_sec_findings get_prefs_sec_findings,
    ]
}

/// Fenêtres, panneaux et états fermés ou remis à faux.
fn cleared_flags() -> Vec<FlagProp> {
    flags![
        set_palette_visible get_palette_visible,
        set_backup_visible get_backup_visible,
        set_import_visible get_import_visible,
        set_keygen_visible get_keygen_visible,
        set_tf_cred_revealed get_tf_cred_revealed,
        set_clean_view get_clean_view,
        set_prefs_sec_busy get_prefs_sec_busy,
        set_prefs_sec_has_score get_prefs_sec_has_score,
        set_prefs_conn_has get_prefs_conn_has,
        set_prefs_conn_pq get_prefs_conn_pq,
        set_lock_busy get_lock_busy,
    ]
}

fn vault_locked(h: &Harness) -> bool {
    h.app.ctx.vault.lock().unwrap().is_locked()
}

/// Remplit tout, avec le panneau `panel` ouvert.
fn fill(h: &Harness, panel: Panel) {
    let (app, ui) = (&h.app, &h.ui);
    app.panel_open(panel);
    assert!(h.wait_for(5000, || app.current_panel() == Some(panel)));
    app.palette_open();
    app.palette_query("s");
    app.session_menu(0, 1.0, 1.0);
    for (_, set, _) in emptied_texts() {
        set(ui, "contenu-de-test".into());
    }
    for (_, set, _) in emptied_lists() {
        set(ui);
    }
    for (_, set, _) in cleared_flags() {
        set(ui, true);
    }
    ui.set_prefs_sec_score(42);
    ui.set_prefs_sec_level_kind(2);
    ui.set_palette_selected(3);
    {
        let mut st = app.st.borrow_mut();
        st.menu.target = Some(sshclient_app::controller::menu::MenuTarget::Main);
        st.menu.flags = vec![(true, false)];
        st.clean_set_fullscreen = true;
        st.hello_verified_at = Some(std::time::Instant::now());
        st.backup.items = vec![ImportItem {
            kind: ItemKind::Session(0),
            name: "demo".into(),
            conflict: false,
            valid: Ok(()),
            include: true,
        }];
        st.tun.revealed = Some(1);
        st.backup.data = Some(Default::default());
    }
    for (name, _, get) in emptied_texts() {
        assert_eq!(get(ui), "contenu-de-test", "{name} rempli");
    }
    for (name, _, count) in emptied_lists() {
        assert_eq!(count(ui), 1, "{name} rempli");
    }
}

fn check_emptied(h: &Harness, what: &str) {
    let (app, ui) = (&h.app, &h.ui);
    for (name, _, get) in emptied_texts() {
        assert_eq!(get(ui), "", "{what} : {name}");
    }
    for (name, _, count) in emptied_lists() {
        assert_eq!(count(ui), 0, "{what} : {name}");
    }
    for (name, _, get) in cleared_flags() {
        assert!(!get(ui), "{what} : {name}");
    }
    assert_eq!(app.current_panel(), None, "{what}");
    assert_eq!((ui.get_prefs_sec_score(), ui.get_prefs_sec_level_kind()), (0, 0));
    assert_eq!(ui.get_palette_selected(), 0);
    assert_eq!(app.tidy_pending(), 0, "{what} : aucun vidage différé");
    let st = app.st.borrow();
    assert!(st.menu.target.is_none() && st.menu.flags.is_empty());
    assert!(st.pal.items.is_empty() && st.pal.shown.is_empty());
    assert!(st.backup.data.is_none() && st.backup.items.is_empty());
    assert!(st.tun.revealed.is_none());
    assert!(!st.clean_set_fullscreen);
    assert!(st.hello_verified_at.is_none(), "délai de grâce de Hello oublié");
    assert!(st.locked_now && st.unlocked);
}

#[test]
fn v715_lock_empties_exactly_this() {
    let h = Harness::new("v715-lock");
    let (app, ui) = (&h.app, &h.ui);
    let tab = app.create_tab(940_001, "demo", NewTab::Terminal, 0);
    app.with_term(tab, |t| t.shared.lock().feed(b"contenu du terminal"));
    app.refresh_tabs();
    assert!(!vault_locked(&h));

    for panel in Panel::ALL {
        fill(&h, panel);
        ui.set_form_alias("alias-en-cours".into());
        app.lock_now();
        // À l'instant même : aucun tour de boucle.
        check_emptied(&h, &format!("{panel:?}"));
        assert!(!ui.get_unlocked() && vault_locked(&h), "coffre fermé");
        // Conservés (cachés derrière l'écran de verrouillage) : onglets, terminal,
        // saisies non sensibles ; le panneau ouvert est retenu pour la réouverture.
        assert_eq!(app.st.borrow().tabs.len(), 1);
        assert_eq!(ui.get_form_alias(), "alias-en-cours");
        assert_eq!(app.st.borrow().last_panel, Some(panel));
        // Rien ne revient tout seul.
        h.pump(200);
        check_emptied(&h, &format!("{panel:?} (après 200 ms)"));
        app.lock_hello();
        assert!(h.wait_for(5000, || ui.get_unlocked()));
        assert!(!vault_locked(&h));
        assert!(h.wait_for(5000, || app.current_panel() == Some(panel)), "panneau rouvert");
        app.panel_close();
        h.pump(200);
    }

    // Dialogue avec saisie masquée : la saisie est vidée, la question reste posée.
    let answer = h.open_dialog(DialogSpec {
        title: "Phrase de passe".into(),
        buttons: vec!["OK".into(), "Annuler".into()],
        ..DialogSpec::default()
    });
    ui.set_dialog_input("saisie-de-test".into());
    app.lock_now();
    assert_eq!(ui.get_dialog_input(), "");
    assert!(ui.get_dialog_visible() && answer.get().is_none(), "question conservée, sans réponse");
    app.lock_hello();
    assert!(h.wait_for(5000, || ui.get_unlocked()));
    app.dialog_button(1);
    assert_eq!(answer.get(), Some(1));
}
