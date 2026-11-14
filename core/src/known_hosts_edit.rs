//! Gestion de `known_hosts` (V2-F5) : liste des entrées, rattachement aux
//! alias (clair ET haché `|1|` par HMAC), suppression d'une entrée.
//!
//! La réécriture préserve OCTET POUR OCTET toutes les autres lignes (CRLF/LF,
//! commentaires, lignes invalides) ; lignes à marqueur (`@revoked`,
//! `@cert-authority`) affichées mais jamais supprimables ; sauvegarde
//! `.bak-*` (rotation 10) avant toute réécriture atomique.

use std::path::{Path, PathBuf};

use crate::appfile;
use crate::known_hosts::{host_field, rotate_backups, write_backup, HostField};
use crate::limits::{MAX_KNOWN_HOSTS_BYTES, MAX_LINE_BYTES};
use crate::ports::FileReplacer;

/// Une entrée affichable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KhEntry {
    /// Index de ligne (0 = première).
    pub line: usize,
    /// `@revoked` / `@cert-authority`, sinon vide.
    pub marker: String,
    /// Motifs d'hôtes (un seul champ haché `|1|…` affiché tel quel).
    pub hosts: Vec<String>,
    pub hashed: bool,
    pub key_type: String,
    /// Empreinte SHA256 (vide si la clé est illisible).
    pub fingerprint: String,
    /// Alias de la liste rattachés à cette entrée.
    pub aliases: Vec<String>,
}

impl KhEntry {
    pub fn deletable(&self) -> bool {
        self.marker.is_empty()
    }
}

/// Lignes avec leur fin de ligne d'origine (`\n`, `\r\n` ou rien).
fn split_lines(bytes: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'\n' {
            out.push(bytes.get(start..=i).unwrap_or(&[]));
            start = i.saturating_add(1);
        }
    }
    if start < bytes.len() {
        out.push(bytes.get(start..).unwrap_or(&[]));
    }
    out
}

fn content_of(line: &[u8]) -> &[u8] {
    let l = line.strip_suffix(b"\n").unwrap_or(line);
    l.strip_suffix(b"\r").unwrap_or(l)
}

/// Analyse une ligne (texte sans fin de ligne).
fn parse_entry(idx: usize, text: &str) -> Option<KhEntry> {
    let t = text.trim();
    if t.is_empty() || t.starts_with('#') || t.len() > MAX_LINE_BYTES {
        return None;
    }
    let mut it = t.split_whitespace();
    let mut first = it.next()?;
    let mut marker = String::new();
    if first.starts_with('@') {
        marker = first.to_owned();
        first = it.next()?;
    }
    let key_type = it.next()?.to_owned();
    let b64 = it.next()?;
    let fingerprint = ssh_key::PublicKey::from_openssh(&format!("{key_type} {b64}"))
        .map(|k| k.fingerprint(ssh_key::HashAlg::Sha256).to_string())
        .unwrap_or_default();
    // Clé illisible : ligne invalide (conservée telle quelle, non listée).
    if fingerprint.is_empty() {
        return None;
    }
    let hashed = first.starts_with("|1|");
    let hosts = if hashed { vec![first.to_owned()] } else { first.split(',').map(str::to_owned).collect() };
    Some(KhEntry { line: idx, marker, hosts, hashed, key_type, fingerprint, aliases: Vec::new() })
}

/// Liste les entrées ; `targets` : (alias, nom de clé d'hôte, port) pour le rattachement.
pub fn list(bytes: &[u8], targets: &[(String, String, u16)]) -> Vec<KhEntry> {
    let mut out = Vec::new();
    for (i, l) in split_lines(bytes).into_iter().enumerate() {
        let text = String::from_utf8_lossy(content_of(l));
        let Some(mut e) = parse_entry(i, &text) else { continue };
        let field = if e.hashed { e.hosts.first().cloned().unwrap_or_default() } else { e.hosts.join(",") };
        if let Some(hf) = HostField::parse(&field) {
            for (alias, host, port) in targets {
                let name = host_field(host, *port).to_lowercase();
                let chars: Vec<char> = name.chars().collect();
                if hf.matches(&name, &chars) {
                    e.aliases.push(alias.clone());
                }
            }
        }
        out.push(e);
    }
    out
}

/// Résultat d'une suppression.
#[derive(Debug, PartialEq, Eq)]
pub enum Removal {
    /// Seul l'hôte choisi a été retiré de la liste de motifs.
    HostRemoved,
    /// La ligne entière a été retirée.
    LineRemoved,
}

/// Retire de `bytes` l'entrée de la ligne `line` : seulement l'hôte `host` si
/// la ligne en liste plusieurs (en clair), sinon la ligne entière. Toutes
/// les autres lignes sont conservées octet pour octet.
pub fn remove(bytes: &[u8], line: usize, host: Option<&str>) -> Result<(Vec<u8>, Removal), String> {
    let lines = split_lines(bytes);
    let target = *lines.get(line).ok_or("ligne introuvable (fichier modifié ?)")?;
    let text = String::from_utf8_lossy(content_of(target)).into_owned();
    let e = parse_entry(line, &text).ok_or("cette ligne n'est pas une entrée")?;
    if !e.deletable() {
        return Err(format!(
            "ligne {} protégée ({}) : non supprimable ici",
            line.saturating_add(1),
            e.marker
        ));
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut removal = Removal::LineRemoved;
    for (i, l) in lines.iter().enumerate() {
        if i != line {
            out.extend_from_slice(l);
            continue;
        }
        if let (Some(h), false, true) = (host, e.hashed, e.hosts.len() > 1) {
            let kept: Vec<&String> = e.hosts.iter().filter(|x| x.as_str() != h).collect();
            if kept.len() == e.hosts.len() {
                return Err(format!("hôte « {h} » absent de la ligne"));
            }
            // Remplace le seul premier champ, le reste de la ligne est inchangé.
            let field = e.hosts.join(",");
            let start = text.find(&field).ok_or("ligne inattendue")?;
            let new_field = kept.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",");
            let mut new_line = String::with_capacity(text.len());
            new_line.push_str(text.get(..start).unwrap_or(""));
            new_line.push_str(&new_field);
            new_line.push_str(text.get(start.saturating_add(field.len())..).unwrap_or(""));
            out.extend_from_slice(new_line.as_bytes());
            out.extend_from_slice(l.get(content_of(l).len()..).unwrap_or(&[]));
            removal = Removal::HostRemoved;
        }
    }
    Ok((out, removal))
}

/// Lecture bornée (absent → vide).
pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    match appfile::read_bounded(path, MAX_KNOWN_HOSTS_BYTES) {
        Ok(b) => Ok(b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("known_hosts illisible : {e}")),
    }
}

/// Supprime l'entrée dans le fichier : relit, vérifie que la ligne n'a pas
/// changé, sauvegarde `.bak-*` (rotation 10), réécrit atomiquement.
pub fn remove_in_file(
    path: &Path,
    line: usize,
    expected_line_text: &str,
    host: Option<&str>,
    replacer: &dyn FileReplacer,
) -> Result<(Removal, PathBuf), String> {
    let bytes = read(path)?;
    let current = split_lines(&bytes)
        .get(line)
        .map(|l| String::from_utf8_lossy(content_of(l)).into_owned())
        .unwrap_or_default();
    if current != expected_line_text {
        return Err("known_hosts a changé depuis l'affichage : actualisez la liste".into());
    }
    let (out, removal) = remove(&bytes, line, host)?;
    let backup = write_backup(path, &bytes).map_err(|e| format!("sauvegarde impossible : {e}"))?;
    appfile::write_atomic(path, &out, replacer).map_err(|e| format!("écriture impossible : {e}"))?;
    rotate_backups(path);
    Ok((removal, backup))
}

/// Texte d'une ligne (pour la vérification avant suppression).
pub fn line_text(bytes: &[u8], line: usize) -> String {
    split_lines(bytes)
        .get(line)
        .map(|l| String::from_utf8_lossy(content_of(l)).into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::RenameReplacer;
    use crate::testutil::{Rng, TempDir};
    use hmac::{KeyInit, Mac};

    fn key(seed: u8) -> String {
        let k = ssh_key::PrivateKey::from(ssh_key::private::Ed25519Keypair::from_seed(&[seed; 32]));
        k.public_key().to_openssh().unwrap()
    }

    fn hashed(name: &str) -> String {
        let salt = [7u8; 20];
        let mut mac = <hmac::Hmac<sha1::Sha1> as KeyInit>::new_from_slice(&salt).unwrap();
        mac.update(name.as_bytes());
        let h = mac.finalize().into_bytes();
        format!("|1|{}|{}", data_encoding::BASE64.encode(&salt), data_encoding::BASE64.encode(&h))
    }

    fn sample() -> Vec<u8> {
        let mut s = String::new();
        s.push_str("# commentaire en tête\r\n");
        s.push_str(&format!("web.example,10.0.0.1 {}\r\n", key(1)));
        s.push_str(&format!("[db.example]:2222 {}\n", key(2)));
        s.push_str("ligne invalide sans clé\n");
        s.push_str(&format!("{} {}\n", hashed("cache.example"), key(3)));
        s.push_str(&format!("@cert-authority *.example {}\n", key(4)));
        s.push_str(&format!("@revoked old.example {}\n", key(5)));
        s.push_str(&format!("seul.example {}", key(6)));
        s.into_bytes()
    }

    #[test]
    fn list_fingerprints_and_aliases() {
        let b = sample();
        let targets = vec![
            ("web".to_string(), "web.example".to_string(), 22u16),
            ("db".to_string(), "db.example".to_string(), 2222),
            ("cache".to_string(), "cache.example".to_string(), 22),
            ("x".to_string(), "x.example".to_string(), 22),
        ];
        let l = list(&b, &targets);
        assert_eq!(l.len(), 6);
        assert_eq!(l[0].hosts, vec!["web.example", "10.0.0.1"]);
        assert_eq!(l[0].aliases, vec!["web"]);
        assert_eq!(l[1].aliases, vec!["db"]);
        assert!(l[2].hashed && l[2].aliases == vec!["cache"], "haché retrouvé par HMAC");
        assert_eq!(l[3].marker, "@cert-authority");
        assert!(l[3].aliases.contains(&"x".to_string()), "motif *.example");
        assert!(!l[3].deletable() && !l[4].deletable());
        assert!(l.iter().all(|e| e.fingerprint.starts_with("SHA256:")));
        assert_eq!(l[0].key_type, "ssh-ed25519");
    }

    #[test]
    fn removal_preserves_other_lines_byte_for_byte() {
        let b = sample();
        let lines = split_lines(&b);
        // Une seule entrée d'une liste : le reste de la ligne (et du fichier) est intact.
        let (out, r) = remove(&b, 1, Some("10.0.0.1")).unwrap();
        assert_eq!(r, Removal::HostRemoved);
        let ol = split_lines(&out);
        assert_eq!(ol.len(), lines.len());
        assert_eq!(ol[1], format!("web.example {}\r\n", key(1)).as_bytes());
        for i in [0usize, 2, 3, 4, 5, 6, 7] {
            assert_eq!(ol[i], lines[i], "ligne {i}");
        }
        // Ligne entière (haché, puis dernière ligne sans fin de ligne).
        let (out, r) = remove(&b, 4, None).unwrap();
        assert_eq!(r, Removal::LineRemoved);
        let expect: Vec<u8> =
            lines.iter().enumerate().filter(|(i, _)| *i != 4).flat_map(|(_, l)| l.to_vec()).collect();
        assert_eq!(out, expect);
        let (out, _) = remove(&b, 7, None).unwrap();
        let expect: Vec<u8> = lines.iter().take(7).flat_map(|l| l.to_vec()).collect();
        assert_eq!(out, expect);
        // Liste entière sans hôte précisé : ligne retirée.
        let (_, r) = remove(&b, 1, None).unwrap();
        assert_eq!(r, Removal::LineRemoved);
        // Protégées et non-entrées.
        assert!(remove(&b, 5, None).unwrap_err().contains("protégée"));
        assert!(remove(&b, 6, None).unwrap_err().contains("protégée"));
        assert!(remove(&b, 0, None).is_err());
        assert!(remove(&b, 3, None).is_err());
        assert!(remove(&b, 99, None).is_err());
        assert!(remove(&b, 1, Some("absent")).is_err());
    }

    #[test]
    fn file_removal_backup_rotation_and_hostile_input() {
        let d = TempDir::new("kh-edit");
        let p = d.path().join("known_hosts");
        std::fs::write(&p, sample()).unwrap();
        let before = std::fs::read(&p).unwrap();
        let t = line_text(&before, 2);
        let (r, bak) = remove_in_file(&p, 2, &t, None, &RenameReplacer).unwrap();
        assert_eq!(r, Removal::LineRemoved);
        assert_eq!(std::fs::read(&bak).unwrap(), before, "sauvegarde = contenu d'origine");
        // Ligne modifiée entre-temps : refus.
        assert!(remove_in_file(&p, 1, "autre texte", None, &RenameReplacer).is_err());
        // Rotation : 10 sauvegardes au plus.
        for i in 0..12 {
            std::fs::write(d.path().join(format!("known_hosts.bak-20200101-0000{i:02}")), "").unwrap();
        }
        let b = std::fs::read(&p).unwrap();
        let t = line_text(&b, 1);
        remove_in_file(&p, 1, &t, Some("10.0.0.1"), &RenameReplacer).unwrap();
        let n = std::fs::read_dir(d.path())
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains(".bak-"))
            .count();
        assert_eq!(n, 10);
        // Absent, énorme, aléatoire : jamais de panique.
        assert!(read(&d.path().join("absent")).unwrap().is_empty());
        std::fs::write(&p, vec![b'a'; 6 * 1024 * 1024]).unwrap();
        assert!(read(&p).is_err());
        let mut rng = Rng::new(4);
        for _ in 0..200 {
            let b = rng.texty(600, b" ,|@\r\n#[]:ssh-ed25519AAAA");
            let l = list(&b, &[("a".into(), "a".into(), 22)]);
            for e in l {
                let _ = remove(&b, e.line, e.hosts.first().map(String::as_str));
            }
        }
    }
}
