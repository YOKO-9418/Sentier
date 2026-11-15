//! V4 I — fenêtre hors écran : décision PURE (rectangle enregistré, liste des
//! moniteurs → rectangle corrigé). La géométrie est ramenée sur le moniteur
//! principal, centrée, d'au moins 800×500 (dans la limite de l'écran), quand
//! elle ne recouvre plus assez aucun moniteur (écran débranché, résolution
//! changée) ou qu'elle est absurde (plus grande que l'écran). Calculs en `i64`
//! (aucun dépassement), entrées hostiles bornées.

use sshclient_platform::monitors::{Monitor, Rect};

/// Taille minimale d'une fenêtre recentrée.
pub const MIN_W: i32 = 800;
pub const MIN_H: i32 = 500;
/// Recouvrement minimal avec un moniteur pour considérer la fenêtre visible
/// (assez pour attraper la barre de titre).
pub const MIN_VISIBLE_W: i64 = 120;
pub const MIN_VISIBLE_H: i64 = 40;

fn overlap(a: Rect, b: Rect) -> (i64, i64) {
    let (ax, ay, aw, ah) = (i64::from(a.x), i64::from(a.y), i64::from(a.w.max(0)), i64::from(a.h.max(0)));
    let (bx, by, bw, bh) = (i64::from(b.x), i64::from(b.y), i64::from(b.w.max(0)), i64::from(b.h.max(0)));
    let w = ((ax + aw).min(bx + bw) - ax.max(bx)).max(0);
    let h = ((ay + ah).min(by + bh) - ay.max(by)).max(0);
    (w, h)
}

fn clamp_i64(v: i64) -> i32 {
    i32::try_from(v.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(0)
}

/// Rectangle corrigé, ou `None` si la géométrie enregistrée convient (ou si
/// aucun moniteur n'est connu : rien n'est décidé). `os_visible` : verdict de
/// `MonitorFromRect` (une fenêtre qu'il juge hors écran est toujours recentrée).
#[must_use]
pub fn fix(saved: Rect, monitors: &[Monitor], os_visible: bool) -> Option<Rect> {
    let primary = monitors.iter().find(|m| m.primary).or_else(|| monitors.first())?.work;
    if primary.w <= 0 || primary.h <= 0 {
        return None;
    }
    // Moniteur le plus recouvert.
    let best = monitors
        .iter()
        .map(|m| (m.work, overlap(saved, m.work)))
        .max_by_key(|(_, (w, h))| w.saturating_mul(*h));
    let visible = os_visible
        && saved.w > 0
        && saved.h > 0
        && best.is_some_and(|(_, (w, h))| w >= MIN_VISIBLE_W && h >= MIN_VISIBLE_H);
    let fits = |m: Rect| saved.w <= m.w && saved.h <= m.h;
    match best {
        Some((m, _)) if visible && fits(m) => None,
        Some((m, _)) if visible => {
            // Visible mais plus grande que l'écran : réduite et gardée dedans.
            let w = saved.w.clamp(MIN_W.min(m.w), m.w);
            let h = saved.h.clamp(MIN_H.min(m.h), m.h);
            let x = i64::from(saved.x).clamp(i64::from(m.x), i64::from(m.x) + i64::from(m.w - w));
            let y = i64::from(saved.y).clamp(i64::from(m.y), i64::from(m.y) + i64::from(m.h - h));
            Some(Rect { x: clamp_i64(x), y: clamp_i64(y), w, h })
        }
        _ => {
            // Hors écran : centrée sur le moniteur principal.
            let m = primary;
            let w = saved.w.clamp(MIN_W.min(m.w), m.w);
            let h = saved.h.clamp(MIN_H.min(m.h), m.h);
            let x = i64::from(m.x) + i64::from(m.w - w) / 2;
            let y = i64::from(m.y) + i64::from(m.h - h) / 2;
            Some(Rect { x: clamp_i64(x), y: clamp_i64(y), w, h })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }
    fn mons() -> Vec<Monitor> {
        vec![
            Monitor { work: r(0, 0, 1920, 1040), primary: true },
            Monitor { work: r(1920, 0, 2560, 1400), primary: false },
        ]
    }

    #[test]
    fn visible() {
        assert_eq!(fix(r(100, 100, 1200, 760), &mons(), true), None);
        // Sur le second écran.
        assert_eq!(fix(r(2000, 50, 1200, 760), &mons(), true), None);
        // À cheval, assez visible.
        assert_eq!(fix(r(1500, 100, 1200, 760), &mons(), true), None);
    }

    #[test]
    fn offscreen_recentered() {
        // Second écran débranché : la fenêtre y était.
        let one = vec![Monitor { work: r(0, 0, 1920, 1040), primary: true }];
        assert_eq!(fix(r(2000, 50, 1200, 760), &one, false), Some(r(360, 140, 1200, 760)));
        // Presque hors écran (5 px visibles) : recentrée.
        assert_eq!(fix(r(1915, 1035, 1200, 760), &one, true), Some(r(360, 140, 1200, 760)));
        // Petite fenêtre hors écran : agrandie à 800×500.
        assert_eq!(fix(r(-5000, -5000, 300, 200), &one, false), Some(r(560, 270, 800, 500)));
        // Verdict du système « hors écran » : toujours recentrée.
        assert_eq!(fix(r(100, 100, 1200, 760), &one, false), Some(r(360, 140, 1200, 760)));
        // Moniteur principal décalé (coordonnées négatives).
        let neg = vec![Monitor { work: r(-1920, 0, 1920, 1080), primary: true }];
        assert_eq!(fix(r(500, 500, 1000, 600), &neg, false), Some(r(-1460, 240, 1000, 600)));
        // Aucun moniteur connu : rien n'est décidé.
        assert_eq!(fix(r(5000, 5000, 1000, 600), &[], false), None);
    }

    #[test]
    fn absurd_sizes() {
        let one = vec![Monitor { work: r(0, 0, 1920, 1040), primary: true }];
        // Plus grande que l'écran : réduite à l'écran, gardée dedans.
        assert_eq!(fix(r(0, 0, 16_000, 16_000), &one, true), Some(r(0, 0, 1920, 1040)));
        // Valeurs extrêmes : aucune panique, résultat dans l'écran.
        for s in [
            r(i32::MAX, i32::MAX, i32::MAX, i32::MAX),
            r(i32::MIN, i32::MIN, i32::MAX, i32::MAX),
            r(0, 0, 0, 0),
            r(0, 0, -5, -5),
            r(i32::MIN, 0, 1, 1),
        ] {
            let f = fix(s, &one, true).unwrap_or(s);
            assert!(f.w > 0 && f.h > 0 && f.w <= 1920 && f.h <= 1040, "{s:?} → {f:?}");
            assert!(f.x >= 0 && f.y >= 0 && f.x + f.w <= 1920 && f.y + f.h <= 1040, "{s:?} → {f:?}");
        }
        // Écran plus petit que 800×500 : taille de l'écran.
        let tiny = vec![Monitor { work: r(0, 0, 640, 480), primary: true }];
        assert_eq!(fix(r(5000, 0, 1200, 760), &tiny, false), Some(r(0, 0, 640, 480)));
        // Moniteur aberrant (taille nulle) : rien.
        assert_eq!(fix(r(0, 0, 100, 100), &[Monitor { work: r(0, 0, 0, 0), primary: true }], false), None);
    }
}
