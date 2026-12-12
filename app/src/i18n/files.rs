//! Textes de la zone « files » (V5.2 D : une fonction par texte, français et anglais).
//!
//! Singulier ou pluriel exact dans les deux langues (7.1.1 : plus aucune forme
//! « élément(s) » ; français : `super::fr`, anglais : `plural`).

#[allow(unused_imports)]
use super::{fr, lang, t, Lang};
use sshclient_core::display::plural;

/// Pluriel anglais (1 seulement au singulier).
fn en<'a>(n: u64, one: &'a str, many: &'a str) -> &'a str {
    plural(Lang::EnUs, n, one, many)
}

fn u(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

// --- Lignes et file de transferts ---

pub fn non_utf8_name(name: &str) -> String {
    match lang() {
        Lang::Fr => format!("{name}  (nom non UTF-8 : opérations impossibles)"),
        Lang::EnUs => format!("{name}  (non-UTF-8 name: operations unavailable)"),
    }
}
pub fn job_queued() -> &'static str {
    t("En attente", "Queued")
}
pub fn job_running(done: u64, total: u64) -> String {
    match lang() {
        Lang::Fr => format!("{done}/{total} {}", fr(total, "fichier", "fichiers")),
        Lang::EnUs => format!("{done}/{total} {}", en(total, "file", "files")),
    }
}
pub fn job_done_with_errors(n: u64) -> String {
    match lang() {
        Lang::Fr => format!("Terminé avec {n} {}", fr(n, "erreur", "erreurs")),
        Lang::EnUs => format!("Done with {n} {}", en(n, "error", "errors")),
    }
}
pub fn job_done() -> &'static str {
    t("Terminé", "Done")
}
pub fn job_done_with_warnings(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("Terminé, {n} {}", fr(n, "avertissement", "avertissements")),
        Lang::EnUs => format!("Done, {n} {}", en(u(n), "warning", "warnings")),
    }
}
pub fn job_skipped() -> &'static str {
    t("Ignoré", "Skipped")
}
pub fn job_cancelled() -> &'static str {
    t("Annulé", "Canceled")
}
/// « Erreur : … » (état d'un transfert, panneau en erreur).
pub fn error(m: &str) -> String {
    match lang() {
        Lang::Fr => format!("Erreur : {m}"),
        Lang::EnUs => format!("Error: {m}"),
    }
}
/// Durée restante en secondes.
pub fn seconds(s: u64) -> String {
    match lang() {
        Lang::Fr => format!("{s} s"),
        Lang::EnUs => format!("{s} s"),
    }
}
/// « nom : raison » (échecs d'un job, éléments refusés au dépôt).
pub fn name_reason(name: &str, reason: &str) -> String {
    match lang() {
        Lang::Fr => format!("{name} : {reason}"),
        Lang::EnUs => format!("{name}: {reason}"),
    }
}
pub fn and_more(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("… et {n} {}", fr(n, "autre", "autres")),
        Lang::EnUs => format!("… and {n} more"),
    }
}
pub fn failures_capped(max: usize) -> String {
    match lang() {
        Lang::Fr => {
            format!("(au-delà de {max} échecs, ils sont comptés mais ne peuvent pas être relancés un par un)")
        }
        Lang::EnUs => format!("(beyond {max} failures, they are counted but cannot be retried one by one)"),
    }
}
pub fn queue_none() -> &'static str {
    t("aucun", "none")
}
pub fn queue_summary(running: usize, queued: usize) -> String {
    match lang() {
        Lang::Fr => format!("{running} en cours, {queued} en attente"),
        Lang::EnUs => format!("{running} running, {queued} queued"),
    }
}
pub fn queue_failed(n: usize) -> String {
    match lang() {
        Lang::Fr => format!(", {n} en erreur"),
        Lang::EnUs => format!(", {n} failed"),
    }
}
pub fn failures_title() -> &'static str {
    t("Fichiers en échec", "Failed files")
}
pub fn files_retried(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("{n} {}", fr(n, "fichier relancé.", "fichiers relancés.")),
        Lang::EnUs => format!("{n} {} retried.", en(u(n), "file", "files")),
    }
}
pub fn transfer_queue_title() -> &'static str {
    t("File de transferts", "Transfer queue")
}

// --- Ouverture et listes ---

pub fn opening_sftp() -> &'static str {
    t("Ouverture SFTP…", "Opening SFTP…")
}
pub fn sftp_failed(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("SFTP impossible : {e}"),
        Lang::EnUs => format!("SFTP unavailable: {e}"),
    }
}
pub fn sftp_not_connected() -> &'static str {
    t("SFTP non connecté", "SFTP not connected")
}
pub fn sftp_not_connected_dot() -> &'static str {
    t("SFTP non connecté.", "SFTP not connected.")
}
pub fn listing_progress(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("{n} {}…", fr(n, "entrée", "entrées")),
        Lang::EnUs => format!("{n} {}…", en(u(n), "entry", "entries")),
    }
}
pub fn items(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("{n} {}", fr(n, "élément", "éléments")),
        Lang::EnUs => format!("{n} {}", en(u(n), "item", "items")),
    }
}
pub fn items_with_rejected(n: usize, rejected: usize) -> String {
    match lang() {
        Lang::Fr => format!(
            "{n} {} ; {rejected} {}",
            fr(n, "élément", "éléments"),
            fr(rejected, "nom invalide ignoré", "noms invalides ignorés")
        ),
        Lang::EnUs => format!(
            "{n} {}; {rejected} invalid {} ignored",
            en(u(n), "item", "items"),
            en(u(rejected), "name", "names")
        ),
    }
}
pub fn non_utf8_skipped() -> &'static str {
    t(
        "Nom non UTF-8 : opérations impossibles (élément écarté).",
        "Non-UTF-8 name: operations unavailable (item skipped).",
    )
}
pub fn file_hint() -> &'static str {
    t("Fichier : F5 pour le copier vers l'autre panneau.", "File: press F5 to copy it to the other pane.")
}

// --- Conflits ---

pub fn conflict_title(name: &str) -> String {
    match lang() {
        Lang::Fr => format!("« {name} » existe déjà"),
        Lang::EnUs => format!("“{name}” already exists"),
    }
}
pub fn conflict_question() -> &'static str {
    t("Que faire ?", "What do you want to do?")
}
pub fn conflict_apply_all() -> &'static str {
    t("Pour tous les conflits de cette file", "For all conflicts in this queue")
}
/// Détail d'un conflit : tailles en octets bruts, dates déjà mises en forme.
pub fn conflict_detail(
    src_size: u64,
    src_time: &str,
    dst_size: Option<u64>,
    dst_time: &str,
    part_size: Option<u64>,
) -> String {
    match lang() {
        Lang::Fr => format!(
            "Source      : {src_size} octets — {src_time}\nDestination : {} — {dst_time}{}",
            dst_size.map(|s| format!("{s} octets")).unwrap_or_else(|| "(absente)".into()),
            part_size.map(|p| format!("\nFichier partiel (.part) : {p} octets")).unwrap_or_default()
        ),
        Lang::EnUs => format!(
            "Source:      {src_size} {} — {src_time}\nDestination: {} — {dst_time}{}",
            en(src_size, "byte", "bytes"),
            dst_size.map(|s| format!("{s} {}", en(s, "byte", "bytes"))).unwrap_or_else(|| "(missing)".into()),
            part_size
                .map(|p| format!("\nPartial file (.part): {p} {}", en(p, "byte", "bytes")))
                .unwrap_or_default()
        ),
    }
}
pub fn overwrite() -> &'static str {
    t("Écraser", "Overwrite")
}
pub fn rename() -> &'static str {
    t("Renommer", "Rename")
}
pub fn resume() -> &'static str {
    t("Reprendre", "Resume")
}
pub fn skip() -> &'static str {
    t("Ignorer", "Skip")
}

// --- Copier / déplacer ---

pub fn copy_impossible() -> &'static str {
    t("Copie impossible", "Could not copy")
}
pub fn choose_local_folder() -> &'static str {
    t(
        "Choisissez un dossier local (pas la liste des lecteurs).",
        "Choose a local folder (not the drive list).",
    )
}
/// Verbe du dialogue et de son bouton : « Déplacer » ou « Copier ».
pub fn transfer_verb(mv: bool) -> &'static str {
    if mv {
        t("Déplacer", "Move")
    } else {
        t("Copier", "Copy")
    }
}
pub fn renamed_detail(list: &str) -> String {
    match lang() {
        Lang::Fr => format!("Renommés (noms interdits sous Windows) :\n{list}\n"),
        Lang::EnUs => format!("Renamed (names not allowed on Windows):\n{list}\n"),
    }
}
pub fn refused_detail(list: &str) -> String {
    match lang() {
        Lang::Fr => format!("Refusés (noms dangereux) :\n{list}\n"),
        Lang::EnUs => format!("Refused (dangerous names):\n{list}\n"),
    }
}
pub fn nothing_to_transfer() -> &'static str {
    t("Rien à transférer", "Nothing to transfer")
}
pub fn transfer_question(mv: bool, n: usize, dest: &str) -> String {
    let verb = transfer_verb(mv);
    match lang() {
        Lang::Fr => format!("{verb} {n} {} vers « {dest} » ?", fr(n, "élément", "éléments")),
        Lang::EnUs => format!("{verb} {n} {} to “{dest}”?", en(u(n), "item", "items")),
    }
}
pub fn move_note() -> &'static str {
    t(
        "Les sources ne sont supprimées qu'après un transfert réussi.",
        "Sources are deleted only after a successful transfer.",
    )
}
// --- 7.1.1 : presse-papiers interne (Copier, Couper, Coller) ---

pub fn clip_copied(n: usize) -> String {
    match lang() {
        Lang::Fr => {
            format!("{n} {}, à coller dans l'autre panneau.", fr(n, "élément copié", "éléments copiés"))
        }
        Lang::EnUs => format!("{n} {} copied, to paste in the other pane.", en(u(n), "item", "items")),
    }
}
pub fn clip_cut(n: usize) -> String {
    match lang() {
        Lang::Fr => format!(
            "{n} {}, à coller dans un autre dossier ou dans l'autre panneau.",
            fr(n, "élément coupé", "éléments coupés")
        ),
        Lang::EnUs => {
            format!("{n} {} cut, to paste in another folder or in the other pane.", en(u(n), "item", "items"))
        }
    }
}
pub fn clip_empty() -> &'static str {
    t(
        "Rien à coller : copiez ou coupez d'abord des éléments de la vue Fichiers.",
        "Nothing to paste: first copy or cut items in the Files view.",
    )
}
pub fn clip_too_many(max: usize) -> String {
    match lang() {
        Lang::Fr => format!("Plus de {max} éléments : rien n'est retenu."),
        Lang::EnUs => format!("More than {max} items: nothing is kept."),
    }
}
pub fn paste_same_folder() -> &'static str {
    t("Déjà dans ce dossier : rien à déplacer.", "Already in this folder: nothing to move.")
}
pub fn copy_same_side_title() -> &'static str {
    t("Copie dans le même panneau impossible", "Cannot copy within the same pane")
}
pub fn copy_same_side_text() -> &'static str {
    t(
        "Collez dans l'autre panneau, ou utilisez Couper pour déplacer dans ce panneau.",
        "Paste in the other pane, or use Cut to move within this pane.",
    )
}
pub fn move_here_title() -> &'static str {
    t("Déplacer dans ce panneau", "Move within this pane")
}
pub fn move_here_note() -> &'static str {
    t("Aucun élément existant n'est remplacé.", "No existing item is replaced.")
}
pub fn move_into_itself(name: &str) -> String {
    match lang() {
        Lang::Fr => format!("« {name} » ne peut pas être déplacé dans lui-même."),
        Lang::EnUs => format!("“{name}” cannot be moved into itself."),
    }
}
pub fn moved_here(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("{n} {}", fr(n, "élément déplacé.", "éléments déplacés.")),
        Lang::EnUs => format!("{n} {} moved.", en(u(n), "item", "items")),
    }
}
pub fn transfer_title(mv: bool) -> String {
    let verb = transfer_verb(mv);
    match lang() {
        Lang::Fr => format!("{verb} vers l'autre panneau"),
        Lang::EnUs => format!("{verb} to the other pane"),
    }
}
pub fn transfers_added(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("{n} {} à la file.", fr(n, "transfert ajouté", "transferts ajoutés")),
        Lang::EnUs => format!("{n} {} added to the queue.", en(u(n), "transfer", "transfers")),
    }
}

// --- Dépôt depuis l'Explorateur ---

pub fn drop_refused_title() -> &'static str {
    t("Dépôt refusé", "Drop refused")
}
pub fn drop_too_many(max: usize) -> String {
    match lang() {
        Lang::Fr => format!(
            "Plus de {max} éléments déposés : rien n'est envoyé. Déposez le dossier parent plutôt que son contenu."
        ),
        Lang::EnUs => format!(
            "More than {max} items dropped: nothing is uploaded. Drop the parent folder instead of its contents."
        ),
    }
}
pub fn and_more_refused(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("… et {n} {}", fr(n, "autre refusé", "autres refusés")),
        Lang::EnUs => format!("… and {n} more refused"),
    }
}
pub fn nothing_to_upload() -> &'static str {
    t("Rien à envoyer", "Nothing to upload")
}
pub fn upload_question(n: usize, dir: &str, alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Envoyer {n} {} vers « {dir} » sur « {alias} » ?", fr(n, "élément", "éléments")),
        Lang::EnUs => format!("Upload {n} {} to “{dir}” on “{alias}”?", en(u(n), "item", "items")),
    }
}
pub fn upload_refused(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("{n} {}, voir le détail.", fr(n, "élément refusé", "éléments refusés")),
        Lang::EnUs => format!("{n} {} refused, see details.", en(u(n), "item", "items")),
    }
}
pub fn upload_title() -> &'static str {
    t("Envoyer vers le serveur", "Upload to the server")
}
pub fn upload() -> &'static str {
    t("Envoyer", "Upload")
}
pub fn uploads_added(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("{n} {} à la file.", fr(n, "envoi ajouté", "envois ajoutés")),
        Lang::EnUs => format!("{n} {} added to the queue.", en(u(n), "upload", "uploads")),
    }
}
pub fn drop_nothing_sent() -> &'static str {
    t(
        "Vue Fichiers fermée ou SFTP déconnecté : rien n'est envoyé.",
        "Files view closed or SFTP disconnected: nothing is uploaded.",
    )
}

// --- Dossier, renommage, suppression ---

pub fn mkdir_title() -> &'static str {
    t("Nouveau dossier", "New folder")
}
pub fn in_dir(dir: &str) -> String {
    match lang() {
        Lang::Fr => format!("Dans « {dir} »"),
        Lang::EnUs => format!("In “{dir}”"),
    }
}
pub fn folder_name() -> &'static str {
    t("Nom du dossier", "Folder name")
}
pub fn create() -> &'static str {
    t("Créer", "Create")
}
pub fn new_name() -> &'static str {
    t("Nouveau nom", "New name")
}
pub fn op_failed_title() -> &'static str {
    t("Opération impossible", "Operation failed")
}
pub fn counting_delete() -> &'static str {
    t("Comptage des éléments à supprimer…", "Counting items to delete…")
}
pub fn delete_failed_title() -> &'static str {
    t("Suppression impossible", "Could not delete")
}
pub fn delete_title(n: u64) -> String {
    match lang() {
        Lang::Fr => format!("Supprimer {n} {} ?", fr(n, "élément", "éléments")),
        Lang::EnUs => format!("Delete {n} {}?", en(n, "item", "items")),
    }
}
pub fn delete_text(files: u64, dirs: u64, links: u64) -> String {
    match lang() {
        Lang::Fr => format!(
            "{files} {}, {dirs} {}, {links} {} (les liens ne sont jamais suivis).\nCette action est définitive.",
            fr(files, "fichier", "fichiers"),
            fr(dirs, "dossier", "dossiers"),
            fr(links, "lien symbolique", "liens symboliques")
        ),
        Lang::EnUs => format!(
            "{files} {}, {dirs} {}, {links} {} (links are never followed).\nThis action cannot be undone.",
            en(files, "file", "files"),
            en(dirs, "folder", "folders"),
            en(links, "symbolic link", "symbolic links")
        ),
    }
}
pub fn deleting_title() -> &'static str {
    t("Suppression en cours…", "Deleting…")
}
pub fn deleting_text() -> &'static str {
    t(
        "Vous pouvez annuler : les éléments déjà supprimés le restent.",
        "You can cancel: items already deleted stay deleted.",
    )
}
pub fn delete_interrupted_title() -> &'static str {
    t("Suppression interrompue", "Deletion interrupted")
}

// --- Propriétés ---

pub fn kind_dir() -> &'static str {
    t("dossier", "folder")
}
pub fn kind_file() -> &'static str {
    t("fichier", "file")
}
pub fn kind_symlink() -> &'static str {
    t("lien symbolique", "symbolic link")
}
pub fn kind_other() -> &'static str {
    t("autre", "other")
}
pub fn props_info(kind: &str, size: &str, modified: &str, perms: &str) -> String {
    match lang() {
        Lang::Fr => format!("Type : {kind}\nTaille : {size}\nModifié : {modified}\nDroits : {perms}"),
        Lang::EnUs => format!("Type: {kind}\nSize: {size}\nModified: {modified}\nPermissions: {perms}"),
    }
}
pub fn props_title(name: &str) -> String {
    match lang() {
        Lang::Fr => format!("Propriétés de « {name} »"),
        Lang::EnUs => format!("Properties of “{name}”"),
    }
}

// --- Fermeture ---

pub fn quit_title() -> &'static str {
    t("Quitter Sentier ?", "Exit Sentier?")
}
pub fn quit() -> &'static str {
    t("Quitter", "Exit")
}
/// Transferts actifs annulés à la fermeture (fenêtre ou onglet).
pub fn transfers_will_cancel(n: usize) -> String {
    match lang() {
        Lang::Fr => format!(
            "{n} {} (aucun fichier final tronqué).",
            fr(n, "transfert en cours sera annulé", "transferts en cours seront annulés")
        ),
        Lang::EnUs => format!(
            "{n} {} in progress will be canceled (no final file is truncated).",
            en(u(n), "transfer", "transfers")
        ),
    }
}
