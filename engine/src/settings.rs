//! Réglages enregistrés dans `<data>\settings.json` (lecture tolérante,
//! écriture atomique). Toute valeur hors bornes est ramenée à une valeur sûre.

use std::path::Path;

use serde::{Deserialize, Serialize};
use sshclient_core::appfile;
use sshclient_core::display::{
    DateFmt, DecimalSep, LangPref, PrefValue, Prefs as DisplayPrefs, SizeUnits, TimeFmt,
};
use sshclient_core::limits::{
    bounded_ratio, DEFAULT_AUTOLOCK_MIN, DEFAULT_FONT_PX, DEFAULT_PANEL_RATIO, DEFAULT_PARALLEL_TRANSFERS,
    DEFAULT_SCROLLBACK, DEFAULT_SPLIT_RATIO, MAX_APP_FILE_BYTES, MAX_AUTOLOCK_MIN, MAX_FONT_PX,
    MAX_PANEL_RATIO, MAX_PARALLEL_TRANSFERS, MAX_SCROLLBACK, MAX_SPLIT_RATIO, MIN_FONT_PX, MIN_PANEL_RATIO,
    MIN_PARALLEL_TRANSFERS, MIN_SCROLLBACK, MIN_SPLIT_RATIO,
};

/// Valeurs saisies dans la fenêtre « Réglages » (entiers bruts de l'UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prefs {
    pub font_px: u16,
    pub scrollback: usize,
    pub parallel_transfers: u8,
    pub status_refresh_min: u32,
    pub autolock_min: u32,
}

impl Prefs {
    /// Ramène des saisies quelconques (négatives, énormes) dans les bornes.
    pub fn from_ui(
        font_px: i32,
        scrollback: i32,
        parallel: i32,
        refresh_min: i32,
        autolock_min: i32,
    ) -> Self {
        let font = i64::from(font_px).clamp(i64::from(MIN_FONT_PX), i64::from(MAX_FONT_PX));
        let sb = i64::from(scrollback).clamp(
            i64::try_from(MIN_SCROLLBACK).unwrap_or(100),
            i64::try_from(MAX_SCROLLBACK).unwrap_or(100_000),
        );
        let par =
            i64::from(parallel).clamp(i64::from(MIN_PARALLEL_TRANSFERS), i64::from(MAX_PARALLEL_TRANSFERS));
        Self {
            font_px: u16::try_from(font).unwrap_or(DEFAULT_FONT_PX),
            scrollback: usize::try_from(sb).unwrap_or(DEFAULT_SCROLLBACK),
            parallel_transfers: u8::try_from(par).unwrap_or(DEFAULT_PARALLEL_TRANSFERS),
            status_refresh_min: u32::try_from(refresh_min.max(0)).unwrap_or(0).min(MAX_STATUS_REFRESH_MIN),
            autolock_min: u32::try_from(autolock_min.max(0)).unwrap_or(0).min(MAX_AUTOLOCK_MIN),
        }
    }
}
use sshclient_core::ports::FileReplacer;

/// Intervalle maximal de l'actualisation automatique des statuts (minutes).
pub const MAX_STATUS_REFRESH_MIN: u32 = sshclient_core::limits::MAX_STATUS_REFRESH_S / 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub window_width: u32,
    pub window_height: u32,
    pub maximized: bool,
    /// 0 un seul groupe, 1 côte à côte, 2 superposé.
    pub layout: u8,
    pub ratio: f32,
    pub sidebar_visible: bool,
    pub show_hidden: bool,
    pub font_px: u16,
    pub scrollback: usize,
    pub parallel_transfers: u8,
    pub preserve_mtime: bool,
    /// Actualisation automatique des pastilles (minutes, 0 = désactivée).
    pub status_refresh_min: u32,
    /// Verrouillage automatique après inactivité (minutes, 0 = désactivé).
    pub autolock_min: u32,
    /// V3 : empreinte SHA-256 de la dernière écriture de `actions.json` par
    /// l'application (vide = inconnue ; voir `actions::Actions::load_verified`).
    pub actions_sha256: String,
    /// V4 E : part de la largeur de la fenêtre occupée par le panneau latéral.
    #[serde(deserialize_with = "lenient_panel_ratio")]
    pub panel_ratio: f32,
    /// V5.2 : langue et formats d'affichage (identifiants stables de
    /// `core::display`, ≤ `MAX_DISPLAY_PREF_BYTES` ; inconnu → « Automatique »).
    #[serde(serialize_with = "pref_out", deserialize_with = "pref_in")]
    pub lang: LangPref,
    #[serde(serialize_with = "pref_out", deserialize_with = "pref_in")]
    pub date_format: DateFmt,
    #[serde(serialize_with = "pref_out", deserialize_with = "pref_in")]
    pub time_format: TimeFmt,
    #[serde(serialize_with = "pref_out", deserialize_with = "pref_in")]
    pub size_units: SizeUnits,
    #[serde(serialize_with = "pref_out", deserialize_with = "pref_in")]
    pub decimal_separator: DecimalSep,
    /// V6 : apparence du terminal (lecture TOLÉRANTE champ par champ : absent,
    /// d'un autre type, inconnu ou hors bornes → défaut, jamais la quarantaine ;
    /// EXCLUS de la sauvegarde chiffrée, propres à ce poste).
    /// Jeu de couleurs : identifiant stable de `core::schemes` (≤ 16 octets).
    #[serde(deserialize_with = "lenient_scheme")]
    pub term_scheme: String,
    /// Opacité du fond du terminal (pour cent, 30 à 100 par pas de 5 ; 100 = opaque).
    /// Fond du terminal, réglé à part du jeu : « scheme » (celui du jeu),
    /// « sentier » (celui de Sentier, selon le thème de Windows) ou, 7.1.0,
    /// « logo » (bleu nuit du logo ; texte éclairci s'il serait illisible).
    #[serde(deserialize_with = "lenient_bg")]
    pub term_bg: String,
    #[serde(deserialize_with = "lenient_opacity")]
    pub term_opacity: u8,
    /// Matériau acrylique (flou) derrière le fond translucide (Windows 11 22H2+).
    #[serde(deserialize_with = "lenient_false")]
    pub term_acrylic: bool,
    /// Police du terminal : famille d'une police à chasse fixe installée
    /// (≤ `MAX_FONT_FAMILY_BYTES`) ; vide = police intégrée (Cascadia Mono / Consolas).
    #[serde(deserialize_with = "lenient_font")]
    pub term_font: String,
    /// Zoom à la molette (Ctrl+molette, Ctrl+0) : activé par défaut.
    #[serde(deserialize_with = "lenient_true")]
    pub wheel_zoom: bool,
    /// Molette seule = zoom (désactivé par défaut).
    #[serde(deserialize_with = "lenient_false")]
    pub wheel_zoom_plain: bool,
    /// V7 : opacité du fond de la VUE FICHIERS (« console GUI », comme le fond du terminal ;
    /// pour cent, 30 à 100 par pas de 5 ; 100 = opaque). Lecture tolérante
    /// comme `term_opacity` ; EXCLUE de la sauvegarde chiffrée.
    #[serde(deserialize_with = "lenient_ui_opacity")]
    pub ui_opacity: u8,
    /// 7.1.0 : variante du logo affiché (écran de verrouillage, À propos, aperçu
    /// des Réglages) et de l'icône de la fenêtre : identifiant de la liste FERMÉE
    /// `limits::LOGO_IDS` ; inconnu → `original`. Lecture tolérante ; EXCLUE de
    /// la sauvegarde chiffrée (réglage d'apparence de ce poste).
    #[serde(deserialize_with = "lenient_logo")]
    pub ui_logo: String,
    /// 2026-12-12 : thème de l'interface : identifiant de la liste FERMÉE
    /// `limits::UI_THEME_IDS` (« system » = suit Windows, défaut). Lecture tolérante.
    #[serde(deserialize_with = "lenient_ui_theme")]
    pub ui_theme: String,
    /// 2026-12-12 : couleurs clés modifiées de chaque thème (`core::uitheme` :
    /// 6 × « rrggbb » séparés par une espace ; vide = couleurs d'origine).
    /// Valeur illisible, mal formée ou texte trop peu contrasté → vide.
    #[serde(deserialize_with = "lenient_ui_colors")]
    pub ui_colors_light: String,
    #[serde(deserialize_with = "lenient_ui_colors")]
    pub ui_colors_dark: String,
    #[serde(deserialize_with = "lenient_ui_colors")]
    pub ui_colors_blue: String,
    /// 2026-12-12 : Windows Hello redemandé à chaque connexion utilisant une
    /// passphrase enregistrée (défaut ; seul `false` le coupe). PROPRE à ce
    /// poste : jamais exporté ni importé (`LOCAL_SECURITY_KEYS`).
    #[serde(deserialize_with = "lenient_true")]
    pub hello_each_connection: bool,
    /// Délai de grâce de Hello (minutes, liste fermée
    /// `limits::HELLO_GRACE_CHOICES_MIN` ; autre valeur → 0 = à chaque connexion).
    #[serde(deserialize_with = "lenient_hello_grace")]
    pub hello_grace_min: u32,
    /// 7.1.1 : animations d'ouverture des menus, fenêtres et panneaux (défaut :
    /// activées ; seul `false` les coupe). Jamais au verrouillage ni sur les
    /// dialogues de sécurité, rien au repos (`app/ui/theme.slint`).
    #[serde(deserialize_with = "lenient_true")]
    pub ui_animations: bool,
    /// 7.1.2 : conseil « compte Windows sans mot de passe » déjà affiché (une
    /// seule fois ; seul `true` compte). Propre au poste (`LOCAL_SECURITY_KEYS`).
    #[serde(deserialize_with = "lenient_false")]
    pub blank_account_warned: bool,
    /// 7.1.2 : état du compte Windows tel que Windows l'a confirmé : `true` sans
    /// mot de passe (bouton [Déverrouiller]), `false` avec, `null` inconnu (autre
    /// valeur → inconnu). AFFICHAGE seulement : chaque ouverture est revérifiée
    /// par Windows. Propre au poste (`LOCAL_SECURITY_KEYS`).
    #[serde(deserialize_with = "lenient_opt_bool")]
    pub windows_account_blank: Option<bool>,
    /// 7.1.3 : Ctrl+V seul part au distant (^V, Vim : sélection en bloc) au lieu de
    /// coller (défaut : colle ; seul `true` compte). Affaiblit la protection du
    /// collage encadré (^V tapé avant un collage) : PROPRE au poste, jamais
    /// importé d'une sauvegarde (`LOCAL_SECURITY_KEYS`).
    #[serde(deserialize_with = "lenient_false")]
    pub ctrl_v_remote: bool,
    /// 7.1.4 : onglets en trop sur la ligne d'un groupe : identifiant de la liste
    /// FERMÉE `limits::TAB_OVERFLOW_IDS` (« list » = surplus dans la liste du
    /// bouton voisin du « + », défaut). Lecture tolérante ; EXCLU de la
    /// sauvegarde chiffrée (réglage d'apparence de ce poste).
    #[serde(deserialize_with = "lenient_tab_overflow")]
    pub ui_tab_overflow: String,
    /// 7.1.5 : mot de passe Windows demandé AVANT Windows Hello (défaut : Hello ;
    /// seul `true` compte). Change l'ordre, jamais l'exigence de vérification. Propre
    /// au poste (`LOCAL_SECURITY_KEYS`).
    #[serde(deserialize_with = "lenient_false")]
    pub verify_password_first: bool,
    /// 7.1.5 : une combinaison sans effet connu est relue selon la disposition du
    /// clavier (AZERTY : Ctrl+à = Ctrl+0 ; russe : Ctrl+с = Ctrl+C). Activé ; seul
    /// `false` le coupe. Clavier de CE poste (`LOCAL_SECURITY_KEYS`).
    #[serde(deserialize_with = "lenient_true")]
    pub ctrl_by_layout: bool,
    /// 7.1.5 : « Tout sélectionner » dans une console prend d'abord la commande en cours
    /// de frappe, puis tout au second appui. Activé ; seul `false` le coupe. Propre au
    /// poste (`LOCAL_SECURITY_KEYS`).
    #[serde(deserialize_with = "lenient_true")]
    pub select_command_first: bool,
}

/// V6 : réglages d'apparence (exclus de la sauvegarde, conservés à l'import) ;
/// V7 : + `ui_opacity` ; 7.1.0 : + `ui_logo` ; 2026-12-12 : + thème, couleurs et animations ;
/// 7.1.4 : + `ui_tab_overflow`.
pub const APPEARANCE_KEYS: [&str; 15] = [
    "term_scheme",
    "term_bg",
    "term_opacity",
    "term_acrylic",
    "term_font",
    "wheel_zoom",
    "wheel_zoom_plain",
    "ui_opacity",
    "ui_logo",
    "ui_theme",
    "ui_colors_light",
    "ui_colors_dark",
    "ui_colors_blue",
    "ui_animations",
    "ui_tab_overflow",
];

/// 2026-12-12 : politique Windows Hello de CE poste : exclue de la sauvegarde
/// et gardée à l'import (une sauvegarde ne peut jamais l'affaiblir).
/// 7.1.2 : + `blank_account_warned` et `windows_account_blank` (compte de CE poste).
/// 7.1.3 : + `ctrl_v_remote` (une sauvegarde ne rend jamais Ctrl+V au distant).
/// 7.1.5 : + `verify_password_first` (compte de CE poste), `ctrl_by_layout` et
/// `select_command_first` (son clavier).
pub const LOCAL_SECURITY_KEYS: [&str; 8] = [
    "hello_each_connection",
    "hello_grace_min",
    "blank_account_warned",
    "windows_account_blank",
    "ctrl_v_remote",
    "verify_password_first",
    "ctrl_by_layout",
    "select_command_first",
];

/// V6 : valeur scalaire lue sans jamais construire de structure imbriquée
/// (même visiteur que `pref_in`) ; une chaîne de plus de 64 octets est ignorée.
enum Scalar {
    Str(String),
    Bool(bool),
    Num(f64),
    Other,
}

fn scalar_in<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Scalar, D::Error> {
    use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
    struct V;
    impl<'de> Visitor<'de> for V {
        type Value = Scalar;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("setting value")
        }
        fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<Scalar, E> {
            Ok(if s.len() <= sshclient_core::limits::MAX_FONT_FAMILY_BYTES {
                Scalar::Str(s.to_owned())
            } else {
                Scalar::Other
            })
        }
        fn visit_bool<E: serde::de::Error>(self, b: bool) -> Result<Scalar, E> {
            Ok(Scalar::Bool(b))
        }
        #[allow(clippy::cast_precision_loss)]
        fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Scalar, E> {
            Ok(Scalar::Num(v as f64))
        }
        #[allow(clippy::cast_precision_loss)]
        fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Scalar, E> {
            Ok(Scalar::Num(v as f64))
        }
        fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Scalar, E> {
            Ok(Scalar::Num(v))
        }
        fn visit_unit<E: serde::de::Error>(self) -> Result<Scalar, E> {
            Ok(Scalar::Other)
        }
        fn visit_none<E: serde::de::Error>(self) -> Result<Scalar, E> {
            Ok(Scalar::Other)
        }
        fn visit_some<D2: serde::Deserializer<'de>>(self, d: D2) -> Result<Scalar, D2::Error> {
            d.deserialize_any(self)
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Scalar, A::Error> {
            while a.next_element::<IgnoredAny>()?.is_some() {}
            Ok(Scalar::Other)
        }
        fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Scalar, A::Error> {
            while a.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            Ok(Scalar::Other)
        }
    }
    d.deserialize_any(V)
}

/// V6 : jeu de couleurs : identifiant connu, sinon « Sentier ».
fn lenient_scheme<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match scalar_in(d)? {
        Scalar::Str(s) => sshclient_core::schemes::sanitize_id(&s).to_owned(),
        _ => sshclient_core::schemes::DEFAULT_SCHEME.to_owned(),
    })
}

/// V6 : fond : `sentier` ou (7.1.0) `logo`, sinon celui du jeu.
fn lenient_bg<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match scalar_in(d)? {
        Scalar::Str(s) => sshclient_core::schemes::sanitize_bg(&s).to_owned(),
        _ => sshclient_core::schemes::BG_SCHEME.to_owned(),
    })
}

/// V6 : opacité : nombre fini → borné et arrondi au pas ; autre → 100 (opaque).
fn lenient_opacity<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    use sshclient_core::limits::{bounded_opacity, MAX_TERM_OPACITY_PCT};
    Ok(match scalar_in(d)? {
        Scalar::Num(v) if v.is_finite() => {
            #[allow(clippy::cast_possible_truncation)]
            let r = v.round().clamp(-1.0e6, 1.0e6) as i64;
            bounded_opacity(r)
        }
        _ => MAX_TERM_OPACITY_PCT,
    })
}

/// V7 : opacité de l'interface : nombre fini → borné (30–100) et arrondi au
/// pas ; autre → 100 (opaque).
fn lenient_ui_opacity<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    use sshclient_core::limits::{bounded_ui_opacity, MAX_UI_OPACITY_PCT};
    Ok(match scalar_in(d)? {
        Scalar::Num(v) if v.is_finite() => {
            #[allow(clippy::cast_possible_truncation)]
            let r = v.round().clamp(-1.0e6, 1.0e6) as i64;
            bounded_ui_opacity(r)
        }
        _ => MAX_UI_OPACITY_PCT,
    })
}

/// 7.1.0 : logo : identifiant de la liste fermée, sinon l'original.
fn lenient_logo<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match scalar_in(d)? {
        Scalar::Str(s) => sshclient_core::limits::sanitize_logo(&s).to_owned(),
        _ => sshclient_core::limits::DEFAULT_LOGO.to_owned(),
    })
}

/// 2026-12-12 : thème de l'interface : identifiant connu, sinon « system ».
fn lenient_ui_theme<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match scalar_in(d)? {
        Scalar::Str(s) => sshclient_core::limits::sanitize_ui_theme(&s).to_owned(),
        _ => sshclient_core::limits::DEFAULT_UI_THEME.to_owned(),
    })
}

/// 7.1.4 : onglets en trop : identifiant connu, sinon « list ».
fn lenient_tab_overflow<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match scalar_in(d)? {
        Scalar::Str(s) => sshclient_core::limits::sanitize_tab_overflow(&s).to_owned(),
        _ => sshclient_core::limits::DEFAULT_TAB_OVERFLOW.to_owned(),
    })
}

/// 2026-12-12 : couleurs d'un thème : texte valide et lisible, sinon vide (origine).
fn lenient_ui_colors<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match scalar_in(d)? {
        Scalar::Str(s) => sshclient_core::uitheme::sanitize_stored(&s),
        _ => String::new(),
    })
}

/// 2026-12-12 : délai de grâce de Hello : entier de la liste fermée, sinon 0.
fn lenient_hello_grace<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    use sshclient_core::limits::{hello_grace_index, hello_grace_min};
    Ok(match scalar_in(d)? {
        Scalar::Num(v) if v.is_finite() => {
            #[allow(clippy::cast_possible_truncation)]
            let m = v.round().clamp(-1.0e6, 1.0e6) as i64;
            hello_grace_min(i64::try_from(hello_grace_index(m)).unwrap_or(0))
        }
        _ => 0,
    })
}

/// V6 : police : nom de famille valide (borné, sans contrôle ni caractère
/// invisible), sinon police intégrée.
fn lenient_font<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match scalar_in(d)? {
        Scalar::Str(s) if crate::fontname::valid_family(&s) => s,
        _ => String::new(),
    })
}

/// V6 : interrupteur désactivé par défaut : seul `true` l'active.
fn lenient_false<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(matches!(scalar_in(d)?, Scalar::Bool(true)))
}

/// 7.1.2 : booléen facultatif : seul un booléen compte, tout le reste → `None`.
fn lenient_opt_bool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    Ok(match scalar_in(d)? {
        Scalar::Bool(b) => Some(b),
        _ => None,
    })
}

/// V6 : interrupteur activé par défaut : seul `false` le coupe.
fn lenient_true<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(!matches!(scalar_in(d)?, Scalar::Bool(false)))
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            window_x: None,
            window_y: None,
            window_width: 1200,
            window_height: 760,
            maximized: false,
            layout: 0,
            ratio: 0.5,
            sidebar_visible: true,
            show_hidden: false,
            font_px: DEFAULT_FONT_PX,
            scrollback: DEFAULT_SCROLLBACK,
            parallel_transfers: DEFAULT_PARALLEL_TRANSFERS,
            preserve_mtime: true,
            status_refresh_min: 0,
            autolock_min: DEFAULT_AUTOLOCK_MIN,
            actions_sha256: String::new(),
            panel_ratio: DEFAULT_PANEL_RATIO,
            lang: LangPref::Auto,
            date_format: DateFmt::Auto,
            time_format: TimeFmt::Auto,
            size_units: SizeUnits::Auto,
            decimal_separator: DecimalSep::Auto,
            term_scheme: sshclient_core::schemes::DEFAULT_SCHEME.to_owned(),
            term_bg: sshclient_core::schemes::BG_SCHEME.to_owned(),
            term_opacity: sshclient_core::limits::MAX_TERM_OPACITY_PCT,
            term_acrylic: false,
            term_font: String::new(),
            wheel_zoom: true,
            wheel_zoom_plain: false,
            ui_opacity: sshclient_core::limits::MAX_UI_OPACITY_PCT,
            ui_logo: sshclient_core::limits::DEFAULT_LOGO.to_owned(),
            ui_theme: sshclient_core::limits::DEFAULT_UI_THEME.to_owned(),
            ui_colors_light: String::new(),
            ui_colors_dark: String::new(),
            ui_colors_blue: String::new(),
            hello_each_connection: true,
            hello_grace_min: 0,
            ui_animations: true,
            blank_account_warned: false,
            windows_account_blank: None,
            ctrl_v_remote: false,
            ui_tab_overflow: sshclient_core::limits::DEFAULT_TAB_OVERFLOW.to_owned(),
            verify_password_first: false,
            ctrl_by_layout: true,
            select_command_first: true,
        }
    }
}

/// V4 J : lecture TOLÉRANTE de `panel_ratio` : valeur non numérique ou non
/// finie → défaut (le champ seul ; jamais la quarantaine de tout le fichier).
fn lenient_panel_ratio<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    #[allow(clippy::cast_possible_truncation)]
    let r = v.as_ref().and_then(serde_json::Value::as_f64).map_or(DEFAULT_PANEL_RATIO, |f| f as f32);
    Ok(bounded_ratio(r, MIN_PANEL_RATIO, MAX_PANEL_RATIO, DEFAULT_PANEL_RATIO))
}

/// V5.2 : réglage d'affichage écrit par son identifiant stable.
fn pref_out<T: PrefValue, S: serde::Serializer>(v: &T, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(v.id())
}

/// V5.2 : lecture TOLÉRANTE : chaîne inconnue, trop longue, autre type ou
/// `null` → « Automatique » (le champ seul ; jamais la quarantaine du fichier).
/// V5.2 (revue F) : seule une CHAÎNE est retenue ; toute autre valeur (nombre,
/// `null`, tableau, objet, même imbriqué au-delà de la limite de récursion de
/// `serde_json::Value`) est parcourue sans être construite (`IgnoredAny`) →
/// « Automatique », jamais une erreur qui mettrait le fichier en quarantaine.
fn pref_in<'de, T: PrefValue, D: serde::Deserializer<'de>>(d: D) -> Result<T, D::Error> {
    use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
    struct Lenient<T>(std::marker::PhantomData<T>);
    impl<'de, T: PrefValue> Visitor<'de> for Lenient<T> {
        type Value = T;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("setting id")
        }
        fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<T, E> {
            Ok(T::from_id(s))
        }
        fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<T, E> {
            Ok(T::from_id(""))
        }
        fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<T, E> {
            Ok(T::from_id(""))
        }
        fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<T, E> {
            Ok(T::from_id(""))
        }
        fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<T, E> {
            Ok(T::from_id(""))
        }
        fn visit_unit<E: serde::de::Error>(self) -> Result<T, E> {
            Ok(T::from_id(""))
        }
        fn visit_none<E: serde::de::Error>(self) -> Result<T, E> {
            Ok(T::from_id(""))
        }
        fn visit_some<D2: serde::Deserializer<'de>>(self, d: D2) -> Result<T, D2::Error> {
            d.deserialize_any(self)
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<T, A::Error> {
            while a.next_element::<IgnoredAny>()?.is_some() {}
            Ok(T::from_id(""))
        }
        fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<T, A::Error> {
            while a.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            Ok(T::from_id(""))
        }
    }
    d.deserialize_any(Lenient(std::marker::PhantomData))
}

impl Settings {
    /// V5.2 : les 5 réglages d'affichage.
    pub fn display_prefs(&self) -> DisplayPrefs {
        DisplayPrefs {
            lang: self.lang,
            date: self.date_format,
            time: self.time_format,
            units: self.size_units,
            sep: self.decimal_separator,
        }
    }

    /// V6 : recopie les réglages d'apparence de `local` (import d'une sauvegarde :
    /// ils restent ceux de ce poste).
    pub fn keep_appearance_of(&mut self, local: &Settings) {
        self.term_scheme.clone_from(&local.term_scheme);
        self.term_bg.clone_from(&local.term_bg);
        self.term_opacity = local.term_opacity;
        self.term_acrylic = local.term_acrylic;
        self.term_font.clone_from(&local.term_font);
        self.wheel_zoom = local.wheel_zoom;
        self.wheel_zoom_plain = local.wheel_zoom_plain;
        self.ui_opacity = local.ui_opacity;
        self.ui_logo.clone_from(&local.ui_logo);
        self.ui_theme.clone_from(&local.ui_theme);
        self.ui_colors_light.clone_from(&local.ui_colors_light);
        self.ui_colors_dark.clone_from(&local.ui_colors_dark);
        self.ui_colors_blue.clone_from(&local.ui_colors_blue);
        self.ui_animations = local.ui_animations;
        self.ui_tab_overflow.clone_from(&local.ui_tab_overflow);
    }

    /// 2026-12-12 : recopie la politique Windows Hello de `local` (import).
    pub fn keep_local_security_of(&mut self, local: &Settings) {
        self.hello_each_connection = local.hello_each_connection;
        self.hello_grace_min = local.hello_grace_min;
        self.blank_account_warned = local.blank_account_warned;
        self.windows_account_blank = local.windows_account_blank;
        self.ctrl_v_remote = local.ctrl_v_remote;
        self.verify_password_first = local.verify_password_first;
        self.ctrl_by_layout = local.ctrl_by_layout;
        self.select_command_first = local.select_command_first;
    }

    /// 7.1.5 : mot de passe Windows d'abord ? Sans objet pour un compte connu sans mot
    /// de passe ([Déverrouiller], aucune saisie).
    #[must_use]
    pub fn password_first(&self) -> bool {
        self.verify_password_first && self.windows_account_blank != Some(true)
    }

    /// 2026-12-12 : politique Windows Hello à la connexion.
    pub fn hello_policy(&self) -> sshclient_core::access::HelloPolicy {
        sshclient_core::access::HelloPolicy {
            each_connection: self.hello_each_connection,
            grace_min: self.hello_grace_min,
        }
    }

    /// 2026-12-12 : couleurs enregistrées d'un thème (texte, vide = origine).
    pub fn ui_colors(&self, p: sshclient_core::uitheme::UiPalette) -> &str {
        use sshclient_core::uitheme::UiPalette;
        match p {
            UiPalette::Light => &self.ui_colors_light,
            UiPalette::Dark => &self.ui_colors_dark,
            UiPalette::Blue => &self.ui_colors_blue,
        }
    }

    /// 2026-12-12 : enregistre les couleurs d'un thème (normalisées ; origine → vide).
    pub fn set_ui_colors(
        &mut self,
        p: sshclient_core::uitheme::UiPalette,
        k: &sshclient_core::uitheme::Keys,
    ) {
        use sshclient_core::uitheme::UiPalette;
        let s = sshclient_core::uitheme::store_keys(p, k);
        match p {
            UiPalette::Light => self.ui_colors_light = s,
            UiPalette::Dark => self.ui_colors_dark = s,
            UiPalette::Blue => self.ui_colors_blue = s,
        }
    }

    /// V5.2 : enregistre les 5 réglages d'affichage.
    pub fn set_display_prefs(&mut self, p: DisplayPrefs) {
        self.lang = p.lang;
        self.date_format = p.date;
        self.time_format = p.time;
        self.size_units = p.units;
        self.decimal_separator = p.sep;
    }

    /// Ramène chaque valeur dans ses bornes (fichier édité à la main, hostile…).
    pub fn sanitized(mut self) -> Self {
        let d = Settings::default();
        self.window_width = self.window_width.clamp(400, 16_000);
        self.window_height = self.window_height.clamp(300, 16_000);
        let pos_ok = |v: Option<i32>| v.filter(|p| (-32_000..=32_000).contains(p));
        self.window_x = pos_ok(self.window_x);
        self.window_y = pos_ok(self.window_y);
        if self.layout > 2 {
            self.layout = d.layout;
        }
        self.ratio = bounded_ratio(self.ratio, MIN_SPLIT_RATIO, MAX_SPLIT_RATIO, DEFAULT_SPLIT_RATIO);
        self.panel_ratio =
            bounded_ratio(self.panel_ratio, MIN_PANEL_RATIO, MAX_PANEL_RATIO, DEFAULT_PANEL_RATIO);
        self.font_px = self.font_px.clamp(MIN_FONT_PX, MAX_FONT_PX);
        self.scrollback = self.scrollback.clamp(MIN_SCROLLBACK, MAX_SCROLLBACK);
        self.parallel_transfers =
            self.parallel_transfers.clamp(MIN_PARALLEL_TRANSFERS, MAX_PARALLEL_TRANSFERS);
        self.status_refresh_min = self.status_refresh_min.min(MAX_STATUS_REFRESH_MIN);
        self.autolock_min = self.autolock_min.min(MAX_AUTOLOCK_MIN);
        // Empreinte mal formée : oubliée (le chargement des actions échoue alors fermé).
        if !sshclient_core::actions::fingerprint_ok(&self.actions_sha256) {
            self.actions_sha256.clear();
        }
        self.term_scheme = sshclient_core::schemes::sanitize_id(&self.term_scheme).to_owned();
        self.term_bg = sshclient_core::schemes::sanitize_bg(&self.term_bg).to_owned();
        if !crate::fontname::valid_family(&self.term_font) {
            self.term_font.clear();
        }
        self.term_opacity = sshclient_core::limits::bounded_opacity(i64::from(self.term_opacity));
        self.ui_opacity = sshclient_core::limits::bounded_ui_opacity(i64::from(self.ui_opacity));
        self.ui_logo = sshclient_core::limits::sanitize_logo(&self.ui_logo).to_owned();
        self.ui_theme = sshclient_core::limits::sanitize_ui_theme(&self.ui_theme).to_owned();
        self.ui_colors_light = sshclient_core::uitheme::sanitize_stored(&self.ui_colors_light);
        self.ui_colors_dark = sshclient_core::uitheme::sanitize_stored(&self.ui_colors_dark);
        self.ui_colors_blue = sshclient_core::uitheme::sanitize_stored(&self.ui_colors_blue);
        if !sshclient_core::limits::HELLO_GRACE_CHOICES_MIN.contains(&self.hello_grace_min) {
            self.hello_grace_min = 0;
        }
        self
    }

    /// Charge ; fichier corrompu → mis de côté, valeurs par défaut, message.
    pub fn load(path: &Path) -> (Settings, Option<String>) {
        let l = appfile::load_json_tolerant::<Settings>(path, MAX_APP_FILE_BYTES);
        (l.value.sanitized(), l.warning)
    }

    /// Relecture sans remplacer la mémoire (`appfile::peek_json`).
    pub fn peek(path: &Path) -> Result<Settings, String> {
        appfile::peek_json::<Settings>(path, MAX_APP_FILE_BYTES).map(|l| l.value.sanitized())
    }

    pub fn save(&self, path: &Path, replacer: &dyn FileReplacer) -> std::io::Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        appfile::write_atomic(path, &json, replacer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sshclient_core::ports::RenameReplacer;
    use sshclient_core::testutil::{Rng, TempDir};

    /// 7.1.5 (audit S-4) : illisible au démarrage seulement : jamais écrasé ensuite.
    #[test]
    fn v715_unreadable_file_is_never_overwritten() {
        let d = TempDir::new("reglages-v715");
        let p = d.path().join("settings.json");
        let kept = b"contenu de l'utilisateur";
        let (v, w) = sshclient_core::testutil::unreadable_while(&p, kept, || Settings::load(&p)).unwrap();
        assert!(w.unwrap().contains("illisible"));
        assert!(v.save(&p, &RenameReplacer).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), kept);
    }

    #[test]
    fn roundtrip_and_bounds() {
        let d = TempDir::new("settings");
        let p = d.path().join("settings.json");
        let mut s = Settings { font_px: 18, layout: 1, ratio: 0.3, ..Settings::default() };
        s.save(&p, &RenameReplacer).unwrap();
        let (l, w) = Settings::load(&p);
        assert!(w.is_none());
        assert_eq!(l, s);
        s.font_px = 60_000;
        s.layout = 200;
        s.ratio = f32::NAN;
        s.parallel_transfers = 0;
        s.scrollback = usize::MAX;
        s.window_x = Some(i32::MIN);
        let c = s.sanitized();
        assert_eq!(c.font_px, MAX_FONT_PX);
        assert_eq!(c.layout, 0);
        assert!((c.ratio - 0.5).abs() < f32::EPSILON);
        assert_eq!(c.parallel_transfers, MIN_PARALLEL_TRANSFERS);
        assert_eq!(c.scrollback, MAX_SCROLLBACK);
        assert_eq!(c.window_x, None);
        let low = Settings { scrollback: 0, font_px: 0, ..Settings::default() }.sanitized();
        assert_eq!(low.scrollback, MIN_SCROLLBACK);
        assert_eq!(low.font_px, MIN_FONT_PX);
    }

    #[test]
    fn actions_fingerprint_kept_or_cleared() {
        let good = sshclient_core::actions::fingerprint(b"{}");
        let s = Settings { actions_sha256: good.clone(), ..Settings::default() }.sanitized();
        assert_eq!(s.actions_sha256, good);
        for bad in ["zz", "", &good.to_uppercase(), &format!("{good}0"), "a\u{0}b"] {
            let s = Settings { actions_sha256: bad.to_owned(), ..Settings::default() }.sanitized();
            assert!(s.actions_sha256.is_empty(), "{bad:?}");
        }
        // Ancien fichier sans le champ : vide (référence inconnue).
        let s: Settings = serde_json::from_str(r#"{"font_px":14}"#).unwrap();
        assert!(s.sanitized().actions_sha256.is_empty());
    }

    #[test]
    fn prefs_bounds() {
        let p = Prefs::from_ui(i32::MIN, i32::MIN, i32::MIN, 0, 10);
        assert_eq!((p.font_px, p.scrollback, p.parallel_transfers), (8, 100, 1));
        let p = Prefs::from_ui(i32::MAX, i32::MAX, i32::MAX, 0, 10);
        assert_eq!((p.font_px, p.scrollback, p.parallel_transfers), (48, 100_000, 4));
        let p = Prefs::from_ui(7, 99, 0, 0, 10);
        assert_eq!((p.font_px, p.scrollback, p.parallel_transfers), (8, 100, 1));
        let p = Prefs::from_ui(49, 100_001, 5, 0, 10);
        assert_eq!((p.font_px, p.scrollback, p.parallel_transfers), (48, 100_000, 4));
        let p = Prefs::from_ui(8, 100, 1, 0, 10);
        assert_eq!((p.font_px, p.scrollback, p.parallel_transfers), (8, 100, 1));
        let p = Prefs::from_ui(48, 100_000, 4, 0, 10);
        assert_eq!((p.font_px, p.scrollback, p.parallel_transfers), (48, 100_000, 4));
        assert_eq!(Prefs::from_ui(14, 2000, 2, -5, 10).status_refresh_min, 0);
        assert_eq!(Prefs::from_ui(14, 2000, 2, i32::MAX, 10).status_refresh_min, 1440);
        assert_eq!(Prefs::from_ui(14, 2000, 2, 1, 10).status_refresh_min, 1);
        assert_eq!(Prefs::from_ui(14, 2000, 2, 0, -1).autolock_min, 0);
        assert_eq!(Prefs::from_ui(14, 2000, 2, 0, 241).autolock_min, 240);
        assert_eq!(Prefs::from_ui(14, 2000, 2, 0, i32::MAX).autolock_min, 240);
        assert_eq!(Settings::default().autolock_min, 10);
        let s = Settings { status_refresh_min: u32::MAX, ..Settings::default() }.sanitized();
        assert_eq!(s.status_refresh_min, 1440);
    }

    #[test]
    fn corrupt_or_hostile_files_never_crash() {
        let d = TempDir::new("settings2");
        let p = d.path().join("settings.json");
        let mut rng = Rng::new(7);
        let cases: Vec<Vec<u8>> = vec![
            b"".to_vec(),
            b"{".to_vec(),
            b"{\"font_px\": 99999999999999999999}".to_vec(),
            b"{\"ratio\": 1e309}".to_vec(),
            b"{\"layout\": -1}".to_vec(),
            vec![0xff, 0xfe, 0xfd],
            rng.bytes(5000),
            rng.texty(5000, b"{}[]\":,0123456789truefalsenull"),
        ];
        for c in cases {
            std::fs::write(&p, &c).unwrap();
            let (s, _) = Settings::load(&p);
            assert_eq!(s.clone().sanitized(), s);
        }
        // Trop gros : refusé et mis de côté.
        std::fs::write(&p, vec![b' '; 2 * 1024 * 1024]).unwrap();
        let (s, w) = Settings::load(&p);
        assert_eq!(s, Settings::default());
        assert!(w.unwrap().contains("corrompu"));
        // Champs inconnus ignorés, valeurs partielles complétées.
        std::fs::write(&p, b"{\"inconnu\": 1, \"font_px\": 20}").unwrap();
        assert_eq!(Settings::load(&p).0.font_px, 20);
    }

    /// V5.2 : réglages d'affichage : fichier V5.1 (sans les champs) chargé à
    /// l'identique ; valeurs hostiles → « Automatique » sans quarantaine ;
    /// identifiants stables à l'écriture.
    #[test]
    fn v52_display_prefs_lenient_and_stable() {
        let d = TempDir::new("settings-display");
        let p = d.path().join("settings.json");
        // Fichier V5.1 : mêmes valeurs qu'avant, réglages d'affichage « Automatique ».
        std::fs::write(&p, b"{\"font_px\": 20, \"layout\": 1}").unwrap();
        let (s, w) = Settings::load(&p);
        assert!(w.is_none());
        assert_eq!((s.font_px, s.layout), (20, 1));
        assert_eq!(s.display_prefs(), DisplayPrefs::default());
        let huge = format!("{{\"lang\": \"{}\", \"font_px\": 20}}", "x".repeat(500_000));
        // Revue F : imbrication au-delà de la limite de récursion de serde_json (128).
        let deep = format!("{{\"lang\": {}1{}, \"font_px\": 20}}", "[".repeat(5000), "]".repeat(5000));
        let deep_obj =
            format!("{{\"lang\": {}1{}, \"font_px\": 20}}", "{\"a\":".repeat(300), "}".repeat(300));
        for json in [
            "{\"lang\": \"klingon\", \"font_px\": 20}",
            "{\"lang\": 7, \"date_format\": [1], \"time_format\": {}, \"size_units\": null, \"font_px\": 20}",
            "{\"lang\": \"fr\\u0000\", \"decimal_separator\": \"\\u202Ecomma\", \"font_px\": 20}",
            "{\"lang\": \"EN-US\", \"date_format\": \"DD/MM/YYYY\", \"font_px\": 20}",
            huge.as_str(),
            deep.as_str(),
            deep_obj.as_str(),
        ] {
            std::fs::write(&p, json).unwrap();
            let (s, w) = Settings::load(&p);
            assert!(w.is_none(), "aucune quarantaine : {:?}", json.get(..40));
            assert_eq!(s.font_px, 20);
            assert_eq!(s.display_prefs(), DisplayPrefs::default());
        }
        let want = DisplayPrefs {
            lang: LangPref::EnUs,
            date: DateFmt::Iso,
            time: TimeFmt::H24,
            units: SizeUnits::Binary,
            sep: DecimalSep::Point,
        };
        let mut s = Settings::default();
        s.set_display_prefs(want);
        s.save(&p, &RenameReplacer).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        for id in ["\"lang\": \"en-US\"", "\"date_format\": \"yyyy-mm-dd\"", "\"time_format\": \"24h\""] {
            assert!(text.contains(id), "{id}");
        }
        assert!(
            text.contains("\"size_units\": \"binary\"") && text.contains("\"decimal_separator\": \"point\"")
        );
        assert_eq!(Settings::load(&p).0.display_prefs(), want);
    }

    /// V4 E : largeur du panneau latéral bornée à la lecture (20–50 %).
    #[test]
    fn panel_ratio_bounded_on_load() {
        let d = TempDir::new("settings-panel");
        let p = d.path().join("settings.json");
        for (json, want) in [
            ("{\"panel_ratio\": 0.4}", 0.4_f32),
            ("{\"panel_ratio\": 0.05}", 0.2),
            ("{\"panel_ratio\": -3}", 0.2),
            ("{\"panel_ratio\": 0.99}", 0.5),
            ("{\"panel_ratio\": 1e300}", 0.3),
            ("{\"panel_ratio\": \"large\"}", 0.3),
            ("{\"panel_ratio\": null}", 0.3),
            ("{}", 0.3),
        ] {
            std::fs::write(&p, json).unwrap();
            let s = Settings::load(&p).0;
            assert!((s.panel_ratio - want).abs() < 1e-6, "{json} → {}", s.panel_ratio);
        }
        // V4 J : mauvais type → champ seul ignoré, le reste du fichier conservé.
        std::fs::write(&p, "{\"panel_ratio\": \"large\", \"font_px\": 20}").unwrap();
        let (s, w) = Settings::load(&p);
        assert!(w.is_none(), "aucune quarantaine");
        assert_eq!(s.font_px, 20);
        let s = Settings { panel_ratio: f32::NAN, ..Settings::default() }.sanitized();
        assert!((s.panel_ratio - 0.3).abs() < f32::EPSILON);
    }

    /// V6 : réglages d'apparence : absents, d'un autre type, inconnus, trop
    /// longs, imbriqués ou hors bornes → défaut, champ par champ, sans
    /// quarantaine du fichier (les autres réglages sont gardés).
    #[test]
    fn v6_appearance_settings_lenient() {
        let d = TempDir::new("settings-v6");
        let p = d.path().join("settings.json");
        let deep = format!("{}1{}", "[".repeat(5000), "]".repeat(5000));
        let long = format!("\"{}\"", "c".repeat(500_000));
        let cases = [
            ("absent", String::new(), "sentier"),
            ("connu", "\"term_scheme\": \"campbell\",".to_owned(), "campbell"),
            ("inconnu", "\"term_scheme\": \"klingon\",".to_owned(), "sentier"),
            ("casse", "\"term_scheme\": \"CAMPBELL\",".to_owned(), "sentier"),
            ("nombre", "\"term_scheme\": 7,".to_owned(), "sentier"),
            ("null", "\"term_scheme\": null,".to_owned(), "sentier"),
            ("objet", "\"term_scheme\": {\"a\": [1, 2]},".to_owned(), "sentier"),
            ("imbriqué", format!("\"term_scheme\": {deep},"), "sentier"),
            ("long", format!("\"term_scheme\": {long},"), "sentier"),
            ("NUL", r#""term_scheme": "cga\u0000","#.to_owned(), "sentier"),
            ("bidi", r#""term_scheme": "\u202Ecga","#.to_owned(), "sentier"),
        ];
        for (what, field, scheme) in cases {
            std::fs::write(&p, format!("{{{field} \"font_px\": 20}}")).unwrap();
            let (s, w) = Settings::load(&p);
            assert!(w.is_none(), "{what} : quarantaine inattendue");
            assert_eq!(s.font_px, 20, "{what}");
            assert_eq!(s.term_scheme, scheme, "{what}");
        }
        // Opacité : bornes, arrondi au pas, types hostiles.
        let opacity = [
            ("absente", String::new(), 100),
            ("50", "\"term_opacity\": 50,".to_owned(), 50),
            ("52", "\"term_opacity\": 52,".to_owned(), 50),
            ("57.6", "\"term_opacity\": 57.6,".to_owned(), 60),
            ("0", "\"term_opacity\": 0,".to_owned(), 30),
            ("négative", "\"term_opacity\": -40,".to_owned(), 30),
            ("énorme", "\"term_opacity\": 1e300,".to_owned(), 100),
            ("u64", "\"term_opacity\": 18446744073709551615,".to_owned(), 100),
            ("chaîne", "\"term_opacity\": \"50\",".to_owned(), 100),
            ("null", "\"term_opacity\": null,".to_owned(), 100),
            ("imbriquée", format!("\"term_opacity\": {deep},"), 100),
        ];
        for (what, field, want) in opacity {
            std::fs::write(&p, format!("{{{field} \"font_px\": 20}}")).unwrap();
            let (s, w) = Settings::load(&p);
            assert!(w.is_none(), "opacité {what} : quarantaine inattendue");
            assert_eq!((s.term_opacity, s.font_px), (want, 20), "opacité {what}");
        }
        // Fond : seul « sentier » choisit celui de Sentier ; tout le reste → celui du jeu.
        for (json, want) in [
            ("\"sentier\"", "sentier"),
            ("\"scheme\"", "scheme"),
            ("\"SENTIER\"", "scheme"),
            ("1", "scheme"),
            ("null", "scheme"),
            ("{\"a\": 1}", "scheme"),
        ] {
            std::fs::write(&p, format!("{{\"term_bg\": {json}, \"font_px\": 20}}")).unwrap();
            let (s, w) = Settings::load(&p);
            assert!(w.is_none());
            assert_eq!((s.term_bg.as_str(), s.font_px), (want, 20), "fond {json}");
        }
        // Acrylique : seul `true` l'active.
        for (json, want) in [
            ("true", true),
            ("false", false),
            ("\"true\"", false),
            ("1", false),
            ("null", false),
            ("[true]", false),
        ] {
            std::fs::write(&p, format!("{{\"term_acrylic\": {json}, \"font_px\": 20}}")).unwrap();
            let (s, w) = Settings::load(&p);
            assert!(w.is_none());
            assert_eq!((s.term_acrylic, s.font_px), (want, 20), "acrylique {json}");
        }
        // Police : nom valide gardé ; contrôle, invisible, trop long, autre type → intégrée.
        let long_font = format!("\"{}\"", "F".repeat(65));
        for (json, want) in [
            (r#""Consolas""#.to_owned(), "Consolas"),
            (r#""Cascadia Mono""#.to_owned(), "Cascadia Mono"),
            (r#""Con\u0000solas""#.to_owned(), ""),
            (r#""\u202EConsolas""#.to_owned(), ""),
            (long_font, ""),
            ("7".to_owned(), ""),
            ("null".to_owned(), ""),
            ("[\"Consolas\"]".to_owned(), ""),
        ] {
            std::fs::write(&p, format!("{{\"term_font\": {json}, \"font_px\": 20}}")).unwrap();
            let (s, w) = Settings::load(&p);
            assert!(w.is_none());
            assert_eq!((s.term_font.as_str(), s.font_px), (want, 20), "police {json}");
        }
        let s = Settings { term_font: "A\u{7}B".into(), ..Settings::default() }.sanitized();
        assert!(s.term_font.is_empty());
        // Zoom : activé sauf `false` explicite ; molette seule désactivée sauf `true`.
        for (json, zoom, plain) in [
            ("{}", true, false),
            ("{\"wheel_zoom\": false, \"wheel_zoom_plain\": true}", false, true),
            ("{\"wheel_zoom\": \"false\", \"wheel_zoom_plain\": \"true\"}", true, false),
            ("{\"wheel_zoom\": 0, \"wheel_zoom_plain\": 1}", true, false),
            ("{\"wheel_zoom\": null, \"wheel_zoom_plain\": [true]}", true, false),
        ] {
            std::fs::write(&p, json).unwrap();
            let (s, w) = Settings::load(&p);
            assert!(w.is_none());
            assert_eq!((s.wheel_zoom, s.wheel_zoom_plain), (zoom, plain), "zoom {json}");
        }
        // Valeurs rétablies par `sanitized` même construites à la main.
        let s = Settings { term_scheme: "x".repeat(100), term_opacity: 7, ..Settings::default() }.sanitized();
        assert_eq!((s.term_scheme.as_str(), s.term_opacity), ("sentier", 30));
        let s = Settings { term_opacity: 255, ..Settings::default() }.sanitized();
        assert_eq!(s.term_opacity, 100);
        // Aller-retour.
        let s = Settings { term_scheme: "tango-light".into(), ..Settings::default() };
        s.save(&p, &RenameReplacer).unwrap();
        assert_eq!(Settings::load(&p).0.term_scheme, "tango-light");
    }

    /// V7 : `ui_opacity` : absente (fichier V6.1) → 100 ; bornes 30–100, pas
    /// de 5 ; valeur corrompue ou d'un autre type → 100, sans quarantaine ;
    /// recopiée à l'import (propre au poste) ; `sanitized` la borne.
    #[test]
    fn v7_ui_opacity_lenient() {
        let d = TempDir::new("settings-ui-opacity");
        let p = d.path().join("settings.json");
        let deep = format!("{}1{}", "[".repeat(5000), "]".repeat(5000));
        for (what, field, want) in [
            ("absente (V6.1)", String::new(), 100),
            ("70", "\"ui_opacity\": 70,".to_owned(), 70),
            ("72", "\"ui_opacity\": 72,".to_owned(), 70),
            ("30 (minimum)", "\"ui_opacity\": 30,".to_owned(), 30),
            ("0", "\"ui_opacity\": 0,".to_owned(), 30),
            ("négative", "\"ui_opacity\": -40,".to_owned(), 30),
            ("énorme", "\"ui_opacity\": 1e300,".to_owned(), 100),
            ("u64", "\"ui_opacity\": 18446744073709551615,".to_owned(), 100),
            ("chaîne", "\"ui_opacity\": \"60\",".to_owned(), 100),
            ("booléen", "\"ui_opacity\": true,".to_owned(), 100),
            ("null", "\"ui_opacity\": null,".to_owned(), 100),
            ("imbriquée", format!("\"ui_opacity\": {deep},"), 100),
        ] {
            std::fs::write(&p, format!("{{{field} \"font_px\": 20}}")).unwrap();
            let (s, w) = Settings::load(&p);
            assert!(w.is_none(), "{what} : quarantaine inattendue");
            assert_eq!((s.ui_opacity, s.font_px), (want, 20), "{what}");
        }
        for (v, want) in [(0_u8, 30_u8), (29, 30), (51, 50), (99, 100), (255, 100)] {
            assert_eq!(Settings { ui_opacity: v, ..Settings::default() }.sanitized().ui_opacity, want);
        }
        let mut imported = Settings { ui_opacity: 100, ..Settings::default() };
        imported.keep_appearance_of(&Settings { ui_opacity: 60, ..Settings::default() });
        assert_eq!(imported.ui_opacity, 60, "réglage local gardé à l'import");
        assert!(APPEARANCE_KEYS.contains(&"ui_opacity"), "exclue de la sauvegarde");
    }

    /// 7.1.0 : `ui_logo` : lecture tolérante (valeurs hostiles → original, jamais
    /// la quarantaine), bornée par `sanitized`, gardée à l'import, exclue de la sauvegarde.
    #[test]
    fn v71_ui_logo_lenient() {
        let d = sshclient_core::testutil::TempDir::new("v71-logo");
        let p = d.path().join("settings.json");
        let deep = format!("{}1{}", "[".repeat(5000), "]".repeat(5000));
        let long = format!("\"{}\"", "a".repeat(100_000));
        for (what, field, want) in [
            ("absente", String::new(), "original"),
            ("original", "\"ui_logo\": \"original\",".to_owned(), "original"),
            ("symbole", "\"ui_logo\": \"symbole\",".to_owned(), "symbole"),
            ("mono-noir", "\"ui_logo\": \"mono-noir\",".to_owned(), "mono-noir"),
            ("mono-blanc", "\"ui_logo\": \"mono-blanc\",".to_owned(), "mono-blanc"),
            ("inconnue", "\"ui_logo\": \"arc-en-ciel\",".to_owned(), "original"),
            ("casse", "\"ui_logo\": \"Symbole\",".to_owned(), "original"),
            ("chemin", "\"ui_logo\": \"C:/logo.svg\",".to_owned(), "original"),
            ("UNC", "\"ui_logo\": \"//serveur/partage/logo.svg\",".to_owned(), "original"),
            ("contrôle", "\"ui_logo\": \"symbole\\u0000\",".to_owned(), "original"),
            ("énorme", format!("\"ui_logo\": {long},"), "original"),
            ("nombre", "\"ui_logo\": 2,".to_owned(), "original"),
            ("booléen", "\"ui_logo\": true,".to_owned(), "original"),
            ("null", "\"ui_logo\": null,".to_owned(), "original"),
            ("objet", "\"ui_logo\": {\"a\": 1},".to_owned(), "original"),
            ("imbriquée", format!("\"ui_logo\": {deep},"), "original"),
        ] {
            std::fs::write(&p, format!("{{{field} \"font_px\": 20}}")).unwrap();
            let (s, w) = Settings::load(&p);
            assert!(w.is_none(), "{what} : quarantaine inattendue");
            assert_eq!((s.ui_logo.as_str(), s.font_px), (want, 20), "{what}");
        }
        let hostile = Settings { ui_logo: "../../logo".to_owned(), ..Settings::default() };
        assert_eq!(hostile.sanitized().ui_logo, "original");
        let mut imported = Settings { ui_logo: "mono-noir".to_owned(), ..Settings::default() };
        imported.keep_appearance_of(&Settings { ui_logo: "symbole".to_owned(), ..Settings::default() });
        assert_eq!(imported.ui_logo, "symbole", "réglage local gardé à l'import");
        assert!(APPEARANCE_KEYS.contains(&"ui_logo"), "exclue de la sauvegarde");
    }

    /// 7.1.1 : thème, couleurs des thèmes et Windows Hello à la connexion :
    /// lecture tolérante (valeurs hostiles → défaut sûr, jamais la quarantaine),
    /// bornés par `sanitized`, propres au poste (exclus de la sauvegarde, gardés à l'import).
    #[test]
    fn v711_theme_and_hello_lenient() {
        let d = TempDir::new("v711-theme-hello");
        let p = d.path().join("settings.json");
        let deep = format!("{}1{}", "[".repeat(5000), "]".repeat(5000));
        let blue = sshclient_core::uitheme::format_stored(&sshclient_core::uitheme::default_keys(
            sshclient_core::uitheme::UiPalette::Blue,
        ));
        let unreadable = "1c1c1c 2b2b2b 444444 1c1c1c 4cc2ff 264f78";
        let cases: Vec<(String, &str, &str, bool, u32)> = vec![
            (String::new(), "system", "", true, 0),
            ("\"ui_theme\": \"blue\",".into(), "blue", "", true, 0),
            ("\"ui_theme\": \"Blue\",".into(), "system", "", true, 0),
            ("\"ui_theme\": 2,".into(), "system", "", true, 0),
            (format!("\"ui_theme\": {deep},"), "system", "", true, 0),
            (format!("\"ui_colors_blue\": \"{blue}\","), "system", blue.as_str(), true, 0),
            (format!("\"ui_colors_blue\": \"{}\",", blue.to_uppercase()), "system", blue.as_str(), true, 0),
            (format!("\"ui_colors_blue\": \"{unreadable}\","), "system", "", true, 0),
            (format!("\"ui_colors_blue\": \"{blue} ffffff\","), "system", "", true, 0),
            ("\"ui_colors_blue\": \"#0064ff\",".into(), "system", "", true, 0),
            ("\"ui_colors_blue\": [1, 2],".into(), "system", "", true, 0),
            (format!("\"ui_colors_blue\": \"{}\",", "f".repeat(100_000)), "system", "", true, 0),
            ("\"hello_each_connection\": false,".into(), "system", "", false, 0),
            ("\"hello_each_connection\": \"false\",".into(), "system", "", true, 0),
            ("\"hello_each_connection\": 0,".into(), "system", "", true, 0),
            ("\"hello_each_connection\": null,".into(), "system", "", true, 0),
            ("\"hello_grace_min\": 15,".into(), "system", "", true, 15),
            ("\"hello_grace_min\": 60,".into(), "system", "", true, 60),
            ("\"hello_grace_min\": 7,".into(), "system", "", true, 0),
            ("\"hello_grace_min\": 240,".into(), "system", "", true, 0),
            ("\"hello_grace_min\": -5,".into(), "system", "", true, 0),
            ("\"hello_grace_min\": 1e300,".into(), "system", "", true, 0),
            ("\"hello_grace_min\": 18446744073709551615,".into(), "system", "", true, 0),
            ("\"hello_grace_min\": \"15\",".into(), "system", "", true, 0),
            (format!("\"hello_grace_min\": {deep},"), "system", "", true, 0),
        ];
        for (field, theme, colors, each, grace) in cases {
            std::fs::write(&p, format!("{{{field} \"font_px\": 20}}")).unwrap();
            let (s, w) = Settings::load(&p);
            let what = field.get(..60).unwrap_or(&field).to_owned();
            assert!(w.is_none(), "{what} : quarantaine inattendue");
            assert_eq!(s.font_px, 20, "{what}");
            assert_eq!(s.ui_theme, theme, "{what}");
            assert_eq!(s.ui_colors_blue, colors, "{what}");
            assert_eq!((s.hello_each_connection, s.hello_grace_min), (each, grace), "{what}");
        }
        // Valeurs construites à la main : bornées.
        let s = Settings {
            ui_theme: "../blue".into(),
            ui_colors_dark: unreadable.into(),
            hello_grace_min: 7,
            ..Settings::default()
        }
        .sanitized();
        assert_eq!((s.ui_theme.as_str(), s.ui_colors_dark.as_str(), s.hello_grace_min), ("system", "", 0));
        // Import : apparence et politique Hello de CE poste gardées.
        let local = Settings {
            ui_theme: "blue".into(),
            ui_colors_blue: blue.clone(),
            hello_each_connection: true,
            hello_grace_min: 0,
            ..Settings::default()
        };
        let mut imported = Settings {
            ui_theme: "light".into(),
            hello_each_connection: false,
            hello_grace_min: 60,
            ..Settings::default()
        };
        imported.keep_appearance_of(&local);
        imported.keep_local_security_of(&local);
        assert_eq!((imported.ui_theme.as_str(), imported.ui_colors_blue.as_str()), ("blue", blue.as_str()));
        assert!(imported.hello_each_connection, "une sauvegarde n'affaiblit jamais Hello");
        assert_eq!(imported.hello_grace_min, 0);
        for k in ["ui_theme", "ui_colors_light", "ui_colors_dark", "ui_colors_blue"] {
            assert!(APPEARANCE_KEYS.contains(&k), "{k} exclue de la sauvegarde");
        }
        for k in LOCAL_SECURITY_KEYS {
            assert!(serde_json::to_value(Settings::default()).unwrap().get(k).is_some(), "{k}");
        }
        // Aller-retour.
        let mut s = Settings { ui_theme: "blue".into(), hello_grace_min: 15, ..Settings::default() };
        s.set_ui_colors(
            sshclient_core::uitheme::UiPalette::Light,
            &sshclient_core::uitheme::default_keys(sshclient_core::uitheme::UiPalette::Light)
                .with(4, 0x0064ff),
        );
        s.save(&p, &RenameReplacer).unwrap();
        assert_eq!(Settings::load(&p).0, s);
        assert_eq!(
            s.ui_colors(sshclient_core::uitheme::UiPalette::Light),
            "f3f3f3 ffffff d0d0d0 1b1b1b 0064ff cce4f7"
        );
        assert_eq!(
            s.hello_policy(),
            sshclient_core::access::HelloPolicy { each_connection: true, grace_min: 15 }
        );
    }
    /// 7.1.3 : `ctrl_v_remote` : seul `true` rend Ctrl+V au distant ; une
    /// sauvegarde importée ne l'active jamais (réglage du poste gardé).
    #[test]
    fn v713_ctrl_v_remote_lenient_and_never_imported() {
        for (v, want) in [
            ("true", true),
            ("false", false),
            ("\"true\"", false),
            ("1", false),
            ("null", false),
            ("[true]", false),
        ] {
            let s: Settings = serde_json::from_str(&format!("{{\"ctrl_v_remote\": {v}}}")).unwrap();
            assert_eq!(s.ctrl_v_remote, want, "{v}");
        }
        assert!(!Settings::default().ctrl_v_remote, "défaut : Ctrl+V colle");
        assert!(LOCAL_SECURITY_KEYS.contains(&"ctrl_v_remote"), "exclu de la sauvegarde");
        let mut imported = Settings { ctrl_v_remote: true, ..Settings::default() };
        imported.keep_local_security_of(&Settings::default());
        assert!(!imported.ctrl_v_remote, "une sauvegarde ne rend jamais Ctrl+V au distant");
    }

    /// 7.1.2 : `blank_account_warned` : absent ou autre chose que `true` →
    /// faux (le conseil s'affichera) ; propre au poste : gardé à l'import.
    #[test]
    fn v712_blank_account_warned_lenient() {
        for (v, want) in [
            ("true", true),
            ("false", false),
            ("\"true\"", false),
            ("1", false),
            ("null", false),
            ("[true]", false),
        ] {
            let s: Settings = serde_json::from_str(&format!("{{\"blank_account_warned\": {v}}}")).unwrap();
            assert_eq!(s.blank_account_warned, want, "{v}");
        }
        assert!(!Settings::default().blank_account_warned);
        assert!(LOCAL_SECURITY_KEYS.contains(&"blank_account_warned"), "exclu de la sauvegarde");
        let local = Settings { blank_account_warned: true, ..Settings::default() };
        let mut imported = Settings::default();
        imported.keep_local_security_of(&local);
        assert!(imported.blank_account_warned, "réglage du poste gardé à l'import");
        // `windows_account_blank` : booléen ou inconnu, jamais la quarantaine.
        for (v, want) in [
            ("true", Some(true)),
            ("false", Some(false)),
            ("null", None),
            ("\"true\"", None),
            ("1", None),
            ("{\"a\": true}", None),
        ] {
            let s: Settings = serde_json::from_str(&format!("{{\"windows_account_blank\": {v}}}")).unwrap();
            assert_eq!(s.windows_account_blank, want, "{v}");
        }
        assert_eq!(Settings::default().windows_account_blank, None);
        assert!(LOCAL_SECURITY_KEYS.contains(&"windows_account_blank"), "exclu de la sauvegarde");
        let local = Settings { windows_account_blank: Some(true), ..Settings::default() };
        let mut imported = Settings { windows_account_blank: Some(false), ..Settings::default() };
        imported.keep_local_security_of(&local);
        assert_eq!(imported.windows_account_blank, Some(true), "réglage du poste gardé à l'import");
    }

    /// 7.1.1 : `ui_animations` (animation d'ouverture) : absente (fichier
    /// antérieur) → activée ; valeur d'un autre type ou hostile → activée, sans
    /// quarantaine ; propre au poste (exclue de la sauvegarde, gardée à l'import).
    #[test]
    fn v711_ui_animations_lenient() {
        let d = TempDir::new("v711-ui-animations");
        let p = d.path().join("settings.json");
        let deep = format!("{}1{}", "[".repeat(5000), "]".repeat(5000));
        let cases: Vec<(String, bool)> = vec![
            (String::new(), true),
            ("\"ui_animations\": false,".into(), false),
            ("\"ui_animations\": true,".into(), true),
            ("\"ui_animations\": \"false\",".into(), true),
            ("\"ui_animations\": 0,".into(), true),
            ("\"ui_animations\": null,".into(), true),
            ("\"ui_animations\": [false],".into(), true),
            (format!("\"ui_animations\": {deep},"), true),
        ];
        for (field, want) in cases {
            std::fs::write(&p, format!("{{{field} \"font_px\": 20}}")).unwrap();
            let (s, w) = Settings::load(&p);
            let what = field.get(..40).unwrap_or(&field).to_owned();
            assert!(w.is_none(), "{what} : quarantaine inattendue");
            assert_eq!(s.font_px, 20, "{what}");
            assert_eq!(s.ui_animations, want, "{what}");
        }
        assert!(APPEARANCE_KEYS.contains(&"ui_animations"), "exclue de la sauvegarde");
        let local = Settings { ui_animations: false, ..Settings::default() };
        let mut imported = Settings::default();
        imported.keep_appearance_of(&local);
        assert!(!imported.ui_animations, "réglage du poste gardé à l'import");
        let s = Settings { ui_animations: false, ..Settings::default() };
        s.save(&p, &RenameReplacer).unwrap();
        assert_eq!(Settings::load(&p).0, s);
    }

    /// 7.1.4 : `ui_tab_overflow` (onglets en trop) : absente (fichier antérieur)
    /// → « list » ; valeur inconnue, d'un autre type ou hostile → « list », sans
    /// quarantaine ; propre au poste (exclue de la sauvegarde, gardée à l'import).
    #[test]
    fn v714_ui_tab_overflow_lenient() {
        let d = TempDir::new("v714-tab-overflow");
        let p = d.path().join("settings.json");
        let deep = format!("{}1{}", "[".repeat(5000), "]".repeat(5000));
        let long = format!("\"{}\"", "g".repeat(100_000));
        let cases: Vec<(String, &str)> = vec![
            (String::new(), "list"),
            ("\"ui_tab_overflow\": \"group\",".into(), "group"),
            ("\"ui_tab_overflow\": \"compact\",".into(), "compact"),
            ("\"ui_tab_overflow\": \"list\",".into(), "list"),
            ("\"ui_tab_overflow\": \"Group\",".into(), "list"),
            ("\"ui_tab_overflow\": \"group \",".into(), "list"),
            ("\"ui_tab_overflow\": 2,".into(), "list"),
            ("\"ui_tab_overflow\": null,".into(), "list"),
            ("\"ui_tab_overflow\": [\"group\"],".into(), "list"),
            (format!("\"ui_tab_overflow\": {long},"), "list"),
            (format!("\"ui_tab_overflow\": {deep},"), "list"),
        ];
        for (field, want) in cases {
            std::fs::write(&p, format!("{{{field} \"font_px\": 20}}")).unwrap();
            let (s, w) = Settings::load(&p);
            let what = field.get(..40).unwrap_or(&field).to_owned();
            assert!(w.is_none(), "{what} : quarantaine inattendue");
            assert_eq!(s.font_px, 20, "{what}");
            assert_eq!(s.ui_tab_overflow, want, "{what}");
        }
        assert!(APPEARANCE_KEYS.contains(&"ui_tab_overflow"), "exclue de la sauvegarde");
        let local = Settings { ui_tab_overflow: "group".into(), ..Settings::default() };
        let mut imported = Settings { ui_tab_overflow: "compact".into(), ..Settings::default() };
        imported.keep_appearance_of(&local);
        assert_eq!(imported.ui_tab_overflow, "group", "réglage du poste gardé à l'import");
        let s = Settings { ui_tab_overflow: "compact".into(), ..Settings::default() };
        s.save(&p, &RenameReplacer).unwrap();
        assert_eq!(Settings::load(&p).0, s);
    }

    /// 7.1.5 : `verify_password_first` : seul `true` compte ; absente ou hostile →
    /// Hello d'abord, sans quarantaine ; jamais importée d'une sauvegarde.
    #[test]
    fn v715_verify_password_first_lenient_and_never_imported() {
        let d = TempDir::new("v715-password-first");
        let p = d.path().join("settings.json");
        let deep = format!("{}true{}", "[".repeat(5000), "]".repeat(5000));
        for (value, want) in [
            ("true", true),
            ("false", false),
            ("null", false),
            ("1", false),
            ("\"true\"", false),
            ("[true]", false),
            (deep.as_str(), false),
        ] {
            std::fs::write(&p, format!("{{\"verify_password_first\": {value}, \"font_px\": 20}}")).unwrap();
            let (s, w) = Settings::load(&p);
            let what = value.get(..10).unwrap_or(value);
            assert!(w.is_none(), "{what} : quarantaine inattendue");
            assert_eq!((s.font_px, s.verify_password_first, s.password_first()), (20, want, want), "{what}");
        }
        std::fs::write(&p, "{\"font_px\": 20}").unwrap();
        assert!(!Settings::load(&p).0.password_first(), "fichier antérieur : comme avant");
        assert!(LOCAL_SECURITY_KEYS.contains(&"verify_password_first"), "exclue de la sauvegarde");
        let on = Settings { verify_password_first: true, ..Settings::default() };
        let mut imported = on.clone();
        imported.keep_local_security_of(&Settings::default());
        assert!(!imported.verify_password_first, "réglage du poste gardé à l'import");
        on.save(&p, &RenameReplacer).unwrap();
        assert_eq!(Settings::load(&p).0, on);
        let blank = Settings { windows_account_blank: Some(true), ..on };
        assert!(!blank.password_first(), "compte sans mot de passe : [Déverrouiller]");
    }

    /// 7.1.5 : `ctrl_by_layout` : seul `false` le coupe ; réglage de ce poste.
    #[test]
    fn v715_ctrl_by_layout_lenient_and_never_imported() {
        for (value, want) in
            [("true", true), ("false", false), ("0", true), ("null", true), ("[false]", true)]
        {
            let s: Settings = serde_json::from_str(&format!("{{\"ctrl_by_layout\": {value}}}")).unwrap();
            assert_eq!(s.ctrl_by_layout, want, "{value}");
        }
        assert!(LOCAL_SECURITY_KEYS.contains(&"ctrl_by_layout"));
        let mut imported = Settings { ctrl_by_layout: false, ..Settings::default() };
        imported.keep_local_security_of(&Settings::default());
        assert!(imported.ctrl_by_layout);
    }

    /// 7.1.5 : `select_command_first` : seul `false` le coupe ; réglage de ce poste.
    #[test]
    fn v715_select_command_first_lenient_and_never_imported() {
        assert!(Settings::default().select_command_first);
        for (value, want) in
            [("true", true), ("false", false), ("0", true), ("null", true), ("{\"a\": false}", true)]
        {
            let s: Settings =
                serde_json::from_str(&format!("{{\"select_command_first\": {value}}}")).unwrap();
            assert_eq!(s.select_command_first, want, "{value}");
        }
        assert!(LOCAL_SECURITY_KEYS.contains(&"select_command_first"));
        let mut imported = Settings { select_command_first: false, ..Settings::default() };
        imported.keep_local_security_of(&Settings::default());
        assert!(imported.select_command_first);
    }
}
