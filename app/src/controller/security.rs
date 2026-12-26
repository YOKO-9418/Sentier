//! V6.1 : onglet « Sécurité » des Réglages : collecte des entrées du bilan,
//! puis score par la fonction PURE `core::security::score`.
//!
//! Le calcul n'a lieu QU'À la construction de la page Sécurité (ouverture de
//! l'onglet, ou des Réglages sur cet onglet) et sur « Recalculer » : aucun
//! minuteur, aucune tâche de fond permanente, aucun accès réseau. La collecte
//! (résolution des sessions, en-têtes des clés, DACL, coffre) se fait hors du
//! fil de l'interface ; un résultat arrivé après la fermeture des Réglages, un
//! changement d'onglet ou un verrouillage est jeté (génération). Résultats
//! vidés en quittant l'onglet, à la fermeture des Réglages et au verrouillage.
//! Seules les clés RÉFÉRENCÉES par les sessions sont lues (en-tête seul) ;
//! rien n'est écrit, rien n'est journalisé ; à l'écran : noms de fichiers
//! seulement (jamais de chemin complet).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};
use sshclient_core::keyboards;
use sshclient_core::limits::{MAX_SECURITY_KEYS, MAX_SECURITY_SESSIONS};
use sshclient_core::security::{
    self, HostKeyMode, KeyState, SecurityInputs, SecurityReport, SocksFacts, Status,
};
use sshclient_core::ssh_config::{resolve, StrictHostKeyChecking};
use sshclient_core::tunnel::TunnelKind;

use super::{App, Ctx};
use crate::prefs_tabs::{TAB_SECURITY, TAB_SHORTCUTS, TAB_SSH_CONNECTION};

/// Noms de fichiers cités au plus dans une explication.
const MAX_NAMES_SHOWN: usize = 5;
/// Nom de fichier affiché (nettoyé, borné).
const MAX_NAME_BYTES: usize = 64;

/// État de l'onglet (fil de l'interface).
#[derive(Debug, Default)]
pub struct SecurityState {
    /// Génération du calcul demandé (les résultats périmés sont jetés).
    pub gen: u64,
    /// Nombre de calculs lancés depuis le démarrage (preuve « aucun calcul
    /// hors de l'onglet », tests).
    pub runs: u64,
}

/// Résultat de la collecte et du calcul.
pub struct Outcome {
    pub report: SecurityReport,
    /// Clés sans phrase secrète, fichiers trop ouverts (noms nettoyés).
    pub unprotected: Vec<String>,
    pub open_files: Vec<String>,
}

fn display_name(p: &Path) -> String {
    let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    sshclient_core::sanitize::clean_display(&n, MAX_NAME_BYTES)
}

fn names(list: &[String]) -> String {
    let mut s = list.iter().take(MAX_NAMES_SHOWN).cloned().collect::<Vec<_>>().join(", ");
    if list.len() > MAX_NAMES_SHOWN {
        s.push_str(", …");
    }
    s
}

/// Clé de dédoublonnage d'un chemin (casse et séparateurs ignorés, comme le coffre).
fn dedup_key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// Collecte (hors du fil de l'interface) puis calcul pur.
fn collect(
    ctx: &Ctx,
    aliases: &[String],
    socks: SocksFacts,
    autolock_min: u32,
    hello: (bool, u32),
) -> Outcome {
    let rc = super::sessions::resolve_ctx(ctx);
    let mut host_keys = Vec::new();
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut defaults: Option<Vec<PathBuf>> = None;
    for alias in aliases.iter().take(MAX_SECURITY_SESSIONS) {
        let Ok(r) = resolve(&rc, alias) else { continue };
        host_keys.push(if r.strict_host_key_checking == Some(StrictHostKeyChecking::Yes) {
            HostKeyMode::Strict
        } else {
            HostKeyMode::AskFirst
        });
        // Sans IdentityFile : les clés par défaut du dossier ssh (3 noms fixes),
        // celles que la connexion essaierait ; jamais de balayage du dossier.
        let files = if r.identity_files.is_empty() {
            defaults.get_or_insert_with(|| sshclient_core::keys::default_identity_files(&ctx.ssh_dir)).clone()
        } else {
            r.identity_files
        };
        for f in files {
            if seen.insert(dedup_key(&f)) {
                paths.push(f);
            }
        }
    }
    let over = paths.len().saturating_sub(MAX_SECURITY_KEYS);
    paths.truncate(MAX_SECURITY_KEYS);
    let keys: Vec<(PathBuf, KeyState)> =
        paths.into_iter().map(|p| (p.clone(), sshclient_core::keyinfo::inspect(&p))).collect();
    let unprotected: Vec<String> = keys
        .iter()
        .filter(|(_, k)| matches!(k, KeyState::Read { encrypted: false, .. }))
        .map(|(p, _)| display_name(p))
        .collect();
    // Permissions : clés lues (fichiers ordinaires) + coffre + réglages.
    let mut perm_files: Vec<PathBuf> =
        keys.iter().filter(|(_, k)| matches!(k, KeyState::Read { .. })).map(|(p, _)| p.clone()).collect();
    for name in [crate::datafiles::SECRETS, crate::datafiles::SETTINGS] {
        let p = ctx.data_dir.join(name);
        if std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_file()) {
            perm_files.push(p);
        }
    }
    let sid = sshclient_platform::secfile::current_user_sid().ok();
    let perms: Vec<(PathBuf, Option<bool>)> = perm_files
        .into_iter()
        .map(|p| {
            let v = sid.as_deref().and_then(|s| {
                let d = sshclient_platform::replace::owner_dacl_sddl(&p).ok()?;
                security::dacl_user_only(&d, s)
            });
            (p, v)
        })
        .collect();
    let open_files = perms.iter().filter(|(_, v)| *v == Some(false)).map(|(p, _)| display_name(p)).collect();
    let stored = ctx.vault.lock().unwrap_or_else(std::sync::PoisonError::into_inner).len();
    let inputs = SecurityInputs {
        keys: keys.iter().map(|(_, k)| *k).collect(),
        keys_over_limit: over,
        stored_passphrases: Some(stored),
        host_keys,
        // 7.1.1 : Windows Hello à la connexion, valeurs AFFICHÉES dans l'onglet.
        access_gate: Some(hello.0),
        hello_grace_min: Some(hello.1),
        // Fonctions sans réglage, toujours actives (inventaire V6.1 A.3).
        autolock_min: Some(autolock_min),
        socks: Some(socks),
        paste_guard: Some(true),
        minimal_journal: Some(true),
        file_perms: perms.iter().map(|(_, v)| *v).collect(),
    };
    Outcome { report: security::score(&inputs), unprotected, open_files }
}

impl App {
    /// Onglet des Réglages changé : résultats vidés en quittant « Protection
    /// locale » (bilan), « Connexion SSH » (noms négociés) ou « Raccourcis »
    /// (lignes, capture en cours), chacun à part.
    pub fn prefs_tab_changed(self: &Rc<Self>, tab: i32) {
        if tab != TAB_SECURITY {
            self.security_score_clear();
        }
        if tab != TAB_SSH_CONNECTION {
            self.ssh_conn_clear();
        }
        if tab != TAB_SHORTCUTS {
            self.shortcuts_page_leave();
        }
    }

    /// 7.1.5 : page « Disposition » construite : nom du clavier actif.
    pub fn keyboard_open(self: &Rc<Self>) {
        let id = sshclient_platform::keyboard::layout_id();
        let name = id.map_or_else(|| crate::i18n::app::keyboard_unknown().into(), |i| keyboards::name(&i));
        self.ui.set_prefs_keyboard(name.into());
    }

    /// 7.1.3 : page « Connexion SSH » construite : instantané des noms négociés
    /// de la session de l'onglet actif (connexion vivante), nettoyés par `core`
    /// (`KexNames`) ; rien d'autre n'est lu (jamais le secret partagé).
    pub fn ssh_conn_open(self: &Rc<Self>) {
        if !self.ui.get_prefs_visible()
            || self.ui.get_prefs_tab() != TAB_SSH_CONNECTION
            || !self.ui.get_unlocked()
        {
            return;
        }
        let found = {
            let st = self.st.borrow();
            App::active_live_conn(&st).and_then(|(alias, c)| {
                let n = c.negotiated()?;
                let alias = sshclient_core::sanitize::clean_display(
                    alias,
                    sshclient_core::limits::MAX_PATH_DISPLAY_BYTES,
                );
                Some((alias, n, c.post_quantum()))
            })
        };
        let Some((alias, n, pq)) = found else {
            self.ssh_conn_clear();
            return;
        };
        self.ui.set_prefs_conn_alias(alias.into());
        self.ui.set_prefs_conn_mac(n.integrity().unwrap_or_default().into());
        self.ui.set_prefs_conn_kex(n.kex.into());
        self.ui.set_prefs_conn_host_key(n.host_key.into());
        self.ui.set_prefs_conn_cipher(n.cipher.into());
        self.ui.set_prefs_conn_pq(pq);
        self.ui.set_prefs_conn_has(true);
    }

    /// 7.1.3 : onglet « Connexion SSH » vidé (quitté, Réglages fermés, verrouillage).
    pub fn ssh_conn_clear(&self) {
        self.ui.set_prefs_conn_has(false);
        self.ui.set_prefs_conn_pq(false);
        self.ui.set_prefs_conn_alias(SharedString::default());
        self.ui.set_prefs_conn_kex(SharedString::default());
        self.ui.set_prefs_conn_host_key(SharedString::default());
        self.ui.set_prefs_conn_cipher(SharedString::default());
        self.ui.set_prefs_conn_mac(SharedString::default());
    }

    /// Page Sécurité construite, ou « Recalculer » : lance UN calcul (le
    /// précédent, s'il est en cours, sera ignoré).
    pub fn security_open(self: &Rc<Self>) {
        if !self.ui.get_prefs_visible()
            || self.ui.get_prefs_tab() != TAB_SECURITY
            || !self.ui.get_unlocked()
            || !self.can_run_background()
        {
            return;
        }
        let (gen, aliases, socks) = {
            let mut st = self.st.borrow_mut();
            st.security.gen = st.security.gen.wrapping_add(1);
            st.security.runs = st.security.runs.wrapping_add(1);
            let aliases: Vec<String> = st.sessions.iter().map(|s| s.alias.clone()).collect();
            let socks_list = st.tun.list.list.iter().filter(|t| t.kind == TunnelKind::Socks);
            let total = socks_list.clone().count();
            let without_auth = socks_list.filter(|t| !t.auth).count();
            (st.security.gen, aliases, SocksFacts { total, without_auth })
        };
        // Valeur AFFICHÉE dans l'onglet (bornée comme à « Appliquer »).
        let autolock =
            crate::settings::Prefs::from_ui(14, 2000, 2, 0, self.ui.get_prefs_autolock()).autolock_min;
        let hello = (
            self.ui.get_prefs_hello_each(),
            sshclient_core::limits::hello_grace_min(i64::from(self.ui.get_prefs_hello_grace())),
        );
        self.ui.set_prefs_sec_busy(true);
        self.ui.set_prefs_sec_summary(crate::i18n::security::computing().into());
        let ctx = self.ctx.clone();
        self.blocking(
            move || collect(&ctx, &aliases, socks, autolock, hello),
            move |app, outcome| app.security_show(gen, &outcome),
        );
    }

    fn security_show(self: &Rc<Self>, gen: u64, o: &Outcome) {
        if self.st.borrow().security.gen != gen
            || !self.ui.get_prefs_visible()
            || self.ui.get_prefs_tab() != TAB_SECURITY
            || !self.ui.get_unlocked()
        {
            return;
        }
        use crate::i18n::security as tx;
        let r = &o.report;
        self.ui.set_prefs_sec_busy(false);
        self.ui.set_prefs_sec_has_score(r.score.is_some());
        self.ui.set_prefs_sec_score(r.score.map_or(0, i32::from));
        self.ui.set_prefs_sec_level(r.level.map(tx::level).unwrap_or_default().into());
        self.ui.set_prefs_sec_level_kind(match r.level {
            None | Some(security::Level::Weak) => 0,
            Some(security::Level::Medium) => 1,
            Some(security::Level::Good) => 2,
            Some(security::Level::VeryGood) => 3,
        });
        self.ui.set_prefs_sec_cap(if r.cap.is_some() { tx::cap().into() } else { SharedString::default() });
        let not_evaluated = r.findings.iter().filter(|f| matches!(f.status, Status::NotEvaluated(_))).count();
        let evaluated_points: u32 = r
            .findings
            .iter()
            .filter(|f| !matches!(f.status, Status::NotEvaluated(_)))
            .map(|f| f.weight)
            .sum();
        let summary = if r.score.is_some() {
            tx::summary(evaluated_points, not_evaluated)
        } else {
            tx::not_evaluable().to_owned()
        };
        self.ui.set_prefs_sec_summary(summary.into());
        let rows: Vec<crate::ui::SecFinding> = r
            .findings
            .iter()
            .map(|f| {
                let listed = match f.criterion {
                    security::Criterion::KeyPassphrase => names(&o.unprotected),
                    security::Criterion::FilePermissions => names(&o.open_files),
                    _ => String::new(),
                };
                crate::ui::SecFinding {
                    title: tx::title(f.criterion).into(),
                    state: tx::state(f.status).into(),
                    kind: match f.status {
                        Status::Ok => 0,
                        Status::Improve => 1,
                        Status::NotEvaluated(_) => 2,
                    },
                    points: tx::points(f).into(),
                    detail: tx::detail(f, &listed).into(),
                    fix: if f.criterion == security::Criterion::AutoLock && f.status == Status::Improve {
                        "autolock".into()
                    } else {
                        SharedString::default()
                    },
                }
            })
            .collect();
        // 7.1.2 : compte Windows sans mot de passe : conseil permanent en tête
        // (hors score : le calcul pur `core::security::score` est inchangé).
        let blank = self.st.borrow().blank_account;
        let rows = match blank {
            Some(hello_possible) => {
                let row = crate::ui::SecFinding {
                    title: crate::i18n::lock::blank_account_title().into(),
                    state: tx::state(Status::Improve).into(),
                    kind: 1,
                    points: tx::blank_account_points().into(),
                    detail: crate::i18n::lock::blank_account_advice(hello_possible).into(),
                    fix: SharedString::default(),
                };
                std::iter::once(row).chain(rows).collect()
            }
            None => rows,
        };
        self.ui.set_prefs_sec_findings(ModelRc::new(VecModel::from(rows)));
    }

    /// Bilan et onglet « Connexion SSH » vidés (Réglages fermés, verrouillage).
    pub fn security_clear(&self) {
        self.security_score_clear();
        self.ssh_conn_clear();
    }

    /// Résultats du bilan vidés (et calcul en cours ignoré) : onglet quitté,
    /// Réglages fermés, verrouillage.
    fn security_score_clear(&self) {
        {
            let mut st = self.st.borrow_mut();
            st.security.gen = st.security.gen.wrapping_add(1);
        }
        self.ui.set_prefs_sec_busy(false);
        self.ui.set_prefs_sec_has_score(false);
        self.ui.set_prefs_sec_score(0);
        self.ui.set_prefs_sec_level(SharedString::default());
        self.ui.set_prefs_sec_level_kind(0);
        self.ui.set_prefs_sec_cap(SharedString::default());
        self.ui.set_prefs_sec_summary(SharedString::default());
        self.ui.set_prefs_sec_findings(ModelRc::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v61_names_bounded_and_cleaned() {
        let list: Vec<String> = (0..8).map(|i| format!("id_{i}")).collect();
        assert_eq!(names(&list), "id_0, id_1, id_2, id_3, id_4, …");
        assert_eq!(names(&list[..2]), "id_0, id_1");
        assert_eq!(names(&[]), "");
        let n = display_name(Path::new("C:\\Users\\x\\.ssh\\id\u{202e}\u{7}abc"));
        assert!(!n.contains('\u{202e}') && !n.contains('\u{7}') && !n.contains("Users"), "{n:?}");
        assert!(display_name(Path::new(&"a".repeat(500))).len() <= MAX_NAME_BYTES + 4);
        assert_eq!(dedup_key(Path::new("C:/A/Id")), dedup_key(Path::new("c:\\a\\id")));
    }
}
