//! Intégration Windows : SEUL endroit du projet où `unsafe` est autorisé.
//!
//! Chaque bloc `unsafe` est court, commenté (`SAFETY`) et encapsulé derrière
//! une API sûre ou un trait de `sshclient_core::ports`.
#![allow(unsafe_code)]

pub mod auth;
pub mod backdrop;
pub mod clipboard;
pub mod dll;
pub mod dpapi;
pub mod drives;
pub mod filedialog;
pub mod fonts;
pub mod hotkey;
pub mod locale;
pub mod monitors;
pub mod msgbox;
pub mod process;
pub mod replace;
pub mod secfile;
pub mod theme;
pub mod window_icon;

#[cfg(feature = "dev-fake-auth")]
pub mod fake_auth;

use sshclient_core::ports::Authenticator;

/// Authentificateur de l'application.
///
/// Avec la feature `dev-fake-auth` (tests et mesures uniquement), le résultat
/// est piloté par une variable d'environnement ; sans elle, le code du faux
/// n'est même pas compilé dans l'exécutable.
pub fn authenticator() -> Box<dyn Authenticator> {
    #[cfg(feature = "dev-fake-auth")]
    {
        Box::new(fake_auth::EnvAuthenticator::from_env())
    }
    #[cfg(not(feature = "dev-fake-auth"))]
    {
        Box::new(auth::WindowsAuthenticator)
    }
}
