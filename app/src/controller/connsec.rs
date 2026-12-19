//! 7.1.3 : onglet « Connexion SSH » des Réglages (section « Sécurité ») et
//! détail ouvert d'un clic sur l'indicateur de la barre d'état. Noms publics
//! seulement (algorithmes, empreinte de la clé d'hôte, méthode) : aucun secret,
//! aucun chemin. Rien n'est calculé tant que l'onglet n'est pas ouvert ; vidé
//! en quittant l'onglet, à la fermeture des Réglages et au verrouillage.

use std::rc::Rc;
use std::sync::Arc;

use slint::{ModelRc, SharedString, VecModel};
use sshclient_core::limits::MAX_ALIAS_DISPLAY_BYTES;
use sshclient_core::sanitize::clean_display;
use sshclient_core::ssh::algos::{
    compare, compare_auth, is_aead, trait_of, AuthKind, ConnInfo, Family, Trait,
};
use sshclient_core::ssh::Connection;

use super::dialogs::DialogSpec;
use super::App;
use crate::i18n::connsec as tx;
use crate::prefs_tabs::TAB_CONNECTION;
use crate::ui::ConnGroup;

/// Couleur d'une carte : sûr, à noter (classique, secret envoyé), aucun.
const KIND_OK: i32 = 0;
const KIND_WARN: i32 = 1;
const KIND_NONE: i32 = 2;

/// Carte de l'onglet (forme Rust, sans Slint : testable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub used: String,
    pub note: String,
    pub kind: i32,
    pub others: String,
}

/// Lignes « nom — trait » des algorithmes acceptés NON utilisés.
fn others(f: Family, used: Option<&str>) -> Vec<String> {
    compare(f, used)
        .into_iter()
        .filter(|r| !r.used)
        .map(|r| tx::line(&r.name, tx::trait_label(r.trait_)))
        .collect()
}

fn with_header(header: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut s = String::from(header);
    for l in lines {
        s.push('\n');
        s.push_str(l);
    }
    s
}

/// Cartes de l'onglet : échange de clés, chiffrement et intégrité, clé d'hôte,
/// authentification, puis un résumé par saut ProxyJump. Sans session : listes
/// des algorithmes acceptés seules.
#[must_use]
pub fn groups(info: Option<&ConnInfo>) -> Vec<Group> {
    let n = info.and_then(|i| i.negotiated.as_ref());
    let none = || (tx::none_used().to_owned(), String::new(), KIND_NONE);

    let kex = n.map(|n| n.kex.as_str());
    let (used, note, kind) = kex.map_or_else(none, |k| {
        let t = trait_of(Family::Kex, k);
        (
            k.to_owned(),
            tx::trait_label(t).into(),
            if t == Trait::PostQuantumHybrid { KIND_OK } else { KIND_WARN },
        )
    });
    let mut out = vec![Group {
        title: tx::kex_title().into(),
        used,
        note,
        kind,
        others: with_header(tx::others_label(), &others(Family::Kex, kex)),
    }];

    let cipher = n.map(|n| n.cipher.as_str());
    let (used, note, kind) = n.map_or_else(none, |n| {
        let t = tx::trait_label(trait_of(Family::Cipher, &n.cipher));
        (
            n.cipher.clone(),
            format!("{t}\n{}", tx::integrity(is_aead(&n.cipher), &n.mac_c2s, &n.mac_s2c)),
            KIND_OK,
        )
    });
    let mac_used = n.filter(|n| !is_aead(&n.cipher)).map(|n| n.mac_c2s.as_str());
    let mut o = with_header(tx::others_label(), &others(Family::Cipher, cipher));
    let macs: Vec<String> = compare(Family::Mac, mac_used)
        .into_iter()
        .map(|r| {
            let l = tx::line(&r.name, tx::trait_label(r.trait_));
            if r.used {
                format!("{l} ({})", tx::used_label())
            } else {
                l
            }
        })
        .collect();
    let macs = with_header(tx::mac_label(), &macs);
    if !macs.is_empty() {
        if !o.is_empty() {
            o.push('\n');
        }
        o.push_str(&macs);
    }
    out.push(Group { title: tx::cipher_title().into(), used, note, kind, others: o });

    let hk = n.map(|n| n.host_key.as_str());
    let (used, note, kind) = match (hk, info) {
        (Some(h), Some(i)) => {
            let t = tx::trait_label(trait_of(Family::HostKey, h));
            let fp = tx::fingerprint(&i.host_key_fingerprint, tx::trust(i.host_key_trust));
            (h.to_owned(), format!("{t}\n{fp}"), KIND_OK)
        }
        _ => none(),
    };
    out.push(Group {
        title: tx::host_key_title().into(),
        used,
        note,
        kind,
        others: with_header(tx::others_label(), &others(Family::HostKey, hk)),
    });

    let auth_rows: Vec<(AuthKind, bool)> = info.map_or_else(
        || sshclient_core::ssh::algos::AUTH_ORDER.iter().map(|k| (*k, false)).collect(),
        |i| compare_auth(i.auth),
    );
    let (used, note, kind) = match info {
        Some(i) => (
            tx::auth_label(i.auth).into(),
            tx::auth_trait(i.auth).into(),
            if matches!(i.auth, AuthKind::KeyFile | AuthKind::Agent) { KIND_OK } else { KIND_WARN },
        ),
        None => none(),
    };
    let auth_others: Vec<String> = auth_rows
        .iter()
        .filter(|(_, u)| !u)
        .map(|(k, _)| tx::line(tx::auth_label(*k), tx::auth_trait(*k)))
        .collect();
    out.push(Group {
        title: tx::auth_title().into(),
        used,
        note,
        kind,
        others: with_header(tx::others_label(), &auth_others),
    });

    for (i, hop) in info.map(|i| i.hops.as_slice()).unwrap_or_default().iter().enumerate() {
        let (used, note, kind) = hop.negotiated.as_ref().map_or_else(none, |h| {
            let t = trait_of(Family::Kex, &h.kex);
            let c = tx::line(&h.cipher, tx::trait_label(trait_of(Family::Cipher, &h.cipher)));
            (
                h.kex.clone(),
                format!("{}\n{c}", tx::trait_label(t)),
                if t == Trait::PostQuantumHybrid { KIND_OK } else { KIND_WARN },
            )
        });
        let alias = clean_display(&hop.alias, MAX_ALIAS_DISPLAY_BYTES);
        out.push(Group { title: tx::hop_title(i + 1, &alias), used, note, kind, others: String::new() });
    }
    out
}

/// Texte du détail ouvert depuis la barre d'état (même contenu, sans les listes).
#[must_use]
pub fn detail_text(gs: &[Group]) -> String {
    let mut s = String::new();
    for g in gs {
        if !s.is_empty() {
            s.push_str("\n\n");
        }
        s.push_str(&g.title);
        s.push('\n');
        s.push_str(&tx::used_line(&g.used));
        for l in g.note.lines() {
            s.push('\n');
            s.push_str(l);
        }
    }
    s
}

impl App {
    /// Connexion VIVANTE de l'onglet actif (même règle que l'indicateur).
    pub(super) fn active_connection(&self) -> Option<Arc<Connection>> {
        let st = self.st.borrow();
        st.groups
            .get(st.active_group)
            .and_then(|g| g.active)
            .and_then(|id| st.tabs.iter().find(|t| t.id == id))
            .and_then(|t| st.conns.iter().find(|c| c.id == t.conn_id && c.is_live()))
            .and_then(|c| c.conn.clone())
    }

    /// Page « Connexion SSH » construite : remplie une fois (lecture des noms
    /// négociés en mémoire, sans réseau ni fichier).
    pub fn conn_sec_open(self: &Rc<Self>) {
        if !self.ui.get_prefs_visible()
            || self.ui.get_prefs_tab() != TAB_CONNECTION
            || !self.ui.get_unlocked()
        {
            return;
        }
        let info = self.active_connection().map(|c| c.info());
        let alias = info.as_ref().map(|i| clean_display(&i.alias, MAX_ALIAS_DISPLAY_BYTES));
        self.ui.set_prefs_conn_summary(
            tx::summary(alias.as_deref(), info.as_ref().and_then(|i| i.post_quantum)).into(),
        );
        let rows: Vec<ConnGroup> = groups(info.as_ref())
            .into_iter()
            .map(|g| ConnGroup {
                title: g.title.into(),
                used: g.used.into(),
                note: g.note.into(),
                kind: g.kind,
                others: g.others.into(),
            })
            .collect();
        self.ui.set_prefs_conn_groups(ModelRc::new(VecModel::from(rows)));
    }

    /// Onglet quitté, Réglages fermés, verrouillage.
    pub fn conn_sec_clear(&self) {
        self.ui.set_prefs_conn_summary(SharedString::default());
        self.ui.set_prefs_conn_groups(ModelRc::default());
    }

    /// Clic sur l'indicateur de la barre d'état : détail de la session active ;
    /// « Comparer » ouvre l'onglet des Réglages.
    pub fn conn_sec_detail(self: &Rc<Self>) {
        if !self.can_run_background() || self.modal_open() {
            return;
        }
        let Some(info) = self.active_connection().map(|c| c.info()) else { return };
        let alias = clean_display(&info.alias, MAX_ALIAS_DISPLAY_BYTES);
        let spec = DialogSpec {
            title: tx::detail_title().into(),
            text: tx::summary(Some(&alias), info.post_quantum),
            detail: detail_text(&groups(Some(&info))),
            buttons: vec![tx::compare_button().into(), tx::close_button().into()],
            ..DialogSpec::default()
        };
        self.dialog(spec, |app, r| {
            if r.button == 0 {
                app.prefs_open();
                app.ui.set_prefs_tab(TAB_CONNECTION);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sshclient_core::ssh::algos::{HopInfo, HostKeyTrust, Negotiated};

    fn info(kex: &str, cipher: &str) -> ConnInfo {
        ConnInfo {
            alias: "demo".into(),
            negotiated: Some(Negotiated {
                kex: kex.into(),
                host_key: "ssh-ed25519".into(),
                cipher: cipher.into(),
                mac_c2s: "hmac-sha2-256-etm@openssh.com".into(),
                mac_s2c: "hmac-sha2-256-etm@openssh.com".into(),
            }),
            host_key_fingerprint: "SHA256:abc".into(),
            host_key_trust: Some(HostKeyTrust::Known),
            auth: AuthKind::Agent,
            post_quantum: Some(true),
            hops: Vec::new(),
        }
    }

    #[test]
    fn v713_groups_used_first_and_kinds() {
        let i = info("mlkem768x25519-sha256", "chacha20-poly1305@openssh.com");
        let g = groups(Some(&i));
        assert_eq!(g.len(), 4);
        assert_eq!((g[0].used.as_str(), g[0].kind), ("mlkem768x25519-sha256", KIND_OK));
        assert!(!g[0].others.contains("mlkem768x25519-sha256"), "utilisé absent des autres");
        assert!(g[0].others.contains("curve25519-sha256"));
        assert_eq!(g[1].used, "chacha20-poly1305@openssh.com");
        assert!(
            !g[1].others.contains("(Utilis") && !g[1].others.contains("(In use"),
            "AEAD : aucun MAC utilisé"
        );
        assert!(g[2].note.contains("SHA256:abc"));
        assert_eq!(g[3].kind, KIND_OK, "agent : clé jamais envoyée");
        // Classique et CTR : avertissement, MAC utilisé marqué.
        let mut c = info("curve25519-sha256", "aes256-ctr");
        c.auth = AuthKind::Password;
        c.hops = vec![HopInfo { alias: "saut\u{1b}[2J".into(), negotiated: None }];
        let g = groups(Some(&c));
        assert_eq!(g[0].kind, KIND_WARN);
        assert_eq!(g[3].kind, KIND_WARN);
        assert_eq!(g.len(), 5, "un saut");
        assert!(!g[4].title.contains('\u{1b}'), "alias nettoyé");
        // Alias hostile très long : borné (limits::MAX_ALIAS_DISPLAY_BYTES).
        let mut long = c.clone();
        long.hops = vec![HopInfo { alias: "a".repeat(5000), negotiated: None }];
        let t = &groups(Some(&long))[4].title;
        assert!(t.len() < MAX_ALIAS_DISPLAY_BYTES + 64, "titre borné : {}", t.len());
        assert_eq!(g[4].kind, KIND_NONE);
        let macs = g[1].others.lines().filter(|l| l.starts_with("hmac-sha2-256-etm")).count();
        assert_eq!(macs, 1);
        let text = detail_text(&g);
        assert!(
            text.contains("curve25519-sha256") && !text.contains("hmac-sha2-512 "),
            "détail sans les listes"
        );
    }

    #[test]
    fn v713_groups_without_session() {
        let g = groups(None);
        assert_eq!(g.len(), 4);
        assert!(g.iter().all(|x| x.kind == KIND_NONE));
        assert!(g[0].others.contains("mlkem768x25519-sha256"), "liste complète");
        assert!(g[3].others.lines().count() >= 5, "en-tête + 4 méthodes");
    }
}
