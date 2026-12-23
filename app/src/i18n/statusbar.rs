//! Textes de la zone « statusbar » (V5.2 D : une fonction par texte, français et anglais).

#[allow(unused_imports)]
use super::{lang, t, Lang};
use sshclient_core::display::plural;

fn en(n: usize, one: &'static str, many: &'static str) -> &'static str {
    plural(Lang::EnUs, u64::try_from(n).unwrap_or(u64::MAX), one, many)
}

/// Segment « transferts » (n ≥ 1).
pub fn transfers(n: usize) -> String {
    match lang() {
        Lang::Fr if n == 1 => "1 transfert".into(),
        Lang::Fr => format!("{n} transferts"),
        Lang::EnUs => format!("{n} {}", en(n, "transfer", "transfers")),
    }
}

/// Segment « actions en cours » (n ≥ 1).
pub fn actions_running(n: usize) -> String {
    match lang() {
        Lang::Fr if n == 1 => "1 action en cours".into(),
        Lang::Fr => format!("{n} actions en cours"),
        Lang::EnUs => format!("{n} {} running", en(n, "action", "actions")),
    }
}

/// Segment « verrouillage automatique » (valeur du réglage, en minutes).
pub fn autolock(min: u32) -> String {
    match lang() {
        Lang::Fr => format!("Verrouillage auto : {min} min"),
        Lang::EnUs => format!("Auto-lock: {min} min"),
    }
}

/// 7.1.2 : échange de clés de la session de l'onglet actif (`true` = post-quantique) :
/// texte court affiché, phrase complète pour le lecteur d'écran.
pub fn kex(post_quantum: bool) -> (&'static str, &'static str) {
    if post_quantum {
        (
            t("Post-quantique", "Post-quantum"),
            t("Échange de clés post-quantique", "Post-quantum key exchange"),
        )
    } else {
        (t("Classique", "Classic"), t("Échange de clés classique", "Classic key exchange"))
    }
}

/// Partie droite : nombre de connexions actives.
pub fn connections(n: usize) -> String {
    match lang() {
        Lang::Fr => {
            format!("{n} {}", super::fr(u64::try_from(n).unwrap_or(u64::MAX), "connexion", "connexions"))
        }
        Lang::EnUs => format!("{n} {}", en(n, "connection", "connections")),
    }
}

/// Partie droite : transferts actifs et débit global (déjà mis en forme).
pub fn transfers_summary(n: usize, speed: &str) -> String {
    match lang() {
        Lang::Fr => format!(
            "{n} {} {speed}",
            super::fr(u64::try_from(n).unwrap_or(u64::MAX), "transfert", "transferts")
        ),
        Lang::EnUs => format!("{n} {} {speed}", en(n, "transfer", "transfers")),
    }
}
