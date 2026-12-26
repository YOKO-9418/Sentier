//! Intégration Windows : SEUL endroit du projet où `unsafe` est autorisé.
//!
//! Chaque bloc `unsafe` est court, commenté (`SAFETY`) et encapsulé derrière
//! une API sûre ou un trait de `sshclient_core::ports`.
//!
//! 7.1.2 : modules compilés SEULEMENT sous Windows (`cfg(windows)`), tests compris ;
//! hors Windows le crate est vide. Aucun remplaçant Linux ici (ils viendront avec
//! l'application Linux) : rien ne fait semblant de protéger un secret.
#![allow(unsafe_code)]

#[cfg(windows)]
pub mod agentpipe;
#[cfg(windows)]
pub mod auth;
#[cfg(windows)]
pub mod backdrop;
#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
pub mod dll;
#[cfg(windows)]
pub mod dpapi;
#[cfg(windows)]
pub mod drives;
#[cfg(windows)]
pub mod filedialog;
#[cfg(windows)]
pub mod fonts;
#[cfg(windows)]
pub mod hotkey;
#[cfg(windows)]
pub mod keyboard;
#[cfg(windows)]
pub mod locale;
#[cfg(windows)]
pub mod monitors;
#[cfg(windows)]
pub mod msgbox;
#[cfg(windows)]
pub mod process;
#[cfg(windows)]
pub mod replace;
#[cfg(windows)]
pub mod secfile;
#[cfg(windows)]
pub mod theme;
#[cfg(windows)]
pub mod window_icon;

#[cfg(all(windows, feature = "dev-fake-auth"))]
pub mod fake_auth;

#[cfg(windows)]
use sshclient_core::ports::Authenticator;

/// Authentificateur de l'application.
///
/// Avec la feature `dev-fake-auth` (tests et mesures uniquement), le résultat
/// est piloté par une variable d'environnement ; sans elle, le code du faux
/// n'est même pas compilé dans l'exécutable.
#[cfg(windows)]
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
