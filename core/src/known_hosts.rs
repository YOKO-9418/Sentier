//! Lecture, vérification et ajout d'entrées dans un fichier `known_hosts`
//! au format OpenSSH, en échouant toujours du côté sûr.
//!
//! Pris en charge : listes de motifs séparées par des virgules, `[hôte]:port`,
//! jokers `*` et `?`, négation `!motif`, hôtes hachés `|1|sel|hmac`,
//! marqueur `@revoked`. Les lignes `@cert-authority` sont ignorées (pas de
//! certificats d'hôte) et comptées. Toute ligne illisible est ignorée et
//! comptée, jamais de panique.
//!
//! Plus strict qu'OpenSSH : une clé d'un autre type que celles connues pour
//! l'hôte est traitée comme une clé CHANGÉE, pas comme une clé inconnue.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hmac::{Hmac, KeyInit, Mac};
use russh::keys::ssh_encoding::Encode;
use russh::keys::{HashAlg, PublicKey};

use crate::appfile;
use crate::limits::{CONFIG_BACKUPS_KEPT, MAX_KNOWN_HOSTS_BYTES, MAX_LINE_BYTES};
use crate::ports::FileReplacer;

type HmacSha1 = Hmac<sha1::Sha1>;

/// Longueur d'un condensat SHA-1 (hôtes hachés).
const SHA1_LEN: usize = 20;
/// Nombre maximal de suffixes `-n` essayés pour un nom de sauvegarde.
const MAX_BACKUP_SUFFIX: u32 = 1000;

/// Erreurs (messages en paire FR/EN, sans panique).
#[derive(Debug, thiserror::Error)]
pub enum KnownHostsError {
    TooLarge { path: PathBuf, max: u64 },
    Read { path: PathBuf, source: io::Error },
    Backup { path: PathBuf, source: io::Error },
    Write { path: PathBuf, source: io::Error },
    InvalidPath(PathBuf),
    InvalidHost(String),
    KeyEncoding,
    LineTooLong(usize),
}

/// V5.2 : messages en paire FR/EN (langue effective au moment de l'affichage) ;
/// le message système (`io::Error`) reste tel quel après le préfixe traduit.
impl std::fmt::Display for KnownHostsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::tr_fmt;
        let s = match self {
            Self::TooLarge { path, max } => tr_fmt!(
                "le fichier known_hosts « {} » dépasse la taille maximale autorisée ({max} octets) : \
                 il n'est ni lu ni modifié par sécurité. Réduisez-le ou déplacez-le.",
                "the known_hosts file “{}” exceeds the maximum allowed size ({max} bytes): \
                 for safety it is neither read nor modified. Shrink it or move it.",
                path.display()
            ),
            Self::Read { path, source } => tr_fmt!(
                "lecture du fichier known_hosts « {} » impossible : {source}",
                "could not read the known_hosts file “{}”: {source}",
                path.display()
            ),
            Self::Backup { path, source } => tr_fmt!(
                "sauvegarde du fichier known_hosts « {} » impossible : {source}",
                "could not back up the known_hosts file “{}”: {source}",
                path.display()
            ),
            Self::Write { path, source } => tr_fmt!(
                "écriture du fichier known_hosts « {} » impossible : {source}",
                "could not write the known_hosts file “{}”: {source}",
                path.display()
            ),
            Self::InvalidPath(p) => tr_fmt!(
                "chemin du fichier known_hosts invalide : « {} »",
                "invalid known_hosts file path: “{}”",
                p.display()
            ),
            Self::InvalidHost(h) => {
                tr_fmt!(
                    "nom d'hôte invalide pour known_hosts : {h:?}",
                    "invalid host name for known_hosts: {h:?}"
                )
            }
            Self::KeyEncoding => crate::display::tr(
                "clé publique impossible à encoder pour known_hosts",
                "could not encode the public key for known_hosts",
            )
            .to_owned(),
            Self::LineTooLong(n) => tr_fmt!(
                "entrée known_hosts trop longue ({n} octets, maximum {MAX_LINE_BYTES})",
                "known_hosts entry too long ({n} bytes, maximum {MAX_LINE_BYTES})"
            ),
        };
        f.write_str(&s)
    }
}

/// Clé connue pour un hôte (affichée en cas de changement).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownKey {
    /// Nom de l'algorithme (`ssh-ed25519`, `ssh-rsa`…).
    pub algorithm: String,
    /// Empreinte `SHA256:…`.
    pub fingerprint: String,
    /// Numéro de ligne (à partir de 1) dans le fichier.
    pub line: usize,
}

/// Verdict de vérification d'une clé d'hôte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostKeyStatus {
    /// La clé présentée est enregistrée pour cet hôte.
    Known,
    /// Aucune entrée pour cet hôte.
    Unknown,
    /// L'hôte est connu avec d'autres clés : connexion à refuser.
    Changed { expected: Vec<KnownKey> },
    /// La clé présentée est explicitement révoquée.
    Revoked,
}

/// Contenu analysé d'un fichier `known_hosts`.
#[derive(Debug, Default)]
pub struct KnownHosts {
    entries: Vec<Entry>,
    /// Lignes ignorées car illisibles (UTF-8 invalide, trop longues, mal formées).
    pub skipped: usize,
    /// Lignes `@cert-authority` ignorées.
    pub cert_authority_ignored: usize,
}

#[derive(Debug)]
struct Entry {
    revoked: bool,
    hosts: HostField,
    key: PublicKey,
    line: usize,
}

#[derive(Debug)]
pub(crate) enum HostField {
    /// `|1|base64(sel)|base64(HMAC-SHA1(sel, nom))`.
    Hashed { salt: Vec<u8>, hash: Vec<u8> },
    /// Liste de motifs (déjà en minuscules).
    Patterns(Vec<Pattern>),
}

#[derive(Debug)]
pub(crate) struct Pattern {
    negated: bool,
    glob: Vec<char>,
}

// Valeur temporaire (une par ligne lue), jamais stockée : la taille importe peu.
#[allow(clippy::large_enum_variant)]
enum ParsedLine {
    Ignored,
    Invalid,
    CertAuthority,
    Entry(Entry),
}

impl KnownHosts {
    /// Charge un fichier ; absent → ensemble vide ; trop gros → erreur.
    pub fn load(path: &Path) -> Result<Self, KnownHostsError> {
        match read_existing(path)? {
            Some(bytes) => Ok(Self::parse(&bytes)),
            None => Ok(Self::default()),
        }
    }

    /// Analyse le contenu d'un fichier (LF ou CRLF). Ne panique jamais.
    pub fn parse(bytes: &[u8]) -> Self {
        let mut kh = Self::default();
        for (idx, raw) in bytes.split(|&b| b == b'\n').enumerate() {
            let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
            // V3 B6 : ne jamais échouer « ouvert ». Une ligne trop longue est
            // analysée sur ses `MAX_LINE_BYTES` premiers octets (hôtes, type et
            // clé sont en tête ; une clé tronquée échoue à l'analyse), et un
            // commentaire non UTF-8 (Latin-1…) n'efface plus un `@revoked` ou
            // une clé connue (OpenSSH n'exige pas l'UTF-8).
            let raw = raw.get(..MAX_LINE_BYTES).unwrap_or(raw);
            let text = String::from_utf8_lossy(raw);
            match parse_line(&text, idx.saturating_add(1)) {
                ParsedLine::Ignored => {}
                ParsedLine::Invalid => kh.skipped += 1,
                ParsedLine::CertAuthority => kh.cert_authority_ignored += 1,
                ParsedLine::Entry(e) => kh.entries.push(e),
            }
        }
        kh
    }

    /// Nombre d'entrées retenues.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Entrées dont le champ d'hôtes correspond à `host`:`port`.
    fn matching<'a>(&'a self, host: &str, port: u16) -> impl Iterator<Item = &'a Entry> + 'a {
        let name = host_field(host, port);
        let chars: Vec<char> = name.chars().collect();
        self.entries.iter().filter(move |e| e.hosts.matches(&name, &chars))
    }

    /// Vérifie la clé présentée par `host`:`port` (échec du côté sûr).
    pub fn check(&self, host: &str, port: u16, key: &PublicKey) -> HostKeyStatus {
        let matching: Vec<&Entry> = self.matching(host, port).collect();
        let same = |e: &Entry| e.key.key_data() == key.key_data();
        if matching.iter().any(|e| e.revoked && same(e)) {
            return HostKeyStatus::Revoked;
        }
        let known: Vec<&Entry> = matching.into_iter().filter(|e| !e.revoked).collect();
        if known.iter().any(|e| same(e)) {
            HostKeyStatus::Known
        } else if known.is_empty() {
            HostKeyStatus::Unknown
        } else {
            let expected = known
                .iter()
                .map(|e| KnownKey {
                    algorithm: algorithm_name(&e.key),
                    fingerprint: fingerprint(&e.key),
                    line: e.line,
                })
                .collect();
            HostKeyStatus::Changed { expected }
        }
    }

    /// Algorithmes des clés connues pour l'hôte, dans l'ordre du fichier, sans doublon.
    pub fn known_algorithms(&self, host: &str, port: u16) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for e in self.matching(host, port).filter(|e| !e.revoked) {
            let alg = algorithm_name(&e.key);
            if !out.contains(&alg) {
                out.push(alg);
            }
        }
        out
    }
}

/// V7 (audit) : noms sous lesquels chercher la clé d'un hôte, et nom/port
/// d'ÉCRITURE (premier élément). Avec `HostKeyAlias`, OpenSSH enregistre et
/// cherche l'ALIAS SEUL (sans `[…]:port`) ; Sentier écrivait `[alias]:port`
/// avant la V7 : les deux formes sont lues (compatibilité), seule la forme
/// d'OpenSSH est écrite. Sans alias : `hôte` / `[hôte]:port` comme avant.
pub fn lookup_names(host_key_name: &str, port: u16, alias: bool) -> Vec<(String, u16)> {
    if alias && port != 22 {
        vec![(host_key_name.to_owned(), 22), (host_key_name.to_owned(), port)]
    } else if alias {
        vec![(host_key_name.to_owned(), 22)]
    } else {
        vec![(host_key_name.to_owned(), port)]
    }
}

/// V7 (audit) : vérification sur PLUSIEURS fichiers (fichier de l'utilisateur
/// puis fichiers en lecture seule, p. ex. `%ProgramData%\ssh\ssh_known_hosts`
/// de l'administrateur) et plusieurs noms (`lookup_names`). Échec du côté sûr :
/// une révocation n'importe où l'emporte ; puis une clé connue n'importe où ;
/// puis toute AUTRE clé connue pour l'hôte = clé changée ; sinon inconnue.
pub fn check_all(sets: &[&KnownHosts], names: &[(String, u16)], key: &PublicKey) -> HostKeyStatus {
    let mut known = false;
    let mut expected: Vec<KnownKey> = Vec::new();
    for kh in sets {
        for (n, p) in names {
            match kh.check(n, *p, key) {
                HostKeyStatus::Revoked => return HostKeyStatus::Revoked,
                HostKeyStatus::Known => known = true,
                HostKeyStatus::Changed { expected: e } => expected.extend(e),
                HostKeyStatus::Unknown => {}
            }
        }
    }
    if known {
        HostKeyStatus::Known
    } else if expected.is_empty() {
        HostKeyStatus::Unknown
    } else {
        HostKeyStatus::Changed { expected }
    }
}

/// V7 : algorithmes connus sur plusieurs fichiers et noms (ordre conservé, sans doublon).
pub fn known_algorithms_all(sets: &[&KnownHosts], names: &[(String, u16)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for kh in sets {
        for (n, p) in names {
            for a in kh.known_algorithms(n, *p) {
                if !out.contains(&a) {
                    out.push(a);
                }
            }
        }
    }
    out
}

/// Raccourci pour [`KnownHosts::load`].
pub fn load(path: &Path) -> Result<KnownHosts, KnownHostsError> {
    KnownHosts::load(path)
}

/// Empreinte `SHA256:…` d'une clé publique.
pub fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

/// Nom d'algorithme OpenSSH de la clé (`ssh-ed25519`, `ecdsa-sha2-nistp256`, `ssh-rsa`…).
pub fn algorithm_name(key: &PublicKey) -> String {
    key.algorithm().as_str().to_owned()
}

/// Nom tel qu'écrit dans `known_hosts` : `hôte` (port 22) ou `[hôte]:port`.
pub fn host_field(host: &str, port: u16) -> String {
    let host = host.to_lowercase();
    if port == 22 {
        host
    } else {
        format!("[{host}]:{port}")
    }
}

/// Ajoute une entrée en clair pour `host`:`port` à la fin du fichier.
///
/// Si le fichier existe, il est d'abord copié en `<nom>.bak-<date>` (les
/// [`CONFIG_BACKUPS_KEPT`] plus récentes sont conservées), puis réécrit de
/// façon atomique : contenu d'origine intact + nouvelle ligne, dans le style
/// de fin de ligne du fichier. Renvoie le chemin de la sauvegarde.
pub fn append(
    path: &Path,
    host: &str,
    port: u16,
    key: &PublicKey,
    replacer: &dyn FileReplacer,
) -> Result<Option<PathBuf>, KnownHostsError> {
    validate_host(host)?;
    let blob = key.key_data().encode_vec().map_err(|_| KnownHostsError::KeyEncoding)?;
    let entry =
        format!("{} {} {}", host_field(host, port), algorithm_name(key), data_encoding::BASE64.encode(&blob));
    if entry.len() > MAX_LINE_BYTES {
        return Err(KnownHostsError::LineTooLong(entry.len()));
    }

    let original = read_existing(path)?;
    let old: &[u8] = original.as_deref().unwrap_or_default();
    let eol: &[u8] = if old.windows(2).any(|w| w == b"\r\n") { b"\r\n" } else { b"\n" };
    let mut out = Vec::with_capacity(old.len().saturating_add(entry.len()).saturating_add(4));
    out.extend_from_slice(old);
    if !old.is_empty() && !old.ends_with(b"\n") {
        out.extend_from_slice(eol);
    }
    out.extend_from_slice(entry.as_bytes());
    out.extend_from_slice(eol);
    // On n'écrit jamais un fichier qu'on refuserait ensuite de relire.
    if u64::try_from(out.len()).unwrap_or(u64::MAX) > MAX_KNOWN_HOSTS_BYTES {
        return Err(KnownHostsError::TooLarge { path: path.to_path_buf(), max: MAX_KNOWN_HOSTS_BYTES });
    }

    let backup = match &original {
        Some(bytes) => Some(
            write_backup(path, bytes)
                .map_err(|source| KnownHostsError::Backup { path: path.to_path_buf(), source })?,
        ),
        None => None,
    };
    appfile::write_atomic(path, &out, replacer)
        .map_err(|source| KnownHostsError::Write { path: path.to_path_buf(), source })?;
    if backup.is_some() {
        // Rotation au mieux : un échec de suppression ne doit pas faire échouer l'ajout.
        rotate_backups(path);
    }
    Ok(backup)
}

/// Lit le fichier s'il existe (borné à [`MAX_KNOWN_HOSTS_BYTES`]).
fn read_existing(path: &Path) -> Result<Option<Vec<u8>>, KnownHostsError> {
    match appfile::read_bounded(path, MAX_KNOWN_HOSTS_BYTES) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        // `read_bounded` ne renvoie `InvalidData` que pour un fichier trop gros.
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            Err(KnownHostsError::TooLarge { path: path.to_path_buf(), max: MAX_KNOWN_HOSTS_BYTES })
        }
        Err(source) => Err(KnownHostsError::Read { path: path.to_path_buf(), source }),
    }
}

/// Refuse tout nom qui changerait le sens de la ligne écrite (séparateurs,
/// commentaires, jokers, négation, hachage, crochets, marqueurs).
fn validate_host(host: &str) -> Result<(), KnownHostsError> {
    let bad_char = |c: char| {
        c.is_whitespace() || c.is_control() || matches!(c, ',' | '#' | '*' | '?' | '!' | '|' | '[' | ']')
    };
    if host.is_empty() || host.len() > 1024 || host.starts_with('@') || host.chars().any(bad_char) {
        let shown: String = host.chars().take(64).collect();
        return Err(KnownHostsError::InvalidHost(shown));
    }
    Ok(())
}

fn parse_line(text: &str, line: usize) -> ParsedLine {
    let text = text.trim();
    if text.is_empty() || text.starts_with('#') {
        return ParsedLine::Ignored;
    }
    let mut fields = text.split_ascii_whitespace();
    let mut first = fields.next();
    let revoked = match first {
        Some("@revoked") => {
            first = fields.next();
            true
        }
        Some("@cert-authority") => return ParsedLine::CertAuthority,
        Some(m) if m.starts_with('@') => return ParsedLine::Invalid,
        _ => false,
    };
    let (Some(hosts), Some(kind), Some(b64)) = (first, fields.next(), fields.next()) else {
        return ParsedLine::Invalid;
    };
    let Some(hosts) = HostField::parse(hosts) else {
        return ParsedLine::Invalid;
    };
    let Ok(key) = russh::keys::parse_public_key_base64(b64) else {
        return ParsedLine::Invalid;
    };
    // Type annoncé incohérent avec la clé : ligne rejetée, comme OpenSSH.
    if algorithm_name(&key) != kind {
        return ParsedLine::Invalid;
    }
    ParsedLine::Entry(Entry { revoked, hosts, key, line })
}

impl HostField {
    pub(crate) fn parse(field: &str) -> Option<Self> {
        if let Some(rest) = field.strip_prefix('|') {
            // Format haché : le champ entier, jamais dans une liste.
            let (salt, hash) = rest.strip_prefix("1|")?.split_once('|')?;
            let salt = data_encoding::BASE64.decode(salt.as_bytes()).ok()?;
            let hash = data_encoding::BASE64.decode(hash.as_bytes()).ok()?;
            return (!salt.is_empty() && hash.len() == SHA1_LEN).then_some(Self::Hashed { salt, hash });
        }
        let patterns: Vec<Pattern> = field
            .split(',')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let (negated, p) = match p.strip_prefix('!') {
                    Some(rest) => (true, rest),
                    None => (false, p),
                };
                Pattern { negated, glob: p.to_lowercase().chars().collect() }
            })
            .collect();
        (!patterns.is_empty()).then_some(Self::Patterns(patterns))
    }

    /// `name` est déjà en minuscules (`hôte` ou `[hôte]:port`) ; `chars` idem.
    pub(crate) fn matches(&self, name: &str, chars: &[char]) -> bool {
        match self {
            Self::Hashed { salt, hash } => match <HmacSha1 as KeyInit>::new_from_slice(salt) {
                Ok(mut mac) => {
                    mac.update(name.as_bytes());
                    mac.verify_slice(hash).is_ok()
                }
                Err(_) => false,
            },
            Self::Patterns(patterns) => {
                let mut positive = false;
                for p in patterns {
                    if glob_match(&p.glob, chars) {
                        // Une négation qui correspond exclut la ligne entière.
                        if p.negated {
                            return false;
                        }
                        positive = true;
                    }
                }
                positive
            }
        }
    }
}

/// Correspondance `*` / `?` sans récursion (retour arrière sur la dernière étoile).
fn glob_match(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(&c) if c == '?' || Some(&c) == text.get(t) => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some((sp, st)) => {
                    p = sp + 1;
                    t = st + 1;
                    star = Some((sp, t));
                }
                None => return false,
            },
        }
    }
    pattern.get(p..).is_some_and(|rest| rest.iter().all(|&c| c == '*'))
}

/// Copie `bytes` dans `<nom>.bak-<date>[-n]`, sans jamais écraser un fichier.
pub(crate) fn write_backup(path: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let leaf = path.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, crate::display::tr("nom invalide", "invalid name"))
    })?;
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut base = leaf.to_os_string();
    base.push(format!(".bak-{}", appfile::timestamp()));
    let mut candidate = dir.join(&base);
    let mut n = 2u32;
    loop {
        // 7.1.2 : sauvegarde privée (0600 sous Unix dès la création).
        match appfile::create_new_private(&candidate) {
            Ok(mut f) => {
                let res = f.write_all(bytes).and_then(|()| f.sync_all());
                if let Err(e) = res {
                    drop(f);
                    let _ = fs::remove_file(&candidate);
                    return Err(e);
                }
                return Ok(candidate);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n <= MAX_BACKUP_SUFFIX => {
                let mut name = base.clone();
                name.push(format!("-{n}"));
                candidate = dir.join(name);
                n += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

/// Rang d'un nom `<leaf>.bak-yyyyMMdd-HHmmss[-n]` (plus grand = plus récent).
fn backup_rank(name: &str, leaf: &str) -> Option<(String, u64)> {
    let rest = name.strip_prefix(leaf)?.strip_prefix(".bak-")?;
    let stamp = rest.get(..15)?;
    let digits_ok =
        stamp.bytes().enumerate().all(|(i, b)| if i == 8 { b == b'-' } else { b.is_ascii_digit() });
    if !digits_ok {
        return None;
    }
    let n = match rest.get(15..)? {
        "" => 1,
        tail => {
            let num = tail.strip_prefix('-')?;
            if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            num.parse().unwrap_or(u64::MAX)
        }
    };
    Some((stamp.to_owned(), n))
}

/// Supprime les sauvegardes au-delà des [`CONFIG_BACKUPS_KEPT`] plus récentes.
pub(crate) fn rotate_backups(path: &Path) {
    let (Some(dir), Some(leaf)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    let mut backups: Vec<((String, u64), PathBuf)> = read
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name();
            let rank = backup_rank(name.to_str()?, leaf)?;
            Some((rank, e.path()))
        })
        .collect();
    backups.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, old) in backups.iter().skip(CONFIG_BACKUPS_KEPT) {
        let _ = fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RenameReplacer;
    use crate::testutil::{Rng, TempDir};
    use russh::keys::{Algorithm, EcdsaCurve, PrivateKey};

    const RSA_B64: &str = "AAAAB3NzaC1yc2EAAAADAQABAAABAQCevFuAVXBIo6G7BtYGv7w0guBnWeCB0Ch8N+WVuSN/ge/6JPt8wCSFuAKmD9gTqpm7rmfcfupQvRO1TbVEy78QPxT3VnoFZZJewSO5+8BMr+FPPWteQYmupn8NPopjJmKYudel3px9qwGK9fUUDl/VEzIDbgRsXAPmg61rtZtuVhDIZOuTq/CbYF8vDhcKUpGVlN04llbp9qH8wcLWuCrvWdY8XnLWzsgF/xByNtEMo0jXsfRsUgFGqflRFz27N5UHhpo0AlbXUatKOJuvI6uFelhNBGOShKEky+6ZwiK2V61oEH1ohXg/hmau2YP8YG8Ie/bp2RaybQfsdEmg37cJ";
    /// Clé et lignes produites par `ssh-keygen -H` (OpenSSH) pour
    /// `localhost` et `[LocalHost]:2222`.
    const OPENSSH_ED25519: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIJLvShMxio/qRkMecg9jiFU2FbYwOvRkfCiFGaz0e63r";
    const OPENSSH_HASHED_22: &str = "|1|n3vUl1VaMQ5k0z8q6vFdKS5wjQA=|QxjjqYQqgRgh9WMRqSKI/4VpfwM=";
    const OPENSSH_HASHED_2222: &str = "|1|v3s/PRfd5v8NGliln15E45mXq5I=|PB2gzUFuDiS+UZ8/6lbAm28n5nk=";

    fn ed() -> PublicKey {
        PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap().public_key().clone()
    }

    fn ecdsa() -> PublicKey {
        PrivateKey::random(&mut rand::rng(), Algorithm::Ecdsa { curve: EcdsaCurve::NistP256 })
            .unwrap()
            .public_key()
            .clone()
    }

    fn rsa() -> PublicKey {
        russh::keys::parse_public_key_base64(RSA_B64).unwrap()
    }

    fn b64(k: &PublicKey) -> String {
        data_encoding::BASE64.encode(&k.key_data().encode_vec().unwrap())
    }

    fn line(hosts: &str, k: &PublicKey) -> String {
        format!("{hosts} {} {}", algorithm_name(k), b64(k))
    }

    fn kh(lines: &[String]) -> KnownHosts {
        KnownHosts::parse(lines.join("\n").as_bytes())
    }

    fn hashed(salt: &[u8], name: &str) -> String {
        let mut mac = <HmacSha1 as KeyInit>::new_from_slice(salt).unwrap();
        mac.update(name.as_bytes());
        let h = mac.finalize().into_bytes();
        format!("|1|{}|{}", data_encoding::BASE64.encode(salt), data_encoding::BASE64.encode(&h))
    }

    #[test]
    fn plain_host_and_unknown() {
        let k = ed();
        let h = kh(&[line("example.com", &k)]);
        assert_eq!(h.check("example.com", 22, &k), HostKeyStatus::Known);
        assert_eq!(h.check("other.com", 22, &k), HostKeyStatus::Unknown);
        assert_eq!(h.skipped, 0);
        assert_eq!(h.len(), 1);
    }

    #[test]
    fn non_standard_port() {
        let (k1, k2) = (ed(), ed());
        let h = kh(&[line("example.com", &k1), line("[example.com]:2222", &k2)]);
        assert_eq!(h.check("example.com", 2222, &k2), HostKeyStatus::Known);
        assert_eq!(h.check("example.com", 22, &k1), HostKeyStatus::Known);
        // La ligne `example.com` (port 22) ne vaut pas pour le port 2222.
        let only22 = kh(&[line("example.com", &k1)]);
        assert_eq!(only22.check("example.com", 2222, &k1), HostKeyStatus::Unknown);
        assert_eq!(host_field("Example.COM", 22), "example.com");
        assert_eq!(host_field("Example.COM", 2222), "[example.com]:2222");
    }

    #[test]
    fn comma_list_wildcard_negation() {
        let k = ed();
        let h = kh(&[line("a.example,b.example,10.0.0.1", &k)]);
        for host in ["a.example", "b.example", "10.0.0.1"] {
            assert_eq!(h.check(host, 22, &k), HostKeyStatus::Known, "{host}");
        }
        assert_eq!(h.check("c.example", 22, &k), HostKeyStatus::Unknown);

        let h = kh(&[line("*.example.com,!bad.example.com,host?", &k), line("[*.lan]:2200", &k)]);
        assert_eq!(h.check("www.example.com", 22, &k), HostKeyStatus::Known);
        assert_eq!(h.check("bad.example.com", 22, &k), HostKeyStatus::Unknown);
        assert_eq!(h.check("host1", 22, &k), HostKeyStatus::Known);
        assert_eq!(h.check("host12", 22, &k), HostKeyStatus::Unknown);
        assert_eq!(h.check("example.com", 22, &k), HostKeyStatus::Unknown);
        assert_eq!(h.check("nas.lan", 2200, &k), HostKeyStatus::Known);
        assert_eq!(h.check("nas.lan", 22, &k), HostKeyStatus::Unknown);
        // Une négation seule ne correspond à rien.
        let h = kh(&[line("!foo", &k)]);
        assert_eq!(h.check("bar", 22, &k), HostKeyStatus::Unknown);
    }

    #[test]
    fn glob_cases() {
        let g = |p: &str, t: &str| glob_match(&p.chars().collect::<Vec<_>>(), &t.chars().collect::<Vec<_>>());
        assert!(g("*", ""));
        assert!(g("*", "abc"));
        assert!(g("a*c", "abbbc"));
        assert!(g("a*b*c", "aXbYbZc"));
        assert!(!g("a*c", "abcd"));
        assert!(g("?é?", "aéb"));
        assert!(!g("", "a"));
        assert!(g("", ""));
        assert!(g("**a**", "bab"));
    }

    #[test]
    fn hashed_entries() {
        let k = ed();
        let salt: Vec<u8> = (0u8..20).collect();
        // Vecteur calculé indépendamment (openssl dgst -sha1 -mac HMAC).
        assert_eq!(
            hashed(&salt, "localhost"),
            "|1|AAECAwQFBgcICQoLDA0ODxAREhM=|yTQeZl5r1zdHFRqF87ovBrxckvU="
        );
        let h = kh(&[line(&hashed(&salt, "localhost"), &k), line(&hashed(b"sel", "[srv]:2022"), &k)]);
        assert_eq!(h.check("localhost", 22, &k), HostKeyStatus::Known);
        assert_eq!(h.check("LOCALHOST", 22, &k), HostKeyStatus::Known);
        assert_eq!(h.check("localhost", 2222, &k), HostKeyStatus::Unknown);
        assert_eq!(h.check("srv", 2022, &k), HostKeyStatus::Known);
        assert_eq!(h.check("srv", 22, &k), HostKeyStatus::Unknown);

        // Lignes réelles produites par OpenSSH.
        let real = KnownHosts::parse(
            format!(
                "{OPENSSH_HASHED_22} ssh-ed25519 {OPENSSH_ED25519}\n{OPENSSH_HASHED_2222} ssh-ed25519 {OPENSSH_ED25519}\n"
            )
            .as_bytes(),
        );
        let ok = russh::keys::parse_public_key_base64(OPENSSH_ED25519).unwrap();
        assert_eq!(real.skipped, 0);
        assert_eq!(real.check("localhost", 22, &ok), HostKeyStatus::Known);
        assert_eq!(real.check("LocalHost", 2222, &ok), HostKeyStatus::Known);
        assert!(matches!(real.check("localhost", 22, &k), HostKeyStatus::Changed { .. }));
        assert_eq!(real.check("127.0.0.1", 22, &ok), HostKeyStatus::Unknown);

        // Hachages mal formés : ignorés et comptés.
        let bad = KnownHosts::parse(
            format!(
                "|1|zz|yy ssh-ed25519 {0}\n|2|AAAA|AAAA ssh-ed25519 {0}\n|1|AAAA|AAAA ssh-ed25519 {0}\n|1|| ssh-ed25519 {0}\n",
                b64(&k)
            )
            .as_bytes(),
        );
        assert_eq!(bad.skipped, 4);
        assert!(bad.is_empty());
    }

    #[test]
    fn case_insensitive() {
        let k = ed();
        let h = kh(&[line("MyHost.Example.COM,[NAS]:2222", &k)]);
        assert_eq!(h.check("myhost.example.com", 22, &k), HostKeyStatus::Known);
        assert_eq!(h.check("MYHOST.EXAMPLE.COM", 22, &k), HostKeyStatus::Known);
        assert_eq!(h.check("nas", 2222, &k), HostKeyStatus::Known);
    }

    #[test]
    fn changed_lists_expected_keys() {
        let (k1, k2, other) = (ed(), ecdsa(), ed());
        let h = kh(&["# commentaire".into(), line("srv", &k1), String::new(), line("srv,x", &k2)]);
        match h.check("srv", 22, &other) {
            HostKeyStatus::Changed { expected } => {
                assert_eq!(
                    expected,
                    vec![
                        KnownKey { algorithm: "ssh-ed25519".into(), fingerprint: fingerprint(&k1), line: 2 },
                        KnownKey {
                            algorithm: "ecdsa-sha2-nistp256".into(),
                            fingerprint: fingerprint(&k2),
                            line: 4
                        },
                    ]
                );
                assert!(expected.iter().all(|e| e.fingerprint.starts_with("SHA256:")));
            }
            s => panic!("attendu Changed, obtenu {s:?}"),
        }
    }

    #[test]
    fn changed_when_only_other_key_type_known() {
        let (rsa_key, ed_key) = (rsa(), ed());
        let h = kh(&[line("srv", &rsa_key)]);
        assert_eq!(h.check("srv", 22, &rsa_key), HostKeyStatus::Known);
        match h.check("srv", 22, &ed_key) {
            HostKeyStatus::Changed { expected } => {
                assert_eq!(expected.len(), 1);
                assert_eq!(expected[0].algorithm, "ssh-rsa");
            }
            s => panic!("attendu Changed, obtenu {s:?}"),
        }
    }

    #[test]
    fn revoked_wins() {
        let (k, other) = (ed(), ed());
        let h = kh(&[line("srv", &k), format!("@revoked {}", line("*", &k))]);
        assert_eq!(h.check("srv", 22, &k), HostKeyStatus::Revoked);
        assert_eq!(h.check("autre", 2222, &k), HostKeyStatus::Revoked);
        assert!(matches!(h.check("srv", 22, &other), HostKeyStatus::Changed { .. }));
        // Révocation limitée à un hôte : sans effet ailleurs.
        let h = kh(&[format!("@revoked {}", line("srv", &k)), line("autre", &k)]);
        assert_eq!(h.check("srv", 22, &k), HostKeyStatus::Revoked);
        assert_eq!(h.check("autre", 22, &k), HostKeyStatus::Known);
        // Une ligne révoquée seule ne rend pas l'hôte « connu ».
        assert_eq!(h.check("srv", 22, &other), HostKeyStatus::Unknown);
        assert!(h.known_algorithms("srv", 22).is_empty());
    }

    #[test]
    fn cert_authority_ignored() {
        let k = ed();
        let h = kh(&[format!("@cert-authority {}", line("*.example.com", &k)), "@bogus x y z".into()]);
        assert_eq!(h.cert_authority_ignored, 1);
        assert_eq!(h.skipped, 1);
        assert_eq!(h.check("a.example.com", 22, &k), HostKeyStatus::Unknown);
    }

    #[test]
    fn crlf_comments_and_comment_field() {
        let k = ed();
        let text = format!("# tête\r\n\r\n  {} commentaire libre ici\r\n\t\r\n", line("srv", &k));
        let h = KnownHosts::parse(text.as_bytes());
        assert_eq!(h.skipped, 0);
        assert_eq!(h.check("srv", 22, &k), HostKeyStatus::Known);
    }

    #[test]
    fn invalid_lines_are_counted() {
        let k = ed();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"srv\n");
        bytes.extend_from_slice(b"srv ssh-ed25519\n");
        bytes.extend_from_slice(b"srv ssh-ed25519 !!!pas-du-base64\n");
        bytes.extend_from_slice(format!("srv ssh-rsa {}\n", b64(&k)).as_bytes()); // type incohérent
        bytes.extend_from_slice(format!(", ssh-ed25519 {}\n", b64(&k)).as_bytes());
        bytes.extend_from_slice(b"@revoked\n");
        bytes.extend_from_slice(b"srv \xff\xfe ssh-ed25519\n");
        bytes.extend_from_slice(format!("{}\n", line("ok", &k)).as_bytes());
        let h = KnownHosts::parse(&bytes);
        assert_eq!(h.skipped, 7);
        assert_eq!(h.len(), 1);
        assert_eq!(h.check("ok", 22, &k), HostKeyStatus::Known);
        // Le numéro de ligne reste celui du fichier.
        assert_eq!(h.entries[0].line, 8);
    }

    #[test]
    fn random_garbage_never_panics() {
        let k = ed();
        let mut rng = Rng::new(0x5eed_4b48);
        let mut bytes = Vec::new();
        let valid = line("valide.example", &k);
        for i in 0..2000 {
            let len = usize::try_from(rng.below(200)).unwrap();
            let mut l = match i % 4 {
                0 => rng.bytes(len),
                1 => rng.texty(len, b"|1@!*?,[]:# \t\r=+/AZaz09-"),
                // Ligne valide altérée aléatoirement.
                2 => {
                    let mut v = valid.clone().into_bytes();
                    let pos = usize::try_from(rng.below(v.len() as u64)).unwrap();
                    v[pos] = rng.bytes(1)[0];
                    v
                }
                _ => format!("|1|{}|{} ssh-ed25519 {}", "A".repeat(len % 40), "B".repeat(len % 30), b64(&k))
                    .into_bytes(),
            };
            if i == 1000 {
                l = valid.clone().into_bytes();
            }
            bytes.extend_from_slice(&l);
            bytes.push(b'\n');
        }
        let h = KnownHosts::parse(&bytes);
        assert!(h.skipped > 500, "skipped = {}", h.skipped);
        assert_eq!(h.check("valide.example", 22, &k), HostKeyStatus::Known);
        // Quelques vérifications sur l'ensemble, sans panique.
        for host in ["", "a", "[x]:1", "*", "valide.example"] {
            let _ = h.check(host, 22, &k);
            let _ = h.known_algorithms(host, 65535);
        }
    }

    #[test]
    fn long_line_skipped() {
        // V3 B6 : une ligne trop longue est analysée sur sa tête (jamais
        // d'échec ouvert) ; une clé tronquée reste invalide.
        let (k, k2) = (ed(), ed());
        let long = format!("{} {}", line("srv", &k), "c".repeat(MAX_LINE_BYTES));
        let h = kh(&[long, line("srv2", &k)]);
        assert_eq!(h.skipped, 0);
        assert_eq!(h.check("srv", 22, &k), HostKeyStatus::Known);
        assert!(matches!(h.check("srv", 22, &k2), HostKeyStatus::Changed { .. }));
        assert_eq!(h.check("srv2", 22, &k), HostKeyStatus::Known);
        let cut = format!("{}{}", "h,".repeat(MAX_LINE_BYTES / 2), line("srv3", &k));
        let h = kh(&[cut]);
        assert_eq!(h.skipped, 1);
        assert_eq!(h.check("srv3", 22, &k), HostKeyStatus::Unknown);
    }

    /// V3 B6 : commentaire non UTF-8 (Latin-1) : `@revoked` et clé connue respectés.
    #[test]
    fn non_utf8_comment_never_fails_open() {
        let (k, k2) = (ed(), ed());
        let mut bytes = format!("@revoked * {} {} r", k.algorithm().as_str(), b64(&k)).into_bytes();
        bytes.extend_from_slice(b"\xE9voqu\xE9e\n");
        bytes.extend_from_slice(format!("{}\n", line("srv", &k)).as_bytes());
        let h = KnownHosts::parse(&bytes);
        assert_eq!(h.check("srv", 22, &k), HostKeyStatus::Revoked);
        let mut bytes = format!("{} r", line("srv", &k)).into_bytes();
        bytes.extend_from_slice(b"\xE9seau\n");
        let h = KnownHosts::parse(&bytes);
        assert!(matches!(h.check("srv", 22, &k2), HostKeyStatus::Changed { .. }));
        assert_eq!(h.check("srv", 22, &k), HostKeyStatus::Known);
    }

    #[test]
    fn load_missing_empty_and_oversize() {
        let d = TempDir::new("kh-load");
        let p = d.path().join("known_hosts");
        let h = load(&p).unwrap();
        assert!(h.is_empty());
        fs::write(&p, b"").unwrap();
        let h = load(&p).unwrap();
        assert!(h.is_empty());
        assert_eq!(h.skipped, 0);

        let big = vec![b'#'; usize::try_from(MAX_KNOWN_HOSTS_BYTES).unwrap() + 1];
        fs::write(&p, &big).unwrap();
        let err = load(&p).unwrap_err();
        assert!(matches!(err, KnownHostsError::TooLarge { .. }));
        assert!(err.to_string().contains("taille maximale"));
        // L'ajout est refusé aussi, sans toucher au fichier ni créer de sauvegarde.
        let err = append(&p, "srv", 22, &ed(), &RenameReplacer).unwrap_err();
        assert!(matches!(err, KnownHostsError::TooLarge { .. }));
        assert_eq!(fs::read(&p).unwrap().len(), big.len());
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    }

    fn backups(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| backup_rank(n, "known_hosts").is_some())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn append_lf_with_backup() {
        let d = TempDir::new("kh-append");
        let p = d.path().join("known_hosts");
        let old = ed();
        let original = format!("{}\n", line("ancien", &old));
        fs::write(&p, &original).unwrap();
        let k = ed();
        let bak = append(&p, "Srv.Example", 2222, &k, &RenameReplacer).unwrap().unwrap();
        assert_eq!(fs::read_to_string(&bak).unwrap(), original);
        let name = bak.file_name().unwrap().to_str().unwrap().to_owned();
        assert!(backup_rank(&name, "known_hosts").is_some(), "{name}");
        let now = fs::read_to_string(&p).unwrap();
        assert_eq!(now, format!("{original}[srv.example]:2222 ssh-ed25519 {}\n", b64(&k)));
        let h = load(&p).unwrap();
        assert_eq!(h.check("srv.example", 2222, &k), HostKeyStatus::Known);
        assert_eq!(h.check("ancien", 22, &old), HostKeyStatus::Known);
        assert_eq!(h.check("srv.example", 22, &k), HostKeyStatus::Unknown);
        // Second ajout : nouvelle sauvegarde distincte (suffixe si même seconde).
        let bak2 = append(&p, "autre", 22, &k, &RenameReplacer).unwrap().unwrap();
        assert_ne!(bak, bak2);
        assert_eq!(fs::read_to_string(&bak2).unwrap(), now);
        assert_eq!(backups(d.path()).len(), 2);
    }

    #[test]
    fn append_crlf_without_trailing_newline() {
        let d = TempDir::new("kh-crlf");
        let p = d.path().join("known_hosts");
        let original = format!("# x\r\n{}", line("ancien", &ed()));
        fs::write(&p, &original).unwrap();
        let k = rsa();
        append(&p, "srv", 22, &k, &RenameReplacer).unwrap().unwrap();
        let now = fs::read_to_string(&p).unwrap();
        assert_eq!(now, format!("{original}\r\nsrv ssh-rsa {RSA_B64}\r\n"));
        assert_eq!(load(&p).unwrap().check("srv", 22, &k), HostKeyStatus::Known);

        // LF sans fin de ligne finale.
        let p2 = d.path().join("kh2");
        fs::write(&p2, "# seul").unwrap();
        append(&p2, "srv", 22, &k, &RenameReplacer).unwrap();
        assert_eq!(fs::read_to_string(&p2).unwrap(), format!("# seul\nsrv ssh-rsa {RSA_B64}\n"));
        // Fichier vide existant : pas de ligne vide ajoutée.
        let p3 = d.path().join("kh3");
        fs::write(&p3, "").unwrap();
        assert!(append(&p3, "srv", 22, &k, &RenameReplacer).unwrap().is_some());
        assert_eq!(fs::read_to_string(&p3).unwrap(), format!("srv ssh-rsa {RSA_B64}\n"));
    }

    #[test]
    fn append_creates_dir_and_file() {
        let d = TempDir::new("kh-new");
        let p = d.path().join("a").join("b c").join("known_hosts");
        let k = ed();
        assert_eq!(append(&p, "srv", 22, &k, &RenameReplacer).unwrap(), None);
        assert_eq!(fs::read_to_string(&p).unwrap(), format!("srv ssh-ed25519 {}\n", b64(&k)));
        assert_eq!(fs::read_dir(p.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn append_rejects_bad_hosts() {
        let d = TempDir::new("kh-bad");
        let p = d.path().join("known_hosts");
        let k = ed();
        let long = "a".repeat(2000);
        for host in
            ["", "a b", "a,b", "#x", "a\tb", "*", "h?", "!h", "|1|x", "[h]", "@revoked", "x\u{7f}", &long]
        {
            let err = append(&p, host, 22, &k, &RenameReplacer).unwrap_err();
            assert!(matches!(err, KnownHostsError::InvalidHost(_)), "{host:?}");
        }
        assert!(!p.exists());
        // IPv6 accepté.
        append(&p, "::1", 2222, &k, &RenameReplacer).unwrap();
        assert_eq!(load(&p).unwrap().check("::1", 2222, &k), HostKeyStatus::Known);
    }

    #[test]
    fn backup_rotation_keeps_ten() {
        let d = TempDir::new("kh-rot");
        let p = d.path().join("known_hosts");
        fs::write(&p, "").unwrap();
        for i in 0..12 {
            fs::write(d.path().join(format!("known_hosts.bak-20200101-0000{i:02}")), "").unwrap();
        }
        fs::write(d.path().join("known_hosts.bak-20200101-000000-3"), "").unwrap();
        // Fichiers étrangers : jamais supprimés.
        let foreign =
            ["known_hosts.bak-foo", "other.bak-20200101-000000", "known_hosts.bak-20200101-000000-"];
        for f in foreign {
            fs::write(d.path().join(f), "").unwrap();
        }
        let bak = append(&p, "srv", 22, &ed(), &RenameReplacer).unwrap().unwrap();
        let kept = backups(d.path());
        assert_eq!(kept.len(), CONFIG_BACKUPS_KEPT);
        assert!(kept.contains(&bak.file_name().unwrap().to_string_lossy().into_owned()));
        assert!(kept.contains(&"known_hosts.bak-20200101-000011".to_owned()));
        assert!(!kept.contains(&"known_hosts.bak-20200101-000002".to_owned()));
        assert!(!kept.contains(&"known_hosts.bak-20200101-000000-3".to_owned()));
        for f in foreign {
            assert!(d.path().join(f).exists(), "{f}");
        }
    }

    #[test]
    fn backup_rank_ordering() {
        let r = |n: &str| backup_rank(n, "known_hosts");
        assert_eq!(r("known_hosts.bak-20240102-030405"), Some(("20240102-030405".into(), 1)));
        assert!(r("known_hosts.bak-20240102-030405-10") > r("known_hosts.bak-20240102-030405-2"));
        assert!(r("known_hosts.bak-20240102-030405-2") > r("known_hosts.bak-20240102-030405"));
        assert!(r("known_hosts.bak-20240102-030406") > r("known_hosts.bak-20240102-030405-99"));
        for bad in [
            "known_hosts.bak-2024010-030405",
            "known_hosts.bak-20240102_030405",
            "known_hosts.bak-20240102-030405-x",
            "known_hosts.bak-20240102-0304é5",
            "xknown_hosts.bak-20240102-030405",
        ] {
            assert_eq!(r(bad), None, "{bad}");
        }
    }

    #[test]
    fn known_algorithms_order_and_dedup() {
        let (e1, e2, ec, rs) = (ed(), ed(), ecdsa(), rsa());
        let h = kh(&[
            line("other", &rs),
            line("srv", &ec),
            line("srv,x", &e1),
            line("*", &e2),
            format!("@revoked {}", line("srv", &rs)),
            line("[srv]:2222", &rs),
            line("srv", &rs),
        ]);
        assert_eq!(h.known_algorithms("srv", 22), vec!["ecdsa-sha2-nistp256", "ssh-ed25519", "ssh-rsa"]);
        assert_eq!(h.known_algorithms("srv", 2222), vec!["ssh-ed25519", "ssh-rsa"]);
        assert_eq!(h.known_algorithms("nobody", 22), vec!["ssh-ed25519"]);
    }

    /// 7.1.2 E : sous Unix, `known_hosts` et ses sauvegardes en 0600 dès la création.
    #[cfg(unix)]
    #[test]
    fn v712_unix_known_hosts_and_backup_private() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let d = TempDir::new("kh-v712");
        let p = d.path().join("known_hosts");
        assert!(append(&p, "srv", 22, &ed(), &RenameReplacer).unwrap().is_none());
        assert_eq!(mode(&p), 0o600);
        let bak = append(&p, "srv2", 22, &ed(), &RenameReplacer).unwrap().unwrap();
        assert_eq!(mode(&bak), 0o600);
        assert_eq!(mode(&p), 0o600);
    }
}
