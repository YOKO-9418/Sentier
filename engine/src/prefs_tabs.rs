//! Onglets de la fenêtre « Réglages ». V6.1 : 4 onglets ; V7 : 5 onglets
//! (regroupement Console (CLI) / Interface (GUI) validé par l'utilisateur le
//! 2026-12-05) ; 7.1.3 : 6 onglets (groupe « Sécurité » en deux) ; 7.1.5 :
//! 8 onglets (groupe « Clavier » : « Raccourcis », « Disposition »). Table PURE
//! qui sert de preuve qu'aucun réglage n'est perdu : chaque réglage de la
//! fenêtre est dans un onglet et un seul, et `ui/prefs.slint` le place bien
//! dans la page de cet onglet (tests ci-dessous). Les identifiants sont ceux
//! de `settings.json` (inchangés : aucune migration ; `term_acrylic` garde son
//! nom bien qu'il soit un réglage de FENÊTRE).

/// Indices des onglets (= `current-tab` de `PrefsDialog`).
pub const TAB_UI_GENERAL: i32 = 0;
pub const TAB_UI_APPEARANCE: i32 = 1;
pub const TAB_CONSOLE_APPEARANCE: i32 = 2;
pub const TAB_CONSOLE_BEHAVIOUR: i32 = 3;
/// 7.1.3 : groupe « Sécurité » : « Protection locale » (ancien onglet Sécurité,
/// même indice, même contenu) et « Connexion SSH » (information, aucun réglage).
pub const TAB_SECURITY: i32 = 4;
pub const TAB_SSH_CONNECTION: i32 = 5;
/// 7.1.5 : tous les raccourcis clavier, modifiables (enregistrés aussitôt, dans
/// `raccourcis.json` : aucun réglage de `settings.json`).
pub const TAB_SHORTCUTS: i32 = 6;
/// 7.1.5 : clavier détecté et combinaisons avec Ctrl.
pub const TAB_KEYBOARD: i32 = 7;
pub const TAB_COUNT: i32 = 8;

/// Réglage de la fenêtre : identifiant stocké, propriété de `PrefsDialog`,
/// onglet.
pub struct TabSetting {
    pub id: &'static str,
    pub slint_property: &'static str,
    pub tab: i32,
}

const fn s(id: &'static str, slint_property: &'static str, tab: i32) -> TabSetting {
    TabSetting { id, slint_property, tab }
}

/// Les 28 réglages de la fenêtre (inventaire V6.1 A.2, `REPRISE.md` section 3 ;
/// V7 : + `ui_opacity` ; 7.1.0 : + `ui_logo` ; 7.1.1 : + `ui_theme`,
/// `hello_each_connection`, `hello_grace_min`, `ui_animations` ; 7.1.3 : + `ctrl_v_remote` ;
/// 7.1.4 : + `ui_tab_overflow` ; 7.1.5 : + `verify_password_first`, `ctrl_by_layout`,
/// `select_command_first`). Les couleurs des thèmes
/// (`ui_colors_*`) sont modifiées champ par champ, sans liaison directe.
pub const WINDOW_SETTINGS: [TabSetting; 28] = [
    s("lang", "lang", TAB_UI_GENERAL),
    s("date_format", "date-fmt", TAB_UI_GENERAL),
    s("time_format", "time-fmt", TAB_UI_GENERAL),
    s("size_units", "units", TAB_UI_GENERAL),
    s("decimal_separator", "sep", TAB_UI_GENERAL),
    s("status_refresh_min", "refresh", TAB_UI_GENERAL),
    s("parallel_transfers", "parallel", TAB_UI_GENERAL),
    s("ui_theme", "ui-theme", TAB_UI_APPEARANCE),
    s("ui_logo", "ui-logo", TAB_UI_APPEARANCE),
    s("ui_opacity", "ui-opacity", TAB_UI_APPEARANCE),
    s("term_acrylic", "acrylic", TAB_UI_APPEARANCE),
    s("ui_animations", "ui-animations", TAB_UI_APPEARANCE),
    s("ui_tab_overflow", "ui-tab-overflow", TAB_UI_APPEARANCE),
    s("term_scheme", "scheme", TAB_CONSOLE_APPEARANCE),
    s("term_bg", "term-bg", TAB_CONSOLE_APPEARANCE),
    s("term_font", "font-family", TAB_CONSOLE_APPEARANCE),
    s("font_px", "font", TAB_CONSOLE_APPEARANCE),
    s("term_opacity", "bg-opacity", TAB_CONSOLE_APPEARANCE),
    s("scrollback", "scrollback", TAB_CONSOLE_BEHAVIOUR),
    s("wheel_zoom", "wheel-zoom", TAB_CONSOLE_BEHAVIOUR),
    s("wheel_zoom_plain", "wheel-plain", TAB_CONSOLE_BEHAVIOUR),
    s("ctrl_v_remote", "ctrl-v-remote", TAB_CONSOLE_BEHAVIOUR),
    s("select_command_first", "select-command-first", TAB_CONSOLE_BEHAVIOUR),
    s("autolock_min", "autolock", TAB_SECURITY),
    s("verify_password_first", "verify-first", TAB_SECURITY),
    s("hello_each_connection", "hello-each", TAB_SECURITY),
    s("hello_grace_min", "hello-grace", TAB_SECURITY),
    s("ctrl_by_layout", "ctrl-by-layout", TAB_KEYBOARD),
];

/// Onglet d'un réglage (`None` : pas dans la fenêtre Réglages).
#[must_use]
pub fn tab_of(id: &str) -> Option<i32> {
    WINDOW_SETTINGS.iter().find(|x| x.id == id).map(|x| x.tab)
}

/// Onglet valide (valeur hostile venant de l'interface → Général).
#[must_use]
pub fn bounded_tab(i: i32) -> i32 {
    if (0..TAB_COUNT).contains(&i) {
        i
    } else {
        TAB_UI_GENERAL
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use std::collections::BTreeSet;

    /// Les 23 identifiants de l'inventaire (V7 : + `ui_opacity` ; 7.1.0 : + `ui_logo` ; 7.1.1 : + 4) = l'union des onglets, chacun dans
    /// un seul onglet ; chacun est un vrai champ de `settings.json`.
    #[test]
    fn v7_every_setting_in_exactly_one_tab() {
        let inventory = [
            "lang",
            "date_format",
            "time_format",
            "size_units",
            "decimal_separator",
            "status_refresh_min",
            "parallel_transfers",
            "font_px",
            "scrollback",
            "term_scheme",
            "term_bg",
            "term_font",
            "term_opacity",
            "term_acrylic",
            "wheel_zoom",
            "wheel_zoom_plain",
            "ctrl_v_remote",
            "autolock_min",
            "ui_opacity",
            "ui_logo",
            "ui_theme",
            "hello_each_connection",
            "hello_grace_min",
            "ui_animations",
            "ui_tab_overflow",
            "verify_password_first",
            "ctrl_by_layout",
            "select_command_first",
        ];
        let ids: Vec<&str> = WINDOW_SETTINGS.iter().map(|x| x.id).collect();
        let unique: BTreeSet<&str> = ids.iter().copied().collect();
        assert_eq!(unique.len(), ids.len(), "aucun réglage en double");
        assert_eq!(
            unique,
            inventory.iter().copied().collect::<BTreeSet<_>>(),
            "union des onglets = inventaire"
        );
        let mut per_tab = [0usize; 8];
        for x in &WINDOW_SETTINGS {
            let t = usize::try_from(x.tab).unwrap();
            per_tab[t] += 1;
        }
        // 7.1.3 : « Connexion SSH » n'affiche que de l'information (aucun réglage).
        // 7.1.4 : + « Regroupement des onglets » (Interface · Apparence).
        // 7.1.5 : + « Vérification préférée » (Protection locale).
        // 7.1.5 : « Raccourcis » : rien dans `settings.json` (`raccourcis.json`).
        assert_eq!(per_tab, [7, 6, 5, 5, 4, 0, 0, 1], "aucun onglet de réglages vide");
        let json = serde_json::to_value(Settings::default()).unwrap();
        for id in inventory {
            assert!(json.get(id).is_some(), "{id} : champ de settings.json");
            assert!(tab_of(id).is_some());
        }
        assert_eq!(tab_of("window_width"), None);
        for (i, want) in
            [(-1, 0), (0, 0), (3, 3), (4, 4), (5, 5), (6, 6), (7, 7), (8, 0), (i32::MAX, 0), (i32::MIN, 0)]
        {
            assert_eq!(bounded_tab(i), want);
        }
    }

    /// `ui/prefs.slint` : chaque propriété est liée UNE fois, dans la page de
    /// son onglet (`if root.current-tab == N`), et le titre de l'onglet existe.
    #[test]
    fn v7_slint_pages_match_the_table() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/ui/prefs.slint");
        let text = std::fs::read_to_string(path).unwrap();
        let marker = |n: i32| format!("if root.current-tab == {n}:");
        let mut pages = Vec::new();
        for n in 0..TAB_COUNT {
            let start = text.find(&marker(n)).unwrap_or_else(|| panic!("page {n} absente"));
            let end = text.find(&marker(n + 1)).unwrap_or(text.len());
            assert!(start < end, "pages dans l'ordre");
            pages.push(text.get(start..end).unwrap());
        }
        // 7.1.1 : chaque page annonce sa hauteur préférée comme minimum (sinon
        // bas de page inaccessible : textes sur plusieurs lignes sous-estimés).
        for (n, page) in pages.iter().enumerate() {
            assert!(page.contains("min-height: self.preferred-height;"), "page {n} : hauteur minimale");
        }
        for x in &WINDOW_SETTINGS {
            let bind = format!("<=> root.{};", x.slint_property);
            assert_eq!(text.matches(&bind).count(), 1, "{} lié une seule fois", x.id);
            let page = pages[usize::try_from(x.tab).unwrap()];
            assert!(page.contains(&bind), "{} dans la page {}", x.id, x.tab);
        }
        // V7 : titres et groupes des onglets, dans l'ordre des indices ; 7.1.3 : groupe
        // « Sécurité » (« Protection locale », « Connexion SSH »).
        assert!(text.contains(
            "tabs: [@tr(\"Général\"), @tr(\"Apparence\"), @tr(\"Apparence\"), @tr(\"Comportement\"), @tr(\"Protection locale\"), @tr(\"Connexion SSH\"), @tr(\"Raccourcis\"), @tr(\"Disposition\")];"
        ));
        assert!(text.contains(
            "tab-groups: [@tr(\"Interface (GUI)\"), @tr(\"Interface (GUI)\"), @tr(\"Console (CLI)\"), @tr(\"Console (CLI)\"), @tr(\"Sécurité\"), @tr(\"Sécurité\"), @tr(\"Clavier\"), @tr(\"Clavier\")];"
        ));
        // 7.1.3 : la page « Connexion SSH » relève les noms à sa construction seulement.
        assert!(pages[usize::try_from(TAB_SSH_CONNECTION).unwrap()].contains("init => { root.conn-open(); }"));
        // 7.1.5 : lignes de la page « Raccourcis » remplies à sa construction.
        assert!(pages[usize::try_from(TAB_SHORTCUTS).unwrap()].contains("init => { root.shortcuts-open(); }"));
        // Deux réinitialisations distinctes, chacune dans sa page.
        assert!(pages[usize::try_from(TAB_UI_APPEARANCE).unwrap()].contains("root.ui-reset();"));
        assert!(pages[usize::try_from(TAB_CONSOLE_APPEARANCE).unwrap()].contains("root.appearance-reset();"));
    }

    /// Un `settings.json` écrit par la V6 ou la V6.1 (mêmes clés : la V6.1 n'en
    /// a ajouté aucune ; tous les réglages hors défaut) se
    /// relit sans avertissement ni migration, à l'identique.
    #[test]
    fn v7_v6_and_v61_settings_files_read_without_migration() {
        let d = sshclient_core::testutil::TempDir::new("v61-settings");
        let p = d.path().join("settings.json");
        let v6 = r#"{
  "window_x": 10, "window_y": 20, "window_width": 1000, "window_height": 700,
  "maximized": false, "layout": 1, "ratio": 0.4, "sidebar_visible": false,
  "show_hidden": true, "font_px": 18, "scrollback": 5000, "parallel_transfers": 3,
  "preserve_mtime": true, "status_refresh_min": 15, "autolock_min": 30,
  "actions_sha256": "", "panel_ratio": 0.35, "lang": "en-US",
  "date_format": "yyyy-mm-dd", "time_format": "24h", "size_units": "decimal",
  "decimal_separator": "point", "term_scheme": "campbell", "term_bg": "sentier",
  "term_opacity": 60, "term_acrylic": true, "term_font": "Consolas",
  "wheel_zoom": false, "wheel_zoom_plain": true
}"#;
        std::fs::write(&p, v6).unwrap();
        let (s, w) = Settings::load(&p);
        assert!(w.is_none(), "aucune quarantaine ni migration");
        assert_eq!(
            (s.font_px, s.scrollback, s.parallel_transfers, s.status_refresh_min, s.autolock_min),
            (18, 5000, 3, 15, 30)
        );
        assert_eq!(
            (
                s.term_scheme.as_str(),
                s.term_bg.as_str(),
                s.term_opacity,
                s.term_acrylic,
                s.term_font.as_str()
            ),
            ("campbell", "sentier", 60, true, "Consolas")
        );
        assert!(!s.wheel_zoom && s.wheel_zoom_plain);
        // Réécrit puis relu : identique (aucun champ ajouté ni renommé).
        s.save(&p, &sshclient_core::ports::RenameReplacer).unwrap();
        assert_eq!(Settings::load(&p).0, s);
        let keys: BTreeSet<String> =
            serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(&std::fs::read(&p).unwrap())
                .unwrap()
                .keys()
                .cloned()
                .collect();
        let v6_keys: BTreeSet<String> =
            serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(v6)
                .unwrap()
                .keys()
                .cloned()
                .collect();
        // V7 : toutes les clés de la V6/V6.1 gardées telles quelles ; AJOUTÉES :
        // `ui_opacity` (V7, défaut 100) et `ui_logo` (7.1.0, défaut « original »),
        // chacune au comportement d'avant.
        let added: BTreeSet<String> = keys.difference(&v6_keys).cloned().collect();
        assert!(v6_keys.is_subset(&keys), "aucune clé renommée ni retirée");
        // 7.1.1 : + thème (« system » = suit Windows, comme avant), couleurs des
        // thèmes (vides = origine) et Windows Hello à chaque connexion sans délai
        // (comportement d'avant) ; animation d'ouverture (activée par défaut).
        let want: BTreeSet<String> = [
            "ui_opacity",
            "ui_logo",
            "ui_theme",
            "ui_colors_light",
            "ui_colors_dark",
            "ui_colors_blue",
            "hello_each_connection",
            "hello_grace_min",
            "ui_animations",
            // 7.1.2 : conseil « compte sans mot de passe » pas encore affiché.
            "blank_account_warned",
            // 7.1.2 : état du compte Windows inconnu.
            "windows_account_blank",
            // 7.1.3 : Ctrl+V colle (comme Ctrl+Maj+V).
            "ctrl_v_remote",
            // 7.1.4 : onglets en trop dans la liste (aucun onglet retiré avant).
            "ui_tab_overflow",
            // 7.1.5 : Hello d'abord, comme avant.
            "verify_password_first",
            // 7.1.5 : combinaisons relues selon le clavier (activé).
            "ctrl_by_layout",
            // 7.1.5 : Ctrl+A : la commande tapée, puis tout (activé).
            "select_command_first",
        ]
        .iter()
        .map(|k| (*k).to_owned())
        .collect();
        assert_eq!(added, want);
        assert_eq!((s.ui_opacity, s.ui_logo.as_str()), (100, "original"));
        assert_eq!(s.ui_theme, "system");
        assert!(s.ui_colors_light.is_empty() && s.ui_colors_dark.is_empty() && s.ui_colors_blue.is_empty());
        assert!(s.hello_each_connection);
        assert_eq!(s.hello_grace_min, 0);
        assert!(s.ui_animations);
        assert!(!s.ctrl_v_remote);
        assert_eq!(s.ui_tab_overflow, "list");
        assert!(!s.verify_password_first);
        assert!(s.ctrl_by_layout);
        assert!(s.select_command_first);
    }
}
