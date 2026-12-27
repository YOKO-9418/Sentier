//! V5.2 : formats STOCKÉS ou ÉCHANGÉS jamais localisés (tests seulement).
//!
//! Entrées fixes (`app/tests/fixtures/stored/in-*`) → chargement puis
//! enregistrement par le code de l'application → comparaison OCTET POUR OCTET
//! avec les sorties de référence produites à l'état de départ (`v5-1-final`,
//! `out-*`, générées une fois par le test ignoré `generate_reference_outputs`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sshclient_core::export::{to_csv, to_json, ExportRow};
use sshclient_core::meta::Meta;
use sshclient_core::ports::fake::{FakeSecretStore, ScriptedAuthenticator};
use sshclient_core::ports::{RenameReplacer, VerifyOutcome};
use sshclient_core::testutil::TempDir;
use sshclient_core::vault::Vault;

use crate::controller::Ctx;
use crate::settings::Settings;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join("stored")
}

/// Toutes les sorties stockées ou échangées, recalculées par le code courant.
/// Les entrées sont COPIÉES dans un dossier temporaire (un chargement en
/// échec met le fichier en quarantaine : jamais sur les fixtures elles-mêmes).
pub(crate) fn outputs() -> Vec<(&'static str, Vec<u8>)> {
    let d = TempDir::new("stored-formats");
    let p = |n: &str| d.path().join(n);
    let input = |n: &str| {
        let dst = d.path().join(format!("in-{n}"));
        std::fs::copy(fixtures().join(format!("in-{n}")), &dst).unwrap();
        dst
    };
    let mut out = Vec::new();

    let (meta, w) = Meta::load(&input("meta.json"));
    assert!(w.is_none(), "{w:?}");
    out.push(("meta.json", meta.to_json()));

    let (actions, w) = sshclient_core::actions::Actions::load(&input("actions.json"));
    assert!(w.is_none(), "{w:?}");
    out.push(("actions.json", actions.to_json()));

    let (bindings, w) = sshclient_core::shortcuts::Bindings::load(&input("raccourcis.json"));
    assert!(w.is_none(), "{w:?}");
    out.push(("raccourcis.json", bindings.to_json()));

    let (tunnels, w) = sshclient_core::tunnel::Tunnels::load(&input("tunnels.json"));
    assert!(w.is_none(), "{w:?}");
    out.push(("tunnels.json", tunnels.to_json()));

    let (settings, w) = Settings::load(&input("settings.json"));
    assert!(w.is_none(), "{w:?}");
    settings.save(&p("settings.json"), &RenameReplacer).unwrap();
    out.push(("settings.json", std::fs::read(p("settings.json")).unwrap()));

    // Exports de la liste (mêmes lignes que `App::export_rows`).
    let rows: Vec<ExportRow> =
        [("alpha", "alpha.exemple.fr", 2222, "bob"), ("beta-2", "10.0.0.7", 22, "zoé")]
            .into_iter()
            .map(|(alias, host, port, user)| {
                let m = meta.get(alias);
                ExportRow {
                    alias: alias.into(),
                    hostname: host.into(),
                    port,
                    user: user.into(),
                    identityfile: "~/.ssh/id_ed25519".into(),
                    groupe: m.groupe,
                    tags: m.tags,
                    favori: m.favori,
                }
            })
            .collect();
    out.push(("export.csv", to_csv(&rows)));
    out.push(("export.json", to_json(&rows)));

    // Ligne de journal (horodatage fixe ; le fichier reçoit cette ligne telle quelle).
    let line = sshclient_core::journal::format_line(
        "2026-11-21 14:05:09",
        "connexion",
        "alpha|é\r\n",
        "échec : délai dépassé",
    );
    out.push(("journal.txt", line.into_bytes()));

    // Partie claire de la sauvegarde (sel et nonce aléatoires : seul le clair est comparé).
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let root = d.path().join("profil");
    let ssh = root.join(".ssh");
    let data = root.join("data");
    std::fs::create_dir_all(&ssh).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        ssh.join("config"),
        "Host alpha\n    HostName alpha.exemple.fr\n    Port 2222\n    User bob\n    IdentityFile ~/.ssh/id_ed25519\n\n\
         Host beta-2\n    HostName 10.0.0.7\n    User zoé\n",
    )
    .unwrap();
    for (src, dst) in [
        ("meta.json", crate::datafiles::META),
        ("actions.json", crate::datafiles::ACTIONS),
        ("raccourcis.json", crate::datafiles::SHORTCUTS),
        ("tunnels.json", crate::datafiles::TUNNELS),
        ("settings.json", crate::datafiles::SETTINGS),
    ] {
        std::fs::copy(input(src), data.join(dst)).unwrap();
    }
    let (vault, _) = Vault::load(
        data.join("secrets.json"),
        root.clone(),
        Arc::new(FakeSecretStore),
        Arc::new(RenameReplacer),
    );
    let ctx = Ctx::new(
        ssh,
        data,
        "alice".into(),
        Arc::new(ScriptedAuthenticator::new(vec![VerifyOutcome::Verified], vec![])),
        vault,
        Arc::new(RenameReplacer),
        rt.handle().clone(),
        false,
        Meta::default(),
        sshclient_core::journal::Journal::disabled(),
    );
    let clear = sshclient_core::backup::to_json(&crate::controller::backup::gather(&ctx).unwrap()).unwrap();
    out.push(("backup-clear.json", clear.expose().to_vec()));
    out
}

/// Génère les sorties de référence (à lancer UNE fois, à l'état de départ).
#[test]
#[ignore = "génération des références (état de départ v5-1-final)"]
fn generate_reference_outputs() {
    for (name, bytes) in outputs() {
        std::fs::write(fixtures().join(format!("out-{name}")), bytes).unwrap();
    }
}

/// Référence attendue : celle de l'état de départ, sauf `settings.json` qui
/// reçoit en FIN les 5 réglages d'affichage V5.2 (valeurs « auto » de la
/// fixture V5.1), puis (V6) les réglages d'apparence du terminal à leur
/// valeur par défaut ; tout le reste du fichier est identique octet pour octet.
pub(crate) fn expected(name: &str) -> Vec<u8> {
    let base = std::fs::read(fixtures().join(format!("out-{name}"))).unwrap();
    if name == "raccourcis.json" {
        // V7 : clé AJOUTÉE `plein-ecran` (absente de la fixture → défaut F11),
        // à sa place dans l'ordre des clés ; aucune clé renommée ni retirée.
        // V7 : clé AJOUTÉE `mode-epure` (défaut Ctrl+Maj+F11), même règle.
        let text = String::from_utf8(base).unwrap();
        let anchor = "\n    \"verrouiller\":";
        assert_eq!(text.matches(anchor).count(), 1);
        let anchor2 = "\n    \"nouvelle-session\":";
        assert_eq!(text.matches(anchor2).count(), 1);
        // V7 F : clés AJOUTÉES des sessions (`console-fichiers`, `session-1` à
        // `session-9`, `session-precedente`, `session-suivante`), même règle.
        let sessions: String = (1..=9)
            .map(|n| format!("\n    \"session-{n}\": \"Ctrl+F{n}\","))
            .chain([
                "\n    \"session-precedente\": \"Ctrl+Maj+Tab\",".to_owned(),
                "\n    \"session-suivante\": \"Ctrl+Tab\",".to_owned(),
            ])
            .collect();
        let text = text
            .replacen(anchor, &format!("\n    \"plein-ecran\": \"F11\",{sessions}\n    \"verrouiller\":"), 1)
            .replacen(
                anchor2,
                "\n    \"console-fichiers\": \"Ctrl+Maj+F\",\n    \"mode-epure\": \"Ctrl+Maj+F11\",\n    \"nouvelle-session\":",
                1,
            );
        // 7.1.5 : clés AJOUTÉES (anciens raccourcis fixes et nouveaux de la
        // console), à leur place ; chaque ligne d'avant est gardée telle quelle.
        let (start, end) = (text.find("\n    \"").unwrap(), text.find("\n  }").unwrap());
        let mut lines: Vec<String> = text[start..end]
            .trim_start()
            .split("\n    ")
            .map(|l| l.trim_end_matches(',').to_owned())
            .collect();
        let before = lines.len();
        lines.extend(V715_SHORTCUTS.iter().map(|(k, v)| format!("\"{k}\": \"{v}\"")));
        lines.sort_by(|a, b| a.split('"').nth(1).cmp(&b.split('"').nth(1)));
        assert_eq!(lines.len(), before + 24);
        let body: String = lines.join(",\n    ");
        return format!("{}\n    {body}{}", &text[..start], &text[end..]).into_bytes();
    }
    if name != "settings.json" {
        return base;
    }
    let text = String::from_utf8(base).unwrap();
    let tail = "\n}";
    assert!(text.ends_with(tail));
    let head = text.strip_suffix(tail).unwrap();
    format!(
        "{head},\n  \"lang\": \"auto\",\n  \"date_format\": \"auto\",\n  \"time_format\": \"auto\",\n  \
         \"size_units\": \"auto\",\n  \"decimal_separator\": \"auto\"{V6_SETTINGS_TAIL}{tail}"
    )
    .into_bytes()
}

/// 7.1.5 : clés ajoutées à `raccourcis.json` (absentes de la fixture → défauts).
const V715_SHORTCUTS: [(&str, &str); 24] = [
    ("nouveau-terminal", "Ctrl+Maj+T"),
    ("fermer-onglet", "Ctrl+Maj+W"),
    ("cote-a-cote", "Ctrl+Maj+D"),
    ("palette", "Ctrl+Maj+P"),
    ("console-copier", "Ctrl+C"),
    ("console-copier-2", "Ctrl+Maj+C"),
    ("console-couper", "Ctrl+X"),
    ("console-coller", "Ctrl+V"),
    ("console-coller-2", "Ctrl+Maj+V"),
    ("console-coller-3", "Maj+Inser"),
    ("console-tout-selectionner", "Ctrl+A"),
    ("console-selectionner-commande", ""),
    ("console-debut-ligne", "Ctrl+Maj+A"),
    ("console-taille-texte", "Ctrl+0"),
    ("fichiers-renommer", "F2"),
    ("fichiers-copier", "F5"),
    ("fichiers-deplacer", "F6"),
    ("fichiers-nouveau-dossier", "F7"),
    ("fichiers-supprimer", "F8"),
    ("fichiers-supprimer-2", "Suppr"),
    ("fichiers-proprietes", "Alt+Entrée"),
    ("fichiers-caches", "Ctrl+Alt+H"),
    ("fichiers-tout-selectionner", "Ctrl+A"),
    ("fichiers-actualiser", "Ctrl+R"),
];

/// V6 : réglages d'apparence ajoutés en fin de `settings.json` (défauts) ;
/// V7 : + `ui_opacity` ; 7.1.0 : + `ui_logo` ; 7.1.1 : + thème de l'interface et
/// Windows Hello à la connexion ; 7.1.3 : + `ctrl_v_remote` ; 7.1.4 : + `ui_tab_overflow` ;
/// 7.1.5 : + `verify_password_first`, `ctrl_by_layout`, `select_command_first` (clés AJOUTÉES en fin, aucune renommée ni retirée).
const V6_SETTINGS_TAIL: &str =
    ",\n  \"term_scheme\": \"sentier\",\n  \"term_bg\": \"scheme\",\n  \"term_opacity\": 100,\n  \"term_acrylic\": false,\n  \"term_font\": \"\",\n  \
     \"wheel_zoom\": true,\n  \"wheel_zoom_plain\": false,\n  \"ui_opacity\": 100,\n  \"ui_logo\": \"original\",\n  \
     \"ui_theme\": \"system\",\n  \"ui_colors_light\": \"\",\n  \"ui_colors_dark\": \"\",\n  \"ui_colors_blue\": \"\",\n  \
     \"hello_each_connection\": true,\n  \"hello_grace_min\": 0,\n  \"ui_animations\": true,\n  \"blank_account_warned\": false,\n  \"windows_account_blank\": null,\n  \"ctrl_v_remote\": false,\n  \"ui_tab_overflow\": \"list\",\n  \"verify_password_first\": false,\n  \"ctrl_by_layout\": true,\n  \"select_command_first\": true";

/// Sorties identiques octet pour octet aux références.
#[test]
fn v52_stored_formats_unchanged() {
    for (name, bytes) in outputs() {
        let want = expected(name);
        let at =
            bytes.iter().zip(want.iter()).position(|(a, b)| a != b).unwrap_or(bytes.len().min(want.len()));
        let ctx = |v: &[u8]| {
            String::from_utf8_lossy(&v[at.saturating_sub(60)..(at + 60).min(v.len())]).into_owned()
        };
        assert!(
            bytes == want,
            "{name} : sortie différente de la référence à l'octet {at} :\n obtenu  : {}\n attendu : {}",
            ctx(&bytes),
            ctx(&want)
        );
    }
}

/// V5.2 D : mêmes sorties, octet pour octet, dans les DEUX langues et pour
/// toutes les combinaisons de formats d'affichage (formats effectifs du fil
/// de test ; le chargement et l'enregistrement ne dépendent jamais d'eux).
#[test]
fn v52_stored_formats_independent_of_display_settings() {
    use sshclient_core::display::{
        set_thread_override, DateFmt, DecimalSep, Lang, LangPref, Prefs, SizeUnits, TimeFmt,
    };
    let mut combos = 0;
    for &lang in &[LangPref::Fr, LangPref::EnUs] {
        for &date in DateFmt::ALL {
            for &time in TimeFmt::ALL {
                for &units in SizeUnits::ALL {
                    for &sep in DecimalSep::ALL {
                        let r = Prefs { lang, date, time, units, sep }.resolve(Lang::Fr);
                        set_thread_override(Some(r));
                        for (name, bytes) in outputs() {
                            assert!(bytes == expected(name), "{name} différent avec {r:?}");
                        }
                        combos += 1;
                    }
                }
            }
        }
    }
    set_thread_override(None);
    assert_eq!(combos, 2 * 4 * 3 * 3 * 3);
}
