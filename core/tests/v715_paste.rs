//! 7.1.5 étape 1 : décision de collage figée : derniers octets envoyés →
//! insertion littérale armée → `paste_plan` (table complète).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use sshclient_core::sanitize::{arms_literal_insert, paste_plan, PastePlan};

#[test]
fn v715_which_byte_arms_literal_insert() {
    for b in 0..=u8::MAX {
        // ^V, ^Q, Échap, ^X, ^] : seulement en DERNIER octet envoyé.
        let want = matches!(b, 0x16 | 0x11 | 0x1b | 0x18 | 0x1d);
        assert_eq!(arms_literal_insert(&[b]), want, "{b:#x}");
        assert_eq!(arms_literal_insert(&[b'a', b]), want, "a {b:#x}");
        assert!(!arms_literal_insert(&[b, b'a']), "{b:#x} a");
    }
    assert!(!arms_literal_insert(&[]));
}

#[test]
fn v715_paste_plan_table() {
    let send = |s: &str, newline_removed| PastePlan::Send { bytes: s.as_bytes().to_vec(), newline_removed };
    let ask = |t: &str, lines, literal| PastePlan::Confirm { text: t.into(), lines, literal };
    // (collé, [simple, encadré, armé, encadré ET armé]).
    let table: Vec<(&str, [PastePlan; 4])> = vec![
        ("", [PastePlan::Nothing, PastePlan::Nothing, PastePlan::Nothing, PastePlan::Nothing]),
        // Rien que des contrôles : vide après nettoyage.
        ("\u{1b}\u{7}", [PastePlan::Nothing, PastePlan::Nothing, PastePlan::Nothing, PastePlan::Nothing]),
        (
            "ls",
            [send("ls", false), send("\x1b[200~ls\x1b[201~", false), ask("ls", 1, true), ask("ls", 1, true)],
        ),
        (
            "ls\r\n",
            [send("ls", true), send("\x1b[200~ls\r\x1b[201~", false), ask("ls", 1, true), ask("ls", 1, true)],
        ),
        // Fins de ligne seules : rien à confirmer, rien d'exécuté.
        ("\n", [send("", true), send("\x1b[200~\r\x1b[201~", false), send("", true), send("", true)]),
        (
            "a\nb\n",
            [
                ask("a\rb\r", 2, false),
                send("\x1b[200~a\rb\r\x1b[201~", false),
                ask("a\rb\r", 2, true),
                ask("a\rb\r", 2, true),
            ],
        ),
        // Fin d'encadrement cachée dans le texte : jamais transmise.
        (
            "a\x1b[201~b",
            [
                send("a[201~b", false),
                send("\x1b[200~a[201~b\x1b[201~", false),
                ask("a[201~b", 1, true),
                ask("a[201~b", 1, true),
            ],
        ),
    ];
    for (raw, want) in table {
        for (i, w) in want.into_iter().enumerate() {
            let (bracketed, armed) = (i & 1 != 0, i & 2 != 0);
            assert_eq!(paste_plan(raw, bracketed, armed), w, "{raw:?} encadré {bracketed} armé {armed}");
        }
    }
}
