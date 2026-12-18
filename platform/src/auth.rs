//! Vérification d'identité : Windows Hello (`UserConsentVerifier`, rattaché
//! à la fenêtre par l'interop) et mot de passe Windows (`CredUI` +
//! `LogonUserW`, jamais stocké, effacé de la mémoire).
//!
//! Toutes les fonctions sont BLOQUANTES : à appeler hors du thread UI.

use std::ffi::c_void;

use sshclient_core::display::tr;
use sshclient_core::ports::{Authenticator, PasswordOutcome, VerifyOutcome, WindowId};
use sshclient_core::tr_fmt;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Security::Credentials::UI::{
    UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE, HWND};
use windows::Win32::Security::Credentials::{
    CredUIPromptForWindowsCredentialsW, CredUnPackAuthenticationBufferW, CREDUIWIN_ENUMERATE_CURRENT_USER,
    CREDUI_INFOW, CRED_PACK_PROTECTED_CREDENTIALS,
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
use zeroize::Zeroize;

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

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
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

/// Saisie (CredUI, compte courant) et validation du mot de passe Windows.
pub fn windows_password(window: Option<WindowId>, message: &str) -> PasswordOutcome {
    let caption = wide(CREDUI_CAPTION);
    let text = wide(&tr_fmt!(
        "Saisissez votre mot de passe Windows : {message}",
        "Enter your Windows password: {message}"
    ));
    let info = CREDUI_INFOW {
        cbSize: u32::try_from(std::mem::size_of::<CREDUI_INFOW>()).unwrap_or(0),
        hwndParent: hwnd(window).unwrap_or_default(),
        pszMessageText: PCWSTR(text.as_ptr()),
        pszCaptionText: PCWSTR(caption.as_ptr()),
        hbmBanner: Default::default(),
    };
    let mut package = 0u32;
    let mut out: *mut c_void = std::ptr::null_mut();
    let mut out_len = 0u32;
    // SAFETY: structures et chaînes locales vivantes pendant l'appel ; le
    // tampon de sortie est effacé puis libéré par CoTaskMemFree ci-dessous.
    let r = unsafe {
        CredUIPromptForWindowsCredentialsW(
            Some(&info),
            0,
            &mut package,
            None,
            0,
            &mut out,
            &mut out_len,
            None,
            CREDUIWIN_ENUMERATE_CURRENT_USER,
        )
    };
    if r == ERROR_CANCELLED.0 {
        return PasswordOutcome::Cancelled;
    }
    if r != 0 || out.is_null() {
        return PasswordOutcome::Failed(tr_fmt!(
            "boîte de saisie indisponible (code {r})",
            "password dialog unavailable (code {r})"
        ));
    }
    let mut user = [0u16; CRED_BUF];
    let mut domain = [0u16; CRED_BUF];
    let mut pass = [0u16; CRED_BUF];
    let cap = u32::try_from(CRED_BUF).unwrap_or(0);
    let (mut ul, mut dl, mut pl) = (cap, cap, cap);
    // SAFETY: tampon de sortie de CredUI de `out_len` octets ; tampons locaux
    // de `CRED_BUF` caractères annoncés via les longueurs.
    let unpacked = unsafe {
        CredUnPackAuthenticationBufferW(
            CRED_PACK_PROTECTED_CREDENTIALS,
            out,
            out_len,
            Some(PWSTR(user.as_mut_ptr())),
            &mut ul,
            Some(PWSTR(domain.as_mut_ptr())),
            Some(&mut dl),
            Some(PWSTR(pass.as_mut_ptr())),
            &mut pl,
        )
    };
    // Effacement et libération du tampon de CredUI dans tous les cas.
    if let Ok(n) = usize::try_from(out_len) {
        // SAFETY: zone de `out_len` octets allouée par CredUI, exclusive ici.
        let s = unsafe { std::slice::from_raw_parts_mut(out.cast::<u8>(), n) };
        s.zeroize();
    }
    // SAFETY: allocation CoTaskMem de CredUI, libérée une seule fois.
    unsafe { CoTaskMemFree(Some(out.cast_const())) };

    let outcome = if unpacked.is_err() {
        PasswordOutcome::Failed(
            tr("lecture des identifiants impossible", "could not read the credentials").into(),
        )
    } else if pass.first().copied().unwrap_or(0) == 0 {
        // 7.1.2 : champ vide : Windows dit si le compte COURANT n'a vraiment
        // pas de mot de passe (le nom saisi dans la boîte est ignoré).
        blank_account()
    } else {
        logon(&mut user, &mut domain, &pass)
    };
    user.zeroize();
    domain.zeroize();
    pass.zeroize();
    outcome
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
fn current_account() -> Option<([u16; CRED_BUF], [u16; CRED_BUF])> {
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
    if r.is_err() || user.first().copied().unwrap_or(0) == 0 {
        return None;
    }
    Some((user, domain))
}

/// Le domaine est-il CE poste (compte local) ?
fn local_domain(domain: &[u16; CRED_BUF]) -> bool {
    let mut name = [0u16; 64];
    let mut n = 63u32;
    // SAFETY: tampon local de 64 caractères, taille annoncée sans le NUL.
    if unsafe { GetComputerNameExW(ComputerNameNetBIOS, Some(PWSTR(name.as_mut_ptr())), &mut n) }.is_err() {
        return false;
    }
    let text = |b: &[u16]| {
        let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
        String::from_utf16_lossy(b.get(..end).unwrap_or_default())
    };
    let host = text(&name);
    !host.is_empty() && host.eq_ignore_ascii_case(&text(domain))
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
    let Some((mut user, mut domain)) = current_account() else {
        return PasswordOutcome::Failed(
            tr("compte Windows courant introuvable", "current Windows account not found").into(),
        );
    };
    let r = if local_domain(&domain) {
        let empty = [0u16; CRED_BUF];
        match logon(&mut user, &mut domain, &empty) {
            PasswordOutcome::Valid | PasswordOutcome::NoPassword => {
                PasswordOutcome::BlankAccount { hello_possible: hello_possible() }
            }
            other => other,
        }
    } else {
        PasswordOutcome::Failed(
            tr("compte de domaine : saisissez votre mot de passe", "domain account: enter your password")
                .into(),
        )
    };
    user.zeroize();
    domain.zeroize();
    r
}

fn logon(
    user: &mut [u16; CRED_BUF],
    domain: &mut [u16; CRED_BUF],
    pass: &[u16; CRED_BUF],
) -> PasswordOutcome {
    // Domaine vide : « DOMAINE\nom », UPN « nom@domaine » (domaine nul) ou local « . ».
    let ulen = user.iter().position(|c| *c == 0).unwrap_or(CRED_BUF);
    let dot = wide(".");
    let (user_ptr, domain_ptr): (PCWSTR, PCWSTR) = if domain.first().copied().unwrap_or(0) != 0 {
        (PCWSTR(user.as_ptr()), PCWSTR(domain.as_ptr()))
    } else if let Some(i) = user.iter().take(ulen).position(|c| *c == u16::from(b'\\')) {
        if let Some(sep) = user.get_mut(i) {
            *sep = 0;
        }
        let rest = user.get(i + 1..).map(<[u16]>::as_ptr).unwrap_or(std::ptr::null());
        (PCWSTR(rest), PCWSTR(user.as_ptr()))
    } else if user.iter().take(ulen).any(|c| *c == u16::from(b'@')) {
        (PCWSTR(user.as_ptr()), PCWSTR::null())
    } else {
        (PCWSTR(user.as_ptr()), PCWSTR(dot.as_ptr()))
    };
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
