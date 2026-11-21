//! Chargement dynamique de DLL (V3 B3) : recherche limitée à System32.
//!
//! Sans restriction, `LoadLibrary("x.dll")` cherche aussi dans le répertoire
//! courant et dans le PATH (« DLL planting »). Après `restrict_dll_search`,
//! les chargements par nom ne regardent plus que `%SystemRoot%\System32`
//! (les chargements par chemin absolu et les imports statiques, résolus au
//! démarrage du processus, ne sont pas concernés).

use windows::Win32::System::LibraryLoader::{SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32};

/// Restreint la recherche des DLL chargées dynamiquement à System32.
/// À appeler en tout premier dans `main` (avant fenêtre, Hello, CredUI).
pub fn restrict_dll_search() -> Result<(), String> {
    // SAFETY: aucun pointeur ; drapeau constant documenté ; ne modifie que
    // l'ordre de recherche des chargements ultérieurs de ce processus.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) }.map_err(|e| {
        sshclient_core::tr_fmt!(
            "restriction du chargement des DLL impossible ({e})",
            "could not restrict DLL loading ({e})"
        )
    })
}
