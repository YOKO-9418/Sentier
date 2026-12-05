//! V7 — transparence de l'interface, plein écran, raccourcis de sessions :
//! état de l'interface RÉELLE (UI Slint + contrôleur) en headless, bac à
//! sable. Un seul banc par processus (plateforme Slint globale).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::platform::software_renderer::PremultipliedRgbaColor;
use slint::ComponentHandle;
use sshclient_app::controller::dialogs::DialogSpec;
use sshclient_app::controller::tabs::NewTab;
use sshclient_app::ui::{TermLook, UiLook};

#[test]
fn v7_ui_state() {
    let h = Harness::new("ui-state-v7");
    ui_translucency_composes_and_never_under_dialogs(&h);
}

/// Histogramme des alphas d'un rendu (prémultiplié, fond initial transparent).
struct Alphas {
    hist: [usize; 256],
    total: usize,
}

impl Alphas {
    fn of(px: &[PremultipliedRgbaColor]) -> Self {
        let mut hist = [0usize; 256];
        for p in px {
            hist[usize::from(p.alpha)] += 1;
        }
        Self { hist, total: px.len() }
    }
    fn min(&self) -> u8 {
        u8::try_from(self.hist.iter().position(|&n| n > 0).unwrap()).unwrap()
    }
    /// Part des pixels d'alpha dans `[lo, hi]` (pour mille).
    fn permille(&self, lo: u8, hi: u8) -> usize {
        self.hist[usize::from(lo)..=usize::from(hi)].iter().sum::<usize>() * 1000 / self.total
    }
}

fn render(h: &Harness) -> (usize, usize, Vec<PremultipliedRgbaColor>) {
    h.render_rgba()
}

/// Alpha maximal d'une bande horizontale `[y0, y1)` sur `[x0, x1)`.
fn band_max(px: &[PremultipliedRgbaColor], w: usize, x0: usize, x1: usize, y0: usize, y1: usize) -> u8 {
    (y0..y1).flat_map(|y| (x0..x1).map(move |x| px[y * w + x].alpha)).max().unwrap()
}

/// Porte GO / NO-GO de l'étape D, prouvée sur le VRAI rendu logiciel de
/// Slint : (1) le fond de la VUE FICHIERS (seul) se compose avec l'alpha de la
/// fenêtre à l'opacité réglée, une seule fois (aucun « trou » plus
/// transparent) ; (2) le texte reste opaque ; (3) sous tout dialogue autre
/// que les Réglages, verrouillée, ou si DWM refuse la transparence : TOUS les
/// pixels sont opaques ; (4) barres, menus, panneau latéral : toujours opaques ;
/// (5) vue Fichiers à 100 % : comportement V6 (opaque hors
/// terminal).
fn ui_translucency_composes_and_never_under_dialogs(h: &Harness) {
    // Départ : rien de translucide.
    let (_, _, px) = render(h);
    assert_eq!(Alphas::of(&px).min(), 255, "défaut : fenêtre opaque");

    // Réglage par l'interface réelle : 60 %. En headless, DWM refuse la
    // transparence → repli opaque (TermLook.clear faux) : tout reste opaque.
    h.app.prefs_open();
    h.pump(40);
    h.ui.set_prefs_ui_opacity(62.0);
    h.app.appearance_preview();
    assert!((h.ui.get_prefs_ui_opacity() - 60.0).abs() < f32::EPSILON, "pas de 5 %");
    h.app.prefs_apply();
    h.pump(40);
    assert_eq!(h.app.settings_snapshot().ui_opacity, 60);
    assert!((h.ui.global::<UiLook>().get_opacity() - 0.6).abs() < 1e-6);
    assert!(!h.ui.global::<TermLook>().get_clear(), "jamais transparent sans accord de DWM");
    assert!((h.ui.global::<UiLook>().get_alpha() - 1.0).abs() < f32::EPSILON);
    let (_, _, px) = render(h);
    assert_eq!(Alphas::of(&px).min(), 255, "DWM refusé : opaque");

    // DWM accepté (simulé) : fenêtre translucide, aucun modal, AUCUNE vue
    // Fichiers : rien de translucide (barres, panneau latéral, groupe vide).
    h.ui.global::<TermLook>().set_clear(true);
    h.pump(40);
    assert!(h.ui.get_term_see_through());
    assert!((h.ui.global::<UiLook>().get_alpha() - 0.6).abs() < 1e-6, "vue Fichiers à 60 %");
    assert_eq!(Alphas::of(&render(h).2).min(), 255, "sans vue Fichiers : tout opaque (barres, panneaux)");

    // Onglet Fichiers ouvert (la connexion échoue, la vue reste affichée).
    h.app.open_session("demo", NewTab::Files, false, 0);
    h.pump(200);
    let (w, hh, px) = render(h);
    let a = Alphas::of(&px);
    let want = 153; // 0,6 × 255
    eprintln!(
        "alpha min {} ; ≈60 % : {} ‰ ; opaques : {} ‰ ; 0 : {} ‰",
        a.min(),
        a.permille(want - 2, want + 2),
        a.permille(255, 255),
        a.permille(0, 0)
    );
    assert!(a.min() >= want - 2, "aucun trou plus transparent que l'opacité réglée : {}", a.min());
    assert!(a.permille(want - 2, want + 2) >= 200, "le fond de la vue Fichiers à 60 %");
    assert!(a.permille(255, 255) >= 150, "le reste de l'interface opaque");
    // Barre de menus (haut), barre d'état (bas), panneau latéral (gauche) :
    // TOUS leurs pixels opaques, comme en V6.
    let row_min = |y: usize, x0: usize, x1: usize| (x0..x1).map(|x| px[y * w + x].alpha).min().unwrap();
    assert_eq!(row_min(14, 0, w), 255, "barre de menus opaque");
    assert_eq!(row_min(hh - 4, 0, w), 255, "barre d'état opaque");
    assert_eq!((60..hh - 60).map(|y| px[y * w + 100].alpha).min().unwrap(), 255, "panneau latéral opaque");
    // Texte de la barre de menus opaque (témoin).
    assert_eq!(band_max(&px, w, 4, 80, 4, 24), 255);

    // Réglages seuls (aperçu en direct) : toujours translucide.
    h.app.prefs_open();
    h.pump(40);
    assert!(h.ui.get_term_see_through());
    assert!(Alphas::of(&render(h).2).min() < 255, "Réglages seuls : aperçu translucide");
    h.app.prefs_cancel();
    h.pump(40);

    // Tout autre dialogue (clé d'hôte, mot de passe, confirmation…) : TOUT opaque.
    let _ = h.open_dialog(DialogSpec {
        title: "Clé d'hôte".into(),
        text: "x".into(),
        buttons: vec!["Refuser".into()],
        ..DialogSpec::default()
    });
    assert!(!h.ui.get_term_see_through());
    assert!((h.ui.global::<UiLook>().get_alpha() - 1.0).abs() < f32::EPSILON);
    assert_eq!(Alphas::of(&render(h).2).min(), 255, "dialogue : aucun pixel translucide");
    h.key(slint::SharedString::from(slint::platform::Key::Escape));
    assert!(!h.ui.get_dialog_visible());
    assert!(Alphas::of(&render(h).2).min() < 255, "dialogue fermé : translucide à nouveau");

    // Verrouillage : tout opaque.
    h.app.lock_now();
    h.pump(60);
    assert!(!h.ui.get_unlocked());
    assert_eq!(Alphas::of(&render(h).2).min(), 255, "verrouillé : aucun pixel translucide");
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()));

    // Vue Fichiers à 100 % (console seule translucide, comportement V6) : opaque
    // hors terminal (aucun terminal ouvert ici, vue Fichiers affichée).
    h.ui.global::<UiLook>().set_opacity(1.0);
    h.pump(40);
    assert!(h.ui.get_term_see_through());
    assert_eq!(Alphas::of(&render(h).2).min(), 255, "vue Fichiers à 100 % : comme en V6");

    // Retour à l'état de départ.
    h.ui.global::<TermLook>().set_clear(false);
    h.app.prefs_open();
    h.pump(30);
    h.app.appearance_reset_ui();
    h.app.prefs_apply();
    h.pump(30);
    assert_eq!(h.app.settings_snapshot().ui_opacity, 100);
}
