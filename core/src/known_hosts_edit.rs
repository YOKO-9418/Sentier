//! Gestion de `known_hosts` (V2-F5) : liste des entrées, rattachement aux
//! alias (clair ET haché `|1|` par HMAC), suppression d'une entrée.
//!
//! La réécriture préserve OCTET POUR OCTET toutes les autres lignes (CRLF/LF,
//! commentaires, lignes invalides) ; lignes à marqueur (`@revoked`,
//! `@cert-authority`) affichées mais jamais supprimables ; sauvegarde
//! `.bak-*` (rotation 10) avant toute réécriture atomique.

use std::path::{Path, PathBuf};

use crate::appfile;
use crate::display::tr;
use crate::known_hosts::{host_field, rotate_backups, write_backup, HostField};
use crate::limits::{MAX_KNOWN_HOSTS_BYTES, MAX_KNOWN_HOSTS_SOURCES, MAX_LINE_BYTES};
use crate::ports::FileReplacer;
use crate::tr_fmt;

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
    let target = *lines
        .get(line)
        .ok_or(tr("ligne introuvable (fichier modifié ?)", "line not found (file modified?)"))?;
    let text = String::from_utf8_lossy(content_of(target)).into_owned();
    let e = parse_entry(line, &text)
        .ok_or(tr("cette ligne n'est pas une entrée", "this line is not an entry"))?;
    if !e.deletable() {
        return Err(tr_fmt!(
            "ligne {} protégée ({}) : non supprimable ici",
            "line {} protected ({}): cannot be deleted here",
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
                return Err(tr_fmt!("hôte « {h} » absent de la ligne", "host “{h}” not on the line"));
            }
            // Remplace le seul premier champ, le reste de la ligne est inchangé.
            let field = e.hosts.join(",");
            let start = text.find(&field).ok_or(tr("ligne inattendue", "unexpected line"))?;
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

/// Fichier `known_hosts` affichable (V3 C) : celui du dossier ssh, ou un
/// `UserKnownHostsFile` désigné par au moins une session résolue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KhSource {
    pub path: PathBuf,
    /// Le `known_hosts` du dossier ssh (toujours présent dans la liste).
    pub default: bool,
    /// Sessions qui utilisent ce fichier.
    pub aliases: Vec<String>,
}

/// Clé de comparaison d'un chemin (casse et séparateurs Windows ignorés).
pub fn source_key(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// Sources proposées : `default` en premier (même absent : jamais créé ici),
/// puis chaque fichier DISTINCT désigné par une session (`(alias, fichier
/// résolu)`), seulement s'il EXISTE et est un fichier ordinaire (ni dossier,
/// ni lien) ; chemins réseau (`\\…`, `//…`) refusés ; au plus
/// `MAX_KNOWN_HOSTS_SOURCES` sources. Renvoie aussi le nombre de fichiers écartés.
pub fn sources(default: &Path, sessions: &[(String, Option<PathBuf>)]) -> (Vec<KhSource>, usize) {
    let mut out = vec![KhSource { path: default.to_path_buf(), default: true, aliases: Vec::new() }];
    let mut keys = vec![source_key(default)];
    let mut ignored = 0usize;
    for (alias, file) in sessions {
        let Some(p) = file else {
            if let Some(d) = out.first_mut() {
                d.aliases.push(alias.clone());
            }
            continue;
        };
        let key = source_key(p);
        if let Some(i) = keys.iter().position(|k| *k == key) {
            if let Some(s) = out.get_mut(i) {
                s.aliases.push(alias.clone());
            }
            continue;
        }
        // V5 : contrôle commun (UNC, `\\?\`, `\\.\`, `\??\`…) AVANT tout accès
        // disque : `symlink_metadata` n'est jamais appelé sur un chemin refusé
        // (avant la V5, il l'était même pour un chemin réseau).
        let network = crate::localpath::check_local_path(p).is_err();
        let regular = !network
            && std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && !m.file_type().is_symlink());
        if network || !regular || out.len() >= MAX_KNOWN_HOSTS_SOURCES {
            ignored = ignored.saturating_add(1);
            // Clé retenue : les autres sessions du même fichier ne recomptent pas.
            keys.push(key);
            out.push(KhSource { path: PathBuf::new(), default: false, aliases: Vec::new() });
            continue;
        }
        keys.push(key);
        out.push(KhSource { path: p.clone(), default: false, aliases: vec![alias.clone()] });
    }
    // Retire les emplacements réservés aux fichiers écartés.
    out.retain(|s| s.default || !s.path.as_os_str().is_empty());
    (out, ignored)
}

/// Lecture bornée (absent → vide).
pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    match appfile::read_bounded(path, MAX_KNOWN_HOSTS_BYTES) {
        Ok(b) => Ok(b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(tr_fmt!("known_hosts illisible : {e}", "known_hosts unreadable: {e}")),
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
        return Err(tr(
            "known_hosts a changé depuis l'affichage : actualisez la liste",
            "known_hosts changed since it was displayed: refresh the list",
        )
        .into());
    }
    let (out, removal) = remove(&bytes, line, host)?;
    let backup = write_backup(path, &bytes)
        .map_err(|e| tr_fmt!("sauvegarde impossible : {e}", "could not back up: {e}"))?;
    appfile::write_atomic(path, &out, replacer)
        .map_err(|e| tr_fmt!("écriture impossible : {e}", "could not write: {e}"))?;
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

    /// V5 : parité avec le contrôle ad hoc de la V3 (`\\…`, `//…` refusés)
    /// plus les formes nouvelles de la fonction commune ; refus immédiat
    /// (aucun accès disque : les noms d'hôte n'existent pas, un accès SMB
    /// prendrait des secondes).
    #[test]
    fn v5_sources_refuse_network_forms_parity() {
        let d = TempDir::new("kh-sources-v5");
        let def = d.path().join("known_hosts");
        let local = d.path().join("kh_local");
        std::fs::write(&local, sample()).unwrap();
        // Noms distincts : `source_key` confond `\` et `/` (dédoublonnage).
        let forms = [
            r"\\hote-v5-inexistant\partage\kh1",
            "//hote-v5-inexistant/partage/kh2",
            r"\/hote-v5-inexistant/kh3",
            r"/\hote-v5-inexistant\kh4",
            r"\\?\UNC\hote-v5-inexistant\p\kh5",
            r"\\.\pipe\kh6",
            r"\??\UNC\hote-v5-inexistant\kh7",
            r" \\hote-v5-inexistant\kh8",
        ];
        let mut sessions: Vec<(String, Option<PathBuf>)> =
            forms.iter().enumerate().map(|(i, f)| (format!("r{i}"), Some(PathBuf::from(f)))).collect();
        sessions.push(("local".into(), Some(local.clone())));
        let t = std::time::Instant::now();
        let (s, ignored) = sources(&def, &sessions);
        assert!(t.elapsed() < std::time::Duration::from_millis(500), "refus immédiat");
        assert_eq!(ignored, forms.len());
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].path, local);
    }

    /// V3 C : sources par session (fichier propre, absent, énorme, partagé,
    /// dédoublonné par casse, dossier, réseau, plafond de 16).
    #[test]
    fn sources_per_session_files() {
        let d = TempDir::new("kh-sources");
        let def = d.path().join("ssh").join("known_hosts");
        std::fs::create_dir_all(def.parent().unwrap()).unwrap();
        let web = d.path().join("kh_web");
        std::fs::write(&web, sample()).unwrap();
        let huge = d.path().join("kh_huge");
        std::fs::write(&huge, vec![b'a'; 6 * 1024 * 1024]).unwrap();
        let sessions = vec![
            ("defaut".to_owned(), None),
            ("web".to_owned(), Some(web.clone())),
            ("web2".to_owned(), Some(PathBuf::from(web.to_string_lossy().to_uppercase()))),
            ("absent".to_owned(), Some(d.path().join("kh_absent"))),
            ("dossier".to_owned(), Some(d.path().to_path_buf())),
            ("reseau".to_owned(), Some(PathBuf::from(r"\\hote\partage\kh"))),
            ("enorme".to_owned(), Some(huge.clone())),
            ("aussi-defaut".to_owned(), Some(PathBuf::from(def.to_string_lossy().replace('\\', "/")))),
        ];
        let (s, ignored) = sources(&def, &sessions);
        assert_eq!(ignored, 3, "absent, dossier, réseau");
        assert_eq!(s.len(), 3);
        assert!(s[0].default && s[0].path == def, "défaut en premier, même absent");
        assert_eq!(s[0].aliases, vec!["defaut".to_owned(), "aussi-defaut".to_owned()]);
        assert_eq!(s[1].path, web);
        assert_eq!(s[1].aliases, vec!["web".to_owned(), "web2".to_owned()], "fichier partagé = une source");
        assert_eq!(s[2].path, huge);
        assert!(!d.path().join("kh_absent").exists(), "jamais créé");
        // Énorme : listé comme source, lecture refusée proprement.
        assert!(read(&huge).is_err());
        // Plafond : 16 sources au plus (défaut compris).
        let many: Vec<(String, Option<PathBuf>)> = (0..30)
            .map(|i| {
                let p = d.path().join(format!("kh{i}"));
                std::fs::write(&p, "").unwrap();
                (format!("s{i}"), Some(p))
            })
            .collect();
        let (s, ignored) = sources(&def, &many);
        assert_eq!(s.len(), MAX_KNOWN_HOSTS_SOURCES);
        assert_eq!(ignored, 30 - (MAX_KNOWN_HOSTS_SOURCES - 1));
        // Suppression dans un fichier propre à une session : autres lignes octet pour octet.
        let before = std::fs::read(&web).unwrap();
        let t = line_text(&before, 2);
        let (_, bak) = remove_in_file(&web, 2, &t, None, &RenameReplacer).unwrap();
        assert!(bak.file_name().unwrap().to_string_lossy().starts_with("kh_web.bak-"));
        let after = std::fs::read(&web).unwrap();
        let (exp, _) = remove(&before, 2, None).unwrap();
        assert_eq!(after, exp);
        assert_eq!(std::fs::read(&bak).unwrap(), before);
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
