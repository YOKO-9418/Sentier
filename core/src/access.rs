//! Contrôle d'accès aux passphrases stockées (F3), indépendant de l'UI.
//!
//! Les fonctions de ce module sont BLOQUANTES (dialogues système de
//! vérification) : les appeler depuis un thread dédié, jamais le thread UI.
//! Les choix de l'utilisateur passent par une fonction de rappel fournie
//! par l'interface.

use crate::display::tr;
use crate::limits::MAX_WINDOWS_PASSWORD_FAILURES;
use crate::ports::{Authenticator, PasswordOutcome, VerifyOutcome, WindowId};
use crate::secret::SecretString;
use crate::tr_fmt;
use crate::vault::{Vault, VaultError};

/// « Nom ou mot de passe Windows incorrect (2 essais restants). », accordé (7.1.4).
fn incorrect_message(left: u32) -> String {
    let tries = crate::display::en_n(left, "try", "tries");
    let essais = crate::display::fr_n(left, "essai restant", "essais restants");
    // 7.1.5 : Windows ne dit pas lequel des deux est refusé.
    tr_fmt!(
        "Nom ou mot de passe Windows incorrect ({left} {essais}).",
        "Incorrect Windows name or password ({left} {tries} left)."
    )
}

fn hello_refused() -> String {
    tr("Vérification Windows Hello refusée ou annulée.", "Windows Hello verification refused or canceled.")
        .into()
}

fn password_cancelled() -> String {
    tr("Saisie du mot de passe annulée.", "Password entry canceled.").into()
}

fn three_failures() -> String {
    tr(
        "Trois mots de passe incorrects : connexion annulée, aucun déchiffrement.",
        "Three incorrect passwords: connection canceled, nothing decrypted.",
    )
    .into()
}

fn identity_required() -> String {
    tr("Vérification de votre identité Windows nécessaire.", "Windows identity verification required.").into()
}

/// 7.1.2 : Hello inutilisable : texte neutre, sans le nommer.
fn unavailable_message() -> String {
    tr(
        "Vérifiez votre identité Windows pour ouvrir Sentier.",
        "Verify your Windows identity to open Sentier.",
    )
    .into()
}

fn no_password() -> String {
    tr(
        "Ce compte Windows n'a pas de mot de passe : option indisponible.",
        "This Windows account has no password: option unavailable.",
    )
    .into()
}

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
    /// 7.1.1 (audit R2-1) : reverrouillage (manuel ou inactivité) : les
    /// terminaux et vues déjà ouverts sont derrière l'écran ; « Ouvrir en mode
    /// verrouillé » les rendrait sans vérification : refusé.
    relock: bool,
    /// 7.1.2 : ouvert par un compte Windows SANS mot de passe (vérifié par
    /// Windows) ; `Some(hello_possible)` : conseil à afficher.
    pub blank_account: Option<bool>,
}

impl Default for LockScreen {
    fn default() -> Self {
        Self {
            state: LockState::Verifying,
            password_failures: 0,
            password_allowed: true,
            hello_unavailable: false,
            relock: false,
            blank_account: None,
        }
    }
}

impl LockScreen {
    /// Écran d'un REverrouillage : seuls Hello, le mot de passe Windows ou
    /// « Quitter » en sortent (jamais « Ouvrir en mode verrouillé »).
    pub fn relock() -> Self {
        Self { relock: true, ..Self::default() }
    }

    /// 7.1.2 : reverrouillage sur un appareil où Hello est inutilisable : les
    /// échecs mènent à l'état « indisponible » (aucun bouton Hello).
    pub fn relock_without_hello() -> Self {
        Self { relock: true, hello_unavailable: true, ..Self::default() }
    }

    pub fn on_hello(&mut self, r: VerifyOutcome) {
        self.state = match r {
            VerifyOutcome::Verified => LockState::Unlocked,
            VerifyOutcome::Refused => {
                LockState::Refused { password_allowed: self.password_allowed, message: hello_refused() }
            }
            VerifyOutcome::Unavailable => {
                self.hello_unavailable = true;
                LockState::Unavailable {
                    password_allowed: self.password_allowed,
                    // 7.1.2 (demande de l'utilisateur) : Hello absent → jamais
                    // nommé sur l'écran de verrouillage.
                    message: unavailable_message(),
                }
            }
        };
    }

    /// 7.1.5 : Hello inutilisable, appris sans l'avoir demandé (mot de passe Windows
    /// d'abord) : aucun bouton Hello.
    pub fn set_hello_absent(&mut self) {
        self.hello_unavailable = true;
    }

    pub fn on_password(&mut self, r: PasswordOutcome) {
        let message = match r {
            PasswordOutcome::Valid => {
                self.state = LockState::Unlocked;
                return;
            }
            // 7.1.2 : compte sans mot de passe confirmé par Windows : rien n'est
            // bloqué (même au reverrouillage), un conseil sera affiché.
            PasswordOutcome::BlankAccount { hello_possible } => {
                self.blank_account = Some(hello_possible);
                self.state = LockState::Unlocked;
                return;
            }
            PasswordOutcome::Cancelled => password_cancelled(),
            PasswordOutcome::Incorrect => {
                self.password_failures = self.password_failures.saturating_add(1);
                if self.password_failures >= MAX_WINDOWS_PASSWORD_FAILURES {
                    self.state = LockState::Exit;
                    return;
                }
                incorrect_message(MAX_WINDOWS_PASSWORD_FAILURES - self.password_failures)
            }
            PasswordOutcome::NoPassword => {
                self.password_allowed = false;
                no_password()
            }
            PasswordOutcome::Failed(m) => {
                tr_fmt!("Vérification du mot de passe impossible : {m}", "Could not verify the password: {m}")
            }
        };
        let password_allowed = self.password_allowed;
        self.state = if self.hello_unavailable {
            LockState::Unavailable { password_allowed, message }
        } else {
            LockState::Refused { password_allowed, message }
        };
    }

    /// « Ouvrir en mode verrouillé » : toujours proposé au DÉMARRAGE (7.1.2 :
    /// Hello refusé aussi, demande de l'utilisateur ; aucune session n'est
    /// encore ouverte, le coffre reste fermé) ; jamais au reverrouillage
    /// (audit 7.1.1 R2-1 : les terminaux ouverts reviendraient sans vérification).
    pub fn open_locked(&mut self) -> bool {
        if !self.relock && matches!(self.state, LockState::Unavailable { .. } | LockState::Refused { .. }) {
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
    /// Audit 7.1.3 Rb-1 : [Déverrouiller] vient d'être refusé par Windows (le
    /// compte a un mot de passe) : ne plus le proposer, proposer le mot de passe.
    pub blank_refused: bool,
    /// 7.1.5 : mot de passe Windows demandé d'abord : Hello proposé en secours.
    pub hello_offered: bool,
}

/// 7.1.5 : vérification demandée d'abord à la connexion (réglage « Vérification préférée »).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstCheck {
    Hello,
    /// La boîte « Mot de passe Windows » s'ouvre directement.
    Password,
    /// Mot de passe préféré, mais frappe en cours dans un terminal : le dialogue d'abord,
    /// pour que la boîte ne capte pas la frappe (une erreur serait comptée).
    AskThenPassword,
}

/// Choix dans le dialogue [Mot de passe Windows] [Sans passphrase stockée] [Annuler].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackChoice {
    WindowsPassword,
    /// 7.1.5 : seulement si `FallbackPrompt::hello_offered`.
    WindowsHello,
    /// 7.1.2 : [Déverrouiller] d'un compte connu sans mot de passe (aucune saisie).
    BlankAccount,
    WithoutStored,
    Cancel,
}

/// 7.1.2 : vérifier d'office, UNE seule fois, si le compte est sans mot de
/// passe : seulement si Hello est inutilisable (un compte avec Hello a un mot
/// de passe) et si l'état n'est pas déjà connu. Sur un compte qui a un mot de
/// passe, Windows compte cet essai comme une erreur : jamais répété.
pub fn should_probe_blank(hello_absent: bool, known: Option<bool>, probed: bool) -> bool {
    hello_absent && known.is_none() && !probed
}

/// 7.1.2 : état connu du compte après une vérification. `blank_check` : essai
/// SANS saisie (un refus prouve alors un mot de passe ; une saisie refusée, non).
pub fn blank_state_after(r: &PasswordOutcome, blank_check: bool) -> Option<bool> {
    match r {
        PasswordOutcome::BlankAccount { .. } => Some(true),
        PasswordOutcome::Valid => Some(false),
        PasswordOutcome::Incorrect if blank_check => Some(false),
        _ => None,
    }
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

/// 2026-12-12 (demande de l'utilisateur) : Hello à la connexion rendu
/// FACULTATIF. Défaut = comportement d'avant (vérification à chaque connexion).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelloPolicy {
    /// Faux : seule la vérification de l'ouverture ou du déverrouillage compte
    /// (jusqu'au prochain verrouillage, manuel ou automatique).
    pub each_connection: bool,
    /// Délai de grâce (minutes, liste fermée `limits::HELLO_GRACE_CHOICES_MIN`) :
    /// pas de nouvelle vérification s'il s'en est fait une depuis moins longtemps.
    pub grace_min: u32,
}

impl Default for HelloPolicy {
    fn default() -> Self {
        Self { each_connection: true, grace_min: 0 }
    }
}

impl HelloPolicy {
    /// Une vérification d'identité est-elle exigée avant de déchiffrer ?
    /// `since_verified` : temps écoulé depuis la dernière vérification réussie
    /// (ouverture, déverrouillage ou connexion) ; `None` = aucune depuis le
    /// dernier verrouillage → TOUJOURS exigée. Délai hors liste → 0.
    #[must_use]
    pub fn must_verify(&self, since_verified: Option<std::time::Duration>) -> bool {
        let Some(elapsed) = since_verified else { return true };
        if !self.each_connection {
            return false;
        }
        let grace =
            if crate::limits::HELLO_GRACE_CHOICES_MIN.contains(&self.grace_min) { self.grace_min } else { 0 };
        elapsed >= std::time::Duration::from_secs(u64::from(grace).saturating_mul(60))
    }
}

/// Hello facultatif : passphrase déchiffrée SANS nouvelle vérification (la
/// politique l'autorise ; l'application est déverrouillée). Coffre fermé ou
/// entrée absente → invite masquée, comme `obtain_stored_passphrase`.
pub fn stored_passphrase_unverified(vault: &dyn PassphraseSource, key_path: &str) -> StoredDecision {
    if !vault.available(key_path) {
        return StoredDecision::PromptInstead;
    }
    match vault.decrypt(key_path) {
        Ok(Some(p)) => StoredDecision::Use(p),
        _ => StoredDecision::PromptInstead,
    }
}

/// À CHAQUE nouvelle connexion utilisant une passphrase stockée : nouvelle
/// vérification d'identité AVANT tout déchiffrement. Aucun repli moins sûr.
/// (2026-12-12 : sauf si `HelloPolicy::must_verify` est faux, choix de l'utilisateur.)
/// 7.1.5 `first` : ce qui est demandé d'abord ; avec le mot de passe Windows, Hello
/// n'est demandé que si l'utilisateur le choisit ensuite.
pub fn obtain_stored_passphrase(
    auth: &dyn Authenticator,
    vault: &dyn PassphraseSource,
    key_path: &str,
    window: Option<WindowId>,
    alias: &str,
    first: FirstCheck,
    choose: &mut dyn FnMut(&FallbackPrompt) -> FallbackChoice,
) -> StoredDecision {
    if !vault.available(key_path) {
        return StoredDecision::PromptInstead;
    }
    let message = tr_fmt!("Connexion à « {alias} »", "Connecting to “{alias}”");
    let decrypt = |vault: &dyn PassphraseSource| match vault.decrypt(key_path) {
        Ok(Some(p)) => StoredDecision::Use(p),
        // Déchiffrement impossible : on n'insiste pas, on demande à l'utilisateur.
        _ => StoredDecision::PromptInstead,
    };
    let mut prompt = FallbackPrompt {
        message: identity_required(),
        password_allowed: true,
        blank_refused: false,
        hello_offered: false,
    };
    if first != FirstCheck::Hello {
        prompt.hello_offered = auth.hello_available();
    } else {
        match auth.verify(window, &message) {
            VerifyOutcome::Verified => return decrypt(vault),
            VerifyOutcome::Refused => prompt.message = hello_refused(),
            VerifyOutcome::Unavailable => {}
        }
    }
    let mut open_now = first == FirstCheck::Password;
    let mut failures = 0u32;
    loop {
        let choice =
            if std::mem::take(&mut open_now) { FallbackChoice::WindowsPassword } else { choose(&prompt) };
        match choice {
            FallbackChoice::Cancel => {
                return StoredDecision::Cancel(tr("Connexion annulée.", "Connection canceled.").into())
            }
            FallbackChoice::WithoutStored => return StoredDecision::PromptInstead,
            FallbackChoice::WindowsPassword if !prompt.password_allowed => {}
            FallbackChoice::WindowsHello if !prompt.hello_offered => {}
            FallbackChoice::WindowsHello => match auth.verify(window, &message) {
                VerifyOutcome::Verified => return decrypt(vault),
                VerifyOutcome::Refused => prompt.message = hello_refused(),
                VerifyOutcome::Unavailable => {
                    prompt.hello_offered = false;
                    prompt.message = identity_required();
                }
            },
            c @ (FallbackChoice::WindowsPassword | FallbackChoice::BlankAccount) => {
                let outcome = if c == FallbackChoice::BlankAccount {
                    auth.verify_blank_account()
                } else {
                    auth.verify_windows_password(window, &message)
                };
                match outcome {
                    // 7.1.2 : compte sans mot de passe confirmé par Windows.
                    PasswordOutcome::Valid | PasswordOutcome::BlankAccount { .. } => return decrypt(vault),
                    PasswordOutcome::Incorrect => {
                        prompt.blank_refused |= c == FallbackChoice::BlankAccount;
                        failures = failures.saturating_add(1);
                        if failures >= MAX_WINDOWS_PASSWORD_FAILURES {
                            return StoredDecision::Cancel(three_failures());
                        }
                        prompt.message = incorrect_message(MAX_WINDOWS_PASSWORD_FAILURES - failures);
                    }
                    PasswordOutcome::Cancelled => prompt.message = password_cancelled(),
                    PasswordOutcome::NoPassword => {
                        prompt.password_allowed = false;
                        prompt.message = no_password();
                    }
                    PasswordOutcome::Failed(m) => {
                        prompt.message = tr_fmt!("Vérification impossible : {m}", "Verification failed: {m}")
                    }
                }
            }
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

        // 7.1.2 (demande de l'utilisateur) : au démarrage, « Ouvrir en mode
        // verrouillé » est TOUJOURS proposé, Hello refusé compris (avant :
        // seulement Hello indisponible). Reverrouillage : toujours refusé
        // (`v711_relock_never_opens_locked_mode`, `v712_blank_account`).
        let mut l = LockScreen::default();
        l.on_hello(VerifyOutcome::Refused);
        assert!(matches!(l.state, LockState::Refused { .. }));
        assert!(l.open_locked(), "démarrage : mode verrouillé toujours proposé");
        assert_eq!(l.state, LockState::LockedMode);
        let mut l = LockScreen::default();
        l.on_hello(VerifyOutcome::Refused);
        l.on_password(PasswordOutcome::Incorrect);
        assert!(l.open_locked(), "après un échec aussi");

        let mut l = LockScreen::default();
        l.on_hello(VerifyOutcome::Unavailable);
        assert!(l.open_locked());
        assert_eq!(l.state, LockState::LockedMode);
    }

    /// 7.1.1 (audit R2-1) : au REverrouillage, Hello indisponible ne permet pas
    /// d'« ouvrir en mode verrouillé » (avant : accepté, et l'interface entière,
    /// terminaux connectés compris, revenait sans aucune vérification).
    #[test]
    fn v711_relock_never_opens_locked_mode() {
        let mut l = LockScreen::relock();
        l.on_hello(VerifyOutcome::Unavailable);
        assert!(matches!(l.state, LockState::Unavailable { .. }));
        assert!(!l.open_locked(), "reverrouillage : mode verrouillé refusé");
        assert!(matches!(l.state, LockState::Unavailable { .. }), "état inchangé");
        // Les sorties vérifiées restent possibles.
        l.on_hello(VerifyOutcome::Verified);
        assert_eq!(l.state, LockState::Unlocked);
        // Démarrage : comportement inchangé.
        let mut l = LockScreen::default();
        l.on_hello(VerifyOutcome::Unavailable);
        assert!(l.open_locked());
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

    /// 7.1.2 (demande de l'utilisateur) : compte Windows SANS mot de passe.
    /// Confirmé par Windows (`BlankAccount`) : ouvert, au démarrage comme au
    /// reverrouillage, rien n'est bloqué, conseil mémorisé ; une passphrase
    /// stockée est déchiffrée. Compte AVEC mot de passe : la plateforme rend
    /// `Incorrect` pour un champ vide, compté comme un échec (3 → sortie,
    /// aucun déchiffrement) : l'ouverture sans mot de passe y est impossible.
    /// Au reverrouillage, « Ouvrir en mode verrouillé » reste refusé.
    #[test]
    fn v712_blank_account() {
        for hello_possible in [true, false] {
            let mut l = LockScreen::default();
            l.on_hello(VerifyOutcome::Unavailable);
            assert_eq!(l.blank_account, None);
            l.on_password(PasswordOutcome::BlankAccount { hello_possible });
            assert_eq!(l.state, LockState::Unlocked);
            assert_eq!(l.blank_account, Some(hello_possible));
        }
        let mut l = LockScreen::relock();
        l.on_hello(VerifyOutcome::Unavailable);
        assert!(!l.open_locked(), "reverrouillage : mode verrouillé refusé");
        l.on_password(PasswordOutcome::BlankAccount { hello_possible: false });
        assert_eq!(l.state, LockState::Unlocked);
        // Compte avec mot de passe, champ vide : 3 échecs → sortie, jamais ouvert.
        let mut l = LockScreen::relock();
        l.on_hello(VerifyOutcome::Refused);
        for _ in 0..MAX_WINDOWS_PASSWORD_FAILURES {
            assert_ne!(l.state, LockState::Unlocked);
            l.on_password(PasswordOutcome::Incorrect);
        }
        assert_eq!(l.state, LockState::Exit);
        assert_eq!(l.blank_account, None);
        // Connexion : passphrase stockée déchiffrée après confirmation Windows.
        let d = TempDir::new("acc-blank");
        let (v, spy) = setup(&d);
        let auth = ScriptedAuthenticator::new(
            vec![VerifyOutcome::Unavailable],
            vec![PasswordOutcome::BlankAccount { hello_possible: false }],
        );
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |_| {
                FallbackChoice::WindowsPassword
            });
        assert!(matches!(r, StoredDecision::Use(ref p) if p.expose() == "pp-test"));
        assert_eq!(spy.0.load(Ordering::SeqCst), 1);
        // Compte avec mot de passe : aucun déchiffrement.
        let auth =
            ScriptedAuthenticator::new(vec![VerifyOutcome::Unavailable], vec![PasswordOutcome::Incorrect]);
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |_| {
                FallbackChoice::WindowsPassword
            });
        assert!(matches!(r, StoredDecision::Cancel(_)));
        assert_eq!(spy.0.load(Ordering::SeqCst), 1, "aucun nouveau déchiffrement");
    }

    /// 7.1.5 : réponse illisible (Hello) : message affiché, AUCUN échec compté, le mot
    /// de passe reste proposé, sur l'écran de verrouillage comme à la connexion ; les
    /// 3 essais restent entiers ensuite.
    #[test]
    fn v715_unreadable_answer_is_never_a_failure() {
        let unreadable = || PasswordOutcome::Failed("saisissez le mot de passe".into());
        for hello in [VerifyOutcome::Refused, VerifyOutcome::Unavailable] {
            let mut l = LockScreen::relock();
            l.on_hello(hello);
            for _ in 0..10 {
                l.on_password(unreadable());
                let (LockState::Refused { password_allowed, message }
                | LockState::Unavailable { password_allowed, message }) = &l.state
                else {
                    panic!("{:?}", l.state)
                };
                assert!(*password_allowed);
                assert!(message.ends_with("saisissez le mot de passe"), "{message}");
            }
            l.on_password(PasswordOutcome::Incorrect);
            l.on_password(PasswordOutcome::Incorrect);
            assert_ne!(l.state, LockState::Exit);
            l.on_password(PasswordOutcome::Valid);
            assert_eq!(l.state, LockState::Unlocked);
        }
        let d = TempDir::new("acc-unreadable");
        let (v, spy) = setup(&d);
        let mut answers = vec![unreadable(); 5];
        answers.extend([PasswordOutcome::Incorrect, PasswordOutcome::Incorrect, PasswordOutcome::Valid]);
        let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Unavailable], answers);
        let mut messages = Vec::new();
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |p| {
                assert!(p.password_allowed);
                messages.push(p.message.clone());
                FallbackChoice::WindowsPassword
            });
        assert!(matches!(r, StoredDecision::Use(_)), "{r:?}");
        assert_eq!(messages.len(), 8);
        assert!(messages[1..6].iter().all(|m| m.ends_with("saisissez le mot de passe")));
        assert_eq!(spy.0.load(Ordering::SeqCst), 1);
    }

    /// 7.1.5 (demande de l'utilisateur) : mot de passe Windows d'abord : la boîte
    /// s'ouvre sans dialogue ni Hello ; Hello reste un secours, jamais lancé d'office.
    #[test]
    fn v715_password_first_connection() {
        type Calls = Vec<&'static str>;
        let d = TempDir::new("acc-password-first");
        let (v, spy) = setup(&d);
        let run_first = |first: FirstCheck,
                         hello: VerifyOutcome,
                         answers: Vec<PasswordOutcome>,
                         choices: Vec<FallbackChoice>| {
            let auth = ScriptedAuthenticator::new(vec![hello], answers);
            let mut choices = choices.into_iter();
            let mut offered = Vec::new();
            let r = obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", first, &mut |p| {
                offered.push(p.hello_offered);
                choices.next().unwrap()
            });
            let calls: Calls = auth.calls.lock().unwrap().clone();
            (matches!(r, StoredDecision::Use(_)), calls, offered)
        };
        let run = |hello, answers, choices| run_first(FirstCheck::Password, hello, answers, choices);
        use FallbackChoice::{Cancel, WindowsHello, WindowsPassword};
        use PasswordOutcome::{Cancelled, Incorrect, Valid};
        // Bon mot de passe : une seule boîte, aucun dialogue, Hello jamais demandé.
        assert_eq!(run(VerifyOutcome::Verified, vec![Valid], vec![]), (true, vec!["password"], vec![]));
        assert_eq!(spy.0.load(Ordering::SeqCst), 1);
        // Boîte annulée, puis Hello choisi.
        assert_eq!(
            run(VerifyOutcome::Verified, vec![Cancelled], vec![WindowsHello]),
            (true, vec!["password", "verify"], vec![true])
        );
        assert_eq!(spy.0.load(Ordering::SeqCst), 2);
        // Hello refusé, puis annulation : rien de déchiffré.
        assert_eq!(
            run(VerifyOutcome::Refused, vec![Cancelled], vec![WindowsHello, Cancel]),
            (false, vec!["password", "verify"], vec![true, true])
        );
        // Hello absent : jamais proposé, et refusé même s'il était choisi.
        assert_eq!(
            run(VerifyOutcome::Unavailable, vec![Cancelled], vec![WindowsHello, Cancel]),
            (false, vec!["password"], vec![false, false])
        );
        // 3 erreurs : arrêt ; la première boîte compte, passer par Hello ne remet rien à zéro.
        assert_eq!(
            run(
                VerifyOutcome::Refused,
                vec![Incorrect],
                vec![WindowsPassword, WindowsHello, WindowsPassword]
            ),
            (false, vec!["password", "password", "verify", "password"], vec![true; 3])
        );
        // Frappe en cours : rien ne s'ouvre avant un choix dans le dialogue.
        let ask =
            |choices| run_first(FirstCheck::AskThenPassword, VerifyOutcome::Verified, vec![Valid], choices);
        assert_eq!(ask(vec![Cancel]), (false, vec![], vec![true]));
        assert_eq!(spy.0.load(Ordering::SeqCst), 2, "aucun déchiffrement sans vérification");
        assert_eq!(ask(vec![WindowsPassword]), (true, vec!["password"], vec![true]));
    }

    /// 7.1.5 : écran de verrouillage, mot de passe d'abord : boîte annulée → Hello
    /// proposé seulement s'il existe sur l'appareil.
    #[test]
    fn v715_password_first_lock_screen() {
        let mut l = LockScreen::default();
        l.on_password(PasswordOutcome::Cancelled);
        assert!(matches!(l.state, LockState::Refused { password_allowed: true, .. }));
        l.on_hello(VerifyOutcome::Verified);
        assert_eq!(l.state, LockState::Unlocked);
        let mut l = LockScreen::default();
        l.set_hello_absent();
        l.on_password(PasswordOutcome::Cancelled);
        assert!(matches!(l.state, LockState::Unavailable { password_allowed: true, .. }));
    }

    /// Audit 7.1.3 Rb-1 : à la connexion, [Déverrouiller] refusé par Windows (le
    /// compte a désormais un mot de passe, état retenu périmé) : le dialogue suivant
    /// le sait (`blank_refused`) et peut proposer [Mot de passe Windows] ; avant,
    /// seul [Déverrouiller] restait proposé (3 refus de Windows à chaque connexion).
    #[test]
    fn audit713_blank_refused_then_windows_password() {
        let d = TempDir::new("acc-blank-refused");
        let (v, _spy) = setup(&d);
        let auth = ScriptedAuthenticator::new(
            vec![VerifyOutcome::Unavailable],
            vec![PasswordOutcome::Incorrect, PasswordOutcome::Valid],
        );
        let mut seen = Vec::new();
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |p| {
                seen.push(p.blank_refused);
                if p.blank_refused {
                    FallbackChoice::WindowsPassword
                } else {
                    FallbackChoice::BlankAccount
                }
            });
        assert!(matches!(r, StoredDecision::Use(_)), "{r:?}");
        assert_eq!(seen, vec![false, true], "refus de [Déverrouiller] signalé au dialogue suivant");
        assert_eq!(auth.calls.lock().unwrap().clone(), vec!["verify", "blank", "password"]);
        // Mot de passe Windows refusé : n'est PAS un refus de [Déverrouiller].
        let auth = ScriptedAuthenticator::new(
            vec![VerifyOutcome::Unavailable],
            vec![PasswordOutcome::Incorrect, PasswordOutcome::Cancelled],
        );
        let mut seen = Vec::new();
        let _ =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |p| {
                seen.push(p.blank_refused);
                if seen.len() > 1 {
                    FallbackChoice::Cancel
                } else {
                    FallbackChoice::WindowsPassword
                }
            });
        assert_eq!(seen, vec![false, false]);
    }

    /// 7.1.2 (demande de l'utilisateur) : compte sans mot de passe → bouton
    /// [Déverrouiller] (aucune saisie) ; Hello absent → jamais nommé. (1)
    /// Vérification d'office une seule fois, Hello inutilisable et état inconnu
    /// seulement ; (2) un refus SANS saisie prouve un mot de passe, une saisie
    /// refusée non ; (3) reverrouillage sans Hello : les échecs restent dans
    /// l'état « indisponible » (aucun bouton Hello) ; (4) connexion : le choix
    /// [Déverrouiller] n'ouvre pas la boîte du mot de passe, un compte qui a un
    /// mot de passe y est refusé et compté ; (5) aucun texte « Hello » quand il
    /// est inutilisable.
    #[test]
    fn v712_unlock_button_and_hello_absent() {
        // (1)
        assert!(should_probe_blank(true, None, false));
        assert!(!should_probe_blank(false, None, false), "Hello présent : jamais");
        assert!(!should_probe_blank(true, Some(false), false), "état connu : jamais");
        assert!(!should_probe_blank(true, Some(true), false));
        assert!(!should_probe_blank(true, None, true), "déjà essayé : jamais");
        // (2)
        let blank = PasswordOutcome::BlankAccount { hello_possible: false };
        assert_eq!(blank_state_after(&blank, true), Some(true));
        assert_eq!(blank_state_after(&blank, false), Some(true));
        assert_eq!(blank_state_after(&PasswordOutcome::Incorrect, true), Some(false));
        assert_eq!(blank_state_after(&PasswordOutcome::Incorrect, false), None);
        assert_eq!(blank_state_after(&PasswordOutcome::Valid, false), Some(false));
        assert_eq!(blank_state_after(&PasswordOutcome::Failed("x".into()), true), None);
        assert_eq!(blank_state_after(&PasswordOutcome::Cancelled, false), None);
        // (3)
        let mut l = LockScreen::relock_without_hello();
        l.on_password(PasswordOutcome::Incorrect);
        assert!(matches!(l.state, LockState::Unavailable { .. }), "{:?}", l.state);
        assert!(!l.open_locked(), "reverrouillage : mode verrouillé refusé");
        l.on_password(blank.clone());
        assert_eq!(l.state, LockState::Unlocked);
        let mut l = LockScreen::relock();
        l.on_password(PasswordOutcome::Incorrect);
        assert!(matches!(l.state, LockState::Refused { .. }), "Hello présent : inchangé");
        // (4)
        let d = TempDir::new("acc-unlock");
        let (v, spy) = setup(&d);
        let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Unavailable], vec![blank]);
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |_| {
                FallbackChoice::BlankAccount
            });
        assert!(matches!(r, StoredDecision::Use(_)));
        assert_eq!(auth.calls.lock().unwrap().clone(), vec!["verify", "blank"]);
        let auth =
            ScriptedAuthenticator::new(vec![VerifyOutcome::Unavailable], vec![PasswordOutcome::Incorrect]);
        let mut shown = 0;
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |_| {
                shown += 1;
                FallbackChoice::BlankAccount
            });
        assert!(matches!(r, StoredDecision::Cancel(_)));
        assert_eq!(shown, 3, "3 échecs comptés");
        assert_eq!(spy.0.load(Ordering::SeqCst), 1, "un seul déchiffrement (le premier)");
        // (5)
        use crate::display::{set_thread_override, Lang, LangPref, Prefs};
        for (pref, lang) in [(LangPref::Fr, Lang::Fr), (LangPref::EnUs, Lang::EnUs)] {
            set_thread_override(Some(Prefs { lang: pref, ..Prefs::default() }.resolve(lang)));
            let mut l = LockScreen::default();
            l.on_hello(VerifyOutcome::Unavailable);
            let LockState::Unavailable { message, .. } = &l.state else { panic!("{:?}", l.state) };
            assert!(!message.contains("Hello"), "{message}");
            let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Unavailable], vec![]);
            let mut seen = String::new();
            let _ = obtain_stored_passphrase(
                &auth,
                &v,
                "C:/h/.ssh/k",
                None,
                "srv",
                FirstCheck::Hello,
                &mut |p| {
                    seen.clone_from(&p.message);
                    FallbackChoice::Cancel
                },
            );
            assert!(!seen.is_empty() && !seen.contains("Hello"), "{seen}");
        }
        set_thread_override(None);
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
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |_| {
                FallbackChoice::Cancel
            });
        assert!(matches!(r, StoredDecision::Use(ref p) if p.expose() == "pp-test"));
        assert_eq!(spy.0.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn connection_refused_dialog_three_failures_cancelled_no_access() {
        let d = TempDir::new("acc2");
        let (v, spy) = setup(&d);
        let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Refused], vec![PasswordOutcome::Incorrect]);
        let mut shown = 0;
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |_| {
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
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |_| {
                FallbackChoice::WithoutStored
            });
        assert!(matches!(r, StoredDecision::PromptInstead));
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |_| {
                FallbackChoice::Cancel
            });
        assert!(matches!(r, StoredDecision::Cancel(_)));
        assert_eq!(spy.0.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn locked_mode_or_absent_secret_never_verifies() {
        let d = TempDir::new("acc4");
        let (mut v, spy) = setup(&d);
        let auth = ScriptedAuthenticator::new(vec![VerifyOutcome::Verified], vec![]);
        let r = obtain_stored_passphrase(
            &auth,
            &v,
            "C:/h/.ssh/autre",
            None,
            "srv",
            FirstCheck::Hello,
            &mut |_| FallbackChoice::Cancel,
        );
        assert!(matches!(r, StoredDecision::PromptInstead));
        v.lock();
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |_| {
                FallbackChoice::Cancel
            });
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
        let r =
            obtain_stored_passphrase(&auth, &v, "C:/h/.ssh/k", None, "srv", FirstCheck::Hello, &mut |_| {
                FallbackChoice::WindowsPassword
            });
        assert!(matches!(r, StoredDecision::Use(_)));
    }

    /// Hello facultatif (2026-12-12) : défaut = à chaque connexion ; délai de
    /// grâce respecté à la seconde près ; aucune vérification depuis le dernier
    /// verrouillage → TOUJOURS exigée, même interrupteur coupé ; délai hors
    /// liste (fichier modifié à la main) → 0, jamais un délai plus long.
    #[test]
    fn hello_policy_must_verify() {
        use std::time::Duration;
        let min = |m: u64| Duration::from_secs(m * 60);
        let d = HelloPolicy::default();
        assert_eq!(d, HelloPolicy { each_connection: true, grace_min: 0 });
        for since in [None, Some(Duration::ZERO), Some(min(1)), Some(min(10_000))] {
            assert!(d.must_verify(since), "défaut : {since:?}");
        }
        let g15 = HelloPolicy { each_connection: true, grace_min: 15 };
        assert!(!g15.must_verify(Some(Duration::ZERO)));
        assert!(!g15.must_verify(Some(min(15) - Duration::from_secs(1))));
        assert!(g15.must_verify(Some(min(15))));
        assert!(g15.must_verify(Some(Duration::MAX)));
        assert!(g15.must_verify(None), "verrouillé depuis : exigée");
        let off = HelloPolicy { each_connection: false, grace_min: 0 };
        assert!(!off.must_verify(Some(Duration::MAX)));
        assert!(off.must_verify(None), "interrupteur coupé mais aucune vérification : exigée");
        for bad in [1, 7, 59, 61, 240, u32::MAX] {
            let p = HelloPolicy { each_connection: true, grace_min: bad };
            assert!(p.must_verify(Some(Duration::ZERO)), "délai hors liste {bad} → 0");
        }
    }

    /// Sans vérification : déchiffre seulement un secret disponible ; coffre
    /// fermé (verrouillé, mode verrouillé) ou clé inconnue → invite, aucun
    /// déchiffrement.
    #[test]
    fn unverified_only_when_vault_open() {
        let d = TempDir::new("acc-unverified");
        let (mut v, spy) = setup(&d);
        let StoredDecision::Use(p) = stored_passphrase_unverified(&v, "C:/h/.ssh/k") else {
            panic!("déchiffrement attendu")
        };
        assert_eq!(p.expose(), "pp-test");
        assert_eq!(spy.0.load(Ordering::SeqCst), 1);
        assert!(matches!(stored_passphrase_unverified(&v, "C:/h/.ssh/autre"), StoredDecision::PromptInstead));
        v.lock();
        assert!(matches!(stored_passphrase_unverified(&v, "C:/h/.ssh/k"), StoredDecision::PromptInstead));
        assert_eq!(spy.0.load(Ordering::SeqCst), 1, "coffre fermé : aucun déchiffrement");
    }

    /// V5.2 D : textes de `core` (périmètre configuration, données, accès) en
    /// anglais quand la langue du fil est l'anglais ; français inchangé sinon.
    #[test]
    fn texts_follow_thread_language() {
        use crate::display::{set_thread_override, Lang, LangPref, Prefs};
        use crate::ssh_config::{ConfigError, ConfigFile, SessionInput};
        let en = Prefs { lang: LangPref::EnUs, ..Prefs::default() }.resolve(Lang::EnUs);
        set_thread_override(Some(en));

        let mut s = LockScreen::default();
        s.on_hello(VerifyOutcome::Unavailable);
        s.on_password(PasswordOutcome::Incorrect);
        let LockState::Unavailable { message, .. } = &s.state else { panic!("{:?}", s.state) };
        assert_eq!(message, "Incorrect Windows name or password (2 tries left).");
        assert_eq!(
            ConfigError::UnknownSession("web".into()).to_string(),
            "session “web” not found or not editable from the application"
        );
        let input = SessionInput {
            alias: String::new(),
            host_name: "h".into(),
            port: 0,
            user: None,
            identity_file: None,
        };
        let errs = ConfigFile::new().validate(&input, None).unwrap_err();
        assert!(errs.iter().any(|e| e.message == "The alias is required."), "{errs:?}");
        assert!(errs.iter().any(|e| e.message == "The port must be between 1 and 65535."), "{errs:?}");
        assert_eq!(crate::localpath::PathRefused::Network.to_string(), "network path refused");
        assert_eq!(VaultError::Locked.to_string(), "vault locked: stored passphrases unavailable");
        assert_eq!(StoreError::Unprotect("x".into()).to_string(), "decryption failed: x");
        assert_eq!(
            crate::backup::generic_error(),
            "Backup unreadable: wrong password, altered file or unknown format."
        );
        assert_eq!(crate::actions::summary("a", None, "", true), "“a”: no exit code (output truncated)");
        assert_eq!(crate::meta::clean_tag("").unwrap_err(), "empty tag");
        assert_eq!(
            crate::dropfiles::gate(true, false, true).unwrap_err(),
            "Drop ignored: close the open window first."
        );

        // Retour au français : texte source identique.
        set_thread_override(None);
        assert_eq!(crate::localpath::PathRefused::Network.to_string(), "chemin réseau refusé");
        assert_eq!(
            ConfigError::UnknownSession("web".into()).to_string(),
            "session « web » introuvable ou non modifiable depuis l'application"
        );
    }
}
