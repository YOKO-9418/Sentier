//! Cœur du client SSH/SFTP : aucune dépendance Windows ni UI.
//!
//! Tout ce qui touche au système passe par les traits de [`ports`].
#![forbid(unsafe_code)]

// Les tests incluent `app/src/slint_keys.rs`, qui nomme cette caisse.
#[cfg(test)]
extern crate self as sshclient_core;

pub mod access;
pub mod actions;
pub mod appfile;
pub mod backup;
pub mod display;
pub mod dropfiles;
pub mod export;
pub mod fontfile;
pub mod idle;
pub mod journal;
pub mod jump;
pub mod keyboards;
pub mod keygen;
pub mod keyinfo;
pub mod keys;
pub mod known_hosts;
pub mod known_hosts_edit;
pub mod limits;
pub mod localpath;
pub mod meta;
pub mod palette;
pub mod panes;
pub mod ports;
pub mod reach;
pub mod sanitize;
pub mod schemes;
pub mod secret;
pub mod security;
pub mod sftp;
pub mod shortcuts;
pub mod socks;
pub mod ssh;
pub mod ssh_config;
pub mod tabstrip;
pub mod tunnel;
pub mod uitheme;
pub mod usercmd;
pub mod vault;
pub mod winaccount;

// Outils de test (bac à sable, générateur déterministe) : compilés seulement
// pour les tests du crate ou avec la feature `testutil` (activée par les
// dev-dependencies et exemples) ; jamais dans l'exécutable livré.
#[cfg(any(test, feature = "testutil"))]
#[doc(hidden)]
pub mod testutil;
