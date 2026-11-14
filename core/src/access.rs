//! Contrôle d'accès aux passphrases stockées (F3), indépendant de l'UI.
//!
//! Les fonctions de ce module sont BLOQUANTES (dialogues système de
//! vérification) : les appeler depuis un thread dédié, jamais le thread UI.
//! Les choix de l'utilisateur passent par une fonction de rappel fournie
//! par l'interface.

use crate::limits::MAX_WINDOWS_PASSWORD_FAILURES;
use crate::ports::{Authenticator, PasswordOutcome, VerifyOutcome, WindowId};
use crate::secret::SecretString;
use crate::vault::{Vault, VaultError};

/// Accès minimal au coffre pour le contrôle F3. L'implémentation pour
/// `Mutex<Vault>` ne tient le verrou que le temps de chaque opération
/// (jamais pendant un dialogue avec l'utilisateur).
pub trait PassphraseSource {
    /// Une passphrase stockée est-elle utilisable (coffre ouvert et entrée présente) ?
    fn available(&self, key_path: &str) -> bool;
    fn decrypt(&self, key_path: &str) -> Result<Option<SecretString>, VaultError>;
}

impl PassphraseSource for Vault {
    fn available(&self, key_path: &str) -> bool {
        !self.is_locked() && self.has(key_path)
    }
    fn decrypt(&self, key_path: &str) -> Result<Option<SecretString>, VaultError> {
        self.get(key_path)
    }
}

impl PassphraseSource for std::sync::Mutex<Vault> {
    fn available(&self, key_path: &str) -> bool {
        self.lock().unwrap_or_else(std::sync::PoisonError::into_inner).available(key_path)
    }
    fn decrypt(&self, key_path: &str) -> Result<Option<SecretString>, VaultError> {
        self.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(key_path)
    }
}

/// État de l'écran de verrouillage au démarrage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockState {
    /// Vérification Hello en cours (ou à lancer).
    Verifying,
    /// Hello refusé ou annulé : [Réessayer Hello] [Mot de passe Windows] [Quitter].
    Refused { password_allowed: bool, message: String },
    /// Hello indisponible : [Mot de passe Windows] [Ouvrir en mode verrouillé] [Quitter].
    Unavailable { password_allowed: bool, message: String },
    /// Application ouverte (coffre accessible).
    Unlocked,
    /// Mode verrouillé : sessions visibles, coffre inaccessible.
    LockedMode,
    /// Trop d'échecs : l'application doit se fermer.
    Exit,
}

/// Automate de l'écran de verrouillage. Pur : la vérification elle-même est
/// faite par l'appelant (hors thread UI), qui transmet le résultat.
#[derive(Debug, Clone)]
pub struct LockScreen {
    pub state: LockState,
    password_failures: u32,
    password_allowed: bool,
    hello_unavailable: bool,
}

impl Default for LockScreen {
    fn default() -> Self {
        Self {
            state: LockState::Verifying,
            password_failures: 0,
            password_allowed: true,
            hello_unavailable: false,
        }
    }
}

impl LockScreen {
    pub fn on_hello(&mut self, r: VerifyOutcome) {
        self.state = match r {
            VerifyOutcome::Verified => LockState::Unlocked,
            VerifyOutcome::Refused => LockState::Refused {
                password_allowed: self.password_allowed,
                message: "Vérification Windows Hello refusée ou annulée.".into(),
            },
            VerifyOutcome::Unavailable => {
                self.hello_unavailable = true;
                LockState::Unavailable {
                    password_allowed: self.password_allowed,
                    message: "Windows Hello n'est pas disponible sur cet appareil.".into(),
                }
            }
        };
    }

    pub fn on_password(&mut self, r: PasswordOutcome) {
        let message = match r {
            PasswordOutcome::Valid => {
                self.state = LockState::Unlocked;
                return;
            }
            PasswordOutcome::Cancelled => "Saisie du mot de passe annulée.".to_owned(),
            PasswordOutcome::Incorrect => {
                self.password_failures = self.password_failures.saturating_add(1);
                if self.password_failures >= MAX_WINDOWS_PASSWORD_FAILURES {
                    self.state = LockState::Exit;
                    return;
                }
                format!(
                    "Mot de passe incorrect ({} essai(s) restant(s)).",
                    MAX_WINDOWS_PASSWORD_FAILURES - self.password_failures
                )
            }
            PasswordOutcome::NoPassword => {
                self.password_allowed = false;
                "Ce compte Windows n'a pas de mot de passe : option indisponible.".to_owned()
            }
            PasswordOutcome::Failed(m) => format!("Vérification du mot de passe impossible : {m}"),
        };
        let password_allowed = self.password_allowed;
        self.state = if self.hello_unavailable {
            LockState::Unavailable { password_allowed, message }
        } else {
            LockState::Refused { password_allowed, message }
        };
    }

    /// « Ouvrir en mode verrouillé » (seulement si Hello est indisponible).
    pub fn open_locked(&mut self) -> bool {
        if matches!(self.state, LockState::Unavailable { .. }) {
            self.state = LockState::LockedMode;
            true
        } else {
            false
        }
    }
}

/// Raison de l'affichage du dialogue de repli à la connexion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackPrompt {
    pub message: String,
    pub password_allowed: bool,
}

/// Choix dans le dialogue [Mot de passe Windows] [Sans passphrase stockée] [Annuler].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackChoice {
    WindowsPassword,
    WithoutStored,
    Cancel,
}

/// Décision pour une clé dont la passphrase est (peut-être) stockée.
#[derive(Debug)]
pub enum StoredDecision {
    /// Identité vérifiée : passphrase déchiffrée.
    Use(SecretString),
    /// Pas de passphrase stockée utilisable : demander par invite masquée.
    PromptInstead,
    /// L'utilisateur annule la connexion (ou trop d'échecs).
    Cancel(String),
}

/// À CHAQUE nouvelle connexion utilisant une passphrase stockée : nouvelle
/// vérification d'identité AVANT tout déchiffrement. Aucun repli moins sûr.
pub fn obtain_stored_passphrase(
    auth: &dyn Authenticator,
    vault: &dyn PassphraseSource,
    key_path: &str,
    window: Option<WindowId>,
    alias: &str,
    choose: &mut dyn FnMut(&FallbackPrompt) -> FallbackChoice,
) -> StoredDecision {
    if !vault.available(key_path) {
        return StoredDecision::PromptInstead;
    }
    let message = format!("Connexion à « {alias} »");
    let decrypt = |vault: &dyn PassphraseSource| match vault.decrypt(key_path) {
        Ok(Some(p)) => StoredDecision::Use(p),
        // Déchiffrement impossible : on n'insiste pas, on demande à l'utilisateur.
        _ => StoredDecision::PromptInstead,
    };
    let mut prompt = match auth.verify(window, &message) {
        VerifyOutcome::Verified => return decrypt(vault),
        VerifyOutcome::Refused => FallbackPrompt {
            message: "Vérification Windows Hello refusée ou annulée.".into(),
            password_allowed: true,
        },
        VerifyOutcome::Unavailable => {
            FallbackPrompt { message: "Windows Hello n'est pas disponible.".into(), password_allowed: true }
        }
    };
    let mut failures = 0u32;
    loop {
        match choose(&prompt) {
            FallbackChoice::Cancel => return StoredDecision::Cancel("Connexion annulée.".into()),
            FallbackChoice::WithoutStored => return StoredDecision::PromptInstead,
            FallbackChoice::WindowsPassword if !prompt.password_allowed => {}
            FallbackChoice::WindowsPassword => match auth.verify_windows_password(window, &message) {
                PasswordOutcome::Valid => return decrypt(vault),
                PasswordOutcome::Incorrect => {
                    failures = failures.saturating_add(1);
                    if failures >= MAX_WINDOWS_PASSWORD_FAILURES {
                        return StoredDecision::Cancel(
                            "Trois mots de passe incorrects : connexion annulée, aucun déchiffrement.".into(),
                        );
                    }
                    prompt.message = format!(
                        "Mot de passe incorrect ({} essai(s) restant(s)).",
                        MAX_WINDOWS_PASSWORD_FAILURES - failures
                    );
                }
                PasswordOutcome::Cancelled => prompt.message = "Saisie du mot de passe annulée.".into(),
                PasswordOutcome::NoPassword => {
                    prompt.password_allowed = false;
                    prompt.message =
                        "Ce compte Windows n'a pas de mot de passe : option indisponible.".into();
                }
                PasswordOutcome::Failed(m) => prompt.message = format!("Vérification impossible : {m}"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::fake::{FakeSecretStore, ScriptedAuthenticator};
    use crate::ports::{RenameReplacer, SecretStore, StoreError};
    use crate::secret::SecretBytes;
    use crate::testutil::TempDir;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// Coffre espion : compte les déchiffrements.
    #[derive(Default)]
    struct SpyStore(AtomicUsize);
    impl SecretStore for SpyStore {
        fn protect(&self, p: &[u8]) -> Result<Vec<u8>, StoreError> {
            FakeSecretStore.protect(p)
        }
        fn unprotect(&self, b: &[u8]) -> Result<SecretBytes, StoreError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            FakeSecretStore.unprotect(b)
        }
    }

    fn setup(d: &TempDir) -> (Vault, Arc<SpyStore>) {
        let spy = Arc::new(SpyStore::default());
        let (mut v, _) = Vault::load(
            d.path().join("secrets.json"),
            PathBuf::from("C:\\h"),
            spy.clone(),
            Arc::new(RenameReplacer),
        );
        v.set("C:\\h\\.ssh\\k", &SecretString::from_str_copy("pp-test")).unwrap();
        (v, spy)
    }

    #[test]
    fn startup_ok_refused_unavailable() {
        let mut l = LockScreen::default();
        l.on_hello(VerifyOutcome::Verified);
        assert_eq!(l.state, LockState::Unlocked);

        let mut l = LockScreen::default();
        l.on_hello(VerifyOutcome::Refused);
        assert!(matches!(l.state, LockState::Refused { .. }));
        assert!(!l.open_locked(), "mode verrouillé seulement si Hello indisponible");

        let mut l = LockScreen::default();
        l.on_hello(VerifyOutcome::Unavailable);
        assert!(l.open_locked());
        assert_eq!(l.state, LockState::LockedMode);
    }

    #[test]
    fn startup_three_password_failures_exit() {
        let mut l = LockScreen::default();
        l.on_hello(VerifyOutcome::Refused);
        l.on_password(PasswordOutcome::Incorrect);
        l.on_password(PasswordOutcome::Cancelled);
        l.on_password(PasswordOutcome::Incorrect);
        assert!(matches!(l.state, LockState::Refused { .. }));
        l.on_password(PasswordOutcome::Incorrect);
        assert_eq!(l.state, LockState::Exit);
    }

    #[test]
    fn startup_no_password_disables_option() {
        let mut l = LockScreen::default();
        l.on_hello(VerifyOutcome::Unavailable);
        l.on_password(PasswordOutcome::NoPassword);
        assert!(matches!(l.state, LockState::Unavailable { password_allowed: false, .. }));
    }

    #[test]
    fn connection_verified_decrypts() {
        let d = TempDir::new("acc1");
        let (v, spy) = setup(&d);
        let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Verified], vec![]);
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", &mut |_| FallbackChoice::Cancel);
        assert!(matches!(r, StoredDecision::Use(ref p) if p.expose() == "pp-test"));
        assert_eq!(spy.0.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn connection_refused_dialog_three_failures_cancelled_no_access() {
        let d = TempDir::new("acc2");
        let (v, spy) = setup(&d);
        let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Refused], vec![PasswordOutcome::Incorrect]);
        let mut shown = 0;
        let r = obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", &mut |_| {
            shown += 1;
            FallbackChoice::WindowsPassword
        });
        assert!(matches!(r, StoredDecision::Cancel(_)));
        assert_eq!(shown, 3);
        assert_eq!(spy.0.load(Ordering::SeqCst), 0, "aucun déchiffrement sans vérification");
        let calls = auth.calls.lock().unwrap().clone();
        assert_eq!(calls, vec!["verify", "password", "password", "password"]);
    }

    #[test]
    fn connection_without_stored_prompts_and_cancel() {
        let d = TempDir::new("acc3");
        let (v, spy) = setup(&d);
        let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Unavailable], vec![]);
        let r = obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", &mut |_| {
            FallbackChoice::WithoutStored
        });
        assert!(matches!(r, StoredDecision::PromptInstead));
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", &mut |_| FallbackChoice::Cancel);
        assert!(matches!(r, StoredDecision::Cancel(_)));
        assert_eq!(spy.0.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn locked_mode_or_absent_secret_never_verifies() {
        let d = TempDir::new("acc4");
        let (mut v, spy) = setup(&d);
        let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Verified], vec![]);
        let r = obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/autre", None, "srv", &mut |_| {
            FallbackChoice::Cancel
        });
        assert!(matches!(r, StoredDecision::PromptInstead));
        v.lock();
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", &mut |_| FallbackChoice::Cancel);
        assert!(matches!(r, StoredDecision::PromptInstead));
        assert!(auth.calls.lock().unwrap().is_empty());
        assert_eq!(spy.0.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn password_after_refusal_decrypts() {
        let d = TempDir::new("acc5");
        let (v, _) = setup(&d);
        let auth = ScriptedAuthenticator::new(
            vec![VerifyOutcome::Refused],
            vec![PasswordOutcome::Incorrect, PasswordOutcome::Valid],
        );
        let r = obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", &mut |_| {
            FallbackChoice::WindowsPassword
        });
        assert!(matches!(r, StoredDecision::Use(_)));
    }
}
