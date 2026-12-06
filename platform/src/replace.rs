//! Remplacement atomique de fichier par `ReplaceFileW` en conservant la DACL
//! d'origine (OpenSSH refuse un `config` aux permissions trop larges).

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use sshclient_core::ports::FileReplacer;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{LocalFree, HLOCAL, WIN32_ERROR};
use windows::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW, GetNamedSecurityInfoW, SetNamedSecurityInfoW,
    SDDL_REVISION_1, SE_FILE_OBJECT,
};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, OBJECT_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, UNPROTECTED_DACL_SECURITY_INFORMATION,
};
use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACEFILE_WRITE_THROUGH};

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

/// Descripteur de sécurité (DACL seule) lu sur un fichier, libéré à la destruction.
struct SecDesc {
    sd: PSECURITY_DESCRIPTOR,
    dacl: *mut ACL,
}

impl Drop for SecDesc {
    fn drop(&mut self) {
        if !self.sd.0.is_null() {
            // SAFETY: alloué par GetNamedSecurityInfoW (LocalAlloc), libéré une fois.
            let _ = unsafe { LocalFree(Some(HLOCAL(self.sd.0))) };
        }
    }
}

fn read_dacl(path: &Path) -> io::Result<SecDesc> {
    read_sd(path, DACL_SECURITY_INFORMATION)
}

/// Descripteur avec les informations `info` (DACL, et V7 : propriétaire).
fn read_sd(path: &Path, info: OBJECT_SECURITY_INFORMATION) -> io::Result<SecDesc> {
    let w = wide(path);
    let mut sd = PSECURITY_DESCRIPTOR::default();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    // SAFETY: chaîne terminée par NUL vivante pendant l'appel ; pointeurs de
    // sortie locaux ; le descripteur est libéré par `SecDesc::drop`.
    let r = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(w.as_ptr()),
            SE_FILE_OBJECT,
            info,
            None,
            None,
            Some(&mut dacl),
            None,
            &mut sd,
        )
    };
    win32(r)?;
    Ok(SecDesc { sd, dacl })
}

fn win32(r: WIN32_ERROR) -> io::Result<()> {
    if r.0 == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(i32::try_from(r.0).unwrap_or(i32::MAX)))
    }
}

/// DACL d'un fichier au format SDDL (comparaison avant/après, tests).
pub fn dacl_sddl(path: &Path) -> io::Result<String> {
    sddl_of(path, DACL_SECURITY_INFORMATION)
}

/// V7 (audit) : PROPRIÉTAIRE et DACL au format SDDL (`O:…D:…`), pour le
/// bilan de sécurité (un autre compte propriétaire peut réécrire la DACL).
pub fn owner_dacl_sddl(path: &Path) -> io::Result<String> {
    sddl_of(path, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION)
}

fn sddl_of(path: &Path, info: OBJECT_SECURITY_INFORMATION) -> io::Result<String> {
    let sd = read_sd(path, info)?;
    let mut s = PWSTR::null();
    // SAFETY: `sd.sd` est un descripteur valide ; `s` reçoit une chaîne
    // allouée par LocalAlloc, libérée ci-dessous.
    unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(sd.sd, SDDL_REVISION_1, info, &mut s, None)
    }
    .map_err(io::Error::other)?;
    // SAFETY: chaîne terminée par NUL renvoyée par l'API.
    let out = unsafe { s.to_string() }.map_err(io::Error::other);
    // SAFETY: libération unique de la chaîne allouée par l'API.
    let _ = unsafe { LocalFree(Some(HLOCAL(s.0.cast()))) };
    out
}

/// Remplaceur Windows : `ReplaceFileW` + vérification/restauration de la DACL.
#[derive(Debug, Default, Clone, Copy)]
pub struct WinReplacer;

impl FileReplacer for WinReplacer {
    fn replace(&self, tmp: &Path, target: &Path) -> io::Result<()> {
        let before_sddl = dacl_sddl(target)?;
        let before = read_dacl(target)?;
        let (wt, wr) = (wide(target), wide(tmp));
        // SAFETY: chaînes terminées par NUL vivantes pendant l'appel ; pas de
        // fichier de sauvegarde (la sauvegarde horodatée est faite avant).
        unsafe {
            ReplaceFileW(
                PCWSTR(wt.as_ptr()),
                PCWSTR(wr.as_ptr()),
                PCWSTR::null(),
                REPLACEFILE_WRITE_THROUGH,
                None,
                None,
            )
        }
        .map_err(io::Error::other)?;
        // ReplaceFileW conserve normalement la DACL ; on vérifie et on la
        // réapplique si besoin (ceinture et bretelles).
        if !same_dacl(&dacl_sddl(target)?, &before_sddl) {
            let protected = before_sddl.starts_with("D:P");
            let info = DACL_SECURITY_INFORMATION
                | if protected {
                    PROTECTED_DACL_SECURITY_INFORMATION
                } else {
                    UNPROTECTED_DACL_SECURITY_INFORMATION
                };
            // SAFETY: `before.dacl` pointe dans le descripteur `before`, vivant ici.
            let r = unsafe {
                SetNamedSecurityInfoW(
                    PCWSTR(wt.as_ptr()),
                    SE_FILE_OBJECT,
                    info,
                    None,
                    None,
                    Some(before.dacl),
                    None,
                )
            };
            win32(r)?;
            if !same_dacl(&dacl_sddl(target)?, &before_sddl) {
                return Err(io::Error::other(sshclient_core::display::tr(
                    "DACL d'origine impossible à restaurer",
                    "could not restore the original DACL",
                )));
            }
        }
        Ok(())
    }
}

/// Même DACL, aux drapeaux d'héritage automatique près (`AI`, `AR`) : simples
/// marques de propagation que `ReplaceFileW`/`SetNamedSecurityInfoW` peuvent
/// poser sur un fichier d'un dossier qui ne les a pas (runner de la CI).
/// Protection (`P`) et entrées restent comparées ; tout autre drapeau : texte exact.
fn same_dacl(a: &str, b: &str) -> bool {
    a == b || dacl_key(a).is_some_and(|k| dacl_key(b).as_deref() == Some(k.as_str()))
}

fn dacl_key(sddl: &str) -> Option<String> {
    let rest = sddl.strip_prefix("D:")?;
    let end = rest.find('(').unwrap_or(rest.len());
    let flags = rest.get(..end)?;
    let (p, tail) = flags.strip_prefix('P').map_or(("", flags), |t| ("P", t));
    tail.as_bytes()
        .chunks(2)
        .all(|c| c == b"AI" || c == b"AR")
        .then(|| format!("D:{p}{}", rest.get(end..).unwrap_or("")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sshclient_core::appfile::write_atomic;

    /// Avant : `D:` et `D:AI` (mêmes entrées) jugées différentes → « DACL d'origine
    /// impossible à restaurer » au 2e enregistrement (runner de la CI).
    #[test]
    fn same_dacl_ignores_auto_inherit_flags_only() {
        let aces = "(A;ID;FA;;;BA)(A;ID;FA;;;SY)(A;ID;0x1200a9;;;BU)";
        assert!(same_dacl(&format!("D:{aces}"), &format!("D:AI{aces}")));
        assert!(same_dacl(&format!("D:PAI{aces}"), &format!("D:P{aces}")));
        assert!(same_dacl(&format!("D:ARAI{aces}"), &format!("D:{aces}")));
        // Protection, entrées, drapeaux inconnus : jamais confondus.
        assert!(!same_dacl(&format!("D:P{aces}"), &format!("D:AI{aces}")));
        assert!(!same_dacl("D:(A;ID;FA;;;BA)", "D:(A;ID;FA;;;BU)"));
        assert!(!same_dacl("D:(A;;FA;;;BA)", "D:(A;ID;FA;;;BA)"));
        assert!(!same_dacl("D:NO_ACCESS_CONTROL", "D:"));
        assert!(!same_dacl("D:XY(A;;FA;;;BA)", "D:(A;;FA;;;BA)"));
        assert!(!same_dacl("", "D:"));
    }
    use sshclient_core::testutil::TempDir;

    #[test]
    fn replace_preserves_custom_dacl() {
        let d = TempDir::new("replace é");
        let target = d.path().join("config avec espace");
        std::fs::write(&target, b"ancien").unwrap();
        // DACL protégée restrictive (comme recommandé pour ~/.ssh/config).
        let sddl_in = "D:PAI(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;OW)";
        set_sddl(&target, sddl_in);
        let before = dacl_sddl(&target).unwrap();
        write_atomic(&target, b"nouveau contenu", &WinReplacer).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"nouveau contenu");
        assert_eq!(dacl_sddl(&target).unwrap(), before);
        // Aucun fichier temporaire résiduel.
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }

    fn set_sddl(p: &Path, sddl: &str) {
        use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
        use windows::Win32::Security::GetSecurityDescriptorDacl;
        let ws: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: (test) descripteur créé ici et libéré après usage ; pointeurs locaux valides.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(ws.as_ptr()),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
            .unwrap();
            let mut present = windows::core::BOOL(0);
            let mut defaulted = windows::core::BOOL(0);
            let mut dacl: *mut ACL = std::ptr::null_mut();
            GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted).unwrap();
            let w = wide(p);
            let r = SetNamedSecurityInfoW(
                PCWSTR(w.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(dacl),
                None,
            );
            assert_eq!(r.0, 0);
            let _ = LocalFree(Some(HLOCAL(sd.0)));
        }
    }
}
