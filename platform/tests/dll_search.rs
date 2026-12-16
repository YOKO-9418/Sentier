//! V3 B3 : recherche des DLL limitée à System32 (`platform::dll`).
//!
//! Test seul dans son fichier : la restriction s'applique à tout le processus.
//! Une DLL système authentique (`version.dll`) est copiée sous d'autres noms
//! dans le bac à sable pour simuler une DLL « plantée » dans le répertoire
//! courant et dans le PATH.
#![allow(unsafe_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]
// 7.1.2 : test Windows (platform n'est compilé que sous Windows).
#![cfg(windows)]

use std::path::Path;

use sshclient_core::ports::SecretStore;
use sshclient_core::testutil::TempDir;
use sshclient_platform::dpapi::DpapiStore;
use windows::core::HSTRING;
use windows::Win32::Foundation::FreeLibrary;
use windows::Win32::System::LibraryLoader::LoadLibraryW;

/// Charge une DLL par son NOM (sans chemin), la libère aussitôt.
fn loads_by_name(name: &str) -> bool {
    // SAFETY: nom terminé par NUL (HSTRING) ; la DLL est une copie d'une DLL
    // système Microsoft (DllMain inoffensif) ; libérée aussitôt.
    match unsafe { LoadLibraryW(&HSTRING::from(name)) } {
        Ok(h) => {
            // SAFETY: module chargé juste au-dessus, non utilisé ensuite.
            let _ = unsafe { FreeLibrary(h) };
            true
        }
        Err(_) => false,
    }
}

fn plant(dir: &Path, name: &str) {
    let sys = std::env::var_os("SystemRoot").expect("SystemRoot");
    let src = Path::new(&sys).join("System32").join("version.dll");
    std::fs::copy(src, dir.join(name)).unwrap();
}

#[test]
fn dll_search_restricted_to_system32() {
    let d = TempDir::new("dll");
    let cwd_dir = d.path().join("courant");
    let path_dir = d.path().join("path");
    std::fs::create_dir_all(&cwd_dir).unwrap();
    std::fs::create_dir_all(&path_dir).unwrap();
    for n in ["sshc_plant_avant.dll", "sshc_plant_cwd.dll"] {
        plant(&cwd_dir, n);
    }
    plant(&path_dir, "sshc_plant_path.dll");
    let old_cwd = std::env::current_dir().unwrap();
    std::env::set_current_dir(&cwd_dir).unwrap();
    let mut path = std::env::var_os("PATH").unwrap_or_default();
    path.push(";");
    path.push(path_dir.as_os_str());
    std::env::set_var("PATH", &path);

    // Témoin : SANS restriction, la DLL du répertoire courant est chargée.
    assert!(loads_by_name("sshc_plant_avant.dll"), "témoin : le test doit pouvoir planter une DLL");

    sshclient_platform::dll::restrict_dll_search().unwrap();

    // Avec restriction : ni le répertoire courant, ni le PATH.
    assert!(!loads_by_name("sshc_plant_cwd.dll"), "DLL du répertoire courant chargée");
    assert!(!loads_by_name("sshc_plant_path.dll"), "DLL du PATH chargée");
    // Les DLL système se chargent toujours par leur nom.
    for sys in ["credui.dll", "crypt32.dll", "user32.dll", "shcore.dll", "dwmapi.dll", "uxtheme.dll"] {
        assert!(loads_by_name(sys), "{sys} introuvable après restriction");
    }

    // Fonctions réelles de l'application après restriction.
    let store = DpapiStore;
    let blob = store.protect(b"essai-dll").unwrap();
    assert_eq!(store.unprotect(&blob).unwrap().expose(), b"essai-dll");
    let _ = sshclient_platform::theme::apps_dark();
    sshclient_platform::auth::hello_activation_check().unwrap();
    assert!(!sshclient_platform::drives::list().is_empty());
    assert!(sshclient_platform::process::memory().is_some());

    std::env::set_current_dir(old_cwd).unwrap();
}
