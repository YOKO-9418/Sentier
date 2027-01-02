//! V6.1 : textes de l'onglet « Sécurité » des Réglages (bilan et score).
//! Une phrase d'explication par constat ; aucun chemin complet (noms de
//! fichiers seulement, nettoyés et bornés par l'appelant).

use sshclient_core::security::{
    Counts, Criterion, Finding, Level, NotEvaluated, Status, AUTOLOCK_FULL_MAX_MIN, CAP_UNPROTECTED_KEY,
};

#[allow(unused_imports)]
use super::{lang, t, Lang};

/// 7.1.4 : accord exact (avant : « clé(s) », « session(s) »…) ; français : 0 et
/// 1 au singulier, anglais : 1 seulement.
fn pf<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    super::fr(u64::try_from(n).unwrap_or(u64::MAX), one, many)
}
fn pe<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    sshclient_core::display::plural(Lang::EnUs, u64::try_from(n).unwrap_or(u64::MAX), one, many)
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
            "Score calculé sur les {evaluated_points} points évaluables ; {n} {}.",
            pf(n, "critère non évalué, retiré du calcul", "critères non évalués, retirés du calcul")
        ),
        (Lang::EnUs, 0) => {
            format!("Score computed on {evaluated_points} points: every criterion was evaluated.")
        }
        (Lang::EnUs, n) => format!(
            "Score computed on the {evaluated_points} assessable points; {n} {} not evaluated, left out of \
             the calculation.",
            pe(n, "criterion", "criteria")
        ),
    }
}

pub fn cap() -> String {
    match lang() {
        Lang::Fr => format!("Plafonné à {CAP_UNPROTECTED_KEY} : au moins une clé sans passphrase."),
        Lang::EnUs => format!("Capped at {CAP_UNPROTECTED_KEY}: at least one key without a passphrase."),
    }
}

pub fn title(c: Criterion) -> &'static str {
    match c {
        Criterion::KeyPassphrase => t("Clés protégées par une passphrase", "Keys protected by a passphrase"),
        Criterion::KeyStrength => t("Type des clés", "Key types"),
        Criterion::StoredPassphrases => {
            t("Passphrases enregistrées dans Sentier", "Passphrases saved in Sentier")
        }
        Criterion::HostKeys => t("Vérification des clés d'hôte", "Host key checking"),
        Criterion::AccessGate => {
            t("Identité vérifiée avant tout secret", "Identity verified before any secret")
        }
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
/// 7.1.2 : ligne « compte Windows sans mot de passe » (hors score).
pub fn blank_account_points() -> &'static str {
    t("hors score", "not scored")
}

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
            pf(n, "clé non évaluée", "clés non évaluées")
        ),
        Lang::EnUs => format!(
            " {n} {} not evaluated: not found, link, unreadable or not OpenSSH.",
            pe(n, "key", "keys")
        ),
    }
}

/// Phrase d'explication d'un constat. `names` : noms de fichiers concernés
/// (clés sans passphrase, fichiers trop ouverts), déjà nettoyés.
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
                (true, true) if total <= 1 => format!("{total} clé, protégée par une passphrase."),
                (true, true) => format!("{total} clés, toutes protégées par une passphrase."),
                (false, true) if total == 1 => "1 key, protected by a passphrase.".to_owned(),
                (false, true) => format!("{total} keys, all protected by a passphrase."),
                (true, false) => format!(
                    "{bad} {} sur {total} sans passphrase ({names}) : en ajouter une (ssh-keygen -p -f <clé>) ou \
                     générer une clé protégée (Outils > Générer une clé SSH…).",
                    pf(bad, "clé", "clés")
                ),
                (false, false) => format!(
                    "{bad} of {total} {} without a passphrase ({names}): add one (ssh-keygen -p -f <key>) or \
                     generate a protected key (Tools > Generate SSH key…).",
                    pe(total, "key", "keys")
                ),
            };
            s + &skipped(sk)
        }
        Criterion::KeyStrength => {
            let s = match (fr, ok) {
                (true, true) => format!("{total} {} ed25519.", pf(total, "clé", "clés")),
                (false, true) => format!("{total} ed25519 {}.", pe(total, "key", "keys")),
                (true, false) => format!(
                    "{good} {} ed25519 sur {total} ; ECDSA : 3/4 des points ; RSA et autres types : refusés par \
                     Sentier (utiliser ed25519).",
                    pf(good, "clé", "clés")
                ),
                (false, false) => format!(
                    "{good} of {total} {} ed25519; ECDSA: 3/4 of the points; RSA and other types: refused by \
                     Sentier (use ed25519).",
                    if total == 1 { "key is" } else if good == 1 { "keys is" } else { "keys are" }
                ),
            };
            s + &skipped(sk)
        }
        Criterion::StoredPassphrases => match (fr, ok) {
            (true, true) => "Aucune passphrase enregistrée : rien à déchiffrer sur ce PC.".to_owned(),
            (false, true) => "No saved passphrase: nothing to decrypt on this PC.".to_owned(),
            (true, false) if value <= 1 => format!(
                "{value} passphrase enregistrée, chiffrée par DPAPI et déverrouillée après vérification de votre identité ; un \
                 programme lancé sous ce compte Windows peut toutefois la déchiffrer. Pour l'oublier : \
                 formulaire de la session, « Oublier la passphrase enregistrée »."
            ),
            (true, false) => format!(
                "{value} passphrases enregistrées, chiffrées par DPAPI et déverrouillées après vérification de votre identité ; un \
                 programme lancé sous ce compte Windows peut toutefois les déchiffrer. Pour en oublier une : \
                 formulaire de la session, « Oublier la passphrase enregistrée »."
            ),
            (false, false) if value == 1 => "1 saved passphrase, encrypted with DPAPI and unlocked after \
                                             verifying your identity; a program running under this Windows account can still \
                                             decrypt it. To forget it: session form, “Forget the saved \
                                             passphrase”."
                .to_owned(),
            (false, false) => format!(
                "{value} saved passphrases, encrypted with DPAPI and unlocked after verifying your identity; a program \
                 running under this Windows account can still decrypt them. To forget one: session form, \
                 “Forget the saved passphrase”."
            ),
        },
        Criterion::HostKeys => match (fr, ok) {
            (true, true) => format!(
                "{total} {} toute clé d'hôte inconnue (StrictHostKeyChecking yes).",
                pf(total, "session refuse", "sessions refusent")
            ),
            (false, true) => format!(
                "{total} {} any unknown host key (StrictHostKeyChecking yes).",
                pe(total, "session refuses", "sessions refuse")
            ),
            (true, false) => format!(
                "{good} {} sur {total} en mode strict ; les autres demandent une confirmation à la première \
                 connexion (une clé changée est toujours refusée). Mode strict : StrictHostKeyChecking yes, une \
                 fois la clé d'hôte enregistrée.",
                pf(good, "session", "sessions")
            ),
            (false, false) => format!(
                "{good} of {total} {} in strict mode; the others ask for confirmation on first connection (a \
                 changed key is always refused). Strict mode: StrictHostKeyChecking yes, once the host key is \
                 known.",
                pe(total, "session", "sessions")
            ),
        },
        // 7.1.1 : réglable (onglet Sécurité) ; `value` = délai de grâce (minutes).
        Criterion::AccessGate => match (fr, ok, value) {
            (true, true, _) => "Windows Hello ou le mot de passe Windows est exigé à l'ouverture et avant chaque \
                                usage d'une passphrase enregistrée."
                .to_owned(),
            (false, true, _) => "Windows Hello or the Windows password is required at startup and before each \
                                 use of a saved passphrase."
                .to_owned(),
            (true, false, 0) => "Votre identité n'est vérifiée qu'à l'ouverture et au déverrouillage : cocher « \
                                 Redemander à chaque connexion » ci-dessus."
                .to_owned(),
            (false, false, 0) => "Your identity is only verified at startup and unlock: check “Ask again on \
                                  every connection” above."
                .to_owned(),
            (true, false, m) => format!(
                "Votre identité n'est pas revérifiée pendant {m} minutes après une vérification : choisir « Aucun \
                 (toujours demander) » pour tous les points."
            ),
            (false, false, m) => format!(
                "Your identity is not verified again for {m} minutes after a verification: choose “None (always \
                 ask)” for all the points."
            ),
        },
        Criterion::AutoLock => match (fr, value) {
            (true, 0) => format!(
                "Verrouillage automatique désactivé : régler un délai de {AUTOLOCK_FULL_MAX_MIN} minutes au plus."
            ),
            (false, 0) => format!("Auto-lock is off: set a delay of {AUTOLOCK_FULL_MAX_MIN} minutes or less."),
            (true, m) if ok => format!("Verrouillage après {m} {} d'inactivité.", pf(usize::try_from(m).unwrap_or(usize::MAX), "minute", "minutes")),
            (false, m) if ok => format!("Locks after {m} {} of inactivity.", pe(usize::try_from(m).unwrap_or(usize::MAX), "minute", "minutes")),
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
                "{bad} {} sur {total} sans authentification : tout programme de ce PC peut s'en servir \
                 (panneau Tunnels : décocher « Sans authentification »).",
                pf(bad, "tunnel SOCKS", "tunnels SOCKS")
            ),
            (false, false) => format!(
                "{bad} of {total} SOCKS {} without authentication: any program on this PC can use {} (Tunnels \
                 panel: clear “No authentication”).",
                pe(total, "tunnel", "tunnels"),
                pe(bad, "it", "them")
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
                pf(total, "fichier", "fichiers"),
                pf(total, "accessible", "accessibles")
            ),
            (false, true) => format!(
                "{total} {} (keys, settings, vault) accessible only to this account, SYSTEM and Administrators.",
                pe(total, "file", "files")
            ),
            (true, false) => format!(
                "{bad} {} sur {total} {} à d'autres comptes ({names}) : Propriétés > Sécurité, retirer les \
                 autres comptes.",
                pf(bad, "fichier", "fichiers"),
                pf(bad, "accessible", "accessibles")
            ),
            (false, false) => format!(
                "{bad} of {total} {} accessible to other accounts ({names}): Properties > Security, remove the \
                 other accounts.",
                pe(total, "file", "files")
            ),
        },
    }
}

/// Fonction toujours active en pratique : texte de secours si elle ne l'est pas.
fn inactive() -> String {
    t("Fonction inactive.", "Feature inactive.").to_owned()
}
