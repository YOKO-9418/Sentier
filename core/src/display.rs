//! V5.2 : langue effective et formats d'AFFICHAGE (pur, sans `unsafe`).
//!
//! - Réglages (`Prefs`) : 5 valeurs bornées, chacune avec « Automatique » ;
//!   toute valeur inconnue, trop longue ou mal formée → `Auto`, sans erreur.
//! - `Resolved` : formats effectifs (jamais `Auto`) déduits des réglages et de
//!   la langue effective ; « Automatique » suit la LANGUE (pas les réglages
//!   régionaux de Windows).
//! - Formats effectifs courants : une valeur atomique du processus
//!   (`set_current`/`current`), lue par les textes de `core` (paires FR/EN à la
//!   source, `tr`/`tr_fmt!`) et par l'application. Un changement = un seul
//!   enregistrement, sur évènement.
//! - Fonctions d'affichage pures (`size`, `rate`, `date_time`, `decimal`,
//!   `plural`) : jamais de panique, arithmétique vérifiée.
//!
//! Les formats STOCKÉS ou ÉCHANGÉS (fichiers de données, journal, exports,
//! sauvegarde) ne passent JAMAIS par ce module.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::limits::MAX_DISPLAY_PREF_BYTES;

/// Énumération de réglage : identifiant stable (`as_str`) et analyse tolérante.
macro_rules! pref_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident => $id:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub enum $name {
            #[default]
            Auto,
            $($variant),+
        }

        impl $name {
            /// Toutes les valeurs, `Auto` en tête (ordre des listes de l'interface).
            pub const ALL: &'static [$name] = &[$name::Auto, $($name::$variant),+];

            /// Identifiant stable (fichier de réglages) : jamais traduit.
            pub fn as_str(self) -> &'static str {
                match self {
                    $name::Auto => "auto",
                    $($name::$variant => $id),+
                }
            }

            /// Analyse tolérante : vide, inconnu, trop long ou mal formé → `Auto`.
            pub fn parse(s: &str) -> Self {
                if s.len() > MAX_DISPLAY_PREF_BYTES {
                    return $name::Auto;
                }
                $(if s == $id { return $name::$variant; })+
                $name::Auto
            }

            /// Position dans `ALL` (liste déroulante de l'interface).
            pub fn index(self) -> i32 {
                let i = Self::ALL.iter().position(|v| *v == self).unwrap_or(0);
                i32::try_from(i).unwrap_or(0)
            }

            /// Inverse de `index` ; hors bornes → `Auto`.
            pub fn from_index(i: i32) -> Self {
                usize::try_from(i).ok().and_then(|i| Self::ALL.get(i).copied()).unwrap_or($name::Auto)
            }
        }

        impl PrefValue for $name {
            fn id(self) -> &'static str {
                self.as_str()
            }
            fn from_id(s: &str) -> Self {
                Self::parse(s)
            }
        }
    };
}

/// Valeur de réglage d'affichage (lecture/écriture génériques des réglages).
pub trait PrefValue: Copy {
    fn id(self) -> &'static str;
    fn from_id(s: &str) -> Self;
}

pref_enum!(
    /// Langue choisie.
    LangPref { Fr => "fr", EnUs => "en-US" }
);
pref_enum!(
    /// Ordre de la date.
    DateFmt { Dmy => "dd/mm/yyyy", Mdy => "mm/dd/yyyy", Iso => "yyyy-mm-dd" }
);
pref_enum!(
    /// Horloge.
    TimeFmt { H24 => "24h", H12 => "12h" }
);
pref_enum!(
    /// Unités de taille.
    SizeUnits { Binary => "binary", Decimal => "decimal" }
);
pref_enum!(
    /// Séparateur décimal.
    DecimalSep { Comma => "comma", Point => "point" }
);

/// Langue effective.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    Fr,
    EnUs,
}

/// Langue d'interface de Windows (LANGID) → langue effective : identifiant
/// principal `0x0C` (français, toutes variantes) = français, tout le reste =
/// anglais (États-Unis).
pub fn lang_from_ui_langid(langid: u16) -> Lang {
    if langid & 0x3FF == 0x0C {
        Lang::Fr
    } else {
        Lang::EnUs
    }
}

/// Les 5 réglages d'affichage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Prefs {
    pub lang: LangPref,
    pub date: DateFmt,
    pub time: TimeFmt,
    pub units: SizeUnits,
    pub sep: DecimalSep,
}

/// Formats effectifs (aucun `Auto`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolved {
    pub lang: Lang,
    pub date: DateFmt,
    pub time: TimeFmt,
    pub units: SizeUnits,
    pub sep: DecimalSep,
}

impl Default for Resolved {
    fn default() -> Self {
        Prefs::default().resolve(Lang::Fr)
    }
}

impl Prefs {
    /// Langue effective : réglage explicite, sinon celle de Windows (`ui`).
    pub fn effective_lang(&self, ui: Lang) -> Lang {
        match self.lang {
            LangPref::Auto => ui,
            LangPref::Fr => Lang::Fr,
            LangPref::EnUs => Lang::EnUs,
        }
    }

    /// Formats effectifs. « Automatique » suit la langue effective :
    /// français → JJ/MM/AAAA, 24 h, binaire (Kio), virgule ;
    /// anglais (États-Unis) → MM/DD/YYYY, 12 h, décimal (KB), point.
    pub fn resolve(&self, ui: Lang) -> Resolved {
        let lang = self.effective_lang(ui);
        let fr = lang == Lang::Fr;
        Resolved {
            lang,
            date: match self.date {
                DateFmt::Auto if fr => DateFmt::Dmy,
                DateFmt::Auto => DateFmt::Mdy,
                d => d,
            },
            time: match self.time {
                TimeFmt::Auto if fr => TimeFmt::H24,
                TimeFmt::Auto => TimeFmt::H12,
                t => t,
            },
            units: match self.units {
                SizeUnits::Auto if fr => SizeUnits::Binary,
                SizeUnits::Auto => SizeUnits::Decimal,
                u => u,
            },
            sep: match self.sep {
                DecimalSep::Auto if fr => DecimalSep::Comma,
                DecimalSep::Auto => DecimalSep::Point,
                s => s,
            },
        }
    }
}

// --- Formats effectifs courants (processus) ---

static CURRENT: AtomicU8 = AtomicU8::new(0);

fn pack(r: Resolved) -> u8 {
    let lang = u8::from(r.lang == Lang::EnUs);
    let date = match r.date {
        DateFmt::Mdy => 1u8,
        DateFmt::Iso => 2,
        DateFmt::Dmy | DateFmt::Auto => 0,
    };
    let time = u8::from(r.time == TimeFmt::H12);
    let units = u8::from(r.units == SizeUnits::Decimal);
    let sep = u8::from(r.sep == DecimalSep::Point);
    lang | date << 1 | time << 3 | units << 4 | sep << 5
}

fn unpack(v: u8) -> Resolved {
    Resolved {
        lang: if v & 1 != 0 { Lang::EnUs } else { Lang::Fr },
        date: match (v >> 1) & 3 {
            1 => DateFmt::Mdy,
            2 => DateFmt::Iso,
            _ => DateFmt::Dmy,
        },
        time: if v & 8 != 0 { TimeFmt::H12 } else { TimeFmt::H24 },
        units: if v & 16 != 0 { SizeUnits::Decimal } else { SizeUnits::Binary },
        sep: if v & 32 != 0 { DecimalSep::Point } else { DecimalSep::Comma },
    }
}

/// Enregistre les formats effectifs du processus (un changement de réglage,
/// au démarrage). Défaut avant tout appel : français.
pub fn set_current(r: Resolved) {
    CURRENT.store(pack(r), Ordering::Relaxed);
}

#[cfg(any(test, feature = "testutil"))]
thread_local! {
    static OVERRIDE: std::cell::Cell<Option<Resolved>> = const { std::cell::Cell::new(None) };
}

/// Tests seulement : formats propres au fil courant (n'affecte pas les
/// autres tests qui tournent en parallèle). `None` : retour au global.
#[cfg(any(test, feature = "testutil"))]
pub fn set_thread_override(r: Option<Resolved>) {
    OVERRIDE.with(|c| c.set(r));
}

/// Formats effectifs courants.
pub fn current() -> Resolved {
    #[cfg(any(test, feature = "testutil"))]
    if let Some(r) = OVERRIDE.with(std::cell::Cell::get) {
        return r;
    }
    unpack(CURRENT.load(Ordering::Relaxed))
}

/// Langue effective courante.
pub fn lang() -> Lang {
    current().lang
}

/// Texte fixe en paire FR/EN (les deux sont obligatoires : aucune traduction
/// manquante possible).
pub fn tr(fr: &'static str, en: &'static str) -> &'static str {
    match lang() {
        Lang::Fr => fr,
        Lang::EnUs => en,
    }
}

/// Texte paramétré en paire FR/EN : `tr_fmt!("fr {x}", "en {x}", ...)`. Chaque
/// chaîne est vérifiée par `format!` à la compilation (aucun désaccord de
/// marqueurs possible à l'exécution).
#[macro_export]
macro_rules! tr_fmt {
    ($fr:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        match $crate::display::lang() {
            $crate::display::Lang::Fr => format!($fr $(, $arg)*),
            $crate::display::Lang::EnUs => format!($en $(, $arg)*),
        }
    };
}

// --- Fonctions d'affichage (pures) ---

/// Singulier ou pluriel selon la langue : français 0 et 1 au singulier,
/// anglais 1 seulement.
pub fn plural<'a>(lang: Lang, n: u64, one: &'a str, many: &'a str) -> &'a str {
    let single = match lang {
        Lang::Fr => n <= 1,
        Lang::EnUs => n == 1,
    };
    if single {
        one
    } else {
        many
    }
}

/// 7.1.4 : forme française accordée (0 et 1 au singulier) d'un nombre :
/// « 1 tunnel ignoré », « 3 tunnels ignorés » (avant : « tunnel(s) ignoré(s) »).
pub fn fr_n<'a>(n: impl TryInto<u64>, one: &'a str, many: &'a str) -> &'a str {
    plural(Lang::Fr, n.try_into().unwrap_or(u64::MAX), one, many)
}

/// 7.1.4 : forme anglaise accordée (1 seulement au singulier).
pub fn en_n<'a>(n: impl TryInto<u64>, one: &'a str, many: &'a str) -> &'a str {
    plural(Lang::EnUs, n.try_into().unwrap_or(u64::MAX), one, many)
}

fn sep_char(r: &Resolved) -> char {
    match r.sep {
        DecimalSep::Point => '.',
        DecimalSep::Comma | DecimalSep::Auto => ',',
    }
}

/// Nombre décimal non négatif et fini, `digits` décimales (≤ 6) ;
/// négatif, NaN ou infini → `None`.
pub fn decimal(v: f64, digits: u8, r: &Resolved) -> Option<String> {
    if !v.is_finite() || v < 0.0 {
        return None;
    }
    let d = usize::from(digits.min(6));
    Some(format!("{v:.d$}").replace('.', &sep_char(r).to_string()))
}

const BIN_FR: [&str; 4] = ["Kio", "Mio", "Gio", "Tio"];
const BIN_EN: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
const DEC_FR: [&str; 4] = ["Ko", "Mo", "Go", "To"];
const DEC_EN: [&str; 4] = ["KB", "MB", "GB", "TB"];

fn unit_table(r: &Resolved) -> (f64, u64, &'static [&'static str; 4], &'static str) {
    match (r.units, r.lang) {
        (SizeUnits::Decimal, Lang::Fr) => (1000.0, 1000, &DEC_FR, "o"),
        (SizeUnits::Decimal, Lang::EnUs) => (1000.0, 1000, &DEC_EN, "B"),
        (_, Lang::Fr) => (1024.0, 1024, &BIN_FR, "o"),
        (_, Lang::EnUs) => (1024.0, 1024, &BIN_EN, "B"),
    }
}

/// Taille : « 512 o » / « 512 B », puis 1 décimale avec l'unité (jusqu'au
/// téra ; au-delà la valeur grandit). Français binaire = affichage historique
/// (« 1,5 Kio »).
pub fn size(bytes: u64, r: &Resolved) -> String {
    let (base, ibase, units, byte) = unit_table(r);
    if bytes < ibase {
        return format!("{bytes} {byte}");
    }
    #[allow(clippy::cast_precision_loss)]
    let mut v = bytes as f64 / base;
    let mut u = 0usize;
    while v >= base && u + 1 < units.len() {
        v /= base;
        u += 1;
    }
    let n = decimal(v, 1, r).unwrap_or_default();
    format!("{n} {}", units.get(u).copied().unwrap_or_default())
}

/// Débit (octets/s) : vide à 0 ; sous 1 Mio/s (1 MB/s) un entier de Kio/s
/// (KB/s), au-delà 1 décimale. Français binaire = affichage historique.
pub fn rate(bps: u64, r: &Resolved) -> String {
    if bps == 0 {
        return String::new();
    }
    let (base, ibase, units, _) = unit_table(r);
    let mega = ibase.saturating_mul(ibase);
    if bps >= mega {
        #[allow(clippy::cast_precision_loss)]
        let v = bps as f64 / (base * base);
        let n = decimal(v, 1, r).unwrap_or_default();
        format!("{n} {}/s", units.get(1).copied().unwrap_or_default())
    } else {
        format!("{} {}/s", bps / ibase, units.first().copied().unwrap_or_default())
    }
}

/// Date et heure d'éléments déjà calculés (pur, testable sans fuseau).
/// Valeurs hors bornes (mois 13, heure 24…) → vide.
pub fn date_time_parts(year: i32, month: u32, day: u32, hour: u32, minute: u32, r: &Resolved) -> String {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return String::new();
    }
    let date = match r.date {
        DateFmt::Mdy => format!("{month:02}/{day:02}/{year:04}"),
        DateFmt::Iso => format!("{year:04}-{month:02}-{day:02}"),
        DateFmt::Dmy | DateFmt::Auto => format!("{day:02}/{month:02}/{year:04}"),
    };
    let time = match r.time {
        TimeFmt::H12 => {
            let h = match hour % 12 {
                0 => 12,
                h => h,
            };
            let ampm = if hour < 12 { "AM" } else { "PM" };
            format!("{h}:{minute:02} {ampm}")
        }
        TimeFmt::H24 | TimeFmt::Auto => format!("{hour:02}:{minute:02}"),
    };
    format!("{date} {time}")
}

/// Date et heure LOCALES d'un horodatage Unix (secondes) ; absent ou hors
/// bornes → vide.
pub fn date_time(secs: Option<u64>, r: &Resolved) -> String {
    use chrono::{Datelike, Local, TimeZone, Timelike};
    secs.and_then(|s| i64::try_from(s).ok())
        .and_then(|s| Local.timestamp_opt(s, 0).single())
        .map(|d| date_time_parts(d.year(), d.month(), d.day(), d.hour(), d.minute(), r))
        .unwrap_or_default()
}

/// 7.1.4 : texte d'erreur réseau (minuscule initiale, sans point, fait pour la
/// barre d'état) présenté en phrase dans un dialogue : majuscule au premier mot
/// s'il n'est fait que de lettres (jamais `known_hosts`, un chemin ni un nom
/// d'hôte), point final s'il manque.
pub fn sentence(s: &str) -> String {
    let s = s.trim();
    let first_word = s.split(|c: char| c.is_whitespace() || c == ':').next().unwrap_or("");
    let mut out = String::with_capacity(s.len() + 1);
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_lowercase() && first_word.chars().all(char::is_alphabetic) => {
            out.extend(c.to_uppercase());
            out.push_str(chars.as_str());
        }
        _ => out.push_str(s),
    }
    if out.chars().last().is_some_and(|c| c.is_alphanumeric() || c == ')' || c == '»') {
        out.push('.');
    }
    out
}

#[cfg(test)]
mod tests {

    /// 7.1.4 : dialogue « Connexion impossible » : phrase propre, jamais un nom
    /// technique ou un chemin modifié (retour de test du 2026-12-22).
    #[test]
    fn v714_counted_forms() {
        // Français : 0 et 1 au singulier ; anglais : 1 seulement.
        assert_eq!(fr_n(0u32, "tunnel actif", "tunnels actifs"), "tunnel actif");
        assert_eq!(fr_n(1usize, "tunnel actif", "tunnels actifs"), "tunnel actif");
        assert_eq!(fr_n(2u64, "tunnel actif", "tunnels actifs"), "tunnels actifs");
        assert_eq!(en_n(0u32, "tunnel", "tunnels"), "tunnels");
        assert_eq!(en_n(1usize, "tunnel", "tunnels"), "tunnel");
        assert_eq!(en_n(2u64, "tunnel", "tunnels"), "tunnels");
        // Négatif ou hors bornes : jamais de panique, forme plurielle.
        assert_eq!(fr_n(-1i64, "clé", "clés"), "clés");
        assert_eq!(en_n(i64::MIN, "key", "keys"), "keys");
    }

    #[test]
    fn v714_sentence_for_dialogs() {
        assert_eq!(sentence("connexion annulée"), "Connexion annulée.");
        assert_eq!(sentence("Connexion annulée."), "Connexion annulée.");
        assert_eq!(sentence("délai dépassé : ouverture"), "Délai dépassé : ouverture.");
        assert_eq!(sentence("authentification refusée (clé)"), "Authentification refusée (clé).");
        assert_eq!(sentence("known_hosts : ligne 3"), "known_hosts : ligne 3.");
        assert_eq!(sentence("host.example.com refused"), "host.example.com refused.");
        assert_eq!(sentence("C:/x introuvable"), "C:/x introuvable.");
        assert_eq!(sentence("éclair"), "Éclair.");
        assert_eq!(sentence("  "), "");
        assert_eq!(sentence("fin ?"), "Fin ?");
    }
    use super::*;
    use crate::testutil::Rng;

    fn fr() -> Resolved {
        Prefs::default().resolve(Lang::Fr)
    }
    fn en() -> Resolved {
        Prefs::default().resolve(Lang::EnUs)
    }

    fn all_resolved() -> Vec<Resolved> {
        let mut v = Vec::new();
        for &lang in LangPref::ALL {
            for &date in DateFmt::ALL {
                for &time in TimeFmt::ALL {
                    for &units in SizeUnits::ALL {
                        for &sep in DecimalSep::ALL {
                            for ui in [Lang::Fr, Lang::EnUs] {
                                v.push(Prefs { lang, date, time, units, sep }.resolve(ui));
                            }
                        }
                    }
                }
            }
        }
        v
    }

    #[test]
    fn v52_parse_hostile_and_stable_ids() {
        for &v in LangPref::ALL {
            assert_eq!(LangPref::parse(v.as_str()), v);
            assert_eq!(LangPref::from_index(v.index()), v);
        }
        for &v in DateFmt::ALL {
            assert_eq!(DateFmt::parse(v.as_str()), v);
        }
        for &v in TimeFmt::ALL {
            assert_eq!(TimeFmt::parse(v.as_str()), v);
        }
        for &v in SizeUnits::ALL {
            assert_eq!(SizeUnits::parse(v.as_str()), v);
        }
        for &v in DecimalSep::ALL {
            assert_eq!(DecimalSep::parse(v.as_str()), v);
        }
        for v in DateFmt::ALL.iter().chain(&[DateFmt::Auto]) {
            assert!(v.as_str().len() <= MAX_DISPLAY_PREF_BYTES);
        }
        let huge = "e".repeat(1024 * 1024);
        for bad in [
            "",
            "FR",
            " fr",
            "fr\0",
            "en-us",
            "en_US",
            "\u{202E}fr",
            "fr\u{200B}",
            huge.as_str(),
            "en-US\u{0}xxxxxxxxxxxxxxxxxxxxxx",
        ] {
            assert_eq!(LangPref::parse(bad), LangPref::Auto, "{:?}", bad.get(..20));
            assert_eq!(DateFmt::parse(bad), DateFmt::Auto);
            assert_eq!(TimeFmt::parse(bad), TimeFmt::Auto);
            assert_eq!(SizeUnits::parse(bad), SizeUnits::Auto);
            assert_eq!(DecimalSep::parse(bad), DecimalSep::Auto);
        }
        let mut rng = Rng::new(52);
        for _ in 0..2000 {
            let s = String::from_utf8_lossy(&rng.bytes(24)).into_owned();
            let _ = (LangPref::parse(&s), DateFmt::parse(&s), TimeFmt::parse(&s));
        }
        for i in [-1, i32::MIN, i32::MAX, 3, 99] {
            assert_eq!(LangPref::from_index(i), LangPref::Auto);
        }
    }

    #[test]
    fn v52_auto_follows_language() {
        let f = fr();
        assert_eq!(
            (f.date, f.time, f.units, f.sep),
            (DateFmt::Dmy, TimeFmt::H24, SizeUnits::Binary, DecimalSep::Comma)
        );
        let e = en();
        assert_eq!(
            (e.date, e.time, e.units, e.sep),
            (DateFmt::Mdy, TimeFmt::H12, SizeUnits::Decimal, DecimalSep::Point)
        );
        // Langue explicite : Windows ignoré.
        let p = Prefs { lang: LangPref::Fr, ..Prefs::default() };
        assert_eq!(p.resolve(Lang::EnUs), f);
        let p = Prefs { lang: LangPref::EnUs, ..Prefs::default() };
        assert_eq!(p.resolve(Lang::Fr), e);
        // Réglages manuels conservés.
        let p = Prefs {
            lang: LangPref::Fr,
            date: DateFmt::Iso,
            time: TimeFmt::H12,
            units: SizeUnits::Decimal,
            sep: DecimalSep::Point,
        };
        let r = p.resolve(Lang::EnUs);
        assert_eq!(
            (r.lang, r.date, r.time, r.units, r.sep),
            (Lang::Fr, DateFmt::Iso, TimeFmt::H12, SizeUnits::Decimal, DecimalSep::Point)
        );
        // Aucun format effectif « Auto » ; aller-retour de l'empaquetage.
        for r in all_resolved() {
            assert!(r.date != DateFmt::Auto && r.time != TimeFmt::Auto);
            assert!(r.units != SizeUnits::Auto && r.sep != DecimalSep::Auto);
            assert_eq!(unpack(pack(r)), r);
        }
        assert_eq!(unpack(0), fr());
        for v in 0..=u8::MAX {
            let _ = unpack(v);
        }
    }

    #[test]
    fn v52_windows_ui_language() {
        for id in [0x040C_u16, 0x080C, 0x0C0C, 0x100C, 0x140C, 0x180C, 0x000C] {
            assert_eq!(lang_from_ui_langid(id), Lang::Fr, "{id:#x}");
        }
        for id in [0u16, 0x0409, 0x0809, 0x0407, 0x0410, 0x0C0A, 0x040D, 0x0411, u16::MAX, 0x0C] {
            if id == 0x0C {
                continue;
            }
            assert_eq!(lang_from_ui_langid(id), Lang::EnUs, "{id:#x}");
        }
    }

    #[test]
    fn v52_sizes_and_rates() {
        let f = fr();
        let e = en();
        // Français par défaut = affichage historique.
        assert_eq!(size(0, &f), "0 o");
        assert_eq!(size(1, &f), "1 o");
        assert_eq!(size(512, &f), "512 o");
        assert_eq!(size(1023, &f), "1023 o");
        assert_eq!(size(1024, &f), "1,0 Kio");
        assert_eq!(size(1536, &f), "1,5 Kio");
        assert_eq!(size(1024 * 1024, &f), "1,0 Mio");
        assert_eq!(size(5 * 1024 * 1024 * 1024, &f), "5,0 Gio");
        assert!(size(u64::MAX, &f).ends_with(" Tio"));
        assert_eq!(size(0, &e), "0 B");
        assert_eq!(size(999, &e), "999 B");
        assert_eq!(size(1000, &e), "1.0 KB");
        assert_eq!(size(1023, &e), "1.0 KB");
        assert_eq!(size(1024, &e), "1.0 KB");
        assert_eq!(size(1_500_000, &e), "1.5 MB");
        assert!(size(u64::MAX, &e).ends_with(" TB"));
        let bin_en =
            Prefs { lang: LangPref::EnUs, units: SizeUnits::Binary, ..Prefs::default() }.resolve(Lang::Fr);
        assert_eq!(size(1536, &bin_en), "1.5 KiB");
        let dec_fr = Prefs { units: SizeUnits::Decimal, ..Prefs::default() }.resolve(Lang::Fr);
        assert_eq!(size(1500, &dec_fr), "1,5 Ko");
        let fr_point = Prefs { sep: DecimalSep::Point, ..Prefs::default() }.resolve(Lang::Fr);
        assert_eq!(size(1536, &fr_point), "1.5 Kio");
        // Débits (historique français : « N Kio/s », « 1,5 Mio/s »).
        assert_eq!(rate(0, &f), "");
        assert_eq!(rate(500, &f), "0 Kio/s");
        assert_eq!(rate(10 * 1024, &f), "10 Kio/s");
        assert_eq!(rate(1_572_864, &f), "1,5 Mio/s");
        assert_eq!(rate(1_500_000, &e), "1.5 MB/s");
        assert_eq!(rate(999_999, &e), "999 KB/s");
        for r in all_resolved() {
            for b in [0, 1, 999, 1000, 1023, 1024, 1_048_575, 1_048_576, u64::MAX - 1, u64::MAX] {
                assert!(!size(b, &r).is_empty());
                let _ = rate(b, &r);
            }
        }
    }

    #[test]
    fn v52_dates_times_decimals_plurals() {
        let f = fr();
        let e = en();
        assert_eq!(date_time_parts(2026, 11, 21, 14, 5, &f), "21/11/2026 14:05");
        assert_eq!(date_time_parts(2026, 11, 21, 14, 5, &e), "11/21/2026 2:05 PM");
        assert_eq!(date_time_parts(2026, 1, 2, 0, 7, &e), "01/02/2026 12:07 AM");
        assert_eq!(date_time_parts(2026, 1, 2, 12, 0, &e), "01/02/2026 12:00 PM");
        let iso = Prefs { date: DateFmt::Iso, ..Prefs::default() }.resolve(Lang::Fr);
        assert_eq!(date_time_parts(2026, 11, 21, 9, 5, &iso), "2026-11-21 09:05");
        for bad in [(0, 1, 0, 0), (13, 1, 0, 0), (1, 0, 0, 0), (1, 32, 0, 0), (1, 1, 24, 0), (1, 1, 0, 60)] {
            assert_eq!(date_time_parts(2026, bad.0, bad.1, bad.2, bad.3, &f), "");
        }
        assert!(date_time_parts(i32::MIN, 1, 1, 0, 0, &f).contains("/01/"));
        assert!(date_time_parts(i32::MAX, 12, 31, 23, 59, &e).ends_with("11:59 PM"));
        for r in all_resolved() {
            for s in [
                None,
                Some(0),
                Some(1),
                Some(1_700_000_000),
                Some(253_402_300_799),
                Some(i64::MAX as u64),
                Some(u64::MAX),
            ] {
                let _ = date_time(s, &r);
            }
        }
        assert_eq!(date_time(None, &f), "");
        assert_eq!(date_time(Some(u64::MAX), &f), "");
        assert_eq!(decimal(1.25, 2, &f).as_deref(), Some("1,25"));
        assert_eq!(decimal(1.25, 2, &e).as_deref(), Some("1.25"));
        assert_eq!(decimal(0.0, 0, &e).as_deref(), Some("0"));
        assert_eq!(decimal(2.0, 200, &e).as_deref(), Some("2.000000"));
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, -0.5] {
            assert_eq!(decimal(bad, 1, &f), None);
        }
        assert!(decimal(f64::MAX, 1, &f).is_some());
        assert_eq!(plural(Lang::Fr, 0, "fichier", "fichiers"), "fichier");
        assert_eq!(plural(Lang::Fr, 1, "fichier", "fichiers"), "fichier");
        assert_eq!(plural(Lang::Fr, 2, "fichier", "fichiers"), "fichiers");
        assert_eq!(plural(Lang::EnUs, 0, "file", "files"), "files");
        assert_eq!(plural(Lang::EnUs, 1, "file", "files"), "file");
        assert_eq!(plural(Lang::EnUs, u64::MAX, "file", "files"), "files");
    }

    #[test]
    fn v52_pairs_follow_current_language() {
        set_thread_override(Some(en()));
        assert_eq!(tr("Annuler", "Cancel"), "Cancel");
        let n = 3;
        assert_eq!(tr_fmt!("{n} fichiers", "{n} files"), "3 files");
        set_thread_override(Some(fr()));
        assert_eq!(tr("Annuler", "Cancel"), "Annuler");
        assert_eq!(tr_fmt!("{} fichiers", "{} files", n), "3 fichiers");
        set_thread_override(None);
    }
}
