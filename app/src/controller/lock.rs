//! Écran de verrouillage (F3) : Windows Hello lancé automatiquement à
//! l'ouverture, avant d'afficher la moindre donnée.
//!
//! V2-F2 : verrouillage manuel (« Verrouiller maintenant ») et automatique
//! après inactivité. Verrouillé : coffre fermé, vues masquées derrière
//! l'écran de verrouillage, saisies, actions, raccourcis et pastilles
//! suspendus ; connexions et transferts continuent. Déverrouillage : mêmes
//! règles qu'à l'ouverture (Hello puis mot de passe Windows, 3 échecs → sortie).

use std::rc::Rc;
use std::time::{Duration, Instant};

use sshclient_core::access::{blank_state_after, should_probe_blank, LockScreen, LockState};
use sshclient_core::idle::TimerAction;
use sshclient_core::ports::{PasswordOutcome, VerifyOutcome};

use super::App;
use crate::i18n::lock as tx;

impl App {
    pub fn lock_start(self: &Rc<Self>) {
        self.ui.set_unlocked(false);
        // V7 : le mode épuré ne survit pas au verrouillage (déverrouillage =
        // interface complète, barre d'état comprise).
        self.ui.set_clean_view(false);
        self.st.borrow_mut().clean_set_fullscreen = false;
        self.ui.set_lock_mode(0);
        let password_first = self.st.borrow().settings.password_first();
        self.ui.set_lock_password_first(password_first);
        // Hello a besoin de la fenêtre affichée (HWND) : léger différé.
        let weak = Rc::downgrade(self);
        slint::Timer::single_shot(Duration::from_millis(250), move || {
            if let Some(app) = weak.upgrade() {
                app.capture_hwnd();
                // 7.1.5 : vérification préférée ; l'autre reste proposée ensuite.
                if password_first {
                    app.lock_password();
                } else {
                    app.lock_hello();
                }
            }
        });
    }

    pub fn lock_hello(self: &Rc<Self>) {
        if self.ui.get_lock_busy() {
            return;
        }
        self.ui.set_lock_busy(true);
        self.ui.set_lock_mode(0);
        let ctx = self.ctx.clone();
        self.blocking(
            move || ctx.auth.verify(ctx.window(), tx::why_hello()),
            |app, r| {
                app.ui.set_lock_busy(false);
                if r == VerifyOutcome::Refused {
                    app.journal("deverrouillage", "-", "échec (Windows Hello refusé)");
                }
                app.st.borrow_mut().hello_absent = r == VerifyOutcome::Unavailable;
                app.st.borrow_mut().lock.on_hello(r);
                app.lock_apply();
            },
        );
    }

    pub fn lock_password(self: &Rc<Self>) {
        if self.ui.get_lock_busy() {
            return;
        }
        self.ui.set_lock_busy(true);
        let ctx = self.ctx.clone();
        // 7.1.5 : au démarrage, mot de passe d'abord : Hello pas encore interrogé ; savoir
        // s'il existe (sans invite) pour ne jamais le proposer sur un appareil sans Hello.
        // Bonne réponse : Sentier s'ouvre d'abord, la question vient ensuite.
        let ask_hello = {
            let st = self.st.borrow();
            st.settings.password_first() && !st.locked_now
        };
        self.blocking(
            move || {
                let r = ctx.auth.verify_windows_password(ctx.window(), tx::why_password());
                let opens = matches!(r, PasswordOutcome::Valid | PasswordOutcome::BlankAccount { .. });
                (r, (ask_hello && !opens).then(|| !ctx.auth.hello_available()))
            },
            move |app, (r, hello_absent)| {
                app.ui.set_lock_busy(false);
                if let Some(absent) = hello_absent {
                    let mut st = app.st.borrow_mut();
                    st.hello_absent = absent;
                    if absent {
                        st.lock.set_hello_absent();
                    }
                }
                if r == PasswordOutcome::Incorrect {
                    app.journal("deverrouillage", "-", "échec (mot de passe Windows incorrect)");
                }
                app.blank_known(blank_state_after(&r, false));
                app.st.borrow_mut().lock.on_password(r);
                app.lock_apply();
                if ask_hello && hello_absent.is_none() {
                    let ctx = app.ctx.clone();
                    app.blocking(
                        move || !ctx.auth.hello_available(),
                        |app, absent| app.st.borrow_mut().hello_absent = absent,
                    );
                }
            },
        );
    }

    /// 7.1.2 : [Déverrouiller] d'un compte connu SANS mot de passe : aucune
    /// saisie, Windows revérifie à chaque fois ; un compte qui a désormais un
    /// mot de passe est refusé (échec compté) et retrouve [Mot de passe Windows].
    pub fn lock_blank(self: &Rc<Self>) {
        if self.ui.get_lock_busy() || !self.ui.get_lock_blank() {
            return;
        }
        self.ui.set_lock_busy(true);
        let ctx = self.ctx.clone();
        self.blocking(
            move || ctx.auth.verify_blank_account(),
            |app, r| {
                app.ui.set_lock_busy(false);
                if r == PasswordOutcome::Incorrect {
                    app.journal("deverrouillage", "-", "échec (mot de passe Windows incorrect)");
                }
                app.blank_known(blank_state_after(&r, true));
                app.st.borrow_mut().lock.on_password(r);
                app.lock_apply();
            },
        );
    }

    /// 7.1.2 : état du compte confirmé par Windows, mémorisé (affichage seulement).
    pub(super) fn blank_known(self: &Rc<Self>, v: Option<bool>) {
        let changed = {
            let mut st = self.st.borrow_mut();
            let changed = v.is_some() && st.settings.windows_account_blank != v;
            if changed {
                st.settings.windows_account_blank = v;
            }
            changed
        };
        if changed {
            self.settings_changed();
        }
        self.ui.set_lock_blank(self.st.borrow().settings.windows_account_blank == Some(true));
    }

    /// 7.1.2 : bouton [Déverrouiller] ou [Mot de passe Windows] ; si l'état du
    /// compte est inconnu et Hello inutilisable : UNE vérification d'office.
    fn lock_blank_refresh(self: &Rc<Self>) {
        let (known, probe) = {
            let st = self.st.borrow();
            let known = st.settings.windows_account_blank;
            (known, should_probe_blank(st.hello_absent, known, st.blank_probed))
        };
        self.ui.set_lock_blank(known == Some(true));
        if !probe || self.ui.get_lock_busy() {
            return;
        }
        self.st.borrow_mut().blank_probed = true;
        self.ui.set_lock_busy(true);
        let ctx = self.ctx.clone();
        self.blocking(
            move || ctx.auth.verify_blank_account(),
            // Rien n'est ouvert ni compté ici : seul l'état du compte est retenu.
            |app, r| {
                app.ui.set_lock_busy(false);
                app.blank_known(blank_state_after(&r, true));
            },
        );
    }

    pub fn lock_open_locked(self: &Rc<Self>) {
        let ok = self.st.borrow_mut().lock.open_locked();
        if ok {
            self.lock_apply();
        }
    }

    fn lock_apply(self: &Rc<Self>) {
        let state = self.st.borrow().lock.state.clone();
        let relock = self.st.borrow().locked_now;
        match state {
            LockState::Verifying => self.ui.set_lock_mode(0),
            LockState::Refused { password_allowed, message } => {
                self.ui.set_lock_mode(1);
                self.ui.set_lock_message(message.into());
                self.ui.set_lock_password_allowed(password_allowed);
                self.lock_blank_refresh();
            }
            LockState::Unavailable { password_allowed, message } => {
                self.ui.set_lock_mode(2);
                self.ui.set_lock_message(message.into());
                self.ui.set_lock_password_allowed(password_allowed);
                self.lock_blank_refresh();
            }
            LockState::Unlocked if relock => self.relock_done(false),
            LockState::LockedMode if relock => self.relock_done(true),
            LockState::Unlocked => self.unlock(false),
            LockState::LockedMode => self.unlock(true),
            LockState::Exit => {
                self.journal("deverrouillage", "-", "échec (3 mots de passe incorrects) : fermeture");
                let _ = slint::quit_event_loop();
            }
        }
    }

    fn set_vault_locked(&self, locked: bool) {
        let mut v = self.ctx.vault.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if locked {
            v.lock();
        } else {
            v.unlock();
        }
    }

    fn unlock(self: &Rc<Self>, locked_mode: bool) {
        if locked_mode {
            self.set_vault_locked(true);
        }
        {
            let mut st = self.st.borrow_mut();
            st.unlocked = true;
            st.locked_mode = locked_mode;
            // Hello ou mot de passe Windows vérifié à l'instant (pas en mode verrouillé).
            st.hello_verified_at = (!locked_mode).then(Instant::now);
            st.blank_account = if locked_mode { None } else { st.lock.blank_account };
        }
        self.journal(
            "deverrouillage",
            "-",
            if locked_mode { "ouverture en mode verrouillé" } else { "ouverture" },
        );
        self.ui.set_locked_mode(locked_mode);
        self.ui.set_unlocked(true);
        self.refresh_tabs();
        self.focus_active_view();
        self.load_sessions();
        self.idle_rearm_after_unlock();
        let warnings = std::mem::take(&mut self.st.borrow_mut().startup_warnings);
        if !warnings.is_empty() {
            self.message(tx::app_files(), warnings.join("\n"), true);
        }
        #[cfg(feature = "dev-fake-auth")]
        self.dev_automation();
        if let Some(first) = warnings.first() {
            // Fichier mis en quarantaine (.corrupt-<date>) : visible aussi dans la barre d'état.
            let more = if warnings.len() > 1 {
                tx::more_warnings(warnings.len().saturating_sub(1))
            } else {
                String::new()
            };
            self.status(format!("{first}{more}"), true);
        } else if locked_mode {
            self.status(tx::locked_mode_ready(), false);
        } else {
            self.status(tx::ready(), false);
        }
        self.blank_account_notice();
    }

    /// 7.1.2 : compte Windows sans mot de passe : rien n'est bloqué ; conseil
    /// affiché UNE seule fois (réglage `blank_account_warned`, propre au
    /// poste), ensuite seulement dans Réglages > Sécurité.
    fn blank_account_notice(self: &Rc<Self>) {
        let hello_possible = {
            let mut st = self.st.borrow_mut();
            match st.blank_account {
                Some(h) if !st.settings.blank_account_warned => {
                    st.settings.blank_account_warned = true;
                    h
                }
                _ => return,
            }
        };
        self.settings_changed();
        self.message(tx::blank_account_title(), tx::blank_account_notice(hello_possible), false);
    }

    // ----- V2-F2 : verrouillage manuel et automatique -----

    /// Écrit un événement dans le journal local (jamais de secret).
    pub fn journal(&self, kind: &str, alias: &str, result: &str) {
        self.ctx.journal.log(kind, alias, result);
    }

    /// « Verrouiller maintenant » (bouton, menu, raccourci).
    pub fn lock_now(self: &Rc<Self>) {
        self.lock_with_reason("manuel");
    }

    fn lock_with_reason(self: &Rc<Self>, reason: &str) {
        {
            let mut st = self.st.borrow_mut();
            if !st.unlocked || st.locked_now {
                return;
            }
            st.locked_now = true;
            // Délai de grâce de Hello oublié : la prochaine connexion revérifie.
            st.hello_verified_at = None;
            st.idle.lock_now();
            st.idle_timer.stop();
            // 7.1.2 : Hello inutilisable : jamais proposé ni nommé.
            st.lock = if st.hello_absent { LockScreen::relock_without_hello() } else { LockScreen::relock() };
        }
        // Coffre fermé : plus aucun déchiffrement possible.
        self.set_vault_locked(true);
        // Saisies sensibles retirées de l'interface (le reste est conservé).
        self.ui.set_form_passphrase(slint::SharedString::default());
        self.ui.set_dialog_input(slint::SharedString::default());
        // V3 : identifiants SOCKS affichés effacés (réaffichés au déverrouillage).
        self.clear_tunnel_credentials();
        // V3 B6 (revue) : mots de passe de sauvegarde et de génération de clé
        // vidés ; aperçu d'import (passphrases déchiffrées) détruit et fermé.
        self.backup_cancel();
        self.keygen_cancel();
        // V4 E : panneau latéral fermé et vidé (rouvert au déverrouillage).
        self.panel_lock();
        // V4 G : palette fermée et vidée (requête comprise).
        self.palette_close();
        // V4 I : menu contextuel fermé et vidé.
        self.menu_close();
        // V6.1 : bilan de sécurité vidé (recalculé à la réouverture de l'onglet).
        self.security_clear();
        // 7.1.1 : rien n'attend la fin d'une fermeture animée : tout est vidé maintenant.
        self.tidy_flush();
        self.shortcuts_lock();
        self.ui.set_lock_busy(false);
        self.ui.set_lock_relock(true);
        let (hello_absent, blank, password_first) = {
            let st = self.st.borrow();
            let blank = st.settings.windows_account_blank == Some(true);
            (st.hello_absent, blank, st.settings.password_first())
        };
        self.ui.set_lock_password_first(password_first);
        self.ui.set_lock_mode(if hello_absent { 2 } else { 1 });
        self.ui.set_lock_message(tx::locked_message().into());
        self.ui.set_lock_password_allowed(true);
        self.ui.set_lock_blank(blank);
        self.ui.set_unlocked(false);
        // V7 : mode épuré quitté (déverrouillage = interface complète).
        self.ui.set_clean_view(false);
        self.st.borrow_mut().clean_set_fullscreen = false;
        self.journal("verrouillage", "-", reason);
    }

    /// Déverrouillage réussi après un verrouillage manuel ou automatique.
    fn relock_done(self: &Rc<Self>, locked_mode: bool) {
        let was_locked_mode = self.st.borrow().locked_mode;
        let locked_mode = locked_mode || was_locked_mode;
        self.set_vault_locked(locked_mode);
        {
            let mut st = self.st.borrow_mut();
            st.locked_now = false;
            st.locked_mode = locked_mode;
            st.hello_verified_at = (!locked_mode).then(Instant::now);
            st.blank_account = if locked_mode { None } else { st.lock.blank_account };
        }
        self.ui.set_lock_relock(false);
        self.ui.set_locked_mode(locked_mode);
        self.ui.set_unlocked(true);
        self.journal("deverrouillage", "-", if locked_mode { "ok (mode verrouillé)" } else { "ok" });
        self.idle_rearm_after_unlock();
        self.refresh_session_list();
        self.refresh_tabs();
        self.focus_active_view();
        // V4 E : le dernier panneau rouvre, contenu relu (identifiants SOCKS
        // réaffichés selon les règles V3 : tunnel sélectionné en marche).
        self.panel_unlock();
        self.shortcuts_unlock();
        self.status(tx::unlocked(), false);
        self.blank_account_notice();
    }

    /// Entrée utilisateur (clavier, souris) : simple horodatage.
    pub fn user_activity(&self) {
        if let Ok(mut st) = self.st.try_borrow_mut() {
            st.idle.activity(Instant::now());
        }
    }

    /// Nouveau délai d'inactivité (réglages).
    pub fn idle_set_minutes(self: &Rc<Self>, minutes: u32) {
        self.st.borrow_mut().settings.autolock_min = minutes;
        self.status_segments_refresh();
        let armed = {
            let mut st = self.st.borrow_mut();
            st.idle_timer.stop();
            if st.locked_now || !st.unlocked {
                st.idle = sshclient_core::idle::IdleLock::new(minutes, Instant::now());
                None
            } else {
                st.idle.set_minutes(minutes, Instant::now())
            }
        };
        if let Some((gen, d)) = armed {
            self.idle_start_timer(gen, d);
        }
    }

    fn idle_rearm_after_unlock(self: &Rc<Self>) {
        let minutes = self.st.borrow().settings.autolock_min;
        let armed = {
            let mut st = self.st.borrow_mut();
            st.idle = sshclient_core::idle::IdleLock::new(minutes, Instant::now());
            st.idle.unlocked(Instant::now())
        };
        if let Some((gen, d)) = armed {
            self.idle_start_timer(gen, d);
        }
    }

    /// Arme LE minuteur monocoup d'inactivité (le précédent est remplacé).
    fn idle_start_timer(self: &Rc<Self>, gen: u64, d: Duration) {
        let weak = Rc::downgrade(self);
        self.st.borrow().idle_timer.start(slint::TimerMode::SingleShot, d, move || {
            if let Some(app) = weak.upgrade() {
                app.idle_fired(gen);
            }
        });
    }

    fn idle_fired(self: &Rc<Self>, gen: u64) {
        let action = self.st.borrow_mut().idle.on_timer(gen, Instant::now());
        match action {
            TimerAction::Lock => {
                self.lock_with_reason("automatique (inactivité)");
            }
            TimerAction::Rearm(d) => {
                let g = self.st.borrow().idle.armed();
                if let Some(g) = g {
                    self.idle_start_timer(g, d);
                }
            }
            TimerAction::Nothing => {}
        }
    }

    /// Verrouillé (manuel/auto) : toute action de fond est suspendue.
    pub fn is_locked_now(&self) -> bool {
        self.st.borrow().locked_now
    }
}

/// Automatisation des MESURES (build `measure` uniquement, jamais livré) :
/// `SSHCLIENT_AUTOOPEN=alias[:fichiers]`, `SSHCLIENT_AUTOCMD=texte`,
/// `SSHCLIENT_AUTOQUIT=secondes`.
#[cfg(feature = "dev-fake-auth")]
impl App {
    pub fn dev_automation(self: &Rc<Self>) {
        use super::tabs::NewTab;
        if let Ok(spec) = std::env::var("SSHCLIENT_AUTOOPEN") {
            let (alias, kind) = match spec.split_once(':') {
                Some((a, _)) => (a.to_owned(), NewTab::Files),
                None => (spec.clone(), NewTab::Terminal),
            };
            let weak = Rc::downgrade(self);
            // V5.2 E : `alias:both` = terminal puis vue Fichiers (bascule à chaud).
            let both = spec.ends_with(":both");
            slint::Timer::single_shot(Duration::from_secs(1), move || {
                if let Some(app) = weak.upgrade() {
                    if both {
                        app.open_session(&alias, NewTab::Terminal, false, 0);
                    }
                    app.open_session(&alias, kind, false, 0);
                }
            });
        }
        // V5.2 E : `SSHCLIENT_AUTOLANG=N` : N allers-retours français ↔ anglais
        // (formats non automatiques en anglais) toutes les 400 ms à partir de
        // 12 s ; mémoire privée après le 1er et le dernier cycle écrite dans
        // `<data>\autolang.txt` (mesures seulement, jamais livré).
        if let Some(n) = std::env::var("SSHCLIENT_AUTOLANG").ok().and_then(|s| s.parse::<u32>().ok()) {
            fn step(weak: std::rc::Weak<App>, i: u32, n: u32) {
                use sshclient_core::display::{DateFmt, DecimalSep, LangPref, Prefs, SizeUnits, TimeFmt};
                let Some(app) = weak.upgrade() else { return };
                let en = i.is_multiple_of(2);
                app.apply_display_prefs(if en {
                    Prefs {
                        lang: LangPref::EnUs,
                        date: DateFmt::Iso,
                        time: TimeFmt::H24,
                        units: SizeUnits::Binary,
                        sep: DecimalSep::Comma,
                    }
                } else {
                    Prefs { lang: LangPref::Fr, ..Prefs::default() }
                });
                let cycle = i / 2 + 1;
                if !en && (cycle == 1 || cycle == n) {
                    let p = sshclient_platform::process::memory().map_or(0, |m| m.private);
                    let line = format!(
                        "cycle {cycle} private {p} error {} status {}\n",
                        app.ui.get_status_error(),
                        app.ui.get_status_left()
                    );
                    let path = app.ctx.data_dir.join("autolang.txt");
                    let mut old = std::fs::read_to_string(&path).unwrap_or_default();
                    old.push_str(&line);
                    let _ = std::fs::write(path, old);
                }
                if i.saturating_add(1) < n.saturating_mul(2) {
                    slint::Timer::single_shot(Duration::from_millis(400), move || step(weak, i + 1, n));
                }
            }
            let weak = Rc::downgrade(self);
            slint::Timer::single_shot(Duration::from_secs(12), move || step(weak, 0, n));
        }
        // V7 E : `SSHCLIENT_AUTOFS=N` : N bascules plein écran ↔ fenêtré
        // toutes les 300 ms à partir de 8 s (N pair : fin en fenêtré) ; mémoire
        // privée après la 2e et la dernière bascule écrite dans
        // `<data>\autofs.txt` (mesures seulement, jamais livré).
        // V7 E+ : `SSHCLIENT_AUTOCLEAN=N` : idem avec le mode épuré
        // (`<data>\autoclean.txt` ; N impair : fin en mode épuré, plein écran).
        fn step(weak: std::rc::Weak<App>, i: u32, n: u32, act: fn(&Rc<App>), file: &'static str) {
            let Some(app) = weak.upgrade() else { return };
            act(&app);
            let done = i.saturating_add(1);
            if done == 2 || done == n {
                let p = sshclient_platform::process::memory().map_or(0, |m| m.private);
                let line = format!("bascule {done} private {p}\n");
                let path = app.ctx.data_dir.join(file);
                let mut old = std::fs::read_to_string(&path).unwrap_or_default();
                old.push_str(&line);
                let _ = std::fs::write(path, old);
            }
            if done < n {
                slint::Timer::single_shot(Duration::from_millis(300), move || step(weak, done, n, act, file));
            }
        }
        type Auto = (&'static str, fn(&Rc<App>), &'static str);
        let autos: [Auto; 2] = [
            ("SSHCLIENT_AUTOFS", App::fullscreen_toggle, "autofs.txt"),
            ("SSHCLIENT_AUTOCLEAN", App::clean_view_toggle, "autoclean.txt"),
        ];
        for (var, act, file) in autos {
            if let Some(n) = std::env::var(var).ok().and_then(|s| s.parse::<u32>().ok()) {
                let weak = Rc::downgrade(self);
                slint::Timer::single_shot(Duration::from_secs(8), move || step(weak, 0, n, act, file));
            }
        }
        if let Ok(cmd) = std::env::var("SSHCLIENT_AUTOCMD") {
            let weak = Rc::downgrade(self);
            slint::Timer::single_shot(Duration::from_secs(4), move || {
                // Envoyé d'un bloc (comme un collage).
                if let Some(app) = weak.upgrade() {
                    if let Some(id) = app.active_tab(0) {
                        app.send_input(id, cmd.clone().into_bytes());
                    }
                }
            });
        }
        // V4 K : mesures panneau / palette ouverts (`journal`, `tunnels`, `actions`, `hotes`, `palette`).
        if let Ok(what) = std::env::var("SSHCLIENT_AUTOUI") {
            let weak = Rc::downgrade(self);
            slint::Timer::single_shot(Duration::from_secs(6), move || {
                use super::panel::Panel;
                if let Some(app) = weak.upgrade() {
                    match what.as_str() {
                        "journal" => app.panel_open(Panel::Journal),
                        "tunnels" => app.panel_open(Panel::Tunnels),
                        "actions" => app.panel_open(Panel::Actions),
                        "hotes" => app.panel_open(Panel::KnownHosts),
                        "palette" => app.palette_open(),
                        // V6.1 : Réglages ouverts sur l'onglet N (`prefs0` … `prefs3`).
                        p if p.starts_with("prefs") => {
                            let tab = p.get(5..).and_then(|n| n.parse::<i32>().ok()).unwrap_or(0);
                            app.ui.set_prefs_tab(crate::prefs_tabs::bounded_tab(tab));
                            app.prefs_open();
                        }
                        _ => {}
                    }
                }
            });
        }
        if let Some(s) = std::env::var("SSHCLIENT_AUTOQUIT").ok().and_then(|s| s.parse::<u64>().ok()) {
            slint::Timer::single_shot(Duration::from_secs(s), || {
                let _ = slint::quit_event_loop();
            });
        }
    }
}

/// Fenêtre « Journal » (lecture seule, hors thread UI).
impl App {
    pub fn journal_open(self: &Rc<Self>) {
        self.panel_prepare(super::panel::Panel::Journal);
        let path = self.ctx.data_dir.join(crate::datafiles::JOURNAL);
        let dropped = self.ctx.journal.dropped();
        self.blocking(
            move || sshclient_core::journal::read_tail(&path).map(|l| (l, path)),
            move |app, r| match r {
                // V4 E : verrouillé ou autre panneau ouvert entre-temps : lecture ignorée.
                _ if !app.ui.get_unlocked()
                    || app.current_panel().is_some_and(|p| p != super::panel::Panel::Journal) => {}
                Ok((lines, path)) => {
                    let n = lines.len();
                    // V5.2 D.4 : libellés localisés à l'affichage ; fichier inchangé.
                    let model: Vec<slint::SharedString> =
                        lines.iter().map(|l| crate::i18n::lock::journal_line(l).into()).collect();
                    app.ui.set_journal_lines(slint::ModelRc::new(slint::VecModel::from(model)));
                    let mut info = tx::journal_info(&path.display().to_string(), n);
                    if dropped > 0 {
                        info.push_str(&tx::journal_dropped(dropped));
                    }
                    app.ui.set_journal_info(info.into());
                    app.ui.set_journal_visible(true);
                }
                Err(e) => app.message(tx::journal_unreadable(), e.to_string(), true),
            },
        );
    }

    pub fn journal_close(self: &Rc<Self>) {
        self.ui.set_journal_visible(false);
        // 7.1.1 : lignes vidées après la fermeture animée (`closing`).
        self.tidy_later(super::closing::Tidy::Panels);
    }
}
