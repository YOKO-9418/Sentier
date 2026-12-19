//! Banc d'essai headless : la vraie application (UI Slint + contrôleur)
//! pilotée contre le serveur SSH de test en boucle locale, rendue par
//! `MinimalSoftwareWindow`. Produit des captures PNG dans
//! `_sandbox/captures` (à inspecter, puis supprimées au nettoyage).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    dead_code
)]

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{EventLoopProxy, Platform, WindowAdapter};
use slint::{ComponentHandle, Model, PhysicalSize, Rgb8Pixel};

use sshclient_app::controller::tabs::NewTab;
use sshclient_app::controller::{with_app, App, Ctx, State};
use sshclient_app::settings::Settings;
use sshclient_app::ui::AppWindow;
use sshclient_core::ports::fake::{FakeSecretStore, ScriptedAuthenticator};
use sshclient_core::ports::{RenameReplacer, ThemeSource, VerifyOutcome};
use sshclient_core::testutil::{sandbox_root, TempDir};
use sshclient_core::vault::Vault;

type Job = Box<dyn FnOnce() + Send>;

struct Queue(Arc<Mutex<VecDeque<Job>>>);

impl EventLoopProxy for Queue {
    fn quit_event_loop(&self) -> Result<(), slint::EventLoopError> {
        Ok(())
    }
    fn invoke_from_event_loop(&self, event: Job) -> Result<(), slint::EventLoopError> {
        self.0.lock().unwrap().push_back(event);
        Ok(())
    }
}

struct Headless {
    window: Rc<MinimalSoftwareWindow>,
    queue: Arc<Mutex<VecDeque<Job>>>,
    start: Instant,
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Queue(Arc::clone(&self.queue))))
    }
}

/// Thème fixe (aucune surveillance du registre en test).
struct FixedTheme(bool);
impl ThemeSource for FixedTheme {
    fn is_dark(&self) -> bool {
        self.0
    }
    fn watch(&self, _: Box<dyn Fn(bool) + Send + 'static>) -> io::Result<Box<dyn Send>> {
        Ok(Box::new(()))
    }
}

struct Bench {
    window: Rc<MinimalSoftwareWindow>,
    queue: Arc<Mutex<VecDeque<Job>>>,
    out: std::path::PathBuf,
}

impl Bench {
    /// Fait tourner la boucle d'événements pendant `ms` millisecondes.
    fn pump(&self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            loop {
                let job = self.queue.lock().unwrap().pop_front();
                match job {
                    Some(j) => j(),
                    None => break,
                }
            }
            slint::platform::update_timers_and_animations();
            // Rendu (déclenche aussi les rappels `changed` liés à la mise en page).
            self.window.draw_if_needed(|_| {});
            if Instant::now() >= end {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Attend qu'une condition soit vraie (en pompant), au plus `ms`.
    fn wait_for(&self, ms: u64, mut cond: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.pump(20);
            if cond() {
                return true;
            }
        }
        false
    }

    /// V7 : capture d'une fenêtre TRANSLUCIDE : rendu prémultiplié (fond
    /// initial transparent, comme la vraie fenêtre) composé sur un damier gris
    /// (ce que DWM montrerait derrière) : un « trou » ou un texte translucide
    /// se voient à l'œil.
    fn capture_over_checker(&self, name: &str) {
        use slint::platform::software_renderer::PremultipliedRgbaColor;
        self.pump(100);
        self.window.request_redraw();
        let size = self.window.size();
        let (w, h) = (size.width as usize, size.height as usize);
        let mut buf = vec![PremultipliedRgbaColor::default(); w * h];
        self.window.draw_if_needed(|r| {
            r.render(&mut buf, w);
        });
        let mut rgba = Vec::with_capacity(w * h * 4);
        for (i, p) in buf.iter().enumerate() {
            let (x, y) = (i % w, i / w);
            let back: u16 = if (x / 12 + y / 12).is_multiple_of(2) { 0x60 } else { 0xC8 };
            let inv = 255 - u16::from(p.alpha);
            let mix = |c: u8| u8::try_from((u16::from(c) + back * inv / 255).min(255)).unwrap_or(255);
            rgba.extend_from_slice(&[mix(p.red), mix(p.green), mix(p.blue), 255]);
        }
        let png = sshclient_app::png::encode_rgba(size.width, size.height, &rgba).unwrap();
        std::fs::create_dir_all(&self.out).unwrap();
        std::fs::write(self.out.join(format!("{name}.png")), png).unwrap();
    }

    fn capture(&self, name: &str) {
        self.pump(100);
        self.window.request_redraw();
        let size = self.window.size();
        let (w, h) = (size.width as usize, size.height as usize);
        let mut buf = vec![Rgb8Pixel::default(); w * h];
        self.window.draw_if_needed(|r| {
            r.render(&mut buf, w);
        });
        let rgba: Vec<u8> = buf.iter().flat_map(|p| [p.r, p.g, p.b, 255]).collect();
        let png = sshclient_app::png::encode_rgba(size.width, size.height, &rgba).unwrap();
        std::fs::create_dir_all(&self.out).unwrap();
        std::fs::write(self.out.join(format!("{name}.png")), png).unwrap();
    }
}

fn app() -> Rc<App> {
    let mut a = None;
    with_app(|x| a = Some(Rc::clone(x)));
    a.expect("application installée")
}

#[test]
#[ignore = "banc visuel : cargo test -p sshclient --test ui_headless -- --ignored"]
fn headless_screens() {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(1280, 800));
    let queue: Arc<Mutex<VecDeque<Job>>> = Arc::default();
    slint::platform::set_platform(Box::new(Headless {
        window: window.clone(),
        queue: Arc::clone(&queue),
        start: Instant::now(),
    }))
    .unwrap();
    // V5.2 E : langue du banc choisie par `SSHCLIENT_TEST_LANG` (`fr` par défaut,
    // `en-US`) ; captures dans `captures` (français) ou `captures-en-US`.
    let lang = std::env::var("SSHCLIENT_TEST_LANG").unwrap_or_default();
    let pref = sshclient_core::display::LangPref::parse(&lang);
    let display = sshclient_core::display::Prefs { lang: pref, ..Default::default() }
        .resolve(sshclient_core::display::Lang::Fr);
    sshclient_core::display::set_current(display);
    let out = if pref == sshclient_core::display::LangPref::EnUs { "captures-en-US" } else { "captures" };
    let bench = Bench { window, queue, out: sandbox_root().join(out) };

    // Bac à sable : dossier ssh avec clé, config et serveur local.
    let d = TempDir::new("ui");
    let ssh = d.path().join(".ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    let (key, public) = common::write_key(&ssh, "id_ed25519", None);
    let remote = d.path().join("remote");
    std::fs::create_dir_all(remote.join("projets")).unwrap();
    std::fs::create_dir_all(remote.join("journaux")).unwrap();
    std::fs::write(
        remote.join("rapport.txt"),
        b"contenu du rapport
",
    )
    .unwrap();
    std::fs::write(remote.join("archive.tar.gz"), vec![0u8; 3_500_000]).unwrap();
    // V3 E : dossier dont 2 fichiers sont refusés par le serveur (« permission denied »).
    std::fs::create_dir_all(remote.join("lot")).unwrap();
    for i in 0..6 {
        std::fs::write(remote.join("lot").join(format!("piece-{i}.txt")), format!("piece {i}")).unwrap();
    }
    let hooks = common::sftp_server::Hooks::default();
    hooks.set_denied(&["/lot/piece-2.txt", "/lot/piece-4.txt"]);
    // V3 C : fichier known_hosts propre à une session (UserKnownHostsFile).
    let kh_prod = d.path().join("known_hosts_prod");
    std::fs::write(
        &kh_prod,
        "[127.0.0.2]:2222 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMh5zt0Mj0tLnP7Ad3jjF6kAnQyJR4mNwmGrSutRm8Rq\n",
    )
    .unwrap();
    std::fs::write(
        remote.join(".bashrc"),
        b"# cache
",
    )
    .unwrap();
    let srv = rt.block_on(common::TestServer::start(common::ServerOpts {
        authorized: vec![public],
        password: true,
        sftp_root: Some(remote.clone()),
        sftp_hooks: hooks.clone(),
        ..Default::default()
    }));
    let config = format!(
        "# Configuration de test\r\nHost demo\r\n    HostName 127.0.0.1\r\n    Port {}\r\n    User alice\r\n    \
         IdentityFile \"{}\"\r\n    IdentityAgent none\r\n\r\nHost prod-web\r\n    HostName 127.0.0.2\r\n    \
         User deploy\r\n    Port 2222\r\n    UserKnownHostsFile \"{}\"\r\n\r\nHost bastion\r\n    HostName 127.0.0.3\r\n    ProxyJump demo\r\n\r\n\
         Host *\r\n    ServerAliveInterval 30\r\n",
        srv.port,
        key.to_string_lossy().replace('\\', "/"),
        kh_prod.to_string_lossy().replace('\\', "/")
    );
    std::fs::write(ssh.join("config"), config).unwrap();
    let data = d.path().join("data");

    let ui = AppWindow::new().unwrap();
    // V5.2 : langue toujours explicite (Slint choisirait sinon celle du système).
    sshclient_app::i18n::apply(sshclient_core::display::current());
    let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Verified], vec![]);
    let (vault, _) = Vault::load(
        data.join("secrets.json"),
        d.path().to_path_buf(),
        Arc::new(FakeSecretStore),
        Arc::new(RenameReplacer),
    );
    let ctx = Arc::new(Ctx::new(
        ssh.clone(),
        data,
        "alice".into(),
        Arc::new(auth),
        vault,
        Arc::new(RenameReplacer),
        rt.handle().clone(),
        false,
        sshclient_core::meta::Meta::default(),
        sshclient_core::journal::Journal::disabled(),
    ));
    // 7.1.1 : animations d'ouverture coupées : les captures sont prises juste
    // après l'ouverture (sinon : première image, carte décalée ou panneau hors champ).
    let state =
        State { settings: Settings { ui_animations: false, ..Settings::default() }, ..State::default() };
    let a = Rc::new(App { ui: ui.clone_strong(), ctx, st: RefCell::new(state) });
    App::install(Rc::clone(&a));
    sshclient_app::controller::wire::wire(&ui);
    ui.show().unwrap();

    for dark in [true, false] {
        let suffix = if dark { "sombre" } else { "clair" };
        if a.st.borrow().unlocked {
            a.apply_theme(dark);
        } else {
            a.start(Box::new(FixedTheme(dark)));
            // Écran de verrouillage avant la vérification.
            bench.capture(&format!("01-verrouillage-{suffix}"));
            assert!(bench.wait_for(5000, || ui.get_unlocked()), "déverrouillage attendu");
        }
        // États « refusé » et « indisponible » de l'écran de verrouillage (rendu seul).
        ui.set_unlocked(false);
        ui.set_lock_mode(2);
        ui.set_lock_message("Windows Hello n'est pas disponible sur cet appareil.".into());
        bench.capture(&format!("02-verrouillage-indisponible-{suffix}"));
        ui.set_unlocked(true);
        bench.pump(200);
        bench.capture(&format!("03-principale-{suffix}"));
    }

    // Connexion : hôte inconnu → dialogue.
    let app = app();
    app.open_session("demo", NewTab::Terminal, false, 0);
    assert!(bench.wait_for(10_000, || ui.get_dialog_visible()), "dialogue de clé d'hôte attendu");
    bench.capture("04-dialogue-cle-hote-clair");
    app.dialog_button(0);
    assert!(
        bench.wait_for(10_000, || app.st.borrow().tabs.iter().any(|t| t.banner.is_empty())),
        "terminal connecté attendu ; état : {} ; dialogue : {} {}",
        ui.get_status_left(),
        ui.get_dialog_title(),
        ui.get_dialog_text()
    );
    bench.pump(500);
    for c in "echo bonjour depuis SshClient\n".chars() {
        app.term_key(0, &c.to_string(), false, false, false);
    }
    bench.pump(800);
    bench.capture("05-terminal-clair");
    app.apply_theme(true);
    bench.pump(300);
    bench.capture("05-terminal-sombre");

    // Repos : aucun minuteur armé ni rendu pendant 10 s (terminal connecté, inactif).
    let counters = || {
        let st = app.st.borrow();
        st.tabs
            .iter()
            .find_map(|t| match &t.kind {
                sshclient_app::controller::tabs::TabKind::Term(tt) => Some((
                    tt.shared.timers_armed.load(std::sync::atomic::Ordering::Relaxed),
                    tt.shared.frames.load(std::sync::atomic::Ordering::Relaxed),
                )),
                _ => None,
            })
            .unwrap()
    };
    bench.pump(1000);
    let before = counters();
    bench.pump(10_000);
    let after = counters();
    eprintln!("repos 10 s : minuteurs {before:?} → {after:?}");
    assert_eq!(before, after, "aucun réveil de minuteur ni rendu au repos");

    // Côte à côte : terminal (A) + fichiers (B) de la même connexion.
    app.side_by_side();
    // Panneau local forcé dans le bac à sable (jamais le vrai profil).
    let local = d.path().join("local");
    std::fs::create_dir_all(&local).unwrap();
    assert!(bench.wait_for(10_000, || !ui.get_files_b().remote_path.is_empty()), "SFTP ouvert attendu");
    app.files_action(1, "cd", 0, &local.to_string_lossy());
    assert!(bench.wait_for(10_000, || ui.get_remote_b().row_count() >= 4), "liste distante attendue");
    bench.capture("06-cote-a-cote-sombre");
    // V7 : terminal (console à 50 %) et vue Fichiers (70 %) côte à côte.
    {
        use sshclient_app::ui::{TermLook, UiLook};
        ui.global::<UiLook>().set_opacity(0.7);
        ui.global::<TermLook>().set_opacity(0.5);
        ui.global::<TermLook>().set_clear(true);
        bench.capture_over_checker("06-cote-a-cote-translucide-sombre");
        ui.global::<UiLook>().set_opacity(1.0);
        ui.global::<TermLook>().set_opacity(1.0);
        ui.global::<TermLook>().set_clear(false);
        bench.pump(50);
    }

    // Copie d'un fichier distant vers le local (F5) : confirmation puis file de transferts.
    let row = (0..ui.get_remote_b().row_count())
        .find(|i| ui.get_remote_b().row_data(*i).is_some_and(|r| r.name == "rapport.txt"))
        .unwrap();
    app.files_row(1, 1, i32::try_from(row).unwrap(), false, false, false);
    app.files_key(1, "\u{F708}", false, false, false);
    assert!(bench.wait_for(3000, || ui.get_dialog_visible()));
    bench.capture("07-confirmation-copie-sombre");
    app.dialog_button(0);
    assert!(bench.wait_for(10_000, || local.join("rapport.txt").is_file()), "fichier copié attendu");
    bench.pump(600);
    app.apply_theme(false);
    bench.pump(300);
    bench.capture("08-fichiers-transfert-clair");
    assert_eq!(std::fs::read(local.join("rapport.txt")).unwrap(), b"contenu du rapport\n");

    // Propriétés (droits rwx).
    app.files_key(1, "\n", false, true, false);
    bench.pump(300);
    bench.capture("09-proprietes-clair");
    app.perms_cancel();
    app.apply_theme(true);
    app.side_by_side();
    bench.pump(300);

    // Formulaire de session.
    app.session_edit(0);
    bench.pump(300);
    bench.capture("10-formulaire-sombre");
    app.form_cancel();

    v2_screens(&bench, &app, &ui);
    v3_screens(&bench, &app, &ui, &local);
    v4_tab_drag(&bench, &app, &ui);
    v4_frames(&bench, &app, &ui);

    // Fermeture propre.
    let tabs: Vec<u64> = app.st.borrow().tabs.iter().map(|t| t.id).collect();
    for t in tabs {
        app.remove_tab(t);
    }
    bench.pump(300);
    drop(app);
    drop(a);
    App::uninstall();
    drop(srv);
    rt.shutdown_timeout(Duration::from_secs(2));
}

/// V4 F : glisser un onglet à la souris (évènements pointeur réels) : capture
/// pendant le glisser (repère d'insertion), puis ordre vérifié après le relâchement.
fn v4_tab_drag(bench: &Bench, app: &Rc<App>, ui: &AppWindow) {
    use slint::platform::{PointerEventButton, WindowEvent};
    use slint::LogicalPosition;
    app.layout_changed(0);
    app.apply_theme(false);
    bench.pump(300);
    let before = app.st.borrow().groups[0].order.clone();
    assert!(before.len() >= 2, "deux onglets attendus : {before:?}");
    // Barre du groupe A : x ≈ 262 (panneau des sessions de 260 px), y ≈ 98.
    let (x0, y) = (300.0_f32, 98.0_f32);
    let w = &bench.window;
    w.dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(x0, y) });
    w.dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(x0, y),
        button: PointerEventButton::Left,
    });
    bench.pump(50);
    for step in 1..=12 {
        #[allow(clippy::cast_precision_loss)]
        let x = x0 + 40.0 * step as f32;
        w.dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(x, y) });
        bench.pump(20);
    }
    bench.capture("61-onglet-glisser-clair");
    let end = x0 + 480.0;
    w.dispatch_event(WindowEvent::PointerReleased {
        position: LogicalPosition::new(end, y),
        button: PointerEventButton::Left,
    });
    bench.pump(200);
    let after = app.st.borrow().groups[0].order.clone();
    assert_eq!(after.first(), before.get(1), "le premier onglet doit être passé après le second : {after:?}");
    assert_eq!(after.len(), before.len());
    // Échap pendant un glisser : annulation, ordre inchangé.
    let before = after;
    w.dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(x0, y) });
    w.dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(x0, y),
        button: PointerEventButton::Left,
    });
    bench.pump(30);
    w.dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(x0 + 300.0, y) });
    bench.pump(30);
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: slint::platform::Key::Escape.into() });
    ui.window().dispatch_event(WindowEvent::KeyReleased { text: slint::platform::Key::Escape.into() });
    bench.pump(30);
    w.dispatch_event(WindowEvent::PointerReleased {
        position: LogicalPosition::new(x0 + 300.0, y),
        button: PointerEventButton::Left,
    });
    bench.pump(100);
    assert_eq!(app.st.borrow().groups[0].order, before, "Échap doit annuler le glisser");

    // V4 G : palette ouverte (requête vide puis filtrée), clair et sombre.
    for dark in [false, true] {
        let s = if dark { "sombre" } else { "clair" };
        app.apply_theme(dark);
        app.palette_open();
        bench.capture(&format!("62-palette-{s}"));
        ui.set_palette_query("fich".into());
        app.palette_query("fich");
        bench.capture(&format!("63-palette-filtre-{s}"));
        app.palette_close();
    }
    app.apply_theme(false);
    v4_layout_memory(bench, app, ui);
}

/// V4 H : disposition mémorisée : appliquée à la première connexion de la
/// session, mise à jour par l'utilisateur, réinitialisée, écrite dans
/// `meta.json` par le minuteur monocoup des réglages (aucun nouveau minuteur).
fn v4_layout_memory(bench: &Bench, app: &Rc<App>, ui: &AppWindow) {
    use sshclient_core::meta::{Disposition, Meta};
    // Tous les onglets fermés : la prochaine connexion à « demo » est la première.
    let tabs: Vec<u64> = app.st.borrow().tabs.iter().map(|t| t.id).collect();
    for t in tabs {
        app.remove_tab(t);
    }
    assert!(bench.wait_for(5000, || !app.st.borrow().conns.iter().any(|c| c.alias == "demo" && c.is_live())));
    app.ctx.meta.lock().unwrap().set_layout("demo", Some(Disposition::Superpose), Some(0.3)).unwrap();
    assert_eq!(ui.get_layout(), 0);
    app.open_session("demo", NewTab::Terminal, false, 0);
    assert!(
        bench.wait_for(10_000, || !app.st.borrow().groups[1].order.is_empty()),
        "vue Fichiers ouverte dans le groupe B (disposition mémorisée)"
    );
    assert_eq!(ui.get_layout(), 2, "superposé");
    assert!((ui.get_ratio() - 0.3).abs() < 1e-3);
    // Panneau local ramené dans le bac à sable (jamais le vrai profil à l'écran).
    assert!(bench.wait_for(10_000, || !ui.get_files_b().remote_path.is_empty()));
    app.files_action(1, "cd", 0, &app.ctx.data_dir.to_string_lossy());
    bench.pump(300);
    bench.capture("64-disposition-memorisee-clair");
    // L'utilisateur passe en côte à côte : mémorisé pour la session active.
    app.tab_select(0, 0);
    ui.invoke_layout_changed(1);
    bench.pump(50);
    assert_eq!(app.ctx.meta.lock().unwrap().get("demo").disposition, Some(Disposition::Cote));
    // Écrit par le minuteur des réglages (2 s).
    assert!(bench.wait_for(4000, || {
        Meta::load(&app.ctx.meta_path()).0.get("demo").disposition == Some(Disposition::Cote)
    }));
    // Menu de la session : « Réinitialiser la disposition ».
    app.layout_reset("demo");
    assert!(app.ctx.meta.lock().unwrap().get("demo").disposition.is_none());
    assert!(bench.wait_for(4000, || Meta::load(&app.ctx.meta_path()).0.get("demo").disposition.is_none()));
    app.layout_changed(0);
    bench.pump(100);

    // V4 I : menus contextuels (icônes + raccourcis) et segments de la barre d'état.
    let row = (0..i32::try_from(app.st.borrow().rows.len()).unwrap())
        .find(|i| app.session_at(*i).is_some_and(|s| s.alias == "demo"))
        .unwrap();
    app.st.borrow_mut().act.running.push(tokio_util::sync::CancellationToken::new());
    app.status_segments_refresh();
    app.session_menu(row, 120.0, 210.0);
    bench.capture("65-menu-session-clair");
    app.menu_close();
    app.apply_theme(true);
    let files_group = (0..2).find(|g| {
        let st = app.st.borrow();
        st.groups[*g].active.is_some_and(|id| st.tabs.iter().any(|t| t.id == id && !t.is_term()))
    });
    if let Some(g) = files_group {
        app.files_menu(g, 1, 1, false, 900.0, 300.0);
        bench.capture("66-menu-fichiers-sombre");
        app.menu_close();
        // V4 J (revue) : ligne déjà sélectionnée du panneau INACTIF, clic droit :
        // ce panneau devient actif (les opérations du menu le visent).
        let active = || if g == 0 { ui.get_files_a().active_side } else { ui.get_files_b().active_side };
        app.files_row(g, 0, 0, false, false, false);
        app.files_row(g, 1, 1, false, false, false);
        bench.pump(50);
        assert_eq!(active(), 1);
        app.files_menu(g, 0, 0, true, 300.0, 300.0);
        bench.pump(50);
        assert_eq!(active(), 0, "le menu vise le panneau cliqué");
        app.menu_close();
    }
    app.status_segment("actions", 400.0, 770.0);
    bench.capture("67-menu-barre-etat-sombre");
    app.menu_close();
    // V7 : menu Affichage (plein écran et son raccourci).
    app.main_menu(1, 76.0, 28.0);
    bench.capture("71-menu-affichage-sombre");
    app.menu_close();
    // V7 : mode épuré (sessions seules, onglets gardés).
    app.clean_view_toggle();
    bench.capture("72-mode-epure-sombre");
    app.clean_view_toggle();
    app.st.borrow_mut().act.running.clear();
    app.status_segments_refresh();
    app.apply_theme(false);
}

/// V5 D : panneau Tunnels, SOCKS authentifié EN MARCHE (tunnel factice,
/// identifiants aléatoires réels) : masqué par défaut, puis « Afficher ».
fn socks_shots(bench: &Bench, app: &Rc<App>, name: &str) {
    use sshclient_core::tunnel::RunningTunnel;
    let id = app.st.borrow().tun.list.list[1].id;
    let auth = std::sync::Arc::new(sshclient_core::socks::SocksAuth::generate().unwrap());
    app.st.borrow_mut().tun.running.insert(id, (0, RunningTunnel::fake(1080, Some(auth), false)));
    app.tunnels_open();
    app.tunnels_select(1);
    bench.capture(&format!("{name}-masque"));
    app.tunnels_reveal_toggle();
    bench.capture(&format!("{name}-revele"));
    app.tunnels_close();
    app.st.borrow_mut().tun.running.remove(&id);
}

/// V4 D : chaque fenêtre du cadre commun à 800×500 (100 %) puis à 200 %
/// (1600×1000 physiques) : contrôle « aucun contenu rogné ».
fn v4_frames(bench: &Bench, app: &Rc<App>, ui: &AppWindow) {
    use slint::platform::WindowEvent;
    let shots = |tag: &str| {
        // V6.1 : chaque onglet des Réglages (Sécurité : bilan calculé).
        for (t, n) in ["general", "interface", "console", "comportement", "securite"].iter().enumerate() {
            ui.set_prefs_tab(i32::try_from(t).unwrap_or(0));
            app.prefs_open();
            // Rendu réel : instancie la page (le `pump` du banc ne rend pas).
            bench.capture("tmp-instanciation");
            let t0 = std::time::Instant::now();
            while ui.get_prefs_sec_busy() && t0.elapsed() < std::time::Duration::from_secs(8) {
                bench.pump(100);
            }
            if *n == "securite" {
                eprintln!("bilan : {} ms, occupé {}", t0.elapsed().as_millis(), ui.get_prefs_sec_busy());
            }
            bench.capture(&format!("50-{tag}-reglages-{n}"));
            app.prefs_cancel();
        }
        ui.set_prefs_tab(0);
        let first = app.st.borrow().act.actions.list.first().map(|a| a.id);
        app.actions_open(first);
        bench.capture(&format!("51-{tag}-actions"));
        app.actions_close();
        app.shortcuts_open();
        bench.capture(&format!("52-{tag}-raccourcis"));
        app.shortcuts_close();
        app.tunnels_open();
        app.tunnels_select(1);
        bench.capture(&format!("53-{tag}-tunnels"));
        app.tunnels_close();
        socks_shots(bench, app, &format!("53b-{tag}-tunnels-socks"));
        app.kh_open();
        bench.pump(300);
        bench.capture(&format!("54-{tag}-hotes-connus"));
        app.kh_close();
        app.journal_open();
        bench.pump(300);
        bench.capture(&format!("55-{tag}-journal"));
        app.journal_close();
        app.keygen_open();
        bench.capture(&format!("56-{tag}-generer-cle"));
        app.keygen_cancel();
        app.backup_export_open();
        bench.capture(&format!("57-{tag}-sauvegarde"));
        app.backup_cancel();
        app.session_new();
        bench.capture(&format!("58-{tag}-formulaire"));
        app.form_cancel();
        app.dialog(
            sshclient_app::controller::dialogs::DialogSpec {
                title: "Supprimer 3 élément(s) ?".into(),
                text: "Les éléments seront supprimés définitivement du serveur.".into(),
                detail: "/srv/a\n/srv/b\n/srv/c".into(),
                danger: true,
                buttons: vec!["Supprimer".into(), "Annuler".into()],
                ..Default::default()
            },
            |_, _| {},
        );
        bench.capture(&format!("59-{tag}-confirmation"));
        app.dialog_button(1);
        ui.set_import_visible(true);
        bench.capture(&format!("60-{tag}-import"));
        ui.set_import_visible(false);
        bench.pump(100);
    };
    app.apply_theme(false);
    bench.window.set_size(PhysicalSize::new(800, 500));
    bench.pump(200);
    shots("800x500");
    bench.window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });
    bench.window.set_size(PhysicalSize::new(1600, 1000));
    bench.pump(200);
    app.apply_theme(true);
    shots("200pc");
    // V4 K : trois écrans clés à 150 % (vue principale, panneau Journal, palette).
    bench.window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.5 });
    bench.window.set_size(PhysicalSize::new(1920, 1200));
    app.apply_theme(false);
    bench.pump(300);
    bench.capture("68-150pc-principale");
    app.panel_open(sshclient_app::controller::panel::Panel::Journal);
    bench.pump(300);
    bench.capture("69-150pc-panneau-journal");
    app.panel_close();
    app.palette_open();
    bench.capture("70-150pc-palette");
    app.palette_close();
    bench.window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.0 });
    bench.window.set_size(PhysicalSize::new(1280, 800));
    bench.pump(200);
}

/// Écrans modifiés par la V3, en sombre puis en clair.
fn v3_screens(bench: &Bench, app: &Rc<App>, ui: &AppWindow, local: &std::path::Path) {
    // Job de dossier « Terminé avec 2 erreur(s) » (vrai serveur, 2 refus).
    // Terminal actif dans le groupe A : « côte à côte » envoie les Fichiers en B.
    let term_idx = {
        let st = app.st.borrow();
        st.groups[0].order.iter().position(|id| st.tabs.iter().any(|t| t.id == *id && t.is_term())).unwrap()
    };
    app.tab_select(0, term_idx);
    app.side_by_side();
    assert!(bench.wait_for(10_000, || ui.get_remote_b().row_count() >= 4), "liste distante attendue");
    let row = (0..ui.get_remote_b().row_count())
        .find(|i| ui.get_remote_b().row_data(*i).is_some_and(|r| r.name == "lot"))
        .unwrap();
    app.files_row(1, 1, i32::try_from(row).unwrap(), false, false, false);
    app.files_key(1, "\u{F708}", false, false, false);
    let shown = bench.wait_for(3000, || ui.get_dialog_visible());
    assert!(
        shown,
        "confirmation attendue ; dialogue courant : {:?}",
        app.st.borrow().dialog_current.as_ref().map(|p| p.spec.title.clone())
    );
    app.dialog_button(0);
    let job = || {
        let st = app.st.borrow();
        st.tabs.iter().find_map(|t| match &t.kind {
            sshclient_app::controller::tabs::TabKind::Files(f) => {
                f.snapshot.as_ref().and_then(|s| s.jobs.iter().find(|j| j.failed > 0).map(|j| j.id))
            }
            _ => None,
        })
    };
    assert!(bench.wait_for(10_000, || job().is_some()), "job avec erreurs attendu");
    bench.pump(600);
    assert_eq!(std::fs::read_dir(local.join("lot")).unwrap().count(), 4);
    let job_id = job().unwrap();
    // Dépôt depuis l'Explorateur : groupe actif = vue Fichiers.
    let drop_src = local.join("a-deposer");
    std::fs::create_dir_all(&drop_src).unwrap();
    std::fs::write(drop_src.join("notes.txt"), "n").unwrap();
    for dark in [true, false] {
        let s = if dark { "sombre" } else { "clair" };
        app.apply_theme(dark);
        bench.pump(200);
        bench.capture(&format!("40-file-erreurs-{s}"));
        app.files_action(1, "failures", 1, &job_id.to_string());
        assert!(bench.wait_for(3000, || ui.get_dialog_visible()));
        bench.capture(&format!("41-liste-echecs-{s}"));
        app.dialog_button(0);
        bench.pump(100);
        app.st.borrow_mut().active_group = 1;
        app.drop_file(drop_src.clone());
        app.drop_file(local.join("rapport.txt"));
        assert!(bench.wait_for(3000, || ui.get_dialog_visible()), "confirmation de dépôt attendue");
        bench.capture(&format!("42-depot-confirmation-{s}"));
        app.dialog_button(1);
        bench.pump(100);
        // Formulaire d'action : champ de capture du raccourci.
        let first = app.st.borrow().act.actions.list.first().map(|a| a.id);
        app.actions_open(first);
        app.action_form_start_capture();
        bench.capture(&format!("43-action-capture-{s}"));
        app.action_form_cancel_capture();
        // V5 B : exécutable sur un chemin réseau → refus à l'enregistrement.
        app.actions_new();
        ui.set_af_name("Outil partagé".into());
        ui.set_af_kind(1);
        ui.set_af_command(r"\\serveur\partage\outil.exe".into());
        app.actions_save();
        bench.pump(60);
        let err = ui.get_af_error();
        assert!(err.contains("chemin réseau refusé") || err.contains("network path refused"), "{err}");
        bench.capture(&format!("46-action-chemin-reseau-{s}"));
        app.actions_close();
        // Tunnels : SOCKS authentifié en marche (V5 : masqué puis « Afficher »).
        socks_shots(bench, app, &format!("44-tunnels-socks-{s}"));
        // Hôtes connus : 2 fichiers (dossier ssh + UserKnownHostsFile de prod-web).
        app.kh_open();
        assert!(bench.wait_for(5000, || ui.get_kh_sources().row_count() >= 2), "2 sources attendues");
        ui.set_kh_source_index(1);
        app.kh_refresh();
        assert!(bench.wait_for(5000, || ui.get_kh_rows().row_count() == 1), "entrée du fichier de session");
        bench.capture(&format!("45-hotes-connus-sources-{s}"));
        app.kh_close();
    }
    app.side_by_side();
    bench.pump(200);
}

/// Fenêtres et vues de la V2, en sombre puis en clair.
fn v2_screens(bench: &Bench, app: &Rc<App>, ui: &AppWindow) {
    use sshclient_core::actions::{Action, ActionKind};
    use sshclient_core::meta::SessionMeta;
    use sshclient_core::reach::Reach;
    use sshclient_core::tunnel::{TunnelKind, TunnelSpec};
    // Vue principale remplie : favoris, groupes, tags, pastilles, barre d'actions.
    {
        let mut m = app.ctx.meta.lock().unwrap();
        m.set(
            "demo",
            &SessionMeta {
                favori: true,
                groupe: "Labo".into(),
                tags: vec!["linux".into(), "test".into()],
                ..SessionMeta::default()
            },
        )
        .unwrap();
        m.set(
            "prod-web",
            &SessionMeta {
                favori: false,
                groupe: "Production".into(),
                tags: vec!["web".into()],
                ..SessionMeta::default()
            },
        )
        .unwrap();
    }
    {
        let mut st = app.st.borrow_mut();
        st.reach.map.insert("demo".into(), Reach::Reachable);
        st.reach.map.insert("prod-web".into(), Reach::Unreachable);
        st.reach.map.insert("bastion".into(), Reach::NotTested);
        for (nom, kind, cmd) in [
            ("Uptime", ActionKind::Remote, "uptime"),
            ("Redémarrer nginx", ActionKind::Remote, "sudo systemctl restart nginx"),
            ("Ping local", ActionKind::Local, "cmd.exe"),
        ] {
            let a = Action {
                nom: nom.into(),
                kind,
                session: "demo".into(),
                commande: cmd.into(),
                ..Action::default()
            };
            st.act.actions.upsert(&a).unwrap();
        }
        let id = st.act.actions.list[0].id;
        st.act.set_combo(
            sshclient_core::shortcuts::Owner::Action(id),
            Some(sshclient_core::shortcuts::Combo::parse("Ctrl+F9").unwrap()),
        );
        st.tun
            .list
            .upsert(&TunnelSpec {
                nom: "PostgreSQL".into(),
                session: "demo".into(),
                kind: TunnelKind::Local,
                port_local: 15432,
                cible: "127.0.0.1".into(),
                port_cible: 5432,
                ..TunnelSpec::default()
            })
            .unwrap();
        st.tun
            .list
            .upsert(&TunnelSpec {
                nom: "Proxy".into(),
                session: "demo".into(),
                kind: TunnelKind::Socks,
                port_local: 1080,
                ..TunnelSpec::default()
            })
            .unwrap();
    }
    app.refresh_session_list();
    app.refresh_action_bar();
    for dark in [true, false] {
        let s = if dark { "sombre" } else { "clair" };
        app.apply_theme(dark);
        bench.pump(200);
        bench.capture(&format!("20-principale-v2-{s}"));
        // V7 : vue Fichiers à 60 % et console à 50 % (DWM simulé), sur un damier.
        {
            use sshclient_app::ui::{TermLook, UiLook};
            ui.global::<UiLook>().set_opacity(0.6);
            ui.global::<TermLook>().set_opacity(0.5);
            ui.global::<TermLook>().set_clear(true);
            bench.capture_over_checker(&format!("22-translucide-{s}"));
            ui.global::<UiLook>().set_opacity(1.0);
            ui.global::<TermLook>().set_opacity(1.0);
            ui.global::<TermLook>().set_clear(false);
            bench.pump(50);
        }
        for (t, n) in ["general", "interface", "console", "comportement", "securite"].iter().enumerate() {
            ui.set_prefs_tab(i32::try_from(t).unwrap_or(0));
            app.prefs_open();
            // Rendu réel : instancie la page (le `pump` du banc ne rend pas).
            bench.capture("tmp-instanciation");
            let t0 = std::time::Instant::now();
            while ui.get_prefs_sec_busy() && t0.elapsed() < std::time::Duration::from_secs(8) {
                bench.pump(100);
            }
            if *n == "securite" {
                eprintln!("bilan : {} ms, occupé {}", t0.elapsed().as_millis(), ui.get_prefs_sec_busy());
            }
            bench.capture(&format!("21-reglages-{s}-{n}"));
            app.prefs_cancel();
        }
        ui.set_prefs_tab(0);
        let first = app.st.borrow().act.actions.list.first().map(|a| a.id);
        app.actions_open(first);
        bench.capture(&format!("22-actions-{s}"));
        app.actions_close();
        app.shortcuts_open();
        app.shortcuts_select(1);
        bench.capture(&format!("23-raccourcis-{s}"));
        app.shortcuts_start();
        bench.capture(&format!("24-raccourcis-capture-{s}"));
        app.shortcuts_close();
        app.tunnels_open();
        app.tunnels_select(0);
        bench.capture(&format!("25-tunnels-{s}"));
        app.tunnels_close();
        app.kh_open();
        assert!(bench.wait_for(5000, || ui.get_kh_rows().row_count() > 0), "hôtes connus attendus");
        app.kh_select(0);
        bench.capture(&format!("26-hotes-connus-{s}"));
        app.kh_close();
        app.journal_open();
        bench.pump(300);
        bench.capture(&format!("27-journal-{s}"));
        app.journal_close();
        app.keygen_open();
        bench.capture(&format!("28-generer-cle-{s}"));
        app.keygen_cancel();
        app.backup_export_open();
        bench.capture(&format!("29-sauvegarde-export-{s}"));
        app.backup_cancel();
        // Aperçu d'import (rendu seul, données factices).
        ui.set_import_rows(slint::ModelRc::new(slint::VecModel::from(vec![
            sshclient_app::ui::ImportRow {
                name: "demo".into(),
                status: "existe déjà — cocher pour REMPLACER".into(),
                include: false,
                enabled: true,
            },
            sshclient_app::ui::ImportRow {
                name: "prod-db".into(),
                status: "nouveau".into(),
                include: true,
                enabled: true,
            },
            sshclient_app::ui::ImportRow {
                name: "action 3".into(),
                status: "rejeté : nom : obligatoire".into(),
                include: false,
                enabled: false,
            },
            // V5 B : élément au chemin réseau (message réel de la validation).
            sshclient_app::ui::ImportRow {
                name: "partage".into(),
                status: "rejeté : Le chemin de la clé est refusé : chemin réseau (\\\\serveur\\partage…) ou espace \
                         en tête. Copiez la clé sur ce poste."
                    .into(),
                include: false,
                enabled: false,
            },
        ])));
        ui.set_import_visible(true);
        bench.capture(&format!("30-import-apercu-{s}"));
        ui.set_import_visible(false);
        // Verrouillage manuel : écran de déverrouillage.
        app.lock_now();
        bench.capture(&format!("31-verrouille-{s}"));
        ui.set_unlocked(true);
        app.st.borrow_mut().locked_now = false;
        bench.pump(200);
    }
}
