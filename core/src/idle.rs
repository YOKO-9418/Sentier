//! Verrouillage manuel et automatique (V2-F2), indépendant de l'UI.
//!
//! - L'activité de l'utilisateur ne fait que mettre à jour un horodatage
//!   (aucun minuteur touché à chaque entrée).
//! - UN minuteur monocoup est armé pour l'échéance ; à son déclenchement,
//!   s'il y a eu activité entre-temps, il est réarmé pour le temps restant,
//!   sinon l'application est verrouillée. Aucune interrogation périodique.
//! - Le temps est passé en paramètre : automate testable sans attendre.

use std::time::{Duration, Instant};

use crate::limits::MAX_AUTOLOCK_MIN;

/// Décision au déclenchement du minuteur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerAction {
    /// Inactivité atteinte : verrouiller.
    Lock,
    /// Activité récente : réarmer le minuteur pour ce délai.
    Rearm(Duration),
    /// Rien à faire (désactivé, déjà verrouillé, minuteur périmé).
    Nothing,
}

#[derive(Debug, Clone)]
pub struct IdleLock {
    timeout: Option<Duration>,
    last_activity: Instant,
    locked: bool,
    /// Génération du minuteur armé (`None` : aucun).
    armed: Option<u64>,
    gen: u64,
    /// Nombre total d'armements (diagnostic et tests : stable au repos).
    arms: u64,
}

/// Délai d'inactivité pour un réglage en minutes (0 = désactivé, borné).
pub fn timeout_of(minutes: u32) -> Option<Duration> {
    (minutes > 0).then(|| Duration::from_secs(u64::from(minutes.min(MAX_AUTOLOCK_MIN)).saturating_mul(60)))
}

impl Default for IdleLock {
    /// Désactivé (0 minute) jusqu'au premier réglage.
    fn default() -> Self {
        Self::new(0, Instant::now())
    }
}

impl IdleLock {
    pub fn new(minutes: u32, now: Instant) -> Self {
        Self { timeout: timeout_of(minutes), last_activity: now, locked: false, armed: None, gen: 0, arms: 0 }
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn arms(&self) -> u64 {
        self.arms
    }

    /// Minuteur actuellement armé (génération).
    pub fn armed(&self) -> Option<u64> {
        self.armed
    }

    /// Entrée utilisateur : simple horodatage.
    pub fn activity(&mut self, now: Instant) {
        if !self.locked {
            self.last_activity = now;
        }
    }

    fn remaining(&self, now: Instant) -> Option<Duration> {
        let t = self.timeout?;
        Some(t.saturating_sub(now.saturating_duration_since(self.last_activity)))
    }

    /// Arme le minuteur s'il ne l'est pas : renvoie (génération, délai).
    pub fn arm(&mut self, now: Instant) -> Option<(u64, Duration)> {
        if self.locked || self.armed.is_some() {
            return None;
        }
        let d = self.remaining(now)?;
        self.gen = self.gen.wrapping_add(1);
        self.armed = Some(self.gen);
        self.arms = self.arms.saturating_add(1);
        Some((self.gen, d))
    }

    /// Nouveau réglage : l'ancien minuteur devient périmé, un nouveau est armé.
    pub fn set_minutes(&mut self, minutes: u32, now: Instant) -> Option<(u64, Duration)> {
        self.timeout = timeout_of(minutes);
        self.armed = None;
        self.arm(now)
    }

    /// Déclenchement du minuteur de génération `gen`.
    pub fn on_timer(&mut self, gen: u64, now: Instant) -> TimerAction {
        if self.armed != Some(gen) {
            return TimerAction::Nothing;
        }
        self.armed = None;
        if self.locked {
            return TimerAction::Nothing;
        }
        match self.remaining(now) {
            None => TimerAction::Nothing,
            Some(d) if d.is_zero() => {
                self.locked = true;
                TimerAction::Lock
            }
            Some(_) => match self.arm(now) {
                Some((_, d)) => TimerAction::Rearm(d),
                None => TimerAction::Nothing,
            },
        }
    }

    /// Verrouillage manuel (« Verrouiller maintenant »).
    pub fn lock_now(&mut self) {
        self.locked = true;
        self.armed = None;
    }

    /// Déverrouillage réussi : l'inactivité repart de zéro.
    pub fn unlocked(&mut self, now: Instant) -> Option<(u64, Duration)> {
        self.locked = false;
        self.last_activity = now;
        self.armed = None;
        self.arm(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn auto_lock_after_inactivity() {
        let t0 = Instant::now();
        let mut l = IdleLock::new(10, t0);
        let (g, d) = l.arm(t0).unwrap();
        assert_eq!(d, 10 * MIN);
        // Un seul minuteur : pas de second armement.
        assert!(l.arm(t0 + MIN).is_none());
        assert_eq!(l.on_timer(g, t0 + 10 * MIN), TimerAction::Lock);
        assert!(l.is_locked());
        // Verrouillé : activité ignorée, aucun armement.
        l.activity(t0 + 11 * MIN);
        assert!(l.arm(t0 + 11 * MIN).is_none());
        assert_eq!(l.arms(), 1);
    }

    #[test]
    fn activity_postpones_deadline_with_one_rearm() {
        let t0 = Instant::now();
        let mut l = IdleLock::new(10, t0);
        let (g, _) = l.arm(t0).unwrap();
        // Activités nombreuses : aucun minuteur touché.
        for i in 1..=100u32 {
            l.activity(t0 + Duration::from_secs(u64::from(i) * 3));
        }
        assert_eq!(l.arms(), 1);
        // Dernière activité à 300 s : réarmement pour 300 s restantes.
        match l.on_timer(g, t0 + 10 * MIN) {
            TimerAction::Rearm(d) => assert_eq!(d, Duration::from_secs(300)),
            other => panic!("{other:?}"),
        }
        assert_eq!(l.arms(), 2);
        let g2 = l.armed().unwrap();
        assert_eq!(l.on_timer(g2, t0 + 15 * MIN), TimerAction::Lock);
    }

    #[test]
    fn manual_lock_unlock_disabled_and_stale_timers() {
        let t0 = Instant::now();
        let mut l = IdleLock::new(0, t0);
        assert!(l.arm(t0).is_none(), "0 = désactivé");
        l.lock_now();
        assert!(l.is_locked());
        assert!(l.unlocked(t0).is_none());
        assert!(!l.is_locked());
        // Réglage changé : l'ancien minuteur est périmé.
        let (g1, _) = l.set_minutes(5, t0).unwrap();
        let (g2, d2) = l.set_minutes(1, t0).unwrap();
        assert_eq!(d2, MIN);
        assert_eq!(l.on_timer(g1, t0 + 5 * MIN), TimerAction::Nothing);
        assert_eq!(l.on_timer(g2, t0 + MIN), TimerAction::Lock);
        // Déverrouillage : l'inactivité repart de zéro, un seul minuteur.
        let (g3, d3) = l.unlocked(t0 + 2 * MIN).unwrap();
        assert_eq!(d3, MIN);
        assert_eq!(l.on_timer(g3, t0 + 3 * MIN), TimerAction::Lock);
        // Borne : au plus 240 min.
        assert_eq!(timeout_of(10_000), Some(240 * MIN));
        assert_eq!(timeout_of(0), None);
    }

    #[test]
    fn at_rest_arms_are_stable() {
        // Au repos (aucune activité), après le verrouillage, plus aucun armement.
        let t0 = Instant::now();
        let mut l = IdleLock::new(1, t0);
        let (g, _) = l.arm(t0).unwrap();
        assert_eq!(l.on_timer(g, t0 + MIN), TimerAction::Lock);
        let before = l.arms();
        for i in 0..1000u64 {
            assert!(l.arm(t0 + Duration::from_secs(60 + i)).is_none());
        }
        assert_eq!(l.arms(), before);
    }
}
