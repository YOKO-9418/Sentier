//! V7 (audit) : planchers de version des dépendances corrigées pour un avis
//! RustSec. Lit le `Cargo.lock` du dépôt (compilé dans le test, aucune E/S
//! à l'exécution) : un retour arrière accidentel d'une de ces crates sous la
//! version corrigée fait échouer la suite de tests.
//!
//! - `curve25519-dalek` ≥ 5.1.0 : RUSTSEC-2026-0620 (calcul faux du moteur
//!   AVX-512 ; non atteignable dans l'exe livré, corrigé quand même).
//! - `url` ≥ 2.5.9 : RUSTSEC-2026-0592 (V5.2.1).
//! - `pin-project-lite` ≥ 0.2.19 : 0.2.16 à 0.2.18 retirées (« yanked ») de crates.io.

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

#[test]
fn v7_lock_parser_sees_known_crates() {
    // Témoin : le petit analyseur lit bien le lock (sinon le plancher ne prouverait rien).
    assert!(!versions("russh").is_empty());
    assert!(versions("crate-qui-n-existe-pas").is_empty());
}
