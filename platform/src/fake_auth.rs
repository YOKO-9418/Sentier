//! Faux authentificateur (feature `dev-fake-auth`, JAMAIS dans l'exe livré).
//!
//! Variable d'environnement lue au démarrage :
//! - `ok` : Hello et mot de passe Windows acceptés ;
//! - `deny` : Hello refusé, mot de passe incorrect ;
//! - `unavailable` : Hello indisponible, mot de passe incorrect.
//!
//! Toute autre valeur (ou absence) équivaut à `deny` : échec fermé.

use sshclient_core::ports::{Authenticator, PasswordOutcome, VerifyOutcome, WindowId};

/// Nom de la variable (sa présence dans l'exe livré est vérifiée : absente).
pub const ENV_VAR: &str = "SSHCLIENT_FAKE_AUTH";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Ok,
    Deny,
    Unavailable,
}

pub struct EnvAuthenticator {
    mode: Mode,
}

impl EnvAuthenticator {
    pub fn from_env() -> Self {
        let mode = match std::env::var(ENV_VAR).as_deref() {
            Ok("ok") => Mode::Ok,
            Ok("unavailable") => Mode::Unavailable,
            _ => Mode::Deny,
        };
        Self { mode }
    }

    pub fn with_mode(mode: Mode) -> Self {
        Self { mode }
    }
}

impl Authenticator for EnvAuthenticator {
    fn verify(&self, _: Option<WindowId>, _: &str) -> VerifyOutcome {
        match self.mode {
            Mode::Ok => VerifyOutcome::Verified,
            Mode::Deny => VerifyOutcome::Refused,
            Mode::Unavailable => VerifyOutcome::Unavailable,
        }
    }

    fn hello_available(&self) -> bool {
        self.mode != Mode::Unavailable
    }

    fn verify_windows_password(&self, _: Option<WindowId>, _: &str) -> PasswordOutcome {
        match self.mode {
            Mode::Ok => PasswordOutcome::Valid,
            _ => PasswordOutcome::Incorrect,
        }
    }

    /// 7.1.2 : le faux compte a toujours un mot de passe (échec fermé).
    fn verify_blank_account(&self) -> PasswordOutcome {
        PasswordOutcome::Incorrect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes() {
        let ok = EnvAuthenticator::with_mode(Mode::Ok);
        assert_eq!(ok.verify(None, ""), VerifyOutcome::Verified);
        assert_eq!(ok.verify_windows_password(None, ""), PasswordOutcome::Valid);
        let deny = EnvAuthenticator::with_mode(Mode::Deny);
        assert_eq!(deny.verify(None, ""), VerifyOutcome::Refused);
        assert_eq!(deny.verify_windows_password(None, ""), PasswordOutcome::Incorrect);
        let un = EnvAuthenticator::with_mode(Mode::Unavailable);
        assert_eq!(un.verify(None, ""), VerifyOutcome::Unavailable);
        assert!(ok.hello_available() && deny.hello_available() && !un.hello_available());
    }
}
