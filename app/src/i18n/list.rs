//! Textes de la zone « list » (V5.2 D : une fonction par texte, français et anglais).
//! Liste des sessions : sections, statut, favoris, export.

#[allow(unused_imports)]
use super::{fr, lang, t, Lang};
use sshclient_core::display::plural;

pub fn favorites() -> &'static str {
    t("Favoris", "Favorites")
}
pub fn no_group() -> &'static str {
    t("Sans groupe", "No group")
}
/// Infobulle de la pastille de statut (`label` : texte du cœur, déjà traduit).
pub fn reach_label(label: &str) -> String {
    match lang() {
        Lang::Fr => format!("Statut : {label}"),
        Lang::EnUs => format!("Status: {label}"),
    }
}
/// Échec d'enregistrement de `meta.json` (nom de fichier inchangé).
pub fn meta_not_saved(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("meta.json non enregistré : {e}"),
        Lang::EnUs => format!("meta.json not saved: {e}"),
    }
}
pub fn favorite_added(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("« {alias} » ajoutée aux favoris."),
        Lang::EnUs => format!("“{alias}” added to favorites."),
    }
}
pub fn favorite_removed(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("« {alias} » retirée des favoris."),
        Lang::EnUs => format!("“{alias}” removed from favorites."),
    }
}
pub fn export_title() -> &'static str {
    t("Exporter la liste", "Export the list")
}
pub fn replace_file_title() -> &'static str {
    t("Remplacer le fichier ?", "Replace the file?")
}
pub fn replace_file_text(path: &str) -> String {
    match lang() {
        Lang::Fr => format!("« {path} » existe déjà. Le remplacer ?"),
        Lang::EnUs => format!("“{path}” already exists. Replace it?"),
    }
}
pub fn exported(n: usize, path: &str) -> String {
    match lang() {
        Lang::Fr => format!(
            "{n} {} vers « {path} ».",
            fr(u64::try_from(n).unwrap_or(u64::MAX), "session exportée", "sessions exportées")
        ),
        Lang::EnUs => format!(
            "{n} {} exported to “{path}”.",
            plural(Lang::EnUs, u64::try_from(n).unwrap_or(u64::MAX), "session", "sessions")
        ),
    }
}
pub fn export_failed() -> &'static str {
    t("Export impossible", "Export failed")
}
