//! Câblage des rappels de l'UI sur le contrôleur.

use std::rc::Rc;

use super::tabs::NewTab;
use super::{with_app, App};
use crate::ui::AppWindow;
use slint::ComponentHandle;
use sshclient_core::usercmd::UserCommand;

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
    ui.on_lock_unlock_blank(|| with_app(|a| a.lock_blank()));
    ui.on_lock_open_locked(|| with_app(|a| a.lock_open_locked()));
    ui.on_journal_refresh(|| with_app(|a| a.journal_open()));
    ui.on_journal_close(|| with_app(|a| a.journal_close()));
    ui.on_action_run(|i| with_app(|a| a.action_run(i)));
    ui.on_action_add(|| with_app(|a| a.actions_open(None)));
    ui.on_action_edit(|i| with_app(|a| a.actions_open(u64::try_from(i).ok())));
    ui.on_action_duplicate(|i| with_app(|a| a.action_duplicate(i)));
    ui.on_action_remove(|i| with_app(|a| a.action_remove(i)));
    ui.on_actions_select(|i| with_app(|a| a.actions_select(i)));
    ui.on_actions_new(|| with_app(|a| a.actions_new()));
    ui.on_actions_save(|| with_app(|a| a.actions_save()));
    ui.on_actions_test(|| with_app(|a| a.actions_test()));
    ui.on_actions_delete(|| with_app(|a| a.actions_delete()));
    ui.on_actions_close(|| with_app(|a| a.actions_close()));
    ui.on_af_start_capture(|| with_app(|a| a.action_form_start_capture()));
    ui.on_af_key(|t, c, al, s, m| with_app(|a| a.action_form_key(t.as_str(), c, al, s, m)));
    ui.on_af_clear_shortcut(|| with_app(|a| a.action_form_clear_shortcut()));
    ui.on_af_cancel_capture(|| with_app(|a| a.action_form_cancel_capture()));
    ui.on_status_clicked(|| with_app(|a| a.status_clicked()));
    ui.on_shortcuts_select(|i| with_app(|a| a.shortcuts_select(i)));
    ui.on_shortcuts_start(|| with_app(|a| a.shortcuts_start()));
    ui.on_shortcuts_key(|t, c, al, s, m| with_app(|a| a.shortcuts_key(t.as_str(), c, al, s, m)));
    ui.on_shortcuts_clear(|| with_app(|a| a.shortcuts_clear()));
    ui.on_shortcuts_default(|| with_app(|a| a.shortcuts_default()));
    ui.on_shortcuts_reset(|| with_app(|a| a.shortcuts_reset_all()));
    ui.on_shortcuts_page_open(|| with_app(|a| a.shortcuts_page_open()));
    ui.on_shortcuts_cancel_capture(|| with_app(|a| a.shortcuts_cancel_capture()));
    ui.on_shortcuts_close(|| with_app(|a| a.shortcuts_close()));
    ui.on_tunnels_select(|i| with_app(|a| a.tunnels_select(i)));
    ui.on_tunnels_new(|| with_app(|a| a.tunnels_new()));
    ui.on_tunnels_save(|| with_app(|a| a.tunnels_save()));
    ui.on_tunnels_delete(|| with_app(|a| a.tunnels_delete()));
    ui.on_tunnels_start(|| with_app(|a| a.tunnels_start()));
    ui.on_tunnels_stop(|| with_app(|a| a.tunnels_stop()));
    ui.on_tunnels_refresh(|| with_app(|a| a.refresh_tunnels_window()));
    ui.on_tunnels_reveal_toggle(|| with_app(|a| a.tunnels_reveal_toggle()));
    ui.on_tunnels_close(|| with_app(|a| a.tunnels_close()));
    ui.on_keygen_generate(|| with_app(|a| a.keygen_generate()));
    ui.on_keygen_cancel(|| with_app(|a| a.keygen_cancel()));
    ui.on_kh_filter_edited(|_| with_app(|a| a.kh_apply_filter()));
    ui.on_kh_select(|i| with_app(|a| a.kh_select(i)));
    ui.on_kh_delete(|| with_app(|a| a.kh_delete()));
    ui.on_kh_refresh(|| with_app(|a| a.kh_refresh()));
    ui.on_kh_source_changed(|_| with_app(|a| a.kh_refresh()));
    ui.on_kh_close(|| with_app(|a| a.kh_close()));
    ui.on_session_install_key(|i| with_app(|a| a.session_install_key(i)));
    ui.on_backup_go(|| with_app(|a| a.backup_go()));
    ui.on_backup_cancel(|| with_app(|a| a.backup_cancel()));
    ui.on_import_toggle(|i| with_app(|a| a.import_toggle(i)));
    ui.on_import_apply(|| with_app(|a| a.import_apply()));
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
    ui.on_session_preview(|i| with_app_ret(false, |a| a.session_preview(i)));
    ui.on_session_wt(|i| with_app(|a| a.session_wt(i)));
    ui.on_session_reset_layout(|i| {
        with_app(|a| {
            if let Some(s) = a.session_at(i) {
                a.layout_reset(&s.alias);
            }
        })
    });
    ui.on_reload_config(|| with_app(|a| a.load_sessions()));
    ui.on_session_toggle_group(|i| with_app(|a| a.session_toggle_group(i)));
    ui.on_session_toggle_favorite(|i| with_app(|a| a.session_toggle_favorite(i)));
    ui.on_refresh_statuses(|| with_app(|a| a.refresh_statuses()));

    ui.on_tab_select(|g, i| with_app(|a| a.tab_select(idx(g), idx(i))));
    ui.on_tab_close(|g, i| with_app(|a| a.tab_close(idx(g), idx(i))));
    ui.on_tab_move(|g, i| with_app(|a| a.tab_move(idx(g), idx(i))));
    // V4 F : indices négatifs refusés (jamais ramenés à 0). 7.1.4 : la barre
    // donne une PLACE de dépôt, traduite en rang (onglets rangés ou regroupés).
    ui.on_tab_reorder(|g, f, t| {
        if let (Ok(g), Ok(f), Ok(t)) = (usize::try_from(g), usize::try_from(f), usize::try_from(t)) {
            with_app(|a| a.tab_reorder_slot(g, f, t));
        }
    });
    // 7.1.4 : places d'une barre (largeur changée, création) : traitées au tour
    // suivant de la boucle (jamais pendant une évaluation de l'interface).
    ui.on_tab_capacity(|g, c| {
        if let Ok(g) = usize::try_from(g) {
            super::post(move |a| a.tab_capacity(g, c));
        }
    });
    ui.on_tab_new_terminal(|g, i| with_app(|a| a.tab_new_view(idx(g), idx(i), NewTab::Terminal, false)));
    ui.on_tab_files(|g, i| with_app(|a| a.tab_new_view(idx(g), idx(i), NewTab::Files, false)));
    ui.on_tab_new_connection(|g, i| with_app(|a| a.tab_new_view(idx(g), idx(i), NewTab::Terminal, true)));
    ui.on_group_activated(|g| with_app(|a| a.group_activated(idx(g))));
    ui.on_side_by_side(|| with_app(|a| a.run_command(UserCommand::SideBySide)));
    ui.on_layout_changed(|l| {
        with_app(|a| {
            a.layout_changed(l);
            a.layout_remember();
        })
    });
    ui.on_ratio_committed(|r| {
        with_app(|a| {
            a.st.borrow_mut().settings.ratio = r;
            a.layout_remember();
            a.settings_changed();
        })
    });
    // V4 E : panneau latéral.
    ui.on_panel_toggle(|code| {
        with_app(|a| {
            if let Some(p) = super::panel::Panel::from_code(code) {
                a.panel_toggle(p);
            }
        })
    });
    ui.on_panel_close(|| with_app(|a| a.panel_close()));
    // V4 I : barre d'état à segments.
    ui.on_status_segment(|id, x, y| with_app(|a| a.status_segment(&id, x, y)));
    // V4 I : menus contextuels.
    ui.on_ctx_menu_activated(|id| with_app(|a| a.menu_activated(&id)));
    ui.on_ctx_menu_step(|c, d| {
        let mut r = -1;
        with_app(|a| r = a.menu_step(c, d));
        r
    });
    ui.on_session_menu(|i, x, y| with_app(|a| a.session_menu(i, x, y)));
    ui.on_tab_add_menu(|g, x, y| {
        if let Ok(g) = usize::try_from(g) {
            with_app(|a| a.tab_add_menu(g, x, y));
        }
    });
    ui.on_tab_list_menu(|g, x, y| {
        if let Ok(g) = usize::try_from(g) {
            with_app(|a| a.tab_list_menu(g, x, y));
        }
    });
    ui.on_tab_menu(|g, i, x, y| {
        if let (Ok(g), Ok(i)) = (usize::try_from(g), usize::try_from(i)) {
            with_app(|a| a.tab_menu(g, i, x, y));
        }
    });
    ui.on_action_menu(|id, x, y| with_app(|a| a.action_menu(id, x, y)));
    ui.on_files_menu(|g, side, row, sel, x, y| {
        if let Ok(g) = usize::try_from(g) {
            with_app(|a| a.files_menu(g, side, row, sel, x, y));
        }
    });
    ui.on_files_view_menu(|g, x, y| {
        if let Ok(g) = usize::try_from(g) {
            with_app(|a| a.files_view_menu(g, x, y));
        }
    });
    ui.on_term_menu(|g, shift, x, y| {
        let mut r = false;
        if let Ok(g) = usize::try_from(g) {
            with_app(|a| r = a.term_menu(g, shift, x, y));
        }
        r
    });
    // V4 G : palette de commandes.
    ui.on_palette_edited(|q| with_app(|a| a.palette_query(&q)));
    ui.on_palette_run(|i| with_app(|a| a.palette_run(i)));
    ui.on_palette_close(|| with_app(|a| a.palette_close()));
    ui.on_panel_ratio_committed(|r| with_app(|a| a.panel_ratio_committed(r)));

    ui.on_term_key(|g, t, c, al, s| with_app_ret(false, |a| a.term_key(idx(g), t.as_str(), c, al, s)));
    ui.on_global_key(|t, c, al, s, m| with_app_ret(false, |a| a.global_key(t.as_str(), c, al, s, m)));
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
    ui.on_prefs_appearance(|| with_app(|a| a.appearance_preview()));
    ui.on_prefs_appearance_reset(|| with_app(|a| a.appearance_reset()));
    ui.on_prefs_ui_reset(|| with_app(|a| a.appearance_reset_ui()));
    ui.on_prefs_theme_edit_changed(|| with_app(|a| a.theme_edit_changed()));
    ui.on_prefs_theme_color_edited(|i, t| with_app(|a| a.theme_color_edited(i, &t)));
    ui.on_prefs_theme_colors_reset(|| with_app(|a| a.theme_colors_reset()));
    ui.on_prefs_about(|| with_app(|a| a.prefs_about()));
    ui.on_prefs_font_scan(|| with_app(|a| a.font_scan()));
    ui.on_prefs_tab_changed(|i| with_app(|a| a.prefs_tab_changed(i)));
    ui.on_prefs_sec_open(|| with_app(|a| a.security_open()));
    ui.on_prefs_sec_recompute(|| with_app(|a| a.security_open()));
    ui.on_prefs_keyboard_open(|| with_app(|a| a.keyboard_open()));
    ui.on_prefs_conn_open(|| with_app(|a| a.ssh_conn_open()));
    ui.on_sidebar_toggled(|| {
        with_app(|a| {
            a.settings_changed();
            // Masqué avec le clavier dans la recherche ou la liste : il revient à la vue.
            if !a.ui.get_sidebar_visible() {
                a.focus_active_view();
            }
        });
    });
    ui.on_menu(|cmd| with_app(|a| a.menu(cmd.as_str())));
    ui.on_main_menu(|i, x, y| with_app(|a| a.main_menu(i, x, y)));
    ui.on_main_menu_switch(|i, x, y| with_app(|a| a.main_menu_switch(i, x, y)));
    ui.on_perms_octal(|t| App::perms_octal(&t));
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
