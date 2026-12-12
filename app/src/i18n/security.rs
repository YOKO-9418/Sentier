//! V6.1 : textes de l'onglet « Sécurité » des Réglages (bilan et score).
//! Une phrase d'explication par constat ; aucun chemin complet (noms de
//! fichiers seulement, nettoyés et bornés par l'appelant).

use sshclient_core::security::{
    Counts, Criterion, Finding, Level, NotEvaluated, Status, AUTOLOCK_FULL_MAX_MIN, CAP_UNPROTECTED_KEY,
};

#[allow(unused_imports)]
use super::{lang, t, Lang};
use sshclient_core::display::plural;

/// 7.1.1 : singulier ou pluriel exact (français : 0 et 1 au singulier), jamais « (s) ».
fn pl(fr: bool, n: impl TryInto<u64>, one: &'static str, many: &'static str) -> &'static str {
    plural(if fr { Lang::Fr } else { Lang::EnUs }, n.try_into().unwrap_or(u64::MAX), one, many)
}

pub fn level(l: Level) -> &'static str {
    match l {
        Level::Weak => t("Faible", "Weak"),
        Level::Medium => t("Moyen", "Fair"),
        Level::Good => t("Bon", "Good"),
        Level::VeryGood => t("Très bon", "Very good"),
    }
}

pub fn computing() -> &'static str {
    t("Calcul en cours…", "Calculating…")
}

pub fn not_evaluable() -> &'static str {
    t("Non évaluable : aucun critère n'a pu être évalué.", "Not assessable: no criterion could be evaluated.")
}

/// Résumé sous la barre : points évaluables (les critères non évalués sont
/// retirés du calcul).
pub fn summary(evaluated_points: u32, not_evaluated: usize) -> String {
    match (lang(), not_evaluated) {
        (Lang::Fr, 0) => {
            format!("Score calculé sur {evaluated_points} points : tous les critères sont évalués.")
        }
        (Lang::Fr, n) => format!(
            "Score calculé sur les {evaluated_points} points évaluables ; {n} {}",
            pl(true, n, "critère non évalué, retiré du calcul.", "critères non évalués, retirés du calcul.")
        ),
        (Lang::EnUs, 0) => {
            format!("Score computed on {evaluated_points} points: every criterion was evaluated.")
        }
        (Lang::EnUs, n) => format!(
            "Score computed on the {evaluated_points} assessable points; {n} {} not evaluated, left out of \
             the calculation.",
            pl(false, n, "criterion", "criteria")
        ),
    }
}

pub fn cap() -> String {
    match lang() {
        Lang::Fr => format!("Plafonné à {CAP_UNPROTECTED_KEY} : au moins une clé sans phrase secrète."),
        Lang::EnUs => format!("Capped at {CAP_UNPROTECTED_KEY}: at least one key without a passphrase."),
    }
}

pub fn title(c: Criterion) -> &'static str {
    match c {
        Criterion::KeyPassphrase => {
            t("Clés protégées par une phrase secrète", "Keys protected by a passphrase")
        }
        Criterion::KeyStrength => t("Type des clés", "Key types"),
        Criterion::StoredPassphrases => {
            t("Passphrases enregistrées dans Sentier", "Passphrases saved in Sentier")
        }
        Criterion::HostKeys => t("Vérification des clés d'hôte", "Host key checking"),
        Criterion::AccessGate => t("Windows Hello avant tout secret", "Windows Hello before any secret"),
        Criterion::AutoLock => t("Verrouillage automatique", "Auto-lock"),
        Criterion::Forwarding => t("Agent et redirections", "Agent and forwarding"),
        Criterion::Clipboard => t("Presse-papiers", "Clipboard"),
        Criterion::Journal => t("Journal", "Log"),
        Criterion::FilePermissions => t("Permissions des fichiers", "File permissions"),
    }
}

pub fn state(s: Status) -> &'static str {
    match s {
        Status::Ok => t("OK", "OK"),
        Status::Improve => t("À améliorer", "To improve"),
        Status::NotEvaluated(_) => t("Non évalué", "Not evaluated"),
    }
}

/// « 17 / 25 pts » ; non évalué : « — / 25 pts ».
pub fn points(f: &Finding) -> String {
    match f.status {
        Status::NotEvaluated(_) => format!("— / {} {}", f.weight, t("pts", "pts")),
        _ => format!("{} / {} {}", f.earned_points(), f.weight, t("pts", "pts")),
    }
}

fn reason(r: NotEvaluated) -> &'static str {
    match r {
        NotEvaluated::NoKeys => t(
            "Aucune clé référencée par les sessions (IdentityFile ou clé par défaut du dossier ssh).",
            "No key referenced by the sessions (IdentityFile or default key in the ssh folder).",
        ),
        NotEvaluated::NoReadableKey => t(
            "Aucune clé lisible : fichier introuvable, lien, format non OpenSSH ou illisible.",
            "No readable key: file not found, link, non-OpenSSH or unreadable format.",
        ),
        NotEvaluated::NoSessions => t("Aucune session à évaluer.", "No session to evaluate."),
        NotEvaluated::VaultUnavailable => {
            t("Coffre des passphrases inaccessible.", "Passphrase vault unavailable.")
        }
        NotEvaluated::NoPermissions => t(
            "Permissions illisibles (aucune liste d'accès lue).",
            "Permissions unreadable (no access list could be read).",
        ),
        NotEvaluated::Unknown => t("Donnée indisponible.", "Data unavailable."),
    }
}

/// Clés non évaluées (absentes, illisibles, au-delà de la limite).
fn skipped(n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    match lang() {
        Lang::Fr => format!(
            " {n} {} : introuvable, lien, illisible ou non OpenSSH.",
            pl(true, n, "clé non évaluée", "clés non évaluées")
        ),
        Lang::EnUs => format!(
            " {n} {} not evaluated: not found, link, unreadable or not OpenSSH.",
            pl(false, n, "key", "keys")
        ),
    }
}

/// Phrase d'explication d'un constat. `names` : noms de fichiers concernés
/// (clés sans phrase secrète, fichiers trop ouverts), déjà nettoyés.
pub fn detail(f: &Finding, names: &str) -> String {
    let Counts { good, total, skipped: sk, value } = f.counts;
    let bad = total.saturating_sub(good);
    let fr = lang() == Lang::Fr;
    if let Status::NotEvaluated(r) = f.status {
        return reason(r).to_owned();
    }
    let ok = f.status == Status::Ok;
    match f.criterion {
        Criterion::KeyPassphrase => {
            let s = match (fr, ok) {
                (true, true) => format!(
                    "{good} {} sur {total}, {}.",
                    pl(true, good, "clé", "clés"),
                    pl(true, total, "protégée par une phrase secrète", "toutes protégées par une phrase secrète")
                ),
                (false, true) => format!(
                    "{good} of {total} {}, {}.",
                    pl(false, total, "key", "keys"),
                    pl(false, total, "protected by a passphrase", "all protected by a passphrase")
                ),
                (true, false) => format!(
                    "{bad} {} sur {total} sans phrase secrète ({names}) : en ajouter une \
                     (ssh-keygen -p -f <clé>) ou générer une clé protégée (Outils > Générer une clé SSH…).",
                    pl(true, bad, "clé", "clés")
                ),
                (false, false) => format!(
                    "{bad} of {total} {} without a passphrase ({names}): add one \
                     (ssh-keygen -p -f <key>) or generate a protected key (Tools > Generate SSH key…).",
                    pl(false, total, "key", "keys")
                ),
            };
            s + &skipped(sk)
        }
        Criterion::KeyStrength => {
            let s = match (fr, ok) {
                (true, true) => format!("{total} {} ed25519.", pl(true, total, "clé", "clés")),
                (false, true) => format!("{total} ed25519 {}.", pl(false, total, "key", "keys")),
                (true, false) => format!(
                    "{good} {} ed25519 sur {total} ; ECDSA : 3/4 des points ; RSA et autres types : \
                     refusés par Sentier (utiliser ed25519).",
                    pl(true, good, "clé", "clés")
                ),
                (false, false) => format!(
                    "{good} of {total} {} {} ed25519; ECDSA: 3/4 of the points; RSA and other types: \
                     refused by Sentier (use ed25519).",
                    pl(false, total, "key", "keys"),
                    pl(false, good, "is", "are")
                ),
            };
            s + &skipped(sk)
        }
        Criterion::StoredPassphrases => match (fr, ok) {
            (true, true) => "Aucune passphrase enregistrée : rien à déchiffrer sur ce PC.".to_owned(),
            (false, true) => "No saved passphrase: nothing to decrypt on this PC.".to_owned(),
            (true, false) if value <= 1 => format!(
                "{value} passphrase enregistrée, chiffrée par DPAPI et déverrouillée par Windows Hello ; un \
                 programme lancé sous ce compte Windows peut toutefois la déchiffrer. Pour l'oublier : \
                 formulaire de la session, « Oublier la passphrase »."
            ),
            (true, false) => format!(
                "{value} passphrases enregistrées, chiffrées par DPAPI et déverrouillées par Windows \
                 Hello ; un programme lancé sous ce compte Windows peut toutefois les déchiffrer. \
                 Pour en oublier une : formulaire de la session, « Oublier la passphrase »."
            ),
            (false, false) if value == 1 => format!(
                "{value} saved passphrase, encrypted with DPAPI and unlocked by Windows Hello; a program \
                 running under this Windows account can still decrypt it. To forget it: session form, \
                 “Forget the passphrase”."
            ),
            (false, false) => format!(
                "{value} saved passphrases, encrypted with DPAPI and unlocked by Windows Hello; a program \
                 running under this Windows account can still decrypt them. To forget one: session form, \
                 “Forget the passphrase”."
            ),
        },
        Criterion::HostKeys => match (fr, ok) {
            (true, true) => format!(
                "{total} {} toute clé d'hôte inconnue (StrictHostKeyChecking yes).",
                pl(true, total, "session refuse", "sessions refusent")
            ),
            (false, true) => format!(
                "{total} {} any unknown host key (StrictHostKeyChecking yes).",
                pl(false, total, "session refuses", "sessions refuse")
            ),
            (true, false) => format!(
                "{good} {} sur {total} en mode strict ; {} une confirmation à la première connexion (une \
                 clé changée est toujours refusée). Mode strict : StrictHostKeyChecking yes, une fois la clé \
                 d'hôte enregistrée.",
                pl(true, good, "session", "sessions"),
                pl(true, bad, "l'autre demande", "les autres demandent")
            ),
            (false, false) => format!(
                "{good} of {total} {} in strict mode; {} for confirmation on first connection (a changed \
                 key is always refused). Strict mode: StrictHostKeyChecking yes, once the host key is known.",
                pl(false, total, "session", "sessions"),
                pl(false, bad, "the other asks", "the others ask")
            ),
        },
        Criterion::AccessGate => if !ok {
            inactive()
        } else {
            t(
            "Windows Hello ou le mot de passe Windows est exigé à l'ouverture et avant chaque usage d'une \
             passphrase enregistrée (non désactivable).",
            "Windows Hello or the Windows password is required at startup and before each use of a saved \
             passphrase (cannot be turned off).",
        )
        .to_owned()
        }
        Criterion::AutoLock => match (fr, value) {
            (true, 0) => format!(
                "Verrouillage automatique désactivé : régler un délai de {AUTOLOCK_FULL_MAX_MIN} minutes au plus."
            ),
            (false, 0) => format!("Auto-lock is off: set a delay of {AUTOLOCK_FULL_MAX_MIN} minutes or less."),
            (true, m) if ok => format!("Verrouillage après {m} {} d'inactivité.", pl(true, m, "minute", "minutes")),
            (false, m) if ok => format!("Locks after {m} {} of inactivity.", pl(false, m, "minute", "minutes")),
            (true, m) => format!(
                "Verrouillage après {m} minutes : {AUTOLOCK_FULL_MAX_MIN} minutes au plus pour tous les points."
            ),
            (false, m) => {
                format!("Locks after {m} minutes: {AUTOLOCK_FULL_MAX_MIN} minutes or less for all the points.")
            }
        },
        Criterion::Forwarding => match (fr, ok) {
            (true, true) => "Agent SSH jamais transmis, redirections de ssh_config ignorées, tunnels sur \
                             127.0.0.1 démarrés à la main, SOCKS authentifié."
                .to_owned(),
            (false, true) => "SSH agent never forwarded, ssh_config forwardings ignored, tunnels on 127.0.0.1 \
                              started by hand, authenticated SOCKS."
                .to_owned(),
            (true, false) => format!(
                "{bad} {} SOCKS sur {total} sans authentification : tout programme de ce PC peut s'en \
                 servir (panneau Tunnels : décocher « Sans authentification »).",
                pl(true, bad, "tunnel", "tunnels")
            ),
            (false, false) => format!(
                "{bad} of {total} SOCKS {} without authentication: any program on this PC can use {} \
                 (Tunnels panel: clear “No authentication”).",
                pl(false, total, "tunnel", "tunnels"),
                pl(false, bad, "it", "them")
            ),
        },
        Criterion::Clipboard => if !ok {
            inactive()
        } else {
            t(
            "Collage de plusieurs lignes confirmé, OSC 52 refusé, aucun secret copié par Sentier (pas \
             d'effacement automatique : rien à effacer).",
            "Multi-line paste confirmed, OSC 52 refused, no secret copied by Sentier (no automatic \
             clearing: nothing to clear).",
        )
        .to_owned()
        }
        Criterion::Journal => if !ok {
            inactive()
        } else {
            t(
            "Le journal ne garde que le type, l'alias et le résultat : aucun secret, aucune commande.",
            "The log keeps only the type, alias and result: no secret, no command.",
        )
        .to_owned()
        }
        Criterion::FilePermissions => match (fr, ok) {
            (true, true) => format!(
                "{total} {} (clés, réglages, coffre) {} seulement à ce compte, à SYSTEM et aux Administrateurs.",
                pl(true, total, "fichier", "fichiers"),
                pl(true, total, "accessible", "accessibles")
            ),
            (false, true) => format!(
                "{total} {} (keys, settings, vault) accessible only to this account, SYSTEM and \
                 Administrators.",
                pl(false, total, "file", "files")
            ),
            (true, false) => format!(
                "{bad} {} sur {total} {} à d'autres comptes ({names}) : Propriétés > Sécurité, retirer les \
                 autres comptes.",
                pl(true, bad, "fichier", "fichiers"),
                pl(true, bad, "accessible", "accessibles")
            ),
            (false, false) => format!(
                "{bad} of {total} {} accessible to other accounts ({names}): Properties > Security, \
                 remove the other accounts.",
                pl(false, total, "file", "files")
            ),
        },
    }
}

/// Fonction toujours active en pratique : texte de secours si elle ne l'est pas.
fn inactive() -> String {
    t("Fonction inactive.", "Feature inactive.").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sshclient_core::display::{set_thread_override, LangPref, Prefs};

    fn f(criterion: Criterion, ok: bool, good: usize, total: usize, value: u32) -> Finding {
        Finding {
            criterion,
            status: if ok { Status::Ok } else { Status::Improve },
            weight: 10,
            note: 0,
            counts: Counts { good, total, skipped: 0, value },
        }
    }

    /// 7.1.1 : accords exacts (français : 0 et 1 au singulier ; anglais : 1),
    /// plus aucun « (s) » ; un échec ici = une forme fautive revenue.
    #[test]
    fn v711_security_plurals_both_languages() {
        set_thread_override(Some(Prefs::default().resolve(Lang::Fr)));
        assert_eq!(
            detail(&f(Criterion::KeyPassphrase, true, 1, 1, 0), ""),
            "1 clé sur 1, protégée par une phrase secrète."
        );
        assert_eq!(
            detail(&f(Criterion::KeyPassphrase, true, 3, 3, 0), ""),
            "3 clés sur 3, toutes protégées par une phrase secrète."
        );
        assert_eq!(detail(&f(Criterion::KeyStrength, true, 1, 1, 0), ""), "1 clé ed25519.");
        assert_eq!(
            detail(&f(Criterion::HostKeys, true, 1, 1, 0), ""),
            "1 session refuse toute clé d'hôte inconnue (StrictHostKeyChecking yes)."
        );
        assert!(detail(&f(Criterion::HostKeys, false, 2, 3, 0), "")
            .starts_with("2 sessions sur 3 en mode strict ; l'autre demande une confirmation"));
        assert_eq!(
            detail(&f(Criterion::AutoLock, true, 0, 0, 1), ""),
            "Verrouillage après 1 minute d'inactivité."
        );
        assert!(detail(&f(Criterion::StoredPassphrases, false, 0, 0, 1), "")
            .contains("peut toutefois la déchiffrer"));
        assert!(detail(&f(Criterion::StoredPassphrases, false, 0, 0, 2), "")
            .contains("peut toutefois les déchiffrer"));
        assert!(detail(&f(Criterion::FilePermissions, false, 4, 5, 0), "x")
            .starts_with("1 fichier sur 5 accessible "));
        assert_eq!(skipped(1), " 1 clé non évaluée : introuvable, lien, illisible ou non OpenSSH.");
        assert!(summary(10, 2).ends_with("2 critères non évalués, retirés du calcul."));
        set_thread_override(Some(Prefs { lang: LangPref::EnUs, ..Prefs::default() }.resolve(Lang::EnUs)));
        assert_eq!(
            detail(&f(Criterion::KeyPassphrase, true, 1, 1, 0), ""),
            "1 of 1 key, protected by a passphrase."
        );
        assert!(detail(&f(Criterion::KeyStrength, false, 1, 3, 0), "").starts_with("1 of 3 keys is ed25519;"));
        assert!(
            detail(&f(Criterion::KeyStrength, false, 0, 3, 0), "").starts_with("0 of 3 keys are ed25519;")
        );
        assert!(detail(&f(Criterion::Forwarding, false, 0, 2, 0), "").contains("can use them"));
        assert!(detail(&f(Criterion::StoredPassphrases, false, 0, 0, 1), "")
            .contains("can still decrypt it. To forget it"));
        assert_eq!(detail(&f(Criterion::AutoLock, true, 0, 0, 1), ""), "Locks after 1 minute of inactivity.");
        assert!(summary(10, 1).contains("1 criterion not evaluated"));
        assert_eq!(skipped(2), " 2 keys not evaluated: not found, link, unreadable or not OpenSSH.");
        set_thread_override(None);
    }
}
