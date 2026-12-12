//! Textes de la zone « tunnels » (V5.2 D : une fonction par texte, français et anglais).

#[allow(unused_imports)]
use super::{fr, lang, t, Lang};
use sshclient_core::display::plural;

fn n64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

pub fn not_saved(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("tunnels.json non enregistré : {e}"),
        Lang::EnUs => format!("tunnels.json not saved: {e}"),
    }
}
pub fn state_active(port: u16, active: usize, total: u64, refused: u64) -> String {
    match lang() {
        Lang::Fr => format!(
            "actif sur 127.0.0.1:{port} — {active} {}, {total} au total, {refused} {}",
            fr(active, "connexion", "connexions"),
            fr(refused, "refusée", "refusées")
        ),
        Lang::EnUs => format!(
            "active on 127.0.0.1:{port} — {active} {}, {total} total, {refused} refused",
            plural(Lang::EnUs, n64(active), "connection", "connections")
        ),
    }
}
pub fn state_starting() -> &'static str {
    t("démarrage…", "starting…")
}
pub fn state_stopped() -> &'static str {
    t("arrêté", "stopped")
}
pub fn active_count(n: usize) -> String {
    match lang() {
        Lang::Fr => format!("{n} {}", fr(n, "tunnel actif", "tunnels actifs")),
        Lang::EnUs => format!("{n} active {}", plural(Lang::EnUs, n64(n), "tunnel", "tunnels")),
    }
}
pub fn saved() -> &'static str {
    t("Tunnel enregistré (démarrage manuel).", "Tunnel saved (manual start).")
}
pub fn delete_title() -> &'static str {
    t("Supprimer ce tunnel ?", "Delete this tunnel?")
}
pub fn session_not_found(alias: &str) -> String {
    match lang() {
        Lang::Fr => format!("Session « {alias} » introuvable."),
        Lang::EnUs => format!("Session “{alias}” not found."),
    }
}
pub fn started(name: &str, port: u16) -> String {
    match lang() {
        Lang::Fr => format!("Tunnel « {name} » actif sur 127.0.0.1:{port}."),
        Lang::EnUs => format!("Tunnel “{name}” active on 127.0.0.1:{port}."),
    }
}
pub fn error(name: &str, e: &str) -> String {
    match lang() {
        Lang::Fr => format!("Tunnel « {name} » : {e}"),
        Lang::EnUs => format!("Tunnel “{name}”: {e}"),
    }
}
pub fn stopped(name: &str) -> String {
    match lang() {
        Lang::Fr => format!("Tunnel « {name} » arrêté."),
        Lang::EnUs => format!("Tunnel “{name}” stopped."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_texts() {
        super::super::actions::tests::english(|| {
            assert_eq!(active_count(1), "1 active tunnel");
            assert_eq!(active_count(2), "2 active tunnels");
            assert_eq!(
                state_active(1080, 1, 5, 0),
                "active on 127.0.0.1:1080 — 1 connection, 5 total, 0 refused"
            );
            assert_eq!(stopped("t"), "Tunnel “t” stopped.");
        });
        assert_eq!(active_count(1), "1 tunnel actif");
        assert_eq!(active_count(2), "2 tunnels actifs");
        assert_eq!(
            state_active(1080, 2, 5, 1),
            "actif sur 127.0.0.1:1080 — 2 connexions, 5 au total, 1 refusée"
        );
        assert_eq!(stopped("t"), "Tunnel « t » arrêté.");
    }
}
