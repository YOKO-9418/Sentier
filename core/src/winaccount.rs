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

/// (nom, domaine) à vérifier ; domaine `None` = nom UPN (`nom@domaine`). Résultat
/// `None` : ce nom ne peut pas être le compte courant, rien n'est essayé (Windows
/// répondrait « mot de passe incorrect », compté à tort, ici et sur l'autre compte).
/// Ne décide jamais de l'accès : l'appelant compare ensuite le SID obtenu.
#[must_use]
pub fn logon_name<'a>(typed: &'a str, cur: &Current<'a>) -> Option<(&'a str, Option<&'a str>)> {
    let (domain, user) = match typed.trim().split_once('\\') {
        Some((d, u)) => (d.trim(), u.trim()),
        None => ("", typed.trim()),
    };
    // Domaine absent, ou celui du compte courant (adresse tapée après le préfixe
    // prérempli comprise).
    let own = domain.is_empty() || same_name(domain, cur.domain) || (cur.local && domain == ".");
    if user.contains('@') {
        return Some(match (own, cur.local) {
            (false, _) => (user, Some(domain)),
            (true, true) => (user, Some(MICROSOFT_ACCOUNT)),
            (true, false) if same_name(cur.domain, ENTRA_ID) => (user, Some(ENTRA_ID)),
            (true, false) => (user, None),
        });
    }
    if !user.is_empty() && !same_name(user, cur.user) {
        return None;
    }
    if own {
        Some((cur.user, Some(cur.domain)))
    } else if cur.local || domain == "." {
        None
    } else {
        // Autre écriture du domaine (nom DNS) : Windows tranche.
        Some((cur.user, Some(domain)))
    }
}

/// Égalité sans casse, SANS copie : le texte saisi peut être un mot de passe tapé
/// dans le mauvais champ.
fn same_name(a: &str, b: &str) -> bool {
    a.chars().flat_map(char::to_lowercase).eq(b.chars().flat_map(char::to_lowercase))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCAL: Current = Current { user: "Élodie", domain: "POSTE", local: true };
    const CORP: Current = Current { user: "user", domain: "CORP", local: false };
    const ENTRA: Current = Current { user: "User", domain: "AzureAD", local: false };
    const MAIL: &str = "user@example.com";

    #[test]
    fn v715_logon_name_by_account_kind() {
        // Nom prérempli laissé tel quel, effacé, ou sans son domaine.
        for (typed, cur) in [
            ("POSTE\\Élodie", &LOCAL),
            (".\\élodie", &LOCAL),
            (" éLODIE ", &LOCAL),
            ("", &LOCAL),
            ("   ", &LOCAL),
            ("\\", &LOCAL),
            ("POSTE\\", &LOCAL),
            ("corp\\USER", &CORP),
            ("USER", &CORP),
            ("AzureAD\\User", &ENTRA),
        ] {
            assert_eq!(logon_name(typed, cur), Some((cur.user, Some(cur.domain))), "{typed:?}");
        }
        assert_eq!(logon_name("corp.example.com\\user", &CORP), Some(("user", Some("corp.example.com"))));
        // Adresse e-mail : compte Microsoft, Entra ID ou UPN d'un domaine, y compris
        // tapée après le préfixe prérempli.
        for (prefix, cur, domain) in [
            ("", &LOCAL, Some("MicrosoftAccount")),
            ("POSTE\\", &LOCAL, Some("MicrosoftAccount")),
            (".\\", &LOCAL, Some("MicrosoftAccount")),
            ("MicrosoftAccount\\", &LOCAL, Some("MicrosoftAccount")),
            ("", &ENTRA, Some("AzureAD")),
            ("AzureAD\\", &ENTRA, Some("AzureAD")),
            ("", &CORP, None),
            ("CORP\\", &CORP, None),
        ] {
            assert_eq!(logon_name(&format!("{prefix}{MAIL}"), cur), Some((MAIL, domain)), "{prefix}");
        }
    }

    /// Relecture 7.1.5 (D-2) : un autre compte n'est jamais essayé (échec compté à tort).
    #[test]
    fn v715_other_account_is_never_tried() {
        for typed in ["Prénom Nom", "autre", "POSTE\\autre", "CORP\\autre", "a\\b\\c", "AUTRE\\Élodie"] {
            assert_eq!(logon_name(typed, &LOCAL), None, "{typed:?}");
        }
        for typed in ["autre", "CORP\\autre", ".\\user", "corp.example.com\\autre"] {
            assert_eq!(logon_name(typed, &CORP), None, "{typed:?}");
        }
    }
}
