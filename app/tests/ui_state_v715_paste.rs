//! 7.1.5 étape 1 : console réelle, octets réellement transmis.
//!
//! - Clavier : chaque touche × 8 modificateurs × 2 modes passe par `term_key` :
//!   les octets reçus par le canal d'envoi sont ceux de la 7.1.4 (copie figée).
//! - Collage : dernière frappe → insertion littérale armée → aperçu et
//!   confirmation, ou envoi direct. Il faut écrire dans le presse-papiers : cette
//!   partie ne s'exécute QUE dans la CI (variable `CI`), jamais sur un poste.
//!
//! Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

#[path = "../../engine/tests/frozen_714/input.rs"]
mod frozen;

use alacritty_terminal::index::Side;
use alacritty_terminal::selection::SelectionType;
use harness::Harness;
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::settings::Settings;
use sshclient_app::term::session::TermCmd;
use sshclient_core::shortcuts::{Command, Owner};
use sshclient_core::usercmd::UserCommand;
use tokio::sync::mpsc;

fn sent(rx: &mut mpsc::Receiver<TermCmd>) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    while let Ok(c) = rx.try_recv() {
        if let TermCmd::Input(b) = c {
            out.push(b);
        }
    }
    out
}

#[test]
fn v715_console_keys_and_paste() {
    // Zoom à la molette désactivé : Ctrl+0 et Maj+PgPréc vont au distant.
    let settings =
        Settings { wheel_zoom: false, ui_animations: false, autolock_min: 0, ..Settings::default() };
    let h = Harness::with_settings("v715-paste", settings);
    let id = h.app.create_tab(930_001, "demo", NewTab::Terminal, 0);
    h.app.refresh_tabs();
    h.pump(60);
    let (tx, mut rx) = mpsc::channel(64);
    h.app.with_term(id, |t| t.tx = Some(tx)).unwrap();
    every_key_sends_the_same_bytes(&h, id, &mut rx);
    zoom_keys_stay_local(&h, id, &mut rx);
    if std::env::var_os("CI").is_some() {
        paste_paths(&h, id, &mut rx);
        paste_while_output_is_stopped(&h, id, &mut rx);
    } else {
        eprintln!("collage non exécuté hors CI (il écrirait dans le presse-papiers du poste)");
    }
}

fn remote_mode(h: &Harness, id: u64, seq: &[u8]) {
    h.app.with_term(id, |t| t.shared.lock().feed(seq)).unwrap();
}

fn every_key_sends_the_same_bytes(h: &Harness, id: u64, rx: &mut mpsc::Receiver<TermCmd>) {
    // Aucun raccourci assigné (sauf la palette, jamais vide) : tout va au distant,
    // Ctrl+V, Ctrl+C, Ctrl+X et Ctrl+A compris.
    for c in Command::ALL {
        h.app.st.borrow_mut().act.set_combo(Owner::Command(c), None);
    }
    let special = (0xF700..=0xF72F_u32).chain([0xF8FF]);
    let texts: Vec<String> = (0..=0x17F_u32)
        .chain(special)
        .filter_map(char::from_u32)
        .map(String::from)
        .chain(["", "^a", "€", "ê\u{301}"].map(str::to_owned))
        .collect();
    for (seq, app_cursor) in [(b"\x1b[?1l", false), (b"\x1b[?1h", true)] {
        remote_mode(h, id, seq);
        for t in &texts {
            for m in 0..8_u8 {
                let (ctrl, alt, shift) = (m & 1 != 0, m & 2 != 0, m & 4 != 0);
                let (used, want) = match frozen::map_key(t, frozen::Mods { ctrl, alt, shift }, app_cursor) {
                    frozen::KeyAction::Shortcut(_) => continue, // `ui_state_v715_commands`
                    frozen::KeyAction::Send(b) => (true, vec![b]),
                    frozen::KeyAction::Ignore => (false, vec![]),
                };
                assert_eq!(h.app.term_key(0, t, ctrl, alt, shift), used, "{t:?} {m} {app_cursor}");
                assert_eq!(sent(rx), want, "{t:?} {m} {app_cursor}");
            }
        }
    }
    remote_mode(h, id, b"\x1b[?1l");
    for c in Command::ALL {
        h.app.st.borrow_mut().act.set_combo(Owner::Command(c), c.default_combo());
    }
}

/// Zoom à la molette (réglage par défaut) : Ctrl+0 rétablit la taille ; avec la
/// molette seule, Maj+PgPréc et Maj+PgSuiv font défiler l'historique ; rien au distant.
fn zoom_keys_stay_local(h: &Harness, id: u64, rx: &mut mpsc::Receiver<TermCmd>) {
    let key = |h: &Harness, t: &str, c, a, s| assert!(h.app.term_key(0, t, c, a, s), "{t:?}");
    h.app.st.borrow_mut().settings.wheel_zoom = true;
    h.app.st.borrow_mut().settings.wheel_zoom_plain = true;
    key(h, "0", true, false, false);
    key(h, "\u{F72C}", false, false, true);
    key(h, "\u{F72D}", false, false, true);
    assert_eq!(sent(rx), Vec::<Vec<u8>>::new());
    // Autres modificateurs, ou programme plein écran (vim) : au distant.
    key(h, "0", true, true, false);
    key(h, "\u{F72C}", false, false, false);
    key(h, "\u{F72C}", true, false, true);
    remote_mode(h, id, b"\x1b[?1049h");
    key(h, "\u{F72C}", false, false, true);
    remote_mode(h, id, b"\x1b[?1049l");
    let want: Vec<Vec<u8>> =
        ["0", "\x1b[5~", "\x1b[5;6~", "\x1b[5;2~"].iter().map(|s| s.as_bytes().to_vec()).collect();
    assert_eq!(sent(rx), want);
    h.app.st.borrow_mut().settings.wheel_zoom = false;
    h.app.st.borrow_mut().settings.wheel_zoom_plain = false;
}

/// Écrit dans le presse-papiers de la CI (un autre programme peut le tenir un instant).
fn clip(h: &Harness, text: &str) {
    assert!(h.wait_for(5000, || sshclient_platform::clipboard::set_text(text)), "presse-papiers");
}

/// 7.1.5 (audit S-2) : affichage suspendu (Ctrl+S) puis collage : la reprise automatique ne
/// met jamais un ^Q devant un collage ENCADRÉ (il serait pris littéralement et le collage
/// perdrait son encadrement) : confirmation, comme après toute insertion littérale armée.
fn paste_while_output_is_stopped(h: &Harness, id: u64, rx: &mut mpsc::Receiver<TermCmd>) {
    remote_mode(h, id, b"\x1b[?2004h\x1b[?25h");
    clip(h, "un\ndeux\n");
    assert!(h.app.term_key(0, "s", true, false, false));
    assert_eq!(sent(rx), [b"\x13".to_vec()]);
    h.pump(1300); // aucune sortie : l'affichage est bien suspendu
    assert!(h.app.term_key(0, "v", true, false, false));
    assert!(h.ui.get_dialog_visible(), "confirmation attendue");
    assert!(sent(rx).is_empty(), "rien avant la réponse");
    h.app.dialog_button(0);
    let all = sent(rx).concat();
    assert!(!all.windows(7).any(|w| w == b"\x11\x1b[200~"), "^Q devant un collage encadré");
    remote_mode(h, id, b"\x1b[?2004l");
    // Presse-papiers sans texte utilisable : rien d'envoyé, et c'est dit.
    clip(h, "\u{1b}\u{7}");
    sent(rx);
    assert!(h.app.term_key(0, "v", true, false, false));
    assert!(sent(rx).is_empty() && !h.ui.get_dialog_visible());
    assert_eq!(h.ui.get_status_left(), sshclient_app::i18n::tabs::nothing_to_paste());
}

fn paste_paths(h: &Harness, id: u64, rx: &mut mpsc::Receiver<TermCmd>) {
    let armed = |h: &Harness| h.app.with_term(id, |t| t.literal_armed).unwrap();
    let dialog = |h: &Harness| h.ui.get_dialog_visible();
    // Les quatre façons de coller : Ctrl+V, Ctrl+Maj+V, Maj+Inser, menu du terminal.
    type Paste<'a> = &'a dyn Fn(&Harness);
    let ways: [(&str, Paste); 4] = [
        ("Ctrl+V", &|h| assert!(h.app.term_key(0, "v", true, false, false))),
        ("Ctrl+Maj+V", &|h| assert!(h.app.term_key(0, "V", true, false, true))),
        ("Maj+Inser", &|h| assert!(h.app.term_key(0, "\u{F727}", false, false, true))),
        ("menu", &|h| {
            assert!(h.app.term_menu(0, false, 1.0, 1.0));
            h.app.menu_activated("paste");
        }),
    ];
    // Ctrl+X sans rien à couper n'envoie rien : rien d'armé (2027-01-01).
    assert!(h.app.term_key(0, "x", true, false, false));
    assert!(sent(rx).is_empty() && !armed(h));
    // Touches qui arment l'insertion littérale (^V : réglage « au distant » ; ^X : raccourci
    // « couper » retiré).
    h.app.st.borrow_mut().settings.ctrl_v_remote = true;
    let cut = Owner::Command(Command::TermCut);
    h.app.st.borrow_mut().act.set_combo(cut, None);
    let arming = [("\u{1b}", false), ("q", true), ("x", true), ("]", true), ("v", true)];
    for (t, ctrl) in arming {
        assert!(h.app.term_key(0, t, ctrl, false, false));
        assert!(armed(h), "{t:?} arme");
        assert!(h.app.term_key(0, "a", false, false, false));
        assert!(!armed(h), "« a » désarme");
    }
    h.app.st.borrow_mut().settings.ctrl_v_remote = false;
    h.app.st.borrow_mut().act.set_combo(cut, Command::TermCut.default_combo());
    sent(rx);
    for (name, paste) in ways {
        // Une ligne : envoyée sans sa fin de ligne, message.
        clip(h, "uptime\r\n");
        paste(h);
        assert!(!dialog(h), "{name}");
        assert_eq!(sent(rx), [b"uptime".to_vec()], "{name}");
        assert_eq!(h.ui.get_status_left(), sshclient_app::i18n::tabs::paste_newline_removed(), "{name}");
        // Plusieurs lignes : confirmation ; annuler n'envoie rien, coller envoie tout.
        clip(h, "un\ndeux\n");
        for (button, want) in [(1, vec![]), (-1, vec![]), (0, vec![b"un\rdeux\r".to_vec()])] {
            paste(h);
            assert!(dialog(h), "{name} : confirmation");
            assert!(sent(rx).is_empty(), "{name} : rien avant la réponse");
            assert_eq!(h.ui.get_dialog_title(), sshclient_app::i18n::tabs::paste_title(2));
            assert_eq!(h.ui.get_dialog_text(), sshclient_app::i18n::tabs::paste_text());
            h.app.dialog_button(button);
            assert_eq!(sent(rx), want, "{name} : bouton {button}");
        }
        // Collage encadré demandé par le distant : envoyé encadré, sans question.
        remote_mode(h, id, b"\x1b[?2004h");
        paste(h);
        assert!(!dialog(h), "{name}");
        assert_eq!(sent(rx), [b"\x1b[200~un\rdeux\r\x1b[201~".to_vec()], "{name}");
        // Encadré mais insertion littérale armée (Échap) : confirmation, sans encadrement.
        assert!(h.app.term_key(0, "\u{1b}", false, false, false));
        assert_eq!(sent(rx), [b"\x1b".to_vec()]);
        paste(h);
        assert!(dialog(h), "{name} : armé");
        assert_eq!(h.ui.get_dialog_text(), sshclient_app::i18n::tabs::paste_text_literal());
        assert!(armed(h), "toujours armé tant que rien n'est parti");
        h.app.dialog_button(0);
        assert_eq!(sent(rx), [b"un\rdeux\r".to_vec()], "{name}");
        assert!(!armed(h), "{name} : désarmé par le collage");
        remote_mode(h, id, b"\x1b[?2004l");
    }
    // Copier : la sélection va dans le presse-papiers, rien au distant ; sans
    // sélection, le presse-papiers est inchangé.
    clip(h, "témoin");
    h.app.run_command(UserCommand::Copy);
    assert_eq!(sshclient_platform::clipboard::get_text().as_deref(), Some("témoin"));
    h.app.with_term(id, |t| {
        let mut e = t.shared.lock();
        e.feed(b"\x1b[2J\x1b[Habc def");
        e.start_selection(SelectionType::Simple, 0, 0, Side::Left);
        e.update_selection(2, 0, Side::Right);
    });
    h.app.run_command(UserCommand::Copy);
    assert_eq!(sshclient_platform::clipboard::get_text().as_deref(), Some("abc"));
    assert!(sent(rx).is_empty());
}
