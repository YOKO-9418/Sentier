//! Fichier privé (clé SSH générée, V2-F5) créé avec une DACL PROTÉGÉE ne
//! donnant accès qu'à l'utilisateur courant (`D:P(A;;FA;;;<SID>)`), dès la
//! création (aucune fenêtre où le fichier hériterait des droits du dossier).
//! Jamais d'écrasement (`CREATE_NEW`).

use std::fs::File;
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::Path;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE, FILE_SHARE_NONE,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use crate::auth::token_user;

/// SID de l'utilisateur courant, en texte (`S-1-5-21-…`).
pub fn current_user_sid() -> io::Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: pseudo-handle du processus courant ; `token` fermé ci-dessous.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.map_err(io::Error::other)?;
    let buf = token_user(token);
    // SAFETY: handle ouvert ci-dessus, fermé une fois.
    let _ = unsafe { CloseHandle(token) };
    let buf = buf.ok_or_else(|| {
        io::Error::other(sshclient_core::display::tr(
            "utilisateur courant introuvable",
            "current user not found",
        ))
    })?;
    let tu = buf.as_ptr().cast::<TOKEN_USER>();
    let mut s = PWSTR::null();
    // SAFETY: `buf` (rempli par GetTokenInformation) reste vivant pendant
    // l'appel ; la chaîne allouée par le système est libérée par LocalFree.
    unsafe { ConvertSidToStringSidW((*tu).User.Sid, &mut s) }.map_err(io::Error::other)?;
    // SAFETY: chaîne terminée par 0 renvoyée par le système.
    let out = unsafe { s.to_string() }.map_err(io::Error::other);
    // SAFETY: allouée par ConvertSidToStringSidW, libérée une fois.
    let _ = unsafe { LocalFree(Some(HLOCAL(s.0.cast()))) };
    out
}

/// Crée `path` (jamais écrasé) avec DACL protégée « utilisateur courant seul », puis écrit `bytes`.
pub fn create_private_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let sid = current_user_sid()?;
    if !sid.starts_with("S-1-") || !sid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(io::Error::other(sshclient_core::display::tr("SID inattendu", "unexpected SID")));
    }
    let sddl: Vec<u16> = format!("D:P(A;;FA;;;{sid})").encode_utf16().chain(std::iter::once(0)).collect();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: chaîne SDDL terminée par 0 ; descripteur libéré par LocalFree ci-dessous.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
    }
    .map_err(io::Error::other)?;
    let sa = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
        lpSecurityDescriptor: sd.0,
        bInheritHandle: false.into(),
    };
    let wpath: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: chemin terminé par 0 ; `sa` et le descripteur vivent pendant l'appel.
    let h = unsafe {
        CreateFileW(
            PCWSTR(wpath.as_ptr()),
            FILE_GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            Some(&sa),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    };
    // SAFETY: descripteur alloué ci-dessus, libéré une fois (plus utilisé ensuite).
    let _ = unsafe { LocalFree(Some(HLOCAL(sd.0))) };
    let h = h.map_err(io::Error::other)?;
    // SAFETY: handle de fichier valide et possédé : transféré au `File` qui le fermera.
    let mut f = unsafe { File::from_raw_handle(h.0) };
    let r = f.write_all(bytes).and_then(|()| f.sync_all());
    drop(f);
    if r.is_err() {
        let _ = std::fs::remove_file(path);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replace::dacl_sddl;
    use sshclient_core::testutil::TempDir;

    #[test]
    fn private_file_has_user_only_dacl_and_never_overwrites() {
        let d = TempDir::new("secfile");
        let p = d.path().join("id_cle");
        create_private_file(&p, b"contenu prive").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"contenu prive");
        let sid = current_user_sid().unwrap();
        let sddl = dacl_sddl(&p).unwrap();
        // DACL protégée (pas d'héritage), une seule ACE : utilisateur courant, accès complet.
        assert!(sddl.contains("D:P"), "{sddl}");
        assert_eq!(sddl.matches("(A;").count(), 1, "{sddl}");
        // Compte Administrateur intégré (RID 500, runner de la CI) : SID écrit `LA`.
        let builtin_admin = sid.ends_with("-500") && sddl.contains(";;;LA)");
        assert!(sddl.contains(&sid) || builtin_admin, "{sddl}");
        // Jamais d'écrasement.
        assert!(create_private_file(&p, b"autre").is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"contenu prive");
    }
}
