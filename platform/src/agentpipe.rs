//! 7.1.2 (audit Rb-4) : contrôle du tube de l'agent SSH AVANT tout échange.
//! Le nom `\\.\pipe\openssh-ssh-agent` est libre tant que le service `ssh-agent`
//! ne l'a pas créé (service désactivé par défaut) : un autre compte local
//! pourrait le créer et se faire passer pour l'agent. Le PROPRIÉTAIRE de
//! l'objet tube (créateur, non modifiable sans privilège) doit être admis par
//! `sshclient_core::ssh::agent_pipe_owner_trusted`.

use std::os::windows::io::AsRawHandle;

use windows::core::PWSTR;
use windows::Win32::Foundation::{LocalFree, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, GetSecurityInfo, SE_KERNEL_OBJECT};
use windows::Win32::Security::{OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID};

/// `true` si le tube OUVERT `pipe` appartient au compte courant, à LocalSystem
/// ou aux Administrateurs ; tout échec de lecture = `false` (agent ignoré).
pub fn trusted(pipe: &dyn AsRawHandle) -> bool {
    let Some(owner) = owner_sid(pipe) else { return false };
    let current = crate::secfile::current_user_sid().unwrap_or_default();
    sshclient_core::ssh::agent_pipe_owner_trusted(&owner, &current)
}

/// SID (texte) du propriétaire de l'objet noyau `pipe` ; `None` si illisible.
pub fn owner_sid(pipe: &dyn AsRawHandle) -> Option<String> {
    let mut owner = PSID::default();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: handle emprunté, ouvert et vivant pendant l'appel (READ_CONTROL est
    // compris dans GENERIC_READ, droit d'ouverture du client) ; sorties locales ;
    // `owner` pointe DANS `sd`, libéré une seule fois ci-dessous.
    let r = unsafe {
        GetSecurityInfo(
            HANDLE(pipe.as_raw_handle()),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut sd),
        )
    };
    if r.0 != 0 {
        return None;
    }
    let mut s = PWSTR::null();
    // SAFETY: `owner` pointe dans `sd`, encore vivant ; chaîne allouée par le
    // système, libérée par LocalFree.
    let out = if unsafe { ConvertSidToStringSidW(owner, &mut s) }.is_ok() {
        // SAFETY: chaîne terminée par 0 renvoyée par le système.
        let text = unsafe { s.to_string() }.ok();
        // SAFETY: allouée par ConvertSidToStringSidW, libérée une fois.
        let _ = unsafe { LocalFree(Some(HLOCAL(s.0.cast()))) };
        text
    } else {
        None
    };
    // SAFETY: alloué par GetSecurityInfo (LocalAlloc), libéré une fois.
    let _ = unsafe { LocalFree(Some(HLOCAL(sd.0))) };
    out
}
