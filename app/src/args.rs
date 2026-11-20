//! Arguments de ligne de commande (analyse manuelle, sans dépendance).
//!
//! `--ssh-dir <dossier>` : dossier ssh (défaut `%USERPROFILE%\.ssh`).
//! `--data <dossier>`    : données de l'appli (défaut `%APPDATA%\SshClient`).

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub ssh_dir: PathBuf,
    pub data_dir: PathBuf,
}

/// Analyse `args` (sans le nom du programme). Les valeurs par défaut sont
/// fournies par l'appelant pour rester testables.
pub fn parse<I: IntoIterator<Item = OsString>>(
    args: I,
    default_ssh: PathBuf,
    default_data: PathBuf,
) -> Result<Args, String> {
    let mut ssh_dir = None;
    let mut data_dir = None;
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let slot = match a.to_str() {
            Some("--ssh-dir") => &mut ssh_dir,
            Some("--data") => &mut data_dir,
            _ => return Err(format!("argument inconnu : {}", a.to_string_lossy())),
        };
        let v = it.next().ok_or_else(|| format!("valeur manquante après {}", a.to_string_lossy()))?;
        if v.is_empty() {
            return Err(format!("valeur vide après {}", a.to_string_lossy()));
        }
        if slot.replace(PathBuf::from(v)).is_some() {
            return Err(format!("{} donné deux fois", a.to_string_lossy()));
        }
    }
    Ok(Args {
        ssh_dir: absolutize(ssh_dir.unwrap_or(default_ssh)),
        data_dir: absolutize(data_dir.unwrap_or(default_data)),
    })
}

fn absolutize(p: PathBuf) -> PathBuf {
    if p.is_absolute() {
        p
    } else {
        std::env::current_dir().map(|d| d.join(&p)).unwrap_or(p)
    }
}

/// Valeurs par défaut issues de l'environnement Windows.
pub fn defaults() -> (PathBuf, PathBuf) {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData").join("Roaming"));
    (home.join(".ssh"), appdata.join(crate::datafiles::DATA_DIR_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &[&str]) -> Result<Args, String> {
        parse(v.iter().map(OsString::from), PathBuf::from(r"C:\h\.ssh"), PathBuf::from(r"C:\a\SshClient"))
    }

    #[test]
    fn defaults_and_overrides() {
        let a = p(&[]).unwrap();
        assert_eq!(a.ssh_dir, PathBuf::from(r"C:\h\.ssh"));
        let a = p(&["--ssh-dir", r"C:\x y\é", "--data", r"C:\d"]).unwrap();
        assert_eq!(a.ssh_dir, PathBuf::from(r"C:\x y\é"));
        assert_eq!(a.data_dir, PathBuf::from(r"C:\d"));
    }

    #[test]
    fn errors() {
        assert!(p(&["--ssh-dir"]).is_err());
        assert!(p(&["--ssh-dir", ""]).is_err());
        assert!(p(&["--foo"]).is_err());
        assert!(p(&["--data", "a", "--data", "b"]).is_err());
    }
}
