//! V6 — polices installées, lues dans le REGISTRE (plutôt qu'un balayage de
//! `C:\Windows\Fonts`) : `HKLM` (toutes les sessions) et `HKCU` (polices
//! installées pour l'utilisateur), clé `SOFTWARE\Microsoft\Windows NT\
//! CurrentVersion\Fonts`. Chaque valeur : nom affiché (« Consolas (TrueType) »)
//! → fichier (relatif à `%WINDIR%\Fonts`, ou chemin absolu pour les polices de
//! l'utilisateur). Les données sont des ENTRÉES NON FIABLES : nombre de valeurs
//! lues borné (`MAX_FONT_REGISTRY_VALUES`), noms et données bornés ; le
//! contrôle des chemins et la lecture des fichiers sont faits par l'appelant.

use sshclient_core::limits::MAX_FONT_REGISTRY_VALUES;

/// Une valeur du registre des polices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontEntry {
    /// Nom affiché (« Consolas Bold (TrueType) », « MS Gothic & MS UI Gothic … »).
    pub name: String,
    /// Fichier : nom relatif (HKLM, en général) ou chemin absolu (HKCU).
    pub file: String,
    /// Vrai pour une police installée pour l'utilisateur (HKCU).
    pub per_user: bool,
}

/// Longueur maximale (unités UTF-16) d'un nom ou d'une donnée lus.
const MAX_REG_CHARS: u32 = 1024;

/// Valeurs `REG_SZ` des deux clés (HKLM puis HKCU), au plus
/// `MAX_FONT_REGISTRY_VALUES` au total. Clé absente ou illisible : ignorée.
#[cfg(windows)]
#[must_use]
pub fn registry_entries() -> Vec<FontEntry> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let mut out = Vec::new();
    read_key(HKEY_LOCAL_MACHINE, false, &mut out);
    read_key(HKEY_CURRENT_USER, true, &mut out);
    out
}

#[cfg(windows)]
fn read_key(root: windows::Win32::System::Registry::HKEY, per_user: bool, out: &mut Vec<FontEntry>) {
    use windows::core::{w, PWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };
    let mut key = HKEY::default();
    // SAFETY: ouverture en LECTURE d'une sous-clé fixe ; `key` reçoit le handle,
    // fermé ci-dessous une seule fois.
    let opened = unsafe {
        RegOpenKeyExW(
            root,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts"),
            None,
            KEY_READ,
            &mut key,
        )
    };
    if opened != ERROR_SUCCESS {
        return;
    }
    let cap = usize::try_from(MAX_REG_CHARS).unwrap_or(1024);
    let mut name = vec![0u16; cap.saturating_add(1)];
    let mut data = vec![0u16; cap.saturating_add(1)];
    let mut index = 0u32;
    while out.len() < MAX_FONT_REGISTRY_VALUES {
        let mut name_len = MAX_REG_CHARS.saturating_add(1);
        let mut data_bytes = MAX_REG_CHARS.saturating_add(1).saturating_mul(2);
        let mut kind = 0u32;
        // SAFETY: `name` a `name_len` unités UTF-16 et `data` `data_bytes`
        // octets alloués (tailles passées par pointeur, mises à jour par la
        // fonction) ; aucun autre pointeur ; la clé est ouverte.
        let r = unsafe {
            RegEnumValueW(
                key,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut name_len,
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr().cast()),
                Some(&mut data_bytes),
            )
        };
        index = index.saturating_add(1);
        if r != ERROR_SUCCESS {
            // Fin de la liste, ou valeur trop longue (ERROR_MORE_DATA) : on
            // s'arrête à la fin, on saute une valeur démesurée.
            if r == windows::Win32::Foundation::ERROR_MORE_DATA && index < 65_536 {
                continue;
            }
            break;
        }
        let t = REG_VALUE_TYPE(kind);
        if t != REG_SZ && t != REG_EXPAND_SZ {
            continue;
        }
        let n = usize::try_from(name_len).unwrap_or(0).min(cap);
        let d = usize::try_from(data_bytes / 2).unwrap_or(0).min(cap);
        let (Some(n16), Some(d16)) = (name.get(..n), data.get(..d)) else { continue };
        let file = String::from_utf16_lossy(d16).trim_end_matches('\0').to_owned();
        let name = String::from_utf16_lossy(n16);
        if name.is_empty() || file.is_empty() {
            continue;
        }
        out.push(FontEntry { name, file, per_user });
    }
    // SAFETY: clé ouverte ci-dessus, fermée une seule fois.
    let _ = unsafe { RegCloseKey(key) };
}

#[cfg(not(windows))]
#[must_use]
pub fn registry_entries() -> Vec<FontEntry> {
    Vec::new()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn v6_registry_entries_bounded_and_nonempty() {
        let e = registry_entries();
        assert!(!e.is_empty(), "aucune police dans le registre");
        assert!(e.len() <= MAX_FONT_REGISTRY_VALUES);
        for f in &e {
            assert!(!f.name.is_empty() && !f.file.is_empty());
            assert!(f.name.encode_utf16().count() <= 1024 && f.file.encode_utf16().count() <= 1024);
        }
        // Consolas est livrée avec Windows (HKLM).
        assert!(e.iter().any(|f| !f.per_user && f.name.starts_with("Consolas")), "Consolas absente");
    }
}
