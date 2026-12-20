//! Réglages : enregistrement au fil de l'eau (un minuteur monocoup après un
//! changement, aucune boucle) et fenêtre « Réglages » (police, scrollback,
//! parallélisme des transferts).

use std::rc::Rc;
use std::sync::atomic::Ordering;

use slint::ComponentHandle;
use sshclient_core::display::{DateFmt, DecimalSep, LangPref, Prefs as DisplayPrefs, SizeUnits, TimeFmt};
use sshclient_core::limits::SETTINGS_SAVE_DELAY;

use super::tabs::TabKind;
use super::{f32_to_u32, App};
use crate::settings::{Prefs, Settings};
use crate::term::emu::term_config;

/// État de l'enregistrement différé.
#[derive(Default)]
pub struct SaveState {
    /// Un minuteur monocoup est armé.
    pub armed: bool,
    /// Une écriture est en cours (tâche bloquante).
    pub in_flight: bool,
    /// Un changement n'est pas encore écrit.
    pub dirty: bool,
}

impl App {
    /// Instantané des réglages, géométrie de la fenêtre comprise.
    pub fn settings_snapshot(&self) -> Settings {
        let mut s = self.st.borrow().settings.clone();
        let w = self.ui.window();
        // V7 : en plein écran, la géométrie de l'écran n'est PAS celle de la
        // fenêtre à retrouver (démarrage toujours fenêtré) : la dernière
        // géométrie fenêtrée (copiée par `fullscreen_toggle`) est gardée.
        if w.is_fullscreen() {
            s.layout = u8::try_from(self.ui.get_layout()).unwrap_or(0);
            s.ratio = self.ui.get_ratio();
            s.panel_ratio = self.ui.get_panel_ratio();
            s.sidebar_visible = self.ui.get_sidebar_visible();
            return s.sanitized();
        }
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
        s.panel_ratio = self.ui.get_panel_ratio();
        s.sidebar_visible = self.ui.get_sidebar_visible();
        s.sanitized()
    }

    /// Signale un changement de réglage : écriture dans les 2 s (un seul
    /// minuteur monocoup ; les changements suivants sont regroupés).
    pub fn settings_changed(self: &Rc<Self>) {
        let arm = {
            let mut st = self.st.borrow_mut();
            st.save.dirty = true;
            let arm = !st.save.armed && !st.save.in_flight;
            if arm {
                st.save.armed = true;
            }
            arm
        };
        if arm {
            let weak = Rc::downgrade(self);
            slint::Timer::single_shot(SETTINGS_SAVE_DELAY, move || {
                if let Some(app) = weak.upgrade() {
                    app.settings_save_fire();
                }
            });
        }
    }

    fn settings_save_fire(self: &Rc<Self>) {
        {
            let mut st = self.st.borrow_mut();
            st.save.armed = false;
            if !st.save.dirty || st.save.in_flight {
                return;
            }
            st.save.dirty = false;
            st.save.in_flight = true;
        }
        let s = self.settings_snapshot();
        let ctx = self.ctx.clone();
        // V4 H : disposition par session écrite par le même minuteur.
        let meta_live = self.meta_to_save();
        self.blocking(
            move || {
                let mut meta_ok = true;
                if let Some(live) = meta_live {
                    let mut m = ctx.meta.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if let Err(e) =
                        m.save(&ctx.meta_path(), ctx.replacer.as_ref(), live.iter().map(String::as_str))
                    {
                        report_save_error(&ctx, &e);
                        meta_ok = false;
                    }
                }
                let r = s.save(&ctx.settings_path(), ctx.replacer.as_ref());
                if let Err(e) = &r {
                    report_save_error(&ctx, e);
                }
                (r.is_ok(), meta_ok)
            },
            |app, (_settings_ok, meta_ok)| {
                let again = {
                    let mut st = app.st.borrow_mut();
                    st.save.in_flight = false;
                    // V4 J (revue) : écriture échouée : retentée au prochain changement
                    // et à la fermeture (pas de boucle de nouveaux essais ; les réglages,
                    // eux, sont toujours réécrits à la fermeture).
                    if !meta_ok {
                        st.meta_dirty = true;
                    }
                    st.save.dirty
                };
                if again {
                    // Changement survenu pendant l'écriture : nouvel essai différé.
                    app.st.borrow_mut().save.dirty = false;
                    app.settings_changed();
                }
            },
        );
    }

    /// V4 H : `meta.json` à réécrire ? Alias vivants (purge) ; remet le drapeau à faux.
    fn meta_to_save(&self) -> Option<Vec<String>> {
        let mut st = self.st.borrow_mut();
        if !std::mem::take(&mut st.meta_dirty) {
            return None;
        }
        Some(st.sessions.iter().map(|s| s.alias.clone()).collect())
    }

    /// Enregistre les réglages tout de suite (fermeture, boucle UI terminée).
    pub fn save_settings_now(&self) {
        if let Some(live) = self.meta_to_save() {
            let mut m = self.ctx.meta.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Err(e) =
                m.save(&self.ctx.meta_path(), self.ctx.replacer.as_ref(), live.iter().map(String::as_str))
            {
                report_save_error(&self.ctx, &e);
            }
        }
        let s = self.settings_snapshot();
        if let Err(e) = s.save(&self.ctx.settings_path(), self.ctx.replacer.as_ref()) {
            report_save_error(&self.ctx, &e);
        }
    }

    /// V7 : plein écran (bascule ; F11 par défaut, réassignable ; menu
    /// Affichage ; palette). Jamais enregistré : chaque démarrage est fenêtré.
    /// Échap ne le quitte pas (Échap appartient au terminal et aux dialogues).
    /// Refusé verrouillé ou sous une fenêtre modale.
    /// Avant d'entrer, la géométrie fenêtrée est copiée dans les réglages (le
    /// prochain enregistrement la garde, `settings_snapshot`).
    pub fn fullscreen_toggle(self: &Rc<Self>) {
        if !self.can_run_background() || self.modal_open() {
            return;
        }
        // F11 reprend la main : la sortie du mode épuré ne touchera plus au
        // plein écran.
        self.st.borrow_mut().clean_set_fullscreen = false;
        self.fullscreen_set(!self.ui.window().is_fullscreen());
    }

    /// Entre (géométrie fenêtrée copiée d'abord) ou sort du plein écran.
    fn fullscreen_set(self: &Rc<Self>, enter: bool) {
        let w = self.ui.window();
        if enter == w.is_fullscreen() {
            return;
        }
        if enter {
            let snap = self.settings_snapshot();
            let mut st = self.st.borrow_mut();
            st.settings.maximized = snap.maximized;
            st.settings.window_width = snap.window_width;
            st.settings.window_height = snap.window_height;
            st.settings.window_x = snap.window_x;
            st.settings.window_y = snap.window_y;
        }
        w.set_fullscreen(enter);
    }

    /// V7 : mode épuré (bascule ; Ctrl+Maj+F11 par défaut, réassignable ; menu
    /// Affichage ; palette) : UN seul raccourci pour tout (demande de
    /// l'utilisateur) : à l'entrée, plein écran ET seules les sessions
    /// affichées ; à la sortie, retour à l'état d'avant (le plein écran n'est
    /// quitté que s'il a été mis par le mode épuré et que F11 n'a pas servi
    /// entre-temps). Jamais enregistré. Refusé verrouillé ou sous une fenêtre
    /// modale ; les menus contextuels ouverts sont fermés (leur ancre peut
    /// disparaître).
    pub fn clean_view_toggle(self: &Rc<Self>) {
        if !self.can_run_background() || self.modal_open() {
            return;
        }
        self.menu_close();
        let enter = !self.ui.get_clean_view();
        if enter {
            let set_fs = !self.ui.window().is_fullscreen();
            self.st.borrow_mut().clean_set_fullscreen = set_fs;
            self.fullscreen_set(true);
        } else {
            let leave_fs = std::mem::take(&mut self.st.borrow_mut().clean_set_fullscreen);
            if leave_fs {
                self.fullscreen_set(false);
            }
        }
        self.ui.set_clean_view(enter);
    }

    /// Commande du menu principal.
    pub fn menu(self: &Rc<Self>, cmd: &str) {
        if cmd == "quit" {
            if self.confirm_close() {
                let _ = slint::quit_event_loop();
            }
            return;
        }
        // Toutes les autres commandes exigent l'application déverrouillée.
        if !self.can_run_background() {
            return;
        }
        match cmd {
            "session-new" => self.session_new(),
            "prefs" => self.prefs_open(),
            "journal" => self.panel_toggle(super::panel::Panel::Journal),
            "actions" => self.panel_toggle(super::panel::Panel::Actions),
            "shortcuts" => self.shortcuts_open(),
            "tunnels" => self.panel_toggle(super::panel::Panel::Tunnels),
            "keygen" => self.keygen_open(),
            "known-hosts" => self.panel_toggle(super::panel::Panel::KnownHosts),
            "backup-export" => self.backup_export_open(),
            "backup-import" => self.backup_import_open(),
            "actions-cancel" => self.actions_cancel_all(),
            "export-csv" => self.export_list(true),
            "export-json" => self.export_list(false),
            "refresh-statuses" => self.refresh_statuses(),
            "palette" => self.palette_open(),
            "fullscreen" => self.fullscreen_toggle(),
            "clean-view" => self.clean_view_toggle(),
            "session-next" => self.session_step(true),
            "session-prev" => self.session_step(false),
            "console-files" => self.session_toggle_view(),
            "about" => self.about_open(),
            _ => {}
        }
    }

    /// 7.1.1 : lien « À propos » de la navigation des Réglages : dialogue ouvert
    /// PAR-DESSUS les Réglages (modifications en cours gardées). Refusé si les
    /// Réglages sont fermés ou l'application verrouillée.
    pub fn prefs_about(self: &Rc<Self>) {
        if !self.ui.get_prefs_visible() || !self.can_run_background() {
            return;
        }
        self.about_open();
    }

    /// Ouvre la fenêtre « Réglages ».
    pub fn prefs_open(self: &Rc<Self>) {
        if !self.can_run_background() {
            return;
        }
        // 7.1.1 : rouverts pendant leur fermeture animée : ancien bilan et listes
        // vidés avant le remplissage.
        self.tidy_before_open(super::closing::Tidy::Prefs);
        let s = self.st.borrow().settings.clone();
        self.ui.set_prefs_version(crate::i18n::prefs::version_label(env!("CARGO_PKG_VERSION")).into());
        self.ui.set_prefs_font(i32::from(s.font_px));
        self.ui.set_prefs_scrollback(i32::try_from(s.scrollback).unwrap_or(i32::MAX));
        self.ui.set_prefs_parallel(i32::from(s.parallel_transfers));
        self.ui.set_prefs_refresh(i32::try_from(s.status_refresh_min).unwrap_or(0));
        self.ui.set_prefs_autolock(i32::try_from(s.autolock_min).unwrap_or(10));
        self.ui.set_prefs_hello_each(s.hello_each_connection);
        self.ui.set_prefs_ctrl_v_remote(s.ctrl_v_remote);
        self.ui.set_prefs_hello_grace(
            i32::try_from(sshclient_core::limits::hello_grace_index(i64::from(s.hello_grace_min)))
                .unwrap_or(0),
        );
        let d = s.display_prefs();
        self.ui.set_prefs_lang(d.lang.index());
        self.ui.set_prefs_date(d.date.index());
        self.ui.set_prefs_time(d.time.index());
        self.ui.set_prefs_units(d.units.index());
        self.ui.set_prefs_sep(d.sep.index());
        self.appearance_open();
        self.ui.set_prefs_visible(true);
    }

    pub fn prefs_cancel(self: &Rc<Self>) {
        self.ui.set_prefs_visible(false);
        self.appearance_cancel();
        // 7.1.1 : listes et bilan vidés après la fermeture animée (`closing`).
        self.tidy_later(super::closing::Tidy::Prefs);
    }

    /// Applique les valeurs saisies (bornées ici, quelle que soit l'UI).
    pub fn prefs_apply(self: &Rc<Self>) {
        let p = Prefs::from_ui(
            self.ui.get_prefs_font(),
            self.ui.get_prefs_scrollback(),
            self.ui.get_prefs_parallel(),
            self.ui.get_prefs_refresh(),
            self.ui.get_prefs_autolock(),
        );
        let d = DisplayPrefs {
            lang: LangPref::from_index(self.ui.get_prefs_lang()),
            date: DateFmt::from_index(self.ui.get_prefs_date()),
            time: TimeFmt::from_index(self.ui.get_prefs_time()),
            units: SizeUnits::from_index(self.ui.get_prefs_units()),
            sep: DecimalSep::from_index(self.ui.get_prefs_sep()),
        };
        let hello_each = self.ui.get_prefs_hello_each();
        let ctrl_v_remote = self.ui.get_prefs_ctrl_v_remote();
        let hello_grace = sshclient_core::limits::hello_grace_min(i64::from(self.ui.get_prefs_hello_grace()));
        self.ui.set_prefs_visible(false);
        self.appearance_commit();
        self.tidy_later(super::closing::Tidy::Prefs);
        self.apply_prefs(p);
        {
            let mut st = self.st.borrow_mut();
            st.settings.hello_each_connection = hello_each;
            st.settings.hello_grace_min = hello_grace;
            st.settings.ctrl_v_remote = ctrl_v_remote;
        }
        self.apply_display_prefs(d);
        self.settings_changed();
        self.status(crate::i18n::prefs::applied(), false);
    }

    /// Applique police, scrollback et parallélisme aux vues ouvertes.
    pub fn apply_prefs(self: &Rc<Self>, p: Prefs) {
        {
            let mut st = self.st.borrow_mut();
            st.settings.font_px = p.font_px;
            st.settings.scrollback = p.scrollback;
            st.settings.parallel_transfers = p.parallel_transfers;
            st.settings.status_refresh_min = p.status_refresh_min;
            st.settings.autolock_min = p.autolock_min;
            st.settings = st.settings.clone().sanitized();
        }
        let ids: Vec<u64> = self.st.borrow().tabs.iter().map(|t| t.id).collect();
        for id in &ids {
            // Scrollback : appliqué à chaud à chaque terminal.
            self.with_term(*id, |t| t.shared.lock().term.set_options(term_config(p.scrollback)));
        }
        {
            let mut st = self.st.borrow_mut();
            for t in &mut st.tabs {
                if let TabKind::Files(f) = &mut t.kind {
                    f.parallel = p.parallel_transfers;
                    if let Some(q) = &f.queue {
                        let _ = q.set_parallelism(p.parallel_transfers);
                    }
                }
            }
        }
        // Police : les terminaux visibles sont recalculés ; les autres le
        // seront à leur prochain affichage.
        for g in 0..2 {
            if let Some(id) = self.active_tab(g) {
                if self.with_term(id, |_| ()).is_some() {
                    self.fit_tab(id);
                }
            }
        }
        self.refresh_files_views();
        self.arm_status_timer(p.status_refresh_min);
        self.idle_set_minutes(p.autolock_min);
    }

    /// V5.2 : langue et formats appliqués à chaud ; rien si les formats
    /// effectifs ne changent pas (un seul recalcul, sur évènement).
    pub fn apply_display_prefs(self: &Rc<Self>, d: DisplayPrefs) {
        self.st.borrow_mut().settings.set_display_prefs(d);
        let r = crate::i18n::resolve(&d);
        if r == sshclient_core::display::current() {
            return;
        }
        crate::i18n::apply(r);
        self.refresh_display();
    }

    /// V5.2 : remet en forme, UNE fois, tout ce que Rust met en forme : vues
    /// Fichiers (en place) et file de transferts, barre d'état, liste des
    /// sessions, onglets, barre d'actions, panneau latéral ouvert. Les menus et
    /// la palette sont reconstruits à leur ouverture ; un dialogue déjà ouvert
    /// garde ses textes jusqu'à sa fermeture.
    pub fn refresh_display(self: &Rc<Self>) {
        self.refresh_files_display();
        self.refresh_files_views();
        self.refresh_status_right();
        self.status_segments_refresh();
        self.refresh_tabs();
        self.refresh_session_list();
        self.refresh_action_bar();
        match self.current_panel() {
            Some(super::panel::Panel::Journal) => self.journal_open(),
            Some(super::panel::Panel::Tunnels) => self.refresh_tunnels_window(),
            Some(super::panel::Panel::Actions) => self.refresh_actions_window(),
            Some(super::panel::Panel::KnownHosts) => self.kh_refresh(),
            None => {}
        }
    }
}

/// Échec d'enregistrement : boîte de message native, une seule fois par session.
fn report_save_error(ctx: &super::Ctx, e: &std::io::Error) {
    if !ctx.save_error_shown.swap(true, Ordering::Relaxed) {
        sshclient_platform::msgbox::show_error(
            crate::i18n::prefs::save_error_title(),
            &crate::i18n::prefs::save_error_text(&e.to_string()),
        );
    }
}
