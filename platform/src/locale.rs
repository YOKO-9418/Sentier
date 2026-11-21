//! V5.2 : langue d'interface de Windows (pour le réglage « Automatique »).
//!
//! Lue une fois au démarrage et à chaque changement du réglage de langue :
//! aucun minuteur, aucune interrogation périodique.

/// LANGID de la langue d'interface de l'utilisateur (`GetUserDefaultUILanguage`) ;
/// `0` hors Windows (l'appelant retombe alors sur l'anglais des États-Unis).
pub fn ui_language() -> u16 {
    #[cfg(windows)]
    {
        // SAFETY : fonction sans argument ni pointeur, sans effet de bord ; elle
        // renvoie un LANGID par valeur et ne peut pas échouer (MSDN).
        unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() }
    }
    #[cfg(not(windows))]
    {
        0
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn v52_ui_language_never_panics() {
        let id = super::ui_language();
        // Identifiant principal sur 10 bits : valeur plausible ou 0.
        assert!(id == 0 || id & 0x3FF != 0, "{id:#x}");
    }
}
