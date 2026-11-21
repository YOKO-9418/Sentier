//! Validation d'une saisie de session avant écriture.
//!
//! Les règles sont volontairement strictes : une valeur écrite dans
//! `~/.ssh/config` est relue par OpenSSH et par d'autres outils ; on refuse
//! tout ce qui pourrait casser le découpage d'une ligne (guillemets,
//! contrôles, fins de ligne), tromper l'affichage (caractères de mise en forme
//! Unicode : inversions bidirectionnelles, chasses nulles) ou être pris pour
//! une option (`-` initial).
//!
//! L'existence du fichier de clé n'est PAS vérifiée ici (rôle de l'appelant).

use super::doc::ConfigFile;
use crate::display::tr;
use crate::tr_fmt;

/// Saisie d'une session depuis l'interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInput {
    pub alias: String,
    pub host_name: String,
    pub port: u16,
    /// Vide ou absent : pas de directive `User`.
    pub user: Option<String>,
    /// Vide ou absent : pas de directive `IdentityFile`.
    pub identity_file: Option<String>,
}

/// Champ de saisie concerné par une erreur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    Alias,
    HostName,
    Port,
    User,
    IdentityFile,
}

/// Erreur de validation d'un champ (message dans la langue courante).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub field: Field,
    pub message: String,
}

/// Longueur maximale d'un alias (octets).
const MAX_ALIAS_BYTES: usize = 255;
/// Longueur maximale d'un nom d'hôte (octets, limite DNS).
const MAX_HOST_NAME_BYTES: usize = 255;
/// Longueur maximale d'un nom d'utilisateur (octets).
const MAX_USER_BYTES: usize = 64;
/// Longueur maximale d'un chemin de clé (octets).
const MAX_IDENTITY_FILE_BYTES: usize = 4096;

/// Caractère interdit dans toute valeur : contrôle, guillemet double,
/// caractère de mise en forme Unicode (bidi, chasse nulle, BOM, séparateurs
/// de ligne/paragraphe).
pub(crate) fn is_forbidden_char(c: char) -> bool {
    c.is_control()
        || c == '"'
        || matches!(
            c,
            '\u{061C}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

/// Syntaxe d'alias simple : `^[A-Za-z0-9._-]+$`, pas de `-` initial.
pub(crate) fn alias_syntax_ok(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Valeur optionnelle réellement renseignée (ni absente ni blanche).
pub(crate) fn filled(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.trim().is_empty())
}

impl ConfigFile {
    /// Valide une saisie. `original_alias` : alias de la session éditée
    /// (`None` pour une création). Renvoie au plus une erreur par champ.
    pub fn validate(
        &self,
        input: &SessionInput,
        original_alias: Option<&str>,
    ) -> Result<(), Vec<FieldError>> {
        let mut errors = Vec::new();
        let mut push = |field: Field, message: String| errors.push(FieldError { field, message });

        if let Some(m) = self.check_alias(&input.alias, original_alias) {
            push(Field::Alias, m);
        }
        if let Some(m) = check_host_name(&input.host_name) {
            push(Field::HostName, m);
        }
        if input.port == 0 {
            push(
                Field::Port,
                tr("Le port doit être compris entre 1 et 65535.", "The port must be between 1 and 65535.")
                    .into(),
            );
        }
        if let Some(m) = filled(&input.user).and_then(check_user) {
            push(Field::User, m);
        }
        if let Some(m) = filled(&input.identity_file).and_then(check_identity_file) {
            push(Field::IdentityFile, m);
        } else if let Some(id) = filled(&input.identity_file) {
            // V5 I (revue) : `%r` / `%h` remplacés par l'utilisateur et l'hôte
            // SAISIS, puis contrôle réseau (ex. User `\\hôte` + `%r/id`) : un
            // `ssh.exe` lancé dans Windows Terminal développerait lui-même les jetons.
            let user = filled(&input.user).unwrap_or("u");
            let expanded = id.replace("%%", "\u{1}").replace("%r", user).replace("%h", &input.host_name);
            if crate::localpath::check_local(&expanded.replace('\u{1}', "%")).is_err() {
                push(
                    Field::IdentityFile,
                    tr(
                        "Le chemin de la clé est refusé : après remplacement de %r ou %h, il désigne un chemin \
                         réseau.",
                        "The key path is refused: after replacing %r or %h, it refers to a network path.",
                    )
                    .into(),
                );
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn check_alias(&self, alias: &str, original: Option<&str>) -> Option<String> {
        if alias.is_empty() {
            return Some(tr("L'alias est obligatoire.", "The alias is required.").into());
        }
        if let Some(m) = common_checks(tr("L'alias", "The alias"), alias, MAX_ALIAS_BYTES) {
            return Some(m);
        }
        if !alias_syntax_ok(alias) {
            return Some(
                tr(
                    "L'alias ne peut contenir que des lettres non accentuées, des chiffres, « . », « _ » et « - ».",
                    "The alias can only contain unaccented letters, digits, “.”, “_” and “-”.",
                )
                .into(),
            );
        }
        // Un alias inchangé (à la casse près) n'est pas un doublon de lui-même.
        if original.is_some_and(|o| o.eq_ignore_ascii_case(alias)) {
            return None;
        }
        if self.all_host_patterns().iter().any(|p| p.eq_ignore_ascii_case(alias)) {
            return Some(tr_fmt!(
                "L'alias « {alias} » existe déjà dans le fichier de configuration.",
                "The alias “{alias}” already exists in the configuration file."
            ));
        }
        None
    }
}

/// Règles communes : caractères interdits, `-` initial, longueur.
fn common_checks(what: &str, v: &str, max: usize) -> Option<String> {
    if v.chars().any(is_forbidden_char) {
        return Some(tr_fmt!(
            "{what} contient un caractère interdit (guillemet, caractère de contrôle ou de mise en forme invisible).",
            "{what} contains a forbidden character (quote, control character or invisible formatting character)."
        ));
    }
    if v.starts_with('-') {
        return Some(tr_fmt!("{what} ne doit pas commencer par « - ».", "{what} must not start with “-”."));
    }
    if v.len() > max {
        return Some(tr_fmt!(
            "{what} est trop long ({} octets, maximum {max}).",
            "{what} is too long ({} bytes, maximum {max}).",
            v.len()
        ));
    }
    None
}

fn check_host_name(v: &str) -> Option<String> {
    if v.is_empty() {
        return Some(tr("Le nom d'hôte est obligatoire.", "The host name is required.").into());
    }
    if let Some(m) = common_checks(tr("Le nom d'hôte", "The host name"), v, MAX_HOST_NAME_BYTES) {
        return Some(m);
    }
    let ok = v
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'%' | b'[' | b']' | b'-'));
    if !ok {
        return Some(
            tr(
                "Le nom d'hôte ne peut contenir que des lettres non accentuées, des chiffres et « . _ : % [ ] - ».",
                "The host name can only contain unaccented letters, digits and “. _ : % [ ] -”.",
            )
            .into(),
        );
    }
    // OpenSSH développe `%h` et `%%` dans HostName et refuse tout autre jeton
    // (ex. zone IPv6 `fe80::1%eth0` à écrire `fe80::1%%eth0`).
    if !tokens_ok(v, &['h']) {
        return Some(
            tr(
                "Le nom d'hôte contient un « % » non suivi de « h » ou « % » : écrivez « %% » pour un « % » littéral.",
                "The host name contains a “%” not followed by “h” or “%”: write “%%” for a literal “%”.",
            )
            .into(),
        );
    }
    None
}

/// `true` si chaque `%` est suivi de `%` ou d'un des jetons autorisés
/// (mêmes règles que la résolution, pour ne jamais écrire une valeur qui
/// serait ensuite refusée).
pub(crate) fn tokens_ok(v: &str, allowed: &[char]) -> bool {
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.next() {
                Some('%') => {}
                Some(t) if allowed.contains(&t) => {}
                _ => return false,
            }
        }
    }
    true
}

fn check_user(v: &str) -> Option<String> {
    if let Some(m) = common_checks(tr("Le nom d'utilisateur", "The user name"), v, MAX_USER_BYTES) {
        return Some(m);
    }
    if v.chars().any(char::is_whitespace) {
        return Some(
            tr(
                "Le nom d'utilisateur ne doit pas contenir d'espace.",
                "The user name must not contain spaces.",
            )
            .into(),
        );
    }
    let ok = v.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'@' | b'\\' | b'-'));
    if !ok {
        return Some(
            tr(
                "Le nom d'utilisateur ne peut contenir que des lettres non accentuées, des chiffres et « . _ @ \\ - ».",
                "The user name can only contain unaccented letters, digits and “. _ @ \\ -”.",
            )
            .into(),
        );
    }
    None
}

fn check_identity_file(v: &str) -> Option<String> {
    if v.chars().any(is_forbidden_char) {
        return Some(
            tr(
                "Le chemin de la clé contient un caractère interdit (guillemet, caractère de contrôle ou de mise en forme invisible).",
                "The key path contains a forbidden character (quote, control character or invisible formatting character).",
            )
            .into(),
        );
    }
    if v.len() > MAX_IDENTITY_FILE_BYTES {
        return Some(tr_fmt!(
            "Le chemin de la clé est trop long ({} octets, maximum {MAX_IDENTITY_FILE_BYTES}).",
            "The key path is too long ({} bytes, maximum {MAX_IDENTITY_FILE_BYTES}).",
            v.len()
        ));
    }
    // V5 : chemin réseau (UNC, `\\?\`, `\\.\`, `\??\`) refusé, comme à la résolution.
    if crate::localpath::check_local(v).is_err() {
        return Some(
            tr(
                "Le chemin de la clé est refusé : chemin réseau (\\\\serveur\\partage…) ou espace en tête. \
                 Copiez la clé sur ce poste.",
                "The key path is refused: network path (\\\\server\\share…) or leading space. \
                 Copy the key to this computer.",
            )
            .into(),
        );
    }
    if v.to_ascii_lowercase().ends_with(".ppk") {
        return Some(
            tr(
                "Les clés au format PuTTY (.ppk) ne sont pas prises en charge : convertissez-la au format OpenSSH \
                 (PuTTYgen, menu Conversions > Export OpenSSH key).",
                "PuTTY keys (.ppk) are not supported: convert the key to OpenSSH format \
                 (PuTTYgen, Conversions menu > Export OpenSSH key).",
            )
            .into(),
        );
    }
    if !tokens_ok(v, &['d', 'u', 'h', 'r']) {
        return Some(
            tr(
                "Le chemin de la clé contient un « % » non suivi de d, u, h, r ou % : écrivez « %% » pour un « % » \
                 littéral.",
                "The key path contains a “%” not followed by d, u, h, r or %: write “%%” for a literal “%”.",
            )
            .into(),
        );
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(alias: &str, host: &str) -> SessionInput {
        SessionInput {
            alias: alias.into(),
            host_name: host.into(),
            port: 22,
            user: None,
            identity_file: None,
        }
    }

    fn fields(r: Result<(), Vec<FieldError>>) -> Vec<Field> {
        r.err().unwrap_or_default().into_iter().map(|e| e.field).collect()
    }

    fn doc() -> ConfigFile {
        ConfigFile::parse(b"Host web\n  HostName w\nHost multi other\n  HostName m\nHost *\n  User x\n")
            .unwrap()
    }

    #[test]
    fn valid_inputs() {
        let d = doc();
        let mut i = input("new.host_1-a", "srv.example.com");
        i.user = Some("DOMAIN\\jean.dupont".into());
        i.identity_file = Some("C:\\Users\\Jérôme Ü\\.ssh\\id_ed25519".into());
        assert_eq!(d.validate(&i, None), Ok(()));
        for h in ["10.0.0.1", "[fe80::1%%eth0]", "fe80::1", "%h.lan", "a_b", "100%%"] {
            assert_eq!(d.validate(&input("x", h), None), Ok(()), "{h}");
        }
        let mut i = input("x", "h");
        i.user = Some("user@corp.example".into());
        assert_eq!(d.validate(&i, None), Ok(()));
        // Champs optionnels blancs = absents.
        i.user = Some("  ".into());
        i.identity_file = Some(String::new());
        assert_eq!(d.validate(&i, None), Ok(()));
    }

    #[test]
    fn alias_rules() {
        let d = doc();
        for bad in ["", "-x", "a b", "a*", "a?", "!a", "é", "a\"b", "a\nb", "a\u{202E}b", "a\u{200B}", "a/b"]
        {
            assert_eq!(fields(d.validate(&input(bad, "h"), None)), [Field::Alias], "{bad:?}");
        }
        assert_eq!(fields(d.validate(&input(&"a".repeat(256), "h"), None)), [Field::Alias]);
        // Doublons, insensibles à la casse, y compris dans un bloc multi-alias.
        for dup in ["web", "WEB", "other", "Multi", "*"] {
            let r = d.validate(&input(dup, "h"), None);
            if dup == "*" {
                assert_eq!(fields(r), [Field::Alias]);
            } else {
                let e = r.unwrap_err();
                assert!(e[0].message.contains("existe déjà"), "{dup}");
            }
        }
        // Édition : garder son propre alias (ou changer sa casse) est permis.
        assert_eq!(d.validate(&input("web", "h"), Some("web")), Ok(()));
        assert_eq!(d.validate(&input("Web", "h"), Some("web")), Ok(()));
        // Mais pas prendre celui d'un autre.
        assert_eq!(fields(d.validate(&input("other", "h"), Some("web"))), [Field::Alias]);
    }

    #[test]
    fn host_port_user_identity_rules() {
        let d = doc();
        for bad in [
            "",
            "-oProxyCommand=x",
            "a b",
            "a\"b",
            "a\nb",
            "h\u{202E}",
            "é.com",
            "a/b",
            "a,b",
            "fe80::1%eth0",
            "a%",
        ] {
            assert_eq!(fields(d.validate(&input("x", bad), None)), [Field::HostName], "{bad:?}");
        }
        assert_eq!(fields(d.validate(&input("x", &"a".repeat(256)), None)), [Field::HostName]);
        assert_eq!(d.validate(&input("x", &"a".repeat(255)), None), Ok(()));

        let mut i = input("x", "h");
        i.port = 0;
        let e = d.validate(&i, None).unwrap_err();
        assert_eq!(e[0].field, Field::Port);

        let long_user = "u".repeat(65);
        for bad in ["a b", "-u", "a\"b", "a\nb", "a\tb", "u\u{2066}", "é", "a:b", long_user.as_str()] {
            let mut i = input("x", "h");
            i.user = Some(bad.to_string());
            assert_eq!(fields(d.validate(&i, None)), [Field::User], "{bad:?}");
        }

        let mut i = input("x", "h");
        i.identity_file = Some("C:/keys/id.PPK".into());
        let e = d.validate(&i, None).unwrap_err();
        assert_eq!(e[0].field, Field::IdentityFile);
        assert!(e[0].message.contains("PuTTY"));
        for bad in ["a\"b", "a\nb", "a\u{202E}b.txt", "\u{FEFF}k", "C:/100%/k", "~/%p", "k%"] {
            i.identity_file = Some(bad.into());
            assert_eq!(fields(d.validate(&i, None)), [Field::IdentityFile], "{bad:?}");
        }
        for good in ["C:/100%%/k", "%d/.ssh/%u-%r@%h", "~/.ssh/id_ed25519", "D:\\clés\\id rsa"] {
            i.identity_file = Some(good.into());
            assert_eq!(d.validate(&i, None), Ok(()), "{good:?}");
        }
        // V5 : chemins réseau refusés (formulaire et import de sauvegarde).
        for bad in [r"\\srv\partage\id", "//srv/p/id", r"\\?\UNC\srv\p\id", r"\\.\pipe\x", r"\??\C:\id"] {
            i.identity_file = Some(bad.into());
            let e = d.validate(&i, None).unwrap_err();
            assert_eq!(e[0].field, Field::IdentityFile, "{bad:?}");
            assert!(e[0].message.contains("réseau"), "{bad:?}");
        }
        // V5 I (revue) : jetons remplacés par la saisie avant le contrôle réseau.
        i.identity_file = Some("%r/id".into());
        i.user = Some(r"\\attaquant".into());
        let e = d.validate(&i, None).unwrap_err();
        assert_eq!(e[0].field, Field::IdentityFile);
        assert!(e[0].message.contains("%r ou %h"), "{}", e[0].message);
        i.user = Some(r"DOMAINE\moi".into());
        assert_eq!(d.validate(&i, None), Ok(()), "DOMAINE\\moi/id reste local");
        i.identity_file = Some("%%r/id".into());
        i.user = Some(r"\\attaquant".into());
        assert_eq!(d.validate(&i, None), Ok(()), "%%r est un « %r » littéral");
        i.user = None;
        i.identity_file = Some("a".repeat(4097));
        assert_eq!(fields(d.validate(&i, None)), [Field::IdentityFile]);
        i.identity_file = Some("a".repeat(4096));
        assert_eq!(d.validate(&i, None), Ok(()));
    }

    #[test]
    fn several_errors_reported_together() {
        let d = doc();
        let i = SessionInput {
            alias: "web".into(),
            host_name: "a\nProxyCommand evil".into(),
            port: 0,
            user: Some("-oX".into()),
            identity_file: Some("k.ppk".into()),
        };
        assert_eq!(
            fields(d.validate(&i, None)),
            [Field::Alias, Field::HostName, Field::Port, Field::User, Field::IdentityFile]
        );
    }
}
