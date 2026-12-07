//! Génère `THIRD-PARTY-NOTICES.txt` : avis de licence des composants tiers compilés dans
//! `sentier.exe` (REPRISE.md, section 8 « Licence », point 1).
//!
//! - Composants : dépendances NORMALES du binaire (`cargo metadata --filter-platform`, une fois
//!   par cible livrée : x64 et ARM64, UNION des deux ; un seul fichier pour les deux archives ;
//!   dépendances de développement et de build exclues : elles ne sont pas dans l'exe), hors code
//!   du dépôt (membres du workspace, stub `pageant`) ; plus la bibliothèque standard Rust, liée
//!   statiquement.
//! - Textes : fichiers de licence livrés DANS chaque crate (registre cargo local, rien n'est
//!   téléchargé) ; à défaut, texte standard SPDX livré avec la toolchain Rust
//!   (`<sysroot>/share/doc/rust/licenses`) ou rangé dans `tools/licenses/`, signalé comme tel.
//!   Textes identiques regroupés. Crate sans aucun texte trouvé : ÉCHEC (rien n'est écrit).
//! - Aucun chemin absolu écrit : seulement nom, version, licence, auteurs déclarés et nom de
//!   fichier relatif au crate. Lecture bornée (taille par fichier, nombre de fichiers).
//!
//! Usage (racine du dépôt, toolchain MSVC de rustup) :
//!   cargo run --locked -p sshclient --example third_party_notices -- THIRD-PARTY-NOTICES.txt

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use sshclient_app::notices::{lock_fingerprint, FINGERPRINT_PREFIX};

/// Cibles livrées (7.1.0 : x64 et ARM64) : les composants sont l'union des deux.
const TARGETS: [&str; 2] = ["x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"];
/// Taille maximale d'un fichier de licence lu.
const MAX_FILE: u64 = 512 * 1024;
/// Nombre maximal de fichiers de licence retenus par crate.
const MAX_FILES_PER_CRATE: usize = 16;
const ROOT_PACKAGE: &str = "sshclient";

type Res<T> = Result<T, String>;

struct Crate {
    name: String,
    version: String,
    license: String,
    authors: Vec<String>,
    /// (nom de fichier relatif, index du texte)
    texts: Vec<(String, usize)>,
    standard: bool,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("third_party_notices : {e}");
        std::process::exit(1);
    }
}

fn run() -> Res<()> {
    let out = std::env::args().nth(1).ok_or("usage : third_party_notices <fichier de sortie>")?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().ok_or("racine du dépôt introuvable")?;
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let lock = std::fs::read_to_string(root.join("Cargo.lock")).map_err(|e| format!("Cargo.lock : {e}"))?;
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let sysroot = command_text(Command::new(rustc).args(["--print", "sysroot"]))?;
    let std_licenses = PathBuf::from(sysroot.trim()).join("share").join("doc").join("rust").join("licenses");

    // Union, par identifiant de paquet, des composants de chaque cible livrée.
    let mut selected: BTreeMap<String, Value> = BTreeMap::new();
    for target in TARGETS {
        let meta = command_json(
            Command::new(&cargo)
                .args(["metadata", "--format-version", "1", "--locked", "--filter-platform", target])
                .current_dir(root),
        )?;
        for (id, p) in shipped_packages(&meta)? {
            selected.entry(id).or_insert(p);
        }
    }

    let mut texts: Vec<(String, Vec<String>)> = Vec::new();
    let mut crates = Vec::new();
    for p in selected.values() {
        let name = str_of(p, "name").to_owned();
        let version = str_of(p, "version").to_owned();
        let license = p.get("license").and_then(Value::as_str).unwrap_or("(non déclarée)").to_owned();
        let authors = p
            .get("authors")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        let dir = PathBuf::from(str_of(p, "manifest_path"));
        let dir = dir.parent().ok_or("dossier de crate invalide")?;
        let mut files = license_files(dir, p.get("license_file").and_then(Value::as_str));
        let standard = files.is_empty();
        if standard {
            files = spdx_ids(&license)
                .into_iter()
                .filter_map(|id| {
                    // Toolchain Rust d'abord, sinon copie exacte rangée dans le dépôt
                    // (`tools/licenses/<id>.txt`, provenance dans REPRISE.md).
                    let f = std_licenses.join(format!("{id}.txt"));
                    let repo = root.join("tools").join("licenses").join(format!("{id}.txt"));
                    read_bounded(&f)
                        .or_else(|| read_bounded(&repo))
                        .map(|t| (format!("texte standard SPDX {id}"), t))
                })
                .collect();
        }
        let label = format!("{name} {version}");
        let mut refs = Vec::new();
        for (file, text) in files {
            let idx = intern(&mut texts, text, format!("{label} ({file})"));
            refs.push((file, idx));
        }
        crates.push(Crate { name, version, license, authors, texts: refs, standard });
    }
    crates.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));

    // Bibliothèque standard Rust (liée statiquement dans l'exe).
    let mut std_refs = Vec::new();
    for id in ["MIT", "Apache-2.0"] {
        let f = std_licenses.join(format!("{id}.txt"));
        let text = read_bounded(&f).ok_or(format!("texte {id} de la toolchain Rust introuvable"))?;
        let idx = intern(&mut texts, text, format!("bibliothèque standard Rust ({id})"));
        std_refs.push((id.to_owned(), idx));
    }

    let missing: Vec<&Crate> = crates.iter().filter(|c| c.texts.is_empty()).collect();
    if !missing.is_empty() {
        let names: Vec<String> =
            missing.iter().map(|c| format!("{} {} ({})", c.name, c.version, c.license)).collect();
        return Err(format!("aucun texte de licence trouvé pour : {}", names.join(", ")));
    }

    let doc = render(&lock, &crates, &std_refs, &texts);
    std::fs::write(root.join(&out), doc).map_err(|e| format!("écriture de {out} : {e}"))?;
    let standard = crates.iter().filter(|c| c.standard).count();
    println!(
        "{out} : {} composants + bibliothèque standard Rust, {} textes distincts ({standard} crate(s) sans fichier de licence : texte standard SPDX).",
        crates.len(),
        texts.len()
    );
    Ok(())
}

/// Paquets tiers compilés dans l'exe pour une cible : parcours des dépendances NORMALES depuis
/// le binaire, hors code du dépôt (workspace, stub local : couverts par LICENSE).
fn shipped_packages(meta: &Value) -> Res<Vec<(String, Value)>> {
    let packages = arr(meta, "packages")?;
    let by_id: BTreeMap<&str, &Value> =
        packages.iter().filter_map(|p| Some((p.get("id")?.as_str()?, p))).collect();
    let members: BTreeSet<&str> = arr(meta, "workspace_members")?.iter().filter_map(Value::as_str).collect();
    let root_id = packages
        .iter()
        .find(|p| str_of(p, "name") == ROOT_PACKAGE && p.get("source").is_some_and(Value::is_null))
        .and_then(|p| p.get("id")?.as_str())
        .ok_or("paquet racine introuvable")?;
    let nodes = meta.get("resolve").ok_or("résolution absente")?;
    let nodes: BTreeMap<&str, &Value> =
        arr(nodes, "nodes")?.iter().filter_map(|n| Some((n.get("id")?.as_str()?, n))).collect();

    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::from([root_id]);
    while let Some(id) = queue.pop_front() {
        if !seen.insert(id) {
            continue;
        }
        let Some(node) = nodes.get(id) else { continue };
        for dep in node.get("deps").and_then(Value::as_array).into_iter().flatten() {
            let normal = dep
                .get("dep_kinds")
                .and_then(Value::as_array)
                .is_some_and(|k| k.iter().any(|k| k.get("kind").is_some_and(Value::is_null)));
            if let (true, Some(pkg)) = (normal, dep.get("pkg").and_then(Value::as_str)) {
                queue.push_back(pkg);
            }
        }
    }
    Ok(seen
        .into_iter()
        .filter_map(|id| Some((id, *by_id.get(id)?)))
        .filter(|(id, p)| !members.contains(id) && !p.get("source").is_some_and(Value::is_null))
        .map(|(id, p)| (id.to_owned(), p.clone()))
        .collect())
}

fn render(
    lock: &str,
    crates: &[Crate],
    std_refs: &[(String, usize)],
    texts: &[(String, Vec<String>)],
) -> String {
    let mut s = String::new();
    let refs =
        |r: &[(String, usize)]| r.iter().map(|(_, i)| format!("[{}]", i + 1)).collect::<Vec<_>>().join(" ");
    let _ = writeln!(s, "Sentier : avis des composants tiers (THIRD-PARTY-NOTICES)");
    let _ = writeln!(s, "==========================================================");
    let _ = writeln!(s);
    let _ =
        writeln!(s, "Fichier généré par app/examples/third_party_notices.rs : ne pas modifier à la main.");
    let _ = writeln!(s, "{FINGERPRINT_PREFIX}{}", lock_fingerprint(lock));
    let _ = writeln!(s);
    let _ =
        writeln!(s, "Sentier est distribué sous GPL-3.0-only (fichier LICENSE). Il contient les composants");
    let _ =
        writeln!(s, "ci-dessous, chacun sous sa propre licence, dont le texte est reproduit en partie 2.");
    let _ = writeln!(
        s,
        "Pour un composant à licences multiples (« A OR B »), Sentier l'utilise sous une licence"
    );
    let _ = writeln!(s, "compatible avec la GPL-3.0 (Slint : GPL-3.0-only).");
    let _ = writeln!(s);
    let _ = writeln!(s, "1. Composants ({} crates + bibliothèque standard Rust)", crates.len());
    let _ = writeln!(s, "------------------------------------------------------");
    let _ = writeln!(s);
    let _ = writeln!(
        s,
        "- Bibliothèque standard Rust (The Rust Project Developers) : MIT OR Apache-2.0 : textes {}",
        refs(std_refs)
    );
    for c in crates {
        let _ = write!(s, "- {} {} : {} : textes {}", c.name, c.version, c.license, refs(&c.texts));
        if c.standard {
            let _ = write!(s, " (aucun fichier de licence dans le paquet : texte standard SPDX)");
        }
        let _ = writeln!(s);
        if !c.authors.is_empty() {
            let _ = writeln!(s, "    auteurs déclarés : {}", c.authors.join(", "));
        }
    }
    let _ = writeln!(s);
    let _ = writeln!(s, "2. Textes de licence");
    let _ = writeln!(s, "--------------------");
    for (i, (text, users)) in texts.iter().enumerate() {
        let _ = writeln!(s);
        let _ = writeln!(s, "======== [{}] {} ========", i + 1, users.join(" ; "));
        let _ = writeln!(s);
        let _ = writeln!(s, "{text}");
    }
    s
}

/// Ajoute un texte (dédoublonné) ; renvoie son index.
fn intern(texts: &mut Vec<(String, Vec<String>)>, text: String, user: String) -> usize {
    if let Some(i) = texts.iter().position(|(t, _)| *t == text) {
        if let Some((_, u)) = texts.get_mut(i) {
            u.push(user);
        }
        return i;
    }
    texts.push((text, vec![user]));
    texts.len() - 1
}

/// Fichiers de licence du crate : racine (LICENSE*, LICENCE*, COPYING*, NOTICE*,
/// COPYRIGHT*, UNLICENSE*), dossier `LICENSES/`, et `license-file` du manifeste.
fn license_files(dir: &Path, license_file: Option<&str>) -> Vec<(String, String)> {
    const PREFIXES: [&str; 6] = ["LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE"];
    let mut names: BTreeSet<String> = BTreeSet::new();
    let list = |sub: &Path| -> Vec<String> {
        std::fs::read_dir(sub)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().to_str().map(str::to_owned))
            .collect()
    };
    for n in list(dir) {
        if PREFIXES.iter().any(|p| n.to_ascii_uppercase().starts_with(p)) {
            names.insert(n);
        }
    }
    for n in list(&dir.join("LICENSES")) {
        names.insert(format!("LICENSES/{n}"));
    }
    if let Some(f) = license_file {
        // Chemin relatif au crate seulement (jamais absolu, jamais « .. »).
        let p = Path::new(f);
        if p.is_relative() && !p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            names.insert(f.replace('\\', "/"));
        }
    }
    names
        .into_iter()
        .take(MAX_FILES_PER_CRATE)
        .filter_map(|n| read_bounded(&dir.join(&n)).map(|t| (n, t)))
        .collect()
}

/// Texte d'un fichier borné en taille, fins de ligne normalisées, blancs finaux retirés.
fn read_bounded(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
    let text = text.trim_end().to_owned();
    (!text.trim().is_empty()).then_some(text)
}

/// Identifiants SPDX d'une expression (« MIT OR Apache-2.0 WITH LLVM-exception »…).
fn spdx_ids(expr: &str) -> Vec<String> {
    expr.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '/')
        .filter(|t| !t.is_empty() && !matches!(*t, "OR" | "AND" | "WITH"))
        .map(|t| t.trim_end_matches('+').to_owned())
        .collect()
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn arr<'a>(v: &'a Value, key: &str) -> Res<&'a Vec<Value>> {
    v.get(key).and_then(Value::as_array).ok_or(format!("champ « {key} » absent"))
}

fn command_text(cmd: &mut Command) -> Res<String> {
    let out = cmd.output().map_err(|e| format!("lancement impossible : {e}"))?;
    if !out.status.success() {
        return Err(format!("échec : {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("sortie non UTF-8 : {e}"))
}

fn command_json(cmd: &mut Command) -> Res<Value> {
    serde_json::from_str(&command_text(cmd)?).map_err(|e| format!("JSON invalide : {e}"))
}
