//! Textes communs à plusieurs modules (boutons, mots courants).

use super::t;

pub fn cancel() -> &'static str {
    t("Annuler", "Cancel")
}
pub fn close() -> &'static str {
    t("Fermer", "Close")
}
pub fn ok() -> &'static str {
    t("OK", "OK")
}
pub fn yes() -> &'static str {
    t("Oui", "Yes")
}
pub fn no() -> &'static str {
    t("Non", "No")
}
pub fn delete() -> &'static str {
    t("Supprimer", "Delete")
}
pub fn replace() -> &'static str {
    t("Remplacer", "Replace")
}
pub fn save() -> &'static str {
    t("Enregistrer", "Save")
}
pub fn retry() -> &'static str {
    t("Réessayer", "Retry")
}
pub fn continue_() -> &'static str {
    t("Continuer", "Continue")
}
pub fn windows_password() -> &'static str {
    t("Mot de passe Windows", "Windows password")
}
/// 7.1.5 : à côté de [Windows Hello] : libellé court, quatre boutons tiennent.
pub fn password() -> &'static str {
    t("Mot de passe", "Password")
}
/// 7.1.5 : secours quand le mot de passe Windows est demandé d'abord.
pub fn windows_hello() -> &'static str {
    "Windows Hello"
}
/// 7.1.2 : compte Windows sans mot de passe (aucune saisie).
pub fn unlock() -> &'static str {
    t("Déverrouiller", "Unlock")
}
