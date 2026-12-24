//! SPIKE (étape B) : fenêtre Slint (rendu logiciel) avec un terminal nourri
//! par un générateur d'octets synthétique et une table de 20 000 lignes.
//!
//! Modes : `--mode idle|flood|random`, `--seconds N`, `--report <fichier>`.
//! - idle   : contenu statique coloré puis repos (mesure CPU au repos) ;
//! - flood  : flux massif continu (images/s, CPU, débit) ;
//! - random : 10 Mo d'octets aléatoires et de séquences invalides (stabilité).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use std::io::Write;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use slint::{ComponentHandle, Model, ModelRc, StandardListViewItem, VecModel};

use sshclient_app::term::emu::{Emulator, GridSize};
use sshclient_app::term::font::{FontFace, GlyphRaster};
use sshclient_app::term::palette::Palette;
use sshclient_app::term::render::Renderer;
use sshclient_app::term::view::{frame_scheduler, TermShared, TermView};

slint::slint! {
    import { StandardTableView } from "std-widgets.slint";
    export component Spike inherits Window {
        title: "SshClient — spike";
        preferred-width: 1500px;
        preferred-height: 800px;
        in property <image> term-image;
        in property <[[StandardListViewItem]]> rows;
        in property <string> status;
        callback term-resized(length, length);
        VerticalLayout {
            HorizontalLayout {
                term-area := Rectangle {
                    horizontal-stretch: 2;
                    background: #1e1e1e;
                    clip: true;
                    Image {
                        x: 0; y: 0;
                        source: root.term-image;
                        width: root.term-image.width * 1phx;
                        height: root.term-image.height * 1phx;
                    }
                    changed width => { root.term-resized(self.width, self.height); }
                    changed height => { root.term-resized(self.width, self.height); }
                    init => { root.term-resized(self.width, self.height); }
                }
                StandardTableView {
                    horizontal-stretch: 1;
                    columns: [{ title: "Nom" }, { title: "Taille" }, { title: "Modifié" }, { title: "Droits" }];
                    rows: root.rows;
                }
            }
            Text { text: root.status; }
        }
    }
}

fn arg(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1).cloned())
}

/// Lot de texte coloré (16/256/truecolor, gras, souligné, inversé, larges).
fn colorful_chunk(seed: u64) -> Vec<u8> {
    let mut s = String::with_capacity(70_000);
    let mut n = seed;
    while s.len() < 64 * 1024 {
        n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let k = (n >> 33) % 7;
        match k {
            0 => s.push_str(&format!("\x1b[3{}m", (n >> 40) % 8)),
            1 => s.push_str(&format!("\x1b[38;5;{}m", (n >> 40) % 256)),
            2 => {
                s.push_str(&format!("\x1b[38;2;{};{};{}m", (n >> 40) % 256, (n >> 48) % 256, (n >> 56) % 256))
            }
            3 => s.push_str("\x1b[1;4m"),
            4 => s.push_str("\x1b[7m日本語\x1b[27m"),
            5 => s.push_str("\x1b[0m\r\n"),
            _ => s.push_str("lorem ipsum dolor sit amet ─│┼ 0123456789 "),
        }
    }
    s.into_bytes()
}

fn main() {
    let mode = arg("--mode").unwrap_or_else(|| "flood".into());
    let seconds: u64 = arg("--seconds").and_then(|s| s.parse().ok()).unwrap_or(0);
    let report = arg("--report");
    let font_px: f32 = arg("--font").and_then(|s| s.parse().ok()).unwrap_or(15.0);

    let face = FontFace::load_system().expect("police");
    let ui = Spike::new().expect("fenêtre");

    // Table de 20 000 lignes factices (modèle virtualisé par StandardTableView).
    let rows: Vec<ModelRc<StandardListViewItem>> = (0..20_000)
        .map(|i| {
            let r: Vec<StandardListViewItem> = vec![
                format!("fichier-{i:05}.txt").as_str().into(),
                format!("{}", i * 37).as_str().into(),
                "2026-11-14 12:00".into(),
                "rw-r--r--".into(),
            ];
            ModelRc::new(VecModel::from(r))
        })
        .collect();
    ui.set_rows(ModelRc::new(VecModel::from(rows)));

    let shared = TermShared::new(Emulator::new(GridSize { cols: 80, rows: 24 }, 2000, Palette::dark()));
    let view = Rc::new(std::cell::RefCell::new(TermView::new(
        Arc::clone(&shared),
        Renderer::new(GlyphRaster::new(face, font_px * ui.window().scale_factor()), Palette::dark()),
    )));

    // Rappel de rendu : exécuté dans le thread UI (minuteur monocoup).
    let view3 = Rc::clone(&view);
    let ui_weak3 = ui.as_weak();
    thread_local! {
        static RENDER: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
    }
    RENDER.with(|r| {
        *r.borrow_mut() = Some(Box::new(move || {
            if let Some(ui) = ui_weak3.upgrade() {
                if let Some(img) = view3.borrow_mut().frame() {
                    ui.set_term_image(img);
                }
            }
        }))
    });
    let on_frame = frame_scheduler(&shared, || {
        RENDER.with(|r| {
            if let Some(f) = r.borrow().as_ref() {
                f();
            }
        });
    });

    {
        let view = Rc::clone(&view);
        let shared = Arc::clone(&shared);
        let on_frame = Arc::clone(&on_frame);
        let ui_weak = ui.as_weak();
        ui.on_term_resized(move |w, h| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let sf = ui.window().scale_factor();
            let _ = view.borrow_mut().fit(w * sf, h * sf);
            shared.notify(&on_frame);
        });
    }

    let stop = Arc::new(AtomicBool::new(false));
    let bytes_fed = Arc::new(AtomicU64::new(0));
    let mem_before = sshclient_platform::process::memory();
    let random_result: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    let gen = {
        let shared = Arc::clone(&shared);
        let on_frame = Arc::clone(&on_frame);
        let stop = Arc::clone(&stop);
        let bytes_fed = Arc::clone(&bytes_fed);
        let mode = mode.clone();
        let random_result = Arc::clone(&random_result);
        std::thread::spawn(move || match mode.as_str() {
            "idle" => {
                for i in 0..3 {
                    let _ = shared.feed_and_notify(&colorful_chunk(i)[..4000], &on_frame);
                }
            }
            "random" => {
                // 3 passes de 10 Mo : la mémoire après la 3e doit égaler celle après la 1re.
                let mut rng = sshclient_core::testutil::Rng::new(0xdead_beef);
                let alphabet: &[u8] = b"\x1b[];?0123456789;mHJKhlPq\x07\\x9b\x90\x9d";
                let mut lines = Vec::new();
                for round in 1..=3 {
                    let t0 = Instant::now();
                    let mut total = 0usize;
                    while total < 10 * 1024 * 1024 && !stop.load(Ordering::Relaxed) {
                        let chunk =
                            if rng.below(2) == 0 { rng.bytes(16384) } else { rng.texty(16384, alphabet) };
                        total += chunk.len();
                        let _ = shared.feed_and_notify(&chunk, &on_frame);
                        bytes_fed.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                    }
                    std::thread::sleep(Duration::from_millis(500));
                    let m = sshclient_platform::process::memory();
                    lines.push(format!(
                        "random passe {round}: {total} octets en {:.2} s, mémoire privée {:.1} Mo",
                        t0.elapsed().as_secs_f64(),
                        m.map(|m| m.private as f64 / 1e6).unwrap_or(0.0)
                    ));
                }
                *random_result.lock().unwrap() = Some(lines.join("\n"));
            }
            _ => {
                let chunks: Vec<Vec<u8>> = (0..16).map(colorful_chunk).collect();
                let mut i = 0usize;
                while !stop.load(Ordering::Relaxed) {
                    let c = &chunks[i % chunks.len()];
                    let _ = shared.feed_and_notify(c, &on_frame);
                    bytes_fed.fetch_add(c.len() as u64, Ordering::Relaxed);
                    i += 1;
                }
            }
        })
    };

    // Fin automatique (minuteur monocoup : un seul réveil).
    let t_start = Instant::now();
    let cpu_start = sshclient_platform::process::cpu_time_us();
    if seconds > 0 {
        let stop = Arc::clone(&stop);
        slint::Timer::single_shot(Duration::from_secs(seconds), move || {
            stop.store(true, Ordering::Relaxed);
            let _ = slint::quit_event_loop();
        });
    }
    ui.set_status(format!("mode {mode}").into());
    ui.run().expect("boucle");
    stop.store(true, Ordering::Relaxed);
    let _ = gen.join();

    let elapsed = t_start.elapsed().as_secs_f64();
    let frames = shared.frames.load(Ordering::Relaxed);
    let timers = shared.timers_armed.load(Ordering::Relaxed);
    let cpu = match (cpu_start, sshclient_platform::process::cpu_time_us()) {
        (Some(a), Some(b)) => (b.saturating_sub(a)) as f64 / 1e6,
        _ => 0.0,
    };
    let mem = sshclient_platform::process::memory();
    let size = shared.lock().size();
    let mut out = format!(
        "mode={mode} durée={elapsed:.1}s images={frames} ({:.1}/s) minuteurs={timers} octets={} ({:.1} Mo/s) cpu={cpu:.2}s ({:.1}% d'un cœur) grille={}x{} mémoire_avant={:?} mémoire_fin={:?}\n",
        frames as f64 / elapsed,
        bytes_fed.load(Ordering::Relaxed),
        bytes_fed.load(Ordering::Relaxed) as f64 / 1e6 / elapsed,
        cpu / elapsed * 100.0,
        size.cols,
        size.rows,
        mem_before,
        mem
    );
    if let Some(r) = random_result.lock().unwrap().as_ref() {
        out.push_str(r);
        out.push('\n');
    }
    print!("{out}");
    if let Some(p) = report {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).expect("rapport");
        let _ = f.write_all(out.as_bytes());
    }
    let _ = ui.window().size();
    let _ = rows_count(&ui);
}

fn rows_count(ui: &Spike) -> usize {
    ui.get_rows().row_count()
}
