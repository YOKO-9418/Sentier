//! V6.1 : onglets de la fenêtre « Réglages » (regroupement validé par
//! l'utilisateur le 2026-11-30). Table PURE qui sert de preuve qu'aucun
//! réglage n'est perdu : chaque réglage de la fenêtre est dans un onglet et
//! un seul, et `ui/prefs.slint` le place bien dans la page de cet onglet
//! (tests ci-dessous). Les identifiants sont ceux de `settings.json`
//! (inchangés : aucune migration).

/// Indices des onglets (= `current-tab` de `PrefsDialog`).
pub const TAB_GENERAL: i32 = 0;
pub const TAB_TERMINAL: i32 = 1;
pub const TAB_APPEARANCE: i32 = 2;
pub const TAB_SECURITY: i32 = 3;
pub const TAB_COUNT: i32 = 4;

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

/// Les 17 réglages de la fenêtre (inventaire V6.1 A.2, `REPRISE.md` section 3).
pub const WINDOW_SETTINGS: [TabSetting; 17] = [
    s("lang", "lang", TAB_GENERAL),
    s("date_format", "date-fmt", TAB_GENERAL),
    s("time_format", "time-fmt", TAB_GENERAL),
    s("size_units", "units", TAB_GENERAL),
    s("decimal_separator", "sep", TAB_GENERAL),
    s("status_refresh_min", "refresh", TAB_GENERAL),
    s("parallel_transfers", "parallel", TAB_GENERAL),
    s("font_px", "font", TAB_TERMINAL),
    s("scrollback", "scrollback", TAB_TERMINAL),
    s("term_scheme", "scheme", TAB_APPEARANCE),
    s("term_bg", "term-bg", TAB_APPEARANCE),
    s("term_font", "font-family", TAB_APPEARANCE),
    s("term_opacity", "bg-opacity", TAB_APPEARANCE),
    s("term_acrylic", "acrylic", TAB_APPEARANCE),
    s("wheel_zoom", "wheel-zoom", TAB_APPEARANCE),
    s("wheel_zoom_plain", "wheel-plain", TAB_APPEARANCE),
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
        TAB_GENERAL
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use std::collections::BTreeSet;

    /// Les 17 identifiants de l'inventaire = l'union des onglets, chacun dans
    /// un seul onglet ; chacun est un vrai champ de `settings.json`.
    #[test]
    fn v61_every_setting_in_exactly_one_tab() {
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
        ];
        let ids: Vec<&str> = WINDOW_SETTINGS.iter().map(|x| x.id).collect();
        let unique: BTreeSet<&str> = ids.iter().copied().collect();
        assert_eq!(unique.len(), ids.len(), "aucun réglage en double");
        assert_eq!(
            unique,
            inventory.iter().copied().collect::<BTreeSet<_>>(),
            "union des onglets = inventaire"
        );
        let mut per_tab = [0usize; 4];
        for x in &WINDOW_SETTINGS {
            let t = usize::try_from(x.tab).unwrap();
            per_tab[t] += 1;
        }
        assert_eq!(per_tab, [7, 2, 7, 1], "aucun onglet vide");
        let json = serde_json::to_value(Settings::default()).unwrap();
        for id in inventory {
            assert!(json.get(id).is_some(), "{id} : champ de settings.json");
            assert!(tab_of(id).is_some());
        }
        assert_eq!(tab_of("window_width"), None);
        for (i, want) in [(-1, 0), (0, 0), (3, 3), (4, 0), (i32::MAX, 0), (i32::MIN, 0)] {
            assert_eq!(bounded_tab(i), want);
        }
    }

    /// `ui/prefs.slint` : chaque propriété est liée UNE fois, dans la page de
    /// son onglet (`if root.current-tab == N`), et le titre de l'onglet existe.
    #[test]
    fn v61_slint_pages_match_the_table() {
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
        for title in ["@tr(\"Général\")", "@tr(\"Terminal\")", "@tr(\"Apparence\")", "@tr(\"Sécurité\")"]
        {
            assert!(text.contains(title), "{title}");
        }
    }

    /// Un `settings.json` écrit par la V6 (tous les réglages hors défaut) se
    /// relit sans avertissement ni migration, à l'identique.
    #[test]
    fn v61_v6_settings_file_reads_without_migration() {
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
        assert_eq!(keys, v6_keys, "mêmes champs qu'en V6");
    }
}
