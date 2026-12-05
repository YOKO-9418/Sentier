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
    session_switching_keys_and_focus(&h);
    fullscreen_toggle_keys_and_safety(&h);
    clean_view_toggle_and_safety(&h);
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

fn fs(h: &Harness) -> bool {
    h.ui.window().is_fullscreen()
}

/// Libellé de l'entrée « fullscreen » du menu Affichage (construit à l'ouverture).
fn view_menu_label(h: &Harness) -> String {
    use slint::Model;
    h.app.main_menu(1, 0.0, 0.0);
    h.pump(30);
    let e = h.ui.get_ctx_menu_entries();
    let label = e.iter().find(|x| x.id == "fullscreen").map(|x| x.label.to_string()).unwrap_or_default();
    h.app.menu_close();
    h.pump(30);
    label
}

/// Étape E : F11 (défaut) bascule plein écran ↔ fenêtré, par le vrai clavier ;
/// Échap ne quitte pas ; rien sous un dialogue ni verrouillé (le dialogue et
/// l'écran de verrouillage restent affichés, la fenêtre reste en plein écran) ;
/// menu Affichage ; réassignable ; géométrie fenêtrée gardée pour
/// l'enregistrement ; jamais enregistré.
fn fullscreen_toggle_keys_and_safety(h: &Harness) {
    use slint::platform::Key;
    assert!(!fs(h), "démarrage fenêtré");
    let before = h.app.settings_snapshot();
    assert_eq!(view_menu_label(h), "Plein écran");

    h.key(Key::F11);
    assert!(fs(h), "F11 : plein écran");
    assert_eq!(view_menu_label(h), "Quitter le plein écran");
    // Échap n'en sort pas.
    h.key(Key::Escape);
    assert!(fs(h), "Échap ne quitte pas le plein écran");
    // Géométrie enregistrable = celle d'avant (jamais l'écran entier).
    let snap = h.app.settings_snapshot();
    assert_eq!(
        (snap.window_width, snap.window_height, snap.window_x, snap.window_y, snap.maximized),
        (before.window_width, before.window_height, before.window_x, before.window_y, before.maximized)
    );

    h.key(Key::F11);
    assert!(!fs(h), "F11 : retour fenêtré");

    // Correctif V7 (trouvé ici) : Ctrl tenu PUIS Maj (code Slint U+0010) était
    // lu « Ctrl+Maj+P » et ouvrait la palette ; Ctrl+Maj puis Win (U+0017) =
    // « Ctrl+Maj+W » ; touches de modificateur seules : aucun effet.
    let tabs = |h: &Harness| h.app.st.borrow().groups.iter().map(|g| g.order.len()).sum::<usize>();
    let before_tabs = tabs(h);
    assert!(before_tabs >= 1, "onglet Fichiers ouvert (étape D)");
    for m in [Key::Shift, Key::ControlR, Key::Meta] {
        h.chord(&[Key::Control, Key::Shift], m);
        assert!(!h.app.keys_blocked() && !h.ui.get_palette_visible(), "{m:?} : aucune palette ni dialogue");
    }
    h.chord(&[Key::Control], Key::Shift);
    assert!(!h.ui.get_palette_visible(), "Ctrl puis Maj : pas de palette");
    assert_eq!(tabs(h), before_tabs, "Ctrl+Maj puis Win : aucun onglet fermé");

    // Réassignable : Maj+F11 (Ctrl+Maj+F11 = mode épuré ; Ctrl+Alt+F11 : le
    // banc ne fournit pas le texte sans modificateurs, Slint y voit AltGr) ; F11 ne
    // bascule plus (et n'est plus consommé).
    {
        use sshclient_core::shortcuts::{Combo, Command, Owner};
        let o = Owner::Command(Command::ToggleFullscreen);
        h.app.st.borrow_mut().act.set_combo(o, Combo::parse("Maj+F11").ok());
        h.key(Key::F11);
        assert!(!fs(h), "F11 libéré");
        h.chord(&[Key::Shift], Key::F11);
        assert!(fs(h), "nouveau raccourci");
        h.chord(&[Key::Shift], Key::F11);
        assert!(!fs(h));
        h.app.st.borrow_mut().act.set_combo(o, Combo::parse("F11").ok());
    }

    h.key(Key::F11);
    assert!(fs(h), "défaut F11 rétabli");

    // Dialogue (clé d'hôte, confirmation…) en plein écran : affiché, F11
    // sans effet, Échap ferme le DIALOGUE et la fenêtre reste en plein écran.
    let _ = h.open_dialog(DialogSpec {
        title: "Clé d'hôte".into(),
        text: "x".into(),
        buttons: vec!["Refuser".into()],
        ..DialogSpec::default()
    });
    h.key(Key::F11);
    assert!(fs(h) && h.ui.get_dialog_visible(), "sous un dialogue : aucune bascule");
    h.key(Key::Escape);
    assert!(!h.ui.get_dialog_visible());
    assert!(fs(h));

    // Verrouillé : l'écran de verrouillage couvre tout ; F11 et le menu sans effet.
    h.app.lock_now();
    h.pump(60);
    assert!(!h.ui.get_unlocked());
    h.key(Key::F11);
    h.app.menu("fullscreen");
    h.app.fullscreen_toggle();
    assert!(fs(h), "verrouillé : aucune bascule");
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()));

    close_pending_dialogs(h);
    // Menu Affichage : même bascule.
    h.app.menu("fullscreen");
    h.pump(30);
    assert!(!fs(h), "menu : retour fenêtré");

    // 50 bascules : aucune fuite d'état, fin fenêtrée ; rien d'enregistré.
    for _ in 0..50 {
        h.app.fullscreen_toggle();
    }
    h.pump(30);
    assert!(!fs(h));
    let s = h.app.settings_snapshot();
    let json = serde_json::to_string(&s).unwrap();
    assert!(!json.contains("full") && !json.contains("plein"), "plein écran jamais enregistré");
    close_pending_dialogs(h);
    // Témoin du correctif : Ctrl+Maj+P tapé (lettre) ouvre toujours la palette.
    assert!(h.app.global_key("P", true, false, true, false));
    h.pump(40);
    assert!(h.ui.get_palette_visible(), "Ctrl+Maj+P (lettre) : palette");
    h.app.palette_close();
    assert!(!h.ui.get_palette_visible());
    // Fenêtre « Raccourcis » : la ligne « Plein écran » affiche la remarque
    // (touche consommée dans le terminal, Échap ne quitte pas, non enregistré).
    h.app.shortcuts_open();
    h.pump(40);
    let row = {
        use sshclient_core::shortcuts::{Command, Owner};
        h.app
            .st
            .borrow()
            .act
            .rows
            .iter()
            .position(|o| *o == Owner::Command(Command::ToggleFullscreen))
            .unwrap()
    };
    h.app.shortcuts_select(i32::try_from(row).unwrap());
    assert!(h.ui.get_shortcuts_message().contains("F11"), "remarque affichée");
    h.app.shortcuts_select(0);
    assert_eq!(h.ui.get_shortcuts_message(), "");
    h.app.shortcuts_close();
    h.pump(30);
}

/// Touche F11 telle que Slint la transmet à `global-key`.
fn f11() -> String {
    char::from(slint::platform::Key::F11).to_string()
}

/// Demande de l'utilisateur (porte E) : mode épuré (Ctrl+Maj+F11 par défaut,
/// réassignable) = UN seul raccourci pour tout : plein écran ET seules les
/// sessions ; le même raccourci rétablit l'état d'avant (fenêtré si le plein
/// écran venait de lui, plein écran gardé s'il était déjà là ; F11 entre-temps
/// reprend la main). Palette accessible ; rien sous un dialogue ni
/// verrouillé ; quitté au verrouillage (le plein écran reste, comme en E) ;
/// jamais enregistré. Les touches passent par `global_key` (gestionnaire du
/// `FocusScope` principal) : le focus du banc est perdu après un
/// déverrouillage (section 8 de `REPRISE.md`).
fn clean_view_toggle_and_safety(h: &Harness) {
    use sshclient_core::shortcuts::{Command, Owner};
    let csf11 = |h: &Harness| {
        let r = h.app.global_key(&f11(), true, false, true, false);
        h.pump(30);
        r
    };
    let plain_f11 = |h: &Harness| {
        let r = h.app.global_key(&f11(), false, false, false, false);
        h.pump(30);
        r
    };
    let state = |h: &Harness| (h.ui.get_clean_view(), fs(h));
    close_pending_dialogs(h);
    assert_eq!(state(h), (false, false), "démarrage : interface complète, fenêtrée");
    let before = h.app.settings_snapshot();
    let (w, _, full) = render(h);

    // Un seul raccourci : plein écran + sessions seules ; puis retour.
    assert!(csf11(h), "Ctrl+Maj+F11 consommé");
    assert_eq!(state(h), (true, true), "Ctrl+Maj+F11 : mode épuré EN plein écran");
    let (w2, _, clean) = render(h);
    let top = |px: &[PremultipliedRgbaColor], w: usize| {
        px[w * 10..w * 12].iter().map(|p| (p.red, p.green, p.blue)).collect::<Vec<_>>()
    };
    assert_ne!(top(&full, w), top(&clean, w2), "haut de fenêtre différent (barre de menus absente)");
    // La palette reste accessible.
    assert!(h.app.global_key("P", true, false, true, false));
    h.pump(40);
    assert!(h.ui.get_palette_visible(), "palette en mode épuré");
    h.app.palette_close();
    h.pump(30);
    assert!(csf11(h));
    assert_eq!(state(h), (false, false), "même raccourci : tout comme avant");
    let snap = h.app.settings_snapshot();
    assert_eq!(
        (snap.window_width, snap.window_height, snap.window_x, snap.window_y, snap.maximized),
        (before.window_width, before.window_height, before.window_x, before.window_y, before.maximized),
        "géométrie fenêtrée intacte"
    );

    // Déjà en plein écran (F11) : la sortie du mode épuré le garde.
    assert!(plain_f11(h));
    assert!(csf11(h));
    assert_eq!(state(h), (true, true));
    assert!(csf11(h));
    assert_eq!(state(h), (false, true), "plein écran d'avant gardé");
    assert!(plain_f11(h));
    assert_eq!(state(h), (false, false));

    // F11 pendant le mode épuré reprend la main sur le plein écran.
    assert!(csf11(h));
    assert!(plain_f11(h));
    assert_eq!(state(h), (true, false), "F11 : fenêtré, toujours épuré");
    assert!(plain_f11(h));
    assert!(csf11(h));
    assert_eq!(state(h), (false, true), "F11 a repris la main : plein écran gardé");
    assert!(plain_f11(h));
    assert_eq!(state(h), (false, false));

    // Sous un dialogue : aucune bascule (raccourci ni commande).
    assert!(csf11(h));
    let _ = h.open_dialog(DialogSpec {
        title: "Confirmation".into(),
        text: "x".into(),
        buttons: vec!["Annuler".into()],
        ..DialogSpec::default()
    });
    let _ = csf11(h);
    h.app.clean_view_toggle();
    assert_eq!(state(h), (true, true), "sous un dialogue : aucune bascule");
    h.app.dialog_button(0);
    h.pump(30);
    assert!(!h.ui.get_dialog_visible());
    // Menu Affichage : même bascule (sortie complète).
    h.app.menu("clean-view");
    h.pump(30);
    assert_eq!(state(h), (false, false), "menu : sortie complète");
    h.app.main_menu(1, 0.0, 0.0);
    h.pump(30);
    {
        use slint::Model;
        assert!(h.ui.get_ctx_menu_entries().iter().any(|x| x.id == "clean-view"), "entrée du menu Affichage");
    }
    h.app.menu_close();

    // Verrouillage : mode épuré quitté, plein écran gardé (Hello au-dessus) ;
    // verrouillé, aucune bascule ; après déverrouillage, le raccourci ne
    // quitte plus ce plein écran (F11 seul le fait).
    h.app.clean_view_toggle();
    assert_eq!(state(h), (true, true));
    h.app.lock_now();
    h.pump(60);
    assert_eq!(state(h), (false, true), "verrouillé : mode épuré quitté, plein écran gardé");
    h.app.clean_view_toggle();
    assert!(!h.ui.get_clean_view(), "verrouillé : aucune bascule");
    let before = active_pos(h);
    h.app.session_step(true);
    h.app.session_go(1);
    h.app.session_toggle_view();
    assert_eq!(active_pos(h), before, "verrouillé : aucune bascule de session");
    h.app.lock_hello();
    assert!(h.wait_for(5000, || h.ui.get_unlocked()));
    close_pending_dialogs(h);
    assert_eq!(state(h), (false, true), "déverrouillage : interface complète");
    h.app.clean_view_toggle();
    h.app.clean_view_toggle();
    assert_eq!(state(h), (false, true));
    h.app.fullscreen_toggle();
    assert_eq!(state(h), (false, false));

    // Jamais enregistré.
    h.app.clean_view_toggle();
    assert_eq!(state(h), (true, true));
    let json = serde_json::to_string(&h.app.settings_snapshot()).unwrap();
    assert!(
        !json.contains("clean") && !json.contains("epure") && !json.contains("full"),
        "jamais enregistré"
    );
    h.app.clean_view_toggle();
    assert_eq!(state(h), (false, false));
    // Fenêtre « Raccourcis » : remarque (comment en sortir).
    h.app.shortcuts_open();
    h.pump(40);
    let row = h.app.st.borrow().act.rows.iter().position(|o| *o == Owner::Command(Command::ToggleCleanView));
    h.app.shortcuts_select(i32::try_from(row.unwrap()).unwrap());
    assert!(h.ui.get_shortcuts_message().contains("Ctrl+Maj+P"), "remarque : sortie par la palette");
    h.app.shortcuts_close();
    h.pump(30);
}

/// Ferme les dialogues d'erreur asynchrones du banc (la session « demo »
/// pointe vers 127.0.0.1:1 : connexion refusée), qui bloquent à juste titre
/// tout raccourci.
fn close_pending_dialogs(h: &Harness) {
    h.pump(60);
    for _ in 0..5 {
        if !h.ui.get_dialog_visible() {
            return;
        }
        h.app.dialog_button(0);
        h.pump(60);
    }
    assert!(!h.ui.get_dialog_visible());
}

/// Laisse passer les échecs de connexion ASYNCHRONES du banc (session
/// « demo » : port 1) et ferme leurs dialogues.
fn settle_dialogs(h: &Harness) {
    for _ in 0..8 {
        h.pump(80);
        if h.ui.get_dialog_visible() {
            h.app.dialog_button(0);
        }
    }
    close_pending_dialogs(h);
}

/// (groupe, position) de la session active.
fn active_pos(h: &Harness) -> (usize, usize, u64) {
    let st = h.app.st.borrow();
    let g = st.active_group;
    let id = st.groups[g].active.unwrap();
    (g, st.groups[g].order.iter().position(|x| *x == id).unwrap(), id)
}

/// Ordre attendu des sessions, calculé ici indépendamment : groupe 1 puis
/// groupe 2 (côte à côte).
fn expected_order(h: &Harness) -> Vec<u64> {
    let st = h.app.st.borrow();
    let second = h.ui.get_layout() != 0;
    st.groups.iter().take(if second { 2 } else { 1 }).flat_map(|g| g.order.clone()).collect()
}

fn is_term(h: &Harness, id: u64) -> bool {
    h.app.st.borrow().tabs.iter().find(|t| t.id == id).unwrap().is_term()
}

/// Étape F : sessions suivante / précédente (Ctrl+Tab, Ctrl+Maj+Tab), aller à
/// la session N (Ctrl+F1…F9), console ↔ Fichiers (Ctrl+Maj+F) par de VRAIS
/// évènements clavier : un ordre unique console/Fichiers sur les deux
/// groupes, bouclage, N hors bornes sans effet, le clavier suit la session
/// (terminal : frappe reçue ; vue Fichiers CRÉÉE à la bascule : F7 reçu),
/// rien sous un dialogue ; menu Affichage et palette.
fn session_switching_keys_and_focus(h: &Harness) {
    use slint::platform::Key;
    use slint::Model;
    let f = |n: usize| {
        char::from(match n {
            1 => Key::F1,
            2 => Key::F2,
            3 => Key::F3,
            4 => Key::F4,
            5 => Key::F5,
            _ => Key::F6,
        })
        .to_string()
    };
    // Sessions du banc STABLES : onglets sur des connexions fictives (aucune
    // tâche réseau ; les connexions « demo » qui échouent ferment leurs
    // onglets de façon asynchrone). Console t1 et vue Fichiers f1 sur la
    // connexion A ; t2 (A' = B) et f2 (B, passée dans le groupe 2) ; t3 seule
    // sur C (aucune vue Fichiers, connexion non active).
    settle_dialogs(h);
    let ids: Vec<u64> = h.app.st.borrow().tabs.iter().map(|t| t.id).collect();
    for id in ids {
        h.app.remove_tab(id);
    }
    settle_dialogs(h);
    let (ca, cb, cc) = (900_001, 900_002, 900_003);
    let t1 = h.app.create_tab(ca, "demo", NewTab::Terminal, 0);
    let f1 = h.app.create_tab(ca, "demo", NewTab::Files, 0);
    let t2 = h.app.create_tab(cb, "demo", NewTab::Terminal, 0);
    let t3 = h.app.create_tab(cc, "demo", NewTab::Terminal, 0);
    let f2 = h.app.create_tab(cb, "demo", NewTab::Files, 0);
    h.app.refresh_tabs();
    h.pump(60);
    h.app.tab_move(0, 4);
    h.pump(60);
    assert_ne!(h.ui.get_layout(), 0, "côte à côte");
    let order = expected_order(h);
    assert_eq!(
        order,
        [t1, f1, t2, t3, f2],
        "ordre unique : groupe 1 puis groupe 2, consoles et Fichiers mêlés"
    );
    let len = order.len();
    assert!(is_term(h, t1) && !is_term(h, f1) && is_term(h, t3) && !is_term(h, f2), "mixte");
    // Les onglets fermés emportaient le focus : la vue active le reprend.
    h.ui.invoke_focus_active_view();
    h.pump(40);

    // Aller à la session 1 (Ctrl+F1), puis Ctrl+Tab × len : tout l'ordre, bouclage.
    h.chord(&[Key::Control], f(1));
    assert_eq!(active_pos(h).2, t1, "Ctrl+F1");
    for k in 1..=len {
        h.chord(&[Key::Control], Key::Tab);
        assert_eq!(active_pos(h).2, order[k % len], "Ctrl+Tab n° {k}");
    }
    // Précédente : bouclage vers la dernière (groupe 2).
    h.chord(&[Key::Control, Key::Shift], Key::Tab);
    assert_eq!(active_pos(h).2, f2, "Ctrl+Maj+Tab");
    assert_eq!(active_pos(h).0, 1, "dernière session = groupe 2");
    h.chord(&[Key::Control], f(5));
    assert_eq!(active_pos(h).2, f2, "Ctrl+F5");
    // Rang hors bornes : sans effet.
    h.chord(&[Key::Control], f(6));
    assert_eq!(active_pos(h).2, f2, "Ctrl+F6 hors bornes : aucune action");

    // Le clavier suit : vers une console, une frappe lui parvient (non
    // connectée : rien n'est envoyé, mais la console l'a reçue) ; puis vers la vue Fichiers du MÊME
    // groupe (vue CRÉÉE à la bascule) : F7 ouvre « Nouveau dossier ».
    h.chord(&[Key::Control], f(1));
    assert_eq!(active_pos(h).2, t1);
    h.app.st.borrow_mut().last_term_key = None;
    h.key("x");
    assert!(h.app.st.borrow().last_term_key.is_some(), "frappe reçue par la console");
    h.chord(&[Key::Control], Key::Tab);
    assert_eq!(active_pos(h).2, f1);
    h.key(Key::F7);
    assert!(h.ui.get_dialog_visible(), "F7 reçu par la vue Fichiers créée à la bascule");
    h.key(Key::Escape);
    assert!(!h.ui.get_dialog_visible());

    // Console ↔ Fichiers (Ctrl+Maj+F) : t1 ↔ f1 (même groupe), t2 → f2
    // (autre groupe) ; t3 (aucune vue Fichiers, connexion non active) :
    // message, aucune nouvelle connexion ni vue.
    h.chord(&[Key::Control], f(1));
    h.chord(&[Key::Control, Key::Shift], "F");
    assert_eq!(active_pos(h).2, f1, "console → sa vue Fichiers");
    h.chord(&[Key::Control, Key::Shift], "F");
    assert_eq!(active_pos(h).2, t1, "vue Fichiers → sa console");
    h.chord(&[Key::Control], f(3));
    h.chord(&[Key::Control, Key::Shift], "F");
    assert_eq!(active_pos(h).2, f2, "vers l'autre groupe");
    h.chord(&[Key::Control, Key::Shift], "F");
    assert_eq!(active_pos(h).2, t2);
    h.chord(&[Key::Control], f(4));
    assert_eq!(active_pos(h).2, t3);
    let conns_before = h.app.st.borrow().conns.len();
    h.chord(&[Key::Control, Key::Shift], "F");
    assert_eq!(active_pos(h).2, t3, "aucune bascule");
    assert_eq!(h.app.st.borrow().conns.len(), conns_before, "aucune nouvelle connexion");
    assert_eq!(expected_order(h).len(), len, "aucune nouvelle vue");
    assert!(h.ui.get_status_left().contains("pas active"), "{}", h.ui.get_status_left());

    // Sous un dialogue : aucune bascule.
    let _ = h.open_dialog(DialogSpec {
        title: "Confirmation".into(),
        text: "x".into(),
        buttons: vec!["Annuler".into()],
        ..DialogSpec::default()
    });
    let before = active_pos(h);
    let _ = h.app.global_key("\t", true, false, false, false);
    let _ = h.app.global_key(&f(1), true, false, false, false);
    h.app.session_step(true);
    h.app.session_toggle_view();
    assert_eq!(active_pos(h), before, "sous un dialogue : rien");
    h.app.dialog_button(0);
    h.pump(30);

    // Menu Affichage et palette.
    h.app.menu("session-next");
    h.pump(30);
    assert_ne!(active_pos(h), before, "menu : session suivante");
    h.app.main_menu(1, 0.0, 0.0);
    h.pump(30);
    let labels: Vec<String> =
        h.ui.get_ctx_menu_entries().iter().map(|e| format!("{} {}", e.label, e.shortcut)).collect();
    h.app.menu_close();
    assert!(labels.iter().any(|l| l.contains("Session suivante") && l.contains("Ctrl+Tab")), "{labels:?}");
    assert!(labels.iter().any(|l| l.contains("Session précédente") && l.contains("Ctrl+Maj+Tab")));
    assert!(labels.iter().any(|l| l.starts_with("Console / Fichiers ") && l.contains("Ctrl+Maj+F")));
    h.app.palette_open();
    h.pump(40);
    let rows: Vec<(String, String)> =
        h.ui.get_palette_rows().iter().map(|r| (r.label.to_string(), r.shortcut.to_string())).collect();
    h.app.palette_close();
    h.pump(30);
    assert!(rows.iter().any(|(l, s)| l == "Session suivante" && s == "Ctrl+Tab"));
    assert!(rows.iter().any(|(l, s)| l.starts_with("Basculer console") && s == "Ctrl+Maj+F"));
    let go: Vec<&(String, String)> = rows.iter().filter(|(l, _)| l.starts_with("Aller à :")).collect();
    assert_eq!(go.len(), len, "une entrée par session");
    assert_eq!(go[0].1, "Ctrl+F1");
    assert_eq!(go[3].1, "Ctrl+F4", "rang dans l'ordre des sessions");
    settle_dialogs(h);
}
