//! Vérification d'identité : Windows Hello (`UserConsentVerifier`, rattaché
//! à la fenêtre par l'interop) et mot de passe Windows (`CredUI` +
//! `LogonUserW`, jamais stocké, effacé de la mémoire).
//!
//! Toutes les fonctions sont BLOQUANTES : à appeler hors du thread UI.

use std::ffi::c_void;

use sshclient_core::display::tr;
use sshclient_core::ports::{Authenticator, PasswordOutcome, VerifyOutcome, WindowId};
use sshclient_core::tr_fmt;
use sshclient_core::winaccount::{logon_name, Current};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Security::Credentials::UI::{
    UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE, HWND};
use windows::Win32::Security::Credentials::{
    CredIsMarshaledCredentialW, CredIsProtectedW, CredPackAuthenticationBufferW,
    CredUIPromptForWindowsCredentialsW, CredUnPackAuthenticationBufferW, CredUnprotected, CREDUIWIN_GENERIC,
    CREDUI_INFOW, CRED_PACK_FLAGS, CRED_PACK_PROTECTED_CREDENTIALS, CRED_PROTECTION_TYPE,
};
use windows::Win32::Security::{
    EqualSid, GetTokenInformation, LogonUserW, LookupAccountSidW, TokenUser, LOGON32_LOGON_INTERACTIVE,
    LOGON32_PROVIDER_DEFAULT, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::SystemInformation::{ComputerNameNetBIOS, GetComputerNameExW};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::WinRT::{IUserConsentVerifierInterop, RoInitialize, RO_INIT_MULTITHREADED};
use windows_future::IAsyncOperation;
use zeroize::{Zeroize, Zeroizing};

/// Taille des tampons de CredUnPackAuthenticationBuffer (caractères).
const CRED_BUF: usize = 514;

#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsAuthenticator;

fn init_winrt() {
    // SAFETY: initialisation du thread courant ; un échec (déjà initialisé dans
    // un autre mode) n'empêche pas les appels suivants, ignoré volontairement.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
}

fn hwnd(w: Option<WindowId>) -> Option<HWND> {
    w.filter(|v| *v != 0).map(|v| HWND(v as *mut c_void))
}

/// UTF-16 terminé par NUL. Place réservée d'avance : aucune copie laissée en mémoire
/// par une réallocation (le texte peut être secret, voir `logon`).
fn wide(s: &str) -> Vec<u16> {
    let mut v = Vec::with_capacity(s.len().saturating_add(1));
    v.extend(s.encode_utf16());
    v.push(0);
    v
}

/// Activation des fabriques WinRT de Windows Hello, SANS aucune invite
/// (vérification que leurs DLL se chargent, V3 B3). `Ok` quelle que soit la
/// disponibilité de Hello sur la machine.
pub fn hello_activation_check() -> Result<(), String> {
    init_winrt();
    UserConsentVerifier::CheckAvailabilityAsync()
        .and_then(|op| op.join())
        .map_err(|e| tr_fmt!("UserConsentVerifier : {e}", "UserConsentVerifier: {e}"))?;
    windows::core::factory::<UserConsentVerifier, IUserConsentVerifierInterop>()
        .map_err(|e| tr_fmt!("IUserConsentVerifierInterop : {e}", "IUserConsentVerifierInterop: {e}"))?;
    Ok(())
}

/// Windows Hello. Préfère l'interop rattachée à la fenêtre ; repli sur
/// `RequestVerificationAsync` si l'interop échoue.
pub fn hello(window: Option<WindowId>, message: &str) -> VerifyOutcome {
    init_winrt();
    let avail = UserConsentVerifier::CheckAvailabilityAsync().and_then(|op| op.join());
    match avail {
        Ok(UserConsentVerifierAvailability::Available) => {}
        Ok(UserConsentVerifierAvailability::DeviceBusy) => return VerifyOutcome::Refused,
        _ => return VerifyOutcome::Unavailable,
    }
    let msg = HSTRING::from(message);
    let via_window = || -> windows::core::Result<IAsyncOperation<UserConsentVerificationResult>> {
        let h = hwnd(window).ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))?;
        let interop = windows::core::factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
        // SAFETY: HWND de la fenêtre principale (vivante) ; HSTRING valide.
        unsafe { interop.RequestVerificationForWindowAsync(h, &msg) }
    };
    let op = via_window().or_else(|_| UserConsentVerifier::RequestVerificationAsync(&msg));
    match op.and_then(|o| o.join()) {
        Ok(UserConsentVerificationResult::Verified) => VerifyOutcome::Verified,
        Ok(
            UserConsentVerificationResult::DeviceNotPresent
            | UserConsentVerificationResult::NotConfiguredForUser
            | UserConsentVerificationResult::DisabledByPolicy,
        ) => VerifyOutcome::Unavailable,
        Ok(_) => VerifyOutcome::Refused,
        Err(_) => VerifyOutcome::Unavailable,
    }
}

/// SID de l'utilisateur d'un jeton : tampon (aligné) contenant TOKEN_USER. Le
/// pointeur `User.Sid` désigne l'INTÉRIEUR de ce tampon : il ne doit jamais être
/// recopié (V2 : la V1 en renvoyait une copie, pointeur pendant).
pub(crate) fn token_user(token: HANDLE) -> Option<Vec<u64>> {
    let mut len = 0u32;
    // SAFETY: premier appel pour connaître la taille (échec attendu).
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut len) };
    let n = usize::try_from(len).ok().filter(|n| *n > 0 && *n < 4096)?;
    // Tampon aligné sur 8 octets pour TOKEN_USER.
    let mut buf = vec![0u64; n.div_ceil(8)];
    // SAFETY: tampon de `len` octets au moins, aligné.
    unsafe { GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), len, &mut len) }.ok()?;
    Some(buf)
}

/// Le jeton appartient-il à l'utilisateur du processus courant ?
fn same_user(token: HANDLE) -> bool {
    let mut own = HANDLE::default();
    // SAFETY: pseudo-handle du processus courant ; `own` fermé ci-dessous.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut own) }.is_err() {
        return false;
    }
    let a = token_user(own);
    let b = token_user(token);
    // SAFETY: handle ouvert ci-dessus, fermé une fois.
    let _ = unsafe { CloseHandle(own) };
    match (a, b) {
        (Some(mut a), Some(mut b)) => {
            let sa = a.as_mut_ptr().cast::<TOKEN_USER>();
            let sb = b.as_mut_ptr().cast::<TOKEN_USER>();
            // SAFETY: tampons remplis par GetTokenInformation(TokenUser) ; les
            // SID pointés vivent dans ces tampons pendant la comparaison.
            unsafe { EqualSid((*sa).User.Sid, (*sb).User.Sid) }.is_ok()
        }
        _ => false,
    }
}

/// V7 (audit) : légende de la boîte CredUI = nom AFFICHÉ (avant V7 : le nom
/// interne « SshClient », incohérent avec le titre de la fenêtre et Hello).
pub const CREDUI_CAPTION: &str = "Sentier";

/// Tampon rendu par CredUI (identifiants en clair) : effacé puis libéré à la
/// destruction, donc sur TOUS les chemins.
struct AuthBlob {
    ptr: *mut c_void,
    len: u32,
}

impl Drop for AuthBlob {
    fn drop(&mut self) {
        if self.ptr.is_null() {
            return;
        }
        if let Ok(n) = usize::try_from(self.len) {
            // SAFETY: zone de `len` octets allouée par CredUI, exclusive ici.
            unsafe { std::slice::from_raw_parts_mut(self.ptr.cast::<u8>(), n) }.zeroize();
        }
        // SAFETY: allocation CoTaskMem de CredUI, libérée une seule fois.
        unsafe { CoTaskMemFree(Some(self.ptr.cast_const())) };
    }
}

/// Texte d'un tampon terminé par NUL (sans le NUL). Place réservée d'avance (3 octets
/// UTF-8 au plus par unité) : aucune réallocation, donc aucune copie non effacée.
fn text(b: &[u16]) -> String {
    let mut s = String::with_capacity(b.len().saturating_mul(3));
    let units = b.iter().copied().take_while(|c| *c != 0);
    s.extend(char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
    s
}

/// Tampon de caractères effacé à la destruction. Sur le TAS : le rendre par valeur ne
/// déplace que le pointeur (un tableau laisserait une copie non effacée sur la pile).
type SecretBuf = Zeroizing<Vec<u16>>;

fn secret_buf() -> SecretBuf {
    Zeroizing::new(vec![0u16; CRED_BUF])
}

/// Nom (`DOMAINE\nom` si le domaine est à part) et mot de passe en clair d'un tampon
/// d'identifiants ; `None` : pas de mot de passe lisible (Hello), ou certificat de carte
/// à puce (Windows le rend sous forme codée, avec le code PIN à la place du mot de passe).
///
/// `CREDUIWIN_GENERIC` promet du texte clair : lecture directe. Si le mot de passe
/// ressort encore chiffré, seconde lecture qui le déchiffre : un texte chiffré n'est
/// jamais essayé (il compterait comme une erreur de mot de passe).
fn unpack(blob: &AuthBlob) -> Option<(Zeroizing<String>, SecretBuf)> {
    let cap = u32::try_from(CRED_BUF).unwrap_or(0);
    for flags in [CRED_PACK_FLAGS(0), CRED_PACK_PROTECTED_CREDENTIALS] {
        let mut user = secret_buf();
        let mut domain = secret_buf();
        let mut pass = secret_buf();
        let (mut ul, mut dl, mut pl) = (cap, cap, cap);
        // SAFETY: tampon d'entrée de `len` octets vivant pendant l'appel ; tampons
        // locaux de `CRED_BUF` caractères annoncés via les longueurs.
        let r = unsafe {
            CredUnPackAuthenticationBufferW(
                flags,
                blob.ptr,
                blob.len,
                Some(PWSTR(user.as_mut_ptr())),
                &mut ul,
                Some(PWSTR(domain.as_mut_ptr())),
                Some(&mut dl),
                Some(PWSTR(pass.as_mut_ptr())),
                &mut pl,
            )
        };
        if r.is_ok() && !is_protected(&pass) {
            if is_marshaled(&user) {
                return None;
            }
            let (user, domain) = (Zeroizing::new(text(&user)), Zeroizing::new(text(&domain)));
            let name = if domain.is_empty() { user } else { Zeroizing::new([&domain, "\\", &user].concat()) };
            return Some((name, pass));
        }
    }
    None
}

/// Le mot de passe rendu est-il encore chiffré (`CredProtect`) ?
fn is_protected(pass: &SecretBuf) -> bool {
    let mut kind = CRED_PROTECTION_TYPE::default();
    // SAFETY: chaîne terminée par NUL (tampon initialisé à zéro, rempli par Windows).
    let r = unsafe { CredIsProtectedW(PCWSTR(pass.as_ptr()), &mut kind) };
    r.is_ok() && kind != CredUnprotected
}

/// Le nom rendu est-il un certificat codé (`CredMarshalCredentialW`) ?
fn is_marshaled(user: &SecretBuf) -> bool {
    // SAFETY: chaîne terminée par NUL (tampon initialisé à zéro, rempli par Windows).
    unsafe { CredIsMarshaledCredentialW(PCWSTR(user.as_ptr())) }.as_bool()
}

/// Tampon d'entrée de CredUI : nom du compte courant, sans mot de passe. `None` :
/// champ vide (préremplissage facultatif).
fn prefill(user: &str, domain: &str) -> Option<Vec<u8>> {
    let name = wide(&format!("{domain}\\{user}"));
    let empty = [0u16; 1];
    let (name, empty) = (PCWSTR(name.as_ptr()), PCWSTR(empty.as_ptr()));
    let mut len = 0u32;
    // SAFETY: premier appel sans tampon, pour connaître la taille (échec attendu).
    let _ = unsafe { CredPackAuthenticationBufferW(CRED_PACK_FLAGS(0), name, empty, None, &mut len) };
    let mut buf = vec![0u8; usize::try_from(len).ok().filter(|n| *n > 0 && *n < 64 * 1024)?];
    // SAFETY: chaînes terminées par NUL ; tampon de `len` octets.
    unsafe {
        CredPackAuthenticationBufferW(CRED_PACK_FLAGS(0), name, empty, Some(buf.as_mut_ptr()), &mut len)
    }
    .ok()?;
    Some(buf)
}

/// Saisie (CredUI) et validation du mot de passe Windows.
///
/// 7.1.5 : `CREDUIWIN_GENERIC`, un nom et un mot de passe seulement. Avant
/// (`CREDUIWIN_ENUMERATE_CURRENT_USER`), Windows proposait aussi le code PIN, le
/// visage et l'empreinte, dont la réponse ne contient aucun mot de passe : la
/// vérification échouait à chaque essai.
pub fn windows_password(window: Option<WindowId>, message: &str) -> PasswordOutcome {
    let Some((user, domain)) = current_account() else { return account_not_found() };
    let current = Current { user: &user, domain: &domain, local: local_domain(&domain) };
    let caption = wide(CREDUI_CAPTION);
    let mut prompt = tr_fmt!(
        "Saisissez votre mot de passe Windows, pas le code PIN : {message}",
        "Enter your Windows password, not the PIN: {message}"
    );
    if current.may_use_email() {
        prompt.push_str(tr(
            "\nCompte Microsoft, professionnel ou scolaire : si le nom proposé est refusé, remplacez-le par l'adresse e-mail.",
            "\nMicrosoft, work or school account: if the suggested name is refused, replace it with the email address.",
        ));
    }
    let prompt = wide(&prompt);
    let info = CREDUI_INFOW {
        cbSize: u32::try_from(std::mem::size_of::<CREDUI_INFOW>()).unwrap_or(0),
        hwndParent: hwnd(window).unwrap_or_default(),
        pszMessageText: PCWSTR(prompt.as_ptr()),
        pszCaptionText: PCWSTR(caption.as_ptr()),
        hbmBanner: Default::default(),
    };
    let input = prefill(&user, &domain);
    let mut package = 0u32;
    let mut out = AuthBlob { ptr: std::ptr::null_mut(), len: 0 };
    // SAFETY: structures, chaînes et tampon d'entrée locaux vivants pendant l'appel ;
    // le tampon de sortie appartient ensuite à `out`, qui l'efface et le libère.
    let r = unsafe {
        CredUIPromptForWindowsCredentialsW(
            Some(&info),
            0,
            &mut package,
            input.as_ref().map(|b| b.as_ptr().cast()),
            input.as_ref().and_then(|b| u32::try_from(b.len()).ok()).unwrap_or(0),
            &mut out.ptr,
            &mut out.len,
            None,
            CREDUIWIN_GENERIC,
        )
    };
    if r == ERROR_CANCELLED.0 {
        return PasswordOutcome::Cancelled;
    }
    if r != 0 || out.ptr.is_null() {
        return PasswordOutcome::Failed(tr_fmt!(
            "boîte de saisie indisponible (code {r})",
            "password dialog unavailable (code {r})"
        ));
    }
    let Some((name, pass)) = unpack(&out) else {
        return PasswordOutcome::Failed(
            tr(
                "Windows n'a pas renvoyé de mot de passe. Réessayez et saisissez le mot de passe du compte, pas le code PIN, le visage ni l'empreinte.",
                "Windows did not return a password. Try again and enter the account password, not the PIN, face or fingerprint.",
            )
            .into(),
        );
    };
    drop(out);
    if pass.first().copied().unwrap_or(0) == 0 {
        // 7.1.2 : champ vide : Windows dit si le compte COURANT n'a vraiment
        // pas de mot de passe (le nom saisi dans la boîte est ignoré).
        return blank_account();
    }
    let Some((user, domain)) = logon_name(&name, &current) else {
        return PasswordOutcome::Failed(
            tr(
                "ce nom n'est pas celui du compte Windows ouvert ; gardez le nom proposé.",
                "this name is not the current Windows account; keep the suggested name.",
            )
            .into(),
        );
    };
    match logon(user, domain, &pass) {
        // 1327 après une saisie NON vide : restriction du compte (stratégie, horaires),
        // jamais la preuve d'un compte sans mot de passe.
        PasswordOutcome::NoPassword => PasswordOutcome::Failed(
            tr(
                "ouverture de session Windows restreinte pour ce compte (code 1327)",
                "Windows sign-in restricted for this account (code 1327)",
            )
            .into(),
        ),
        other => other,
    }
}

fn account_not_found() -> PasswordOutcome {
    PasswordOutcome::Failed(
        tr("compte Windows courant introuvable", "current Windows account not found").into(),
    )
}

/// 7.1.5 : Hello utilisable (ou occupé), sans invite ; mêmes états que `hello`.
fn hello_available() -> bool {
    init_winrt();
    matches!(
        UserConsentVerifier::CheckAvailabilityAsync().and_then(|op| op.join()),
        Ok(UserConsentVerifierAvailability::Available | UserConsentVerifierAvailability::DeviceBusy)
    )
}

/// 7.1.2 : Windows Hello configurable sur cet appareil (conseil seulement :
/// présent mais pas encore configuré pour ce compte, ou déjà disponible).
fn hello_possible() -> bool {
    init_winrt();
    matches!(
        UserConsentVerifier::CheckAvailabilityAsync().and_then(|op| op.join()),
        Ok(UserConsentVerifierAvailability::Available
            | UserConsentVerifierAvailability::NotConfiguredForUser
            | UserConsentVerifierAvailability::DeviceBusy)
    )
}

/// Nom et domaine du compte du jeton du processus (jamais un nom saisi).
fn current_account() -> Option<(String, String)> {
    let mut token = HANDLE::default();
    // SAFETY: pseudo-handle du processus courant ; `token` fermé ci-dessous.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.ok()?;
    let buf = token_user(token);
    // SAFETY: handle ouvert ci-dessus, fermé une seule fois.
    let _ = unsafe { CloseHandle(token) };
    let mut buf = buf?;
    let mut user = [0u16; CRED_BUF];
    let mut domain = [0u16; CRED_BUF];
    // Place pour le NUL final, gardé dans les tampons.
    let cap = u32::try_from(CRED_BUF.saturating_sub(1)).unwrap_or(0);
    let (mut ul, mut dl) = (cap, cap);
    let mut kind = SID_NAME_USE::default();
    let tu = buf.as_mut_ptr().cast::<TOKEN_USER>();
    // SAFETY: tampon rempli par GetTokenInformation(TokenUser), vivant pendant
    // l'appel ; tampons de sortie de `cap` caractères annoncés.
    let r = unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            (*tu).User.Sid,
            Some(PWSTR(user.as_mut_ptr())),
            &mut ul,
            Some(PWSTR(domain.as_mut_ptr())),
            &mut dl,
            &mut kind,
        )
    };
    let user = text(&user);
    (r.is_ok() && !user.is_empty()).then(|| (user, text(&domain)))
}

/// Le domaine est-il CE poste (compte local) ?
fn local_domain(domain: &str) -> bool {
    let mut name = [0u16; 64];
    let mut n = 63u32;
    // SAFETY: tampon local de 64 caractères, taille annoncée sans le NUL.
    if unsafe { GetComputerNameExW(ComputerNameNetBIOS, Some(PWSTR(name.as_mut_ptr())), &mut n) }.is_err() {
        return false;
    }
    let host = text(&name);
    !host.is_empty() && host.eq_ignore_ascii_case(domain)
}

/// 7.1.2 : le compte Windows COURANT a-t-il un mot de passe VIDE ? Seul
/// Windows en décide : `LogonUserW` avec un mot de passe vide. Réussite (même
/// utilisateur) ou 1327 (« mot de passe vide limité à la console », renvoyé
/// seulement APRÈS un mot de passe vide exact) → `BlankAccount`. Compte LOCAL
/// seulement : un compte de domaine (ou Entra ID) n'est JAMAIS essayé (aucune
/// erreur comptée sur le contrôleur de domaine ; 1327 y a d'autres causes).
/// Un compte local qui a un mot de passe → `Incorrect` (Windows compte cet
/// essai comme une erreur de mot de passe).
fn blank_account() -> PasswordOutcome {
    let Some((user, domain)) = current_account() else { return account_not_found() };
    if !local_domain(&domain) {
        return PasswordOutcome::Failed(
            tr("compte de domaine : saisissez votre mot de passe", "domain account: enter your password")
                .into(),
        );
    }
    match logon(&user, Some(&domain), &secret_buf()) {
        PasswordOutcome::Valid | PasswordOutcome::NoPassword => {
            PasswordOutcome::BlankAccount { hello_possible: hello_possible() }
        }
        other => other,
    }
}

/// Un seul essai `LogonUserW` ; le jeton doit être celui de l'utilisateur courant.
fn logon(user: &str, domain: Option<&str>, pass: &SecretBuf) -> PasswordOutcome {
    // Le nom saisi peut être un mot de passe tapé au mauvais endroit : effacé aussi.
    let user = Zeroizing::new(wide(user));
    let domain = domain.map(|d| Zeroizing::new(wide(d)));
    let (user_ptr, domain_ptr) =
        (PCWSTR(user.as_ptr()), domain.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())));
    let mut token = HANDLE::default();
    // SAFETY: chaînes terminées par NUL dans des tampons locaux vivants ; le
    // jeton éventuel est fermé immédiatement.
    let r = unsafe {
        LogonUserW(
            user_ptr,
            domain_ptr,
            PCWSTR(pass.as_ptr()),
            LOGON32_LOGON_INTERACTIVE,
            LOGON32_PROVIDER_DEFAULT,
            &mut token,
        )
    };
    match r {
        Ok(()) => {
            let same = same_user(token);
            // SAFETY: jeton ouvert par LogonUserW, fermé une seule fois.
            let _ = unsafe { CloseHandle(token) };
            if same {
                PasswordOutcome::Valid
            } else {
                PasswordOutcome::Failed(
                    tr(
                        "ces identifiants ne sont pas ceux du compte Windows courant",
                        "these credentials do not belong to the current Windows account",
                    )
                    .into(),
                )
            }
        }
        Err(e) => match e.code().0 & 0xFFFF {
            1326 => PasswordOutcome::Incorrect,
            1327 => PasswordOutcome::NoPassword,
            1909 => PasswordOutcome::Failed(tr("compte verrouillé", "account locked").into()),
            1331 => PasswordOutcome::Failed(tr("compte désactivé", "account disabled").into()),
            1330 | 1907 => PasswordOutcome::Failed(
                tr("mot de passe expiré : changez-le dans Windows", "password expired: change it in Windows")
                    .into(),
            ),
            1311 => PasswordOutcome::Failed(
                tr("aucun serveur d'authentification disponible", "no authentication server available")
                    .into(),
            ),
            1385 => PasswordOutcome::Failed(
                tr(
                    "ouverture de session interactive interdite pour ce compte",
                    "interactive sign-in is not allowed for this account",
                )
                .into(),
            ),
            c => PasswordOutcome::Failed(tr_fmt!(
                "vérification impossible (code {c})",
                "verification failed (code {c})"
            )),
        },
    }
}

impl Authenticator for WindowsAuthenticator {
    fn verify(&self, window: Option<WindowId>, message: &str) -> VerifyOutcome {
        hello(window, message)
    }

    fn hello_available(&self) -> bool {
        hello_available()
    }

    fn verify_windows_password(&self, window: Option<WindowId>, message: &str) -> PasswordOutcome {
        windows_password(window, message)
    }

    fn verify_blank_account(&self) -> PasswordOutcome {
        blank_account()
    }
}

#[cfg(test)]
mod tests {
    /// V7 (audit) : la boîte CredUI porte le nom affiché « Sentier » (avant V7 :
    /// « SshClient »). Le nom interne des données reste `SshClient` (inchangé).
    #[test]
    fn v7_credui_caption_is_display_name() {
        assert_eq!(super::CREDUI_CAPTION, "Sentier");
        let src = include_str!("auth.rs");
        let needle = ["wide(\"", "SshClient", "\")"].concat();
        assert!(!src.contains(&needle), "légende interne encore utilisée");
    }

    /// Tampon d'identifiants fabriqué par Windows, comme celui que rend CredUI (la
    /// boîte elle-même ne peut pas s'ouvrir dans un test).
    fn pack(flags: u32, user: &str, pass: &str) -> super::AuthBlob {
        use super::*;
        let (u, p) = (wide(user), wide(pass));
        let (u, p) = (PCWSTR(u.as_ptr()), PCWSTR(p.as_ptr()));
        let mut len = 0u32;
        // SAFETY: chaînes vivantes ; demande de taille, puis tampon CoTaskMem de cette
        // taille (libéré par `AuthBlob`).
        unsafe {
            let _ = CredPackAuthenticationBufferW(CRED_PACK_FLAGS(flags), u, p, None, &mut len);
            assert!(len > 0, "taille");
            let ptr = windows::Win32::System::Com::CoTaskMemAlloc(len as usize);
            assert!(!ptr.is_null());
            CredPackAuthenticationBufferW(CRED_PACK_FLAGS(flags), u, p, Some(ptr.cast()), &mut len).unwrap();
            AuthBlob { ptr, len }
        }
    }

    /// 7.1.5 : le mot de passe ressort EXACT, que Windows l'ait laissé en clair
    /// (GENERIC = 4, ou format interactif = 0) ou chiffré (PROTECTED = 1).
    #[test]
    fn v715_credentials_read_in_every_packing() {
        let long = "é".repeat(256);
        for flags in [0, 1, 4, 5] {
            for user in ["POSTE\\user", "user@example.com", "Élodie"] {
                for pass in ["p@ss\\wörd €", " ", "", &long] {
                    let blob = pack(flags, user, pass);
                    let Some((name, got)) = super::unpack(&blob) else {
                        panic!("illisible : drapeaux {flags}, {user}, {} caractères", pass.chars().count())
                    };
                    assert_eq!(super::text(&got), pass, "drapeaux {flags}, {user}");
                    assert_eq!(*name, user, "drapeaux {flags}");
                }
            }
        }
    }

    /// 7.1.5 : réponse sans mot de passe (Hello, tampon inconnu) : illisible, jamais
    /// un mot de passe vide ni faux (aucun échec compté).
    #[test]
    fn v715_unknown_credentials_are_unreadable() {
        for n in [16usize, 64, 300] {
            // SAFETY: allocation CoTaskMem de `n` octets, remplie puis donnée à `AuthBlob`.
            let blob = unsafe {
                let ptr = windows::Win32::System::Com::CoTaskMemAlloc(n);
                assert!(!ptr.is_null());
                ptr.cast::<u8>().write_bytes(0xA5, n);
                super::AuthBlob { ptr, len: u32::try_from(n).unwrap() }
            };
            assert!(super::unpack(&blob).is_none(), "{n}");
        }
    }

    /// Relecture 7.1.5 (E-5) : certificat de carte à puce reconnu, jamais essayé comme
    /// un mot de passe ; un nom ou une adresse ordinaire n'est pas pris pour lui.
    #[test]
    fn v715_smart_card_certificate_is_not_a_name() {
        use super::*;
        use windows::Win32::Security::Credentials::{
            CertCredential, CredFree, CredMarshalCredentialW, CERT_CREDENTIAL_INFO,
        };
        let buf = |s: &str| {
            let mut b = secret_buf();
            for (d, c) in b.iter_mut().zip(s.encode_utf16()) {
                *d = c;
            }
            b
        };
        let info = CERT_CREDENTIAL_INFO {
            cbSize: u32::try_from(std::mem::size_of::<CERT_CREDENTIAL_INFO>()).unwrap(),
            rgbHashOfCert: [7; 20],
        };
        let mut out = PWSTR::null();
        // SAFETY: structure locale vivante ; chaîne allouée par Windows, copiée puis
        // libérée une seule fois.
        let name = unsafe {
            CredMarshalCredentialW(CertCredential, std::ptr::from_ref(&info).cast(), &mut out).unwrap();
            let name = out.to_string().unwrap();
            CredFree(out.as_ptr().cast());
            name
        };
        assert!(is_marshaled(&buf(&name)), "{name}");
        for name in ["POSTE\\user", "user@example.com", "Élodie", "@", ""] {
            assert!(!is_marshaled(&buf(name)), "{name}");
        }
    }

    /// Relecture 7.1.5 (D-1) : conversions exactes et sans réallocation (une copie du
    /// nom saisi resterait en mémoire).
    #[test]
    fn v715_text_conversions_never_reallocate() {
        for s in ["", "user", "Élodie €", "😀 mot de passe 😀", &"€".repeat(513)] {
            let w = super::wide(s);
            assert_eq!(w.capacity(), s.len() + 1);
            assert_eq!(w.last(), Some(&0));
            let t = super::text(&w);
            assert_eq!(t, s);
            assert_eq!(t.capacity(), w.len() * 3);
        }
        assert_eq!(super::text(&[0xD800, 0x41, 0]), "\u{FFFD}A", "unité isolée");
    }

    /// 7.1.5 : préremplissage relu par Windows : le compte courant, mot de passe vide,
    /// et ce nom désigne bien le compte courant.
    #[test]
    fn v715_prefill_is_the_current_account() {
        use super::*;
        let (user, domain) = current_account().unwrap();
        let bytes = prefill(&user, &domain).unwrap();
        // SAFETY: allocation CoTaskMem de la même taille, copiée puis donnée à `AuthBlob`.
        let blob = unsafe {
            let ptr = windows::Win32::System::Com::CoTaskMemAlloc(bytes.len());
            assert!(!ptr.is_null());
            ptr.cast::<u8>().copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            AuthBlob { ptr, len: u32::try_from(bytes.len()).unwrap() }
        };
        let (name, pass) = unpack(&blob).unwrap();
        assert_eq!(pass.first(), Some(&0));
        let current = Current { user: &user, domain: &domain, local: local_domain(&domain) };
        assert!(current.local, "compte local sur la CI");
        assert_eq!(logon_name(&name, &current), Some((user.as_str(), Some(domain.as_str()))));
    }

    /// 7.1.5 : la boîte ne propose jamais Hello (non testable sans écran : le drapeau
    /// documenté est figé ici).
    #[test]
    fn v715_password_dialog_asks_for_name_and_password_only() {
        let src = include_str!("auth.rs");
        let code: String = src.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
        let old = ["CREDUIWIN_ENUMERATE", "_CURRENT_USER"].concat();
        assert!(!code.contains(&old));
        assert!(code.contains(&["            CREDUIWIN", "_GENERIC,"].concat()));
    }

    /// 7.1.2 (demande de l'utilisateur : « si compte avec mot de passe,
    /// ouverture sans mot de passe INTERDIT ») : sur la CI, le compte a un mot
    /// de passe : un champ vide n'est JAMAIS un compte sans mot de passe.
    #[test]
    fn v712_account_with_password_never_opens_blank() {
        assert!(super::current_account().is_some(), "compte courant lu");
        let r = super::blank_account();
        assert!(!matches!(r, super::PasswordOutcome::BlankAccount { .. }), "{r:?}");
    }
}
