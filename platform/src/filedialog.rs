//! Boîte « Ouvrir un fichier » native (bouton Parcourir de l'IdentityFile).
//! BLOQUANTE : à appeler depuis un thread dédié (fenêtre propriétaire donnée).

use std::ffi::c_void;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use sshclient_core::ports::WindowId;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_DONTADDTORECENT, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY,
    OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};

/// Ouvre la boîte de sélection ; `None` si annulée.
pub fn pick_file(owner: Option<WindowId>, title: &str, initial_dir: Option<&Path>) -> Option<PathBuf> {
    let mut file = vec![0u16; 4096];
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    // Filtre : « Tous les fichiers » (les clés OpenSSH n'ont pas d'extension).
    let all = sshclient_core::display::tr("Tous les fichiers", "All files");
    let filter: Vec<u16> = format!("{all}\0*.*\0\0").encode_utf16().collect();
    let dir: Option<Vec<u16>> =
        initial_dir.map(|d| d.as_os_str().encode_wide().chain(std::iter::once(0)).collect());
    let mut ofn = OPENFILENAMEW {
        lStructSize: u32::try_from(std::mem::size_of::<OPENFILENAMEW>()).unwrap_or(0),
        hwndOwner: owner.map(|w| HWND(w as *mut c_void)).unwrap_or_default(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file.as_mut_ptr()),
        nMaxFile: u32::try_from(file.len()).unwrap_or(0),
        lpstrInitialDir: dir.as_ref().map(|d| PCWSTR(d.as_ptr())).unwrap_or(PCWSTR::null()),
        lpstrTitle: PCWSTR(title_w.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    // SAFETY: tous les tampons référencés vivent jusqu'à la fin de l'appel ;
    // `nMaxFile` correspond à la taille de `file`.
    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if !ok.as_bool() {
        return None;
    }
    let len = file.iter().position(|c| *c == 0).unwrap_or(file.len());
    Some(PathBuf::from(std::ffi::OsString::from_wide(file.get(..len)?)))
}

/// Boîte « Enregistrer sous » ; `None` si annulée. L'écrasement éventuel est
/// confirmé par l'application elle-même (pas par la boîte système).
/// `filter` : paires (libellé, motif), ex. `("CSV", "*.csv")`.
pub fn save_file(
    owner: Option<WindowId>,
    title: &str,
    initial_dir: Option<&Path>,
    default_name: &str,
    filter: (&str, &str),
    default_ext: &str,
) -> Option<PathBuf> {
    let mut file = vec![0u16; 4096];
    for (slot, c) in file.iter_mut().zip(default_name.encode_utf16().take(1000)) {
        *slot = c;
    }
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let all = sshclient_core::display::tr("Tous les fichiers", "All files");
    let filter_w: Vec<u16> = format!("{}\0{}\0{all}\0*.*\0\0", filter.0, filter.1).encode_utf16().collect();
    let ext_w: Vec<u16> = default_ext.encode_utf16().chain(std::iter::once(0)).collect();
    let dir: Option<Vec<u16>> =
        initial_dir.map(|d| d.as_os_str().encode_wide().chain(std::iter::once(0)).collect());
    let mut ofn = OPENFILENAMEW {
        lStructSize: u32::try_from(std::mem::size_of::<OPENFILENAMEW>()).unwrap_or(0),
        hwndOwner: owner.map(|w| HWND(w as *mut c_void)).unwrap_or_default(),
        lpstrFilter: PCWSTR(filter_w.as_ptr()),
        lpstrFile: PWSTR(file.as_mut_ptr()),
        nMaxFile: u32::try_from(file.len()).unwrap_or(0),
        lpstrInitialDir: dir.as_ref().map(|d| PCWSTR(d.as_ptr())).unwrap_or(PCWSTR::null()),
        lpstrTitle: PCWSTR(title_w.as_ptr()),
        lpstrDefExt: PCWSTR(ext_w.as_ptr()),
        Flags: OFN_HIDEREADONLY | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    // SAFETY: tous les tampons référencés vivent jusqu'à la fin de l'appel ;
    // `nMaxFile` correspond à la taille de `file` (terminé par 0).
    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    if !ok.as_bool() {
        return None;
    }
    let len = file.iter().position(|c| *c == 0).unwrap_or(file.len());
    Some(PathBuf::from(std::ffi::OsString::from_wide(file.get(..len)?)))
}
