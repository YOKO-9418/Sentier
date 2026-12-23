//! Résolution des paramètres de connexion d'un alias, sémantique OpenSSH :
//!
//! - la section globale s'applique toujours ; un bloc `Host` s'applique si
//!   un motif positif correspond à l'alias tel que saisi (insensible à la
//!   casse) et qu'aucun motif nié (`!motif`) ne correspond ;
//! - la PREMIÈRE valeur obtenue l'emporte (sauf `IdentityFile`, cumulatif) ;
//! - `Match` n'est pas pris en charge : son contenu est ignoré et un
//!   avertissement est produit ;
//! - `Include` : plusieurs chemins, `~`, chemins relatifs à `~/.ssh`, jokers
//!   `*`/`?` dans tout composant (tri lexicographique), fichiers absents
//!   ignorés ; profondeur et nombre de fichiers bornés ;
//! - jetons `%…` développés une fois toutes les valeurs connues (comme
//!   OpenSSH au moment de l'usage) ; un jeton inconnu est une erreur
//!   (on échoue fermé plutôt que d'utiliser un chemin faux).
//!
//! Toute lecture est bornée (taille de fichier, longueur de ligne).

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use super::doc::{Class, ConfigFile};
use super::lex::Parsed;
use super::pattern::{has_wildcard, host_matches, wildcard_match};
use super::ConfigError;
use crate::appfile::read_bounded;
use crate::display::tr;
use crate::limits::{
    MAX_IDENTITY_FILES, MAX_INCLUDE_DEPTH, MAX_INCLUDE_FILES, MAX_PATH_BYTES, MAX_PATH_DISPLAY_BYTES,
    MAX_SSH_CONFIG_BYTES,
};
use crate::localpath::{self, PathRefused};
use crate::sanitize;
use crate::tr_fmt;

/// Avertissements conservés au plus (un fichier hostile peut en produire des
/// millions).
const MAX_WARNINGS: usize = 100;
/// Noms de directives ignorées conservés au plus.
const MAX_IGNORED: usize = 100;

/// Contexte local de résolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveContext {
    /// Dossier `~/.ssh` : contient `config`, base des `Include` relatifs.
    pub ssh_dir: PathBuf,
    /// Dossier personnel : `~`, `%d`, base des chemins de clés relatifs.
    pub home_dir: PathBuf,
    /// Utilisateur local : `User` par défaut, `%u`.
    pub local_user: String,
}

/// Valeur de `StrictHostKeyChecking`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrictHostKeyChecking {
    Yes,
    /// `no` ou `off`.
    No,
    Ask,
    AcceptNew,
}

/// Valeur de `IdentityAgent`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum IdentityAgent {
    /// Agent par défaut (absent, `SSH_AUTH_SOCK`).
    #[default]
    Default,
    /// `none` : agent désactivé.
    Disabled,
    /// Autre chemin, non interprété.
    Custom(String),
}

/// Paramètres résolus pour un alias.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// `HostName` développé, sinon l'alias.
    pub host_name: String,
    /// 22 par défaut.
    pub port: u16,
    /// Utilisateur local par défaut.
    pub user: String,
    /// Tous les `IdentityFile` applicables, développés (au plus 32).
    pub identity_files: Vec<PathBuf>,
    pub server_alive_interval: Option<u32>,
    pub server_alive_count_max: Option<u32>,
    /// Premier chemin de la première occurrence, développé.
    pub user_known_hosts_file: Option<PathBuf>,
    pub strict_host_key_checking: Option<StrictHostKeyChecking>,
    pub identities_only: bool,
    pub identity_agent: IdentityAgent,
    pub host_key_alias: Option<String>,
    pub password_authentication: Option<bool>,
    pub pubkey_authentication: Option<bool>,
    pub kbd_interactive_authentication: Option<bool>,
    /// `none` → absent.
    pub proxy_jump: Option<String>,
    /// `none` → absent. Arguments rejoints par une espace (non interprétés).
    pub proxy_command: Option<String>,
    /// Avertissements à afficher (français).
    pub warnings: Vec<String>,
    /// Directives applicables mais non prises en charge (minuscules, sans doublon).
    pub ignored_directives: Vec<String>,
}

/// Origine d'une valeur, pour signaler une erreur de développement différé.
#[derive(Debug, Clone)]
struct Origin {
    file: String,
    line: usize,
}

impl Origin {
    fn err(&self, message: String) -> ConfigError {
        ConfigError::Directive { file: self.file.clone(), line: self.line, message }
    }
}

/// Valeurs brutes collectées (première valeur gagnante).
#[derive(Debug, Default)]
struct Raw {
    host_name: Option<(String, Origin)>,
    port: Option<u16>,
    user: Option<String>,
    identity_files: Vec<(String, Origin)>,
    server_alive_interval: Option<u32>,
    server_alive_count_max: Option<u32>,
    user_known_hosts_file: Option<(String, Origin)>,
    strict_host_key_checking: Option<StrictHostKeyChecking>,
    identities_only: Option<bool>,
    identity_agent: Option<IdentityAgent>,
    host_key_alias: Option<String>,
    password_authentication: Option<bool>,
    pubkey_authentication: Option<bool>,
    kbd_interactive_authentication: Option<bool>,
    proxy_jump: Option<String>,
    proxy_command: Option<String>,
}

fn set_first<T>(slot: &mut Option<T>, value: T) {
    if slot.is_none() {
        *slot = Some(value);
    }
}

/// Résout `alias` à partir de `<ssh_dir>/config` (absent = vide).
pub fn resolve(ctx: &ResolveContext, alias: &str) -> Result<Resolved, ConfigError> {
    let main = ctx.ssh_dir.join("config");
    let doc = read_config(&main)?.unwrap_or_default();
    resolve_doc(ctx, alias, &main, &doc)
}

/// Résolution à partir d'un document déjà chargé (`path` sert aux messages).
pub(crate) fn resolve_doc(
    ctx: &ResolveContext,
    alias: &str,
    path: &Path,
    doc: &ConfigFile,
) -> Result<Resolved, ConfigError> {
    if alias.is_empty() {
        return Err(ConfigError::EmptyAlias);
    }
    let mut w = Walker {
        ctx,
        host: alias,
        raw: Raw::default(),
        warnings: Vec::new(),
        ignored: Vec::new(),
        included: 0,
    };
    w.process(path, doc, 0)?;
    w.finish()
}

/// Lit et analyse un fichier de configuration ; absent → `None`.
fn read_config(path: &Path) -> Result<Option<ConfigFile>, ConfigError> {
    let bytes = match read_bounded(path, MAX_SSH_CONFIG_BYTES) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            let p = path.display();
            return Err(ConfigError::Io { context: tr_fmt!("lecture de {p}", "reading {p}"), source: e });
        }
    };
    ConfigFile::parse(&bytes)
        .map(Some)
        .map_err(|e| ConfigError::InFile { file: path.display().to_string(), source: Box::new(e) })
}

/// Parcours des fichiers (principal et inclus).
struct Walker<'a> {
    ctx: &'a ResolveContext,
    host: &'a str,
    raw: Raw,
    warnings: Vec<String>,
    ignored: Vec<String>,
    /// Fichiers lus via `Include` (toutes profondeurs confondues).
    included: usize,
}

impl Walker<'_> {
    fn warn(&mut self, message: String) {
        match self.warnings.len() {
            n if n < MAX_WARNINGS => self.warnings.push(message),
            n if n == MAX_WARNINGS => {
                self.warnings.push(tr("Autres avertissements omis.", "Further warnings omitted.").into())
            }
            _ => {}
        }
    }

    /// Traite un fichier. Il commence « actif » (on n'inclut que depuis un
    /// contexte actif) ; ses lignes `Host`/`Match` ne changent l'état que
    /// jusqu'à sa fin : l'appelant garde le sien.
    fn process(&mut self, path: &Path, doc: &ConfigFile, depth: usize) -> Result<(), ConfigError> {
        let file = path.display().to_string();
        let mut active = true;
        for (idx, line) in doc.lines.iter().enumerate() {
            if matches!(line.class, Class::Blank | Class::Comment) {
                continue;
            }
            let n = idx.saturating_add(1);
            match line.parsed() {
                Parsed::Directive { key, args, .. } => match key.as_str() {
                    "host" => active = host_matches(&args, self.host),
                    "match" => {
                        active = false;
                        self.warn(tr_fmt!(
                            "Match non pris en charge : bloc ignoré (ligne {n} de {file})",
                            "Match not supported: block ignored (line {n} of {file})"
                        ));
                    }
                    _ if !active => {}
                    "include" => self.include(&args, &file, n, depth)?,
                    _ => self.apply(&key, &args, &Origin { file: file.clone(), line: n })?,
                },
                Parsed::Invalid(reason) => {
                    if active {
                        return Err(ConfigError::Directive {
                            file,
                            line: n,
                            message: tr_fmt!("ligne invalide ({reason})", "invalid line ({reason})"),
                        });
                    }
                    self.warn(tr_fmt!(
                        "Ligne {n} de {file} invalide ({reason}) : ignorée.",
                        "Line {n} of {file} invalid ({reason}): ignored."
                    ));
                }
                Parsed::Blank | Parsed::Comment => {}
            }
        }
        Ok(())
    }

    fn include(&mut self, args: &[String], file: &str, n: usize, depth: usize) -> Result<(), ConfigError> {
        let origin = Origin { file: file.to_owned(), line: n };
        if args.is_empty() {
            return Err(origin.err(tr("Include sans chemin", "Include without a path").into()));
        }
        let next_depth = depth.saturating_add(1);
        if next_depth > MAX_INCLUDE_DEPTH {
            return Err(ConfigError::IncludeDepth { file: file.to_owned(), max: MAX_INCLUDE_DEPTH });
        }
        for arg in args {
            // V5 : chemin réseau refusé AVANT tout accès disque (`glob`, `is_file`).
            let path = match self.include_path(arg).map_err(|m| origin.err(m))? {
                Ok(p) => p,
                Err(refused) => {
                    self.warn(refused_warning("Include", arg, refused, &origin));
                    continue;
                }
            };
            let files = if has_wildcard(arg) {
                expand_glob(&path)?
            } else if path.is_file() {
                vec![path]
            } else {
                let p = path.display();
                self.warn(tr_fmt!(
                    "Include : fichier « {p} » introuvable (ligne {n} de {file})",
                    "Include: file “{p}” not found (line {n} of {file})"
                ));
                Vec::new()
            };
            for f in files {
                self.included = self.included.saturating_add(1);
                if self.included > MAX_INCLUDE_FILES {
                    return Err(ConfigError::TooManyIncludes { max: MAX_INCLUDE_FILES });
                }
                // Disparu entre-temps : ignoré, comme un fichier absent.
                if let Some(doc) = read_config(&f)? {
                    self.process(&f, &doc, next_depth)?;
                }
            }
        }
        Ok(())
    }

    /// Chemin d'un `Include` : `~` → dossier personnel, relatif → `~/.ssh`.
    /// Erreur externe : configuration invalide ; interne : chemin refusé (V5).
    fn include_path(&self, arg: &str) -> Result<Result<PathBuf, PathRefused>, String> {
        Ok(match tilde_rest(arg)? {
            Some(rest) => localpath::join_relative(&self.ctx.home_dir, rest),
            None => localpath::resolve_under(&self.ctx.ssh_dir, arg),
        })
    }

    fn apply(&mut self, key: &str, args: &[String], origin: &Origin) -> Result<(), ConfigError> {
        let supported = matches!(
            key,
            "hostname"
                | "port"
                | "user"
                | "identityfile"
                | "serveraliveinterval"
                | "serveralivecountmax"
                | "userknownhostsfile"
                | "stricthostkeychecking"
                | "identitiesonly"
                | "identityagent"
                | "hostkeyalias"
                | "passwordauthentication"
                | "pubkeyauthentication"
                | "kbdinteractiveauthentication"
                | "proxyjump"
                | "proxycommand"
        );
        if !supported {
            if self.ignored.len() < MAX_IGNORED && !self.ignored.iter().any(|k| k == key) {
                self.ignored.push(key.to_owned());
            }
            return Ok(());
        }
        let v = match args.first() {
            Some(v) if !v.is_empty() => v.as_str(),
            _ => return Err(origin.err(tr_fmt!("valeur manquante pour {key}", "missing value for {key}"))),
        };
        let raw = &mut self.raw;
        match key {
            "hostname" => set_first(&mut raw.host_name, (v.to_owned(), origin.clone())),
            "port" => set_first(&mut raw.port, parse_port(v).map_err(|m| origin.err(m))?),
            "user" => set_first(&mut raw.user, v.to_owned()),
            "identityfile" => {
                if raw.identity_files.len() < MAX_IDENTITY_FILES {
                    raw.identity_files.push((v.to_owned(), origin.clone()));
                } else if raw.identity_files.len() == MAX_IDENTITY_FILES {
                    // Repère pour n'avertir qu'une fois.
                    raw.identity_files.push((String::new(), origin.clone()));
                    self.warn(tr_fmt!(
                        "Plus de {MAX_IDENTITY_FILES} IdentityFile : les suivants sont ignorés (ligne {} de {}).",
                        "More than {MAX_IDENTITY_FILES} IdentityFile entries: the following ones are ignored (line {} of {}).",
                        origin.line,
                        origin.file
                    ));
                }
            }
            "serveraliveinterval" => {
                set_first(&mut raw.server_alive_interval, parse_u32(key, v).map_err(|m| origin.err(m))?)
            }
            "serveralivecountmax" => {
                set_first(&mut raw.server_alive_count_max, parse_u32(key, v).map_err(|m| origin.err(m))?)
            }
            "userknownhostsfile" => set_first(&mut raw.user_known_hosts_file, (v.to_owned(), origin.clone())),
            "stricthostkeychecking" => {
                set_first(&mut raw.strict_host_key_checking, parse_strict(v).map_err(|m| origin.err(m))?)
            }
            "identitiesonly" => {
                set_first(&mut raw.identities_only, parse_bool(key, v).map_err(|m| origin.err(m))?)
            }
            "identityagent" => set_first(&mut raw.identity_agent, parse_agent(v)),
            "hostkeyalias" => set_first(&mut raw.host_key_alias, v.to_owned()),
            "passwordauthentication" => {
                set_first(&mut raw.password_authentication, parse_bool(key, v).map_err(|m| origin.err(m))?)
            }
            "pubkeyauthentication" => {
                // OpenSSH ≥ 8.9 accepte aussi `unbound` / `host-bound` (= activé).
                let b = if v.eq_ignore_ascii_case("unbound") || v.eq_ignore_ascii_case("host-bound") {
                    true
                } else {
                    parse_bool(key, v).map_err(|m| origin.err(m))?
                };
                set_first(&mut raw.pubkey_authentication, b);
            }
            "kbdinteractiveauthentication" => set_first(
                &mut raw.kbd_interactive_authentication,
                parse_bool(key, v).map_err(|m| origin.err(m))?,
            ),
            "proxyjump" => set_first(&mut raw.proxy_jump, v.to_owned()),
            // OpenSSH prend le reste de la ligne tel quel ; ici les arguments
            // décodés sont rejoints (la commande n'est pas exécutée par
            // l'application, seulement détectée).
            "proxycommand" => set_first(&mut raw.proxy_command, args.join(" ")),
            _ => {}
        }
        Ok(())
    }

    /// Développe les jetons et applique les valeurs par défaut.
    fn finish(mut self) -> Result<Resolved, ConfigError> {
        let ctx = self.ctx;
        let raw = std::mem::take(&mut self.raw);
        let host_name = match &raw.host_name {
            Some((v, origin)) => {
                expand_tokens(v, &[('h', self.host)], "HostName").map_err(|m| origin.err(m))?
            }
            None => self.host.to_owned(),
        };
        let user = raw.user.unwrap_or_else(|| ctx.local_user.clone());
        let home = ctx.home_dir.to_string_lossy().into_owned();
        let tokens = [
            ('d', home.as_str()),
            ('u', ctx.local_user.as_str()),
            ('h', host_name.as_str()),
            ('r', user.as_str()),
        ];

        let mut identity_files = Vec::with_capacity(raw.identity_files.len());
        let mut last_refused: Option<&Origin> = None;
        for (v, origin) in raw.identity_files.iter().take(MAX_IDENTITY_FILES) {
            match expand_path(v, &tokens, &ctx.home_dir, "IdentityFile").map_err(|m| origin.err(m))? {
                Ok(p) => identity_files.push(p),
                Err(refused) => {
                    self.warn(refused_warning("IdentityFile", v, refused, origin));
                    last_refused = Some(origin);
                }
            }
        }
        // V5 : toutes les clés explicites refusées → échec clair (jamais de
        // repli silencieux sur les clés par défaut).
        if let (true, Some(origin)) = (identity_files.is_empty(), last_refused) {
            return Err(origin.err(
                tr(
                    "IdentityFile : chemin réseau ou invalide refusé, aucune clé utilisable pour cette session",
                    "IdentityFile: network or invalid path refused, no usable key for this session",
                )
                .into(),
            ));
        }

        let user_known_hosts_file = match &raw.user_known_hosts_file {
            Some((v, origin)) if v.eq_ignore_ascii_case("none") => {
                self.warn(tr_fmt!(
                    "UserKnownHostsFile none non pris en charge (ligne {} de {}) : fichier par défaut utilisé.",
                    "UserKnownHostsFile none not supported (line {} of {}): default file used.",
                    origin.line,
                    origin.file
                ));
                None
            }
            Some((v, origin)) => {
                match expand_path(v, &tokens, &ctx.home_dir, "UserKnownHostsFile")
                    .map_err(|m| origin.err(m))?
                {
                    Ok(p) => Some(p),
                    Err(refused) => {
                        self.warn(refused_warning("UserKnownHostsFile", v, refused, origin));
                        None
                    }
                }
            }
            None => None,
        };

        let not_none = |v: Option<String>| v.filter(|s| !s.eq_ignore_ascii_case("none"));
        Ok(Resolved {
            host_name,
            port: raw.port.unwrap_or(22),
            identity_files,
            server_alive_interval: raw.server_alive_interval,
            server_alive_count_max: raw.server_alive_count_max,
            user_known_hosts_file,
            strict_host_key_checking: raw.strict_host_key_checking,
            identities_only: raw.identities_only.unwrap_or(false),
            identity_agent: raw.identity_agent.unwrap_or_default(),
            host_key_alias: raw.host_key_alias,
            password_authentication: raw.password_authentication,
            pubkey_authentication: raw.pubkey_authentication,
            kbd_interactive_authentication: raw.kbd_interactive_authentication,
            proxy_jump: not_none(raw.proxy_jump),
            proxy_command: not_none(raw.proxy_command),
            user,
            warnings: self.warnings,
            ignored_directives: self.ignored,
        })
    }
}

fn parse_port(v: &str) -> Result<u16, String> {
    match parse_digits::<u16>(v) {
        Some(p) if p != 0 => Ok(p),
        _ => Err(tr_fmt!(
            "port invalide « {} » (attendu : 1 à 65535)",
            "invalid port “{}” (expected: 1 to 65535)",
            shorten(v)
        )),
    }
}

fn parse_u32(key: &str, v: &str) -> Result<u32, String> {
    parse_digits::<u32>(v).ok_or_else(|| {
        tr_fmt!(
            "valeur invalide « {} » pour {key} (entier positif attendu)",
            "invalid value “{}” for {key} (positive integer expected)",
            shorten(v)
        )
    })
}

/// Entier décimal sans signe ni espace ; dépassement → `None`.
fn parse_digits<T: std::str::FromStr>(v: &str) -> Option<T> {
    if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    v.parse::<T>().ok()
}

fn parse_bool(key: &str, v: &str) -> Result<bool, String> {
    match v.to_ascii_lowercase().as_str() {
        "yes" | "true" => Ok(true),
        "no" | "false" => Ok(false),
        _ => Err(tr_fmt!(
            "valeur invalide « {} » pour {key} (yes ou no attendu)",
            "invalid value “{}” for {key} (yes or no expected)",
            shorten(v)
        )),
    }
}

fn parse_strict(v: &str) -> Result<StrictHostKeyChecking, String> {
    match v.to_ascii_lowercase().as_str() {
        "yes" | "true" => Ok(StrictHostKeyChecking::Yes),
        "no" | "false" | "off" => Ok(StrictHostKeyChecking::No),
        "ask" => Ok(StrictHostKeyChecking::Ask),
        "accept-new" => Ok(StrictHostKeyChecking::AcceptNew),
        _ => Err(tr_fmt!(
            "valeur invalide « {} » pour StrictHostKeyChecking (yes, no, ask, accept-new ou off attendu)",
            "invalid value “{}” for StrictHostKeyChecking (yes, no, ask, accept-new or off expected)",
            shorten(v)
        )),
    }
}

fn parse_agent(v: &str) -> IdentityAgent {
    if v.eq_ignore_ascii_case("none") {
        IdentityAgent::Disabled
    } else if v == "SSH_AUTH_SOCK" || v == "$SSH_AUTH_SOCK" {
        IdentityAgent::Default
    } else {
        IdentityAgent::Custom(v.to_owned())
    }
}

/// Extrait court d'une valeur pour un message d'erreur.
fn shorten(v: &str) -> String {
    const MAX: usize = 40;
    if v.chars().count() <= MAX {
        v.to_owned()
    } else {
        let mut s: String = v.chars().take(MAX).collect();
        s.push('…');
        s
    }
}

/// Remplace les jetons `%x` autorisés ; `%%` → `%`. Tout autre jeton, ou un
/// `%` final isolé, est une erreur. V3 : le résultat est borné à
/// `MAX_PATH_BYTES` (sinon `%h%h…` amplifierait la valeur jusqu'à épuiser la mémoire).
fn expand_tokens(v: &str, tokens: &[(char, &str)], directive: &str) -> Result<String, String> {
    let too_long = || {
        tr_fmt!(
            "{directive} trop long après développement des jetons ({MAX_PATH_BYTES} octets au plus)",
            "{directive} too long after token expansion ({MAX_PATH_BYTES} bytes at most)"
        )
    };
    let mut out = String::with_capacity(v.len().min(MAX_PATH_BYTES));
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        let piece: &str = if c != '%' {
            out.push(c);
            ""
        } else {
            match chars.next() {
                Some('%') => "%",
                Some(t) => match tokens.iter().find(|(k, _)| *k == t) {
                    Some((_, r)) => r,
                    None => {
                        return Err(tr_fmt!(
                            "jeton « %{t} » non pris en charge dans {directive}",
                            "token “%{t}” not supported in {directive}"
                        ))
                    }
                },
                None => {
                    return Err(tr_fmt!(
                        "« % » isolé en fin de valeur dans {directive}",
                        "lone “%” at the end of the value in {directive}"
                    ))
                }
            }
        };
        if out.len().saturating_add(piece.len()) > MAX_PATH_BYTES {
            return Err(too_long());
        }
        out.push_str(piece);
    }
    Ok(out)
}

/// `~` → `Some("")`, `~/…` (ou `~\…`) → `Some(reste)`, sans `~` → `None` ;
/// `~utilisateur` refusé.
fn tilde_rest(v: &str) -> Result<Option<&str>, String> {
    if v == "~" {
        return Ok(Some(""));
    }
    if let Some(rest) = v.strip_prefix("~/").or_else(|| v.strip_prefix("~\\")) {
        return Ok(Some(rest));
    }
    if v.starts_with('~') {
        return Err(tr_fmt!(
            "« {} » : la forme ~utilisateur n'est pas prise en charge",
            "“{}”: the ~user form is not supported",
            shorten(v)
        ));
    }
    Ok(None)
}

/// Chemin de fichier (`IdentityFile`, `UserKnownHostsFile`) : jetons, puis
/// `~`, puis chemin relatif → relatif au dossier personnel. V5 : le résultat
/// développé est contrôlé (chemin réseau refusé) AVANT toute jonction et
/// tout accès disque. Erreur externe : configuration invalide ; interne : refus.
fn expand_path(
    v: &str,
    tokens: &[(char, &str)],
    home: &Path,
    directive: &str,
) -> Result<Result<PathBuf, PathRefused>, String> {
    let s = expand_tokens(v, tokens, directive)?;
    Ok(match tilde_rest(&s)? {
        Some(rest) => localpath::join_relative(home, rest),
        None => localpath::resolve_under(home, &s),
    })
}

/// Avertissement d'un chemin refusé (V5) : valeur nettoyée et bornée.
fn refused_warning(directive: &str, value: &str, refused: PathRefused, origin: &Origin) -> String {
    tr_fmt!(
        "{directive} « {} » : {refused} (ligne {} de {}) : option ignorée.",
        "{directive} “{}”: {refused} (line {} of {}): option ignored.",
        sanitize::clean_display(&shorten(value), MAX_PATH_DISPLAY_BYTES),
        origin.line,
        sanitize::clean_display(&origin.file, MAX_PATH_DISPLAY_BYTES)
    )
}

/// Développe les jokers `*`/`?` de chaque composant. Comme `glob(3)`, un
/// joker ne correspond pas à un nom commençant par `.` (sauf motif commençant
/// par `.`). Résultat : fichiers uniquement, triés. Au-delà de
/// `MAX_INCLUDE_FILES` candidats à une étape : erreur.
fn expand_glob(pattern: &Path) -> Result<Vec<PathBuf>, ConfigError> {
    let mut candidates = vec![PathBuf::new()];
    for comp in pattern.components() {
        let part = match comp {
            Component::Normal(os) => os,
            other => {
                for c in &mut candidates {
                    c.push(other.as_os_str());
                }
                continue;
            }
        };
        let text = part.to_string_lossy();
        if !has_wildcard(&text) {
            for c in &mut candidates {
                c.push(part);
            }
            continue;
        }
        let mut next = Vec::new();
        for dir in &candidates {
            let listing = if dir.as_os_str().is_empty() { Path::new(".") } else { dir.as_path() };
            let Ok(entries) = fs::read_dir(listing) else { continue };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(name_str) = name.to_str() else { continue };
                if name_str.starts_with('.') && !text.starts_with('.') {
                    continue;
                }
                if wildcard_match(&text, name_str) {
                    next.push(dir.join(&name));
                    if next.len() > MAX_INCLUDE_FILES {
                        return Err(ConfigError::TooManyIncludes { max: MAX_INCLUDE_FILES });
                    }
                }
            }
        }
        candidates = next;
    }
    candidates.retain(|p| p.is_file());
    candidates.sort();
    candidates.dedup();
    Ok(candidates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Rng, TempDir};

    struct Env {
        _dir: TempDir,
        ctx: ResolveContext,
    }

    impl Env {
        fn new(tag: &str) -> Self {
            let dir = TempDir::new(tag);
            let home = dir.path().join("Profil Zoé");
            let ssh = home.join(".ssh");
            fs::create_dir_all(&ssh).unwrap();
            let ctx = ResolveContext { ssh_dir: ssh, home_dir: home, local_user: "moi".into() };
            Self { _dir: dir, ctx }
        }
        fn write(&self, rel: &str, content: &str) -> PathBuf {
            let p = self.ctx.ssh_dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, content).unwrap();
            p
        }
        fn write_home(&self, rel: &str, content: &str) {
            let p = self.ctx.home_dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, content).unwrap();
        }
        fn config(&self, content: &str) {
            self.write("config", content);
        }
        fn r(&self, alias: &str) -> Resolved {
            resolve(&self.ctx, alias).unwrap()
        }
        fn err(&self, alias: &str) -> ConfigError {
            resolve(&self.ctx, alias).unwrap_err()
        }
        fn home(&self, rel: &str) -> PathBuf {
            self.ctx.home_dir.join(rel)
        }
    }

    #[test]
    fn defaults_without_config() {
        let e = Env::new("res-def");
        let r = e.r("srv.example.com");
        assert_eq!(
            r,
            Resolved {
                host_name: "srv.example.com".into(),
                port: 22,
                user: "moi".into(),
                identity_files: vec![],
                server_alive_interval: None,
                server_alive_count_max: None,
                user_known_hosts_file: None,
                strict_host_key_checking: None,
                identities_only: false,
                identity_agent: IdentityAgent::Default,
                host_key_alias: None,
                password_authentication: None,
                pubkey_authentication: None,
                kbd_interactive_authentication: None,
                proxy_jump: None,
                proxy_command: None,
                warnings: vec![],
                ignored_directives: vec![],
            }
        );
        assert!(matches!(resolve(&e.ctx, ""), Err(ConfigError::EmptyAlias)));
        // Fichier vide.
        e.config("");
        assert_eq!(e.r("a").host_name, "a");
    }

    #[test]
    fn first_value_wins_and_global_section() {
        let e = Env::new("res-first");
        e.config(
            "User globaluser\r\nPort 2200\r\n\r\nHost web\r\n  HostName web.example.com\r\n  Port 2222\r\n  \
             User webuser\r\n  IdentityFile ~/.ssh/k1\r\n  HostName ignored\r\n\r\nHost *\r\n  \
             IdentityFile .ssh/k2\r\n  HostName ignored2\r\n  ServerAliveInterval 30\r\n  \
             ServerAliveCountMax 3\r\n  LocalForward 1 x:2\r\n  Compression yes\r\n  localforward 3 y:4\r\n",
        );
        let r = e.r("WEB");
        assert_eq!(r.host_name, "web.example.com");
        assert_eq!(r.port, 2200);
        assert_eq!(r.user, "globaluser");
        assert_eq!(r.identity_files, vec![e.home(".ssh/k1"), e.home(".ssh/k2")]);
        assert_eq!(r.server_alive_interval, Some(30));
        assert_eq!(r.server_alive_count_max, Some(3));
        assert_eq!(r.ignored_directives, ["localforward", "compression"]);
        let r = e.r("other");
        assert_eq!(r.host_name, "ignored2");
        assert_eq!(r.identity_files, vec![e.home(".ssh/k2")]);
    }

    #[test]
    fn wildcards_and_negation() {
        let e = Env::new("res-wild");
        e.config("Host *.lan !secret.lan\n  User lanuser\nHost db-?\n  Port 5432\nHost !x *\n  User other\n");
        assert_eq!(e.r("x.lan").user, "lanuser");
        assert_eq!(e.r("secret.LAN").user, "other");
        let r = e.r("DB-1");
        assert_eq!((r.port, r.user.as_str()), (5432, "other"));
        assert_eq!(e.r("db-12").port, 22);
        assert_eq!(e.r("x").user, "moi");
    }

    #[test]
    fn includes() {
        let e = Env::new("res-inc");
        e.config(
            "Include conf.d/*.conf missing.conf ~/extra/cfg\nInclude ends-in-host\nUser after-include\n\
             Host a\n  User fromconfig\n",
        );
        e.write("conf.d/b.conf", "Host a\n  Port 2001\n  HostKeyAlias b-alias\n");
        e.write("conf.d/a.conf", "Host a\n  HostName from-a\n  Port 2000\nHost zzz\n");
        e.write("conf.d/.hidden.conf", "Host a\n  User hidden\n");
        e.write("conf.d/c.txt", "Host a\n  User txt\n");
        e.write_home("extra/cfg", "Include nested\n");
        e.write("nested", "Host a\n  IdentitiesOnly yes\n");
        e.write("ends-in-host", "Host nomatch\n");
        let r = e.r("a");
        assert_eq!(r.host_name, "from-a");
        assert_eq!(r.port, 2000);
        assert_eq!(r.host_key_alias.as_deref(), Some("b-alias"));
        assert!(r.identities_only);
        // L'état « Host nomatch » de l'inclus ne fuit pas dans le fichier parent.
        assert_eq!(r.user, "after-include");
        assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
        assert!(r.warnings[0].contains("missing.conf"));
        // Glob sans correspondance : silencieux.
        e.config("Include nothing/*.conf\n");
        assert!(e.r("a").warnings.is_empty());
    }

    #[test]
    fn include_in_non_matching_host_is_skipped() {
        let e = Env::new("res-inc-skip");
        e.config("Host other\n  Include evil.conf\nHost *\n  Include good.conf\n");
        e.write("evil.conf", "User evil\n");
        e.write("good.conf", "User good\n");
        assert_eq!(e.r("a").user, "good");
        assert_eq!(e.r("other").user, "evil");
        // Include dans un bloc Match : ignoré aussi.
        e.config("Match all\n  Include evil.conf\n");
        assert_eq!(e.r("a").user, "moi");
    }

    #[test]
    fn include_depth_limit() {
        let e = Env::new("res-depth");
        e.config("Include loop\n");
        e.write("loop", "Include loop\n");
        assert!(matches!(e.err("a"), ConfigError::IncludeDepth { .. }));
        // Exactement MAX_INCLUDE_DEPTH niveaux : accepté ; un de plus : refusé.
        e.config("Include l1\n");
        for i in 1..MAX_INCLUDE_DEPTH {
            e.write(&format!("l{i}"), &format!("Include l{}\n", i + 1));
        }
        e.write(&format!("l{MAX_INCLUDE_DEPTH}"), "User deep\n");
        assert_eq!(e.r("a").user, "deep");
        e.write(&format!("l{MAX_INCLUDE_DEPTH}"), "Include l99\n");
        e.write("l99", "User trop\n");
        assert!(matches!(e.err("a"), ConfigError::IncludeDepth { .. }));
    }

    #[test]
    fn include_file_count_limit() {
        let e = Env::new("res-count");
        for i in 0..150 {
            e.write(&format!("d1/f{i:03}"), "# x\n");
            e.write(&format!("d2/f{i:03}"), "# x\n");
        }
        e.config("Include d1/*\n");
        assert_eq!(e.r("a").user, "moi");
        e.config("Include d1/* d2/*\n");
        assert!(matches!(e.err("a"), ConfigError::TooManyIncludes { .. }));
        for i in 150..=MAX_INCLUDE_FILES {
            e.write(&format!("d1/f{i:03}"), "# x\n");
        }
        e.config("Include d1/*\n");
        assert!(matches!(e.err("a"), ConfigError::TooManyIncludes { .. }));
    }

    #[test]
    fn include_glob_in_directory_component() {
        let e = Env::new("res-glob");
        e.write("hosts/one/cfg", "Host a\n  User one\n");
        e.write("hosts/two/cfg", "Host a\n  User two\n  Port 2\n");
        e.write("hosts/two/autre", "Host a\n  Port 3\n");
        e.config("Include hosts/*/cfg\n");
        let r = e.r("a");
        assert_eq!((r.user.as_str(), r.port), ("one", 2));
        // Chemin absolu avec joker.
        let abs = e.ctx.ssh_dir.join("hosts").join("t?o").join("*");
        e.config(&format!("Include \"{}\"\n", abs.display()));
        assert_eq!(e.r("a").port, 3); // « autre » < « cfg »
    }

    #[test]
    fn included_file_limits() {
        let e = Env::new("res-inc-lim");
        e.config("Include big\n");
        let mut big = "Host a\n".to_string();
        big.push_str(&"#".repeat(crate::limits::MAX_LINE_BYTES + 1));
        e.write("big", &big);
        let err = e.err("a");
        assert!(err.to_string().contains("trop longue"), "{err}");
    }

    #[test]
    fn match_is_ignored_with_warning() {
        let e = Env::new("res-match");
        e.config("Match host a\n  User m\n  Port 1\nHost a\n  Port 2\nInclude inc\n");
        e.write("inc", "\nMatch all\n  User m2\n");
        let r = e.r("a");
        assert_eq!((r.user.as_str(), r.port), ("moi", 2));
        assert_eq!(r.warnings.len(), 2);
        assert!(
            r.warnings[0].starts_with("Match non pris en charge : bloc ignoré (ligne 1 de "),
            "{:?}",
            r.warnings
        );
        assert!(r.warnings[0].ends_with("config)"));
        assert!(r.warnings[1].contains("ligne 2 de "));
    }

    #[test]
    fn tokens() {
        let e = Env::new("res-tok");
        e.config(
            "Host a\n  HostName %h.example.com\n  User bob\n  IdentityFile %d/keys/%u-%r@%h-100%%\n  \
             IdentityFile keys/rel\n  IdentityFile ~\n  UserKnownHostsFile ~/kh/%h \"second\"\n",
        );
        let r = e.r("a");
        assert_eq!(r.host_name, "a.example.com");
        let home = e.ctx.home_dir.display().to_string();
        assert_eq!(
            r.identity_files,
            vec![
                PathBuf::from(format!("{home}/keys/moi-bob@a.example.com-100%")),
                e.home("keys/rel"),
                e.ctx.home_dir.clone(),
            ]
        );
        assert_eq!(r.user_known_hosts_file, Some(e.home("kh/a.example.com")));
        e.config("HostName 100%%-%h\n");
        assert_eq!(e.r("x").host_name, "100%-x");
    }

    #[test]
    fn unknown_token_fails_closed() {
        let e = Env::new("res-tok-err");
        for cfg in [
            "IdentityFile ~/%x\n",
            "IdentityFile ~/key%\n",
            "UserKnownHostsFile %p\n",
            "HostName %u.lan\n",
            "IdentityFile ~bob/key\n",
        ] {
            e.config(cfg);
            let err = e.err("a");
            assert!(matches!(err, ConfigError::Directive { line: 1, .. }), "{cfg}: {err:?}");
        }
        // Valeur non retenue (masquée par une première valeur) : jamais développée.
        e.config("HostName ok\nHostName %x\n");
        assert_eq!(e.r("a").host_name, "ok");
    }

    #[test]
    fn proxies_and_misc_directives() {
        let e = Env::new("res-proxy");
        e.config(
            "Host a\n  ProxyJump j1,j2\n  ProxyCommand ssh -W %h:%p bastion\n  StrictHostKeyChecking accept-new\n  \
             IdentityAgent none\n  PasswordAuthentication no\n  PubkeyAuthentication yes\n  \
             KbdInteractiveAuthentication NO\n  UserKnownHostsFile none\n\
             Host b\n  ProxyJump none\n  ProxyCommand none\n  StrictHostKeyChecking off\n  \
             IdentityAgent SSH_AUTH_SOCK\n\
             Host c\n  IdentityAgent \"C:/agent pipe\"\n  StrictHostKeyChecking ask\n\
             Host *\n  ProxyJump other\n  ProxyCommand other\n  StrictHostKeyChecking yes\n  IdentityAgent none\n",
        );
        let a = e.r("a");
        assert_eq!(a.proxy_jump.as_deref(), Some("j1,j2"));
        assert_eq!(a.proxy_command.as_deref(), Some("ssh -W %h:%p bastion"));
        assert_eq!(a.strict_host_key_checking, Some(StrictHostKeyChecking::AcceptNew));
        assert_eq!(a.identity_agent, IdentityAgent::Disabled);
        assert_eq!(a.password_authentication, Some(false));
        assert_eq!(a.pubkey_authentication, Some(true));
        assert_eq!(a.kbd_interactive_authentication, Some(false));
        assert_eq!(a.user_known_hosts_file, None);
        assert!(a.warnings.iter().any(|w| w.contains("UserKnownHostsFile none")));
        let b = e.r("b");
        assert_eq!((b.proxy_jump, b.proxy_command), (None, None));
        assert_eq!(b.strict_host_key_checking, Some(StrictHostKeyChecking::No));
        assert_eq!(b.identity_agent, IdentityAgent::Default);
        let c = e.r("c");
        assert_eq!(c.identity_agent, IdentityAgent::Custom("C:/agent pipe".into()));
        assert_eq!(c.strict_host_key_checking, Some(StrictHostKeyChecking::Ask));
        assert_eq!(c.proxy_jump.as_deref(), Some("other"));
        assert_eq!(e.r("d").strict_host_key_checking, Some(StrictHostKeyChecking::Yes));
    }

    #[test]
    fn identity_files_capped() {
        let e = Env::new("res-idcap");
        let cfg: String = (0..40).map(|i| format!("IdentityFile k{i}\n")).collect();
        e.config(&cfg);
        let r = e.r("a");
        assert_eq!(r.identity_files.len(), MAX_IDENTITY_FILES);
        assert_eq!(r.warnings.len(), 1);
    }

    #[test]
    fn invalid_values_are_clean_errors() {
        let e = Env::new("res-bad");
        for cfg in [
            "Port 99999999999999999999\n",
            "Port 0\n",
            "Port 65536\n",
            "Port -22\n",
            "Port +22\n",
            "Port 22x\n",
            "ServerAliveInterval -1\n",
            "ServerAliveInterval 99999999999999999999\n",
            "ServerAliveCountMax abc\n",
            "StrictHostKeyChecking maybe\n",
            "IdentitiesOnly 1\n",
            "PasswordAuthentication oui\n",
            "HostName\n",
            "HostName \"\"\n",
            "Include\n",
            "User \"unterminated\n",
            "9Port 22\n",
        ] {
            e.config(cfg);
            let err = e.err("a");
            assert!(matches!(err, ConfigError::Directive { line: 1, .. }), "{cfg}: {err:?}");
            assert!(!err.to_string().is_empty());
        }
        // Mauvaise valeur dans un bloc non applicable : pas d'erreur ; ligne
        // invalide hors contexte actif : simple avertissement.
        e.config("Host other\n  Port 99999999999999999999\n  User \"x\n");
        let r = e.r("a");
        assert_eq!(r.port, 22);
        assert_eq!(r.warnings.len(), 1);
        // Fichier trop gros.
        let p = e.ctx.ssh_dir.join("config");
        fs::write(&p, vec![b'#'; usize::try_from(MAX_SSH_CONFIG_BYTES).unwrap() + 1]).unwrap();
        assert!(e.err("a").to_string().contains("trop volumineux"));
    }

    /// V3 B6 : `%h%h…` ne peut plus amplifier une valeur jusqu'à épuiser la mémoire.
    #[test]
    fn token_amplification_is_bounded() {
        let e = Env::new("res-amplif");
        let many = "%h".repeat(8000);
        let mut cfg = format!("Host *\n  HostName {many}\n");
        for _ in 0..32 {
            cfg.push_str(&format!("  IdentityFile {many}\n"));
        }
        e.config(&cfg);
        let t0 = std::time::Instant::now();
        let err = e.err("alias-de-10");
        assert!(err.to_string().contains("trop long"), "{err}");
        assert!(t0.elapsed() < std::time::Duration::from_secs(1));
        // Juste sous la borne : accepté.
        e.config(&format!("Host *\n  IdentityFile ~/{}%h\n", "a".repeat(MAX_PATH_BYTES - 40)));
        assert!(e.r("x").identity_files.len() == 1);
    }

    /// V5 : `Include` réseau refusé AVANT `glob`/`is_file` (noms d'hôte
    /// inexistants : un accès SMB prendrait des secondes ; le refus est immédiat),
    /// la résolution continue pour le reste. Dans le fichier, `\\` vaut `\`.
    #[test]
    fn v5_include_network_refused_without_disk_access() {
        let e = Env::new("res-v5-include");
        e.write("ok.conf", "Host a\n  Port 2200\n");
        e.config(concat!(
            r"Include \\\\hote-v5-inexistant\\partage\\*",
            "\n",
            "Include //hote-v5-inexistant/partage/x.conf\n",
            r"Include \\\\?\\UNC\\hote-v5-inexistant\\p\\*.conf",
            "\n",
            r"Include ~/\\\\hote-v5-inexistant\\x",
            "\n",
            "Include ok.conf\n",
            "Host a\n  HostName h\n",
        ));
        let t0 = std::time::Instant::now();
        let r = e.r("a");
        assert!(t0.elapsed() < std::time::Duration::from_millis(500), "refus immédiat");
        assert_eq!((r.host_name.as_str(), r.port), ("h", 2200), "le reste est résolu");
        let refused: Vec<_> = r.warnings.iter().filter(|w| w.contains("chemin réseau refusé")).collect();
        assert_eq!(refused.len(), 4, "{:?}", r.warnings);
        assert!(refused.iter().all(|w| w.starts_with("Include « ") && w.contains("option ignorée")));
    }

    /// V5 : `IdentityFile` / `UserKnownHostsFile` réseau ignorés avec un
    /// avertissement ; jetons développés PUIS contrôlés ; toutes les clés
    /// explicites refusées → échec clair (pas de repli sur les clés par défaut).
    #[test]
    fn v5_identity_and_known_hosts_network_refused() {
        let e = Env::new("res-v5-id");
        e.config(concat!(
            "Host a\n",
            r"  IdentityFile \\\\hote-v5-inexistant\\partage\\k",
            "\n",
            "  IdentityFile ~/.ssh/ok\n",
            "  IdentityFile //hote-v5-inexistant/k2\n",
            r"  UserKnownHostsFile \\\\?\\UNC\\hote-v5-inexistant\\kh",
            "\n",
            "Host b\n  IdentityFile //hote-v5-inexistant/k\n",
            // HostName contenant des séparateurs : `%h` produit un chemin réseau.
            r"Host c",
            "\n",
            r"  HostName \\\\hote-v5-inexistant",
            "\n  IdentityFile %h/k\n  IdentityFile %d/.ssh/k\n",
            // `%d` suivi de `\\` : reste local (sous le dossier personnel).
            r"Host d",
            "\n",
            r"  IdentityFile %d/\\\\evil\\x",
            "\n",
            "Host f\n  IdentityFile ~/\\\\\\\\evil\\\\x\n  IdentityFile k\n",
        ));
        let a = e.r("a");
        assert_eq!(a.identity_files, vec![e.home(".ssh/ok")]);
        assert_eq!(a.user_known_hosts_file, None, "fichier par défaut");
        assert_eq!(
            a.warnings.iter().filter(|w| w.contains("chemin réseau refusé")).count(),
            3,
            "{:?}",
            a.warnings
        );
        assert!(a.warnings.iter().any(|w| w.starts_with("UserKnownHostsFile « ")));
        let b = e.err("b").to_string();
        assert!(b.contains("aucune clé utilisable"), "{b}");
        let c = e.r("c");
        assert_eq!(c.identity_files, vec![e.home(".ssh/k")]);
        assert!(c.warnings.iter().any(|w| w.starts_with("IdentityFile « %h/k » : chemin réseau refusé")));
        let d = e.r("d");
        assert_eq!(d.identity_files.len(), 1);
        assert!(d.identity_files[0].starts_with(&e.ctx.home_dir), "{:?}", d.identity_files);
        assert!(d.warnings.is_empty());
        // `~/` suivi d'un chemin réseau : la jonction ne remplace pas la base.
        let f = e.r("f");
        assert_eq!(f.identity_files, vec![e.home("k")]);
        assert_eq!(f.warnings.len(), 1, "{:?}", f.warnings);
    }

    /// V5 : dossier personnel sur le réseau (profil itinérant) : refusé aussi
    /// (`~`, `%d`, chemins relatifs) ; aucune exception.
    #[test]
    #[cfg(windows)] // 7.1.2 : test Windows (dossier personnel UNC)
    fn v5_network_home_refused() {
        let e = Env::new("res-v5-home");
        let ctx = ResolveContext {
            ssh_dir: e.ctx.ssh_dir.clone(),
            home_dir: PathBuf::from(r"\\hote-v5-inexistant\home\u"),
            local_user: "moi".into(),
        };
        e.config(concat!(
            "Include ~/inclus.conf\n",
            "Host a\n  IdentityFile ~/.ssh/id\n  IdentityFile k\n  IdentityFile C:/cles/id\n",
            "  UserKnownHostsFile %d/kh\n",
        ));
        let t0 = std::time::Instant::now();
        let r = resolve(&ctx, "a").unwrap();
        assert!(t0.elapsed() < std::time::Duration::from_millis(500));
        assert_eq!(r.identity_files, vec![PathBuf::from("C:/cles/id")]);
        assert_eq!(r.user_known_hosts_file, None);
        assert_eq!(
            r.warnings.iter().filter(|w| w.contains("chemin réseau refusé")).count(),
            4,
            "{:?}",
            r.warnings
        );
    }

    /// V5 : `IdentityAgent` n'est PAS soumis au contrôle (le tube de l'agent
    /// OpenSSH `\\.\pipe\…` est légitime) : comportement d'avant inchangé.
    #[test]
    fn v5_identity_agent_pipe_unchanged() {
        let e = Env::new("res-v5-agent");
        e.config(concat!(
            "Host a\n",
            r"  IdentityAgent \\\\.\\pipe\\openssh-ssh-agent",
            "\n",
            r"Host b",
            "\n",
            r"  IdentityAgent \\\\.\\PIPE\\OpenSSH-SSH-Agent",
            "\nHost c\n  IdentityAgent none\nHost d\n  IdentityAgent SSH_AUTH_SOCK\n",
        ));
        let a = e.r("a");
        assert_eq!(a.identity_agent, IdentityAgent::Custom(r"\\.\pipe\openssh-ssh-agent".into()));
        assert!(a.warnings.is_empty(), "{:?}", a.warnings);
        assert_eq!(e.r("b").identity_agent, IdentityAgent::Custom(r"\\.\PIPE\OpenSSH-SSH-Agent".into()));
        assert_eq!(e.r("c").identity_agent, IdentityAgent::Disabled);
        assert_eq!(e.r("d").identity_agent, IdentityAgent::Default);
    }

    /// Générateur de lignes plausibles (mots-clés, jokers, guillemets…),
    /// sans `/` ni `\` pour que les `Include` restent dans le bac à sable.
    fn random_config(rng: &mut Rng) -> Vec<u8> {
        const PIECES: &[&str] = &[
            "Host",
            "Match",
            "Include",
            "HostName",
            "Port",
            "User",
            "IdentityFile",
            "ProxyJump",
            "ProxyCommand",
            "UserKnownHostsFile",
            "StrictHostKeyChecking",
            "IdentityAgent",
            "ServerAliveInterval",
            "IdentitiesOnly",
            " ",
            " ",
            " ",
            "=",
            "\"",
            "'",
            "#",
            "*",
            "?",
            "!",
            "%",
            "%h",
            "%d",
            "%x",
            "%%",
            "~",
            "\r\n",
            "\n",
            "\n",
            "\t",
            "a",
            "web",
            "conf",
            "none",
            "yes",
            "99999999999999999999",
            "-1",
            "0",
            "22",
            "é",
            "\u{202E}",
        ];
        let mut out = Vec::new();
        let n = rng.below(60);
        for _ in 0..n {
            let i = usize::try_from(rng.below(PIECES.len() as u64)).unwrap();
            out.extend_from_slice(PIECES[i].as_bytes());
        }
        out
    }

    #[test]
    fn random_input_never_panics() {
        let e = Env::new("res-rand");
        e.write("conf", "Host *\n  User inc\nInclude conf\n");
        e.write("a", "Include *\n");
        let path = e.ctx.ssh_dir.join("config");
        let mut rng = Rng::new(0xC0FFEE);
        let aliases = ["a", "web", "x.lan", "é", "*", "%h", "-o", " "];
        let alphabet = b"Host Match Include = \"'#*?!%\r\n\t";
        for i in 0..6000 {
            let len = usize::try_from(rng.below(200)).unwrap();
            let bytes = match i % 3 {
                0 => rng.bytes(len),
                1 => rng.texty(len, alphabet),
                _ => random_config(&mut rng),
            };
            let Ok(doc) = ConfigFile::parse(&bytes) else { continue };
            let alias = aliases[usize::try_from(rng.below(aliases.len() as u64)).unwrap()];
            if let Ok(r) = resolve_doc(&e.ctx, alias, &path, &doc) {
                assert!(r.port != 0);
                assert!(r.identity_files.len() <= MAX_IDENTITY_FILES);
                assert!(r.warnings.len() <= MAX_WARNINGS + 1);
            }
        }
        // Quelques passages par le disque.
        for _ in 0..200 {
            let bytes = random_config(&mut rng);
            fs::write(&path, &bytes).unwrap();
            let _ = resolve(&e.ctx, "a");
        }
    }

    #[test]
    fn warnings_are_bounded() {
        let e = Env::new("res-warn");
        let cfg: String = (0..500).map(|_| "Match all\n").collect();
        e.config(&cfg);
        let r = e.r("a");
        assert_eq!(r.warnings.len(), MAX_WARNINGS + 1);
    }
}
