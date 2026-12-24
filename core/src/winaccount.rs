//! Nom saisi dans la boîte « Mot de passe Windows » → nom et domaine pour
//! `LogonUserW` (fonction pure : l'appel Windows est dans `platform::auth`).

/// Compte du processus courant (nom et domaine lus dans son jeton).
#[derive(Debug, Clone, Copy)]
pub struct Current<'a> {
    pub user: &'a str,
    pub domain: &'a str,
    /// Le domaine est CE poste (compte local, compte Microsoft compris).
    pub local: bool,
}

/// Autorité des comptes Microsoft dont le nom est une adresse e-mail.
const MICROSOFT_ACCOUNT: &str = "MicrosoftAccount";
/// Autorité des comptes Entra ID (professionnels ou scolaires).
const ENTRA_ID: &str = "AzureAD";

/// (nom, domaine) à vérifier ; domaine `None` = nom UPN (`nom@domaine`). Ne décide
/// jamais de l'accès : l'appelant compare ensuite le SID obtenu au compte courant.
#[must_use]
pub fn logon_name<'a>(typed: &'a str, cur: &Current<'a>) -> (&'a str, Option<&'a str>) {
    let (domain, user) = match typed.trim().split_once('\\') {
        Some((d, u)) => (d.trim(), u.trim()),
        None => ("", typed.trim()),
    };
    if !domain.is_empty() {
        return (user, Some(domain));
    }
    // Nom effacé, ou nom du compte courant sans son domaine.
    if user.is_empty() || user.to_lowercase() == cur.user.to_lowercase() {
        return (cur.user, Some(cur.domain));
    }
    if !user.contains('@') {
        return (user, Some("."));
    }
    if cur.local {
        (user, Some(MICROSOFT_ACCOUNT))
    } else if cur.domain.eq_ignore_ascii_case(ENTRA_ID) {
        (user, Some(ENTRA_ID))
    } else {
        (user, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCAL: Current = Current { user: "Élodie", domain: "POSTE", local: true };
    const CORP: Current = Current { user: "user", domain: "CORP", local: false };
    const ENTRA: Current = Current { user: "User", domain: "AzureAD", local: false };

    #[test]
    fn v715_logon_name_by_account_kind() {
        // Nom prérempli laissé tel quel.
        assert_eq!(logon_name("POSTE\\Élodie", &LOCAL), ("Élodie", Some("POSTE")));
        assert_eq!(logon_name("CORP\\user", &CORP), ("user", Some("CORP")));
        assert_eq!(logon_name(".\\user", &CORP), ("user", Some(".")));
        // Nom seul : compte courant (jamais « . » pour un compte de domaine).
        assert_eq!(logon_name("USER", &CORP), ("user", Some("CORP")));
        assert_eq!(logon_name(" éLODIE ", &LOCAL), ("Élodie", Some("POSTE")));
        assert_eq!(logon_name("autre", &CORP), ("autre", Some(".")));
        // Adresse e-mail : compte Microsoft, Entra ID ou UPN d'un domaine.
        let mail = "user@example.com";
        assert_eq!(logon_name(mail, &LOCAL), (mail, Some("MicrosoftAccount")));
        assert_eq!(logon_name(mail, &ENTRA), (mail, Some("AzureAD")));
        assert_eq!(logon_name(mail, &CORP), (mail, None));
        assert_eq!(
            logon_name("MicrosoftAccount\\user@example.com", &LOCAL),
            (mail, Some("MicrosoftAccount"))
        );
    }

    #[test]
    fn v715_logon_name_degenerate_input() {
        for t in ["", "   ", "\\", " \\ "] {
            assert_eq!(logon_name(t, &LOCAL), ("Élodie", Some("POSTE")), "{t:?}");
        }
        assert_eq!(logon_name("a\\b\\c", &CORP), ("b\\c", Some("a")));
        assert_eq!(logon_name("CORP\\", &CORP), ("", Some("CORP")), "refusé par Windows");
        assert_eq!(logon_name("\\user@example.com", &CORP), ("user@example.com", None));
    }
}
