//! « Ouvrir dans Windows Terminal » : chemins ABSOLUS uniquement, jamais de
//! recherche dans le PATH (un `ssh.exe` ou `wt.exe` planté ailleurs ne doit
//! pas être lancé).
//!
//! - ssh : `%SystemRoot%\System32\OpenSSH\ssh.exe` (résolu à l'exécution) ;
//! - Windows Terminal : `%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::i18n::app as tr;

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
        .ok_or_else(|| tr::system_root_missing().to_owned())?;
    let ssh = root.join("System32").join("OpenSSH").join("ssh.exe");
    if !exists(&ssh) {
        return Err(tr::openssh_missing(&ssh.display().to_string()));
    }
    let lad = local_appdata
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| tr::local_appdata_missing().to_owned())?;
    let wt = lad.join("Microsoft").join("WindowsApps").join("wt.exe");
    if !exists(&wt) {
        return Err(tr::wt_missing(&wt.display().to_string()));
    }
    Ok((wt, ssh))
}

/// 7.1.2 : arguments de `wt.exe` (nouvel onglet qui lance `ssh.exe [-F config] alias`).
/// `wt.exe` lit `;` comme un séparateur de commandes, même dans un argument : refus si
/// l'un des arguments en contient un (chemin de `ssh.exe`, de la configuration ou alias).
pub fn wt_args(alias: &str, ssh: &Path, config: Option<&Path>) -> Result<Vec<String>, String> {
    let mut args: Vec<String> = vec![
        "-w".into(),
        "0".into(),
        "new-tab".into(),
        "--title".into(),
        alias.into(),
        ssh.to_string_lossy().into_owned(),
    ];
    if let Some(c) = config {
        args.push("-F".into());
        args.push(c.to_string_lossy().into_owned());
    }
    args.push(alias.into());
    if args.iter().any(|a| a.contains(';')) {
        return Err(tr::wt_semicolon().to_owned());
    }
    Ok(args)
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

    /// 7.1.2 (audit, Faible) : `;` = séparateur de commandes de `wt.exe` ; avant, un
    /// chemin de configuration contenant `;` faisait exécuter la suite comme une
    /// nouvelle commande de Windows Terminal.
    #[test]
    fn v712_semicolon_refused() {
        let ssh = Path::new(r"C:\Windows\System32\OpenSSH\ssh.exe");
        let args = wt_args("web", ssh, Some(Path::new(r"C:\ssh\config"))).unwrap();
        assert_eq!(
            args,
            [
                "-w",
                "0",
                "new-tab",
                "--title",
                "web",
                r"C:\Windows\System32\OpenSSH\ssh.exe",
                "-F",
                r"C:\ssh\config",
                "web"
            ]
        );
        assert_eq!(wt_args("web", ssh, None).unwrap().len(), 7);
        // Négatifs : chemin de configuration, chemin de ssh.exe, alias.
        let e = wt_args("web", ssh, Some(Path::new(r"C:\a;b\config"))).unwrap_err();
        assert!(e.contains(';'), "{e}");
        assert!(wt_args("web", Path::new(r"C:\x;y\ssh.exe"), None).is_err());
        assert!(wt_args("a;b", ssh, None).is_err());
    }

    #[test]
    fn v52_messages_in_english() {
        use sshclient_core::display::{set_thread_override, Lang, LangPref, Prefs};
        set_thread_override(Some(Prefs { lang: LangPref::EnUs, ..Prefs::default() }.resolve(Lang::EnUs)));
        let all = |_: &Path| true;
        let e = plan(None, Some(OsStr::new(r"C:\x")), all).unwrap_err();
        assert_eq!(e, "%SystemRoot% variable missing or invalid: ssh.exe not found.");
        let no_ssh = |p: &Path| !p.ends_with("ssh.exe");
        let e = plan(Some(OsStr::new(r"C:\Windows")), Some(OsStr::new(r"C:\x")), no_ssh).unwrap_err();
        assert!(e.starts_with("Windows OpenSSH client not found (") && e.contains("“OpenSSH Client”"), "{e}");
        let e = wt_args("web", Path::new("ssh.exe"), Some(Path::new("a;b"))).unwrap_err();
        assert!(e.starts_with("Opening refused: an argument passed to Windows Terminal contains “;”"), "{e}");
        assert_eq!(crate::i18n::app::arg_unknown("--foo"), "unknown argument: --foo");
        assert_eq!(crate::i18n::app::no_font(), "no Cascadia Mono or Consolas font found");
        set_thread_override(None);
    }
}
