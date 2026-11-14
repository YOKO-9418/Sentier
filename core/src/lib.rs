//! Cœur du client SSH/SFTP : aucune dépendance Windows ni UI.
//!
//! Tout ce qui touche au système passe par les traits de [`ports`].
#![forbid(unsafe_code)]

pub mod access;
pub mod appfile;
pub mod keys;
pub mod known_hosts;
pub mod limits;
pub mod ports;
pub mod sanitize;
pub mod ssh;
pub mod secret;
pub mod vault;

#[cfg(any(test, feature = "testutil"))]
pub mod testutil;
