//! V7 (audit) : planchers de version des dépendances corrigées pour un avis
//! RustSec. Lit le `Cargo.lock` du dépôt (compilé dans le test, aucune E/S
//! à l'exécution) : un retour arrière accidentel d'une de ces crates sous la
//! version corrigée fait échouer la suite de tests.
//!
//! - `curve25519-dalek` ≥ 5.1.0 : RUSTSEC-2026-0620 (calcul faux du moteur
//!   AVX-512 ; non atteignable dans l'exe livré, corrigé quand même).
//! - `url` ≥ 2.5.9 : RUSTSEC-2026-0592 (V5.2.1).
//! - `pin-project-lite` ≥ 0.2.19 : 0.2.16 à 0.2.18 retirées (« yanked ») de crates.io.
//! - 7.1.1 : `serde_json` ≥ 1.0.157 : RUSTSEC-2026-0649, -0650, -0659 ; `serde`,
//!   `serde_core`, `serde_derive` ≥ 1.0.230 : 1.0.229 retirées de crates.io.
//! - 7.1.2 : `p521` ≥ 0.14.1 : RUSTSEC-2026-0662 (0.14.0 aussi retirée) ;
//!   `ecdsa` ≥ 0.17.1 : 0.17.0 retirée de crates.io.
//! - 7.1.2 (audit, avis GitHub absents de la base RustSec) : `russh` ≥ 0.65.4 :
//!   GHSA-ppq4-8rhp-9xrq, GHSA-66vf-xq4p-pg7q (0.65.3), GHSA-7qgr-cjxw-6vjf (0.65.4).
//! - 7.1.5 (même raison) : `russh` ≥ 0.67.1 : GHSA-hh72-x7wx-rm77, GHSA-2g9f-8rqf-xc75
//!   (0.67.0, elle-même retirée de crates.io).

const LOCK: &str = include_str!("../../Cargo.lock");

/// Versions (`major.minor.patch`) de toutes les entrées `name` du lock.
fn versions(name: &str) -> Vec<(u64, u64, u64)> {
    let mut out = Vec::new();
    let mut lines = LOCK.lines();
    while let Some(l) = lines.next() {
        if l.trim() != format!("name = \"{name}\"") {
            continue;
        }
        let Some(v) = lines.next().and_then(|v| v.trim().strip_prefix("version = \"")) else {
            continue;
        };
        let v = v.trim_end_matches('"');
        let core = v.split(['-', '+']).next().unwrap_or(v);
        let mut it = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        out.push((it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0)));
    }
    out
}

fn assert_floor(name: &str, floor: (u64, u64, u64), advisory: &str) {
    let vs = versions(name);
    assert!(!vs.is_empty(), "{name} absent de Cargo.lock");
    for v in vs {
        assert!(v >= floor, "{name} {v:?} < {floor:?} ({advisory})");
    }
}

#[test]
fn v7_rustsec_fixed_versions_floor() {
    assert_floor("curve25519-dalek", (5, 1, 0), "RUSTSEC-2026-0620");
    assert_floor("url", (2, 5, 9), "RUSTSEC-2026-0592");
    assert_floor("pin-project-lite", (0, 2, 19), "versions 0.2.16 à 0.2.18 retirées");
}

/// 7.1.1 (audit, passe outils) : avant la mise à jour, `serde_json` 1.0.154 et
/// `serde*` 1.0.229 faisaient échouer ce test (et `cargo deny check advisories`).
#[test]
fn v711_rustsec_fixed_versions_floor() {
    for id in ["RUSTSEC-2026-0649", "RUSTSEC-2026-0650", "RUSTSEC-2026-0659"] {
        assert_floor("serde_json", (1, 0, 157), id);
    }
    for name in ["serde", "serde_core", "serde_derive"] {
        assert_floor(name, (1, 0, 230), "1.0.229 retirée de crates.io");
    }
}

/// 7.1.2 (audit) : avant la mise à jour, `p521` 0.14.0 et `ecdsa` 0.17.0 faisaient
/// échouer ce test (et `cargo deny check advisories` : 1 vulnérabilité, 2 retraits).
#[test]
fn v712_rustsec_fixed_versions_floor() {
    assert_floor("p521", (0, 14, 1), "RUSTSEC-2026-0662");
    assert_floor("ecdsa", (0, 17, 1), "0.17.0 retirée de crates.io");
}

/// 7.1.2 (audit, passe « avis GitHub ») : avant la mise à jour, `russh` 0.65.1
/// faisait échouer ce test ; ces avis côté client n'étaient pas (encore) dans la
/// base RustSec, donc ni `cargo audit` ni `cargo deny` ne les voyaient.
#[test]
fn v712_github_advisories_russh_floor() {
    for id in ["GHSA-ppq4-8rhp-9xrq", "GHSA-66vf-xq4p-pg7q", "GHSA-7qgr-cjxw-6vjf"] {
        assert_floor("russh", (0, 65, 4), id);
    }
}

/// 7.1.5 (audit, avis GitHub du 2026-12-22) : avant la mise à jour, `russh` 0.65.4
/// faisait échouer ce test ; ces avis n'étaient pas dans la base RustSec.
#[test]
fn v715_github_advisories_russh_floor() {
    for id in ["GHSA-hh72-x7wx-rm77", "GHSA-2g9f-8rqf-xc75"] {
        assert_floor("russh", (0, 67, 1), id);
    }
}

/// 7.1.2 (audit Ra-2) : le contrôle « sources » de cargo-deny (CI `security.yml`,
/// job `securite` de la release) ne bloque que si `deny.toml` le demande ;
/// sans section `[sources]`, une dépendance git passait avec un simple
/// avertissement (vérifié avec cargo-deny 0.22.3). Avant le correctif : échec.
#[test]
fn v712_deny_sources_blocking() {
    const DENY: &str = include_str!("../../deny.toml");
    let section = DENY
        .split("\n[")
        .find(|s| s.starts_with("sources]"))
        .expect("section [sources] absente de deny.toml");
    let lines: Vec<&str> = section.lines().map(str::trim).collect();
    for want in [
        "unknown-registry = \"deny\"",
        "unknown-git = \"deny\"",
        "allow-registry = [\"https://github.com/rust-lang/crates.io-index\"]",
        "allow-git = []",
    ] {
        assert!(lines.contains(&want), "deny.toml [sources] : « {want} » attendu");
    }
}

#[test]
fn v7_lock_parser_sees_known_crates() {
    // Témoin : le petit analyseur lit bien le lock (sinon le plancher ne prouverait rien).
    assert!(!versions("russh").is_empty());
    assert!(versions("crate-qui-n-existe-pas").is_empty());
}

/// 7.1.5 (2026-12-28) : toutes les versions avant la 0.3.8 ont été retirées ; avec la
/// 0.3.6, ce test échouait (et `cargo deny check advisories`).
#[test]
fn v715_field_offset_floor() {
    assert_floor("field-offset", (0, 3, 8), "0.3.3 à 0.3.7 retirées de crates.io");
}
