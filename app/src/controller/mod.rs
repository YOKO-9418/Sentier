//! Contrôleur de l'application (thread UI).
//!
//! - `App` vit dans le thread UI (thread-local) ; les tâches réseau et les
//!   threads bloquants lui parlent via [`post`], qui passe par
//!   `slint::invoke_from_event_loop` (jamais d'accès direct à l'UI).
//! - `Ctx` contient ce qui est partagé avec les autres threads (Send + Sync).
//! - Aucun emprunt de `State` n'est conservé pendant un appel qui pourrait
//!   rappeler le contrôleur (emprunts courts, données copiées).

pub mod conns;
pub mod dialogs;
pub mod files;
pub mod lock;
pub mod sessions;
pub mod tabs;
pub mod wire;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use slint::ComponentHandle;
use sshclient_core::access::LockScreen;
use sshclient_core::ports::{Authenticator, FileReplacer, WindowId};
use sshclient_core::ssh_config::Loaded;
use sshclient_core::ssh_config::Session;
use sshclient_core::vault::Vault;

use crate::settings::Settings;
use crate::term::font::FontFace;
use crate::ui::AppWindow;

/// Données partagées avec les tâches réseau et les threads bloquants.
pub struct Ctx {
    pub ssh_dir: PathBuf,
    pub data_dir: PathBuf,
    pub home: PathBuf,
    pub local_user: String,
    pub auth: Arc<dyn Authenticator>,
    pub vault: Arc<Mutex<Vault>>,
    pub replacer: Arc<dyn FileReplacer>,
    pub rt: tokio::runtime::Handle,
    hwnd: AtomicIsize,
    /// Chemin du ssh par défaut (`--ssh-dir` non donné).
    pub default_ssh_dir: bool,
}

impl Ctx {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ssh_dir: PathBuf,
        data_dir: PathBuf,
        local_user: String,
        auth: Arc<dyn Authenticator>,
        vault: Vault,
        replacer: Arc<dyn FileReplacer>,
        rt: tokio::runtime::Handle,
        default_ssh_dir: bool,
    ) -> Self {
        let home = ssh_dir.parent().map(PathBuf::from).unwrap_or_else(|| ssh_dir.clone());
        Self {
            ssh_dir,
            data_dir,
            home,
            local_user,
            auth,
            vault: Arc::new(Mutex::new(vault)),
            replacer,
            rt,
            hwnd: AtomicIsize::new(0),
            default_ssh_dir,
        }
    }

    /// Fenêtre principale (pour rattacher Windows Hello et les dialogues système).
    pub fn window(&self) -> Option<WindowId> {
        Some(self.hwnd.load(Ordering::Relaxed)).filter(|h| *h != 0)
    }

    pub fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    pub fn config_path(&self) -> PathBuf {
        self.ssh_dir.join("config")
    }
}

/// État du thread UI.
#[derive(Default)]
pub struct State {
    pub lock: LockScreen,
    pub unlocked: bool,
    pub locked_mode: bool,
    pub settings: Settings,
    pub font: Option<Arc<FontFace>>,
    pub dark: bool,
    pub config: Option<Loaded>,
    pub sessions: Vec<Session>,
    /// Index des sessions affichées (après recherche) → index dans `sessions`.
    pub shown: Vec<usize>,
    pub dialogs: VecDeque<dialogs::Pending>,
    pub dialog_current: Option<dialogs::Pending>,
    pub form: Option<sessions::FormCtx>,
    pub conns: Vec<conns::ConnEntry>,
    pub tabs: Vec<tabs::Tab>,
    pub groups: [tabs::Group; 2],
    pub active_group: usize,
    pub next_id: u64,
    pub status: String,
    pub status_error: bool,
    pub theme_watch: Option<Box<dyn Send>>,
    /// Avertissements du démarrage (fichiers corrompus…), affichés après déverrouillage.
    pub startup_warnings: Vec<String>,
    /// Cible du dialogue Propriétés (onglet, chemin distant).
    pub perms_target: Option<(u64, Option<String>)>,
}

impl State {
    pub fn new_id(&mut self) -> u64 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.next_id
    }
}

pub struct App {
    pub ui: AppWindow,
    pub ctx: Arc<Ctx>,
    pub st: RefCell<State>,
}

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

/// Exécute `f` avec l'application (thread UI uniquement).
pub fn with_app(f: impl FnOnce(&Rc<App>)) {
    let app = APP.with(|a| a.borrow().clone());
    if let Some(app) = app {
        f(&app);
    }
}

/// Depuis n'importe quel thread : exécute `f` dans le thread UI.
pub fn post(f: impl FnOnce(&Rc<App>) + Send + 'static) {
    // Échec seulement si la boucle UI est terminée : plus rien à afficher.
    let _ = slint::invoke_from_event_loop(move || with_app(f));
}

impl App {
    pub fn install(app: Rc<App>) {
        APP.with(|a| *a.borrow_mut() = Some(app));
    }

    pub fn uninstall() -> Option<Rc<App>> {
        APP.with(|a| a.borrow_mut().take())
    }

    /// Mémorise le HWND de la fenêtre (après affichage).
    pub fn capture_hwnd(&self) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = self.ui.window().window_handle().window_handle() {
            if let RawWindowHandle::Win32(w) = h.as_raw() {
                self.ctx.hwnd.store(w.hwnd.get(), Ordering::Relaxed);
            }
        }
    }

    /// Message dans la barre d'état (jamais de secret).
    pub fn status(&self, msg: impl Into<String>, error: bool) {
        let msg = msg.into();
        self.ui.set_status_left(msg.as_str().into());
        self.ui.set_status_error(error);
        let mut st = self.st.borrow_mut();
        st.status = msg;
        st.status_error = error;
    }

    /// Lance une tâche bloquante puis rappelle `done` dans le thread UI.
    pub fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&Rc<App>, T) + Send + 'static,
    ) {
        let h = self.ctx.rt.spawn_blocking(work);
        self.ctx.rt.spawn(async move {
            match h.await {
                Ok(v) => post(move |app| done(app, v)),
                Err(e) => {
                    let m = format!("Erreur interne (tâche interrompue) : {e}");
                    post(move |app| app.status(m, true));
                }
            }
        });
    }

    pub fn apply_theme(self: &Rc<Self>, dark: bool) {
        self.st.borrow_mut().dark = dark;
        self.ui.set_dark(dark);
        self.retheme_terminals(dark);
    }

    /// Démarre l'application : écran de verrouillage, thème, police.
    pub fn start(self: &Rc<Self>, theme: Box<dyn sshclient_core::ports::ThemeSource>) {
        self.apply_theme(theme.is_dark());
        let watch = theme.watch(Box::new(|dark| post(move |app| app.apply_theme(dark))));
        match watch {
            Ok(w) => self.st.borrow_mut().theme_watch = Some(w),
            Err(e) => self.status(format!("Suivi du thème indisponible : {e}"), false),
        }
        // Police chargée hors du thread UI.
        self.blocking(FontFace::load_system, |app, r| match r {
            Ok(f) => app.st.borrow_mut().font = Some(f),
            Err(e) => app.status(format!("Police du terminal : {e}"), true),
        });
        self.lock_start();
    }

    /// Enregistre les réglages (appelé à la fermeture, boucle UI terminée).
    pub fn save_settings_now(&self) {
        let mut s = self.st.borrow().settings.clone();
        let w = self.ui.window();
        s.maximized = w.is_maximized();
        if !s.maximized {
            let sf = w.scale_factor().max(0.5);
            let size = w.size().to_logical(sf);
            let pos = w.position();
            s.window_width = f32_to_u32(size.width);
            s.window_height = f32_to_u32(size.height);
            s.window_x = Some(pos.x);
            s.window_y = Some(pos.y);
        }
        s.layout = u8::try_from(self.ui.get_layout()).unwrap_or(0);
        s.ratio = self.ui.get_ratio();
        s.sidebar_visible = self.ui.get_sidebar_visible();
        let s = s.sanitized();
        if let Err(e) = s.save(&self.ctx.settings_path(), self.ctx.replacer.as_ref()) {
            eprintln!("enregistrement des réglages impossible : {e}");
        }
    }
}

/// Conversion bornée d'une longueur en pixels.
pub fn f32_to_u32(v: f32) -> u32 {
    if v.is_finite() && v > 0.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let r = v.min(1.0e6) as u32;
        r
    } else {
        0
    }
}

/// Conversion bornée en entier signé (coordonnées, deltas).
pub fn f32_to_i32(v: f32) -> i32 {
    if v.is_finite() {
        #[allow(clippy::cast_possible_truncation)]
        let r = v.clamp(-1.0e6, 1.0e6) as i32;
        r
    } else {
        0
    }
}
