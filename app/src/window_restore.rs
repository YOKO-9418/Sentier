//! 7.1.1 (retour de test de l'utilisateur) — fenêtre réduite puis restaurée :
//! décision PURE « faut-il forcer un rendu complet ? » d'après les tailles reçues.
//!
//! Cause `[lu]` (sources de `i-slint-backend-winit` 1.18.1 et 1.19.1, `renderer/sw.rs` ;
//! `softbuffer` 0.4.8, `backends/win32.rs`) : à la réduction, Slint demande un rendu
//! complet (`occluded` → `NewBuffer`), mais tout dessin fait PENDANT la réduction (perte
//! du focus…) le consomme ; à la restauration, l'âge du tampon vaut 1 (`ReusedBuffer`) :
//! seuls les éléments changés sont redessinés et présentés (`present_with_damage`),
//! alors que Windows a vidé la surface de la fenêtre (fond translucide visible à la place
//! du reste de l'interface). winit 0.30 n'émet pas `Occluded` sous Windows : la
//! réduction se voit à une taille NULLE, la restauration au retour d'une taille non nulle.

/// Suivi de la réduction de la fenêtre (un booléen, aucun minuteur).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RestoreWatch {
    minimized: bool,
}

impl RestoreWatch {
    /// Nouvelle taille physique de la fenêtre (évènement `Resized`). `true` une seule
    /// fois, quand la fenêtre REVIENT d'une taille nulle (réduite) à une taille non
    /// nulle : le rendu complet est alors à forcer.
    pub fn on_resized(&mut self, width: u32, height: u32) -> bool {
        let zero = width == 0 || height == 0;
        let restored = self.minimized && !zero;
        self.minimized = zero;
        restored
    }
}

/// Valeur suivante de la propriété Slint `repaint-epoch` : bascule 0 ↔ 1, jamais -1
/// (valeur qui peindrait le fond opaque sous l'interface) ni rien d'autre, même
/// partie d'une valeur inattendue.
#[must_use]
pub fn next_epoch(epoch: i32) -> i32 {
    if epoch == 0 {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v711_restore_after_minimize_only() {
        let mut w = RestoreWatch::default();
        // Première taille, redimensionnements, agrandissement : jamais.
        assert!(!w.on_resized(1100, 700));
        assert!(!w.on_resized(1200, 760));
        assert!(!w.on_resized(1920, 1032));
        // Réduction (taille nulle, une seule dimension suffit) : jamais à la réduction.
        assert!(!w.on_resized(0, 0));
        assert!(!w.on_resized(0, 0));
        // Restauration : une seule fois.
        assert!(w.on_resized(1920, 1032));
        assert!(!w.on_resized(1920, 1032));
        assert!(!w.on_resized(1919, 1032));
        // Largeur nulle seule = réduite aussi.
        assert!(!w.on_resized(0, 700));
        assert!(w.on_resized(1100, 700));
        assert!(!w.on_resized(1100, 0));
        assert!(w.on_resized(1100, 700));
    }

    #[test]
    fn v711_epoch_never_minus_one() {
        assert_eq!(next_epoch(0), 1);
        assert_eq!(next_epoch(1), 0);
        // Négatifs : valeurs inattendues ramenées dans {0, 1}.
        for e in [-1, 2, i32::MIN, i32::MAX] {
            let n = next_epoch(e);
            assert!(n == 0 || n == 1, "{e} -> {n}");
        }
    }
}
