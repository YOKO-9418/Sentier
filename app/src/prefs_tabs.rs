//! Onglets de la fenêtre « Réglages ». V6.1 : 4 onglets ; V7 : 5 onglets
//! (regroupement Console (CLI) / Interface (GUI) validé par l'utilisateur le
//! 2026-12-05). Table PURE qui sert de preuve qu'aucun réglage n'est perdu :
//! chaque réglage de la fenêtre est dans un onglet et un seul, et
//! `ui/prefs.slint` le place bien dans la page de cet onglet (tests
//! ci-dessous). Les identifiants sont ceux de `settings.json` (inchangés :
//! aucune migration ; `term_acrylic` garde son nom bien qu'il soit un réglage
//! de FENÊTRE).

/// Indices des onglets (= `current-tab` de `PrefsDialog`).
pub const TAB_UI_GENERAL: i32 = 0;
pub const TAB_UI_APPEARANCE: i32 = 1;
pub const TAB_CONSOLE_APPEARANCE: i32 = 2;
pub const TAB_CONSOLE_BEHAVIOUR: i32 = 3;
pub const TAB_SECURITY: i32 = 4;
pub const TAB_COUNT: i32 = 5;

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

/// Les 20 réglages de la fenêtre (inventaire V6.1 A.2, `REPRISE.md` section 3 ;
/// V7 : + `ui_opacity` ; 7.1.0 : + `ui_logo` ; 7.1.1 : + `files_simple_clipboard`).
pub const WINDOW_SETTINGS: [TabSetting; 20] = [
    s("lang", "lang", TAB_UI_GENERAL),
    s("date_format", "date-fmt", TAB_UI_GENERAL),
    s("time_format", "time-fmt", TAB_UI_GENERAL),
    s("size_units", "units", TAB_UI_GENERAL),
    s("decimal_separator", "sep", TAB_UI_GENERAL),
    s("status_refresh_min", "refresh", TAB_UI_GENERAL),
    s("parallel_transfers", "parallel", TAB_UI_GENERAL),
    s("files_simple_clipboard", "files-simple-clip", TAB_UI_GENERAL),
    s("ui_logo", "ui-logo", TAB_UI_APPEARANCE),
    s("ui_opacity", "ui-opacity", TAB_UI_APPEARANCE),
    s("term_acrylic", "acrylic", TAB_UI_APPEARANCE),
    s("term_scheme", "scheme", TAB_CONSOLE_APPEARANCE),
    s("term_bg", "term-bg", TAB_CONSOLE_APPEARANCE),
    s("term_font", "font-family", TAB_CONSOLE_APPEARANCE),
    s("font_px", "font", TAB_CONSOLE_APPEARANCE),
    s("term_opacity", "bg-opacity", TAB_CONSOLE_APPEARANCE),
    s("scrollback", "scrollback", TAB_CONSOLE_BEHAVIOUR),
    s("wheel_zoom", "wheel-zoom", TAB_CONSOLE_BEHAVIOUR),
    s("wheel_zoom_plain", "wheel-plain", TAB_CONSOLE_BEHAVIOUR),
    s("autolock_min", "autolock", TAB_SECURITY),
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

    /// Les 20 identifiants de l'inventaire (V7 : + `ui_opacity` ; 7.1.0 : + `ui_logo` ;
    /// 7.1.1 : + `files_simple_clipboard`) = l'union des onglets, chacun dans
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
            "autolock_min",
            "ui_opacity",
            "ui_logo",
            "files_simple_clipboard",
        ];
        let ids: Vec<&str> = WINDOW_SETTINGS.iter().map(|x| x.id).collect();
        let unique: BTreeSet<&str> = ids.iter().copied().collect();
        assert_eq!(unique.len(), ids.len(), "aucun réglage en double");
        assert_eq!(
            unique,
            inventory.iter().copied().collect::<BTreeSet<_>>(),
            "union des onglets = inventaire"
        );
        let mut per_tab = [0usize; 5];
        for x in &WINDOW_SETTINGS {
            let t = usize::try_from(x.tab).unwrap();
            per_tab[t] += 1;
        }
        assert_eq!(per_tab, [8, 3, 5, 3, 1], "aucun onglet vide");
        let json = serde_json::to_value(Settings::default()).unwrap();
        for id in inventory {
            assert!(json.get(id).is_some(), "{id} : champ de settings.json");
            assert!(tab_of(id).is_some());
        }
        assert_eq!(tab_of("window_width"), None);
        for (i, want) in [(-1, 0), (0, 0), (3, 3), (4, 4), (5, 0), (i32::MAX, 0), (i32::MIN, 0)] {
            assert_eq!(bounded_tab(i), want);
        }
    }

    /// `ui/prefs.slint` : chaque propriété est liée UNE fois, dans la page de
    /// son onglet (`if root.current-tab == N`), et le titre de l'onglet existe.
    #[test]
    fn v7_slint_pages_match_the_table() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui").join("prefs.slint");
        let text = std::fs::read_to_string(path).unwrap();
        let marker = |n: i32| format!("if root.current-tab == {n}:");
        let mut pages = Vec::new();
        for n in 0..TAB_COUNT {
            let start = text.find(&marker(n)).unwrap_or_else(|| panic!("page {n} absente"));
            let end = text.find(&marker(n + 1)).unwrap_or(text.len());
            assert!(start < end, "pages dans l'ordre");
            pages.push(text.get(start..end).unwrap());
        }
        for x in &WINDOW_SETTINGS {
            let bind = format!("<=> root.{};", x.slint_property);
            assert_eq!(text.matches(&bind).count(), 1, "{} lié une seule fois", x.id);
            let page = pages[usize::try_from(x.tab).unwrap()];
            assert!(page.contains(&bind), "{} dans la page {}", x.id, x.tab);
        }
        // V7 : titres et groupes des 5 onglets, dans l'ordre des indices.
        assert!(text.contains(
            "tabs: [@tr(\"Général\"), @tr(\"Apparence\"), @tr(\"Apparence\"), @tr(\"Comportement\"), @tr(\"Sécurité\")];"
        ));
        assert!(text.contains(
            "tab-groups: [@tr(\"Interface (GUI)\"), @tr(\"Interface (GUI)\"), @tr(\"Console (CLI)\"), @tr(\"Console (CLI)\"), \"\"];"
        ));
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
        // `ui_opacity` (V7, défaut 100), `ui_logo` (7.1.0, défaut « original ») et
        // `files_simple_clipboard` (7.1.1, défaut faux), chacune au comportement d'avant.
        let added: BTreeSet<String> = keys.difference(&v6_keys).cloned().collect();
        assert!(v6_keys.is_subset(&keys), "aucune clé renommée ni retirée");
        assert_eq!(
            added,
            BTreeSet::from([
                "ui_opacity".to_owned(),
                "ui_logo".to_owned(),
                "files_simple_clipboard".to_owned()
            ])
        );
        assert_eq!((s.ui_opacity, s.ui_logo.as_str(), s.files_simple_clipboard), (100, "original", false));
    }
}
