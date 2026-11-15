//! Mesures de la V4 (banc manuel, ignoré par défaut) :
//! `cargo test --release -p sshclient --test measure_v4 -- --ignored --nocapture`
//!
//! Application RÉELLE en headless (harnais partagé), bac à sable, sans serveur :
//! mémoire privée panneau Journal / palette ouverts et fermés (cycles :
//! aucune accumulation), et « zéro réveil au repos » : aucun minuteur Slint en
//! attente pendant 10 s de repos, panneau ou palette ouverts (verrouillage
//! automatique désactivé pour que son minuteur monocoup ne compte pas).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

#[path = "harness/mod.rs"]
mod harness;

use std::time::{Duration, Instant};

use harness::Harness;
use sshclient_app::controller::panel::Panel;
use sshclient_app::settings::Settings;

fn mib() -> f64 {
    sshclient_platform::process::memory().unwrap().private as f64 / 1024.0 / 1024.0
}

/// Repos de `secs` secondes : renvoie le nombre d'itérations où un minuteur
/// Slint était en attente (0 attendu) et le temps CPU consommé par la boucle.
fn rest(h: &Harness, secs: u64) -> usize {
    let end = Instant::now() + Duration::from_secs(secs);
    let mut pending = 0;
    while Instant::now() < end {
        h.pump(100);
        if slint::platform::duration_until_next_timer_update().is_some() {
            pending += 1;
        }
    }
    pending
}

#[test]
#[ignore = "banc de mesure manuel"]
fn measure_v4() {
    let settings = Settings { autolock_min: 0, ..Settings::default() };
    let h = Harness::with_settings("measure-v4", settings);
    // Journal de 600 lignes (500 affichées au plus).
    let mut log = String::new();
    for i in 0..600 {
        log.push_str(&format!("2026-11-15 12:00:{:02} | connexion | serveur-{i} | ok\n", i % 60));
    }
    std::fs::create_dir_all(&h.app.ctx.data_dir).unwrap();
    std::fs::write(h.app.ctx.data_dir.join("journal.log"), log).unwrap();
    h.pump(1000);

    // Repos, rien d'ouvert.
    let base = mib();
    let p0 = rest(&h, 10);
    eprintln!("repos 10 s, rien d'ouvert : minuteurs en attente {p0} ; privée {base:.2} Mio");

    // Panneau Journal ouvert : mémoire et repos.
    h.app.panel_open(Panel::Journal);
    assert!(h.wait_for(3000, || h.ui.get_journal_visible()));
    h.pump(300);
    let open = mib();
    let p1 = rest(&h, 10);
    h.app.panel_close();
    h.pump(300);
    let closed = mib();
    eprintln!(
        "panneau Journal (500 lignes) ouvert : {open:.2} Mio ({:+.2}) ; repos 10 s : minuteurs en attente {p1} ; refermé : {closed:.2} Mio",
        open - base
    );

    // Palette ouverte (toutes les commandes) : mémoire et repos.
    h.app.palette_open();
    h.pump(300);
    assert!(h.ui.get_palette_visible());
    let pal = mib();
    let p2 = rest(&h, 10);
    h.app.palette_close();
    h.pump(300);
    eprintln!(
        "palette ouverte : {pal:.2} Mio ({:+.2}) ; repos 10 s : minuteurs en attente {p2} (curseur clignotant du champ)",
        pal - closed
    );
    // Même mesure, clignotement du curseur désactivé (réglage Windows « aucun ») :
    // le seul minuteur de la palette est celui du curseur de texte.
    harness::NO_CARET_BLINK.store(true, std::sync::atomic::Ordering::Relaxed);
    h.app.palette_open();
    h.pump(300);
    let p3 = rest(&h, 10);
    h.app.palette_close();
    h.pump(300);
    harness::NO_CARET_BLINK.store(false, std::sync::atomic::Ordering::Relaxed);
    eprintln!("palette ouverte, curseur sans clignotement : repos 10 s : minuteurs en attente {p3}");

    // Cycles ouvrir/fermer : aucune accumulation (deux séries de 30).
    let mut series = Vec::new();
    for _ in 0..2 {
        for _ in 0..30 {
            h.app.panel_open(Panel::Journal);
            assert!(h.wait_for(3000, || h.ui.get_journal_visible()));
            h.pump(20);
            h.app.panel_close();
            h.app.palette_open();
            h.pump(20);
            h.app.palette_close();
            h.pump(20);
        }
        h.pump(300);
        series.push(mib());
    }
    eprintln!("60 cycles panneau + palette : {:.2} puis {:.2} Mio", series[0], series[1]);
    assert_eq!(p0 + p1 + p3, 0, "aucun minuteur au repos (zéro réveil) hors curseur clignotant");
    assert!(p2 > 0, "témoin : le curseur clignotant arme bien un minuteur");
    assert!(series[1] - series[0] < 1.0, "pas d'accumulation");
}
