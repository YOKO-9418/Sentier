//! SshClient : client SSH + SFTP pour Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use slint::ComponentHandle;
use sshclient_app::args;
use sshclient_app::controller::wire::wire;
use sshclient_app::controller::{App, Ctx, State};
use sshclient_app::settings::Settings;
use sshclient_app::ui::AppWindow;
use sshclient_core::ports::{FileReplacer, ThemeSource};
use sshclient_core::vault::Vault;
use sshclient_platform::dpapi::DpapiStore;
use sshclient_platform::replace::WinReplacer;
use sshclient_platform::theme::SystemTheme;

fn fatal(msg: &str) -> ! {
    sshclient_platform::msgbox::show_error("Sentier", msg);
    std::process::exit(2);
}

fn main() {
    // V3 B3 : avant toute fenêtre, Hello, CredUI : DLL chargées par nom
    // cherchées dans System32 seulement (jamais le répertoire courant ni le PATH).
    // Échec fermé : on ne démarre pas sans cette protection.
    if let Err(e) = sshclient_platform::dll::restrict_dll_search() {
        fatal(&e);
    }
    // V5.2 : avant la lecture des réglages (erreurs d'arguments), langue
    // « Automatique » (langue d'interface de Windows).
    let auto = sshclient_app::i18n::resolve(&sshclient_core::display::Prefs::default());
    sshclient_core::display::set_current(auto);
    let (ds, dd) = args::defaults();
    let default_ssh = ds.clone();
    let a = match args::parse(std::env::args_os().skip(1), ds, dd) {
        Ok(a) => a,
        Err(e) => fatal(&e),
    };
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(8)
        .thread_name("sshclient-io")
        .enable_io()
        .enable_time()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => fatal(&sshclient_app::i18n::app::runtime_failed(&e.to_string())),
    };

    // Fichiers de l'application (lecture tolérante, aucune donnée affichée avant déverrouillage).
    let replacer: Arc<dyn FileReplacer> = Arc::new(WinReplacer);
    let mut warnings = Vec::new();
    let (settings, w) = Settings::load(&a.data_dir.join(sshclient_app::datafiles::SETTINGS));
    // V5.2 : langue et formats du réglage dès sa lecture (avant le déverrouillage).
    let display = sshclient_app::i18n::resolve(&settings.display_prefs());
    sshclient_core::display::set_current(display);
    warnings.extend(w);
    let (vault, w) = Vault::load(
        a.data_dir.join(sshclient_app::datafiles::SECRETS),
        home_of(&a.ssh_dir),
        Arc::new(DpapiStore),
        Arc::clone(&replacer),
    );
    warnings.extend(w);
    let (meta, w) = sshclient_core::meta::Meta::load(&a.data_dir.join(sshclient_app::datafiles::META));
    warnings.extend(w);
    let journal = sshclient_core::journal::Journal::start(
        a.data_dir.join(sshclient_app::datafiles::JOURNAL),
        rt.handle(),
    );
    let local_user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());

    let ui = match AppWindow::new() {
        Ok(ui) => ui,
        Err(e) => fatal(&sshclient_app::i18n::app::window_failed(&e.to_string())),
    };
    // V5.2 : Slint ne peut choisir sa langue qu'après la création du premier
    // composant ; toujours explicite (même langue que les textes Rust).
    sshclient_app::i18n::apply(display);
    ui.set_layout(i32::from(settings.layout));
    ui.set_ratio(settings.ratio);
    ui.set_panel_ratio(settings.panel_ratio);
    ui.set_sidebar_visible(settings.sidebar_visible);
    let size = (
        u16::try_from(settings.window_width).unwrap_or(1200),
        u16::try_from(settings.window_height).unwrap_or(760),
    );
    let pos = settings.window_x.zip(settings.window_y);
    ui.window().set_size(slint::LogicalSize::new(f32::from(size.0), f32::from(size.1)));
    if let Some((x, y)) = pos {
        ui.window().set_position(slint::PhysicalPosition::new(x, y));
        // V4 I/J : géométrie enregistrée hors de tout moniteur (écran débranché,
        // résolution changée) ou plus grande que les écrans : ramenée sur le
        // moniteur principal, centrée, au moins 800×500 logiques (échelle du
        // moniteur prise en compte) ; rectangle corrigé en pixels physiques.
        use sshclient_app::window_geometry::{fix, physical_rect};
        use sshclient_platform::monitors::{list, rect_is_visible};
        let mons = list();
        let logical = (i32::from(size.0), i32::from(size.1));
        let os_visible = rect_is_visible(physical_rect((x, y), logical, &mons));
        if let Some(r) = fix((x, y), logical, &mons, os_visible) {
            ui.window().set_size(slint::PhysicalSize::new(
                u32::try_from(r.w).unwrap_or(1200),
                u32::try_from(r.h).unwrap_or(760),
            ));
            ui.window().set_position(slint::PhysicalPosition::new(r.x, r.y));
        }
    }
    if settings.maximized {
        ui.window().set_maximized(true);
    }

    let ctx = Arc::new(Ctx::new(
        a.ssh_dir.clone(),
        a.data_dir.clone(),
        local_user,
        Arc::from(sshclient_platform::authenticator()),
        vault,
        replacer,
        rt.handle().clone(),
        a.ssh_dir == default_ssh,
        meta,
        journal,
    ));
    // Actions et raccourcis (V2-F3) : conflits revérifiés au chargement.
    let mut act = sshclient_app::controller::actions::ActionsState::default();
    // V3 B6 : comparé à l'empreinte de la dernière écriture de l'application ;
    // modifié ailleurs → confirmation forcée sur toutes les actions locales.
    let (actions, w, integrity) = sshclient_core::actions::Actions::load_verified(
        &a.data_dir.join(sshclient_app::datafiles::ACTIONS),
        &settings.actions_sha256,
    );
    warnings.extend(w);
    warnings.extend(integrity.message());
    let (bindings, w) =
        sshclient_core::shortcuts::Bindings::load(&a.data_dir.join(sshclient_app::datafiles::SHORTCUTS));
    warnings.extend(w);
    act.actions = actions;
    act.bindings = bindings;
    let (tunnels, w) =
        sshclient_core::tunnel::Tunnels::load(&a.data_dir.join(sshclient_app::datafiles::TUNNELS));
    warnings.extend(w);
    warnings.extend(act.recheck_all());
    let mut state = State { settings, startup_warnings: warnings, act, ..State::default() };
    state.tun.list = tunnels;
    let app = Rc::new(App { ui: ui.clone_strong(), ctx, st: RefCell::new(state) });
    App::install(Rc::clone(&app));
    app.apply_actions_integrity(&integrity);
    wire(&ui);
    // Inactivité (V2-F2) : toute entrée clavier/souris met à jour un horodatage.
    {
        use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
        // V5.1 : icône de fenêtre = ressource de l'exe (jamais la propriété Slint
        // `icon`), posée au premier évènement puis à chaque changement d'échelle ;
        // ensuite une seule comparaison booléenne par évènement. Échec ignoré.
        let mut icon_set = false;
        // 7.1.1 : réduite puis restaurée → rendu complet forcé (sinon fenêtre à
        // moitié dessinée : `sshclient_app::window_restore`).
        let mut restore = sshclient_app::window_restore::RestoreWatch::default();
        ui.window().on_winit_window_event(move |w, ev| {
            if let WindowEvent::Resized(s) = ev {
                if restore.on_resized(s.width, s.height) {
                    sshclient_app::controller::with_app(|a| a.force_full_repaint());
                }
            }
            if !icon_set || matches!(ev, WindowEvent::ScaleFactorChanged { .. }) {
                icon_set = true;
                if let Some(h) = sshclient_app::controller::window_hwnd(w) {
                    // 7.1.0 : groupe d'icônes du logo choisi dans les Réglages.
                    sshclient_app::controller::with_app(|a| a.window_icon_apply(h));
                }
                // V6 : transparence du terminal (DWM) dès que la fenêtre existe.
                sshclient_app::controller::with_app(|a| a.transparency_apply());
            }
            // V3 G : dépôt depuis l'Explorateur (OLE géré par le backend winit
            // de Slint, aucun `unsafe` ici) : un évènement par chemin.
            if let WindowEvent::DroppedFile(p) = ev {
                let p = p.clone();
                sshclient_app::controller::with_app(move |a| a.drop_file(p));
                return EventResult::Propagate;
            }
            if matches!(
                ev,
                WindowEvent::KeyboardInput { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::CursorMoved { .. }
            ) {
                sshclient_app::controller::with_app(|a| a.user_activity());
            }
            EventResult::Propagate
        });
    }
    app.start(Box::new(SystemTheme) as Box<dyn ThemeSource>);
    drop(app);

    if let Err(e) = ui.run() {
        sshclient_platform::msgbox::show_error(
            "Sentier",
            &sshclient_app::i18n::app::ui_loop_error(&e.to_string()),
        );
    }
    if let Some(app) = App::uninstall() {
        app.save_settings_now();
        // V5 : identifiants SOCKS (révélés ou non) effacés dès la fermeture de la fenêtre.
        app.clear_tunnel_credentials();
        // Ferme les onglets (canaux, transferts) puis les connexions.
        let tabs = std::mem::take(&mut app.st.borrow_mut().tabs);
        drop(tabs);
        let conns = std::mem::take(&mut app.st.borrow_mut().conns);
        for c in &conns {
            if let Some(conn) = c.conn.clone() {
                let _ = rt.block_on(async {
                    tokio::time::timeout(Duration::from_secs(2), conn.disconnect()).await
                });
            }
        }
        drop(conns);
    }
    rt.shutdown_timeout(Duration::from_secs(3));
}

fn home_of(ssh_dir: &std::path::Path) -> std::path::PathBuf {
    ssh_dir.parent().map(std::path::Path::to_path_buf).unwrap_or_else(|| ssh_dir.to_path_buf())
}
