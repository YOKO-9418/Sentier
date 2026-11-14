//! Cœur du client SSH/SFTP : aucune dépendance Windows ni UI.
//!
//! Tout ce qui touche au système passe par les traits de [`ports`].
#![forbid(unsafe_code)]

pub mod appfile;
pub mod known_hosts;
pub mod limits;
pub mod ports;
pub mod sanitize;
pub mod secret;

#[cfg(any(test, feature = "testutil"))]
pub mod testutil;
