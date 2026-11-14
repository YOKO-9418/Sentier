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

pub use doc::{ConfigFile, Eol, Session};
pub use pattern::wildcard_match;
pub use resolve::{resolve, IdentityAgent, ResolveContext, Resolved, StrictHostKeyChecking};
pub use store::{ConfigStore, Loaded, SaveReport};
pub use validate::{Field, FieldError, SessionInput};

/// Erreur du module `ssh_config` (messages en français, destinés à
/// l'utilisateur ; aucun secret).
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Fichier au-delà de [`crate::limits::MAX_SSH_CONFIG_BYTES`].
    #[error("fichier de configuration SSH trop volumineux ({size} octets, maximum {max})")]
    TooLarge { size: u64, max: u64 },
    /// Ligne au-delà de [`crate::limits::MAX_LINE_BYTES`] (numéro à partir de 1).
    #[error("ligne {line} trop longue ({len} octets, maximum {max})")]
    LineTooLong { line: usize, len: usize, max: usize },
    /// Erreur d'entrée/sortie, avec ce qui était tenté.
    #[error("{context} : {source}")]
    Io {
        context: String,
        #[source]
        source: io::Error,
    },
    /// Saisie refusée par la validation (une erreur par champ fautif).
    #[error("saisie invalide : {}", join_field_errors(.0))]
    Invalid(Vec<FieldError>),
    /// Valeur impossible à écrire dans le fichier (ceinture et bretelles :
    /// la validation l'a normalement déjà refusée).
    #[error("valeur impossible à écrire pour {0}")]
    UnwritableValue(String),
    /// Alias inconnu ou bloc non géré (multi-alias, joker, doublon…).
    #[error("session « {0} » introuvable ou non modifiable depuis l'application")]
    UnknownSession(String),
    /// Le fichier sur disque ne correspond plus à celui chargé.
    #[error(
        "le fichier de configuration a été modifié par un autre programme depuis son chargement : \
         rechargez-le avant d'enregistrer (rien n'a été écrit)"
    )]
    ConcurrentModification,
    /// Le nouveau document modifie autre chose que les sessions annoncées.
    #[error(
        "modification inattendue en dehors des sessions éditées : enregistrement refusé \
         (rien n'a été écrit)"
    )]
    UnexpectedChange,
    /// Le contenu relu après écriture ne correspond pas.
    #[error("vérification après écriture échouée : {}", restore_message(.restored))]
    VerificationFailed { restored: bool, backup: Option<std::path::PathBuf> },
    /// Imbrication d'`Include` trop profonde (boucle probable).
    #[error("Include imbriqués trop profondément (maximum {max}) dans {file}")]
    IncludeDepth { file: String, max: usize },
    /// Trop de fichiers lus via `Include`.
    #[error("trop de fichiers inclus via Include (maximum {max})")]
    TooManyIncludes { max: usize },
    /// Directive invalide pour la résolution (valeur, jeton, ligne…).
    #[error("{file}, ligne {line} : {message}")]
    Directive { file: String, line: usize, message: String },
    /// Erreur rencontrée en lisant un fichier précis (taille, ligne trop longue…).
    #[error("{file} : {source}")]
    InFile {
        file: String,
        #[source]
        source: Box<ConfigError>,
    },
    /// Alias à résoudre vide.
    #[error("alias de connexion vide")]
    EmptyAlias,
}

fn restore_message(restored: &bool) -> &'static str {
    if *restored {
        "le fichier d'origine a été restauré"
    } else {
        "la restauration a échoué, récupérez la sauvegarde manuellement"
    }
}

fn join_field_errors(errors: &[FieldError]) -> String {
    errors.iter().map(|e| e.message.as_str()).collect::<Vec<_>>().join(" ; ")
}
