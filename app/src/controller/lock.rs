//! Écran de verrouillage (F3) : Windows Hello lancé automatiquement à
//! l'ouverture, avant d'afficher la moindre donnée.

use std::rc::Rc;
use std::time::Duration;

use sshclient_core::access::LockState;

use super::App;

impl App {
    pub fn lock_start(self: &Rc<Self>) {
        self.ui.set_unlocked(false);
        self.ui.set_lock_mode(0);
        // Hello a besoin de la fenêtre affichée (HWND) : léger différé.
        let weak = Rc::downgrade(self);
        slint::Timer::single_shot(Duration::from_millis(250), move || {
            if let Some(app) = weak.upgrade() {
                app.capture_hwnd();
                app.lock_hello();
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
            move || ctx.auth.verify(ctx.window(), "Déverrouiller SshClient"),
            |app, r| {
                app.ui.set_lock_busy(false);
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
        self.blocking(
            move || ctx.auth.verify_windows_password(ctx.window(), "déverrouiller SshClient"),
            |app, r| {
                app.ui.set_lock_busy(false);
                app.st.borrow_mut().lock.on_password(r);
                app.lock_apply();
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
        match state {
            LockState::Verifying => self.ui.set_lock_mode(0),
            LockState::Refused { password_allowed, message } => {
                self.ui.set_lock_mode(1);
                self.ui.set_lock_message(message.into());
                self.ui.set_lock_password_allowed(password_allowed);
            }
            LockState::Unavailable { password_allowed, message } => {
                self.ui.set_lock_mode(2);
                self.ui.set_lock_message(message.into());
                self.ui.set_lock_password_allowed(password_allowed);
            }
            LockState::Unlocked => self.unlock(false),
            LockState::LockedMode => self.unlock(true),
            LockState::Exit => {
                let _ = slint::quit_event_loop();
            }
        }
    }

    fn unlock(self: &Rc<Self>, locked_mode: bool) {
        if locked_mode {
            match self.ctx.vault.lock() {
                Ok(mut v) => v.lock(),
                Err(p) => p.into_inner().lock(),
            }
        }
        {
            let mut st = self.st.borrow_mut();
            st.unlocked = true;
            st.locked_mode = locked_mode;
        }
        self.ui.set_locked_mode(locked_mode);
        self.ui.set_unlocked(true);
        self.refresh_tabs();
        self.load_sessions();
        let warnings = std::mem::take(&mut self.st.borrow_mut().startup_warnings);
        if !warnings.is_empty() {
            self.message("Fichiers de l'application", warnings.join("\n"), true);
        }
        #[cfg(feature = "dev-fake-auth")]
        self.dev_automation();
        if let Some(first) = warnings.first() {
            // Fichier mis en quarantaine (.corrupt-<date>) : visible aussi dans la barre d'état.
            let more = if warnings.len() > 1 {
                format!(" (+{} autre(s))", warnings.len().saturating_sub(1))
            } else {
                String::new()
            };
            self.status(format!("{first}{more}"), true);
        } else if locked_mode {
            self.status("Mode verrouillé : passphrases enregistrées inaccessibles.", false);
        } else {
            self.status("Prêt.", false);
        }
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
            slint::Timer::single_shot(Duration::from_secs(1), move || {
                if let Some(app) = weak.upgrade() {
                    app.open_session(&alias, kind, false, 0);
                }
            });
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
        if let Some(s) = std::env::var("SSHCLIENT_AUTOQUIT").ok().and_then(|s| s.parse::<u64>().ok()) {
            slint::Timer::single_shot(Duration::from_secs(s), || {
                let _ = slint::quit_event_loop();
            });
        }
    }
}
