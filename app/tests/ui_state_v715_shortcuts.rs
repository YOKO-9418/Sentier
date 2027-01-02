//! 7.1.5 : raccourcis de la console (Ctrl+A, C, X, Ctrl+Maj+A) et page
//! « Raccourcis » des Réglages, où tous sont modifiables.
//!
//! Copier écrit dans le presse-papiers : cette partie ne s'exécute QUE dans la CI
//! (variable `CI`), jamais sur un poste. Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, Model};
use sshclient_app::controller::backup::{ImportItem, ItemKind};
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::i18n::actions as tx;
use sshclient_app::i18n::tabs as tabs_tx;
use sshclient_app::prefs_tabs::{TAB_KEYBOARD, TAB_SHORTCUTS, TAB_UI_GENERAL};
use sshclient_app::settings::Settings;
use sshclient_app::term::session::TermCmd;
use sshclient_app::ui::KeyHints;
use sshclient_core::backup::BackupData;
use sshclient_core::shortcuts::{Bindings, Combo, Command, Owner};
use tokio::sync::mpsc;

type Rx = mpsc::Receiver<TermCmd>;

fn sent(rx: &mut Rx) -> Vec<u8> {
    let mut out = Vec::new();
    while let Ok(c) = rx.try_recv() {
        if let TermCmd::Input(b) = c {
            out.extend(b);
        }
    }
    out
}

/// Ctrl+touche (Maj en plus si majuscule) dans la console, comme Slint la livre.
fn ctrl(h: &Harness, t: &str) {
    let shift = t.chars().any(char::is_uppercase);
    assert!(h.app.term_key(0, t, true, false, shift), "Ctrl+{t} consommé");
}

fn combo(s: &str) -> Combo {
    Combo::parse(s).unwrap()
}

fn of(h: &Harness, c: Command) -> Option<Combo> {
    h.app.st.borrow().act.combo_of(Owner::Command(c))
}

#[test]
fn v715_console_shortcuts_and_settings_page() {
    let settings = Settings { ui_animations: false, autolock_min: 0, ..Settings::default() };
    let h = Harness::with_settings("v715-shortcuts", settings);
    let id = h.app.create_tab(960_001, "demo", NewTab::Terminal, 0);
    h.app.refresh_tabs();
    h.pump(60);
    let (tx_in, mut rx) = mpsc::channel(256);
    h.app.with_term(id, |t| t.tx = Some(tx_in)).unwrap();
    console(&h, id, &mut rx);
    if std::env::var_os("CI").is_some() {
        copy_and_cut(&h, id, &mut rx);
    } else {
        eprintln!("copie non exécutée hors CI (elle écrirait dans le presse-papiers du poste)");
    }
    settings_page(&h, id, &mut rx);
    keyboard_layout(&h, id, &mut rx);
    // Applique les Réglages (langue comprise) : après les textes comparés ci-dessus.
    select_command_first(&h, id, &mut rx);
    refused_input_changes_nothing(&h, id, &mut rx);
    clean_view_always_has_an_exit(&h);
    imported_shortcuts_apply_now(&h);
    nothing_left_when_locked(&h);
}

/// Audit S-2 : verrouillé pendant une capture : lignes et capture vidées ; la fenêtre
/// restée ouverte est remplie à neuf au déverrouillage.
fn nothing_left_when_locked(h: &Harness) {
    h.app.shortcuts_open();
    pick(h, Command::LockNow);
    h.app.shortcuts_start();
    h.app.lock_now();
    assert!(!h.ui.get_unlocked());
    assert!(!h.ui.get_shortcuts_capturing());
    assert_eq!(h.ui.get_shortcuts_rows().row_count(), 0);
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()), "déverrouillage");
    assert_eq!(h.ui.get_shortcuts_rows().row_count(), Command::ALL.len());
    assert!(!h.ui.get_shortcuts_capturing());
    h.app.shortcuts_close();
}

/// Avant : ceux en mémoire restaient, et écrasaient l'import au premier changement.
fn imported_shortcuts_apply_now(h: &Harness) {
    let before = of(h, Command::Palette);
    let import = |include: bool| {
        {
            let mut st = h.app.st.borrow_mut();
            st.backup.data = Some(BackupData {
                version: 1,
                raccourcis: serde_json::json!({"raccourcis": {"verrouiller": "Ctrl+Alt+L", "palette": ""}}),
                ..BackupData::default()
            });
            st.backup.items = vec![ImportItem {
                kind: ItemKind::Shortcuts,
                name: String::new(),
                conflict: true,
                valid: Ok(()),
                include,
            }];
        }
        h.app.import_apply();
        assert!(h.wait_for(5000, || h.ui.get_dialog_visible()), "compte rendu");
        h.app.dialog_button(0);
    };
    import(false);
    assert_eq!((of(h, Command::LockNow), of(h, Command::Palette)), (None, before), "non choisis");
    import(true);
    assert_eq!(of(h, Command::LockNow), Some(combo("Ctrl+Alt+L")));
    assert_eq!(of(h, Command::Palette), Some(combo("Ctrl+Maj+P")), "palette jamais vide");
}

fn feed(h: &Harness, id: u64, b: &[u8]) {
    h.app.with_term(id, |t| t.shared.lock().feed(b)).unwrap();
}

fn selection(h: &Harness, id: u64) -> Option<String> {
    h.app.with_term(id, |t| t.shared.lock().selection_text()).unwrap()
}

fn console(h: &Harness, id: u64, rx: &mut Rx) {
    // Sans sélection : Ctrl+C interrompt ; Ctrl+X n'envoie rien et le dit (2027-01-01 : ^X
    // laissait le shell en attente d'une suite, la touche d'après était avalée).
    ctrl(h, "c");
    ctrl(h, "x");
    assert_eq!(sent(rx), [0x03]);
    assert_eq!(h.ui.get_status_left(), tabs_tx::nothing_to_cut());
    stopped_output_resumes(h, id, rx);
    // Ctrl+Maj+C sans sélection : rien, jamais ^C.
    ctrl(h, "C");
    assert!(sent(rx).is_empty());
    // Ctrl+A, réglage coupé : tout, historique compris ; rien au serveur.
    h.app.st.borrow_mut().settings.select_command_first = false;
    let mut all: Vec<String> = (0..200).map(|i| format!("ligne {i}")).collect();
    feed(h, id, all.join("\r\n").as_bytes());
    ctrl(h, "a");
    assert_eq!(selection(h, id).unwrap(), all.join("\n"));
    assert!(sent(rx).is_empty(), "Ctrl+A n'envoie rien");
    // Taper retire la sélection et part normalement.
    assert!(h.app.term_key(0, "k", false, false, false));
    assert_eq!((selection(h, id), sent(rx)), (None, b"k".to_vec()));
    // Début de ligne : Ctrl+Maj+A envoie ^A ; touche Début inchangée.
    ctrl(h, "A");
    assert!(h.app.term_key(0, "\u{F729}", false, false, false));
    assert_eq!(sent(rx), b"\x01\x1b[H");
    // Programme plein écran (vim, nano, tmux) : Ctrl+A est à lui.
    feed(h, id, b"\x1b[?1049h");
    ctrl(h, "a");
    ctrl(h, "x");
    assert_eq!((selection(h, id), sent(rx)), (None, vec![0x01, 0x18]), "Ctrl+X quitte nano");
    feed(h, id, b"\x1b[?1049l");
    // Sous un dialogue ou verrouillé : rien, ni au serveur ni à l'écran.
    h.app.about_open();
    for t in ["a", "c", "x", "v", "A"] {
        ctrl(h, t);
    }
    h.app.dialog_button(-1);
    assert_eq!((selection(h, id), sent(rx)), (None, vec![]));
    // Ctrl+0 : local si le zoom est actif, sinon au serveur.
    ctrl(h, "0");
    assert!(sent(rx).is_empty());
    h.app.st.borrow_mut().settings.wheel_zoom = false;
    ctrl(h, "0");
    assert_eq!(sent(rx), b"0");
    h.app.st.borrow_mut().settings.wheel_zoom = true;
    h.app.st.borrow_mut().settings.select_command_first = true;
    all.clear();
}

/// 2027-01-01 : Ctrl+S (XOFF) fige l'affichage du serveur ; la touche suivante le reprend.
fn stopped_output_resumes(h: &Harness, id: u64, rx: &mut Rx) {
    let resumed = tabs_tx::output_resumed();
    let key = |t: &str| assert!(h.app.term_key(0, t, false, false, false));
    ctrl(h, "s");
    key("a");
    assert_eq!(sent(rx), b"\x13a", "réponse peut-être en route");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    key("b");
    key("c");
    assert_eq!(sent(rx), b"\x11bc", "repris une seule fois");
    assert_eq!(h.ui.get_status_left(), resumed);
    // Le serveur a répondu (`stty -ixon`), ou programme plein écran : rien d'ajouté.
    for answer in [&b"(i-search)"[..], b"\x1b[?1049h"] {
        h.app.status("", false);
        ctrl(h, "s");
        feed(h, id, answer);
        std::thread::sleep(std::time::Duration::from_millis(1100));
        key("d");
        assert_eq!(sent(rx), b"\x13d");
        assert_ne!(h.ui.get_status_left(), resumed);
    }
    feed(h, id, b"\x1b[?1049l\r\x1b[2K");
}

const PROMPT: &str = "user@example:~ $ ";

/// Nouvelle invite, puis `text` tapé et renvoyé par le serveur.
fn type_command(h: &Harness, id: u64, rx: &mut Rx, text: &str) {
    assert!(h.app.term_key(0, "\n", false, false, false));
    feed(h, id, format!("\r\n{PROMPT}").as_bytes());
    for c in text.chars() {
        assert!(h.app.term_key(0, &c.to_string(), false, false, false));
        feed(h, id, c.to_string().as_bytes());
    }
    sent(rx);
}

/// Demande de l'utilisateur (2026-12-27) : Ctrl+A : la commande tapée, puis tout.
fn select_command_first(h: &Harness, id: u64, rx: &mut Rx) {
    feed(h, id, b"\x1b[2J\x1b[3J\x1b[HBienvenue");
    type_command(h, id, rx, "ls -l");
    let all = format!("Bienvenue\n{PROMPT}ls -l");
    ctrl(h, "a");
    assert_eq!(selection(h, id).as_deref(), Some("ls -l"));
    // Touche tenue : rien de plus ; second appui : tout ; puis de nouveau la commande.
    let hints = h.ui.global::<KeyHints>();
    hints.set_repeat(true);
    ctrl(h, "a");
    hints.set_repeat(false);
    assert_eq!(selection(h, id).as_deref(), Some("ls -l"));
    ctrl(h, "a");
    assert_eq!(selection(h, id).as_deref(), Some(all.as_str()));
    ctrl(h, "a");
    assert_eq!(selection(h, id).as_deref(), Some("ls -l"));
    // Rien de tapé : tout dès le premier appui.
    type_command(h, id, rx, "");
    ctrl(h, "a");
    assert_eq!(selection(h, id), Some(format!("{all}\n{}", PROMPT.trim_end())));
    // Commande à part, à qui l'on donne un raccourci : la commande seule, réglage coupé.
    let own = Owner::Command(Command::TermSelectCommand);
    assert_eq!(of(h, Command::TermSelectCommand), None, "aucun raccourci au départ");
    h.app.st.borrow_mut().settings.select_command_first = false;
    h.app.st.borrow_mut().act.set_combo(own, Some(combo("Ctrl+Maj+L")));
    ctrl(h, "L");
    assert_eq!(selection(h, id), None);
    assert_eq!(h.ui.get_status_left(), tabs_tx::no_command_typed());
    type_command(h, id, rx, "pwd");
    for _ in 0..2 {
        ctrl(h, "L");
        assert_eq!(selection(h, id).as_deref(), Some("pwd"));
    }
    ctrl(h, "a");
    assert!(selection(h, id).unwrap().starts_with("Bienvenue"), "réglage coupé : tout");
    h.app.st.borrow_mut().act.set_combo(own, None);
    // Case de la page Comportement : lue, appliquée.
    h.app.prefs_open();
    assert!(!h.ui.get_prefs_select_command_first());
    h.ui.set_prefs_select_command_first(true);
    h.app.prefs_apply();
    assert!(h.app.st.borrow().settings.select_command_first);
    assert!(sent(rx).is_empty(), "rien au serveur");
    h.app.with_term(id, |t| t.shared.lock().clear_selection()).unwrap();
}

/// Relecture E (E-38) : une saisie refusée (file pleine) ne compte pas : la commande
/// affichée reste celle en cours, et rien n'est « en attente » côté shell.
fn refused_input_changes_nothing(h: &Harness, id: u64, rx: &mut Rx) {
    type_command(h, id, rx, "ls -l");
    let mut n = 0;
    while h.app.with_term(id, |t| t.tx.as_ref().is_some_and(|tx| tx.capacity() > 0)).unwrap() {
        assert!(h.app.term_key(0, "x", false, false, false));
        n += 1;
        assert!(n < 100_000, "file sans fin");
    }
    assert!(h.app.term_key(0, "\n", false, false, false));
    assert!(h.app.term_key(0, "x", true, false, false));
    assert!(!h.app.with_term(id, |t| t.literal_armed).unwrap());
    h.app.st.borrow_mut().settings.select_command_first = true;
    ctrl(h, "a");
    assert_eq!(selection(h, id).as_deref(), Some("ls -l"));
    assert_eq!(sent(rx).len(), n, "rien de plus au serveur");
    h.app.with_term(id, |t| t.shared.lock().clear_selection()).unwrap();
}

fn copy_and_cut(h: &Harness, id: u64, rx: &mut Rx) {
    let clip = || sshclient_platform::clipboard::get_text();
    for key in ["c", "x"] {
        assert!(h.wait_for(5000, || sshclient_platform::clipboard::set_text("témoin")));
        feed(h, id, b"\x1b[2J\x1b[3J\x1b[Habc");
        ctrl(h, "a");
        ctrl(h, key);
        assert_eq!(clip().as_deref(), Some("abc"), "Ctrl+{key} copie");
        assert_eq!(selection(h, id), None, "Ctrl+{key} désélectionne");
        assert!(sent(rx).is_empty(), "Ctrl+{key} n'envoie rien");
        // Touche TENUE : la répétition n'interrompt pas le programme…
        let hints = h.ui.global::<KeyHints>();
        hints.set_repeat(true);
        for _ in 0..5 {
            ctrl(h, key);
        }
        assert!(sent(rx).is_empty(), "Ctrl+{key} tenu");
        // … un nouvel appui, si.
        hints.set_repeat(false);
        ctrl(h, key);
        let interrupts: &[u8] = if key == "c" { &[0x03] } else { &[] };
        assert_eq!(sent(rx), interrupts);
        // Tenu sans copie juste avant : Ctrl+C envoyé, comme toute touche répétée.
        hints.set_repeat(true);
        ctrl(h, key);
        hints.set_repeat(false);
        assert_eq!(sent(rx), interrupts);
    }
    // Commande tapée : Ctrl+C la copie seulement, Ctrl+X la coupe (un Retour arrière par caractère).
    type_command(h, id, rx, "ls -l");
    ctrl(h, "a");
    ctrl(h, "c");
    assert_eq!((clip().as_deref(), sent(rx)), (Some("ls -l"), vec![]));
    ctrl(h, "a");
    ctrl(h, "x");
    assert_eq!((clip().as_deref(), sent(rx)), (Some("ls -l"), vec![0x7f; 5]));
    feed(h, id, b"\x1b[5D\x1b[K");
    // ^X parti au serveur (raccourci « couper » retiré), ou Échap : ^G l'annule avant la coupe
    // (sinon bash lirait ^X^E : éditeur ouvert, commande EXÉCUTÉE à sa fermeture).
    let cut = Owner::Command(Command::TermCut);
    for (key, ctrl_key, byte) in [("x", true, 0x18), ("\u{1b}", false, 0x1b)] {
        type_command(h, id, rx, "ls -l");
        h.app.st.borrow_mut().act.set_combo(cut, None);
        assert!(h.app.term_key(0, key, ctrl_key, false, false));
        h.app.st.borrow_mut().act.set_combo(cut, Some(combo("Ctrl+X")));
        assert_eq!(sent(rx), [byte]);
        for want in [&b"\x07\x7f\x7f\x7f\x7f\x7f"[..], b"\x7f\x7f\x7f\x7f\x7f"] {
            ctrl(h, "a");
            ctrl(h, "x");
            assert_eq!(sent(rx), want);
        }
        feed(h, id, b"\x1b[5D\x1b[K");
    }
    // Texte collé, mis en surbrillance par le shell : Ctrl+X seul le coupe, autant de fois
    // que voulu ; Ctrl+C interrompt toujours ; touche en attente, ou surbrillance sans
    // collage : rien n'est coupé ni envoyé.
    type_command(h, id, rx, "ls ");
    feed(h, id, b"\x1b[?2004h");
    let paste = |rx: &mut Rx| {
        ctrl(h, "v");
        assert_eq!(sent(rx), b"\x1b[200~-l\x1b[201~");
        feed(h, id, b"\x1b[7m-l\x1b[27m");
    };
    assert!(h.wait_for(5000, || sshclient_platform::clipboard::set_text("-l")));
    for _ in 0..3 {
        paste(rx);
        ctrl(h, "x");
        assert_eq!((clip().as_deref(), sent(rx)), (Some("-l"), vec![0x7f; 2]));
        assert_eq!(selection(h, id), None);
        feed(h, id, b"\x1b[2D\x1b[K");
    }
    feed(h, id, b"\x1b[7m-l\x1b[27m");
    ctrl(h, "x");
    assert!(sent(rx).is_empty());
    type_command(h, id, rx, "ls ");
    paste(rx);
    assert!(h.app.term_key(0, "\u{1b}", false, false, false));
    ctrl(h, "x");
    assert_eq!(sent(rx), [0x1b]);
    ctrl(h, "c");
    assert_eq!(sent(rx), [0x03]);
    feed(h, id, b"\x1b[2D\x1b[K\x1b[?2004l");
    // Tout le reste : copié, jamais effacé, et dit.
    ctrl(h, "a");
    ctrl(h, "x");
    assert!(clip().is_some_and(|t| t.contains(PROMPT.trim_end())));
    assert!(sent(rx).is_empty());
    assert_eq!(h.ui.get_status_left(), tabs_tx::cut_copied_only());
    feed(h, id, b"\x1b[2J\x1b[3J\x1b[Habc");
    // Ctrl+Maj+C : copie et garde la sélection.
    ctrl(h, "a");
    ctrl(h, "C");
    assert_eq!((clip().as_deref(), selection(h, id).as_deref()), (Some("abc"), Some("abc")));
    assert!(sent(rx).is_empty());
    h.app.with_term(id, |t| t.shared.lock().clear_selection()).unwrap();
}

fn click(h: &Harness, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    let w = h.ui.window();
    w.dispatch_event(WindowEvent::PointerMoved { position });
    w.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
    w.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
    h.pump(30);
}

/// Ligne de la commande `c` choisie, puis combinaison tapée en capture.
fn capture(h: &Harness, c: Command, key: (&str, bool, bool, bool)) {
    pick(h, c);
    h.app.shortcuts_start();
    assert!(h.ui.get_shortcuts_capturing());
    h.app.shortcuts_key(key.0, key.1, key.2, key.3, false);
    assert!(!h.ui.get_shortcuts_capturing());
}

fn pick(h: &Harness, c: Command) {
    let i = Command::ALL.iter().position(|x| *x == c).unwrap();
    h.app.shortcuts_select(i32::try_from(i).unwrap());
}

fn row(h: &Harness, c: Command) -> String {
    let i = Command::ALL.iter().position(|x| *x == c).unwrap();
    h.ui.get_shortcuts_rows().row_data(i).unwrap().combo.to_string()
}

fn settings_page(h: &Harness, id: u64, rx: &mut Rx) {
    let ui = &h.ui;
    h.app.prefs_open();
    ui.set_prefs_tab(TAB_SHORTCUTS);
    assert!(h.wait_for(2000, || ui.get_shortcuts_rows().row_count() == Command::ALL.len()));
    assert!(!ui.get_shortcuts_visible(), "page des Réglages, pas la fenêtre");
    assert_eq!(row(h, Command::TermSelectAll), "Ctrl+A");
    // Chaque ligne a un nom et une remarque sans erreur ; chaque commande est listée.
    for r in ui.get_shortcuts_rows().iter() {
        assert!(!r.label.is_empty());
    }
    // Capture : Échap, Tab et Entrée ne ferment ni ne valident les Réglages.
    for (key, want) in [("\u{1b}", "Échap"), ("\t", "Tab"), ("\n", "Entrée")] {
        capture(h, Command::LockNow, (key, false, false, false));
        if ui.get_dialog_visible() {
            h.app.dialog_button(0); // « Utiliser quand même » (produit un caractère)
        }
        assert_eq!(row(h, Command::LockNow), want);
        assert!(ui.get_prefs_visible());
    }
    // Les mêmes, vraies frappes : clic dans le champ (sous la liste), puis la touche.
    for (key, want) in [(Key::Escape, "Échap"), (Key::Tab, "Tab"), (Key::Return, "Entrée")] {
        let field = (380..480).step_by(6).any(|y| {
            click(h, 545.0, y as f32);
            ui.get_shortcuts_capturing()
        });
        assert!(field, "champ de capture atteint à la souris");
        let i = usize::try_from(ui.get_shortcuts_selected()).unwrap();
        h.key(key);
        assert!(!ui.get_shortcuts_capturing() && ui.get_prefs_visible(), "{want}");
        assert_eq!(ui.get_prefs_tab(), TAB_SHORTCUTS, "{want}");
        while ui.get_dialog_visible() {
            h.app.dialog_button(0);
        }
        assert_eq!(ui.get_shortcuts_rows().row_data(i).unwrap().combo, want);
        h.app.shortcuts_clear();
    }
    h.app.shortcuts_reset_all();
    h.app.dialog_button(0);
    pick(h, Command::LockNow);
    h.app.shortcuts_clear();
    assert_eq!(of(h, Command::LockNow), None);
    // Combinaison libre : enregistrée et active aussitôt, sans « Appliquer ».
    capture(h, Command::TermSelectAll, ("k", true, false, false));
    assert_eq!(row(h, Command::TermSelectAll), "Ctrl+K");
    assert!(h.wait_for(5000, || {
        let p = h.app.ctx.data_dir.join(sshclient_app::datafiles::SHORTCUTS);
        std::fs::read_to_string(p).is_ok_and(|t| t.contains("\"console-tout-selectionner\": \"Ctrl+K\""))
    }));
    // Prise ailleurs : « Réaffecter » ; annuler ne change rien.
    capture(h, Command::LockNow, ("c", true, false, false));
    assert_eq!(ui.get_dialog_title(), tx::combo_in_use("Ctrl+C"));
    h.app.dialog_button(1);
    assert_eq!((of(h, Command::LockNow), of(h, Command::TermCopy)), (None, Some(combo("Ctrl+C"))));
    capture(h, Command::LockNow, ("c", true, false, false));
    h.app.dialog_button(0);
    assert_eq!((of(h, Command::LockNow), of(h, Command::TermCopy)), (Some(combo("Ctrl+C")), None));
    // « Par défaut » : reprend Ctrl+C, après la même question.
    pick(h, Command::TermCopy);
    h.app.shortcuts_default();
    h.app.dialog_button(0);
    assert_eq!((of(h, Command::LockNow), of(h, Command::TermCopy)), (None, Some(combo("Ctrl+C"))));
    // Partage permis avec la vue Fichiers : F5 par défaut ne pose aucune question.
    pick(h, Command::FilesCopy);
    h.app.shortcuts_default();
    assert!(!ui.get_dialog_visible());
    // Jamais déclenchable dans une console : refusé, avec la raison.
    capture(h, Command::TermPaste, ("k", false, true, false));
    assert!(!ui.get_dialog_visible());
    assert!(ui.get_shortcuts_message().contains("Alt+K"), "{}", ui.get_shortcuts_message());
    assert_eq!(of(h, Command::TermPaste), Some(combo("Ctrl+V")));
    // Palette : jamais une combinaison prise par Windows (Alt+F4), avec la raison.
    capture(h, Command::Palette, ("\u{F707}", false, true, false));
    assert!(ui.get_shortcuts_message().contains("Alt+F4"), "{}", ui.get_shortcuts_message());
    assert_eq!(of(h, Command::Palette), Some(combo("Ctrl+Maj+P")));
    // Palette : jamais vide, sa combinaison jamais prise ; Ctrl+R (prise par la vue
    // Fichiers) : question, puis changée.
    pick(h, Command::Palette);
    h.app.shortcuts_clear();
    assert_eq!(ui.get_shortcuts_message(), tx::palette_keeps_one());
    capture(h, Command::CloseTab, ("P", true, false, true));
    assert!(!ui.get_dialog_visible());
    assert_eq!(of(h, Command::Palette), Some(combo("Ctrl+Maj+P")));
    assert_eq!(of(h, Command::CloseTab), Some(combo("Ctrl+Maj+W")));
    // Deux propriétaires (console et Fichiers) : deux questions. Relecture E-27 :
    // oui puis annuler ne retire rien à personne (avant : le premier perdait la sienne).
    pick(h, Command::TermSelectAll);
    h.app.shortcuts_default();
    let palette = of(h, Command::Palette);
    capture(h, Command::Palette, ("a", true, false, false));
    h.app.dialog_button(0);
    assert!(ui.get_dialog_visible(), "seconde question");
    h.app.dialog_button(1);
    assert_eq!(
        (of(h, Command::Palette), of(h, Command::TermSelectAll), of(h, Command::FilesSelectAll)),
        (palette, Some(combo("Ctrl+A")), Some(combo("Ctrl+A")))
    );
    capture(h, Command::Palette, ("a", true, false, false));
    h.app.dialog_button(0);
    assert!(ui.get_dialog_visible(), "seconde question");
    h.app.dialog_button(0);
    assert_eq!(of(h, Command::Palette), Some(combo("Ctrl+A")));
    assert_eq!((of(h, Command::TermSelectAll), of(h, Command::FilesSelectAll)), (None, None));
    // Libellés de l'interface : à jour aussitôt.
    capture(h, Command::FilesRename, ("e", true, false, false));
    assert_eq!(ui.global::<KeyHints>().get_files_rename(), "Ctrl+E");
    // Tout rétablir : confirmé ; annuler ne change rien.
    h.app.shortcuts_reset_all();
    assert_eq!(ui.get_dialog_title(), tx::reset_title());
    h.app.dialog_button(1);
    assert_eq!(of(h, Command::Palette), Some(combo("Ctrl+A")));
    // Réglage changé : effet dans la console une fois les Réglages fermés.
    capture(h, Command::TermSelectAll, ("k", true, false, false));
    h.app.prefs_cancel();
    assert!(h.wait_for(2000, || ui.get_shortcuts_rows().row_count() == 0), "lignes vidées");
    feed(h, id, b"\x1b[2J\x1b[3J\x1b[Habc");
    ctrl(h, "k");
    assert_eq!((selection(h, id).as_deref(), sent(rx)), (Some("abc"), vec![]));
    ctrl(h, "a");
    assert!(ui.get_palette_visible(), "Ctrl+A : palette");
    h.app.palette_close();
    // Capture en cours, page quittée : la capture s'arrête.
    h.app.prefs_open();
    ui.set_prefs_tab(TAB_SHORTCUTS);
    assert!(h.wait_for(2000, || ui.get_shortcuts_rows().row_count() > 0));
    h.app.shortcuts_start();
    ui.set_prefs_tab(TAB_UI_GENERAL);
    assert!(h.wait_for(2000, || !ui.get_shortcuts_capturing()));
    assert_eq!(ui.get_shortcuts_rows().row_count(), 0);
    ui.set_prefs_tab(TAB_SHORTCUTS);
    assert!(h.wait_for(2000, || ui.get_shortcuts_rows().row_count() > 0));
    h.app.shortcuts_reset_all();
    h.app.dialog_button(0);
    assert_eq!(h.app.st.borrow().act.bindings.map, Bindings::default().map);
    assert_eq!(ui.global::<KeyHints>().get_files_rename(), "F2");
    h.app.prefs_cancel();
    ui.set_prefs_tab(TAB_UI_GENERAL);
}

/// AZERTY et russe simulés (les vrais : `platform::keyboard`, CI Windows).
fn simulated(c: char) -> Option<char> {
    Some(match c {
        'à' => '0',
        '(' => '5',
        'é' => '2',
        '$' => '\u{1d}',
        'с' => 'c',
        'ф' => 'a',
        'Ф' => 'A',
        'к' => 'r',
        _ => return None,
    })
}

/// Combinaisons relues selon le clavier, réglage compris.
fn keyboard_layout(h: &Harness, id: u64, rx: &mut Rx) {
    let act =
        |f: &dyn Fn(&mut sshclient_app::controller::actions::ActionsState)| f(&mut h.app.st.borrow_mut().act);
    act(&|a| a.key_of = Some(simulated));
    feed(h, id, b"\x1b[2J\x1b[3J\x1b[Habc");
    // Codes de contrôle : chiffres, symbole de la disposition, lettres cyrilliques.
    for (t, want) in [("(", 0x1d), ("é", 0x00), ("$", 0x1d), ("с", 0x03), ("к", 0x12)] {
        ctrl(h, t);
        assert_eq!(sent(rx), [want], "Ctrl+{t}");
    }
    // Raccourcis : Ctrl+0 (taille du texte), Ctrl+A et Ctrl+Maj+A cyrilliques.
    ctrl(h, "à");
    ctrl(h, "ф");
    assert_eq!((selection(h, id).as_deref(), sent(rx)), (Some("abc"), vec![]));
    ctrl(h, "Ф");
    assert_eq!(sent(rx), [0x01]);
    // Texte tapé, touche sans autre sens, Alt : jamais changés.
    for (t, c, a, want) in [
        ("à", false, false, "à"),
        ("(", false, false, "("),
        ("ù", true, false, "ù"),
        ("с", false, true, "\u{1b}с"),
    ] {
        assert!(h.app.term_key(0, t, c, a, false));
        assert_eq!(sent(rx), want.as_bytes(), "« {t} »");
    }
    // Un raccourci choisi sur le caractère lui-même passe avant la touche.
    act(&|a| a.set_combo(Owner::Command(Command::Palette), Some(combo("Ctrl+À"))));
    ctrl(h, "à");
    assert!(h.ui.get_palette_visible());
    h.app.palette_close();
    // Hors de la console : raccourcis généraux aussi (Ctrl+5 : la touche « ( »).
    act(&|a| a.set_combo(Owner::Command(Command::Palette), Some(combo("Ctrl+5"))));
    assert!(h.app.global_key("(", true, false, false, false));
    assert!(h.ui.get_palette_visible());
    h.app.palette_close();
    act(&|a| a.set_combo(Owner::Command(Command::Palette), Some(combo("Ctrl+Maj+P"))));
    // Capture : la touche, pour que le conflit avec Ctrl+0 soit vu.
    h.app.shortcuts_open();
    capture(h, Command::LockNow, ("à", true, false, false));
    assert_eq!(h.ui.get_dialog_title(), tx::combo_in_use("Ctrl+0"));
    h.app.dialog_button(1);
    h.app.shortcuts_close();
    // Page « Disposition » : clavier nommé, réglage appliqué et enregistré.
    h.app.prefs_open();
    h.ui.set_prefs_tab(TAB_KEYBOARD);
    assert!(h.wait_for(2000, || !h.ui.get_prefs_keyboard().is_empty()), "clavier nommé");
    assert!(h.ui.get_prefs_ctrl_by_layout());
    h.ui.set_prefs_ctrl_by_layout(false);
    h.app.prefs_apply();
    ctrl(h, "с");
    ctrl(h, "(");
    assert_eq!(sent(rx), "с(".as_bytes(), "réglage coupé : comme avant");
    // Audit S-1 : la palette, elle, reste atteignable.
    act(&|a| a.set_combo(Owner::Command(Command::Palette), Some(combo("Ctrl+R"))));
    ctrl(h, "к");
    assert!(h.ui.get_palette_visible());
    h.app.palette_close();
    act(&|a| a.set_combo(Owner::Command(Command::Palette), Some(combo("Ctrl+Maj+P"))));
    h.app.st.borrow_mut().settings.ctrl_by_layout = true;
    act(&|a| a.key_of = None);
    h.ui.set_prefs_tab(TAB_UI_GENERAL);
}

/// La palette, changée, ouvre toujours la sortie du mode épuré.
fn clean_view_always_has_an_exit(h: &Harness) {
    h.app.st.borrow_mut().act.set_combo(Owner::Command(Command::Palette), None);
    assert_eq!(of(h, Command::Palette), Some(combo("Ctrl+Maj+P")), "vider est sans effet");
    h.app.st.borrow_mut().act.set_combo(Owner::Command(Command::Palette), Some(combo("Ctrl+Maj+K")));
    h.app.clean_view_toggle();
    ctrl(h, "K");
    assert!(h.ui.get_palette_visible());
    h.app.palette_close();
    h.app.clean_view_toggle();
}
