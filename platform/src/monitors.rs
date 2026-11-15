//! V4 I — moniteurs (pixels physiques, coordonnées du bureau virtuel) : la
//! géométrie enregistrée de la fenêtre est-elle encore visible (écran
//! débranché, résolution changée) ? Aucune nouvelle crate : feature
//! `Win32_Graphics_Gdi` de `windows`, déjà présente.

/// Rectangle en pixels physiques.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Moniteur : zone de travail (hors barre des tâches), moniteur principal et
/// facteur d'échelle (PPP effectifs / 96, borné 0,5–8 ; 1 si inconnu).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub work: Rect,
    pub primary: bool,
    pub scale: f32,
}

/// Nombre de moniteurs retenus au plus (le reste est ignoré).
pub const MAX_MONITORS: usize = 32;

/// Le rectangle touche-t-il un moniteur (`MonitorFromRect` avec
/// `MONITOR_DEFAULTTONULL`) ? Dimensions nulles ou négatives : non.
#[cfg(windows)]
#[must_use]
pub fn rect_is_visible(r: Rect) -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTONULL};
    if r.w <= 0 || r.h <= 0 {
        return false;
    }
    let rc = RECT { left: r.x, top: r.y, right: r.x.saturating_add(r.w), bottom: r.y.saturating_add(r.h) };
    // SAFETY: `rc` est un RECT local valide pendant l'appel ; aucune donnée n'est
    // conservée par la fonction ; le HMONITOR renvoyé n'a pas à être libéré.
    let h = unsafe { MonitorFromRect(&raw const rc, MONITOR_DEFAULTTONULL) };
    !h.is_invalid()
}

#[cfg(not(windows))]
#[must_use]
pub fn rect_is_visible(_r: Rect) -> bool {
    true
}

/// Moniteurs connectés (≤ `MAX_MONITORS`) ; vide si l'énumération échoue.
#[cfg(windows)]
#[must_use]
pub fn list() -> Vec<Monitor> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

    const MONITORINFOF_PRIMARY: u32 = 1;

    // SAFETY (contrat du rappel) : appelé uniquement par `EnumDisplayMonitors`
    // ci-dessous, de façon synchrone, avec un `LPARAM` qui pointe vers `out`.
    unsafe extern "system" fn each(hm: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` est l'adresse du `Vec<Monitor>` local de `list`, vivant et
        // emprunté exclusivement pendant tout `EnumDisplayMonitors` (appel
        // synchrone, même thread) ; aucun autre accès n'a lieu pendant l'appel.
        let out = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        if out.len() >= MAX_MONITORS {
            return BOOL(0);
        }
        let mut mi = MONITORINFO {
            cbSize: u32::try_from(std::mem::size_of::<MONITORINFO>()).unwrap_or(40),
            ..Default::default()
        };
        // SAFETY: `hm` vient de l'énumération en cours ; `mi` est une structure
        // locale valide dont `cbSize` est renseigné.
        if unsafe { GetMonitorInfoW(hm, &raw mut mi) }.as_bool() {
            let w = mi.rcWork;
            let (mut dx, mut dy) = (0u32, 0u32);
            // SAFETY: `hm` vient de l'énumération en cours ; `dx`/`dy` sont des
            // entiers locaux valides pendant l'appel.
            let dpi = unsafe { GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &raw mut dx, &raw mut dy) };
            #[allow(clippy::cast_precision_loss)]
            let scale = if dpi.is_ok() && dx > 0 { (dx as f32 / 96.0).clamp(0.5, 8.0) } else { 1.0 };
            out.push(Monitor {
                work: Rect {
                    x: w.left,
                    y: w.top,
                    w: w.right.saturating_sub(w.left),
                    h: w.bottom.saturating_sub(w.top),
                },
                primary: mi.dwFlags & MONITORINFOF_PRIMARY != 0,
                scale,
            });
        }
        BOOL(1)
    }

    let mut out: Vec<Monitor> = Vec::new();
    // SAFETY: rappel `each` conforme à MONITORENUMPROC ; `LPARAM` porte l'adresse
    // de `out`, qui survit à l'appel synchrone ; aucun HDC ni rectangle de
    // découpe (tout le bureau virtuel).
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut out as isize)) };
    out
}

#[cfg(not(windows))]
#[must_use]
pub fn list() -> Vec<Monitor> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Le moniteur principal est visible ; un rectangle très loin ne l'est pas.
    #[test]
    fn primary_monitor_is_visible() {
        let mons = list();
        assert!(!mons.is_empty(), "au moins un moniteur");
        let p = mons.iter().find(|m| m.primary).copied().unwrap_or(mons[0]);
        assert!(p.work.w > 0 && p.work.h > 0);
        assert!((0.5..=8.0).contains(&p.scale));
        assert!(rect_is_visible(Rect { x: p.work.x + 10, y: p.work.y + 10, w: 200, h: 100 }));
        assert!(!rect_is_visible(Rect { x: 1_000_000, y: 1_000_000, w: 200, h: 100 }));
        assert!(!rect_is_visible(Rect { x: 0, y: 0, w: 0, h: 100 }));
        assert!(!rect_is_visible(Rect { x: i32::MAX - 5, y: i32::MAX - 5, w: i32::MAX, h: i32::MAX }));
    }
}
