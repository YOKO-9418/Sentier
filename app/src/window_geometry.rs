//! V4 I — fenêtre hors écran : décision PURE (position physique et taille
//! LOGIQUE enregistrées, moniteurs avec leur échelle → rectangle PHYSIQUE
//! corrigé). La fenêtre est ramenée sur le moniteur principal, centrée, d'au
//! moins 800×500 logiques (dans la limite de l'écran), quand elle ne recouvre
//! plus assez aucun moniteur (écran débranché, résolution changée) ou qu'elle
//! est plus grande que l'ensemble des écrans. V4 J (revue) : la taille logique
//! est convertie avec l'échelle du moniteur où se trouve la fenêtre (150 %,
//! 200 %…) ; une fenêtre à cheval sur deux écrans n'est pas réduite. Calculs en
//! `i64`/`f64` bornés, entrées hostiles sans panique.

use sshclient_platform::monitors::{Monitor, Rect};

/// Taille minimale (logique) d'une fenêtre recentrée.
pub const MIN_W: i32 = 800;
pub const MIN_H: i32 = 500;
/// Recouvrement minimal (physique) avec un moniteur pour considérer la fenêtre
/// visible (assez pour attraper la barre de titre).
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

/// Valeur logique → physique à l'échelle `s` (bornée à `i32`).
fn phys(v: i32, s: f32) -> i32 {
    let s = if s.is_finite() && s > 0.0 { f64::from(s) } else { 1.0 };
    let p = (f64::from(v) * s).round();
    if p >= f64::from(i32::MAX) {
        i32::MAX
    } else if p <= f64::from(i32::MIN) {
        i32::MIN
    } else {
        // Borné ci-dessus : conversion exacte.
        #[allow(clippy::cast_possible_truncation)]
        let r = p as i32;
        r
    }
}

fn contains(m: Rect, x: i32, y: i32) -> bool {
    let (x, y) = (i64::from(x), i64::from(y));
    x >= i64::from(m.x)
        && x < i64::from(m.x) + i64::from(m.w)
        && y >= i64::from(m.y)
        && y < i64::from(m.y) + i64::from(m.h)
}

/// Échelle du moniteur qui contient le coin de la fenêtre, sinon du principal.
fn scale_at(x: i32, y: i32, monitors: &[Monitor]) -> f32 {
    monitors
        .iter()
        .find(|m| contains(m.work, x, y))
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or_else(|| monitors.first())
        .map_or(1.0, |m| m.scale)
}

/// Rectangle physique de la géométrie enregistrée (pour `rect_is_visible`).
#[must_use]
pub fn physical_rect(pos: (i32, i32), logical: (i32, i32), monitors: &[Monitor]) -> Rect {
    let s = scale_at(pos.0, pos.1, monitors);
    Rect { x: pos.0, y: pos.1, w: phys(logical.0, s), h: phys(logical.1, s) }
}

/// Rectangle physique corrigé, ou `None` si la géométrie enregistrée convient
/// (ou si aucun moniteur n'est connu : rien n'est décidé). `os_visible` :
/// verdict de `MonitorFromRect` (une fenêtre jugée hors écran est recentrée).
#[must_use]
pub fn fix(pos: (i32, i32), logical: (i32, i32), monitors: &[Monitor], os_visible: bool) -> Option<Rect> {
    let primary = *monitors.iter().find(|m| m.primary).or_else(|| monitors.first())?;
    if primary.work.w <= 0 || primary.work.h <= 0 {
        return None;
    }
    let saved = physical_rect(pos, logical, monitors);
    let best =
        monitors.iter().map(|m| (*m, overlap(saved, m.work))).max_by_key(|(_, (w, h))| w.saturating_mul(*h));
    let visible = os_visible
        && saved.w > 0
        && saved.h > 0
        && best.is_some_and(|(_, (w, h))| w >= MIN_VISIBLE_W && h >= MIN_VISIBLE_H);
    // Enveloppe de tous les écrans : une fenêtre à cheval reste telle quelle.
    let (ux0, uy0, ux1, uy1) = monitors.iter().fold((i64::MAX, i64::MAX, i64::MIN, i64::MIN), |a, m| {
        let w = m.work;
        (
            a.0.min(i64::from(w.x)),
            a.1.min(i64::from(w.y)),
            a.2.max(i64::from(w.x) + i64::from(w.w)),
            a.3.max(i64::from(w.y) + i64::from(w.h)),
        )
    });
    let fits = i64::from(saved.w) <= ux1 - ux0 && i64::from(saved.h) <= uy1 - uy0;
    let place = |m: Monitor, centered: bool| {
        let w = phys(logical.0, m.scale).clamp(phys(MIN_W, m.scale).min(m.work.w), m.work.w);
        let h = phys(logical.1, m.scale).clamp(phys(MIN_H, m.scale).min(m.work.h), m.work.h);
        let (x, y) = if centered {
            (
                i64::from(m.work.x) + i64::from(m.work.w - w) / 2,
                i64::from(m.work.y) + i64::from(m.work.h - h) / 2,
            )
        } else {
            (
                i64::from(saved.x).clamp(i64::from(m.work.x), i64::from(m.work.x) + i64::from(m.work.w - w)),
                i64::from(saved.y).clamp(i64::from(m.work.y), i64::from(m.work.y) + i64::from(m.work.h - h)),
            )
        };
        Rect { x: clamp_i64(x), y: clamp_i64(y), w, h }
    };
    match best {
        Some(_) if visible && fits => None,
        // Visible mais plus grande que tous les écrans : réduite, gardée sur son écran.
        Some((m, _)) if visible => Some(place(m, false)),
        // Hors écran : centrée sur le moniteur principal.
        _ => Some(place(primary, true)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }
    fn m(work: Rect, primary: bool, scale: f32) -> Monitor {
        Monitor { work, primary, scale }
    }
    fn mons() -> Vec<Monitor> {
        vec![m(r(0, 0, 1920, 1040), true, 1.0), m(r(1920, 0, 2560, 1400), false, 1.0)]
    }

    #[test]
    fn visible() {
        assert_eq!(fix((100, 100), (1200, 760), &mons(), true), None);
        // Sur le second écran.
        assert_eq!(fix((2000, 50), (1200, 760), &mons(), true), None);
        // À cheval sur les deux écrans, plus large qu'un seul : NON réduite.
        assert_eq!(fix((1500, 100), (2200, 760), &mons(), true), None);
    }

    #[test]
    fn offscreen_recentered() {
        // Second écran débranché : la fenêtre y était.
        let one = vec![m(r(0, 0, 1920, 1040), true, 1.0)];
        assert_eq!(fix((2000, 50), (1200, 760), &one, false), Some(r(360, 140, 1200, 760)));
        // Presque hors écran (5 px visibles) : recentrée.
        assert_eq!(fix((1915, 1035), (1200, 760), &one, true), Some(r(360, 140, 1200, 760)));
        // Petite fenêtre hors écran : agrandie à 800×500.
        assert_eq!(fix((-5000, -5000), (300, 200), &one, false), Some(r(560, 270, 800, 500)));
        // Verdict du système « hors écran » : toujours recentrée.
        assert_eq!(fix((100, 100), (1200, 760), &one, false), Some(r(360, 140, 1200, 760)));
        // Moniteur principal décalé (coordonnées négatives).
        let neg = vec![m(r(-1920, 0, 1920, 1080), true, 1.0)];
        assert_eq!(fix((500, 500), (1000, 600), &neg, false), Some(r(-1460, 240, 1000, 600)));
        // Aucun moniteur connu : rien n'est décidé.
        assert_eq!(fix((5000, 5000), (1000, 600), &[], false), None);
        // V4 J : écran principal à 150 % : taille logique convertie (1200×760 → 1800×1140,
        // bornée à l'écran 2560×1400), centrée.
        let hi = vec![m(r(0, 0, 2560, 1400), true, 1.5)];
        assert_eq!(fix((9000, 0), (1200, 760), &hi, false), Some(r(380, 130, 1800, 1140)));
    }

    #[test]
    fn absurd_sizes() {
        let one = vec![m(r(0, 0, 1920, 1040), true, 1.0)];
        // Plus grande que l'écran : réduite à l'écran, gardée dedans.
        assert_eq!(fix((0, 0), (16_000, 16_000), &one, true), Some(r(0, 0, 1920, 1040)));
        // V4 J : à 150 %, 3000×2000 logiques = 4500×3000 physiques : réduite à l'écran.
        let hi = vec![m(r(0, 0, 3840, 2100), true, 1.5)];
        assert_eq!(fix((0, 0), (3000, 2000), &hi, true), Some(r(0, 0, 3840, 2100)));
        // Valeurs extrêmes (positions, tailles, échelles) : aucune panique, résultat dans l'écran.
        for (pos, size) in [
            ((i32::MAX, i32::MAX), (i32::MAX, i32::MAX)),
            ((i32::MIN, i32::MIN), (i32::MAX, i32::MAX)),
            ((0, 0), (0, 0)),
            ((0, 0), (-5, -5)),
            ((i32::MIN, 0), (1, 1)),
        ] {
            for s in [1.0_f32, 8.0, f32::NAN, 0.0] {
                let mon = vec![m(r(0, 0, 1920, 1040), true, s)];
                let f = fix(pos, size, &mon, true).unwrap_or(physical_rect(pos, size, &mon));
                assert!(f.w > 0 && f.h > 0 && f.w <= 1920 && f.h <= 1040, "{pos:?} {size:?} {s} → {f:?}");
                assert!(
                    f.x >= 0 && f.y >= 0 && f.x + f.w <= 1920 && f.y + f.h <= 1040,
                    "{pos:?} {size:?} → {f:?}"
                );
            }
        }
        // Écran plus petit que 800×500 : taille de l'écran.
        let tiny = vec![m(r(0, 0, 640, 480), true, 1.0)];
        assert_eq!(fix((5000, 0), (1200, 760), &tiny, false), Some(r(0, 0, 640, 480)));
        // Moniteur aberrant (taille nulle) : rien.
        assert_eq!(fix((0, 0), (100, 100), &[m(r(0, 0, 0, 0), true, 1.0)], false), None);
    }
}
