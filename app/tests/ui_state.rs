//! V4 — tests d'état de l'interface RÉELLE (UI Slint + contrôleur) en headless,
//! sans serveur : évènements clavier envoyés à la fenêtre, état du contrôleur
//! vérifié. Chaque test installe sa propre plateforme (contexte Slint par thread).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{EventLoopProxy, Key, Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, PhysicalSize, SharedString};

use sshclient_app::controller::dialogs::DialogSpec;
use sshclient_app::controller::{App, Ctx, State};
use sshclient_app::settings::Settings;
use sshclient_app::ui::AppWindow;
use sshclient_core::ports::fake::{FakeSecretStore, ScriptedAuthenticator};
use sshclient_core::ports::{RenameReplacer, ThemeSource, VerifyOutcome};
use sshclient_core::testutil::TempDir;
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

struct FixedTheme;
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
        let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Verified; 4], vec![]);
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
        let state = State { settings: Settings::default(), ..State::default() };
        let app = Rc::new(App { ui: ui.clone_strong(), ctx, st: RefCell::new(state) });
        App::install(Rc::clone(&app));
        sshclient_app::controller::wire::wire(&ui);
        ui.show().unwrap();
        let h = Harness { app, ui, window, queue, _rt: rt, _dir: d };
        h.app.start(Box::new(FixedTheme));
        assert!(h.wait_for(5000, || h.ui.get_unlocked()), "déverrouillage attendu");
        h.pump(100);
        h
    }

    /// Fait tourner la boucle (tâches postées, minuteurs, rendu) pendant `ms`.
    pub fn pump(&self, ms: u64) {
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
            self.window.draw_if_needed(|r| {
                let size = self.window.size();
                let mut buf = vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
                r.render(&mut buf, size.width as usize);
            });
            if Instant::now() >= end {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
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

fn two(first: &str, danger: bool) -> DialogSpec {
    DialogSpec {
        title: "Test".into(),
        text: "Texte".into(),
        danger,
        buttons: vec![first.into(), "Annuler".into()],
        ..DialogSpec::default()
    }
}

/// Un seul banc par processus (la plateforme Slint est globale) : sections en séquence.
#[test]
fn v4_ui_state() {
    let h = Harness::new("ui-state");
    dialog_enter_escape_safe_defaults(&h);
    keys_blocked_under_modal_and_escape_closes_frames(&h);
}

/// V4 D : Entrée = bouton SÛR (le dernier par défaut), Échap = dernier, saisie :
/// Entrée valide, Échap annule et vide le champ ; défaut explicite respecté.
fn dialog_enter_escape_safe_defaults(h: &Harness) {
    let enter = SharedString::from(Key::Return);
    let esc = SharedString::from(Key::Escape);

    // Choix destructif : Entrée → Annuler (dernier), jamais « Supprimer ».
    let got = h.open_dialog(two("Supprimer", true));
    assert_eq!(h.ui.get_dialog_default(), "1");
    h.key(enter.clone());
    assert_eq!(got.get(), Some(1), "Entrée doit choisir Annuler");
    assert!(!h.ui.get_dialog_visible());

    // Clé d'hôte inconnue (risque accepté) : même règle, sans `danger`.
    let got = h.open_dialog(two("Accepter et enregistrer", false));
    h.key(enter.clone());
    assert_eq!(got.get(), Some(1));

    // Échap = dernier bouton.
    let got = h.open_dialog(two("Coller", true));
    h.key(esc.clone());
    assert_eq!(got.get(), Some(1));

    // Conflit de transfert à 4 boutons : Entrée → « Ignorer » (dernier).
    let got = h.open_dialog(DialogSpec {
        title: "« a » existe déjà".into(),
        buttons: vec!["Écraser".into(), "Renommer".into(), "Reprendre".into(), "Ignorer".into()],
        ..DialogSpec::default()
    });
    h.key(enter.clone());
    assert_eq!(got.get(), Some(3));

    // Défaut explicite sans risque (copier) : Entrée → bouton 0.
    let got = h.open_dialog(DialogSpec { default: Some(0), ..two("Copier", false) });
    h.key(enter.clone());
    assert_eq!(got.get(), Some(0));

    // Défaut hors bornes : ramené au dernier.
    let got = h.open_dialog(DialogSpec { default: Some(99), ..two("Supprimer", true) });
    h.key(enter.clone());
    assert_eq!(got.get(), Some(1));

    // Saisie masquée (passphrase) : Entrée dans le champ valide la saisie.
    let mk = || DialogSpec {
        input: Some(("Passphrase".into(), true, String::new())),
        buttons: vec!["OK".into(), "Annuler".into()],
        ..DialogSpec::default()
    };
    let got = h.open_dialog(mk());
    h.key("s");
    h.key("3");
    h.key(enter.clone());
    assert_eq!(got.get(), Some(0));
    assert_eq!(h.ui.get_dialog_input(), "", "saisie retirée de l'UI");
    // Échap : annule et vide le champ.
    let got = h.open_dialog(mk());
    h.key("x");
    assert_eq!(h.ui.get_dialog_input(), "x");
    h.key(esc.clone());
    assert_eq!(got.get(), Some(1));
    assert_eq!(h.ui.get_dialog_input(), "");

    // Message à un bouton : Entrée = OK.
    let got = h.open_dialog(DialogSpec { buttons: vec!["OK".into()], ..DialogSpec::default() });
    h.key(enter);
    assert_eq!(got.get(), Some(0));
}

/// V4 D : sous une fenêtre modale, aucune touche n'atteint le terminal ni les
/// raccourcis ; les fenêtres du cadre commun se ferment par Échap.
fn keys_blocked_under_modal_and_escape_closes_frames(h: &Harness) {
    let esc = SharedString::from(Key::Escape);
    let enter = SharedString::from(Key::Return);

    // Dialogue ouvert : terminal, vue Fichiers et raccourcis globaux consomment
    // la touche sans effet (aucun onglet créé par Ctrl+Maj+T).
    let got = h.open_dialog(two("Supprimer", true));
    assert!(h.app.term_key(0, "a", false, false, false));
    assert!(h.app.files_key(0, "\u{F708}", false, false, false));
    assert!(h.app.global_key("\u{14}", true, false, true, false));
    assert!(h.app.st.borrow().tabs.is_empty());
    h.key(esc.clone());
    assert_eq!(got.get(), Some(1));

    // Réglages : Échap ferme sans appliquer.
    h.app.prefs_open();
    h.pump(60);
    assert!(h.ui.get_prefs_visible());
    h.key(esc.clone());
    assert!(!h.ui.get_prefs_visible());

    // Journal : Échap ferme.
    h.app.journal_open();
    assert!(h.wait_for(2000, || h.ui.get_journal_visible()));
    h.pump(60);
    h.key(esc.clone());
    assert!(!h.ui.get_journal_visible());

    // Aperçu d'import (remplacement) : Entrée = Annuler (jamais « Importer »).
    h.ui.set_import_visible(true);
    h.pump(60);
    h.key(enter);
    assert!(!h.ui.get_import_visible(), "Entrée doit annuler l'aperçu d'import");

    // Formulaire de session : Échap annule.
    h.app.session_new();
    h.pump(60);
    assert!(h.ui.get_form_visible());
    h.key(esc);
    assert!(!h.ui.get_form_visible());
}

/// Défaut sûr : règle pure.
#[test]
fn safe_default_rule() {
    use sshclient_app::controller::dialogs::safe_default;
    assert_eq!(safe_default(&DialogSpec::default()), 0);
    assert_eq!(safe_default(&two("Supprimer", true)), 1);
    assert_eq!(safe_default(&DialogSpec { default: Some(0), ..two("Copier", false) }), 0);
    assert_eq!(safe_default(&DialogSpec { default: Some(7), ..two("Supprimer", true) }), 1);
}
