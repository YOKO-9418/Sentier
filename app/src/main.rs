//! SshClient : client SSH + SFTP pour Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use slint::ComponentHandle;
use sshclient_app::args;
use sshclient_app::controller::{with_app, App, Ctx, State};
use sshclient_app::settings::Settings;
use sshclient_app::term::input::Shortcut;
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::ui::AppWindow;
use sshclient_core::ports::{FileReplacer, ThemeSource};
use sshclient_core::vault::Vault;
use sshclient_platform::dpapi::DpapiStore;
use sshclient_platform::replace::WinReplacer;
use sshclient_platform::theme::SystemTheme;

fn fatal(msg: &str) -> ! {
    eprintln!("{msg}");
    std::process::exit(2);
}

/// Exécute `f` avec l'application et renvoie sa valeur (ou `default`).
fn with_app_ret<R>(default: R, f: impl FnOnce(&Rc<App>) -> R) -> R {
    let mut out = Some(default);
    with_app(|app| out = Some(f(app)));
    match out {
        Some(v) => v,
        None => fatal("état interne incohérent"),
    }
}

fn idx(i: i32) -> usize {
    usize::try_from(i).unwrap_or(0)
}

fn main() {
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
        Err(e) => fatal(&format!("démarrage du moteur réseau impossible : {e}")),
    };

    // Fichiers de l'application (lecture tolérante, aucune donnée affichée avant déverrouillage).
    let replacer: Arc<dyn FileReplacer> = Arc::new(WinReplacer);
    let mut warnings = Vec::new();
    let (settings, w) = Settings::load(&a.data_dir.join("settings.json"));
    warnings.extend(w);
    let (vault, w) =
        Vault::load(a.data_dir.join("secrets.json"), home_of(&a.ssh_dir), Arc::new(DpapiStore), Arc::clone(&replacer));
    warnings.extend(w);
    let local_user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());

    let ui = match AppWindow::new() {
        Ok(ui) => ui,
        Err(e) => fatal(&format!("création de la fenêtre impossible : {e}")),
    };
    ui.set_layout(i32::from(settings.layout));
    ui.set_ratio(settings.ratio);
    ui.set_sidebar_visible(settings.sidebar_visible);
    ui.window().set_size(slint::LogicalSize::new(
        f32::from(u16::try_from(settings.window_width).unwrap_or(1200)),
        f32::from(u16::try_from(settings.window_height).unwrap_or(760)),
    ));
    if let (Some(x), Some(y)) = (settings.window_x, settings.window_y) {
        ui.window().set_position(slint::PhysicalPosition::new(x, y));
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
    ));
    let state = State { settings, startup_warnings: warnings, ..State::default() };
    let app = Rc::new(App { ui: ui.clone_strong(), ctx, st: RefCell::new(state) });
    App::install(Rc::clone(&app));
    wire(&ui);
    app.start(Box::new(SystemTheme) as Box<dyn ThemeSource>);
    drop(app);

    if let Err(e) = ui.run() {
        eprintln!("boucle d'interface : {e}");
    }
    if let Some(app) = App::uninstall() {
        app.save_settings_now();
        // Ferme les onglets (canaux, transferts) puis les connexions.
        let tabs = std::mem::take(&mut app.st.borrow_mut().tabs);
        drop(tabs);
        let conns = std::mem::take(&mut app.st.borrow_mut().conns);
        for c in &conns {
            if let Some(conn) = c.conn.clone() {
                let _ = rt.block_on(async { tokio::time::timeout(Duration::from_secs(2), conn.disconnect()).await });
            }
        }
        drop(conns);
    }
    rt.shutdown_timeout(Duration::from_secs(3));
}

fn home_of(ssh_dir: &std::path::Path) -> std::path::PathBuf {
    ssh_dir.parent().map(std::path::Path::to_path_buf).unwrap_or_else(|| ssh_dir.to_path_buf())
}

/// Branche tous les rappels de l'UI sur le contrôleur.
fn wire(ui: &AppWindow) {
    ui.on_lock_retry_hello(|| with_app(|a| a.lock_hello()));
    ui.on_lock_use_password(|| with_app(|a| a.lock_password()));
    ui.on_lock_open_locked(|| with_app(|a| a.lock_open_locked()));
    ui.on_lock_quit(|| {
        let _ = slint::quit_event_loop();
    });

    ui.on_search_edited(|_| with_app(|a| a.refresh_session_list()));
    ui.on_session_terminal(|i| {
        with_app(|a| {
            if let Some(s) = a.session_at(i) {
                let g = a.st.borrow().active_group;
                a.open_session(&s.alias, NewTab::Terminal, false, g);
            }
        })
    });
    ui.on_session_files(|i| {
        with_app(|a| {
            if let Some(s) = a.session_at(i) {
                let g = a.st.borrow().active_group;
                a.open_session(&s.alias, NewTab::Files, false, g);
            }
        })
    });
    ui.on_session_new_connection(|i| {
        with_app(|a| {
            if let Some(s) = a.session_at(i) {
                let g = a.st.borrow().active_group;
                a.open_session(&s.alias, NewTab::Terminal, true, g);
            }
        })
    });
    ui.on_session_new(|| with_app(|a| a.session_new()));
    ui.on_session_edit(|i| with_app(|a| a.session_edit(i)));
    ui.on_session_delete(|i| with_app(|a| a.session_delete(i)));
    ui.on_session_details(|i| with_app(|a| a.session_details(i)));
    ui.on_session_wt(|i| with_app(|a| a.session_wt(i)));
    ui.on_reload_config(|| with_app(|a| a.load_sessions()));

    ui.on_tab_select(|g, i| with_app(|a| a.tab_select(idx(g), idx(i))));
    ui.on_tab_close(|g, i| with_app(|a| a.tab_close(idx(g), idx(i))));
    ui.on_tab_move(|g, i| with_app(|a| a.tab_move(idx(g), idx(i))));
    ui.on_tab_new_terminal(|g, i| with_app(|a| a.tab_new_view(idx(g), idx(i), NewTab::Terminal, false)));
    ui.on_tab_files(|g, i| with_app(|a| a.tab_new_view(idx(g), idx(i), NewTab::Files, false)));
    ui.on_tab_new_connection(|g, i| with_app(|a| a.tab_new_view(idx(g), idx(i), NewTab::Terminal, true)));
    ui.on_group_activated(|g| with_app(|a| a.group_activated(idx(g))));
    ui.on_side_by_side(|| with_app(|a| a.shortcut(Shortcut::SideBySide)));
    ui.on_layout_changed(|l| with_app(|a| a.layout_changed(l)));
    ui.on_ratio_committed(|r| {
        with_app(|a| {
            a.st.borrow_mut().settings.ratio = r;
        })
    });

    ui.on_term_key(|g, t, c, al, s| with_app_ret(false, |a| a.term_key(idx(g), t.as_str(), c, al, s)));
    ui.on_global_key(|t, c, al, s| with_app_ret(false, |a| a.global_key(t.as_str(), c, al, s)));
    ui.on_term_resized(|g, w, h| with_app(|a| a.term_resized(idx(g), w, h)));
    ui.on_term_mouse(|g, k, b, x, y, c, al, s| with_app(|a| a.term_mouse(idx(g), k, b, x, y, c, al, s)));
    ui.on_term_wheel(|g, d, x, y, c, al, s| with_app(|a| a.term_wheel(idx(g), d, x, y, c, al, s)));
    ui.on_reconnect(|g| with_app(|a| a.reconnect(idx(g))));

    ui.on_files_action(|g, act, side, arg| with_app(|a| a.files_action(idx(g), act.as_str(), side, arg.as_str())));
    ui.on_files_key(|g, t, c, al, s| with_app_ret(false, |a| a.files_key(idx(g), t.as_str(), c, al, s)));
    ui.on_files_row(|g, side, i, c, s, d| with_app(|a| a.files_row(idx(g), side, i, c, s, d)));
    ui.on_files_sort(|g, side, col| with_app(|a| a.files_sort(idx(g), side, col)));

    ui.on_dialog_button(|b| with_app(|a| a.dialog_button(b)));
    ui.on_form_browse(|| with_app(|a| a.form_browse()));
    ui.on_form_save(|| with_app(|a| a.form_save()));
    ui.on_form_cancel(|| with_app(|a| a.form_cancel()));

    ui.window().on_close_requested(|| {
        let mut close = true;
        with_app(|a| close = a.confirm_close());
        if close {
            slint::CloseRequestResponse::HideWindow
        } else {
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
}
