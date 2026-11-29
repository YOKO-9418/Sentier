//! V6 — transparence du fond de la fenêtre (DWM).
//!
//! Slint 1.18.1 crée la fenêtre winit avec `transparent = false` quand la
//! fenêtre a une barre de menus native (`muda`, contournement #8793 de Slint),
//! donc sans « flou derrière » : le respect du canal alpha est activé ICI,
//! après la création, par `DwmEnableBlurBehindWindow` (région VIDE : aucun
//! flou, seulement l'alpha des pixels respecté), et coupé de même. La barre de
//! titre n'est pas touchée.
//!
//! Spike V6 (étape B) : fond translucide et bascule à chaud confirmés
//! visuellement par l'utilisateur, CPU 0 ms, +0,2 Mio. Matériau acrylique
//! (`DWMWA_SYSTEMBACKDROP_TYPE`, Windows 11 22H2+) en option : il s'applique à
//! TOUTE la fenêtre, barre de titre comprise ; coupé, la fenêtre revient au
//! défaut de Windows (`DWMSBT_AUTO`).
//!
//! Les fonctions refusent un HWND nul ou d'un autre thread, ne paniquent
//! jamais et renvoient `false` en cas d'échec.

/// `hwnd` est-elle une fenêtre existante du thread appelant ?
#[cfg(windows)]
fn own_window(hwnd: isize) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    if hwnd == 0 {
        return None;
    }
    let h = HWND(hwnd as *mut std::ffi::c_void);
    // SAFETY: les deux fonctions acceptent toute valeur (HWND invalide → 0) ;
    // aucun pointeur passé (`None` pour l'identifiant de processus).
    let mine = unsafe { GetWindowThreadProcessId(h, None) == GetCurrentThreadId() };
    mine.then_some(h)
}

/// Active (ou coupe) le respect du canal alpha de la fenêtre par DWM.
/// `true` si DWM a accepté.
#[cfg(windows)]
#[must_use]
pub fn set_transparent(hwnd: isize, on: bool) -> bool {
    use windows::Win32::Graphics::Dwm::{
        DwmEnableBlurBehindWindow, DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND,
    };
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, HGDIOBJ};
    let Some(h) = own_window(hwnd) else { return false };
    if !on {
        // Coupure : seul l'indicateur (une région avec `fEnable = FALSE` est
        // refusée par DWM, E_INVALIDARG constaté par le test).
        let bb = DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE, fEnable: false.into(), ..Default::default() };
        // SAFETY: `h` est une fenêtre du thread appelant ; `bb` est une structure
        // locale valide pendant l'appel, sans région.
        return unsafe { DwmEnableBlurBehindWindow(h, &bb) }.is_ok();
    }
    // Région VIDE : aucun flou.
    // SAFETY: crée une région GDI possédée par nous, détruite ci-dessous.
    let rgn = unsafe { CreateRectRgn(0, 0, -1, -1) };
    if rgn.is_invalid() {
        return false;
    }
    let bb = DWM_BLURBEHIND {
        dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
        fEnable: true.into(),
        hRgnBlur: rgn,
        fTransitionOnMaximized: false.into(),
    };
    // SAFETY: `h` est une fenêtre du thread appelant ; `bb` est une structure
    // locale valide pendant l'appel ; DWM copie la région (il ne la garde pas).
    let ok = unsafe { DwmEnableBlurBehindWindow(h, &bb) }.is_ok();
    // SAFETY: région créée ci-dessus, plus utilisée ; libérée une seule fois.
    let _ = unsafe { DeleteObject(HGDIOBJ(rgn.0)) };
    ok
}

#[cfg(not(windows))]
#[must_use]
pub fn set_transparent(_hwnd: isize, _on: bool) -> bool {
    false
}

/// Premier build de Windows où `DWMWA_SYSTEMBACKDROP_TYPE` existe (11 22H2).
pub const MIN_BACKDROP_BUILD: u32 = 22_621;

/// Numéro de build de Windows lu à l'exécution (`RtlGetVersion`, qui ne
/// dépend pas du manifeste comme `GetVersionEx`) ; 0 si illisible.
#[cfg(windows)]
#[must_use]
pub fn os_build() -> u32 {
    use windows::Wdk::System::SystemServices::RtlGetVersion;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
    let Ok(size) = u32::try_from(std::mem::size_of::<OSVERSIONINFOW>()) else {
        return 0;
    };
    let mut v = OSVERSIONINFOW { dwOSVersionInfoSize: size, ..Default::default() };
    // SAFETY: `v` est une structure locale valide dont le champ de taille est
    // renseigné comme l'exige la fonction ; elle n'écrit que dans `v`.
    let status = unsafe { RtlGetVersion(&mut v) };
    if status.is_ok() {
        v.dwBuildNumber
    } else {
        0
    }
}

/// Le matériau acrylique est-il disponible sur ce Windows ?
#[cfg(windows)]
#[must_use]
pub fn acrylic_supported() -> bool {
    os_build() >= MIN_BACKDROP_BUILD
}

/// Pose le matériau acrylique (`DWMSBT_TRANSIENTWINDOW`) ou rend à Windows
/// son choix par défaut (`DWMSBT_AUTO` : JAMAIS `DWMSBT_NONE`, qui donnait à
/// la fenêtre l'aspect d'une fenêtre inactive, constat de l'utilisateur).
/// `false` si non pris en charge (build < 22621) ou refusé par DWM.
/// L'acrylique s'applique à toute la fenêtre, barre de titre comprise
/// (comportement de Windows ; la barre de menus, dessinée par Sentier, reste opaque).
#[cfg(windows)]
#[must_use]
pub fn set_acrylic(hwnd: isize, on: bool) -> bool {
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMSBT_AUTO, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    };
    let Some(h) = own_window(hwnd) else { return false };
    if !acrylic_supported() {
        return false;
    }
    let v = if on { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_AUTO };
    let Ok(size) = u32::try_from(std::mem::size_of_val(&v)) else { return false };
    // SAFETY: `h` est une fenêtre du thread appelant ; `v` (entier 32 bits)
    // vit pendant l'appel et `size` est exactement sa taille.
    unsafe { DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, std::ptr::from_ref(&v).cast(), size) }
        .is_ok()
}

#[cfg(not(windows))]
#[must_use]
pub fn acrylic_supported() -> bool {
    false
}

#[cfg(not(windows))]
#[must_use]
pub fn set_acrylic(_hwnd: isize, _on: bool) -> bool {
    false
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn v6_null_or_foreign_windows_refused() {
        for on in [true, false] {
            assert!(!set_transparent(0, on));
            assert!(!set_transparent(-1, on));
            assert!(!set_transparent(0x7fff_fff0, on));
        }
        // Fenêtre du bureau : n'appartient pas à ce thread → refusée sans appel DWM.
        // SAFETY: sans argument ; renvoie le HWND du bureau.
        let desk = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
        assert!(!set_transparent(desk.0 as isize, true));
        assert!(!set_acrylic(desk.0 as isize, true));
        assert!(!set_acrylic(0, true));
        let b = os_build();
        assert!(b > 0, "build illisible");
        assert_eq!(acrylic_supported(), b >= MIN_BACKDROP_BUILD);
    }

    /// Vraie fenêtre de premier niveau (invisible) du thread du test : DWM
    /// accepte la transparence, activée puis coupée, plusieurs fois.
    #[test]
    fn v6_real_window_transparency_toggle() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
        };
        // SAFETY: classe système « STATIC », fenêtre de premier niveau NON
        // visible, créée puis détruite sur ce thread.
        let h = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                200,
                100,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let hw = h.0 as isize;
        for _ in 0..3 {
            assert!(set_transparent(hw, true));
            assert_eq!(set_acrylic(hw, true), acrylic_supported());
            assert_eq!(set_acrylic(hw, false), acrylic_supported());
            assert!(set_transparent(hw, false));
        }
        // SAFETY: `h` appartient à ce thread et n'est plus utilisée ensuite.
        unsafe { DestroyWindow(h) }.unwrap();
        // Détruite : refusée (plus une fenêtre du thread), sans panique.
        assert!(!set_transparent(hw, true));
        assert!(!set_acrylic(hw, true));
    }
}
