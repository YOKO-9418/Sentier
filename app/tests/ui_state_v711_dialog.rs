//! 7.1.1 (retour de test de l'utilisateur, 2026-12-12) : dans le dialogue de
//! confirmation de copie (une seule ligne de texte), les boutons touchaient le bord
//! bas de la carte (marge du pied coupée). Cause : la `ScrollView` Fluent du corps
//! impose 50 px minimum, plus que le corps ; la carte, calculée sur le corps seul,
//! était trop basse. Rendu RÉEL (thème clair) : distance entre le bas du bouton
//! principal (couleur d'accent) et le bord bas de la carte, dans la même colonne.
//! Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use sshclient_app::controller::dialogs::DialogSpec;

/// Couleurs du thème clair (`ui/theme.slint`) : accent (bouton principal Fluent) et bordure.
const ACCENT: (u8, u8, u8) = (0x00, 0x5f, 0xb8);
const BORDER: (u8, u8, u8) = (0xd0, 0xd0, 0xd0);

#[test]
fn v711_one_line_dialog_keeps_footer_margin() {
    harness::NO_CARET_BLINK.store(true, std::sync::atomic::Ordering::Relaxed);
    let h = Harness::new("v711-dialog");
    let _got = h.open_dialog(DialogSpec {
        title: "Copier".into(),
        text: "Une ligne.".into(),
        buttons: vec!["Copier".into(), "Annuler".into()],
        default: Some(0),
        ..DialogSpec::default()
    });
    let (w, ht, px) = h.render_rgba();
    let rgb = |x: usize, y: usize| {
        let p = px[y * w + x];
        (p.red, p.green, p.blue)
    };
    // Pixel d'accent le plus bas : bas du bouton principal (seul élément d'accent
    // pur, le reste de la fenêtre est assombri par le voile du dialogue).
    let (bx, by) = (0..ht)
        .rev()
        .find_map(|y| (0..w).find(|&x| rgb(x, y) == ACCENT).map(|x| (x, y)))
        .expect("bouton principal introuvable");
    let border = (by + 1..ht).find(|&y| rgb(bx, y) == BORDER).expect("bord bas de la carte introuvable");
    // Pied : 16 px de marge basse (`frame.slint`) ; avant correction : 3 px.
    assert!(border - by >= 14, "marge sous les boutons : {} px", border - by);
}
