//! V6 : zoom à la molette (logique pure, testée).
//!
//! - Ctrl+molette zoome quand l'option « Zoom à la molette » est active, même
//!   si le distant a demandé la souris (vim, tmux).
//! - « Molette seule = zoom » (désactivée par défaut) : la molette sans
//!   modificateur zoome seulement là où elle ferait défiler l'historique
//!   (écran principal, distant sans souris) ; vim, tmux, less gardent la molette.
//! - Les crans sont cumulés (un cran = `ZOOM_WHEEL_NOTCH` pixels logiques) puis
//!   appliqués UNE fois par image (minuteur monocoup), bornés.

use sshclient_core::limits::{MAX_ZOOM_STEPS_PER_FRAME, ZOOM_WHEEL_NOTCH};

/// Usage d'un évènement de molette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelUse {
    Zoom,
    /// Comportement d'avant la V6 (souris du distant, flèches, historique).
    Normal,
}

/// Options et état au moment de l'évènement.
#[derive(Debug, Clone, Copy, Default)]
pub struct WheelCtx {
    pub zoom_enabled: bool,
    pub plain_zoom: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// Le distant a demandé la souris.
    pub mouse_mode: bool,
    /// Écran alternatif (vim, less…).
    pub alt_screen: bool,
}

/// Décide de l'usage d'un évènement de molette.
#[must_use]
pub fn wheel_use(c: WheelCtx) -> WheelUse {
    if !c.zoom_enabled || c.alt {
        return WheelUse::Normal;
    }
    if c.ctrl && !c.shift {
        return WheelUse::Zoom;
    }
    if c.plain_zoom && !c.ctrl && !c.shift && !c.mouse_mode && !c.alt_screen {
        return WheelUse::Zoom;
    }
    WheelUse::Normal
}

/// Crans de molette cumulés en attente d'application (une fois par image).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ZoomAcc {
    residual: f32,
    steps: i32,
}

impl ZoomAcc {
    /// Ajoute un déplacement (pixels logiques ; positif = vers le haut =
    /// agrandir). Valeurs non finies ignorées ; crans bornés.
    pub fn push(&mut self, dy: f32) {
        if !dy.is_finite() {
            return;
        }
        let total = (self.residual + dy).clamp(-1.0e6, 1.0e6);
        let whole = (total / ZOOM_WHEEL_NOTCH).trunc();
        self.residual = total - whole * ZOOM_WHEEL_NOTCH;
        #[allow(clippy::cast_possible_truncation)]
        let w = whole as i32;
        self.steps = self.steps.saturating_add(w).clamp(-MAX_ZOOM_STEPS_PER_FRAME, MAX_ZOOM_STEPS_PER_FRAME);
    }

    /// Crans à appliquer maintenant (remis à zéro).
    pub fn take(&mut self) -> i32 {
        std::mem::take(&mut self.steps)
    }

    pub fn pending(&self) -> bool {
        self.steps != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sshclient_core::limits::{zoomed_font_px, DEFAULT_FONT_PX, MAX_FONT_PX, MIN_FONT_PX};

    fn ctx() -> WheelCtx {
        WheelCtx { zoom_enabled: true, ..WheelCtx::default() }
    }

    #[test]
    fn v6_wheel_rules_and_disabled_option() {
        // Option coupée : aucun effet, quels que soient les modificateurs.
        for ctrl in [false, true] {
            for plain in [false, true] {
                let c = WheelCtx { zoom_enabled: false, plain_zoom: plain, ctrl, ..WheelCtx::default() };
                assert_eq!(wheel_use(c), WheelUse::Normal);
            }
        }
        assert_eq!(wheel_use(WheelCtx { ctrl: true, ..ctx() }), WheelUse::Zoom);
        // Ctrl+molette zoome même en mode souris (vim, tmux) et en écran alternatif.
        assert_eq!(
            wheel_use(WheelCtx { ctrl: true, mouse_mode: true, alt_screen: true, ..ctx() }),
            WheelUse::Zoom
        );
        // Molette seule : historique par défaut.
        assert_eq!(wheel_use(ctx()), WheelUse::Normal);
        // Molette seule = zoom : seulement là où elle ferait défiler l'historique.
        let p = WheelCtx { plain_zoom: true, ..ctx() };
        assert_eq!(wheel_use(p), WheelUse::Zoom);
        assert_eq!(wheel_use(WheelCtx { mouse_mode: true, ..p }), WheelUse::Normal);
        assert_eq!(wheel_use(WheelCtx { alt_screen: true, ..p }), WheelUse::Normal);
        assert_eq!(wheel_use(WheelCtx { shift: true, ..p }), WheelUse::Normal);
        // Alt (AltGr = Ctrl+Alt) : jamais de zoom.
        assert_eq!(wheel_use(WheelCtx { ctrl: true, alt: true, ..ctx() }), WheelUse::Normal);
        assert_eq!(wheel_use(WheelCtx { ctrl: true, shift: true, ..ctx() }), WheelUse::Normal);
    }

    #[test]
    fn v6_notches_accumulate_within_a_frame_and_are_bounded() {
        let mut a = ZoomAcc::default();
        // Trois crans de souris dans la même image : un seul recalcul de +3.
        for _ in 0..3 {
            a.push(ZOOM_WHEEL_NOTCH);
        }
        assert!(a.pending());
        assert_eq!(a.take(), 3);
        assert!(!a.pending());
        assert_eq!(a.take(), 0);
        // Pavé tactile : petits déplacements cumulés.
        for _ in 0..5 {
            a.push(ZOOM_WHEEL_NOTCH / 5.0);
        }
        assert_eq!(a.take(), 1);
        a.push(-ZOOM_WHEEL_NOTCH * 2.5);
        assert_eq!(a.take(), -2);
        // Hostiles : NaN, infini, énorme → bornés, jamais de panique.
        a.push(f32::NAN);
        a.push(f32::INFINITY);
        assert_eq!(a.take(), 0);
        for _ in 0..1000 {
            a.push(1.0e9);
        }
        assert_eq!(a.take(), MAX_ZOOM_STEPS_PER_FRAME);
        a.push(-1.0e30);
        assert_eq!(a.take(), -MAX_ZOOM_STEPS_PER_FRAME);
        // Application bornée à la taille de police.
        assert_eq!(zoomed_font_px(DEFAULT_FONT_PX, 3), DEFAULT_FONT_PX + 3);
        assert_eq!(zoomed_font_px(MAX_FONT_PX, MAX_ZOOM_STEPS_PER_FRAME), MAX_FONT_PX);
        assert_eq!(zoomed_font_px(MIN_FONT_PX, -MAX_ZOOM_STEPS_PER_FRAME), MIN_FONT_PX);
    }
}
