//! Interfaces vers le système (implémentées par la crate `platform`).
//!
//! `core` ne dépend d'aucune API Windows : tout passe par ces traits, ce qui
//! permet de brancher des faux dans les tests.

use std::io;
use std::path::Path;

use crate::secret::SecretBytes;

/// Identifiant de fenêtre natif (HWND sous Windows), transmis tel quel.
pub type WindowId = isize;

/// Résultat d'une vérification d'identité (Windows Hello).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyOutcome {
    /// Identité vérifiée.
    Verified,
    /// Refus ou annulation par l'utilisateur (on peut réessayer).
    Refused,
    /// Vérification impossible (matériel absent, non configuré, stratégie).
    Unavailable,
}

/// Résultat d'une validation du mot de passe Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasswordOutcome {
    Valid,
    /// L'utilisateur a fermé la boîte de dialogue.
    Cancelled,
    /// Mot de passe incorrect (compte comme un échec).
    Incorrect,
    /// Le compte n'a pas de mot de passe : l'option doit être désactivée.
    NoPassword,
    /// 7.1.2 : champ laissé VIDE et WINDOWS confirme que le compte COURANT n'a
    /// pas de mot de passe (`LogonUserW` avec un mot de passe vide, compte du
    /// jeton du processus) : vaut une vérification. Jamais déduit de la seule
    /// saisie : un compte qui a un mot de passe donne `Incorrect`.
    /// `hello_possible` : Windows Hello configurable sur cet appareil (conseil).
    BlankAccount {
        hello_possible: bool,
    },
    /// Validation impossible (message sans secret).
    Failed(String),
}

/// Vérification d'identité de l'utilisateur Windows courant.
///
/// Les appels sont BLOQUANTS (boîte de dialogue système) : ne jamais les faire
/// depuis le thread UI.
pub trait Authenticator: Send + Sync {
    /// Windows Hello (ou équivalent), rattaché à la fenêtre `window`.
    fn verify(&self, window: Option<WindowId>, message: &str) -> VerifyOutcome;
    /// 7.1.5 : Hello utilisable maintenant, SANS aucune invite (faux si inconnu).
    fn hello_available(&self) -> bool;
    /// Saisie et validation du mot de passe Windows (jamais stocké).
    fn verify_windows_password(&self, window: Option<WindowId>, message: &str) -> PasswordOutcome;
    /// 7.1.2 : le compte Windows COURANT n'a-t-il pas de mot de passe ? Aucune
    /// saisie : Windows seul décide (`BlankAccount`, sinon `Incorrect` ou `Failed`).
    fn verify_blank_account(&self) -> PasswordOutcome;
}

/// Erreur d'un coffre de secrets (message sans aucun secret, dans la langue
/// courante).
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    Protect(String),
    Unprotect(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            StoreError::Protect(e) => {
                crate::tr_fmt!("chiffrement impossible : {e}", "encryption failed: {e}")
            }
            StoreError::Unprotect(e) => {
                crate::tr_fmt!("déchiffrement impossible : {e}", "decryption failed: {e}")
            }
        };
        f.write_str(&s)
    }
}

/// Chiffrement lié à l'utilisateur courant (DPAPI).
pub trait SecretStore: Send + Sync {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, StoreError>;
    fn unprotect(&self, blob: &[u8]) -> Result<SecretBytes, StoreError>;
}

/// Thème de l'application (clair/sombre) suivi en direct.
pub trait ThemeSource: Send + Sync {
    /// `true` si Windows est en thème sombre pour les applications.
    fn is_dark(&self) -> bool;
    /// Démarre la surveillance ; `on_change` est appelé (hors thread UI) à
    /// chaque changement. La surveillance s'arrête quand le retour est détruit.
    fn watch(&self, on_change: Box<dyn Fn(bool) + Send + 'static>) -> io::Result<Box<dyn Send>>;
}

/// Remplacement atomique d'un fichier existant par un fichier temporaire du
/// même dossier, en conservant la DACL de la cible.
pub trait FileReplacer: Send + Sync {
    fn replace(&self, tmp: &Path, target: &Path) -> io::Result<()>;
}

/// Remplacement portable (renommage) : utilisé dans les tests de `core` et
/// comme repli hors Windows. Ne préserve pas explicitement les ACL.
#[derive(Debug, Default, Clone, Copy)]
pub struct RenameReplacer;

impl FileReplacer for RenameReplacer {
    fn replace(&self, tmp: &Path, target: &Path) -> io::Result<()> {
        std::fs::rename(tmp, target)
    }
}

/// Faux pour les tests (aucune dépendance système).
pub mod fake {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    /// Authentificateur scripté : renvoie les résultats dans l'ordre, puis le
    /// dernier indéfiniment. Compte les appels.
    pub struct ScriptedAuthenticator {
        verify: Mutex<VecDeque<VerifyOutcome>>,
        password: Mutex<VecDeque<PasswordOutcome>>,
        pub calls: Mutex<Vec<&'static str>>,
    }

    impl ScriptedAuthenticator {
        pub fn new(verify: Vec<VerifyOutcome>, password: Vec<PasswordOutcome>) -> Self {
            Self {
                verify: Mutex::new(verify.into()),
                password: Mutex::new(password.into()),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn record(&self, what: &'static str) {
            if let Ok(mut c) = self.calls.lock() {
                c.push(what);
            }
        }
    }

    fn next_or_last<T: Clone>(q: &Mutex<VecDeque<T>>, default: T) -> T {
        match q.lock() {
            Ok(mut q) => {
                if q.len() > 1 {
                    q.pop_front().unwrap_or(default)
                } else {
                    q.front().cloned().unwrap_or(default)
                }
            }
            Err(_) => default,
        }
    }

    impl Authenticator for ScriptedAuthenticator {
        fn verify(&self, _w: Option<WindowId>, _m: &str) -> VerifyOutcome {
            self.record("verify");
            next_or_last(&self.verify, VerifyOutcome::Unavailable)
        }
        /// Vrai sauf si la prochaine vérification scriptée est « indisponible ».
        fn hello_available(&self) -> bool {
            self.verify.lock().is_ok_and(|q| q.front().is_some_and(|v| *v != VerifyOutcome::Unavailable))
        }
        fn verify_windows_password(&self, _w: Option<WindowId>, _m: &str) -> PasswordOutcome {
            self.record("password");
            next_or_last(&self.password, PasswordOutcome::Cancelled)
        }
        /// Même file que le mot de passe Windows (scénarios de test).
        fn verify_blank_account(&self) -> PasswordOutcome {
            self.record("blank");
            next_or_last(&self.password, PasswordOutcome::Cancelled)
        }
    }

    /// Faux coffre : brouillage réversible (PAS un chiffrement), suffisant pour
    /// vérifier qu'aucun clair n'est écrit. Préfixe pour détecter un blob étranger.
    #[derive(Default)]
    pub struct FakeSecretStore;

    const MAGIC: &[u8] = b"FAKE1";

    impl SecretStore for FakeSecretStore {
        fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, StoreError> {
            let mut v = MAGIC.to_vec();
            v.extend(plain.iter().rev().map(|b| b ^ 0xA5));
            Ok(v)
        }
        fn unprotect(&self, blob: &[u8]) -> Result<SecretBytes, StoreError> {
            let body = blob.strip_prefix(MAGIC).ok_or_else(|| {
                StoreError::Unprotect(crate::display::tr("blob inconnu", "unknown blob").into())
            })?;
            Ok(SecretBytes::new(body.iter().rev().map(|b| b ^ 0xA5).collect()))
        }
    }
}
