//! Textes de la zone « keys » (V5.2 D : une fonction par texte, français et anglais).

#[allow(unused_imports)]
use super::{fr, lang, t, Lang};
use sshclient_core::display::plural;

fn n64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

pub fn passphrases_differ() -> &'static str {
    t("Les deux passphrases diffèrent.", "The two passphrases do not match.")
}
pub fn key_created(name: &str, fingerprint: &str) -> String {
    match lang() {
        Lang::Fr => format!("Clé « {name} » créée. Empreinte : {fingerprint}"),
        Lang::EnUs => format!("Key “{name}” created. Fingerprint: {fingerprint}"),
    }
}
/// Invite Windows Hello.
pub fn why_store_passphrase() -> &'static str {
    t("Enregistrer la passphrase de la nouvelle clé", "Save the new key's passphrase")
}
pub fn passphrase_not_saved() -> &'static str {
    t(" Passphrase NON enregistrée (vérification refusée).", " Passphrase NOT saved (verification refused).")
}
pub fn session_not_modified(e: &str) -> String {
    match lang() {
        Lang::Fr => format!(" Session non modifiée : {e}"),
        Lang::EnUs => format!(" Session not modified: {e}"),
    }
}
pub fn key_generated() -> &'static str {
    t("Clé générée", "Key generated")
}
pub fn pick_public_key() -> &'static str {
    t("Choisir la clé publique (.pub, ssh-ed25519)", "Choose the public key (.pub, ssh-ed25519)")
}
pub fn public_key_refused() -> &'static str {
    t("Clé publique refusée", "Public key rejected")
}
pub fn install_title(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Installer la clé sur « {alias} » ?"),
        Lang::EnUs => format!("Install the key on “{alias}”?"),
    }
}
pub fn install_text() -> &'static str {
    t(
        "La clé est ajoutée à ~/.ssh/authorized_keys du serveur (dossier 700, fichier 600, \
         aucun doublon), par la session déjà authentifiée.",
        "The key is added to the server's ~/.ssh/authorized_keys (folder 700, file 600, \
         no duplicates), through the already authenticated session.",
    )
}
pub fn fingerprint(fp: &str) -> String {
    match lang() {
        Lang::Fr => format!("Empreinte : {fp}"),
        Lang::EnUs => format!("Fingerprint: {fp}"),
    }
}
pub fn install() -> &'static str {
    t("Installer", "Install")
}
pub fn installing(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Installation de la clé sur « {alias} »…"),
        Lang::EnUs => format!("Installing the key on “{alias}”…"),
    }
}
pub fn installed(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Clé installée sur « {alias} »."),
        Lang::EnUs => format!("Key installed on “{alias}”."),
    }
}
/// `code` : code de sortie déjà mis en forme (`Some(1)`…).
pub fn install_code(alias: &str, code: &str, first: &str) -> String {
    match lang() {
        Lang::Fr => format!("Installation sur « {alias} » : code {code} {first}"),
        Lang::EnUs => format!("Installation on “{alias}”: code {code} {first}"),
    }
}
pub fn install_error(alias: &str, e: &str) -> String {
    match lang() {
        Lang::Fr => format!("Installation sur « {alias} » : {e}"),
        Lang::EnUs => format!("Installation on “{alias}”: {e}"),
    }
}
pub fn no_source() -> &'static str {
    t("aucune source", "no source")
}
pub fn ssh_folder() -> &'static str {
    t("Dossier ssh", "ssh folder")
}
pub fn sessions(list: &str) -> String {
    match lang() {
        Lang::Fr => format!("Sessions : {list}"),
        Lang::EnUs => format!("Sessions: {list}"),
    }
}
pub fn ignored_files(n: usize) -> String {
    match lang() {
        Lang::Fr => format!(
            "Hôtes connus : {n} {} (absent, non ordinaire, réseau ou au-delà de 16).",
            fr(n64(n), "fichier de session ignoré", "fichiers de session ignorés")
        ),
        Lang::EnUs => format!(
            "Known hosts: {n} session {} ignored (missing, not a regular file, network or beyond 16).",
            plural(Lang::EnUs, n64(n), "file", "files")
        ),
    }
}
pub fn known_hosts() -> &'static str {
    t("Hôtes connus", "Known hosts")
}
pub fn hashed_name() -> &'static str {
    t("(nom haché)", "(hashed name)")
}
pub fn entry_detail(marker: &str, line: usize, key_type: &str, fingerprint: &str) -> String {
    match lang() {
        Lang::Fr => format!("{marker}ligne {line} · {key_type} · {fingerprint}"),
        Lang::EnUs => format!("{marker}line {line} · {key_type} · {fingerprint}"),
    }
}
pub fn info(path: &str, total: usize, protected: usize) -> String {
    match lang() {
        Lang::Fr => format!(
            "{path} — {total} {}, dont {protected} {} (@revoked, @cert-authority). Suppression : sauvegarde \
             .bak-* puis réécriture atomique, autres lignes inchangées.",
            fr(n64(total), "entrée", "entrées"),
            fr(n64(protected), "protégée", "protégées"),
        ),
        Lang::EnUs => format!(
            "{path} — {total} {}, {protected} protected (@revoked, @cert-authority). \
             Deletion: .bak-* backup then atomic rewrite, other lines unchanged.",
            plural(Lang::EnUs, n64(total), "entry", "entries")
        ),
    }
}
pub fn protected_entry() -> &'static str {
    t("Entrée protégée", "Protected entry")
}
pub fn protected_text(marker: &str) -> String {
    match lang() {
        Lang::Fr => format!("Les lignes {marker} ne sont pas supprimables ici."),
        Lang::EnUs => format!("{marker} lines cannot be deleted here."),
    }
}
pub fn remove_only(host: &str) -> String {
    match lang() {
        Lang::Fr => format!("Retirer seulement « {host} »"),
        Lang::EnUs => format!("Remove only “{host}”"),
    }
}
pub fn delete_whole_line() -> &'static str {
    t("Supprimer TOUTE la ligne", "Delete the ENTIRE line")
}
pub fn delete_title() -> &'static str {
    t("Supprimer cette entrée de known_hosts ?", "Delete this known_hosts entry?")
}
pub fn delete_multi_text(hosts: &str) -> String {
    match lang() {
        Lang::Fr => format!(
            "Cette ligne liste plusieurs hôtes ({hosts}). Retirer seulement un hôte garde les autres ; \
             supprimer la ligne entière les retire TOUS."
        ),
        Lang::EnUs => format!(
            "This line lists several hosts ({hosts}). Removing only one host keeps the others; \
             deleting the entire line removes them ALL."
        ),
    }
}
pub fn delete_single_text() -> &'static str {
    t(
        "Une sauvegarde known_hosts.bak-* est créée ; la prochaine connexion redemandera la clé.",
        "A known_hosts.bak-* backup is created; the next connection will ask for the key again.",
    )
}
pub fn host_removed(backup: &str) -> String {
    match lang() {
        Lang::Fr => format!("Hôte retiré (sauvegarde {backup})."),
        Lang::EnUs => format!("Host removed (backup {backup})."),
    }
}
pub fn entry_deleted(backup: &str) -> String {
    match lang() {
        Lang::Fr => format!("Entrée supprimée (sauvegarde {backup})."),
        Lang::EnUs => format!("Entry deleted (backup {backup})."),
    }
}
pub fn delete_failed() -> &'static str {
    t("Suppression impossible", "Could not delete")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_texts() {
        super::super::actions::tests::english(|| {
            assert_eq!(known_hosts(), "Known hosts");
            assert_eq!(entry_detail("", 3, "ssh-ed25519", "SHA256:x"), "line 3 · ssh-ed25519 · SHA256:x");
            assert!(info("p", 1, 0).starts_with("p — 1 entry, 0 protected"));
            assert!(install_text().contains("(folder 700, file 600, no duplicates)"));
        });
        assert!(install_text().contains("fichier 600, aucun doublon), par"));
        assert_eq!(key_created("k", "f"), "Clé « k » créée. Empreinte : f");
    }
}
