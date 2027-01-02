//! Nom de famille de police (réglage ou liste du système) : entrée non fiable.

use sshclient_core::limits::MAX_FONT_FAMILY_BYTES;

/// Nom de famille acceptable (réglage ou liste) : non vide, borné, sans
/// caractère de contrôle ni de mise en forme invisible.
pub fn valid_family(f: &str) -> bool {
    !f.is_empty()
        && f.len() <= MAX_FONT_FAMILY_BYTES
        && f.chars().all(|c| !c.is_control() && !sshclient_core::sanitize::is_format_char(c))
}
