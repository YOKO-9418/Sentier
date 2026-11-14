//! « Ouvrir dans Windows Terminal » : chemins ABSOLUS uniquement, jamais de
//! recherche dans le PATH (un `ssh.exe` ou `wt.exe` planté ailleurs ne doit
//! pas être lancé).
//!
//! - ssh : `%SystemRoot%\System32\OpenSSH\ssh.exe` (résolu à l'exécution) ;
//! - Windows Terminal : `%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Alias acceptable sur une ligne de commande : `^[A-Za-z0-9._-]+$`, sans `-` initial.
pub fn alias_ok(alias: &str) -> bool {
    !alias.is_empty()
        && !alias.starts_with('-')
        && alias.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Chemins à lancer (wt.exe, ssh.exe) ou message clair.
pub fn plan(
    system_root: Option<&OsStr>,
    local_appdata: Option<&OsStr>,
    exists: impl Fn(&Path) -> bool,
) -> Result<(PathBuf, PathBuf), String> {
    let root = system_root
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| "Variable %SystemRoot% absente ou invalide : ssh.exe introuvable.".to_owned())?;
    let ssh = root.join("System32").join("OpenSSH").join("ssh.exe");
    if !exists(&ssh) {
        return Err(format!(
            "Client OpenSSH de Windows absent ({}). Installez la fonctionnalité facultative « Client OpenSSH ».",
            ssh.display()
        ));
    }
    let lad = local_appdata.map(PathBuf::from).filter(|p| p.is_absolute()).ok_or_else(|| {
        "Variable %LOCALAPPDATA% absente ou invalide : Windows Terminal introuvable.".to_owned()
    })?;
    let wt = lad.join("Microsoft").join("WindowsApps").join("wt.exe");
    if !exists(&wt) {
        return Err(format!("Windows Terminal introuvable ({}).", wt.display()));
    }
    Ok((wt, ssh))
}

/// Plan réel à partir de l'environnement du processus.
pub fn plan_from_env() -> Result<(PathBuf, PathBuf), String> {
    plan(std::env::var_os("SystemRoot").as_deref(), std::env::var_os("LOCALAPPDATA").as_deref(), |p| {
        p.is_file()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alias_validation() {
        for ok in ["web", "a.b-c_d", "srv01"] {
            assert!(alias_ok(ok), "{ok}");
        }
        for bad in ["", "-oProxyCommand=x", "a b", "a;b", "a&b", "é", "a\"b", "a|b"] {
            assert!(!alias_ok(bad), "{bad}");
        }
    }

    #[test]
    fn absolute_paths_only_no_path_fallback() {
        let all = |_: &Path| true;
        let (wt, ssh) =
            plan(Some(OsStr::new(r"D:\Win")), Some(OsStr::new(r"C:\U\AppData\Local")), all).unwrap();
        assert_eq!(ssh, PathBuf::from(r"D:\Win\System32\OpenSSH\ssh.exe"));
        assert_eq!(wt, PathBuf::from(r"C:\U\AppData\Local\Microsoft\WindowsApps\wt.exe"));
        // Variables absentes ou relatives : refus (jamais de recherche dans le PATH).
        assert!(plan(None, Some(OsStr::new(r"C:\x")), all).is_err());
        assert!(plan(Some(OsStr::new("Windows")), Some(OsStr::new(r"C:\x")), all).is_err());
        assert!(plan(Some(OsStr::new(r"C:\Windows")), None, all).is_err());
        assert!(plan(Some(OsStr::new(r"C:\Windows")), Some(OsStr::new("rel")), all).is_err());
        // ssh.exe absent : message clair.
        let no_ssh = |p: &Path| !p.ends_with("ssh.exe");
        let e = plan(Some(OsStr::new(r"C:\Windows")), Some(OsStr::new(r"C:\x")), no_ssh).unwrap_err();
        assert!(e.contains("OpenSSH"), "{e}");
        let no_wt = |p: &Path| !p.ends_with("wt.exe");
        let e = plan(Some(OsStr::new(r"C:\Windows")), Some(OsStr::new(r"C:\x")), no_wt).unwrap_err();
        assert!(e.contains("Windows Terminal"), "{e}");
    }
}
