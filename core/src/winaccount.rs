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

impl Current<'_> {
    /// Compte qui peut aussi s'ouvrir par son adresse e-mail (Microsoft, Entra ID). Un
    /// compte de domaine : non, son adresse peut différer de son nom UPN.
    #[must_use]
    pub fn may_use_email(&self) -> bool {
        self.local || same_name(self.domain, ENTRA_ID)
    }
}

/// Autorité des comptes Microsoft dont le nom est une adresse e-mail.
const MICROSOFT_ACCOUNT: &str = "MicrosoftAccount";
/// Autorité des comptes Entra ID (professionnels ou scolaires).
const ENTRA_ID: &str = "AzureAD";

/// (nom, domaine) à vérifier ; domaine `None` = nom UPN (`nom@domaine`). Résultat
/// `None` : ce nom ne peut pas être le compte courant, rien n'est essayé (Windows
/// répondrait « mot de passe incorrect », compté à tort, ici et sur l'autre compte).
/// Une adresse e-mail, ou une autre écriture du domaine, est essayée : rien ici ne dit
/// si elle désigne le compte courant. Ne décide jamais de l'accès : l'appelant compare
/// ensuite le SID obtenu.
#[must_use]
pub fn logon_name<'a>(typed: &'a str, cur: &Current<'a>) -> Option<(&'a str, Option<&'a str>)> {
    let (domain, user) = match typed.trim().split_once('\\') {
        Some((d, u)) => (d.trim(), u.trim()),
        None => ("", typed.trim()),
    };
    // Domaine absent, ou celui du compte courant (adresse tapée après le préfixe
    // prérempli comprise).
    let own = domain.is_empty() || same_name(domain, cur.domain) || (cur.local && domain == ".");
    let is_current = user.is_empty() || same_name(user, cur.user);
    if own && is_current {
        // En premier : un nom de compte peut contenir « @ ».
        return Some((cur.user, Some(cur.domain)));
    }
    if own && user.contains('@') {
        return Some(if cur.local {
            (user, Some(MICROSOFT_ACCOUNT))
        } else if same_name(cur.domain, ENTRA_ID) {
            (user, Some(ENTRA_ID))
        } else {
            (user, None)
        });
    }
    // Domaine étranger : compte Microsoft d'un compte local, ou autre écriture (nom DNS)
    // du domaine du compte ; « . » n'est jamais un compte de domaine.
    let foreign = if cur.local {
        user.contains('@') && same_name(domain, MICROSOFT_ACCOUNT)
    } else {
        domain != "." && (is_current || user.contains('@'))
    };
    (!own && foreign).then_some((if is_current { cur.user } else { user }, Some(domain)))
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

    /// Relecture 7.1.5 (E-10) : un compte dont le NOM contient « @ » reste lui-même
    /// (avant : pris pour une adresse e-mail, bon mot de passe refusé et compté).
    #[test]
    fn v715_account_name_with_at_sign() {
        for (domain, local) in [("POSTE", true), ("CORP", false), ("AzureAD", false)] {
            let cur = Current { user: "a@b", domain, local };
            for typed in ["a@b", "A@B", "", &format!("{domain}\\a@b")] {
                assert_eq!(logon_name(typed, &cur), Some(("a@b", Some(domain))), "{domain} {typed:?}");
            }
        }
    }

    #[test]
    fn v715_email_advice_only_where_it_works() {
        assert!(LOCAL.may_use_email() && ENTRA.may_use_email());
        assert!(!CORP.may_use_email(), "adresse et UPN peuvent différer (E-11)");
    }

    /// Relecture 7.1.5 (D-2) : un autre compte n'est jamais essayé (échec compté à tort).
    #[test]
    fn v715_other_account_is_never_tried() {
        for typed in [
            "Prénom Nom",
            "autre",
            "POSTE\\autre",
            "CORP\\autre",
            "a\\b\\c",
            "AUTRE\\Élodie",
            "AUTRE\\user@example.com",
        ] {
            assert_eq!(logon_name(typed, &LOCAL), None, "{typed:?}");
        }
        for typed in ["autre", "CORP\\autre", ".\\user", ".\\user@example.com", "corp.example.com\\autre"] {
            assert_eq!(logon_name(typed, &CORP), None, "{typed:?}");
        }
    }
}
