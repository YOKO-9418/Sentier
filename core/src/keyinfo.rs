//! V6.1 : en-tête d'une clé privée OpenSSH (`openssh-key-v1`) pour le bilan de
//! sécurité : chiffrement (`none` ou non) et type de clé, lus dans la partie
//! PUBLIQUE de l'en-tête.
//!
//! Jamais de déchiffrement ni de passphrase : seuls les `MAX_KEY_HEADER_BYTES`
//! premiers octets du fichier sont lus, seuls les `MAX_KEY_HEADER_B64_CHARS`
//! premiers caractères base64 sont décodés ; les deux tampons sont effacés à
//! la destruction (`Zeroizing` : une clé en clair commence peu après l'en-tête).
//! Format non OpenSSH (PEM, PuTTY…), tronqué ou incohérent → « illisible ».

use std::io::Read;
use std::path::Path;

use zeroize::Zeroizing;

use crate::limits::{MAX_KEY_HEADER_B64_CHARS, MAX_KEY_HEADER_BYTES, MAX_KEY_HEADER_FIELD_BYTES};
use crate::security::{KeyKind, KeyState};

const BEGIN: &[u8] = b"-----BEGIN OPENSSH PRIVATE KEY-----";
const END: &[u8] = b"-----END ";
const MAGIC: &[u8] = b"openssh-key-v1\0";

/// Lecteur de champs SSH (`u32` gros-boutiste, chaînes préfixées), borné.
struct Reader<'a> {
    buf: &'a [u8],
}

impl<'a> Reader<'a> {
    fn u32(&mut self) -> Option<u32> {
        let (head, rest) = self.buf.split_first_chunk::<4>()?;
        self.buf = rest;
        Some(u32::from_be_bytes(*head))
    }

    fn bytes(&mut self, max: usize) -> Option<&'a [u8]> {
        let n = usize::try_from(self.u32()?).ok()?;
        if n > max {
            return None;
        }
        let (field, rest) = self.buf.split_at_checked(n)?;
        self.buf = rest;
        Some(field)
    }

    /// Chaîne ASCII imprimable (nom d'algorithme), ≤ `MAX_KEY_HEADER_FIELD_BYTES`.
    fn name(&mut self) -> Option<&'a str> {
        let b = self.bytes(MAX_KEY_HEADER_FIELD_BYTES)?;
        if b.iter().all(u8::is_ascii_graphic) {
            std::str::from_utf8(b).ok()
        } else {
            None
        }
    }
}

/// Type de clé d'après son nom d'algorithme (partie publique).
fn kind_of(name: &str) -> KeyKind {
    match name {
        "ssh-ed25519" => KeyKind::Ed25519,
        "ecdsa-sha2-nistp256" | "ecdsa-sha2-nistp384" | "ecdsa-sha2-nistp521" => KeyKind::Ecdsa,
        "ssh-rsa" => KeyKind::Rsa,
        _ => KeyKind::Other,
    }
}

/// Analyse PURE des premiers octets d'un fichier de clé : `(chiffrée, type)`,
/// ou `None` si ce n'est pas un en-tête OpenSSH lisible et cohérent.
#[must_use]
pub fn parse_header(text: &[u8]) -> Option<(bool, KeyKind)> {
    // Bloc PEM : la ligne BEGIN doit être la première ligne non vide.
    let start = text.iter().position(|b| !b.is_ascii_whitespace())?;
    let body = text.get(start..)?.strip_prefix(BEGIN)?;
    // Caractères base64 jusqu'à la ligne END (ou la fin de ce qui a été lu).
    let mut b64 = Zeroizing::new(Vec::with_capacity(MAX_KEY_HEADER_B64_CHARS));
    let mut rest = body;
    while let Some((&c, tail)) = rest.split_first() {
        if c == b'-' {
            if !rest.starts_with(END) {
                return None;
            }
            break;
        }
        if c.is_ascii_alphanumeric() || c == b'+' || c == b'/' || c == b'=' {
            if b64.len() >= MAX_KEY_HEADER_B64_CHARS {
                break;
            }
            b64.push(c);
        } else if !c.is_ascii_whitespace() {
            return None;
        }
        rest = tail;
    }
    // Multiple de 4 : un préfixe du flux base64 se décode seul.
    let usable = b64.len() - b64.len() % 4;
    let decoded = Zeroizing::new(data_encoding::BASE64.decode(b64.get(..usable)?).ok()?);
    let mut r = Reader { buf: decoded.strip_prefix(MAGIC)? };
    let cipher = r.name()?;
    let kdf = r.name()?;
    // Options de la KDF (sel, tours) : ignorées.
    r.bytes(MAX_KEY_HEADER_FIELD_BYTES)?;
    // OpenSSH n'écrit qu'une clé par fichier.
    if r.u32()? != 1 {
        return None;
    }
    // Partie publique : seul son premier champ (le nom d'algorithme) est lu ;
    // sa longueur annoncée n'a pas à tenir dans le préfixe décodé.
    let _pub_len = r.u32()?;
    let kind = kind_of(r.name()?);
    let encrypted = cipher != "none";
    // Incohérence chiffrement / KDF : fichier altéré, non évalué.
    if encrypted == (kdf == "none") {
        return None;
    }
    Some((encrypted, kind))
}

/// Lit l'en-tête de la clé `path` (lecture seule, bornée) : fichier absent,
/// pas un fichier ordinaire (dossier, lien, point d'analyse), illisible ou
/// non OpenSSH → état correspondant, jamais de panique.
///
/// Le chemin vient d'une session (`IdentityFile` déjà contrôlé par
/// `core::localpath` à la résolution) ; il est recontrôlé ici AVANT tout accès
/// disque (refus des chemins réseau), puis les liens et points d'analyse sont
/// refusés sans être suivis.
#[must_use]
pub fn inspect(path: &Path) -> KeyState {
    if crate::localpath::check_local(&path.to_string_lossy()).is_err() {
        return KeyState::NetworkRefused;
    }
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return KeyState::Missing,
        Err(_) => return KeyState::Unreadable,
    };
    if !meta.file_type().is_file() || is_reparse_point(&meta) {
        return KeyState::NotRegular;
    }
    let Ok(file) = std::fs::File::open(path) else { return KeyState::Unreadable };
    let mut buf = Zeroizing::new(Vec::with_capacity(usize::try_from(MAX_KEY_HEADER_BYTES).unwrap_or(4096)));
    if file.take(MAX_KEY_HEADER_BYTES).read_to_end(&mut buf).is_err() {
        return KeyState::Unreadable;
    }
    match parse_header(&buf) {
        Some((encrypted, kind)) => KeyState::Read { encrypted, kind },
        None => KeyState::Unreadable,
    }
}

#[cfg(windows)]
fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    /// `FILE_ATTRIBUTE_REPARSE_POINT`.
    const REPARSE: u32 = 0x400;
    meta.file_attributes() & REPARSE != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_: &std::fs::Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Rng, TempDir};
    use russh::keys::ssh_key::{Algorithm, EcdsaCurve, LineEnding, PrivateKey};

    fn key_text(alg: Algorithm, pass: Option<&str>) -> String {
        let k = PrivateKey::random(&mut rand::rng(), alg).unwrap();
        let k = match pass {
            Some(p) => k.encrypt(&mut rand::rng(), p).unwrap(),
            None => k,
        };
        k.to_openssh(LineEnding::LF).unwrap().to_string()
    }

    /// Clés générées dans le bac à sable : ed25519 avec et sans passphrase,
    /// ECDSA, RSA 2048 (générée une fois par `ssh-keygen -t rsa -b 2048`, la
    /// génération RSA n'existant plus dans le projet), clé corrompue.
    #[test]
    fn v61_header_of_generated_keys() {
        let d = TempDir::new("keyinfo");
        let cases: [(&str, String, KeyState); 5] = [
            (
                "id_plain",
                key_text(Algorithm::Ed25519, None),
                KeyState::Read { encrypted: false, kind: KeyKind::Ed25519 },
            ),
            (
                "id_protected",
                key_text(Algorithm::Ed25519, Some("phrase de test")),
                KeyState::Read { encrypted: true, kind: KeyKind::Ed25519 },
            ),
            (
                "id_ecdsa",
                key_text(Algorithm::Ecdsa { curve: EcdsaCurve::NistP256 }, None),
                KeyState::Read { encrypted: false, kind: KeyKind::Ecdsa },
            ),
            (
                "id_rsa2048",
                include_str!("../tests/fixtures/rsa2048_openssh").to_owned(),
                KeyState::Read { encrypted: false, kind: KeyKind::Rsa },
            ),
            (
                "id_rsa2048_enc",
                include_str!("../tests/fixtures/rsa2048_openssh_enc").to_owned(),
                KeyState::Read { encrypted: true, kind: KeyKind::Rsa },
            ),
        ];
        for (name, text, want) in cases {
            let p = d.path().join(name);
            std::fs::write(&p, &text).unwrap();
            assert_eq!(inspect(&p), want, "{name}");
            // CRLF : même résultat.
            std::fs::write(&p, text.replace('\n', "\r\n")).unwrap();
            assert_eq!(inspect(&p), want, "{name} CRLF");
        }
        // Corrompue : base64 altéré au milieu de l'en-tête, magie fausse, tronquée.
        let good = key_text(Algorithm::Ed25519, None);
        let p = d.path().join("id_bad");
        let mut bytes = good.clone().into_bytes();
        bytes[45] = b'!';
        std::fs::write(&p, &bytes).unwrap();
        assert_eq!(inspect(&p), KeyState::Unreadable);
        std::fs::write(&p, good.replace("b3BlbnNzaC1rZXktdjE", "AAAAAAAAAAAAAAAAAAA")).unwrap();
        assert_eq!(inspect(&p), KeyState::Unreadable);
        std::fs::write(&p, &good.as_bytes()[..60]).unwrap();
        assert_eq!(inspect(&p), KeyState::Unreadable);
    }

    /// Fichier absent, dossier, non OpenSSH (PEM, PuTTY), énorme : jamais de
    /// panique, jamais plus de `MAX_KEY_HEADER_BYTES` lus.
    #[test]
    fn v61_missing_not_regular_foreign_and_huge() {
        let d = TempDir::new("keyinfo2");
        assert_eq!(inspect(&d.path().join("absent")), KeyState::Missing);
        assert_eq!(inspect(d.path()), KeyState::NotRegular);
        let p = d.path().join("k");
        for foreign in [
            include_str!("../tests/fixtures/rsa_pem"),
            "PuTTY-User-Key-File-3: ssh-ed25519\nEncryption: none\n",
            "",
            "\u{feff}-----BEGIN OPENSSH PRIVATE KEY-----\n",
        ] {
            std::fs::write(&p, foreign).unwrap();
            assert_eq!(inspect(&p), KeyState::Unreadable, "{:?}", foreign.get(..20));
        }
        // 10 Mio de base64 valide après BEGIN : seul le début est lu.
        let mut huge = BEGIN.to_vec();
        huge.push(b'\n');
        huge.extend(std::iter::repeat_n(b'A', 10 * 1024 * 1024));
        std::fs::write(&p, &huge).unwrap();
        assert_eq!(inspect(&p), KeyState::Unreadable);
        // Chemins réseau : refusés sans accès disque.
        for net in [r"\\serveur-inexistant\partage\id", "//serveur-inexistant/p/id", r"\\?\UNC\x\y\id"] {
            assert_eq!(inspect(Path::new(net)), KeyState::NetworkRefused, "{net}");
        }
    }

    /// Bornes de l'en-tête : champs trop longs, nombre de clés ≠ 1, KDF
    /// incohérente ; octets aléatoires : jamais de panique.
    #[test]
    fn v61_header_bounds_and_random_input() {
        fn header(cipher: &[u8], kdf: &[u8], nkeys: u32, alg: &[u8]) -> Vec<u8> {
            let mut raw = MAGIC.to_vec();
            for f in [cipher, kdf, b"".as_slice()] {
                raw.extend(u32::try_from(f.len()).unwrap().to_be_bytes());
                raw.extend(f);
            }
            raw.extend(nkeys.to_be_bytes());
            raw.extend(100u32.to_be_bytes());
            raw.extend(u32::try_from(alg.len()).unwrap().to_be_bytes());
            raw.extend(alg);
            let mut t = BEGIN.to_vec();
            t.push(b'\n');
            t.extend(data_encoding::BASE64.encode(&raw).into_bytes());
            t.extend(b"\n-----END OPENSSH PRIVATE KEY-----\n");
            t
        }
        assert_eq!(
            parse_header(&header(b"none", b"none", 1, b"ssh-ed25519")),
            Some((false, KeyKind::Ed25519))
        );
        assert_eq!(
            parse_header(&header(b"aes256-ctr", b"bcrypt", 1, b"ecdsa-sha2-nistp521")),
            Some((true, KeyKind::Ecdsa))
        );
        assert_eq!(parse_header(&header(b"none", b"none", 1, b"ssh-dss")), Some((false, KeyKind::Other)));
        let long = vec![b'a'; MAX_KEY_HEADER_FIELD_BYTES + 1];
        let edge = vec![b'a'; MAX_KEY_HEADER_FIELD_BYTES];
        assert_eq!(
            parse_header(&header(&edge, b"bcrypt", 1, b"ssh-ed25519")),
            Some((true, KeyKind::Ed25519))
        );
        for bad in [
            header(&long, b"bcrypt", 1, b"ssh-ed25519"),
            header(b"none", b"none", 1, &long),
            header(b"none", b"none", 0, b"ssh-ed25519"),
            header(b"none", b"none", 2, b"ssh-ed25519"),
            header(b"none", b"bcrypt", 1, b"ssh-ed25519"),
            header(b"aes256-ctr", b"none", 1, b"ssh-ed25519"),
            header(b"no\x01ne", b"none", 1, b"ssh-ed25519"),
        ] {
            assert_eq!(parse_header(&bad), None);
        }
        let mut rng = Rng::new(61);
        for i in 0..2000 {
            let mut t = BEGIN.to_vec();
            t.push(b'\n');
            if i % 2 == 0 {
                t.extend(rng.bytes(i % 3000));
            } else {
                t.extend(rng.texty(i % 3000, b"ABCDEFabcdef0123456789+/=\n-"));
            }
            let _ = parse_header(&t);
        }
        // Constante : multiple de 4 (un préfixe base64 se décode seul).
        assert_eq!(MAX_KEY_HEADER_B64_CHARS % 4, 0);
    }
}
