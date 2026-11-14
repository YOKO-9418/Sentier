//! Lecteurs Windows (panneau local du gestionnaire de fichiers).

use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDriveStringsW};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drive {
    /// Racine, ex. `C:\`.
    pub root: String,
    pub kind: DriveKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    CdRom,
    Ram,
    Unknown,
}

/// Liste des lecteurs présents (lettre + type). Ne touche pas aux supports
/// (aucune lecture d'étiquette : un lecteur réseau lent ne bloque rien).
pub fn list() -> Vec<Drive> {
    let mut buf = vec![0u16; 512];
    // SAFETY: tampon local de 512 caractères annoncé à l'API.
    let n = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) };
    let n = usize::try_from(n).unwrap_or(0).min(buf.len());
    buf.get(..n)
        .unwrap_or(&[])
        .split(|c| *c == 0)
        .filter(|s| !s.is_empty())
        .map(|s| {
            let mut z = s.to_vec();
            z.push(0);
            // SAFETY: chaîne terminée par NUL vivante pendant l'appel.
            let t = unsafe { GetDriveTypeW(PCWSTR(z.as_ptr())) };
            let kind = match t {
                2 => DriveKind::Removable,
                3 => DriveKind::Fixed,
                4 => DriveKind::Network,
                5 => DriveKind::CdRom,
                6 => DriveKind::Ram,
                _ => DriveKind::Unknown,
            };
            Drive { root: String::from_utf16_lossy(s), kind }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn has_at_least_one_drive() {
        let d = super::list();
        assert!(d.iter().any(|d| d.root.len() == 3 && d.root.ends_with(":\\")));
    }
}
