//! Câblage des rappels de l'UI sur le contrôleur.

use std::rc::Rc;

use super::tabs::NewTab;
use super::{with_app, App};
use crate::term::input::Shortcut;
use crate::ui::AppWindow;
use slint::ComponentHandle;

/// Exécute `f` avec l'application et renvoie sa valeur (ou `default`).
fn with_app_ret<R>(default: R, f: impl FnOnce(&Rc<App>) -> R) -> R {
    let mut out = default;
    with_app(|app| out = f(app));
    out
}

fn idx(i: i32) -> usize {
    usize::try_from(i).unwrap_or(0)
}

/// Branche tous les rappels de l'UI sur le contrôleur.
pub fn wire(ui: &AppWindow) {
    ui.on_lock_retry_hello(|| with_app(|a| a.lock_hello()));
    ui.on_lock_use_password(|| with_app(|a| a.lock_password()));
    ui.on_lock_open_locked(|| with_app(|a| a.lock_open_locked()));
    ui.on_journal_refresh(|| with_app(|a| a.journal_open()));
    ui.on_journal_close(|| with_app(|a| a.journal_close()));
    ui.on_lock_now(|| with_app(|a| a.lock_now()));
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
    ui.on_session_toggle_group(|i| with_app(|a| a.session_toggle_group(i)));
    ui.on_session_toggle_favorite(|i| with_app(|a| a.session_toggle_favorite(i)));
    ui.on_refresh_statuses(|| with_app(|a| a.refresh_statuses()));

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
            a.settings_changed();
        })
    });

    ui.on_term_key(|g, t, c, al, s| with_app_ret(false, |a| a.term_key(idx(g), t.as_str(), c, al, s)));
    ui.on_global_key(|t, c, al, s| with_app_ret(false, |a| a.global_key(t.as_str(), c, al, s)));
    ui.on_term_resized(|g, w, h| with_app(|a| a.term_resized(idx(g), w, h)));
    ui.on_term_mouse(|g, k, b, x, y, c, al, s| with_app(|a| a.term_mouse(idx(g), k, b, x, y, c, al, s)));
    ui.on_term_wheel(|g, d, x, y, c, al, s| with_app(|a| a.term_wheel(idx(g), d, x, y, c, al, s)));
    ui.on_reconnect(|g| with_app(|a| a.reconnect(idx(g))));

    ui.on_files_action(|g, act, side, arg| {
        with_app(|a| a.files_action(idx(g), act.as_str(), side, arg.as_str()))
    });
    ui.on_files_key(|g, t, c, al, s| with_app_ret(false, |a| a.files_key(idx(g), t.as_str(), c, al, s)));
    ui.on_files_row(|g, side, i, c, s, d| with_app(|a| a.files_row(idx(g), side, i, c, s, d)));
    ui.on_files_sort(|g, side, col| with_app(|a| a.files_sort(idx(g), side, col)));

    ui.on_dialog_button(|b| with_app(|a| a.dialog_button(b)));
    ui.on_form_browse(|| with_app(|a| a.form_browse()));
    ui.on_form_save(|| with_app(|a| a.form_save()));
    ui.on_form_cancel(|| with_app(|a| a.form_cancel()));
    ui.on_prefs_open(|| with_app(|a| a.prefs_open()));
    ui.on_prefs_apply(|| with_app(|a| a.prefs_apply()));
    ui.on_prefs_cancel(|| with_app(|a| a.prefs_cancel()));
    ui.on_sidebar_toggled(|| with_app(|a| a.settings_changed()));
    ui.on_menu(|cmd| with_app(|a| a.menu(cmd.as_str())));
    ui.on_perms_apply(|| with_app(|a| a.perms_apply()));
    ui.on_perms_cancel(|| with_app(|a| a.perms_cancel()));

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
