//! V6.1 : bilan de sécurité de la CONFIGURATION LOCALE de Sentier (score 0–100).
//!
//! [`score`] est une fonction PURE : aucune E/S, aucune horloge, aucun aléa.
//! La collecte des entrées (sessions, en-têtes de clés, DACL, coffre, tunnels)
//! est faite ailleurs (`app/src/controller/security.rs`), seulement à
//! l'ouverture de l'onglet « Sécurité » des Réglages et sur « Recalculer ».
//!
//! Le score mesure l'hygiène de la configuration de Sentier et de ses fichiers
//! locaux : PAS la sécurité du serveur distant, du PC ni du réseau ; 100 ne
//! veut pas dire « sûr ».
//!
//! Calcul (documenté dans `REPRISE.md`) : chaque critère a un poids (total 100)
//! et une note en millièmes (0–1000) ; les critères « non évalués » sont
//! retirés du calcul (règle de trois sur les critères évalués) :
//! `score = arrondi_au_plus_proche(100 × Σ poids×note / Σ poids×1000)`, demi
//! arrondi vers le haut, en entiers (toujours dans 0..=100) ; puis plafond :
//! au moins une clé SANS passphrase ⇒ score ≤ 70. Aucun critère évalué ⇒ pas
//! de score (« Non évaluable »), jamais 0 ni 100 par défaut.

use crate::limits::MAX_SDDL_BYTES;

/// Type d'une clé (lu dans la partie publique de l'en-tête).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    Ed25519,
    /// NIST P-256/384/521.
    Ecdsa,
    /// Refusée par Sentier (RUSTSEC-2023-0071).
    Rsa,
    /// Autre type (DSA, clé matérielle…) : non utilisable par Sentier.
    Other,
}

/// État d'une clé référencée par une session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Read {
        encrypted: bool,
        kind: KeyKind,
    },
    /// Fichier introuvable.
    Missing,
    /// Dossier, lien ou point d'analyse (non suivi).
    NotRegular,
    /// Format illisible ou non OpenSSH (PEM, PuTTY, corrompu).
    Unreadable,
    /// Chemin réseau refusé (`core::localpath`).
    NetworkRefused,
}

/// Politique de clé d'hôte d'une session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKeyMode {
    /// `StrictHostKeyChecking yes` : clé inconnue refusée sans question.
    Strict,
    /// Toute autre valeur : question à la première connexion. (Une clé
    /// CHANGÉE est toujours refusée ; la vérification ne peut pas être coupée.)
    AskFirst,
}

/// Tunnels SOCKS définis dans `tunnels.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SocksFacts {
    pub total: usize,
    pub without_auth: usize,
}

/// Entrées du calcul. `None` / liste vide = non évalué.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SecurityInputs {
    /// Clés référencées (sans doublon), dans la limite `MAX_SECURITY_KEYS`.
    pub keys: Vec<KeyState>,
    /// Clés au-delà de la limite (non évaluées).
    pub keys_over_limit: usize,
    /// Passphrases enregistrées dans le coffre DPAPI.
    pub stored_passphrases: Option<usize>,
    /// Une entrée par session évaluée.
    pub host_keys: Vec<HostKeyMode>,
    /// Windows Hello / mot de passe Windows exigé avant chaque usage d'une
    /// passphrase enregistrée (2026-12-12 : désactivable, `HelloPolicy`).
    pub access_gate: Option<bool>,
    /// 2026-12-12 : délai de grâce de Hello (minutes ; `None` ou 0 = aucun).
    pub hello_grace_min: Option<u32>,
    /// Verrouillage automatique (minutes, 0 = désactivé).
    pub autolock_min: Option<u32>,
    /// Agent jamais transmis, redirections de `ssh_config` ignorées : seul
    /// l'état des tunnels SOCKS varie.
    pub socks: Option<SocksFacts>,
    /// Confirmation du collage multiligne, OSC 52 refusé, aucun secret copié.
    pub paste_guard: Option<bool>,
    /// Journal limité à type/alias/résultat.
    pub minimal_journal: Option<bool>,
    /// Fichiers de clés et de réglages : `Some(vrai)` = accès réservé à
    /// l'utilisateur (plus SYSTEM et Administrateurs), `None` = DACL illisible.
    pub file_perms: Vec<Option<bool>>,
}

/// Critères, dans l'ordre stable d'affichage à égalité.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Criterion {
    KeyPassphrase,
    KeyStrength,
    StoredPassphrases,
    HostKeys,
    AccessGate,
    AutoLock,
    Forwarding,
    Clipboard,
    Journal,
    FilePermissions,
}

/// Poids des critères (total 100 ; poids du cahier des charges, tous
/// conservés car tous ont une contrepartie réelle, `REPRISE.md`).
pub const WEIGHTS: [(Criterion, u32); 10] = [
    (Criterion::KeyPassphrase, 25),
    (Criterion::KeyStrength, 10),
    (Criterion::StoredPassphrases, 15),
    (Criterion::HostKeys, 15),
    (Criterion::AccessGate, 10),
    (Criterion::AutoLock, 5),
    (Criterion::Forwarding, 5),
    (Criterion::Clipboard, 5),
    (Criterion::Journal, 5),
    (Criterion::FilePermissions, 5),
];

/// Seuils des niveaux : 0–39 faible, 40–69 moyen, 70–89 bon, 90–100 très bon.
pub const LEVEL_THRESHOLDS: [u8; 3] = [40, 70, 90];

/// Plafond : au moins une clé sans passphrase.
pub const CAP_UNPROTECTED_KEY: u8 = 70;

/// Notes partielles (millièmes).
pub const NOTE_FULL: u32 = 1000;
/// Clé ECDSA (courbes NIST, sensibles à la qualité de l'aléa à la signature).
pub const NOTE_ECDSA: u32 = 750;
/// Passphrases enregistrées : DPAPI + Hello, mais lisibles par tout programme
/// lancé sous le même compte Windows.
pub const NOTE_STORED_PASSPHRASES: u32 = 600;
/// Clé d'hôte inconnue acceptée après confirmation (premier usage).
pub const NOTE_HOST_ASK: u32 = 500;
/// Verrouillage automatique : ≤ 15 min plein, ≤ 60 min moitié, au-delà quart.
pub const AUTOLOCK_FULL_MAX_MIN: u32 = 15;
pub const AUTOLOCK_HALF_MAX_MIN: u32 = 60;
pub const NOTE_AUTOLOCK_HALF: u32 = 500;
pub const NOTE_AUTOLOCK_LONG: u32 = 250;
/// 2026-12-12 : Hello avec délai de grâce : ≤ 15 min trois quarts, au-delà moitié ;
/// Hello à l'ouverture seulement (interrupteur coupé) : 0.
pub const HELLO_GRACE_SHORT_MAX_MIN: u32 = 15;
pub const NOTE_HELLO_GRACE_SHORT: u32 = 750;
pub const NOTE_HELLO_GRACE_LONG: u32 = 500;

/// Note du critère « Windows Hello avant tout secret ».
#[must_use]
pub fn access_gate_note(each_connection: bool, grace_min: u32) -> u32 {
    match (each_connection, grace_min) {
        (false, _) => 0,
        (true, 0) => NOTE_FULL,
        (true, m) if m <= HELLO_GRACE_SHORT_MAX_MIN => NOTE_HELLO_GRACE_SHORT,
        (true, _) => NOTE_HELLO_GRACE_LONG,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Weak,
    Medium,
    Good,
    VeryGood,
}

/// Niveau d'un score (texte affiché à côté du nombre, jamais la couleur seule).
#[must_use]
pub fn level_of(score: u8) -> Level {
    let [medium, good, very_good] = LEVEL_THRESHOLDS;
    if score >= very_good {
        Level::VeryGood
    } else if score >= good {
        Level::Good
    } else if score >= medium {
        Level::Medium
    } else {
        Level::Weak
    }
}

/// Raison d'un critère non évalué.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotEvaluated {
    /// Aucune clé référencée par les sessions.
    NoKeys,
    /// Clés référencées, aucune lisible (absente, illisible…).
    NoReadableKey,
    /// Aucune session.
    NoSessions,
    /// Coffre inaccessible.
    VaultUnavailable,
    /// Aucune DACL lisible.
    NoPermissions,
    /// Donnée absente.
    Unknown,
}

/// Détail chiffré d'un critère (mis en mots par l'application).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    /// Éléments conformes / évalués (clés, sessions, tunnels, fichiers).
    pub good: usize,
    pub total: usize,
    /// Éléments non évalués (clés absentes, illisibles, au-delà de la limite…).
    pub skipped: usize,
    /// Valeur du réglage concerné (minutes de verrouillage, passphrases…).
    pub value: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Improve,
    NotEvaluated(NotEvaluated),
}

/// Un constat : critère, état, points (millièmes de point), détail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finding {
    pub criterion: Criterion,
    pub status: Status,
    /// Poids du critère (points possibles).
    pub weight: u32,
    /// Note 0–1000 (0 si non évalué).
    pub note: u32,
    pub counts: Counts,
}

impl Finding {
    /// Points gagnés, en millièmes de point.
    #[must_use]
    pub fn earned_milli(&self) -> u32 {
        self.weight.saturating_mul(self.note)
    }

    /// Points encore à gagner (millièmes ; 0 si non évalué).
    #[must_use]
    pub fn gain_milli(&self) -> u32 {
        match self.status {
            Status::NotEvaluated(_) => 0,
            _ => self.weight.saturating_mul(NOTE_FULL).saturating_sub(self.earned_milli()),
        }
    }

    /// Points gagnés arrondis à l'entier le plus proche (demi vers le haut).
    #[must_use]
    pub fn earned_points(&self) -> u32 {
        self.earned_milli().saturating_add(NOTE_FULL / 2) / NOTE_FULL
    }
}

/// Rapport : score (absent si rien n'est évaluable), plafond appliqué,
/// constats triés par gain possible décroissant (non évalués à la fin).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecurityReport {
    pub score: Option<u8>,
    pub level: Option<Level>,
    /// Plafond qui a réellement abaissé le score.
    pub cap: Option<u8>,
    pub findings: Vec<Finding>,
}

/// Note proportionnelle `good / total` en millièmes (total > 0).
fn ratio(good: usize, total: usize) -> u32 {
    let g = u64::try_from(good.min(total)).unwrap_or(0);
    let t = u64::try_from(total).unwrap_or(1).max(1);
    u32::try_from(g.saturating_mul(u64::from(NOTE_FULL)) / t).unwrap_or(0)
}

/// Note moyenne de notes individuelles (millièmes).
fn mean(notes: &[u32]) -> u32 {
    let n = u64::try_from(notes.len()).unwrap_or(1).max(1);
    let sum: u64 = notes.iter().map(|&x| u64::from(x)).sum();
    u32::try_from(sum / n).unwrap_or(0)
}

fn strength(kind: KeyKind) -> u32 {
    match kind {
        KeyKind::Ed25519 => NOTE_FULL,
        KeyKind::Ecdsa => NOTE_ECDSA,
        KeyKind::Rsa | KeyKind::Other => 0,
    }
}

/// Note du verrouillage automatique selon le délai (minutes).
#[must_use]
pub fn autolock_note(min: u32) -> u32 {
    match min {
        0 => 0,
        m if m <= AUTOLOCK_FULL_MAX_MIN => NOTE_FULL,
        m if m <= AUTOLOCK_HALF_MAX_MIN => NOTE_AUTOLOCK_HALF,
        _ => NOTE_AUTOLOCK_LONG,
    }
}

/// Note et détail d'un critère, ou raison de non-évaluation.
fn evaluate(c: Criterion, i: &SecurityInputs) -> Result<(u32, Counts), NotEvaluated> {
    let readable: Vec<(bool, KeyKind)> = i
        .keys
        .iter()
        .filter_map(|k| match *k {
            KeyState::Read { encrypted, kind } => Some((encrypted, kind)),
            _ => None,
        })
        .collect();
    let skipped_keys = i.keys.len().saturating_sub(readable.len()).saturating_add(i.keys_over_limit);
    let keys_or = |f: &dyn Fn() -> (u32, Counts)| {
        if readable.is_empty() {
            Err(if i.keys.is_empty() && i.keys_over_limit == 0 {
                NotEvaluated::NoKeys
            } else {
                NotEvaluated::NoReadableKey
            })
        } else {
            Ok(f())
        }
    };
    let constant = |v: Option<bool>| match v {
        Some(ok) => Ok((if ok { NOTE_FULL } else { 0 }, Counts::default())),
        None => Err(NotEvaluated::Unknown),
    };
    match c {
        Criterion::KeyPassphrase => keys_or(&|| {
            let good = readable.iter().filter(|(e, _)| *e).count();
            let counts = Counts { good, total: readable.len(), skipped: skipped_keys, value: 0 };
            (ratio(good, readable.len()), counts)
        }),
        Criterion::KeyStrength => keys_or(&|| {
            let notes: Vec<u32> = readable.iter().map(|(_, k)| strength(*k)).collect();
            let good = notes.iter().filter(|&&n| n == NOTE_FULL).count();
            (mean(&notes), Counts { good, total: readable.len(), skipped: skipped_keys, value: 0 })
        }),
        Criterion::StoredPassphrases => match i.stored_passphrases {
            None => Err(NotEvaluated::VaultUnavailable),
            Some(n) => {
                let value = u32::try_from(n).unwrap_or(u32::MAX);
                Ok((
                    if n == 0 { NOTE_FULL } else { NOTE_STORED_PASSPHRASES },
                    Counts { value, ..Counts::default() },
                ))
            }
        },
        Criterion::HostKeys => {
            if i.host_keys.is_empty() {
                return Err(NotEvaluated::NoSessions);
            }
            let notes: Vec<u32> = i
                .host_keys
                .iter()
                .map(|m| match m {
                    HostKeyMode::Strict => NOTE_FULL,
                    HostKeyMode::AskFirst => NOTE_HOST_ASK,
                })
                .collect();
            let good = i.host_keys.iter().filter(|m| **m == HostKeyMode::Strict).count();
            Ok((mean(&notes), Counts { good, total: notes.len(), ..Counts::default() }))
        }
        Criterion::AccessGate => match i.access_gate {
            None => Err(NotEvaluated::Unknown),
            Some(each) => {
                let grace = if each { i.hello_grace_min.unwrap_or(0) } else { 0 };
                Ok((access_gate_note(each, grace), Counts { value: grace, ..Counts::default() }))
            }
        },
        Criterion::AutoLock => match i.autolock_min {
            None => Err(NotEvaluated::Unknown),
            Some(m) => Ok((autolock_note(m), Counts { value: m, ..Counts::default() })),
        },
        Criterion::Forwarding => match i.socks {
            None => Err(NotEvaluated::Unknown),
            Some(s) => {
                let without = s.without_auth.min(s.total);
                let good = s.total.saturating_sub(without);
                let note = if s.total == 0 { NOTE_FULL } else { ratio(good, s.total) };
                Ok((note, Counts { good, total: s.total, ..Counts::default() }))
            }
        },
        Criterion::Clipboard => constant(i.paste_guard),
        Criterion::Journal => constant(i.minimal_journal),
        Criterion::FilePermissions => {
            let known: Vec<bool> = i.file_perms.iter().filter_map(|p| *p).collect();
            if known.is_empty() {
                return Err(NotEvaluated::NoPermissions);
            }
            let good = known.iter().filter(|&&b| b).count();
            let skipped = i.file_perms.len().saturating_sub(known.len());
            Ok((ratio(good, known.len()), Counts { good, total: known.len(), skipped, value: 0 }))
        }
    }
}

/// Calcule le bilan (fonction pure).
#[must_use]
pub fn score(i: &SecurityInputs) -> SecurityReport {
    let mut findings: Vec<Finding> = WEIGHTS
        .iter()
        .map(|&(criterion, weight)| match evaluate(criterion, i) {
            Ok((note, counts)) => {
                let note = note.min(NOTE_FULL);
                let status = if note == NOTE_FULL { Status::Ok } else { Status::Improve };
                Finding { criterion, status, weight, note, counts }
            }
            Err(r) => Finding {
                criterion,
                status: Status::NotEvaluated(r),
                weight,
                note: 0,
                counts: Counts::default(),
            },
        })
        .collect();
    let evaluated = findings.iter().filter(|f| !matches!(f.status, Status::NotEvaluated(_)));
    let (earned, possible) = evaluated.fold((0u64, 0u64), |(e, p), f| {
        (
            e.saturating_add(u64::from(f.earned_milli())),
            p.saturating_add(u64::from(f.weight) * u64::from(NOTE_FULL)),
        )
    });
    let raw = (possible > 0).then(|| {
        let s = earned.saturating_mul(100).saturating_add(possible / 2) / possible;
        u8::try_from(s.min(100)).unwrap_or(100)
    });
    let unprotected = i.keys.iter().any(|k| matches!(k, KeyState::Read { encrypted: false, .. }));
    let (score, cap) = match raw {
        Some(s) if unprotected && s > CAP_UNPROTECTED_KEY => {
            (Some(CAP_UNPROTECTED_KEY), Some(CAP_UNPROTECTED_KEY))
        }
        other => (other, None),
    };
    // Gain possible décroissant ; à égalité, poids puis ordre des critères ;
    // les non évalués à la fin.
    findings.sort_by(|a, b| {
        let ne = |f: &Finding| matches!(f.status, Status::NotEvaluated(_));
        ne(a)
            .cmp(&ne(b))
            .then(b.gain_milli().cmp(&a.gain_milli()))
            .then(b.weight.cmp(&a.weight))
            .then(a.criterion.cmp(&b.criterion))
    });
    SecurityReport { score, level: score.map(level_of), cap, findings }
}

/// SID « bien connus » autorisés sur un fichier privé : SYSTEM, Administrateurs,
/// droits du propriétaire (formes abrégées SDDL et numériques).
const ALLOWED_SIDS: [&str; 5] = ["SY", "BA", "OW", "S-1-5-18", "S-1-5-32-544"];

/// `LA` (compte Administrateur intégré, RID 500) : Windows écrit sous cet alias le
/// SID de l'utilisateur quand c'est CE compte (runner de la CI). 7.1.1 (audit R1-3,
/// choix de l'utilisateur) : admis seulement dans ce cas ; pour tout autre
/// utilisateur, `LA` est un tiers (règle d'OpenSSH : utilisateur, SYSTEM, Administrateurs).
fn is_la_self(sid: &str, user_sid: &str) -> bool {
    sid.eq_ignore_ascii_case("LA") && user_sid.starts_with("S-1-5-21-") && user_sid.ends_with("-500")
}

/// Analyse PURE d'une DACL au format SDDL (`D:…`) : `Some(vrai)` si aucune
/// entrée « autoriser » ne donne d'accès à un autre principal que
/// l'utilisateur `user_sid`, SYSTEM ou les Administrateurs (règle d'OpenSSH
/// pour Windows) ; `None` si le texte est illisible ou plus long que
/// `MAX_SDDL_BYTES`. Les entrées « refuser » et « héritage seulement » (`IO`)
/// sont ignorées ; toute autre entrée compte comme un accès (prudence).
#[must_use]
pub fn dacl_user_only(sddl: &str, user_sid: &str) -> Option<bool> {
    if sddl.len() > MAX_SDDL_BYTES || user_sid.is_empty() {
        return None;
    }
    let start = sddl.find("D:")?;
    // V7 (audit) : propriétaire (`O:<sid>` avant la DACL, s'il a été demandé) :
    // un AUTRE compte propriétaire peut réécrire la DACL (droit implicite
    // WRITE_DAC, et l'ACE « droits du propriétaire » `OW` lui revient) → pas
    // « utilisateur seul ». Règle d'OpenSSH : utilisateur, SYSTEM, Administrateurs.
    if let Some(o) = sddl.get(..start)?.strip_prefix("O:") {
        let owner_ok = o.eq_ignore_ascii_case(user_sid)
            || is_la_self(o, user_sid)
            || ["SY", "BA", "S-1-5-18", "S-1-5-32-544"].iter().any(|a| o.eq_ignore_ascii_case(a));
        if !owner_ok {
            return Some(false);
        }
    }
    let dacl = sddl.get(start.checked_add(2)?..)?;
    // Fin de la DACL : début d'une SACL éventuelle.
    let dacl = dacl.split("S:").next().unwrap_or(dacl);
    if dacl.starts_with("NO_ACCESS_CONTROL") {
        return Some(false);
    }
    let first = dacl.find('(').unwrap_or(dacl.len());
    // Drapeaux de la DACL : lettres seulement (P, AI, AR…).
    if !dacl.get(..first)?.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    let mut rest = dacl.get(first..)?;
    let mut open = false;
    while !rest.is_empty() {
        let inner = rest.strip_prefix('(')?;
        let end = inner.find(')')?;
        let ace = inner.get(..end)?;
        rest = inner.get(end.checked_add(1)?..)?;
        let fields: Vec<&str> = ace.split(';').collect();
        // type;drapeaux;droits;objet;objet hérité;SID (les ACE conditionnelles,
        // plus longues, sont traitées par le cas « autre type » ci-dessous).
        let (ty, flags, sid) = match fields.as_slice() {
            [ty, flags, _, _, _, sid, ..] => (*ty, *flags, *sid),
            _ => return None,
        };
        // V7 : drapeaux lus par PAIRES (« CIOI » ne contient pas « IO » héritage seul).
        let inherit_only = flags.as_bytes().chunks(2).any(|c| c == b"IO");
        if ty == "D" || ty == "OD" || inherit_only {
            continue;
        }
        let allowed = sid.eq_ignore_ascii_case(user_sid)
            || is_la_self(sid, user_sid)
            || ALLOWED_SIDS.iter().any(|a| sid.eq_ignore_ascii_case(a));
        if !allowed {
            open = true;
        }
    }
    Some(!open)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Rng;

    const ED_OK: KeyState = KeyState::Read { encrypted: true, kind: KeyKind::Ed25519 };
    const ED_PLAIN: KeyState = KeyState::Read { encrypted: false, kind: KeyKind::Ed25519 };

    /// Tout au mieux : tous les critères évalués et pleins.
    fn best() -> SecurityInputs {
        SecurityInputs {
            keys: vec![ED_OK, ED_OK],
            keys_over_limit: 0,
            stored_passphrases: Some(0),
            host_keys: vec![HostKeyMode::Strict; 3],
            access_gate: Some(true),
            hello_grace_min: Some(0),
            autolock_min: Some(5),
            socks: Some(SocksFacts { total: 1, without_auth: 0 }),
            paste_guard: Some(true),
            minimal_journal: Some(true),
            file_perms: vec![Some(true); 4],
        }
    }

    /// Tout au pire.
    fn worst() -> SecurityInputs {
        SecurityInputs {
            keys: vec![KeyState::Read { encrypted: false, kind: KeyKind::Rsa }],
            keys_over_limit: 0,
            stored_passphrases: Some(3),
            host_keys: vec![HostKeyMode::AskFirst],
            access_gate: Some(false),
            hello_grace_min: Some(60),
            autolock_min: Some(0),
            socks: Some(SocksFacts { total: 2, without_auth: 2 }),
            paste_guard: Some(false),
            minimal_journal: Some(false),
            file_perms: vec![Some(false)],
        }
    }

    fn find(r: &SecurityReport, c: Criterion) -> Finding {
        *r.findings.iter().find(|f| f.criterion == c).unwrap()
    }

    #[test]
    fn v61_weights_total_100_and_levels() {
        assert_eq!(WEIGHTS.iter().map(|w| w.1).sum::<u32>(), 100);
        for (s, l) in [
            (0, Level::Weak),
            (39, Level::Weak),
            (40, Level::Medium),
            (69, Level::Medium),
            (70, Level::Good),
            (89, Level::Good),
            (90, Level::VeryGood),
            (100, Level::VeryGood),
        ] {
            assert_eq!(level_of(s), l, "{s}");
        }
    }

    /// V7 (audit, revue V6/V6.1) : PLANCHER RÉEL. La collecte
    /// (`app/src/controller/security.rs`) fixe toujours Windows Hello, presse-
    /// papiers et journal à `Some(true)` (fonctions sans réglage) : 20 points
    /// acquis par conception. Pire configuration RÉELLE = 37 (la V6.1
    /// documentait 17, valeur du cas théorique où ces 3 critères échouent).
    /// Calcul : 15×600 + 15×500 + 10×1000 + 5×1000 + 5×1000 = 36 500 ‰·pt
    /// sur 100 000 → 36,5 → 37 (demi arrondi vers le haut).
    /// 7.1.1 (2026-12-12) : Windows Hello à la connexion devient un RÉGLAGE ; le
    /// plancher réel est donc 27 (Hello coupé : 36,5 − 10 = 26,5 → 27) ; il
    /// reste 37 tant que Hello est redemandé à chaque connexion sans délai.
    #[test]
    fn v7_real_floor_is_37() {
        let mut i = worst();
        i.access_gate = Some(true);
        i.hello_grace_min = Some(0);
        i.paste_guard = Some(true);
        i.minimal_journal = Some(true);
        let r = score(&i);
        assert_eq!(r.score, Some(37));
        assert_eq!(r.level, Some(Level::Weak));
        i.access_gate = Some(false);
        assert_eq!(score(&i).score, Some(27), "plancher réel avec Hello coupé");
        // Le cas théorique (critères fixés à faux, impossible dans Sentier) reste 17.
        assert_eq!(score(&worst()).score, Some(17));
    }

    /// 7.1.1 : note graduée de « Windows Hello avant tout secret » ; délai
    /// ignoré quand l'interrupteur est coupé ; non évalué reste non évalué.
    #[test]
    fn v711_access_gate_graded() {
        for (each, grace, want) in [
            (true, 0, NOTE_FULL),
            (true, 5, NOTE_HELLO_GRACE_SHORT),
            (true, 15, NOTE_HELLO_GRACE_SHORT),
            (true, 16, NOTE_HELLO_GRACE_LONG),
            (true, 60, NOTE_HELLO_GRACE_LONG),
            (true, u32::MAX, NOTE_HELLO_GRACE_LONG),
            (false, 0, 0),
            (false, 60, 0),
        ] {
            assert_eq!(access_gate_note(each, grace), want, "{each} {grace}");
            let i = SecurityInputs { access_gate: Some(each), hello_grace_min: Some(grace), ..best() };
            let f = find(&score(&i), Criterion::AccessGate);
            assert_eq!(f.note, want, "{each} {grace}");
            assert_eq!(f.counts.value, if each { grace } else { 0 });
        }
        let i = SecurityInputs { access_gate: Some(true), hello_grace_min: None, ..best() };
        assert_eq!(find(&score(&i), Criterion::AccessGate).note, NOTE_FULL, "délai absent = aucun");
        let i = SecurityInputs { access_gate: None, hello_grace_min: Some(60), ..best() };
        assert!(matches!(
            find(&score(&i), Criterion::AccessGate).status,
            Status::NotEvaluated(NotEvaluated::Unknown)
        ));
        // Meilleur réglage = 100 ; délai de 60 min = 95 ; coupé = 90.
        assert_eq!(score(&best()).score, Some(100));
        assert_eq!(score(&SecurityInputs { hello_grace_min: Some(60), ..best() }).score, Some(95));
        assert_eq!(score(&SecurityInputs { access_gate: Some(false), ..best() }).score, Some(90));
    }

    /// Tableau de cas : maximum, minimum théorique, valeurs partielles.
    #[test]
    fn v61_table_of_cases() {
        let r = score(&best());
        assert_eq!((r.score, r.level, r.cap), (Some(100), Some(Level::VeryGood), None));
        assert!(r.findings.iter().all(|f| f.status == Status::Ok));
        // Pire : passphrases enregistrées (600) et clés d'hôte « question » (500)
        // gardent une part des points : plancher = (15×600 + 15×500) / 100 000
        // → 16,5 → 17 (aucune configuration réelle ne peut descendre plus bas
        // pour ces deux critères).
        let r = score(&worst());
        assert_eq!(r.score, Some(17));
        assert_eq!(r.level, Some(Level::Weak));
        assert_eq!(r.cap, None, "le plafond n'abaisse rien sous 70");
        // Partiels : ECDSA 750, verrouillage 30 min (moitié), 1 SOCKS sur 2 sans
        // authentification, 1 fichier sur 2 trop ouvert.
        let mut i = best();
        i.keys = vec![KeyState::Read { encrypted: true, kind: KeyKind::Ecdsa }];
        i.autolock_min = Some(30);
        i.socks = Some(SocksFacts { total: 2, without_auth: 1 });
        i.file_perms = vec![Some(true), Some(false)];
        let r = score(&i);
        // 100 − 10×0,25 − 5×0,5 − 5×0,5 − 5×0,5 = 90
        assert_eq!(r.score, Some(90));
        assert_eq!(find(&r, Criterion::AutoLock).note, 500);
        assert_eq!(find(&r, Criterion::KeyStrength).earned_points(), 8);
        // Verrouillage : paliers.
        for (m, n) in [(0, 0), (1, 1000), (15, 1000), (16, 500), (60, 500), (61, 250), (240, 250)] {
            assert_eq!(autolock_note(m), n, "{m} min");
        }
        // Arrondi documenté : demi vers le haut.
        let mut i = best();
        i.keys = vec![ED_OK, ED_OK, KeyState::Read { encrypted: true, kind: KeyKind::Rsa }];
        // force 2/3 → 666 ‰ × 10 = 6,66 → perte 3,34 → 96,66 → 97
        assert_eq!(score(&i).score, Some(97));
    }

    /// Plafond : une clé sans passphrase ⇒ ≤ 70, affiché seulement s'il abaisse.
    #[test]
    fn v61_cap_unprotected_key() {
        let mut i = best();
        i.keys = vec![ED_OK, ED_OK, ED_OK, ED_PLAIN];
        let r = score(&i);
        assert_eq!((r.score, r.cap), (Some(70), Some(70)));
        assert_eq!(
            find(&r, Criterion::KeyPassphrase).counts,
            Counts { good: 3, total: 4, skipped: 0, value: 0 }
        );
        // Clé non lisible : pas de plafond (on ne sait pas).
        let mut i = best();
        i.keys = vec![ED_OK, KeyState::Missing, KeyState::Unreadable];
        let r = score(&i);
        assert_eq!((r.score, r.cap), (Some(100), None));
        assert_eq!(find(&r, Criterion::KeyPassphrase).counts.skipped, 2);
    }

    /// Critères non évalués : listés avec leur raison, retirés du calcul
    /// (règle de trois) ; entrées vides : aucun score.
    #[test]
    fn v61_not_evaluated_redistributed_and_empty() {
        let r = score(&SecurityInputs::default());
        assert_eq!((r.score, r.level, r.cap), (None, None, None));
        assert_eq!(r.findings.len(), 10);
        assert!(r.findings.iter().all(|f| matches!(f.status, Status::NotEvaluated(_))));
        // Sans clé ni session : 60 points évaluables, tous pleins → 100.
        let mut i = best();
        i.keys.clear();
        i.host_keys.clear();
        let r = score(&i);
        assert_eq!(r.score, Some(100));
        assert_eq!(find(&r, Criterion::KeyPassphrase).status, Status::NotEvaluated(NotEvaluated::NoKeys));
        assert_eq!(find(&r, Criterion::HostKeys).status, Status::NotEvaluated(NotEvaluated::NoSessions));
        // Les non évalués sont en fin de liste.
        let firsts: Vec<_> = r.findings.iter().take(6).map(|f| f.status).collect();
        assert!(firsts.iter().all(|s| !matches!(s, Status::NotEvaluated(_))));
        // Règle de trois : seul le verrouillage (5 pts) évalué à moitié → 50.
        let i = SecurityInputs { autolock_min: Some(30), ..SecurityInputs::default() };
        assert_eq!(score(&i).score, Some(50));
        // Clés toutes illisibles : raison distincte.
        let i = SecurityInputs { keys: vec![KeyState::Missing], keys_over_limit: 3, ..best() };
        let r = score(&i);
        assert_eq!(
            find(&r, Criterion::KeyPassphrase).status,
            Status::NotEvaluated(NotEvaluated::NoReadableKey)
        );
        let i = SecurityInputs { stored_passphrases: None, file_perms: vec![None], ..best() };
        let r = score(&i);
        assert_eq!(
            find(&r, Criterion::StoredPassphrases).status,
            Status::NotEvaluated(NotEvaluated::VaultUnavailable)
        );
        assert_eq!(
            find(&r, Criterion::FilePermissions).status,
            Status::NotEvaluated(NotEvaluated::NoPermissions)
        );
        assert_eq!(r.score, Some(100));
    }

    /// Tri : gain possible décroissant.
    #[test]
    fn v61_sorted_by_gain() {
        let mut i = best();
        i.autolock_min = Some(0); // gain 5
        i.stored_passphrases = Some(1); // gain 6
        i.host_keys = vec![HostKeyMode::AskFirst]; // gain 7,5
        let r = score(&i);
        let order: Vec<Criterion> = r.findings.iter().take(3).map(|f| f.criterion).collect();
        assert_eq!(order, [Criterion::HostKeys, Criterion::StoredPassphrases, Criterion::AutoLock]);
        for w in r.findings.windows(2) {
            if let [a, b] = w {
                assert!(a.gain_milli() >= b.gain_milli() || matches!(b.status, Status::NotEvaluated(_)));
            }
        }
    }

    fn random_inputs(rng: &mut Rng) -> SecurityInputs {
        let pick = |rng: &mut Rng, n: u64| usize::try_from(rng.below(n)).unwrap();
        let kinds = [KeyKind::Ed25519, KeyKind::Ecdsa, KeyKind::Rsa, KeyKind::Other];
        let keys = (0..pick(rng, 5))
            .map(|_| match pick(rng, 6) {
                0 => KeyState::Missing,
                1 => KeyState::Unreadable,
                _ => KeyState::Read { encrypted: rng.below(2) == 0, kind: kinds[pick(rng, 4)] },
            })
            .collect();
        let opt = |rng: &mut Rng| match rng.below(3) {
            0 => None,
            1 => Some(false),
            _ => Some(true),
        };
        let total = pick(rng, 4);
        SecurityInputs {
            keys,
            keys_over_limit: pick(rng, 2),
            stored_passphrases: (rng.below(4) != 0).then(|| pick(rng, 3)),
            host_keys: (0..pick(rng, 4))
                .map(|_| if rng.below(2) == 0 { HostKeyMode::Strict } else { HostKeyMode::AskFirst })
                .collect(),
            access_gate: opt(rng),
            hello_grace_min: (rng.below(4) != 0)
                .then(|| [0, 5, 15, 60, 7][usize::try_from(rng.below(5)).unwrap()]),
            autolock_min: (rng.below(4) != 0).then(|| u32::try_from(rng.below(300)).unwrap()),
            socks: (rng.below(4) != 0)
                .then(|| SocksFacts { total, without_auth: pick(rng, u64::try_from(total).unwrap() + 1) }),
            paste_guard: opt(rng),
            minimal_journal: opt(rng),
            file_perms: (0..pick(rng, 4)).map(|_| opt(rng)).collect(),
        }
    }

    /// Améliorations possibles d'un critère évalué (jamais de passage
    /// « non évalué » → « évalué »).
    fn improve(i: &SecurityInputs, which: usize, rng: &mut Rng) -> SecurityInputs {
        let mut j = i.clone();
        match which {
            0 => {
                if let Some(k) =
                    j.keys.iter_mut().find(|k| matches!(k, KeyState::Read { encrypted: false, .. }))
                {
                    if let KeyState::Read { kind, .. } = *k {
                        *k = KeyState::Read { encrypted: true, kind };
                    }
                }
            }
            1 => {
                if let Some(k) = j.keys.iter_mut().find(|k| matches!(k, KeyState::Read { .. })) {
                    if let KeyState::Read { encrypted, .. } = *k {
                        *k = KeyState::Read { encrypted, kind: KeyKind::Ed25519 };
                    }
                }
            }
            2 => j.stored_passphrases = j.stored_passphrases.map(|_| 0),
            3 => {
                if let Some(m) = j.host_keys.iter_mut().find(|m| **m == HostKeyMode::AskFirst) {
                    *m = HostKeyMode::Strict;
                }
            }
            4 => {
                j.access_gate = j.access_gate.map(|_| true);
                j.hello_grace_min = j.hello_grace_min.map(|_| 0);
            }
            5 => {
                j.autolock_min = j.autolock_min.map(|m| match m {
                    0 => u32::try_from(rng.below(240)).unwrap().saturating_add(1),
                    m if m > AUTOLOCK_FULL_MAX_MIN => m.min(AUTOLOCK_HALF_MAX_MIN).min(m) / 2 + 1,
                    m => m,
                });
            }
            6 => {
                if let Some(s) = &mut j.socks {
                    s.without_auth = s.without_auth.saturating_sub(1);
                }
            }
            7 => j.paste_guard = j.paste_guard.map(|_| true),
            8 => j.minimal_journal = j.minimal_journal.map(|_| true),
            _ => {
                if let Some(p) = j.file_perms.iter_mut().find(|p| **p == Some(false)) {
                    *p = Some(true);
                }
            }
        }
        j
    }

    /// Monotonie (améliorer un critère ne baisse jamais le score) et bornes
    /// 0..=100 sur 20 000 entrées pseudo-aléatoires.
    #[test]
    fn v61_monotonic_and_bounded() {
        let mut rng = Rng::new(0x5EC);
        for _ in 0..20_000 {
            let i = random_inputs(&mut rng);
            let r = score(&i);
            if let Some(s) = r.score {
                assert!(s <= 100);
                assert_eq!(r.level, Some(level_of(s)));
            }
            for f in &r.findings {
                assert!(f.note <= NOTE_FULL && f.earned_milli() <= f.weight * NOTE_FULL);
            }
            let which = usize::try_from(rng.below(10)).unwrap();
            let j = improve(&i, which, &mut rng);
            let r2 = score(&j);
            assert_eq!(r.score.is_some(), r2.score.is_some());
            assert!(r2.score >= r.score, "critère {which} : {:?} → {:?}\n{i:?}\n{j:?}", r.score, r2.score);
        }
    }

    #[test]
    fn v7_dacl_owner_and_flag_pairs() {
        let me = "S-1-5-21-1-2-3-1001";
        let dacl = format!("D:P(A;;FA;;;{me})(A;;FA;;;SY)");
        // Propriétaire : moi, SYSTEM, Administrateurs → inchangé.
        for o in [me, "SY", "BA", "S-1-5-18", "S-1-5-32-544"] {
            assert_eq!(dacl_user_only(&format!("O:{o}{dacl}"), me), Some(true), "{o}");
        }
        // Avant V7 : propriétaire ignoré → `Some(true)` à tort.
        assert_eq!(dacl_user_only(&format!("O:S-1-5-21-1-2-3-1002{dacl}"), me), Some(false));
        assert_eq!(dacl_user_only(&format!("O:WD{dacl}"), me), Some(false));
        // Sans propriétaire (DACL seule) : règle V6.1 inchangée.
        assert_eq!(dacl_user_only(&dacl, me), Some(true));
        // Drapeaux lus par paires : « CI OI » n'est PAS « héritage seul » (avant V7 :
        // `contains("IO")` l'ignorait à tort) ; « OI CI IO » l'est.
        assert_eq!(dacl_user_only(&format!("{dacl}(A;CIOI;FA;;;S-1-5-21-1-2-3-1002)"), me), Some(false));
        assert_eq!(dacl_user_only(&format!("{dacl}(A;OICIIO;FA;;;S-1-5-21-1-2-3-1002)"), me), Some(true));
    }

    /// Compte Administrateur intégré (RID 500) : SID écrit `LA` par Windows. Avant :
    /// ses propres fichiers jugés « ouverts » (échec de la CI, runner sous ce compte).
    #[test]
    fn dacl_builtin_admin_alias() {
        let me = "S-1-5-21-1-2-3-500";
        assert_eq!(dacl_user_only("D:P(A;;FA;;;LA)", me), Some(true));
        assert_eq!(dacl_user_only("O:LAD:P(A;;FA;;;LA)", me), Some(true));
        // 7.1.1 (audit R1-3) : pour un AUTRE utilisateur, `LA` est un tiers (avant :
        // admis pour tout utilisateur, `Some(true)`), en entrée comme en propriétaire.
        let other = "S-1-5-21-1-2-3-1001";
        assert_eq!(dacl_user_only("D:P(A;;FA;;;LA)", other), Some(false));
        assert_eq!(dacl_user_only("O:LAD:P(A;;FA;;;S-1-5-21-1-2-3-1001)", other), Some(false));
        assert_eq!(dacl_user_only("D:P(A;;FA;;;S-1-5-21-1-2-3-1001)", other), Some(true));
        // RID 500 hors domaine local (« S-1-5-21- » absent) : jamais pris pour soi.
        assert_eq!(dacl_user_only("D:P(A;;FA;;;LA)", "S-1-5-32-500"), Some(false));
        // Invité intégré (`LG`) : toujours un tiers, propriétaire ou entrée.
        assert_eq!(dacl_user_only("D:P(A;;FA;;;LA)(A;;FR;;;LG)", me), Some(false));
        assert_eq!(dacl_user_only("O:LGD:P(A;;FA;;;LA)", me), Some(false));
    }

    #[test]
    fn v61_dacl_analysis() {
        let me = "S-1-5-21-1-2-3-1001";
        for (sddl, want) in [
            ("D:P(A;;FA;;;S-1-5-21-1-2-3-1001)", Some(true)),
            ("D:PAI(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;S-1-5-21-1-2-3-1001)", Some(true)),
            ("D:AI(A;ID;FA;;;s-1-5-21-1-2-3-1001)(A;ID;FA;;;S-1-5-18)(A;ID;FA;;;S-1-5-32-544)", Some(true)),
            ("D:AI(A;ID;0x1200a9;;;BU)(A;ID;FA;;;S-1-5-21-1-2-3-1001)", Some(false)),
            ("D:(A;;FR;;;WD)", Some(false)),
            ("D:(A;;FR;;;AU)", Some(false)),
            ("D:(A;;FA;;;S-1-5-21-9-9-9-1002)", Some(false)),
            ("D:(D;;FA;;;WD)(A;;FA;;;S-1-5-21-1-2-3-1001)", Some(true)),
            ("D:(A;OICIIO;FA;;;CO)(A;;FA;;;S-1-5-21-1-2-3-1001)", Some(true)),
            ("D:NO_ACCESS_CONTROL", Some(false)),
            ("D:", Some(true)),
            ("O:BAD:(A;;FA;;;SY)S:(AU;SA;FA;;;WD)", Some(true)),
            ("", None),
            ("D:(A;;FA", None),
            ("D:(A;;FA;;)", None),
            ("D:x(A;;FA;;;SY)", None),
            ("D:(A;;FA;;;SY)junk", None),
        ] {
            assert_eq!(dacl_user_only(sddl, me), want, "{sddl}");
        }
        assert_eq!(dacl_user_only("D:(A;;FA;;;SY)", ""), None);
        // Borne : texte démesuré refusé (non évalué), aléatoire sans panique.
        let huge = format!("D:{}", "(A;;FA;;;SY)".repeat(MAX_SDDL_BYTES / 12 + 1));
        assert!(huge.len() > MAX_SDDL_BYTES);
        assert_eq!(dacl_user_only(&huge, me), None);
        let mut rng = Rng::new(9);
        for n in 0..3000 {
            let s = String::from_utf8_lossy(&rng.texty(n % 200, b"D:()A;FSYBWIO-0123456789x")).into_owned();
            let _ = dacl_user_only(&s, me);
        }
    }
}
