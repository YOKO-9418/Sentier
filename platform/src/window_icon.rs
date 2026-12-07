//! V5.1 — icône de la fenêtre (barre de titre, Alt+Tab) prise dans la
//! ressource DÉJÀ présente dans l'exe (groupe d'icônes `APP_ICON_ID`, écrit par
//! `app/build_res.rs`) : `LoadImageW` avec `LR_SHARED` puis `WM_SETICON`.
//! Aucune image décodée côté application (la propriété Slint `icon` coûtait
//! +0,42 à +0,47 Mio) : l'icône partagée appartient à Windows. Échec =
//! silencieux, la fenêtre garde l'icône générique. Aucune feature ajoutée.
//! 7.1.0 : la fenêtre prend le groupe d'icônes du logo choisi (Réglages) ;
//! groupes 1 à [`ICON_GROUPS`] écrits par `app/build_res.rs` (1 = logo
//! original = icône de l'exe dans l'Explorateur, inchangée).

/// Identifiant du groupe d'icônes (`RT_GROUP_ICON`) de la ressource de l'exe.
pub const APP_ICON_ID: u16 = 1;
/// 7.1.0 : nombre de groupes d'icônes de l'exe (un par variante du logo).
pub const ICON_GROUPS: u16 = 4;

/// Groupe d'icônes demandé, borné à `1..=ICON_GROUPS` (autre → [`APP_ICON_ID`]).
#[must_use]
pub fn bounded_group(group: u16) -> u16 {
    if (1..=ICON_GROUPS).contains(&group) {
        group
    } else {
        APP_ICON_ID
    }
}

/// Bornes d'une taille d'icône demandée à Windows (pixels).
const MIN_ICON_PX: i32 = 16;
const MAX_ICON_PX: i32 = 256;

/// Tailles (petite, grande) à demander, chacune bornée à 16..=256 pixels
/// (une métrique système en échec vaut 0 : bornée elle aussi).
#[must_use]
pub fn icon_sizes(small: i32, big: i32) -> Option<(u32, u32)> {
    let bound = |v: i32| u32::try_from(v.clamp(MIN_ICON_PX, MAX_ICON_PX)).ok();
    Some((bound(small)?, bound(big)?))
}

/// Pose la petite et la grande icône de la fenêtre `hwnd` (fenêtre du thread
/// appelant), prises dans le groupe `group` (borné, [`bounded_group`]), à la
/// taille de son DPI. `true` si les deux sont posées ; jamais de panique ni
/// d'erreur propagée.
#[cfg(windows)]
#[must_use]
pub fn apply(hwnd: isize, group: u16) -> bool {
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowThreadProcessId, LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED,
        SM_CXICON, SM_CXSMICON, WM_SETICON,
    };

    if hwnd == 0 {
        return false;
    }
    let h = HWND(hwnd as *mut c_void);
    // Seulement une fenêtre EXISTANTE du thread appelant (jamais un envoi
    // bloquant vers un autre thread ou processus) : un HWND invalide donne 0,
    // jamais égal à l'identifiant d'un thread vivant.
    // SAFETY: les deux fonctions acceptent toute valeur (HWND invalide → 0) ;
    // aucun pointeur passé (`None` pour l'identifiant de processus).
    if unsafe { GetWindowThreadProcessId(h, None) != GetCurrentThreadId() } {
        return false;
    }
    // SAFETY: accepte tout HWND (0 si invalide, remplacé par 96) ; lecture seule.
    let dpi = match unsafe { GetDpiForWindow(h) } {
        0 => 96,
        d => d,
    };
    // SAFETY: indices de métriques constants et DPI non nul ; aucune mémoire passée.
    let (small, big) =
        unsafe { (GetSystemMetricsForDpi(SM_CXSMICON, dpi), GetSystemMetricsForDpi(SM_CXICON, dpi)) };
    let Some((small, big)) = icon_sizes(small, big) else {
        return false;
    };
    // SAFETY: nom nul = module de l'exe courant ; le handle n'est pas compté et
    // n'a pas à être libéré (le module vit autant que le processus).
    let Ok(module) = (unsafe { GetModuleHandleW(PCWSTR::null()) }) else {
        return false;
    };
    let instance = HINSTANCE::from(module);
    // Équivalent de MAKEINTRESOURCEW(groupe) : identifiant entier en guise de nom
    // (borné à 1..=ICON_GROUPS : jamais 0 ni une valeur prise pour un pointeur).
    let name = PCWSTR(std::ptr::without_provenance(usize::from(bounded_group(group))));

    let set = |which: u32, px: u32| -> bool {
        let Ok(px) = i32::try_from(px) else {
            return false;
        };
        // SAFETY: `instance` est le module de l'exe, `name` un identifiant entier
        // (jamais déréférencé comme chaîne) ; `LR_SHARED` : l'icône est possédée
        // et mise en cache par Windows, jamais libérée par nous (pas de
        // `DestroyIcon`). Ressource absente → `Err`, rien n'est posé.
        let Ok(icon) = (unsafe { LoadImageW(Some(instance), name, IMAGE_ICON, px, px, LR_SHARED) }) else {
            return false;
        };
        // SAFETY: `h` est une fenêtre du thread appelant (vérifié ci-dessus) :
        // `SendMessageW` appelle sa procédure de façon synchrone (détruite
        // entre-temps : sans effet) ; l'icône partagée reste valide tant que le
        // module est chargé, donc au-delà de la fenêtre. La valeur renvoyée
        // (icône précédente, partagée ou 0) n'est pas à nous.
        unsafe {
            SendMessageW(h, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.0 as isize)));
        }
        true
    };
    let small_set = set(ICON_SMALL, small);
    let big_set = set(ICON_BIG, big);
    small_set && big_set
}

#[cfg(not(windows))]
#[must_use]
pub fn apply(_hwnd: isize, _group: u16) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v51_icon_sizes_bounded() {
        assert_eq!(icon_sizes(16, 32), Some((16, 32)));
        assert_eq!(icon_sizes(24, 48), Some((24, 48)));
        assert_eq!(icon_sizes(32, 64), Some((32, 64)));
        assert_eq!(icon_sizes(20, 40), Some((20, 40)));
        assert_eq!(icon_sizes(0, 0), Some((16, 16)));
        assert_eq!(icon_sizes(-1, -32), Some((16, 16)));
        assert_eq!(icon_sizes(10_000, 10_000), Some((256, 256)));
        assert_eq!(icon_sizes(i32::MIN, i32::MAX), Some((16, 256)));
        assert_eq!(icon_sizes(i32::MAX, i32::MIN), Some((256, 16)));
        assert_eq!(icon_sizes(256, 257), Some((256, 256)));
        assert_eq!(icon_sizes(15, 16), Some((16, 16)));
    }

    #[test]
    fn v51_apply_refuses_null_and_invalid_windows() {
        for group in [0, 1, 4, 5, u16::MAX] {
            assert!(!apply(0, group));
            assert!(!apply(-1, group));
            assert!(!apply(0x7FFF_FFF0, group));
            assert!(!apply(isize::MAX, group));
        }
    }

    /// 7.1.0 : groupe hors de 1..=4 (0, 5, énorme) → groupe 1 (logo original).
    #[test]
    fn v71_icon_group_bounded() {
        for g in 1..=ICON_GROUPS {
            assert_eq!(bounded_group(g), g);
        }
        for g in [0, 5, 6, 0x00FF, 0x8000, u16::MAX] {
            assert_eq!(bounded_group(g), APP_ICON_ID, "{g}");
        }
    }

    /// Fenêtre d'un AUTRE processus (le bureau) : refusée avant tout envoi.
    #[test]
    #[cfg(windows)]
    fn v51_apply_refuses_foreign_window() {
        use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;
        // SAFETY: aucun argument ; renvoie le HWND du bureau, sans propriété.
        let desktop = unsafe { GetDesktopWindow() };
        assert_ne!(desktop.0 as isize, 0);
        assert!(!apply(desktop.0 as isize, APP_ICON_ID));
    }

    /// Vraie fenêtre (message seulement, invisible) mais exe de test SANS la
    /// ressource d'icône : `false`, sans panique, fenêtre intacte.
    #[test]
    #[cfg(windows)]
    fn v51_apply_without_resource_is_false() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, IsWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
        };
        // SAFETY: classe système « STATIC », fenêtre message seulement (parent
        // `HWND_MESSAGE`), créée et détruite sur ce thread.
        let h = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .unwrap();
        for group in [APP_ICON_ID, ICON_GROUPS, 0, u16::MAX] {
            assert!(!apply(h.0 as isize, group));
        }
        // SAFETY: `h` vient d'être créée sur ce thread.
        assert!(unsafe { IsWindow(Some(h)) }.as_bool());
        // SAFETY: `h` appartient à ce thread et n'est plus utilisée ensuite.
        unsafe { DestroyWindow(h) }.unwrap();
    }
}
