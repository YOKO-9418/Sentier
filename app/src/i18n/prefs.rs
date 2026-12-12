//! Textes de la zone « prefs » (V5.2 D : une fonction par texte, français et anglais).

#[allow(unused_imports)]
use super::{lang, t, Lang};

pub fn applied() -> &'static str {
    t("Réglages appliqués aux vues ouvertes et enregistrés.", "Settings applied to open views and saved.")
}
/// Titre de la boîte native d'échec d'enregistrement des réglages.
pub fn save_error_title() -> &'static str {
    t("Sentier — réglages", "Sentier — settings")
}
/// `e` : message du système, gardé tel quel.
pub fn save_error_text(e: &str) -> String {
    match lang() {
        Lang::Fr => format!(
            "Enregistrement des réglages impossible ({e}).\nLes changements risquent d'être perdus. \
             Ce message ne sera plus affiché pendant cette session."
        ),
        Lang::EnUs => format!(
            "Could not save settings ({e}).\nChanges may be lost. \
             This message will not be shown again during this session."
        ),
    }
}
/// V6 : nom affiché du jeu de couleurs par défaut.
pub fn scheme_default_name() -> &'static str {
    t("Sentier (par défaut)", "Sentier (default)")
}
/// V6 : Windows a refusé la transparence (fond opaque gardé).
pub fn transparency_refused() -> &'static str {
    t(
        "Transparence du terminal refusée par Windows : fond opaque conservé.",
        "Windows refused terminal transparency: background kept opaque.",
    )
}
/// V6 : Windows a refusé le matériau acrylique.
pub fn acrylic_refused() -> &'static str {
    t("Matériau acrylique (flou) refusé par Windows.", "Windows refused the acrylic material (blur).")
}
/// V6 : police réglée introuvable, refusée ou non fixe : police intégrée.
pub fn font_fallback() -> &'static str {
    t(
        "Police du terminal indisponible (introuvable, refusée ou à chasse variable) : police intégrée utilisée.",
        "Terminal font unavailable (not found, refused or not monospaced): built-in font used.",
    )
}
/// V6 : première entrée de la liste des polices.
pub fn font_builtin() -> &'static str {
    t("Police intégrée (Cascadia Mono ou Consolas)", "Built-in font (Cascadia Mono or Consolas)")
}
/// V6 : balayage des polices en cours.
pub fn font_scanning() -> &'static str {
    t("Recherche des polices à chasse fixe installées…", "Searching installed monospaced fonts…")
}
/// V6 : résultat du balayage (`found` polices proposées, `excluded` écartées).
pub fn font_scan_result(found: usize, excluded: usize) -> String {
    let (f, e) = (u64::try_from(found).unwrap_or(u64::MAX), u64::try_from(excluded).unwrap_or(u64::MAX));
    let l = lang();
    match l {
        Lang::Fr => format!(
            "{found} {} ; {excluded} {} (chasse variable, fichier refusé ou illisible).",
            sshclient_core::display::plural(
                l,
                f,
                "police à chasse fixe proposée",
                "polices à chasse fixe proposées"
            ),
            sshclient_core::display::plural(l, e, "écartée", "écartées"),
        ),
        Lang::EnUs => format!(
            "{found} monospaced {} offered; {excluded} excluded (proportional, refused or unreadable file).",
            sshclient_core::display::plural(l, f, "font", "fonts"),
        ),
    }
}
/// 7.1.1 : noms des 6 couleurs clés d'un thème (ordre de `uitheme::Keys`).
pub fn theme_color_labels() -> [&'static str; 6] {
    [
        t("Fond", "Background"),
        t("Surfaces (listes, champs)", "Surfaces (lists, fields)"),
        t("Bordures", "Borders"),
        t("Texte", "Text"),
        t("Accent", "Accent color"),
        t("Sélection", "Selection"),
    ]
}
/// 7.1.1 : saisie de couleur mal formée.
pub fn theme_color_invalid() -> &'static str {
    t("Couleur non appliquée : format attendu #RRGGBB.", "Color not applied: expected format #RRGGBB.")
}
/// 7.1.1 : couleur refusée (texte trop peu lisible).
pub fn theme_color_unreadable() -> &'static str {
    t(
        "Couleur non appliquée : le texte serait trop peu lisible sur le fond ou les surfaces (contraste \
         minimal 4,5:1).",
        "Color not applied: text would be too hard to read on the background or surfaces (minimum \
         contrast 4.5:1).",
    )
}
/// 7.1.1 : version en bas de la navigation des Réglages (nom de produit non traduit).
pub fn version_label(version: &str) -> String {
    match lang() {
        Lang::Fr => format!("Sentier, version {version}"),
        Lang::EnUs => format!("Sentier version {version}"),
    }
}
