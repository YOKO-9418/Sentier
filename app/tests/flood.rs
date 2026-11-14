//! Légèreté : 50 Mo de sortie analysés et rendus, mémoire stable ; un
//! terminal masqué ne fait aucun rendu.
#![allow(clippy::unwrap_used, clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use alacritty_terminal::grid::Dimensions;
use sshclient_app::term::emu::{Emulator, GridSize};
use sshclient_app::term::font::{FontFace, GlyphRaster};
use sshclient_app::term::palette::Palette;
use sshclient_app::term::render::Renderer;

fn private_mb() -> f64 {
    sshclient_platform::process::memory().map(|m| m.private as f64 / 1e6).unwrap_or(0.0)
}

#[test]
fn fifty_mb_flood_memory_stable() {
    let Ok(face) = FontFace::load_system() else { return };
    let mut r = Renderer::new(GlyphRaster::new(face, 15.0), Palette::dark());
    let mut e = Emulator::new(GridSize { cols: 120, rows: 40 }, 2000, Palette::dark());
    let line: Vec<u8> = (0..20u8)
        .flat_map(|i| format!("\x1b[3{}mligne colorée {i} ─│ 日本 \x1b[0m", i % 8).into_bytes())
        .chain(*b"\r\n")
        .collect();
    let chunk: Vec<u8> = line.iter().copied().cycle().take(64 * 1024).collect();
    let total = 50 * 1024 * 1024;
    let mut fed = 0usize;
    let mut samples = Vec::new();
    while fed < total {
        e.feed(&chunk);
        fed += chunk.len();
        // Rendu toutes les ~1 Mo (comme le minuteur à 60 images/s le ferait).
        if fed % (1024 * 1024) < chunk.len() {
            r.render(&mut e, true);
            samples.push(private_mb());
        }
    }
    // Après 10 Mo, la mémoire ne doit plus croître (scrollback borné).
    let warm = samples[10];
    let end = *samples.last().unwrap();
    eprintln!("mémoire privée : {:.1} Mo après 10 Mo, {:.1} Mo après 50 Mo", warm, end);
    assert!(end - warm < 8.0, "croissance mémoire : {warm:.1} → {end:.1} Mo");
    assert!(e.term.grid().history_size() <= 2000);
}

#[test]
fn hidden_terminal_does_not_render() {
    use sshclient_app::term::view::{TermShared, TermView};
    let Ok(face) = FontFace::load_system() else { return };
    let shared = TermShared::new(Emulator::with_defaults(GridSize { cols: 80, rows: 24 }));
    let mut v = TermView::new(shared.clone(), Renderer::new(GlyphRaster::new(face, 14.0), Palette::dark()));
    assert!(v.frame().is_some());
    v.set_visible(false);
    shared.lock().feed(b"du texte pendant que l'onglet est masque\r\n");
    assert!(v.frame().is_none());
    assert_eq!(shared.frames_done(), 1);
    v.set_visible(true);
    assert!(v.frame().is_some(), "rendu complet au retour à l'affichage");
}
