//! Fichier `~/.ssh/config` : lecture sans perte, édition ciblée et sûre,
//! résolution des paramètres de connexion.
//!
//! - [`ConfigFile`] : modèle de document sans perte. Chaque ligne garde ses
//!   octets d'origine (fin de ligne comprise) ; `to_bytes()` reproduit
//!   l'entrée à l'octet près. Seules les lignes réellement éditées changent.
//! - Sessions « gérées » ([`ConfigFile::sessions`]) : blocs `Host <alias>`
//!   simples, seuls modifiables depuis l'interface ; tout le reste (blocs
//!   `Match`, `Host *`, multi-alias, directives inconnues, commentaires) est
//!   conservé tel quel.
//! - Édition en mémoire : [`ConfigFile::validate`], [`ConfigFile::upsert`],
//!   [`ConfigFile::delete`].
//! - [`ConfigStore`] : enregistrement sûr sur disque (détection de
//!   modification concurrente, contrôle de portée des changements,
//!   sauvegarde horodatée avec rotation, écriture atomique, vérification et
//!   restauration).
//! - [`resolve`] : résolution pour la connexion, sémantique OpenSSH (la
//!   première valeur obtenue l'emporte), `Include` borné, `Match` ignoré avec
//!   avertissement.

mod doc;
mod edit;
pub mod lex;
mod pattern;
mod resolve;
mod store;
mod validate;

use std::io;

use crate::display::tr;
use crate::tr_fmt;

pub use doc::{ConfigFile, Eol, Session};
pub use pattern::wildcard_match;
pub use resolve::{resolve, IdentityAgent, ResolveContext, Resolved, StrictHostKeyChecking};
pub use store::{ConfigStore, Loaded, SaveReport};
pub use validate::{Field, FieldError, SessionInput};

/// Erreur du module `ssh_config` (messages destinés à l'utilisateur, en
/// français ou en anglais selon la langue courante ; aucun secret).
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Fichier au-delà de [`crate::limits::MAX_SSH_CONFIG_BYTES`].
    TooLarge { size: u64, max: u64 },
    /// Ligne au-delà de [`crate::limits::MAX_LINE_BYTES`] (numéro à partir de 1).
    LineTooLong { line: usize, len: usize, max: usize },
    /// Erreur d'entrée/sortie, avec ce qui était tenté.
    Io {
        context: String,
        #[source]
        source: io::Error,
    },
    /// Saisie refusée par la validation (une erreur par champ fautif).
    Invalid(Vec<FieldError>),
    /// Valeur impossible à écrire dans le fichier (ceinture et bretelles :
    /// la validation l'a normalement déjà refusée).
    UnwritableValue(String),
    /// Alias inconnu ou bloc non géré (multi-alias, joker, doublon…).
    UnknownSession(String),
    /// Le fichier sur disque ne correspond plus à celui chargé.
    ConcurrentModification,
    /// Le nouveau document modifie autre chose que les sessions annoncées.
    UnexpectedChange,
    /// Le contenu relu après écriture ne correspond pas.
    VerificationFailed { restored: bool, backup: Option<std::path::PathBuf> },
    /// Imbrication d'`Include` trop profonde (boucle probable).
    IncludeDepth { file: String, max: usize },
    /// Trop de fichiers lus via `Include`.
    TooManyIncludes { max: usize },
    /// Directive invalide pour la résolution (valeur, jeton, ligne…).
    Directive { file: String, line: usize, message: String },
    /// Erreur rencontrée en lisant un fichier précis (taille, ligne trop longue…).
    InFile {
        file: String,
        #[source]
        source: Box<ConfigError>,
    },
    /// Alias à résoudre vide.
    EmptyAlias,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            ConfigError::TooLarge { size, max } => tr_fmt!(
                "fichier de configuration SSH trop volumineux ({size} octets, maximum {max})",
                "SSH configuration file too large ({size} bytes, maximum {max})"
            ),
            ConfigError::LineTooLong { line, len, max } => tr_fmt!(
                "ligne {line} trop longue ({len} octets, maximum {max})",
                "line {line} too long ({len} bytes, maximum {max})"
            ),
            ConfigError::Io { context, source } => tr_fmt!("{context} : {source}", "{context}: {source}"),
            ConfigError::Invalid(errors) => {
                let joined = join_field_errors(errors);
                tr_fmt!("saisie invalide : {joined}", "invalid input: {joined}")
            }
            ConfigError::UnwritableValue(v) => {
                tr_fmt!("valeur impossible à écrire pour {v}", "value cannot be written for {v}")
            }
            ConfigError::UnknownSession(a) => tr_fmt!(
                "session « {a} » introuvable ou non modifiable depuis l'application",
                "session “{a}” not found or not editable from the application"
            ),
            ConfigError::ConcurrentModification => tr(
                "le fichier de configuration a été modifié par un autre programme depuis son chargement : \
                 rechargez-le avant d'enregistrer (rien n'a été écrit)",
                "the configuration file was modified by another program since it was loaded: \
                 reload it before saving (nothing was written)",
            )
            .to_owned(),
            ConfigError::UnexpectedChange => tr(
                "modification inattendue en dehors des sessions éditées : enregistrement refusé \
                 (rien n'a été écrit)",
                "unexpected change outside the edited sessions: save refused (nothing was written)",
            )
            .to_owned(),
            ConfigError::VerificationFailed { restored, .. } => {
                let r = restore_message(*restored);
                tr_fmt!("vérification après écriture échouée : {r}", "verification after writing failed: {r}")
            }
            ConfigError::IncludeDepth { file, max } => tr_fmt!(
                "Include imbriqués trop profondément (maximum {max}) dans {file}",
                "Include nested too deeply (maximum {max}) in {file}"
            ),
            ConfigError::TooManyIncludes { max } => tr_fmt!(
                "trop de fichiers inclus via Include (maximum {max})",
                "too many files included via Include (maximum {max})"
            ),
            ConfigError::Directive { file, line, message } => {
                tr_fmt!("{file}, ligne {line} : {message}", "{file}, line {line}: {message}")
            }
            ConfigError::InFile { file, source } => tr_fmt!("{file} : {source}", "{file}: {source}"),
            ConfigError::EmptyAlias => tr("alias de connexion vide", "empty connection alias").to_owned(),
        };
        f.write_str(&s)
    }
}

fn restore_message(restored: bool) -> &'static str {
    if restored {
        tr("le fichier d'origine a été restauré", "the original file was restored")
    } else {
        tr(
            "la restauration a échoué, récupérez la sauvegarde manuellement",
            "restore failed, recover the backup manually",
        )
    }
}

fn join_field_errors(errors: &[FieldError]) -> String {
    errors.iter().map(|e| e.message.as_str()).collect::<Vec<_>>().join(tr(" ; ", "; "))
}
