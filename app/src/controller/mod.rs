//! Contrôleur de l'application (thread UI).
//!
//! - `App` vit dans le thread UI (thread-local) ; les tâches réseau et les
//!   threads bloquants lui parlent via [`post`], qui passe par
//!   `slint::invoke_from_event_loop` (jamais d'accès direct à l'UI).
//! - `Ctx` contient ce qui est partagé avec les autres threads (Send + Sync).
//! - Aucun emprunt de `State` n'est conservé pendant un appel qui pourrait
//!   rappeler le contrôleur (emprunts courts, données copiées).

pub mod actions;
pub mod appearance;
pub mod backup;
pub mod closing;
pub mod command;
pub mod conns;
pub mod dialogs;
pub mod disposition;
pub mod files;
pub mod keys;
pub mod list;
pub mod lock;
pub mod menu;
pub mod palette;
pub mod paneadapter;
pub mod panel;
pub mod prefs;
pub mod security;
pub mod sessions;
pub mod statusbar;
pub mod switcher;
pub mod taborder;
pub mod tabs;
pub mod tunnels;
pub mod wire;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use slint::ComponentHandle;
use sshclient_core::access::LockScreen;
use sshclient_core::idle::IdleLock;
use sshclient_core::journal::Journal;
use sshclient_core::meta::Meta;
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
    /// L'échec d'enregistrement des réglages a déjà été signalé (une fois par session).
    pub save_error_shown: AtomicBool,
    /// Métadonnées des sessions (`meta.json`) ; verrou jamais tenu à travers un `.await`.
    pub meta: Arc<Mutex<Meta>>,
    /// Journal local (`journal.log`), écrit par une tâche tokio.
    pub journal: Journal,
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
        meta: Meta,
        journal: Journal,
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
            save_error_shown: AtomicBool::new(false),
            meta: Arc::new(Mutex::new(meta)),
            journal,
        }
    }

    /// Fenêtre principale (pour rattacher Windows Hello et les dialogues système).
    pub fn window(&self) -> Option<WindowId> {
        Some(self.hwnd.load(Ordering::Relaxed)).filter(|h| *h != 0)
    }

    pub fn settings_path(&self) -> PathBuf {
        self.data_dir.join(crate::datafiles::SETTINGS)
    }

    pub fn meta_path(&self) -> PathBuf {
        self.data_dir.join(crate::datafiles::META)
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
    /// V4 E : panneau latéral ouvert au verrouillage (rouvert au déverrouillage).
    pub last_panel: Option<panel::Panel>,
    /// V4 E : tunnel sélectionné dans le panneau au verrouillage (-1 : aucun).
    pub last_tunnel_sel: i32,
    /// V4 G : palette de commandes ouverte (vide sinon).
    pub pal: palette::PaletteState,
    /// V4 H : `meta.json` à réécrire (disposition), par le minuteur des réglages.
    pub meta_dirty: bool,
    /// V4 I : menu contextuel ouvert (cible, lignes).
    pub menu: menu::MenuState,
    /// V4 J (revue) : dernière frappe envoyée à un terminal (une invite de saisie
    /// surgissant pendant la frappe ne prend pas le focus).
    pub last_term_key: Option<std::time::Instant>,
    pub font: Option<Arc<FontFace>>,
    /// V6 : apparence à l'ouverture des Réglages (rétablie par « Annuler »).
    pub appearance_before: Option<appearance::Appearance>,
    /// V6 : état DWM appliqué à la fenêtre (None : jamais réglé).
    pub dwm: Option<appearance::DwmState>,
    /// V6 : transparence effective du fond des terminaux.
    pub term_clear: bool,
    /// V6 : génération du dernier chargement de police (résultats périmés ignorés).
    pub font_gen: u64,
    /// V6 : familles proposées dans les Réglages (après « police intégrée »),
    /// vidées à la fermeture de la fenêtre (aucun cache).
    pub font_choices: Vec<String>,
    /// V6.1 : onglet Sécurité des Réglages (génération du calcul, compteur).
    pub security: security::SecurityState,
    /// V6 : crans de zoom en attente et minuteur monocoup armé (un par image).
    pub zoom: crate::term::zoom::ZoomAcc,
    pub zoom_armed: bool,
    /// Mode sombre EFFECTIF (7.1.1 : du thème choisi ; terminaux, widgets standard).
    pub dark: bool,
    /// 7.1.1 : thème de Windows (clair/sombre), suivi en direct ; sert au choix « Système ».
    pub windows_dark: bool,
    /// 7.1.1 : champs des couleurs du thème modifié (Réglages ouverts seulement).
    pub theme_rows: Option<Rc<slint::VecModel<crate::ui::ThemeColorRow>>>,
    pub config: Option<Loaded>,
    pub sessions: Vec<Session>,
    /// Lignes affichées (en-têtes de section, sessions → index dans `sessions`).
    pub rows: Vec<list::RowRef>,
    /// Sections repliées (clés de groupe).
    pub collapsed: std::collections::HashSet<String>,
    /// Modèle Slint de la liste, mis à jour en place.
    pub list_model: Rc<slint::VecModel<crate::ui::SessionRow>>,
    /// Pastilles de statut.
    pub reach: list::ReachState,
    /// Verrouillage manuel/automatique en cours (vues masquées, saisies suspendues).
    pub locked_now: bool,
    /// 7.1.1 : contenus à vider après la fermeture animée (`closing::Tidy`,
    /// un bit chacun) et SON minuteur monocoup (un seul).
    pub tidy: u8,
    pub tidy_timer: slint::Timer,
    /// 2026-12-12 : dernière vérification d'identité réussie (ouverture,
    /// déverrouillage, connexion) ; effacée à chaque verrouillage. Départ du
    /// délai de grâce de Windows Hello (`access::HelloPolicy`).
    pub hello_verified_at: Option<std::time::Instant>,
    /// 7.1.2 : dernière ouverture par un compte Windows SANS mot de passe
    /// (confirmé par Windows) ; `Some(hello_possible)` : conseil dans
    /// Réglages > Sécurité. `None` : autre vérification ou mode verrouillé.
    pub blank_account: Option<bool>,
    /// 7.1.2 : Hello inutilisable sur cet appareil (dernier essai) : jamais
    /// nommé sur l'écran de verrouillage, reverrouillage sans bouton Hello.
    pub hello_absent: bool,
    /// 7.1.2 : vérification d'office « compte sans mot de passe » déjà faite
    /// dans ce processus (au plus une ; voir `access::should_probe_blank`).
    pub blank_probed: bool,
    /// V7 : le plein écran a été mis PAR le mode épuré (à sa sortie, la
    /// fenêtre revient alors à l'état d'avant ; F11 entre-temps l'efface).
    pub clean_set_fullscreen: bool,
    /// Automate d'inactivité et SON minuteur monocoup (un seul).
    pub idle: IdleLock,
    pub idle_timer: slint::Timer,
    /// Actions et raccourcis (V2-F3).
    pub act: actions::ActionsState,
    /// V3 G : regroupement des fichiers déposés depuis l'Explorateur.
    pub drop: sshclient_core::dropfiles::DropCollector,
    /// Tunnels (V2-F4).
    pub tun: tunnels::TunnelsState,
    /// Clés et hôtes connus (V2-F5).
    pub keys: keys::KeysState,
    /// Import de sauvegarde en cours (V2-F6).
    pub backup: backup::BackupState,
    pub dialogs: VecDeque<dialogs::Pending>,
    pub dialog_current: Option<dialogs::Pending>,
    pub form: Option<sessions::FormCtx>,
    pub conns: Vec<conns::ConnEntry>,
    /// 7.1.4 : connexions dont le serveur a refusé une session faute de place
    /// (`MaxSessions`) : plus proposées pour une nouvelle vue tant qu'aucun de
    /// leurs onglets ne s'est fermé. Bornée par les connexions existantes.
    pub full_conns: std::collections::HashSet<u64>,
    pub tabs: Vec<tabs::Tab>,
    pub groups: [tabs::Group; 2],
    pub active_group: usize,
    /// 7.1.4 : places de chaque barre d'onglets pour des onglets de largeur
    /// ordinaire (rapportées par l'interface ; `None` : pas encore connues,
    /// aucun onglet rangé).
    pub tab_capacity: [Option<usize>; 2],
    pub next_id: u64,
    pub status: String,
    pub status_error: bool,
    pub theme_watch: Option<Box<dyn Send>>,
    /// Avertissements du démarrage (fichiers corrompus…), affichés après déverrouillage.
    pub startup_warnings: Vec<String>,
    /// Cible du dialogue Propriétés (onglet, chemin distant).
    pub perms_target: Option<(u64, Option<String>)>,
    /// Enregistrement différé de `settings.json`.
    pub save: prefs::SaveState,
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

/// HWND Win32 de la fenêtre Slint (`None` avant sa création ou hors Win32) :
/// seule voie d'accès au HWND (Hello, CredUI, icône de fenêtre V5.1).
pub fn window_hwnd(window: &slint::Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
        _ => None,
    }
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
        if let Some(h) = window_hwnd(self.ui.window()) {
            self.ctx.hwnd.store(h, Ordering::Relaxed);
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
        st.act.details = None;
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
                    let m = crate::i18n::app::internal_error(&e.to_string());
                    post(move |app| app.status(m, true));
                }
            }
        });
    }

    /// Thème de Windows (démarrage, changement en direct) ; 7.1.1 : le thème
    /// effectif dépend aussi du réglage `ui_theme` (`ui_theme_apply`).
    pub fn apply_theme(self: &Rc<Self>, windows_dark: bool) {
        self.st.borrow_mut().windows_dark = windows_dark;
        self.ui_theme_apply(true);
    }

    /// Démarre l'application : écran de verrouillage, thème, police.
    pub fn start(self: &Rc<Self>, theme: Box<dyn sshclient_core::ports::ThemeSource>) {
        self.install_session_model();
        self.apply_theme(theme.is_dark());
        let watch = theme.watch(Box::new(|dark| post(move |app| app.apply_theme(dark))));
        match watch {
            Ok(w) => self.st.borrow_mut().theme_watch = Some(w),
            Err(e) => self.status(crate::i18n::app::theme_watch_unavailable(&e.to_string()), false),
        }
        // Police chargée hors du thread UI (V6 : police réglée, sinon intégrée).
        let family = self.st.borrow().settings.term_font.clone();
        self.font_load(family);
        // 7.1.0 : logo choisi, dessiné dès l'écran de verrouillage.
        self.logo_apply();
        self.lock_start();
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
