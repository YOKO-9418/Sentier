//! 7.1.5 étape 1 : « quelle commande fait quoi », figé AVANT la liste unique
//! des commandes. Chaque source (`Command` assignée, `AppCmd` de la palette,
//! identifiants de la barre de menus et des menus contextuels) est
//! EXÉCUTÉE dans l'application réelle et son effet observé, comparé à une table
//! exhaustive ; puis rien ne doit se passer sous un dialogue ni verrouillé.
//!
//! Non exécutés (ils ouvriraient une boîte de dialogue système ou un autre
//! programme) : « export-csv », « export-json », « install-key », « wt ».
//! Copier et coller : `ui_state_v715_paste.rs`. Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use std::sync::atomic::Ordering;

use harness::Harness;
use slint::{ComponentHandle, Model};
use sshclient_app::controller::dialogs::DialogSpec;
use sshclient_app::controller::palette::{AppCmd, PCmd, PItem, PaletteState};
use sshclient_app::controller::panel::Panel;
use sshclient_app::controller::tabs::{NewTab, TabKind};
use sshclient_app::settings::Settings;
use sshclient_app::slint_keys::key_press;
use sshclient_app::ui::IconName;
use sshclient_core::ports::fake::ScriptedAuthenticator;
use sshclient_core::ports::VerifyOutcome;
use sshclient_core::shortcuts::{Combo, Command, Key, Owner, Scope};
use sshclient_core::usercmd::UserCommand;

/// Connexions fictives des onglets du banc (aucune tâche réseau).
const CONN_A: u64 = 900_001;
const CONN_B: u64 = 900_002;

/// Ctrl+F12 : assignée tour à tour à chaque commande (libre par défaut).
const F12: &str = "\u{F70F}";

#[derive(Debug, Clone, PartialEq)]
struct Snap {
    unlocked: bool,
    form: bool,
    prefs: bool,
    panel: Option<Panel>,
    layout: i32,
    palette: bool,
    keygen: bool,
    /// Fenêtre de sauvegarde ouverte : import (vrai) ou export.
    backup: Option<bool>,
    shortcuts: bool,
    dialog: Option<String>,
    fullscreen: bool,
    clean: bool,
    menu_entries: usize,
    /// (identifiant, terminal) par groupe, puis onglet actif de chacun.
    tabs: Vec<Vec<(u64, bool)>>,
    active: (usize, Option<u64>),
    conns: usize,
    reach: u64,
    actions: usize,
    actions_canceled: bool,
    show_hidden: bool,
    quits: usize,
}

fn snap(h: &Harness) -> Snap {
    let (ui, st) = (&h.ui, h.app.st.borrow());
    let is_term = |id: &u64| st.tabs.iter().any(|t| t.id == *id && t.is_term());
    Snap {
        unlocked: ui.get_unlocked(),
        form: ui.get_form_visible(),
        prefs: ui.get_prefs_visible(),
        panel: h.app.current_panel(),
        layout: ui.get_layout(),
        palette: ui.get_palette_visible(),
        keygen: ui.get_keygen_visible(),
        backup: ui.get_backup_visible().then(|| ui.get_bk_import()),
        shortcuts: ui.get_shortcuts_visible(),
        dialog: ui.get_dialog_visible().then(|| ui.get_dialog_title().to_string()),
        fullscreen: ui.window().is_fullscreen(),
        clean: ui.get_clean_view(),
        menu_entries: ui.get_ctx_menu_entries().row_count(),
        tabs: st.groups.iter().map(|g| g.order.iter().map(|id| (*id, is_term(id))).collect()).collect(),
        active: (st.active_group, st.groups[st.active_group].active),
        conns: st.conns.len(),
        reach: st.reach.gen,
        actions: st.act.actions.list.len(),
        actions_canceled: st.status == sshclient_app::i18n::actions::canceled(0),
        show_hidden: st.settings.show_hidden,
        quits: harness::QUITS.load(Ordering::Relaxed),
    }
}

/// Effet observé, en mots (ordre fixe) ; vide = rien.
fn effect(a: &Snap, b: &Snap) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut on = |was: bool, is: bool, name: &str| {
        if was != is {
            out.push(if is { name.to_owned() } else { format!("fin {name}") });
        }
    };
    on(!a.unlocked, !b.unlocked, "verrouillé");
    on(a.form, b.form, "formulaire de session");
    on(a.prefs, b.prefs, "réglages");
    on(a.palette, b.palette, "palette");
    on(a.keygen, b.keygen, "génération de clé");
    on(a.shortcuts, b.shortcuts, "raccourcis");
    on(a.fullscreen, b.fullscreen, "plein écran");
    on(a.clean, b.clean, "mode épuré");
    on(a.show_hidden, b.show_hidden, "fichiers cachés");
    on(a.actions_canceled, b.actions_canceled, "actions annulées");
    if a.panel != b.panel {
        out.push(format!("panneau {:?}", b.panel));
    }
    if a.backup != b.backup {
        out.push(format!("sauvegarde import={:?}", b.backup));
    }
    if a.dialog != b.dialog {
        out.push(format!("dialogue {}", b.dialog.clone().unwrap_or_default()));
    }
    if a.layout != b.layout {
        out.push(format!("disposition {}", b.layout));
    }
    if a.reach != b.reach {
        out.push("statuts".into());
    }
    if a.actions != b.actions {
        out.push(format!("actions {}", b.actions));
    }
    if a.quits != b.quits {
        out.push("quitter".into());
    }
    let ids = |s: &Snap| s.tabs.concat();
    let (before, after) = (ids(a), ids(b));
    for (_, term) in after.iter().filter(|t| !before.contains(t)) {
        let conn = if b.conns > a.conns { ", nouvelle connexion" } else { "" };
        out.push(format!("+{}{conn}", if *term { "terminal" } else { "fichiers" }));
    }
    for _ in before.iter().filter(|t| !after.contains(t)) {
        out.push("onglet fermé".into());
    }
    // Onglet actif : par son rang dans l'ordre de DÉPART (0 à 3).
    let kept = before.len() == after.len() && after.iter().all(|t| before.contains(t));
    if kept && a.active != b.active {
        let rank = before.iter().position(|(id, _)| Some(*id) == b.active.1);
        out.push(format!("session {}", rank.map_or(0, |r| r + 1)));
    }
    out.join(" ; ")
}

/// État de départ : tout fermé, déverrouillé, fenêtré ; quatre onglets dans le
/// groupe A : console et vue Fichiers de la connexion A en 1 et 3, consoles de
/// B en 2 et 4 ; onglet 1 actif ; session « demo » sélectionnée.
fn reset(h: &Harness) {
    let (app, ui) = (&h.app, &h.ui);
    if !ui.get_unlocked() {
        app.lock_hello();
        assert!(h.wait_for(5000, || ui.get_unlocked()), "déverrouillage attendu");
    }
    app.menu_close();
    app.palette_close();
    app.form_cancel();
    app.prefs_cancel();
    app.keygen_cancel();
    app.backup_cancel();
    app.shortcuts_close();
    app.panel_close();
    app.st.borrow_mut().settings.show_hidden = false;
    for _ in 0..20 {
        if !ui.get_dialog_visible() {
            break;
        }
        // Dernier bouton : le choix sûr (annuler).
        app.dialog_button(-1);
    }
    let ids: Vec<u64> = app.st.borrow().tabs.iter().map(|t| t.id).collect();
    for id in ids {
        app.remove_tab(id);
    }
    ui.set_clean_view(false);
    app.st.borrow_mut().clean_set_fullscreen = false;
    if ui.window().is_fullscreen() {
        ui.window().set_fullscreen(false);
    }
    app.layout_changed(0);
    let t1 = app.create_tab(CONN_A, "demo", NewTab::Terminal, 0);
    app.create_tab(CONN_B, "demo", NewTab::Terminal, 0);
    app.create_tab(CONN_A, "demo", NewTab::Files, 0);
    app.create_tab(CONN_B, "demo", NewTab::Terminal, 0);
    app.st.borrow_mut().groups[0].active = Some(t1);
    app.refresh_tabs();
    ui.set_selected_session(demo_row(h));
    app.status("", false);
    h.pump(10);
    // Connexion lancée par la commande précédente et abandonnée ci-dessus : son
    // échec (port local fermé) était peut-être déjà en file ; aucun autre ne suit.
    while ui.get_dialog_visible()
        && ui.get_dialog_title() == sshclient_app::i18n::conns::connect_failed_title("")
    {
        app.dialog_button(-1);
    }
    assert!(
        !app.keys_blocked(),
        "état de départ : déverrouillé {}, dialogue « {} »",
        ui.get_unlocked(),
        ui.get_dialog_title()
    );
    assert_eq!(app.st.borrow().tabs.len(), 4);
}

fn demo_row(h: &Harness) -> i32 {
    let n = i32::try_from(h.app.st.borrow().rows.len()).unwrap();
    (0..n).find(|i| h.app.session_at(*i).is_some_and(|s| s.alias == "demo")).unwrap()
}

/// Effet de `f` depuis l'état de départ : immédiat, sinon attendu (le journal est
/// lu en tâche de fond) ; « rien » est confirmé après quelques tours de boucle.
fn run(h: &Harness, f: impl FnOnce()) -> String {
    run_for(h, "", f)
}

/// Idem, `want` étant l'effet attendu : non vide, il est attendu plus longtemps.
fn run_for(h: &Harness, want: &str, f: impl FnOnce()) -> String {
    reset(h);
    let before = snap(h);
    f();
    let mut got = effect(&before, &snap(h));
    if got.is_empty() {
        h.wait_for(if want.is_empty() { 60 } else { 10_000 }, || {
            got = effect(&before, &snap(h));
            !got.is_empty()
        });
    }
    got
}

fn bind(h: &Harness, c: Command, combo: Option<Combo>) {
    h.app.st.borrow_mut().act.set_combo(Owner::Command(c), combo);
}

/// Commandes assignables générales → effet. Celles de la console et de la vue
/// Fichiers : `ui_state_v715_shortcuts`, `ui_state_v715_files`.
fn command_table() -> Vec<(Command, &'static str)> {
    vec![
        (Command::LockNow, "verrouillé"),
        (Command::RefreshStatuses, "statuts"),
        (Command::NewSession, "formulaire de session"),
        (Command::Connect, "+terminal, nouvelle connexion"),
        (Command::OpenSftp, "+fichiers, nouvelle connexion"),
        (Command::ToggleFullscreen, "plein écran"),
        (Command::ToggleCleanView, "plein écran ; mode épuré"),
        (Command::NextSession, "session 2"),
        (Command::PrevSession, "session 4"),
        (Command::GoSession1, ""),
        (Command::GoSession2, "session 2"),
        (Command::GoSession3, "session 3"),
        (Command::GoSession4, "session 4"),
        (Command::GoSession5, ""),
        (Command::GoSession6, ""),
        (Command::GoSession7, ""),
        (Command::GoSession8, ""),
        (Command::GoSession9, ""),
        (Command::ToggleConsoleFiles, "session 3"),
        (Command::NewTerminal, "+terminal, nouvelle connexion"),
        (Command::CloseTab, "onglet fermé"),
        (Command::SideBySide, "disposition 1 ; session 3"),
        (Command::Palette, "palette"),
    ]
}

/// Commandes de la palette → effet.
fn app_cmd_table() -> Vec<(AppCmd, &'static str)> {
    vec![
        (AppCmd::NewSession, "formulaire de session"),
        (AppCmd::Lock, "verrouillé"),
        (AppCmd::SideBySide, "disposition 1 ; session 3"),
        (AppCmd::NewTerminal, "+terminal, nouvelle connexion"),
        (AppCmd::CloseTab, "onglet fermé"),
        (AppCmd::Prefs, "réglages"),
        (AppCmd::Panel(Panel::Journal), "panneau Some(Journal)"),
        (AppCmd::Panel(Panel::Tunnels), "panneau Some(Tunnels)"),
        (AppCmd::Panel(Panel::Actions), "panneau Some(Actions)"),
        (AppCmd::Panel(Panel::KnownHosts), "panneau Some(KnownHosts)"),
        (AppCmd::Fullscreen, "plein écran"),
        (AppCmd::CleanView, "plein écran ; mode épuré"),
        (AppCmd::RefreshStatuses, "statuts"),
        (AppCmd::Keygen, "génération de clé"),
        (AppCmd::BackupExport, "sauvegarde import=Some(false)"),
        (AppCmd::BackupImport, "sauvegarde import=Some(true)"),
        (AppCmd::Shortcuts, "raccourcis"),
        (AppCmd::CancelActions, "actions annulées"),
        (AppCmd::NextSession, "session 2"),
        (AppCmd::PrevSession, "session 4"),
        (AppCmd::ToggleConsoleFiles, "session 3"),
    ]
}

/// Barre de menus : (menu, identifiant, effet) ; `None` : non exécuté ici.
fn main_menu_table(about: &'static str) -> Vec<(i32, &'static str, Option<&'static str>)> {
    vec![
        (0, "session-new", Some("formulaire de session")),
        (0, "lock", Some("verrouillé")),
        (0, "export-csv", None),
        (0, "export-json", None),
        (0, "backup-export", Some("sauvegarde import=Some(false)")),
        (0, "backup-import", Some("sauvegarde import=Some(true)")),
        (0, "quit", Some("quitter")),
        (1, "refresh-statuses", Some("statuts")),
        (1, "palette", Some("palette")),
        (1, "fullscreen", Some("plein écran")),
        (1, "clean-view", Some("plein écran ; mode épuré")),
        (1, "session-next", Some("session 2")),
        (1, "session-prev", Some("session 4")),
        (1, "console-files", Some("session 3")),
        (2, "prefs", Some("réglages")),
        (2, "actions", Some("panneau Some(Actions)")),
        (2, "keygen", Some("génération de clé")),
        (2, "known-hosts", Some("panneau Some(KnownHosts)")),
        (2, "tunnels", Some("panneau Some(Tunnels)")),
        (2, "shortcuts", Some("raccourcis")),
        (2, "actions-cancel", Some("actions annulées")),
        (2, "journal", Some("panneau Some(Journal)")),
        (2, "about", Some(about)),
    ]
}

/// Anciens raccourcis fixes → (lettre avec Ctrl+Maj, effet) ; copier et coller ailleurs.
const SHORTCUTS: [(UserCommand, &str, &str); 4] = [
    (UserCommand::NewTerminal, "T", "+terminal, nouvelle connexion"),
    (UserCommand::CloseTab, "W", "onglet fermé"),
    (UserCommand::SideBySide, "D", "disposition 1 ; session 3"),
    (UserCommand::Palette, "P", "palette"),
];

fn menu_ids(h: &Harness) -> Vec<String> {
    let m = h.ui.get_ctx_menu_entries();
    m.iter().filter(|e| !e.separator).map(|e| e.id.to_string()).collect()
}

/// Exécute `cmd` comme une ligne choisie dans la palette ouverte.
fn palette_run(h: &Harness, cmd: PCmd) {
    let it = PItem { label: String::new(), icon: IconName::None, shortcut: String::new(), cmd };
    h.app.st.borrow_mut().pal = PaletteState { items: vec![it], shown: vec![0] };
    h.app.palette_run(0);
}

#[test]
fn v715_commands_do_exactly_this() {
    let settings = Settings { ui_animations: false, autolock_min: 0, ..Settings::default() };
    let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Verified], vec![]);
    let h = Harness::locked("v715-commands", settings, auth);
    assert!(h.wait_for(5000, || h.ui.get_unlocked()));
    let act = {
        let a = sshclient_core::actions::Action {
            nom: "essai".into(),
            session: "demo".into(),
            commande: "uptime".into(),
            confirmer: true,
            ..Default::default()
        };
        h.app.st.borrow_mut().act.actions.upsert(&a).unwrap()
    };
    assigned_commands(&h);
    palette_commands(&h);
    fixed_shortcuts(&h);
    main_menus(&h);
    context_menus(&h, act);
    refused_under_dialog_and_locked(&h, act);
}

/// `Command` : par les trois entrées clavier (terminal, reste de l'interface).
fn assigned_commands(h: &Harness) {
    let table = command_table();
    let general: Vec<Command> = Command::ALL.into_iter().filter(|c| c.scope() == Scope::Global).collect();
    assert_eq!(table.iter().map(|t| t.0).collect::<Vec<_>>(), general, "table exhaustive");
    let ctrl_f12 = Combo::new(true, false, false, Key::F(12));
    for (c, want) in table {
        bind(h, c, Some(ctrl_f12));
        let got = run(h, || assert!(h.app.global_key(F12, true, false, false, false)));
        assert_eq!(got, want, "{c:?} (interface)");
        let got = run(h, || assert!(h.app.term_key(0, F12, true, false, false)));
        assert_eq!(got, want, "{c:?} (terminal)");
        bind(h, c, c.default_combo());
        // Raccourci par défaut : même effet.
        if let Some(d) = c.default_combo() {
            let text = match d.key {
                Key::F(n) => char::from_u32(0xF703 + u32::from(n)).unwrap(),
                Key::Tab => '\t',
                Key::Char(ch) => ch,
                k => panic!("{k:?}"),
            };
            let text = text.to_string();
            let got = run(h, || assert!(h.app.global_key(&text, d.ctrl, d.alt, d.shift, d.win)));
            assert_eq!(got, want, "{c:?} (défaut)");
        }
    }
}

fn palette_commands(h: &Harness) {
    let table = app_cmd_table();
    // La palette propose exactement ces commandes, une fois chacune.
    reset(h);
    h.app.palette_open();
    let mut listed: Vec<AppCmd> = Vec::new();
    for i in &h.app.st.borrow().pal.items {
        if let PCmd::App(c) = i.cmd {
            assert!(!listed.contains(&c), "{c:?} en double");
            listed.push(c);
        }
    }
    assert_eq!(listed, table.iter().map(|t| t.0).collect::<Vec<_>>(), "table exhaustive");
    for (c, want) in table {
        assert_eq!(run_for(h, want, || palette_run(h, PCmd::App(c))), want, "{c:?}");
    }
    // Un panneau déjà ouvert le reste (la barre de menus, elle, le ferme).
    let got = run(h, || {
        palette_run(h, PCmd::App(AppCmd::Panel(Panel::Journal)));
        assert!(h.wait_for(5000, || h.app.current_panel() == Some(Panel::Journal)));
        palette_run(h, PCmd::App(AppCmd::Panel(Panel::Journal)));
    });
    assert_eq!(got, "panneau Some(Journal)");
    // Autres lignes : session, onglet, action.
    let conn = "+terminal, nouvelle connexion";
    assert_eq!(run(h, || palette_run(h, PCmd::Connect("demo".into()))), conn);
    assert_eq!(run(h, || palette_run(h, PCmd::Files("demo".into()))), "+fichiers, nouvelle connexion");
    assert_eq!(run(h, || palette_run(h, PCmd::Connect("inconnue".into()))), "");
    let third = |h: &Harness| h.app.st.borrow().groups[0].order[2];
    assert_eq!(run(h, || palette_run(h, PCmd::Tab(third(h)))), "session 3");
}

fn fixed_shortcuts(h: &Harness) {
    for (s, letter, want) in SHORTCUTS {
        assert_eq!(run(h, || h.app.run_command(s)), want, "{s:?}");
        for t in [letter.to_owned(), letter.to_lowercase()] {
            let got = run(h, || assert!(h.app.global_key(&t, true, false, true, false)));
            assert_eq!(got, want, "Ctrl+Maj+{t} (interface)");
            let got = run(h, || assert!(h.app.term_key(0, &t, true, false, true)));
            assert_eq!(got, want, "Ctrl+Maj+{t} (terminal)");
        }
    }
    // Vue Fichiers active : mêmes raccourcis fixes ; Ctrl+Maj+C et V n'y font rien.
    let files = |h: &Harness, t: &str| {
        h.app.tab_select(0, 2);
        h.app.files_key(0, t, true, false, true)
    };
    assert!(run(h, || assert!(files(h, "P"))).starts_with("palette"));
    for t in ["C", "V"] {
        assert_eq!(run(h, || assert!(!files(h, t))), "session 3", "{t}");
        assert_eq!(run(h, || assert!(!h.app.global_key(t, true, false, true, false))), "", "{t}");
    }
}

fn main_menus(h: &Harness) {
    let about = {
        reset(h);
        h.app.about_open();
        format!("dialogue {}", h.ui.get_dialog_title())
    };
    let table = main_menu_table(Box::leak(about.into_boxed_str()));
    for which in 0..3 {
        reset(h);
        h.app.main_menu(which, 0.0, 0.0);
        let want: Vec<&str> = table.iter().filter(|t| t.0 == which).map(|t| t.1).collect();
        assert_eq!(menu_ids(h), want, "menu {which} : table exhaustive");
    }
    for (which, id, want) in table {
        let Some(want) = want else { continue };
        let by_menu = run_for(h, want, || {
            h.app.main_menu(which, 0.0, 0.0);
            h.app.menu_activated(id);
        });
        assert_eq!(by_menu, want, "{id}");
        // Rappel direct de l'interface (« lock » y a son propre rappel).
        let want = if id == "lock" { "" } else { want };
        assert_eq!(run_for(h, want, || h.app.menu(id)), want, "{id} (direct)");
    }
    // Barre de menus : un second choix du même panneau le ferme.
    for id in ["journal", "tunnels", "actions", "known-hosts"] {
        let twice = run(h, || {
            h.app.menu(id);
            assert!(h.wait_for(5000, || h.app.current_panel().is_some()), "{id}");
            h.app.menu(id);
        });
        assert_eq!(twice, "", "{id} deux fois");
    }
    for id in ["", "inconnu", "Lock", "session-new "] {
        assert_eq!(run(h, || h.app.menu(id)), "", "{id:?}");
    }
}

/// Ouvre un menu contextuel, vérifie ses identifiants, active `id`.
fn context(h: &Harness, open: &dyn Fn(&Harness), ids: &[&str], id: &str) -> String {
    reset(h);
    open(h);
    assert_eq!(menu_ids(h), ids, "table exhaustive");
    let before = snap(h);
    h.app.menu_activated(id);
    // Lignes vidées à l'activation : seul changement attendu en plus.
    let after = snap(h);
    assert_eq!(after.menu_entries, 0, "{id} : lignes vidées");
    effect(&before, &after)
}

const SESSION_IDS: [&str; 10] = [
    "terminal",
    "files",
    "new-conn",
    "wt",
    "fav",
    "install-key",
    "details",
    "edit",
    "reset-layout",
    "delete",
];
const TAB_IDS: [&str; 5] = ["new-term", "files", "new-conn", "move", "close"];
const ACTION_IDS: [&str; 4] = ["run", "edit", "duplicate", "delete"];

fn context_menus(h: &Harness, act: u64) {
    use sshclient_app::i18n;
    let act_i = i32::try_from(act).unwrap();
    let session = |h: &Harness| h.app.session_menu(demo_row(h), 1.0, 1.0);
    let del = format!("dialogue {}", i18n::sessions::delete_title("demo"));
    for (id, want) in [
        ("terminal", "+terminal, nouvelle connexion"),
        ("files", "+fichiers, nouvelle connexion"),
        ("new-conn", "+terminal, nouvelle connexion"),
        ("edit", "formulaire de session"),
        ("delete", &del),
        ("inconnu", ""),
        ("", ""),
    ] {
        assert_eq!(context(h, &session, &SESSION_IDS, id), want, "session : {id}");
    }
    // Effets hors de l'instantané : message, favori enregistré, détails.
    context(h, &session, &SESSION_IDS, "reset-layout");
    assert_eq!(h.ui.get_status_left(), i18n::tabs::layout_reset("demo"));
    let fav = || h.app.ctx.meta.lock().unwrap().get("demo").favori;
    for want in [true, false] {
        context(h, &session, &SESSION_IDS, "fav");
        assert!(h.wait_for(5000, || fav() == want), "favori {want}");
        h.pump(60);
    }
    context(h, &session, &SESSION_IDS, "details");
    assert!(h.wait_for(5000, || h.ui.get_dialog_visible()), "détails");

    let tab = |h: &Harness| h.app.tab_menu(0, 0, 1.0, 1.0);
    for (id, want) in [
        ("new-term", "+terminal, nouvelle connexion"),
        ("files", "+fichiers, nouvelle connexion"),
        ("new-conn", "+terminal, nouvelle connexion"),
        ("close", "onglet fermé"),
        ("inconnu", ""),
    ] {
        assert_eq!(context(h, &tab, &TAB_IDS, id), want, "onglet : {id}");
    }
    assert!(context(h, &tab, &TAB_IDS, "move").contains("disposition 1"));
    assert_eq!(h.app.st.borrow().groups[1].order.len(), 1, "déplacé dans l'autre groupe");

    let action = |h: &Harness| h.app.action_menu(act_i, 1.0, 1.0);
    assert!(context(h, &action, &ACTION_IDS, "run").starts_with("dialogue "), "confirmation");
    assert!(h.app.st.borrow().act.running.is_empty(), "rien lancé sans confirmation");
    assert_eq!(context(h, &action, &ACTION_IDS, "edit"), "panneau Some(Actions)");
    assert_eq!(context(h, &action, &ACTION_IDS, "duplicate"), "actions 2");
    let copy = h.app.st.borrow().act.actions.list.iter().map(|a| a.id).find(|id| *id != act).unwrap();
    h.app.st.borrow_mut().act.actions.remove(copy);
    let del = format!("dialogue {}", i18n::actions::delete_title("essai"));
    assert_eq!(context(h, &action, &ACTION_IDS, "delete"), del);

    // Vue Fichiers (sans connexion) : menu de fichiers et menu « Affichage ».
    let files = |h: &Harness| {
        h.app.tab_select(0, 2);
        h.app.files_menu(0, 0, -1, true, 1.0, 1.0);
    };
    let ids = ["copy", "move", "rename", "mkdir", "props", "refresh", "delete"];
    assert!(context(h, &files, &ids, "mkdir").starts_with("dialogue "), "nouveau dossier");
    assert_eq!(context(h, &files, &ids, "inconnu"), "");
    let view = |h: &Harness| {
        h.app.tab_select(0, 2);
        h.app.files_view_menu(0, 1.0, 1.0);
    };
    assert_eq!(context(h, &view, &["hide-local", "show-hidden"], "show-hidden"), "fichiers cachés");
    let id = h.app.st.borrow().groups[0].order[2];
    let hidden = |h: &Harness, id: u64| {
        let st = h.app.st.borrow();
        st.tabs.iter().any(|t| t.id == id && matches!(&t.kind, TabKind::Files(f) if f.hide_local))
    };
    assert!(!hidden(h, id));
    context(h, &view, &["hide-local", "show-hidden"], "hide-local");
    let id = h.app.st.borrow().groups[0].order[2];
    assert!(hidden(h, id), "panneau local masqué");

    // Terminal : copier et coller ; barre d'état : annuler les actions.
    let term = |h: &Harness| assert!(h.app.term_menu(0, false, 1.0, 1.0));
    assert_eq!(context(h, &term, &["copy", "paste"], "inconnu"), "");
    let running = |h: &Harness| h.app.running_actions_menu(1.0, 1.0);
    assert_eq!(context(h, &running, &["cancel"], "cancel"), "actions annulées");
    assert_eq!(context(h, &running, &["cancel"], "inconnu"), "");
    // Aucun menu ouvert : aucune cible, rien.
    assert_eq!(run(h, || h.app.menu_activated("lock")), "");
}

/// Toutes les sources, une par une : rien sous une fenêtre modale, rien verrouillé.
fn refused_under_dialog_and_locked(h: &Harness, act: u64) {
    let ctrl_f12 = Combo::new(true, false, false, Key::F(12));
    let act_i = i32::try_from(act).unwrap();
    let nothing = |h: &Harness, what: &str| {
        let base = snap(h);
        let check = |label: &str| {
            assert_eq!(snap(h), base, "{what} : {label}");
        };
        for (c, _) in command_table() {
            bind(h, c, Some(ctrl_f12));
            assert!(h.app.global_key(F12, true, false, false, false), "touche consommée");
            check(&format!("{c:?} (interface)"));
            assert!(h.app.term_key(0, F12, true, false, false), "touche consommée");
            check(&format!("{c:?} (terminal)"));
            assert!(h.app.files_key(0, F12, true, false, false), "touche consommée");
            check(&format!("{c:?} (fichiers)"));
            assert!(!h.app.user_shortcut(&key_press(F12, true, false, false, false), true));
            check(&format!("{c:?} (assigné)"));
            bind(h, c, c.default_combo());
        }
        for letter in ["T", "W", "D", "P", "C", "V"] {
            assert!(h.app.global_key(letter, true, false, true, false));
            assert!(h.app.term_key(0, letter, true, false, true));
            assert!(h.app.files_key(0, letter, true, false, true));
            check(&format!("Ctrl+Maj+{letter}"));
        }
        assert!(h.app.term_key(0, "v", true, false, false), "Ctrl+V consommé");
        check("Ctrl+V");
        for (c, _) in app_cmd_table() {
            palette_run(h, PCmd::App(c));
            check(&format!("palette {c:?}"));
        }
        for cmd in [PCmd::Connect("demo".into()), PCmd::Files("demo".into()), PCmd::Action(act)] {
            palette_run(h, cmd.clone());
            check(&format!("palette {cmd:?}"));
        }
        // Aucun menu ne s'ouvre (donc aucune ligne à activer).
        for which in 0..3 {
            h.app.main_menu(which, 0.0, 0.0);
            check("barre de menus");
        }
        h.app.session_menu(demo_row(h), 1.0, 1.0);
        h.app.tab_menu(0, 0, 1.0, 1.0);
        h.app.tab_add_menu(0, 1.0, 1.0);
        h.app.tab_list_menu(0, 1.0, 1.0);
        h.app.action_menu(act_i, 1.0, 1.0);
        h.app.running_actions_menu(1.0, 1.0);
        h.app.term_menu(0, false, 1.0, 1.0);
        assert!(h.app.st.borrow().menu.target.is_none(), "{what} : aucun menu ouvert");
        for (_, id, _) in main_menu_table("") {
            h.app.menu_activated(id);
            check(&format!("menu {id}"));
        }
        h.app.palette_open();
        h.app.palette_open_sessions();
        check("palette");
    };

    // Un menu ouvert AVANT un dialogue : son choix est refusé.
    for (which, id, _) in main_menu_table("") {
        reset(h);
        h.app.main_menu(which, 0.0, 0.0);
        let _ = h.open_dialog(DialogSpec {
            title: "Confirmation".into(),
            text: "x".into(),
            buttons: vec!["Annuler".into()],
            ..DialogSpec::default()
        });
        let before = snap(h);
        h.app.menu_activated(id);
        assert_eq!(effect(&before, &snap(h)), "", "{id} sous un dialogue");
    }

    // Chaque fenêtre modale refuse tout.
    type Open<'a> = &'a dyn Fn(&Harness);
    let modals: [(&str, Open); 6] = [
        ("dialogue", &|h| h.app.about_open()),
        ("formulaire", &|h| h.app.session_new()),
        ("réglages", &|h| h.app.prefs_open()),
        ("raccourcis", &|h| h.app.shortcuts_open()),
        ("génération de clé", &|h| h.app.keygen_open()),
        ("sauvegarde", &|h| h.app.backup_export_open()),
    ];
    for (name, open) in modals {
        reset(h);
        open(h);
        assert!(h.app.keys_blocked(), "{name}");
        nothing(h, name);
    }

    // Verrouillé : tout refusé ; « Quitter » seul reste permis au rappel direct.
    reset(h);
    h.app.lock_now();
    assert!(h.app.keys_blocked());
    nothing(h, "verrouillé");
    for (_, id, _) in main_menu_table("") {
        let before = snap(h);
        h.app.menu(id);
        let want = if id == "quit" { "quitter" } else { "" };
        assert_eq!(effect(&before, &snap(h)), want, "{id} verrouillé");
    }
    reset(h);
}
