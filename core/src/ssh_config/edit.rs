//! Édition ciblée en mémoire : création, modification et suppression d'une
//! session gérée. Seules les lignes concernées changent ; toute autre ligne
//! garde ses octets d'origine.

use super::doc::{Class, ConfigFile, Eol, Line, Term};
use super::lex::{self, Parsed};
use super::validate::filled;
use super::{ConfigError, SessionInput};

/// Indentation par défaut des directives d'un bloc.
const DEFAULT_INDENT: &str = "    ";

/// Directives gérées, dans l'ordre d'écriture : (mot-clé en minuscules,
/// orthographe canonique).
const MANAGED_KEYS: [(&str, &str); 4] =
    [("hostname", "HostName"), ("port", "Port"), ("user", "User"), ("identityfile", "IdentityFile")];

/// Valeurs voulues pour les directives gérées (même ordre que `MANAGED_KEYS`).
fn desired_values(input: &SessionInput) -> [Option<String>; 4] {
    [
        Some(input.host_name.clone()),
        Some(input.port.to_string()),
        filled(&input.user).map(str::to_owned),
        // Chemins écrits avec des `/` : pas d'ambiguïté d'échappement.
        filled(&input.identity_file).map(|p| p.replace('\\', "/")),
    ]
}

/// La valeur existante (arguments décodés) équivaut-elle à la valeur voulue ?
/// Si oui la ligne est laissée intacte (aucune réécriture inutile).
fn same_value(key: &str, args: &[String], wanted: &str) -> bool {
    let [current] = args else { return false };
    match key {
        "port" => current.parse::<u16>().ok() == wanted.parse::<u16>().ok(),
        "identityfile" => current.replace('\\', "/") == wanted,
        _ => current == wanted,
    }
}

/// Construit une ligne `<indent><Clé> <valeur>` (valeur mise entre
/// guillemets si nécessaire).
fn directive_line(indent: &str, key: &str, value: &str, term: Term) -> Result<Line, ConfigError> {
    let quoted = lex::quote_value(value).ok_or_else(|| ConfigError::UnwritableValue(key.to_owned()))?;
    Ok(Line::text(&format!("{indent}{key} {quoted}"), term))
}

/// Terminaison d'une ligne réécrite : fin de ligne du document, sauf pour
/// une dernière ligne sans fin de ligne (on garde cette particularité).
fn rewritten_term(old: Term, eol: Eol) -> Term {
    if old == Term::None {
        Term::None
    } else {
        eol.into()
    }
}

impl ConfigFile {
    /// Crée (`original_alias = None`) ou modifie une session gérée, après
    /// validation. En cas d'erreur, le document est inchangé.
    pub fn upsert(&mut self, original_alias: Option<&str>, input: &SessionInput) -> Result<(), ConfigError> {
        self.validate(input, original_alias).map_err(ConfigError::Invalid)?;
        let eol = self.eol();
        match original_alias {
            Some(orig) => self.edit_existing(orig, input, eol)?,
            None => self.insert_new(input, eol)?,
        }
        self.fix_terminators(eol);
        Ok(())
    }

    /// Supprime le bloc d'une session gérée, de sa ligne `Host` à sa dernière
    /// directive. Les commentaires et lignes vides qui le suivent (souvent
    /// l'en-tête du bloc suivant) sont conservés ; seule une ligne vide
    /// devenue redondante (vide juste avant ET juste après) est retirée, pour
    /// que création puis suppression ne fassent pas grossir le fichier.
    pub fn delete(&mut self, alias: &str) -> Result<(), ConfigError> {
        let (_, block) =
            self.find_managed(alias).ok_or_else(|| ConfigError::UnknownSession(alias.to_owned()))?;
        if block.last >= self.lines.len() || block.header > block.last {
            return Err(ConfigError::UnknownSession(alias.to_owned()));
        }
        let eol = self.eol();
        self.lines.drain(block.header..=block.last);
        // Séparateurs autour du trou : début/fin de fichier comptent comme vides.
        let before = block.header.checked_sub(1);
        let before_blank = before.is_some_and(|i| self.lines.get(i).is_some_and(|l| l.class == Class::Blank));
        let after_blank = self.lines.get(block.header).is_some_and(|l| l.class == Class::Blank);
        let at_end = block.header >= self.lines.len();
        if after_blank && (before_blank || before.is_none()) {
            self.lines.remove(block.header);
        } else if at_end && before_blank {
            if let Some(i) = before {
                self.lines.remove(i);
            }
        }
        self.fix_terminators(eol);
        Ok(())
    }

    fn edit_existing(&mut self, orig: &str, input: &SessionInput, eol: Eol) -> Result<(), ConfigError> {
        let (current_alias, block) =
            self.find_managed(orig).ok_or_else(|| ConfigError::UnknownSession(orig.to_owned()))?;
        let region = self
            .lines
            .get(block.header..=block.last)
            .ok_or_else(|| ConfigError::UnknownSession(orig.to_owned()))?
            .to_vec();
        let desired = desired_values(input);

        // Indentation des directives ajoutées : celle de la première
        // directive du bloc.
        let indent = region
            .iter()
            .skip(1)
            .filter(|l| l.class == Class::Directive)
            .find_map(|l| match l.parsed() {
                Parsed::Directive { indent, .. } => Some(indent),
                _ => None,
            })
            .unwrap_or_else(|| DEFAULT_INDENT.to_owned());

        let mut out: Vec<Line> = Vec::with_capacity(region.len().saturating_add(4));
        let mut found = [false; 4];
        let mut lines = region.into_iter();

        // Ligne `Host` : réécrite seulement si l'alias change (casse comprise).
        if let Some(header) = lines.next() {
            if input.alias == current_alias {
                out.push(header);
            } else {
                let hindent = match header.parsed() {
                    Parsed::Directive { indent, .. } => indent,
                    _ => String::new(),
                };
                out.push(directive_line(&hindent, "Host", &input.alias, rewritten_term(header.term, eol))?);
            }
        }

        for line in lines {
            let managed = if line.class == Class::Directive {
                match line.parsed() {
                    Parsed::Directive { key, args, indent } => {
                        MANAGED_KEYS.iter().position(|(k, _)| *k == key).map(|k| (k, key, args, indent))
                    }
                    _ => None,
                }
            } else {
                None
            };
            let Some((k, key, args, line_indent)) = managed else {
                out.push(line);
                continue;
            };
            // Seule la première occurrence est remplacée ; les suivantes
            // (ignorées par OpenSSH, sauf IdentityFile) restent telles quelles.
            let Some(seen) = found.get_mut(k) else {
                out.push(line);
                continue;
            };
            if *seen {
                out.push(line);
                continue;
            }
            *seen = true;
            match desired.get(k).and_then(Option::as_deref) {
                // Valeur vidée : la ligne disparaît.
                None => {}
                Some(v) if same_value(&key, &args, v) => out.push(line),
                Some(v) => {
                    let canonical = MANAGED_KEYS.get(k).map_or("", |(_, c)| c);
                    out.push(directive_line(&line_indent, canonical, v, rewritten_term(line.term, eol))?);
                }
            }
        }

        // Directives absentes : ajoutées après la dernière ligne de contenu
        // du bloc (avant d'éventuels commentaires finaux internes).
        let mut at = out.iter().rposition(Line::is_content).map_or(out.len(), |i| i.saturating_add(1));
        for (k, (_, canonical)) in MANAGED_KEYS.iter().enumerate() {
            if found.get(k).copied().unwrap_or(true) {
                continue;
            }
            if let Some(v) = desired.get(k).and_then(Option::as_deref) {
                out.insert(at, directive_line(&indent, canonical, v, eol.into())?);
                at = at.saturating_add(1);
            }
        }

        self.lines.splice(block.header..=block.last, out);
        Ok(())
    }

    fn insert_new(&mut self, input: &SessionInput, eol: Eol) -> Result<(), ConfigError> {
        let term: Term = eol.into();
        let mut block = vec![directive_line("", "Host", &input.alias, term)?];
        for ((_, canonical), value) in MANAGED_KEYS.iter().zip(desired_values(input)) {
            if let Some(v) = value {
                block.push(directive_line(DEFAULT_INDENT, canonical, &v, term)?);
            }
        }

        let layout = self.layout();
        // OpenSSH retient la première valeur obtenue : un bloc précis placé
        // après `Host *` (ou un `Match`) serait masqué par celui-ci. On insère
        // donc avant le premier bloc générique.
        match layout.blocks.iter().position(|b| b.is_generic()) {
            Some(k) => {
                let header = layout.blocks.get(k).map_or(0, |b| b.header);
                let gap = layout.gap_start(k).min(header);
                // Les lignes vides en tête de l'intervalle servent de
                // séparateur ; les commentaires qui suivent restent collés au
                // bloc générique qu'ils décrivent.
                let mut at = gap;
                while at < header && self.lines.get(at).is_some_and(|l| l.class == Class::Blank) {
                    at = at.saturating_add(1);
                }
                let mut new_lines = Vec::with_capacity(block.len().saturating_add(2));
                if at == gap && at > 0 {
                    new_lines.push(Line::blank(term));
                }
                new_lines.extend(block);
                new_lines.push(Line::blank(term));
                self.lines.splice(at..at, new_lines);
            }
            None => {
                if self.lines.last().is_some_and(|l| l.class != Class::Blank) {
                    self.lines.push(Line::blank(term));
                }
                self.lines.extend(block);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh_config::Field;

    fn input(alias: &str, host: &str, port: u16, user: Option<&str>, idf: Option<&str>) -> SessionInput {
        SessionInput {
            alias: alias.into(),
            host_name: host.into(),
            port,
            user: user.map(Into::into),
            identity_file: idf.map(Into::into),
        }
    }

    fn edited(src: &str, orig: Option<&str>, i: &SessionInput) -> String {
        let mut f = ConfigFile::parse(src.as_bytes()).unwrap();
        f.upsert(orig, i).unwrap();
        String::from_utf8(f.to_bytes()).unwrap()
    }

    const SAMPLE: &str = "# Global\r\n\
        ServerAliveInterval 60\r\n\
        \r\n\
        # Serveur web\r\n\
        Host web\r\n\
        \tHostName=web.example.com\r\n\
        \t# port spécial\r\n\
        \tPort 2222\r\n\
        \tUser alice\r\n\
        \tProxyJump bastion\r\n\
        \tLocalForward 8080 localhost:80\r\n\
        \tUser ignoree\r\n\
        \t# fin de web\r\n\
        \r\n\
        # Bastion\r\n\
        Host bastion\r\n\
        \x20\x20HostName 10.0.0.1\r\n\
        \r\n\
        # Défauts\r\n\
        Host *\r\n\
        \x20\x20IdentitiesOnly yes\r\n";

    #[test]
    fn edit_only_port_changes_one_line() {
        let out = edited(SAMPLE, Some("web"), &input("web", "web.example.com", 2200, Some("alice"), None));
        assert_eq!(out, SAMPLE.replace("\tPort 2222\r\n", "\tPort 2200\r\n"));
    }

    #[test]
    fn edit_block_with_extra_directives_and_comments() {
        let out = edited(
            SAMPLE,
            Some("web"),
            &input("web", "web2.example.com", 2222, None, Some("C:\\Users\\Zoé Ü\\.ssh\\id ed25519")),
        );
        let expected = "# Global\r\n\
            ServerAliveInterval 60\r\n\
            \r\n\
            # Serveur web\r\n\
            Host web\r\n\
            \tHostName web2.example.com\r\n\
            \t# port spécial\r\n\
            \tPort 2222\r\n\
            \tProxyJump bastion\r\n\
            \tLocalForward 8080 localhost:80\r\n\
            \tUser ignoree\r\n\
            \tIdentityFile \"C:/Users/Zoé Ü/.ssh/id ed25519\"\r\n\
            \t# fin de web\r\n\
            \r\n\
            # Bastion\r\n\
            Host bastion\r\n\
            \x20\x20HostName 10.0.0.1\r\n\
            \r\n\
            # Défauts\r\n\
            Host *\r\n\
            \x20\x20IdentitiesOnly yes\r\n";
        assert_eq!(out, expected);
        // La valeur écrite se relit à l'identique.
        let f = ConfigFile::parse(out.as_bytes()).unwrap();
        let s = f.session("web").unwrap();
        assert_eq!(s.identity_file.as_deref(), Some("C:/Users/Zoé Ü/.ssh/id ed25519"));
        // `User ignoree` (2e occurrence) devient la première : c'est voulu,
        // seule la première occurrence est gérée.
        assert_eq!(s.user.as_deref(), Some("ignoree"));
    }

    #[test]
    fn rename_and_add_missing_directives() {
        let out = edited(SAMPLE, Some("bastion"), &input("jump", "10.0.0.1", 22, Some("DOM\\bob"), None));
        let expected = SAMPLE.replace(
            "Host bastion\r\n\x20\x20HostName 10.0.0.1\r\n",
            "Host jump\r\n\x20\x20HostName 10.0.0.1\r\n\x20\x20Port 22\r\n\x20\x20User DOM\\bob\r\n",
        );
        assert_eq!(out, expected);
        // Le ProxyJump du bloc web (qui cite « bastion ») n'est pas touché.
        assert!(out.contains("\tProxyJump bastion\r\n"));
    }

    #[test]
    fn remove_user_and_keep_lf_and_no_final_newline() {
        let src = "Host a\n  HostName h\n  User u\n  Port 22";
        assert_eq!(
            edited(src, Some("a"), &input("a", "h", 22, None, None)),
            "Host a\n  HostName h\n  Port 22"
        );
        // Ajout après une dernière ligne sans fin de ligne.
        let src = "Host a\n  HostName h";
        assert_eq!(
            edited(src, Some("A"), &input("a", "h", 22, Some("u"), None)),
            "Host a\n  HostName h\n  Port 22\n  User u\n"
        );
        // Bloc réduit à sa ligne Host, sans indentation connue.
        assert_eq!(
            edited("Host a", Some("a"), &input("a", "h", 2, None, None)),
            "Host a\r\n    HostName h\r\n    Port 2\r\n"
        );
    }

    #[test]
    fn insert_before_generic_block() {
        let out = edited(SAMPLE, None, &input("db", "db.lan", 5432, Some("pg"), Some("~/.ssh/id_db")));
        let expected = SAMPLE.replace(
            "\r\n# Défauts\r\nHost *",
            "\r\nHost db\r\n    HostName db.lan\r\n    Port 5432\r\n    User pg\r\n    IdentityFile ~/.ssh/id_db\r\n\r\n# Défauts\r\nHost *",
        );
        assert_eq!(out, expected);

        // Commentaire collé au bloc générique, sans ligne vide avant.
        let src = "Host a\n  HostName x\n# tout\nMatch all\n  User m\n";
        assert_eq!(
            edited(src, None, &input("b", "y", 22, None, None)),
            "Host a\n  HostName x\n\nHost b\n    HostName y\n    Port 22\n\n# tout\nMatch all\n  User m\n"
        );

        // Bloc générique en tête de fichier.
        let src = "# défauts\nHost *.lan !x.lan\n  User z\n";
        assert_eq!(
            edited(src, None, &input("b", "y", 22, None, None)),
            "Host b\n    HostName y\n    Port 22\n\n# défauts\nHost *.lan !x.lan\n  User z\n"
        );
    }

    #[test]
    fn append_at_end() {
        assert_eq!(
            edited("", None, &input("a", "h", 22, None, None)),
            "Host a\r\n    HostName h\r\n    Port 22\r\n"
        );
        assert_eq!(
            edited("Host x\n  HostName y", None, &input("a", "h", 22, None, None)),
            "Host x\n  HostName y\n\nHost a\n    HostName h\n    Port 22\n"
        );
        assert_eq!(
            edited("Host x\n\n", None, &input("a", "h", 22, None, None)),
            "Host x\n\nHost a\n    HostName h\n    Port 22\n"
        );
        // BOM conservé.
        let mut f = ConfigFile::parse(b"\xEF\xBB\xBFHost x\r\n").unwrap();
        f.upsert(None, &input("a", "h", 22, None, None)).unwrap();
        assert_eq!(f.to_bytes(), b"\xEF\xBB\xBFHost x\r\n\r\nHost a\r\n    HostName h\r\n    Port 22\r\n");
    }

    #[test]
    fn delete_keeps_neighbour_comments() {
        let mut f = ConfigFile::parse(SAMPLE.as_bytes()).unwrap();
        f.delete("WEB").unwrap();
        let expected = "# Global\r\n\
            ServerAliveInterval 60\r\n\
            \r\n\
            # Serveur web\r\n\
            \t# fin de web\r\n\
            \r\n\
            # Bastion\r\n\
            Host bastion\r\n\
            \x20\x20HostName 10.0.0.1\r\n\
            \r\n\
            # Défauts\r\n\
            Host *\r\n\
            \x20\x20IdentitiesOnly yes\r\n";
        assert_eq!(String::from_utf8(f.to_bytes()).unwrap(), expected);
        f.delete("bastion").unwrap();
        assert!(String::from_utf8(f.to_bytes()).unwrap().ends_with(
            "\t# fin de web\r\n\r\n# Bastion\r\n\r\n# Défauts\r\nHost *\r\n  IdentitiesOnly yes\r\n"
        ));
    }

    #[test]
    fn create_then_delete_restores_original() {
        let mut f = ConfigFile::parse(SAMPLE.as_bytes()).unwrap();
        f.upsert(None, &input("tmp", "t", 22, None, None)).unwrap();
        f.delete("tmp").unwrap();
        assert_eq!(f.to_bytes(), SAMPLE.as_bytes());
        let mut f = ConfigFile::parse(b"Host x\n").unwrap();
        f.upsert(None, &input("tmp", "t", 22, None, None)).unwrap();
        f.delete("tmp").unwrap();
        assert_eq!(f.to_bytes(), b"Host x\n");
    }

    #[test]
    fn errors_leave_document_untouched() {
        let mut f = ConfigFile::parse(SAMPLE.as_bytes()).unwrap();
        let before = f.clone();
        // Bloc non géré (générique) ou inconnu.
        assert!(matches!(
            f.upsert(Some("*"), &input("x", "h", 22, None, None)),
            Err(ConfigError::UnknownSession(_))
        ));
        assert!(matches!(
            f.upsert(Some("nope"), &input("x", "h", 22, None, None)),
            Err(ConfigError::UnknownSession(_))
        ));
        assert!(matches!(f.delete("nope"), Err(ConfigError::UnknownSession(_))));
        assert!(matches!(f.delete("*"), Err(ConfigError::UnknownSession(_))));
        // Saisie hostile.
        let e = f.upsert(None, &input("x", "h\nProxyCommand calc", 22, None, None)).unwrap_err();
        match e {
            ConfigError::Invalid(v) => assert_eq!(v[0].field, Field::HostName),
            other => panic!("{other:?}"),
        }
        assert!(f.upsert(None, &input("bastion", "h", 22, None, None)).is_err());
        assert!(f.upsert(Some("web"), &input("bastion", "h", 22, None, None)).is_err());
        assert_eq!(f, before);
    }

    #[test]
    fn duplicate_alias_blocks_are_not_managed() {
        let src = "Host a\n  HostName first\nHost a\n  HostName second\n";
        let mut f = ConfigFile::parse(src.as_bytes()).unwrap();
        assert_eq!(f.sessions().len(), 1);
        f.upsert(Some("a"), &input("a", "changed", 22, None, None)).unwrap();
        assert_eq!(
            String::from_utf8(f.to_bytes()).unwrap(),
            "Host a\n  HostName changed\n  Port 22\nHost a\n  HostName second\n"
        );
    }
}
