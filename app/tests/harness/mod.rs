//! Harnais headless partagé (V4) : application RÉELLE (UI Slint + contrôleur),
//! bac à sable, sans serveur ; plateforme Slint installée une fois par processus.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{EventLoopProxy, Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, PhysicalSize, SharedString};

use sshclient_app::controller::dialogs::DialogSpec;
use sshclient_app::controller::{App, Ctx, State};
use sshclient_app::settings::Settings;
use sshclient_app::ui::AppWindow;
use sshclient_core::ports::fake::{FakeSecretStore, ScriptedAuthenticator};
use sshclient_core::ports::{RenameReplacer, ThemeSource, VerifyOutcome};
use sshclient_core::testutil::TempDir;
use sshclient_core::vault::Vault;

pub type Job = Box<dyn FnOnce() + Send>;

/// Clignotement du curseur de texte désactivé (mesures).
pub static NO_CARET_BLINK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 7.1.5 : demandes de fermeture de l'application (la boucle du banc continue).
pub static QUITS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub struct Queue(Arc<Mutex<VecDeque<Job>>>);

impl EventLoopProxy for Queue {
    fn quit_event_loop(&self) -> Result<(), slint::EventLoopError> {
        QUITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }
    fn invoke_from_event_loop(&self, event: Job) -> Result<(), slint::EventLoopError> {
        self.0.lock().unwrap().push_back(event);
        Ok(())
    }
}

pub struct Headless {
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
    /// Curseur de texte : clignotement de 1 s (défaut Slint) sauf si
    /// `NO_CARET_BLINK` (équivalent du réglage Windows « aucun clignotement »).
    fn cursor_flash_cycle(&self) -> Duration {
        if NO_CARET_BLINK.load(std::sync::atomic::Ordering::Relaxed) {
            Duration::ZERO
        } else {
            Duration::from_millis(1000)
        }
    }
}

pub struct FixedTheme;
impl ThemeSource for FixedTheme {
    fn is_dark(&self) -> bool {
        false
    }
    fn watch(&self, _: Box<dyn Fn(bool) + Send + 'static>) -> io::Result<Box<dyn Send>> {
        Ok(Box::new(()))
    }
}

/// Application réelle déverrouillée dans un bac à sable, fenêtre headless.
pub struct Harness {
    pub app: Rc<App>,
    pub ui: AppWindow,
    window: Rc<MinimalSoftwareWindow>,
    queue: Arc<Mutex<VecDeque<Job>>>,
    _rt: tokio::runtime::Runtime,
    _dir: TempDir,
}

impl Harness {
    pub fn new(name: &str) -> Self {
        Self::with_settings(name, Settings::default())
    }

    /// Banc avec des réglages choisis (ex. verrouillage automatique désactivé).
    pub fn with_settings(name: &str, settings: Settings) -> Self {
        let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Verified; 4], vec![]);
        let h = Self::build(name, settings, auth);
        assert!(h.wait_for(5000, || h.ui.get_unlocked()), "déverrouillage attendu");
        h.pump(100);
        h
    }

    /// 7.1.2 : banc laissé sur l'écran de verrouillage, authentificateur choisi.
    pub fn locked(name: &str, settings: Settings, auth: ScriptedAuthenticator) -> Self {
        let h = Self::build(name, settings, auth);
        h.pump(400);
        h
    }

    fn build(name: &str, mut settings: Settings, auth: ScriptedAuthenticator) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        window.set_size(PhysicalSize::new(1100, 700));
        let queue: Arc<Mutex<VecDeque<Job>>> = Arc::default();
        slint::platform::set_platform(Box::new(Headless {
            window: window.clone(),
            queue: Arc::clone(&queue),
            start: Instant::now(),
        }))
        .unwrap();
        let d = TempDir::new(name);
        let ssh = d.path().join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::write(
            ssh.join("config"),
            "Host demo\r\n    HostName 127.0.0.1\r\n    Port 1\r\n    User alice\r\n    IdentityAgent none\r\n",
        )
        .unwrap();
        let data = d.path().join("data");
        let ui = AppWindow::new().unwrap();
        // V5.2 : langue toujours explicite (Slint choisirait sinon celle du
        // système) ; `SSHCLIENT_TEST_LANG=en-US` rejoue les bancs en anglais.
        let pref = sshclient_core::display::LangPref::parse(
            &std::env::var("SSHCLIENT_TEST_LANG").unwrap_or_default(),
        );
        if pref != sshclient_core::display::LangPref::Auto {
            // Aussi dans les réglages : « Appliquer » (`prefs_apply`) résoudrait sinon
            // « auto » en langue du système (runner de la CI en anglais).
            if settings.lang == sshclient_core::display::LangPref::Auto {
                settings.lang = pref;
            }
            let p = sshclient_core::display::Prefs { lang: pref, ..Default::default() };
            sshclient_core::display::set_current(p.resolve(sshclient_core::display::Lang::Fr));
        }
        sshclient_app::i18n::apply(sshclient_core::display::current());
        let (vault, _) = Vault::load(
            data.join("secrets.json"),
            d.path().to_path_buf(),
            Arc::new(FakeSecretStore),
            Arc::new(RenameReplacer),
        );
        let ctx = Arc::new(Ctx::new(
            ssh,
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
        let state = State { settings, ..State::default() };
        let app = Rc::new(App { ui: ui.clone_strong(), ctx, st: RefCell::new(state) });
        App::install(Rc::clone(&app));
        sshclient_app::controller::wire::wire(&ui);
        ui.show().unwrap();
        let h = Harness { app, ui, window, queue, _rt: rt, _dir: d };
        h.app.start(Box::new(FixedTheme));
        h
    }

    /// Fait tourner la boucle (tâches postées, minuteurs, rendu) pendant `ms`.
    /// 7.1.3 : un dernier tour (tâches postées, minuteurs, rendu) suit l'échéance : un
    /// minuteur échu pendant le dernier rendu (runner chargé) est toujours exécuté ET
    /// son effet dessiné, donc `pump(N)` exécute tout minuteur de moins de N ms (avant :
    /// pas toujours) et ne laisse rien à dessiner derrière lui.
    pub fn pump(&self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        let mut last = false;
        loop {
            self.run_jobs_and_timers();
            self.window.draw_if_needed(|r| {
                let size = self.window.size();
                let mut buf = vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
                r.render(&mut buf, size.width as usize);
            });
            if last {
                break;
            }
            // Échéance atteinte : un dernier tour (jobs, minuteurs ET dessin), pour
            // qu'un minuteur échu entre-temps soit traité et son effet dessiné.
            last = Instant::now() >= end;
            if !last {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn run_jobs_and_timers(&self) {
        loop {
            let job = self.queue.lock().unwrap().pop_front();
            match job {
                Some(j) => j(),
                None => break,
            }
        }
        slint::platform::update_timers_and_animations();
    }

    /// V7 : rendu complet dans un tampon RGBA PRÉMULTIPLIÉ initialement
    /// transparent (alpha 0), comme le tampon de la vraie fenêtre translucide
    /// (`i-slint-backend-winit`, `renderer/sw.rs`) : l'alpha de chaque pixel est
    /// celui que DWM composerait avec ce qui est derrière la fenêtre.
    pub fn render_rgba(
        &self,
    ) -> (usize, usize, Vec<slint::platform::software_renderer::PremultipliedRgbaColor>) {
        self.pump(30);
        self.window.request_redraw();
        let size = self.window.size();
        let (w, h) = (size.width as usize, size.height as usize);
        let mut buf = vec![slint::platform::software_renderer::PremultipliedRgbaColor::default(); w * h];
        self.window.draw_if_needed(|r| {
            r.render(&mut buf, w);
        });
        (w, h, buf)
    }

    /// 7.1.1 : un rendu demandé (`request_redraw`) en mode `ReusedBuffer`, celui de
    /// la vraie fenêtre Windows quand l'âge du tampon `softbuffer` vaut 1
    /// (`i-slint-backend-winit`, `renderer/sw.rs`) ; le mode reste ensuite en place.
    /// Rend la boîte englobante (x, y, largeur, hauteur) de la zone REDESSINÉE (et
    /// donc présentée), `None` si rien n'est redessiné.
    pub fn render_reused_region(&self) -> Option<(i32, i32, u32, u32)> {
        self.window.request_redraw();
        let size = self.window.size();
        let w = size.width as usize;
        let mut buf = vec![slint::Rgb8Pixel::default(); w * size.height as usize];
        let mut out = None;
        self.window.draw_if_needed(|r| {
            r.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
            let region = r.render(&mut buf, w);
            let (o, s) = (region.bounding_box_origin(), region.bounding_box_size());
            if s.width > 0 && s.height > 0 {
                out = Some((o.x, o.y, s.width, s.height));
            }
        });
        out
    }

    /// Taille physique de la fenêtre du banc.
    pub fn window_size(&self) -> PhysicalSize {
        self.window.size()
    }

    pub fn wait_for(&self, ms: u64, mut cond: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.pump(10);
            if cond() {
                return true;
            }
        }
        false
    }

    /// Appui + relâchement d'une touche (texte Slint), puis traitement.
    pub fn key(&self, text: impl Into<SharedString>) {
        let text: SharedString = text.into();
        self.ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        self.ui.window().dispatch_event(WindowEvent::KeyReleased { text });
        self.pump(30);
    }

    /// V7 : combinaison réelle : modificateurs appuyés, touche, puis relâchés.
    pub fn chord(&self, mods: &[slint::platform::Key], text: impl Into<SharedString>) {
        let w = self.ui.window();
        for m in mods {
            w.dispatch_event(WindowEvent::KeyPressed { text: SharedString::from(*m) });
        }
        let text: SharedString = text.into();
        w.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        w.dispatch_event(WindowEvent::KeyReleased { text });
        for m in mods.iter().rev() {
            w.dispatch_event(WindowEvent::KeyReleased { text: SharedString::from(*m) });
        }
        self.pump(40);
    }

    /// Ouvre un dialogue générique ; renvoie la case où sera écrit le bouton choisi.
    pub fn open_dialog(&self, spec: DialogSpec) -> Rc<Cell<Option<usize>>> {
        let got = Rc::new(Cell::new(None));
        let g = Rc::clone(&got);
        self.app.dialog(spec, move |_, r| g.set(Some(r.button)));
        // Instanciation du dialogue (élément `if`) et focus initial.
        self.pump(60);
        assert!(self.ui.get_dialog_visible());
        got
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        App::uninstall();
    }
}
