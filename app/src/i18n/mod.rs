//! V5.2 : langue de l'interface et textes de l'application.
//!
//! - Langue effective = réglage explicite, sinon langue d'interface de Windows
//!   (`platform::locale`) : français si `0x0C`, sinon anglais (États-Unis).
//! - Slint (`@tr`, traductions EMBARQUÉES dans l'exe, aucun fichier lu à
//!   l'exécution) et Rust (tables de ce module, `core::display`) suivent
//!   TOUJOURS la même langue : `apply` les règle ensemble, explicitement (la
//!   détection automatique de Slint n'est pas utilisée).
//! - Textes Rust : une clé = une entrée française + une entrée anglaise
//!   (`match` exhaustif : une traduction manquante ne compile pas) ; textes
//!   paramétrés = fonctions typées (aucune chaîne de format lue dans une table).

pub use sshclient_core::display::{lang, Lang, Resolved};

/// Nom du dossier de traduction anglaise (`app/lang/en_US/LC_MESSAGES/sshclient.po`).
pub const SLINT_EN_US: &str = "en_US";

/// Langue d'interface de Windows → langue effective « Automatique ».
pub fn windows_lang() -> Lang {
    sshclient_core::display::lang_from_ui_langid(sshclient_platform::locale::ui_language())
}

/// Formats effectifs pour des réglages donnés.
pub fn resolve(p: &sshclient_core::display::Prefs) -> Resolved {
    p.resolve(windows_lang())
}

/// Règle la langue et les formats du processus (Rust) ET de Slint. Slint :
/// à appeler après la création de la fenêtre ; échec ignoré sans panique
/// (l'interface Slint reste alors en français, langue source).
pub fn apply(r: Resolved) {
    sshclient_core::display::set_current(r);
    let slint_lang = match r.lang {
        Lang::Fr => "",
        Lang::EnUs => SLINT_EN_US,
    };
    let _ = slint::select_bundled_translation(slint_lang);
}

/// 7.1.1 : accord singulier/pluriel FRANÇAIS (0 et 1 au singulier), quelle que
/// soit la langue courante (à n'appeler que dans une branche `Lang::Fr`) ;
/// remplace les anciennes formes « élément(s) ».
pub(crate) fn fr<'a>(n: impl TryInto<u64>, one: &'a str, many: &'a str) -> &'a str {
    sshclient_core::display::plural(Lang::Fr, n.try_into().unwrap_or(u64::MAX), one, many)
}

/// Texte fixe : entrée française et entrée anglaise (les deux obligatoires).
pub(crate) fn t(fr: &'static str, en: &'static str) -> &'static str {
    sshclient_core::display::tr(fr, en)
}

// Tables de textes, une par zone de l'application (V5.2 D).
pub mod actions;
pub mod app;
pub mod backup;
pub mod common;
pub mod conns;
pub mod files;
pub mod keys;
pub mod list;
pub mod lock;
pub mod menu;
pub mod palette;
pub mod prefs;
pub mod security;
pub mod sessions;
pub mod statusbar;
pub mod tabs;
pub mod tunnels;
