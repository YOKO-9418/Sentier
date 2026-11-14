//! Intégration Windows : SEUL endroit du projet où `unsafe` est autorisé.
//!
//! Chaque bloc `unsafe` est court, commenté (`SAFETY`) et encapsulé derrière
//! une API sûre ou un trait de `sshclient_core::ports`.
#![allow(unsafe_code)]

pub mod process;

#[cfg(feature = "dev-fake-auth")]
pub mod fake_auth;

/// Authentificateur de l'application.
///
/// Avec la feature `dev-fake-auth` (tests et mesures uniquement), le résultat
/// est piloté par une variable d'environnement ; sans elle, le code du faux
/// n'est même pas compilé dans l'exécutable.
pub fn authenticator() -> Box<dyn sshclient_core::ports::Authenticator> {
    #[cfg(feature = "dev-fake-auth")]
    {
        Box::new(fake_auth::EnvAuthenticator::from_env())
    }
    #[cfg(not(feature = "dev-fake-auth"))]
    {
        Box::new(NoAuthenticator)
    }
}

/// Provisoire (étape A) : remplacé par Windows Hello à l'étape D.
#[cfg(not(feature = "dev-fake-auth"))]
struct NoAuthenticator;

#[cfg(not(feature = "dev-fake-auth"))]
impl sshclient_core::ports::Authenticator for NoAuthenticator {
    fn verify(&self, _: Option<isize>, _: &str) -> sshclient_core::ports::VerifyOutcome {
        sshclient_core::ports::VerifyOutcome::Unavailable
    }
    fn verify_windows_password(&self, _: Option<isize>, _: &str) -> sshclient_core::ports::PasswordOutcome {
        sshclient_core::ports::PasswordOutcome::Failed("non implémenté".into())
    }
}
