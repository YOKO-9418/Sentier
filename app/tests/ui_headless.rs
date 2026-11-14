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
    let bench = Bench { window, queue, out: sandbox_root().join("captures") };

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
        ..Default::default()
    }));
    let config = format!(
        "# Configuration de test\r\nHost demo\r\n    HostName 127.0.0.1\r\n    Port {}\r\n    User alice\r\n    \
         IdentityFile \"{}\"\r\n    IdentityAgent none\r\n\r\nHost prod-web\r\n    HostName web.exemple.fr\r\n    \
         User deploy\r\n    Port 2222\r\n\r\nHost bastion\r\n    HostName 10.0.0.1\r\n    ProxyJump jump\r\n\r\n\
         Host *\r\n    ServerAliveInterval 30\r\n",
        srv.port,
        key.to_string_lossy().replace('\\', "/")
    );
    std::fs::write(ssh.join("config"), config).unwrap();
    let data = d.path().join("data");

    let ui = AppWindow::new().unwrap();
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
    let state = State { settings: Settings::default(), ..State::default() };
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

    // ProxyJump : refus clair avec bouton Windows Terminal.
    app.open_session("bastion", NewTab::Terminal, false, 0);
    assert!(bench.wait_for(5000, || ui.get_dialog_visible()));
    bench.capture("11-proxyjump-refuse-sombre");
    app.dialog_button(1);
    bench.pump(200);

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
