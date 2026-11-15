//! V4 — jeu d'icônes (`ui/icons.slint`) :
//! - `icon_names_all_used_or_reserved` : chaque `IconName` est utilisé par
//!   l'interface (Slint ou Rust) ou figure dans la liste des noms réservés ;
//! - `icon_gallery` (banc manuel, ignoré) : toutes les icônes, clair/sombre,
//!   16/20/24 px, 100 % et 150 %, captures dans `_sandbox/galerie`
//!   (`cargo test -p sshclient --test icons_gallery -- --ignored`).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, PhysicalSize, Rgb8Pixel};
use sshclient_core::testutil::sandbox_root;

/// Noms volontairement réservés (pas encore utilisés par l'interface) : `none`
/// (aucune icône) et, pendant l'étape C, les icônes des cadres, panneaux, palette
/// et menus des étapes D à I (retirées de la liste dès leur premier usage).
const RESERVED: &[&str] = &[
    "none",
    "disconnect",
    "unlock",
    "settings",
    "actions",
    "journal",
    "key",
    "shield",
    "backup",
    "search",
    "paste",
    "edit",
    "error",
    "success",
    "stacked",
    "more",
    "palette",
    "external",
];

fn app_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Variantes de `enum IconName` lues dans `ui/icons.slint`.
fn icon_names() -> Vec<String> {
    let src = std::fs::read_to_string(app_dir().join("ui/icons.slint")).unwrap();
    let start = src.find("export enum IconName {").unwrap();
    let body = &src[start..];
    let end = body.find('}').unwrap();
    body["export enum IconName {".len()..end]
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

fn camel(kebab: &str) -> String {
    kebab
        .split('-')
        .map(|p| {
            let mut c = p.chars();
            c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
        })
        .collect()
}

fn collect(dir: &Path, ext: &str, out: &mut String) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            collect(&p, ext, out);
        } else if p.extension().is_some_and(|x| x == ext) && p.file_name().is_some_and(|n| n != "icons.slint")
        {
            out.push_str(&std::fs::read_to_string(&p).unwrap());
        }
    }
}

#[test]
fn icon_names_all_used_or_reserved() {
    let names = icon_names();
    assert!(names.len() >= 50, "jeu d'icônes incomplet : {}", names.len());
    let mut slint_src = String::new();
    collect(&app_dir().join("ui"), "slint", &mut slint_src);
    let mut rust_src = String::new();
    collect(&app_dir().join("src"), "rs", &mut rust_src);
    let mut unused = Vec::new();
    for n in &names {
        let used = slint_src.contains(&format!("IconName.{n}"))
            || rust_src.contains(&format!("IconName::{}", camel(n)));
        if !used && !RESERVED.contains(&n.as_str()) {
            unused.push(n.clone());
        }
        // Un nom réservé ne doit pas rester réservé s'il est utilisé.
        if used {
            assert!(!RESERVED.contains(&n.as_str()), "« {n} » est utilisé : le retirer de RESERVED");
        }
    }
    assert!(unused.is_empty(), "icônes ni utilisées ni réservées : {unused:?}");
    // La galerie montre toutes les icônes.
    let me = std::fs::read_to_string(app_dir().join("tests/icons_gallery.rs")).unwrap();
    for n in names.iter().filter(|n| n.as_str() != "none") {
        assert!(me.contains(&format!("IconName.{n},")), "icône absente de la galerie : {n}");
    }
}

slint::slint! {
    import { Icon, IconName } from "ui/icons.slint";
    import { Theme } from "ui/theme.slint";

    export component Gallery inherits Window {
        in property <bool> dark;
        changed dark => { Theme.dark = self.dark; }
        background: Theme.bg;
        property <[IconName]> all: [
            IconName.connect, IconName.disconnect, IconName.terminal, IconName.files, IconName.folder,
            IconName.file, IconName.file-text, IconName.file-archive, IconName.file-image, IconName.link,
            IconName.warning, IconName.lock, IconName.unlock, IconName.star, IconName.star-filled,
            IconName.plus, IconName.close, IconName.settings, IconName.actions, IconName.tunnel,
            IconName.journal, IconName.key, IconName.shield, IconName.backup, IconName.refresh,
            IconName.search, IconName.copy, IconName.paste, IconName.upload, IconName.download,
            IconName.new-folder, IconName.delete, IconName.rename, IconName.edit, IconName.info,
            IconName.error, IconName.success, IconName.chevron-down, IconName.chevron-right, IconName.chevron-left,
            IconName.side-by-side, IconName.stacked, IconName.more, IconName.sort-asc, IconName.sort-desc,
            IconName.cancel, IconName.retry, IconName.palette, IconName.up, IconName.external,
            IconName.move-group, IconName.status-ok, IconName.status-down, IconName.status-unknown, IconName.status-busy,
        ];
        for n[i] in root.all: Rectangle {
            x: 8px + mod(i, 10) * 76px;
            y: 8px + floor(i / 10) * 40px;
            width: 72px;
            height: 34px;
            border-width: 1px;
            border-color: Theme.border;
            Icon { x: 4px; y: 9px; name: n; size: 16px; }
            Icon { x: 24px; y: 7px; name: n; size: 20px; }
            Icon { x: 46px; y: 5px; name: n; size: 24px; }
        }
    }
}

struct Headless {
    window: Rc<MinimalSoftwareWindow>,
    start: Instant,
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }
}

fn save(window: &MinimalSoftwareWindow, name: &str) {
    // Rappels `changed` (thème) traités avant le rendu.
    slint::platform::update_timers_and_animations();
    window.request_redraw();
    let size = window.size();
    let (w, h) = (size.width as usize, size.height as usize);
    let mut buf = vec![Rgb8Pixel::default(); w * h];
    window.draw_if_needed(|r| {
        r.render(&mut buf, w);
    });
    let rgba: Vec<u8> = buf.iter().flat_map(|p| [p.r, p.g, p.b, 255]).collect();
    let png = sshclient_app::png::encode_rgba(size.width, size.height, &rgba).unwrap();
    let out = sandbox_root().join("galerie");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join(format!("{name}.png")), png).unwrap();
}

#[test]
#[ignore = "banc manuel : galerie d'icônes à inspecter"]
fn icon_gallery() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless { window: window.clone(), start: Instant::now() }))
        .unwrap();
    let g = Gallery::new().unwrap();
    g.show().unwrap();
    for scale in [1.0_f32, 1.5] {
        window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
        window.set_size(PhysicalSize::new((780.0 * scale) as u32, (240.0 * scale) as u32));
        for dark in [false, true] {
            g.set_dark(dark);
            save(
                &window,
                &format!("galerie-{}-{}", (scale * 100.0) as u32, if dark { "sombre" } else { "clair" }),
            );
        }
    }
}
