//! Textes de la zone « lock » (V5.2 D : une fonction par texte, français et anglais).

#[allow(unused_imports)]
use super::{fr, lang, t, Lang};
use sshclient_core::display::plural;

fn n64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Invite Windows Hello.
pub fn why_hello() -> &'static str {
    t("Déverrouiller Sentier", "Unlock Sentier")
}
/// Invite du mot de passe Windows (insérée dans une phrase : minuscule).
pub fn why_password() -> &'static str {
    t("déverrouiller Sentier", "unlock Sentier")
}
pub fn app_files() -> &'static str {
    t("Fichiers de l'application", "Application files")
}
pub fn more_warnings(n: usize) -> String {
    match lang() {
        Lang::Fr => format!(" (+{n} {})", fr(n64(n), "autre", "autres")),
        Lang::EnUs => format!(" (+{n} more)"),
    }
}
pub fn locked_mode_ready() -> &'static str {
    t(
        "Mode verrouillé : passphrases enregistrées inaccessibles.",
        "Locked mode: saved passphrases unavailable.",
    )
}
pub fn ready() -> &'static str {
    t("Prêt.", "Ready.")
}
pub fn locked_message() -> &'static str {
    t(
        "Sentier est verrouillé. Les connexions et transferts continuent.",
        "Sentier is locked. Connections and transfers continue.",
    )
}
pub fn unlocked() -> &'static str {
    t("Déverrouillé.", "Unlocked.")
}
/// 7.1.2 : compte Windows sans mot de passe (titre du conseil unique).
pub fn blank_account_title() -> &'static str {
    t("Compte Windows sans mot de passe", "Windows account without a password")
}
/// 7.1.2 : conseil affiché UNE fois ; Windows Hello cité seulement s'il est
/// disponible sur l'appareil.
pub fn blank_account_notice(hello_possible: bool) -> String {
    let head = t(
        "Sentier s'est ouvert sans mot de passe : Windows confirme que ce compte n'en a pas. Rien n'est bloqué.",
        "Sentier opened without a password: Windows confirms that this account has none. Nothing is blocked.",
    );
    let tail = t(
        "Ce message ne s'affiche qu'une fois ; le conseil reste dans Réglages > Sécurité.",
        "This message is shown only once; the advice stays in Settings > Security.",
    );
    format!("{head}\n\n{}\n\n{tail}", blank_account_advice(hello_possible))
}
/// 7.1.2 : conseil (dialogue unique et onglet Sécurité des Réglages).
pub fn blank_account_advice(hello_possible: bool) -> &'static str {
    if hello_possible {
        t(
            "Conseil : ajoutez un mot de passe à ce compte (Paramètres Windows > Comptes > Options de connexion), puis activez Windows Hello, disponible sur cet appareil.",
            "Advice: add a password to this account (Windows Settings > Accounts > Sign-in options), then turn on Windows Hello, available on this device.",
        )
    } else {
        t(
            "Conseil : ajoutez un mot de passe à ce compte (Paramètres Windows > Comptes > Options de connexion).",
            "Advice: add a password to this account (Windows Settings > Accounts > Sign-in options).",
        )
    }
}
pub fn journal_info(path: &str, n: usize) -> String {
    match lang() {
        Lang::Fr => {
            format!("{path} — {n} {} (500 au plus).", fr(n64(n), "dernière ligne", "dernières lignes"))
        }
        Lang::EnUs => {
            format!("{path} — last {n} {} (500 at most).", plural(Lang::EnUs, n64(n), "line", "lines"))
        }
    }
}
pub fn journal_dropped(n: u64) -> String {
    match lang() {
        Lang::Fr => format!(" {n} {} (file pleine).", fr(n, "événement perdu", "événements perdus")),
        Lang::EnUs => format!(" {n} {} lost (queue full).", plural(Lang::EnUs, n, "event", "events")),
    }
}
pub fn journal_unreadable() -> &'static str {
    t("Journal illisible", "Unreadable log")
}

/// V5.2 D.4 : ligne du journal AFFICHÉE dans le panneau. En anglais, types et
/// résultats CONNUS traduits, le reste brut ; le fichier ne change jamais.
pub fn journal_line(line: &str) -> String {
    const WORDS: [(&str, &str); 21] = [
        ("deconnexion", "disconnection"),
        ("connexion", "connection"),
        ("cle-hote", "host key"),
        ("deverrouillage", "unlock"),
        ("verrouillage", "lock"),
        ("sauvegarde", "backup"),
        ("cle-generee", "key generated"),
        ("cle-installee", "key installed"),
        ("échec (Windows Hello refusé)", "failed (Windows Hello refused)"),
        ("échec (mot de passe Windows incorrect)", "failed (wrong Windows password)"),
        ("ouverture en mode verrouillé", "opening in locked mode"),
        ("ouverture", "opening"),
        ("échec (3 mots de passe incorrects) : fermeture", "failed (3 wrong passwords): exit"),
        ("ok (mode verrouillé)", "ok (locked mode)"),
        ("automatique (inactivité)", "automatic (inactivity)"),
        ("manuel", "manual"),
        ("échec", "failed"),
        ("acceptée", "accepted"),
        ("refusée", "refused"),
        ("exportée", "exported"),
        ("importée", "imported"),
    ];
    if lang() == Lang::Fr {
        return line.to_owned();
    }
    let word = |w: &str| WORDS.iter().find(|(fr, _)| *fr == w).map_or(w, |(_, en)| *en).to_owned();
    let parts: Vec<&str> = line.splitn(4, " | ").collect();
    match parts.as_slice() {
        [ts, kind, alias, result] => {
            let known = WORDS.iter().any(|(fr, _)| fr == result);
            let r = match result.rsplit_once(" : ") {
                // Tunnels et actions : « nom : démarré (…) », « nom : arrêté », « nom : échec ».
                Some((name, tail)) if !known => {
                    format!(
                        "{name}: {}",
                        word(tail).replace("démarré", "started").replace("arrêté", "stopped")
                    )
                }
                _ => word(result),
            };
            format!("{ts} | {} | {alias} | {r}", word(kind))
        }
        _ => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_texts() {
        super::super::actions::tests::english(|| {
            assert_eq!(ready(), "Ready.");
            assert_eq!(journal_info("p", 1), "p — last 1 line (500 at most).");
            assert_eq!(journal_dropped(2), " 2 events lost (queue full).");
            assert_eq!(why_hello(), "Unlock Sentier");
        });
        assert_eq!(ready(), "Prêt.");
        // 7.1.4 : accord exact (avant : « dernière(s) ligne(s) »).
        assert_eq!(journal_info("p", 3), "p — 3 dernières lignes (500 au plus).");
        assert_eq!(journal_info("p", 1), "p — 1 dernière ligne (500 au plus).");
    }

    /// V5.2 D.4 : journal affiché en anglais (types et résultats connus),
    /// brut en français et pour l'inconnu ; jamais de panique.
    #[test]
    fn v52_journal_line_display() {
        let fr = "2026-11-21 14:05:09 | connexion | alpha | échec";
        assert_eq!(journal_line(fr), fr);
        super::super::actions::tests::english(|| {
            assert_eq!(journal_line(fr), "2026-11-21 14:05:09 | connection | alpha | failed");
            assert_eq!(
                journal_line("t | deverrouillage | - | échec (3 mots de passe incorrects) : fermeture"),
                "t | unlock | - | failed (3 wrong passwords): exit"
            );
            assert_eq!(
                journal_line("t | tunnel | a | Base : démarré (127.0.0.1:15432)"),
                "t | tunnel | a | Base: started (127.0.0.1:15432)"
            );
            assert_eq!(journal_line("t | action | a | Ping : code 3"), "t | action | a | Ping: code 3");
            assert_eq!(journal_line("ligne libre"), "ligne libre");
            assert_eq!(journal_line("a | inconnu | b | autre"), "a | inconnu | b | autre");
            for s in ["", " | ", "a | b", "a | b | c | d | e", "| | |"] {
                let _ = journal_line(s);
            }
        });
    }
}
