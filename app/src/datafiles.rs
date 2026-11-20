//! V5 H : noms INTERNES liés aux données de l'utilisateur. Le nom AFFICHÉ de
//! l'application est « Sentier », mais ces noms restent ceux de SshClient au
//! caractère près : les changer rendrait illisibles les données existantes
//! (dossier `%APPDATA%\SshClient`, coffre `secrets.json` protégé par DPAPI…).
//! À NE PAS RENOMMER sans migration réversible.

/// Dossier de données par défaut sous `%APPDATA%`.
pub const DATA_DIR_NAME: &str = "SshClient";
/// Passphrases chiffrées (DPAPI, sans entropie : `platform/src/dpapi.rs`).
pub const SECRETS: &str = "secrets.json";
pub const META: &str = "meta.json";
pub const SETTINGS: &str = "settings.json";
pub const ACTIONS: &str = "actions.json";
pub const TUNNELS: &str = "tunnels.json";
pub const SHORTCUTS: &str = "raccourcis.json";
pub const JOURNAL: &str = "journal.log";

#[cfg(test)]
mod tests {
    use super::*;

    /// V5 H, invariance : valeurs figées EN DUR (pas importées) ; le nom
    /// affiché « Sentier » ne touche aucun identifiant lié aux données.
    /// DPAPI : aucune entropie ni description (`CryptProtectData(…, None, None,
    /// …)`, `platform/src/dpapi.rs:52,65`) `[lu]` — rien à figer, et le coffre
    /// est relu par `platform/tests/vault_dpapi.rs` (vrai DPAPI).
    #[test]
    fn v5_data_names_unchanged_by_display_name() {
        assert_eq!(DATA_DIR_NAME, "SshClient");
        assert_eq!(
            [SECRETS, META, SETTINGS, ACTIONS, TUNNELS, SHORTCUTS, JOURNAL],
            [
                "secrets.json",
                "meta.json",
                "settings.json",
                "actions.json",
                "tunnels.json",
                "raccourcis.json",
                "journal.log"
            ]
        );
        // Le dossier par défaut réellement calculé finit bien par `SshClient`.
        let (_, data) = crate::args::defaults();
        assert_eq!(data.file_name().and_then(|n| n.to_str()), Some("SshClient"));
        assert_ne!(DATA_DIR_NAME, "Sentier");
    }
}
