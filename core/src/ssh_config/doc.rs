//! Modèle de document sans perte.
//!
//! Chaque ligne garde ses octets d'origine (contenu + fin de ligne) ; l'analyse
//! se fait sur un décodage UTF-8 avec remplacement (`from_utf8_lossy`) mais les
//! octets d'une ligne non éditée ne sont jamais réécrits. La nature de chaque
//! ligne est calculée une fois (un octet) ; le détail (mot-clé, arguments) est
//! réanalysé à la demande pour limiter la mémoire sur un gros fichier.
//!
//! Découpage en blocs : les lignes avant le premier `Host`/`Match` forment la
//! section globale ; chaque ligne `Host`/`Match` ouvre un bloc qui court
//! jusqu'au suivant. Les commentaires et lignes vides qui terminent un bloc
//! appartiennent à l'« intervalle » précédant le bloc suivant (ils décrivent
//! en général ce qui suit) : supprimer un bloc ne les supprime pas.

use std::collections::HashSet;

use super::lex::{self, Parsed};
use super::validate::alias_syntax_ok;
use super::ConfigError;
use crate::limits::{MAX_LINE_BYTES, MAX_SSH_CONFIG_BYTES};

/// Marque d'ordre des octets UTF-8.
const BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

/// Fin de ligne utilisée pour les lignes écrites par l'application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eol {
    CrLf,
    Lf,
}

impl Eol {
    pub fn as_bytes(self) -> &'static [u8] {
        match self {
            Eol::CrLf => b"\r\n",
            Eol::Lf => b"\n",
        }
    }
}

/// Terminaison effective d'une ligne.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Term {
    /// Dernière ligne du fichier, sans fin de ligne.
    None,
    Lf,
    CrLf,
}

impl Term {
    pub(crate) fn as_bytes(self) -> &'static [u8] {
        match self {
            Term::None => b"",
            Term::Lf => b"\n",
            Term::CrLf => b"\r\n",
        }
    }
}

impl From<Eol> for Term {
    fn from(e: Eol) -> Self {
        match e {
            Eol::CrLf => Term::CrLf,
            Eol::Lf => Term::Lf,
        }
    }
}

/// Nature d'une ligne.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Blank,
    Comment,
    /// Directive autre que `Host`/`Match`.
    Directive,
    /// Ligne non analysable : traitée comme du contenu du bloc courant.
    Invalid,
    Host,
    Match,
}

/// Une ligne : contenu brut (sans fin de ligne) et terminaison d'origine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    content: Box<[u8]>,
    pub(crate) term: Term,
    pub(crate) class: Class,
}

impl Line {
    pub(crate) fn new(content: Vec<u8>, term: Term) -> Self {
        let class = match parse_bytes(&content) {
            Parsed::Blank => Class::Blank,
            Parsed::Comment => Class::Comment,
            Parsed::Invalid(_) => Class::Invalid,
            Parsed::Directive { key, .. } => match key.as_str() {
                "host" => Class::Host,
                "match" => Class::Match,
                _ => Class::Directive,
            },
        };
        Self { content: content.into_boxed_slice(), term, class }
    }

    /// Ligne écrite par l'application (texte UTF-8).
    pub(crate) fn text(s: &str, term: Term) -> Self {
        Self::new(s.as_bytes().to_vec(), term)
    }

    /// Ligne vide.
    pub(crate) fn blank(term: Term) -> Self {
        Self { content: Box::default(), term, class: Class::Blank }
    }

    pub(crate) fn content(&self) -> &[u8] {
        &self.content
    }

    /// Analyse détaillée (recalculée à chaque appel).
    pub(crate) fn parsed(&self) -> Parsed {
        parse_bytes(&self.content)
    }

    /// Directive, Host, Match ou ligne invalide (ni vide ni commentaire).
    pub(crate) fn is_content(&self) -> bool {
        !matches!(self.class, Class::Blank | Class::Comment)
    }
}

fn parse_bytes(content: &[u8]) -> Parsed {
    lex::parse_line(&String::from_utf8_lossy(content))
}

/// Un bloc `Host` ou `Match` : de sa ligne d'en-tête à sa dernière ligne de
/// contenu (indices dans `ConfigFile::lines`, bornes incluses).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Block {
    pub(crate) header: usize,
    pub(crate) last: usize,
    pub(crate) is_match: bool,
    /// Motifs de la ligne `Host` (vide pour `Match`).
    pub(crate) patterns: Vec<String>,
}

impl Block {
    /// Bloc `Match`, ou `Host` contenant un joker ou une négation.
    pub(crate) fn is_generic(&self) -> bool {
        self.is_match || self.patterns.iter().any(|p| p.contains(['*', '?']) || p.starts_with('!'))
    }
}

/// Découpage du document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Layout {
    /// Dernière ligne de contenu de la section globale.
    pub(crate) global_last: Option<usize>,
    pub(crate) blocks: Vec<Block>,
}

impl Layout {
    /// Début de l'intervalle (commentaires/lignes vides) qui précède le bloc `k`.
    pub(crate) fn gap_start(&self, k: usize) -> usize {
        let prev = match k.checked_sub(1) {
            Some(p) => self.blocks.get(p).map(|b| b.last),
            None => self.global_last,
        };
        prev.map_or(0, |i| i.saturating_add(1))
    }
}

/// Session gérée telle que lue dans le fichier (première occurrence de
/// chaque directive dans le bloc).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Session {
    pub alias: String,
    pub host_name: Option<String>,
    pub port: Option<u16>,
    pub user: Option<String>,
    /// Premier `IdentityFile` du bloc.
    pub identity_file: Option<String>,
    /// Autres directives du bloc (mots-clés en minuscules, sans doublon,
    /// dans l'ordre d'apparition), par exemple `proxyjump`.
    pub other_directives: Vec<String>,
}

/// Document `ssh_config` sans perte.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigFile {
    pub(crate) bom: bool,
    pub(crate) lines: Vec<Line>,
}

impl ConfigFile {
    /// Document vide (nouveau fichier).
    pub fn new() -> Self {
        Self::default()
    }

    /// Analyse un fichier. Refuse un fichier de plus de 5 Mio ou une ligne de
    /// plus de 16 Kio (fin de ligne non comprise).
    pub fn parse(bytes: &[u8]) -> Result<Self, ConfigError> {
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if size > MAX_SSH_CONFIG_BYTES {
            return Err(ConfigError::TooLarge { size, max: MAX_SSH_CONFIG_BYTES });
        }
        let (bom, body) = match bytes.strip_prefix(BOM) {
            Some(rest) => (true, rest),
            None => (false, bytes),
        };
        let mut lines = Vec::new();
        for (idx, seg) in body.split_inclusive(|&b| b == b'\n').enumerate() {
            let (content, term) = if let Some(c) = seg.strip_suffix(b"\r\n") {
                (c, Term::CrLf)
            } else if let Some(c) = seg.strip_suffix(b"\n") {
                (c, Term::Lf)
            } else {
                (seg, Term::None)
            };
            if content.len() > MAX_LINE_BYTES {
                return Err(ConfigError::LineTooLong {
                    line: idx.saturating_add(1),
                    len: content.len(),
                    max: MAX_LINE_BYTES,
                });
            }
            lines.push(Line::new(content.to_vec(), term));
        }
        Ok(Self { bom, lines })
    }

    /// Octets du document : identiques à l'entrée si rien n'a été édité.
    pub fn to_bytes(&self) -> Vec<u8> {
        let len = self.lines.iter().map(|l| l.content.len().saturating_add(2)).sum::<usize>();
        let mut out = Vec::with_capacity(len.saturating_add(3));
        if self.bom {
            out.extend_from_slice(BOM);
        }
        for l in &self.lines {
            out.extend_from_slice(&l.content);
            out.extend_from_slice(l.term.as_bytes());
        }
        out
    }

    /// `true` si le fichier commence par un BOM UTF-8 (conservé).
    pub fn has_bom(&self) -> bool {
        self.bom
    }

    /// `true` si le document ne contient aucune ligne.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Nombre de lignes.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Fin de ligne du document : CRLF si une ligne se termine par CRLF,
    /// sinon LF si une ligne se termine par LF ; document sans aucune fin de
    /// ligne (vide, ou une seule ligne) : CRLF (convention Windows).
    pub fn eol(&self) -> Eol {
        if self.lines.iter().any(|l| l.term == Term::CrLf) {
            Eol::CrLf
        } else if self.lines.iter().any(|l| l.term == Term::Lf) {
            Eol::Lf
        } else {
            Eol::CrLf
        }
    }

    /// Découpage en section globale et blocs.
    pub(crate) fn layout(&self) -> Layout {
        let mut layout = Layout::default();
        for (i, line) in self.lines.iter().enumerate() {
            match line.class {
                Class::Host | Class::Match => {
                    let is_match = line.class == Class::Match;
                    let patterns = if is_match { Vec::new() } else { directive_args(line) };
                    layout.blocks.push(Block { header: i, last: i, is_match, patterns });
                }
                Class::Directive | Class::Invalid => match layout.blocks.last_mut() {
                    Some(b) => b.last = i,
                    None => layout.global_last = Some(i),
                },
                Class::Blank | Class::Comment => {}
            }
        }
        layout
    }

    /// Blocs gérés, dans l'ordre du fichier, avec leur alias.
    ///
    /// Géré = `Host` (pas `Match`) avec UN seul motif, syntaxe d'alias simple
    /// (`^[A-Za-z0-9._-]+$`, pas de `-` initial, donc ni joker ni négation),
    /// et premier bloc `Host` mentionnant cet alias (insensible à la casse).
    pub(crate) fn managed_blocks(&self) -> Vec<(String, Block)> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut out = Vec::new();
        for b in self.layout().blocks {
            if b.is_match {
                continue;
            }
            if let [alias] = b.patterns.as_slice() {
                if alias_syntax_ok(alias) && !seen.contains(&alias.to_ascii_lowercase()) {
                    out.push((alias.clone(), b.clone()));
                }
            }
            for p in &b.patterns {
                seen.insert(p.to_ascii_lowercase());
            }
        }
        out
    }

    /// Bloc géré portant cet alias (insensible à la casse).
    pub(crate) fn find_managed(&self, alias: &str) -> Option<(String, Block)> {
        self.managed_blocks().into_iter().find(|(a, _)| a.eq_ignore_ascii_case(alias))
    }

    /// Sessions gérées, dans l'ordre du fichier.
    pub fn sessions(&self) -> Vec<Session> {
        self.managed_blocks().into_iter().map(|(alias, b)| self.session_of(alias, &b)).collect()
    }

    /// Session gérée portant cet alias (insensible à la casse).
    pub fn session(&self, alias: &str) -> Option<Session> {
        self.find_managed(alias).map(|(a, b)| self.session_of(a, &b))
    }

    fn session_of(&self, alias: String, b: &Block) -> Session {
        let mut s = Session { alias, ..Session::default() };
        // Seule la PREMIÈRE occurrence compte (c'est elle qu'OpenSSH retient
        // et elle que l'édition remplace).
        let (mut hn, mut port, mut user, mut idf) = (false, false, false, false);
        let body = self.lines.get(b.header.saturating_add(1)..=b.last).unwrap_or(&[]);
        for line in body.iter().filter(|l| l.class == Class::Directive) {
            let Parsed::Directive { key, args, .. } = line.parsed() else { continue };
            let first = args.into_iter().next();
            match key.as_str() {
                "hostname" if !hn => {
                    hn = true;
                    s.host_name = first;
                }
                "port" if !port => {
                    port = true;
                    s.port = first.and_then(|p| p.parse::<u16>().ok()).filter(|p| *p != 0);
                }
                "user" if !user => {
                    user = true;
                    s.user = first;
                }
                "identityfile" if !idf => {
                    idf = true;
                    s.identity_file = first;
                }
                "hostname" | "port" | "user" | "identityfile" => {}
                _ => {
                    if !s.other_directives.contains(&key) {
                        s.other_directives.push(key);
                    }
                }
            }
        }
        s
    }

    /// Tous les motifs de toutes les lignes `Host` (pour l'unicité des alias).
    pub fn all_host_patterns(&self) -> Vec<String> {
        self.lines.iter().filter(|l| l.class == Class::Host).flat_map(directive_args).collect()
    }

    /// Invariant après édition : seule la dernière ligne peut ne pas avoir
    /// de fin de ligne.
    pub(crate) fn fix_terminators(&mut self, eol: Eol) {
        let n = self.lines.len().saturating_sub(1);
        for l in self.lines.iter_mut().take(n) {
            if l.term == Term::None {
                l.term = eol.into();
            }
        }
    }
}

/// Arguments d'une ligne directive (vide sinon).
pub(crate) fn directive_args(line: &Line) -> Vec<String> {
    match line.parsed() {
        Parsed::Directive { args, .. } => args,
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Rng;

    fn rt(bytes: &[u8]) {
        let f = ConfigFile::parse(bytes).unwrap();
        assert_eq!(f.to_bytes(), bytes, "aller-retour : {:?}", String::from_utf8_lossy(bytes));
    }

    #[test]
    fn round_trip_variants() {
        rt(b"");
        rt(b"\n");
        rt(b"\r\n");
        rt(b"Host a\r\n    HostName a.example\r\n    Port 22\r\n");
        rt(b"Host a\n    HostName a.example\n");
        rt(b"Host a\r\n    HostName x\n\r\n# c\nHost b\r\n  User u");
        rt(b"\xEF\xBB\xBFHost a\r\n  HostName x\r\n");
        rt(b"\xEF\xBB\xBF");
        rt(b"Host a\n  HostName x");
        rt(b"# commentaire\n  # indente\n\n\t\nHost a # fin\n");
        rt(b"Include ~/.ssh/conf.d/*\nInclude \"a b\" c\nHost a\n");
        rt(b"Match host x exec \"cmd\"\n  User y\nHost *\n  ServerAliveInterval 30\n");
        rt(b"Host a b c *.lan !x\n  User u\n");
        rt(b"Host a\n  FooBar baz\n  Compression yes\n  X=1\n");
        rt(b"Host \"a\n=invalid\n  9x\n\"\"\n");
        rt(b"# caf\xe9 \xff\xfe\nHost a\n  HostName \xc3\x28\n");
        rt(b"\r\r\n\r\n\n\r");
        rt(b"Host a\r");
    }

    #[test]
    fn eol_detection() {
        assert_eq!(ConfigFile::parse(b"").unwrap().eol(), Eol::CrLf);
        assert_eq!(ConfigFile::parse(b"Host a").unwrap().eol(), Eol::CrLf);
        assert_eq!(ConfigFile::parse(b"Host a\n").unwrap().eol(), Eol::Lf);
        assert_eq!(ConfigFile::parse(b"Host a\nHost b\r\n").unwrap().eol(), Eol::CrLf);
    }

    #[test]
    fn limits() {
        let big = vec![b'#'; usize::try_from(MAX_SSH_CONFIG_BYTES).unwrap() + 1];
        assert!(matches!(ConfigFile::parse(&big), Err(ConfigError::TooLarge { .. })));
        let mut ok = vec![b'#'; MAX_LINE_BYTES];
        ok.extend_from_slice(b"\r\n");
        rt(&ok);
        let mut long = b"Host a\n".to_vec();
        long.extend(vec![b'#'; MAX_LINE_BYTES + 1]);
        let e = ConfigFile::parse(&long).unwrap_err();
        assert!(matches!(e, ConfigError::LineTooLong { line: 2, .. }), "{e:?}");
        assert!(e.to_string().contains("trop longue"));
    }

    #[test]
    fn blocks_and_gaps() {
        let f = ConfigFile::parse(
            b"User g\n# avant a\nHost a\n  HostName x\n  # dans a\n  Port 2\n\n# avant b\nHost b\n",
        )
        .unwrap();
        let l = f.layout();
        assert_eq!(l.global_last, Some(0));
        assert_eq!(l.blocks.len(), 2);
        assert_eq!((l.blocks[0].header, l.blocks[0].last), (2, 5));
        assert_eq!((l.blocks[1].header, l.blocks[1].last), (8, 8));
        assert_eq!(l.gap_start(0), 1);
        assert_eq!(l.gap_start(1), 6);
    }

    #[test]
    fn sessions_and_management() {
        let f = ConfigFile::parse(
            b"Host a\n  HostName ha\n  Port 2222\n  User ua\n  IdentityFile ~/.ssh/k1\n  IdentityFile k2\n  \
              ProxyJump j\n  hostname autre\n  LocalForward 1 x:2\n  ProxyJump k\n\
              Host b c\n  HostName bc\n\
              Host A\n  HostName dup\n\
              Host *.lan\n\
              Host -x\n\
              Match all\n  User m\n\
              Host d\n  Port abc\n\
              Host c\n  HostName c-seul\n",
        )
        .unwrap();
        let s = f.sessions();
        let aliases: Vec<&str> = s.iter().map(|s| s.alias.as_str()).collect();
        // `A` est un doublon de `a`, `c` figure déjà dans `Host b c`.
        assert_eq!(aliases, ["a", "d"]);
        assert_eq!(
            s[0],
            Session {
                alias: "a".into(),
                host_name: Some("ha".into()),
                port: Some(2222),
                user: Some("ua".into()),
                identity_file: Some("~/.ssh/k1".into()),
                other_directives: vec!["proxyjump".into(), "localforward".into()],
            }
        );
        assert_eq!(s[1].port, None);
        assert_eq!(f.session("A").unwrap().alias, "a");
        assert!(f.session("b").is_none());
        assert_eq!(f.all_host_patterns(), ["a", "b", "c", "A", "*.lan", "-x", "d", "c"]);
    }

    #[test]
    fn random_never_panics() {
        let mut rng = Rng::new(0x5eed);
        let alphabet = b"Host Match Include HostName Port User IdentityFile = \"'#*?!%\r\n\t\\";
        for i in 0..4000 {
            let len = usize::try_from(rng.below(300)).unwrap();
            let bytes = if i % 2 == 0 { rng.bytes(len) } else { rng.texty(len, alphabet) };
            let f = ConfigFile::parse(&bytes).unwrap();
            assert_eq!(f.to_bytes(), bytes);
            let _ = f.sessions();
            let _ = f.all_host_patterns();
            let _ = f.eol();
            // Troncature à une position quelconque.
            let cut = usize::try_from(rng.below(u64::try_from(len).unwrap() + 1)).unwrap();
            let g = ConfigFile::parse(&bytes[..cut]).unwrap();
            assert_eq!(g.to_bytes(), &bytes[..cut]);
            let _ = g.sessions();
        }
    }
}
