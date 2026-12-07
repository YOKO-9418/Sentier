//! `THIRD-PARTY-NOTICES.txt` (section 8 de REPRISE.md, point 1) : à jour de `Cargo.lock`
//! et sans chemin local. Régénération :
//!   cargo run --locked -p sshclient --example third_party_notices -- THIRD-PARTY-NOTICES.txt

use std::path::PathBuf;

use sshclient_app::notices::{lock_fingerprint, FINGERPRINT_PREFIX};

fn read(name: &str) -> Result<String, String> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join(name);
    std::fs::read_to_string(&p).map_err(|e| format!("{name} : {e}"))
}

#[test]
fn notices_match_cargo_lock() -> Result<(), String> {
    let lock = read("Cargo.lock")?;
    let notices = read("THIRD-PARTY-NOTICES.txt")?;
    let line = format!("{FINGERPRINT_PREFIX}{}", lock_fingerprint(&lock));
    assert!(
        notices.lines().any(|l| l == line),
        "THIRD-PARTY-NOTICES.txt n'est plus à jour de Cargo.lock : le régénérer (voir l'en-tête de ce test)"
    );
    Ok(())
}

/// 7.1.0 : un seul fichier d'avis pour les deux archives (x64 et ARM64) : il couvre la
/// bibliothèque d'import Windows de CHAQUE architecture (échouait avant : x64 seulement).
#[test]
fn v71_notices_cover_both_architectures() -> Result<(), String> {
    let notices = read("THIRD-PARTY-NOTICES.txt")?;
    for name in ["\n- windows_x86_64_msvc ", "\n- windows_aarch64_msvc "] {
        assert!(notices.contains(name), "{name:?} absent");
    }
    // Négatif : les bibliothèques d'import d'architectures non livrées restent absentes.
    for name in ["\n- windows_i686_msvc ", "\n- windows_x86_64_gnu ", "\n- windows_aarch64_gnullvm "] {
        assert!(!notices.contains(name), "{name:?} présent alors que non livré");
    }
    Ok(())
}

/// `NOTICE` : licence MIT de Windows Terminal recopiée à l'identique (lue le 2026-12-06),
/// plus aucun point « à vérifier ».
#[test]
fn notice_has_exact_windows_terminal_license() -> Result<(), String> {
    let notice = read("NOTICE")?;
    assert!(notice.contains("\nCopyright (c) Microsoft Corporation. All rights reserved.\n\nMIT License\n"));
    assert!(notice.contains("THE SOFTWARE IS PROVIDED *AS IS*, WITHOUT WARRANTY OF ANY KIND, EXPRESS OR\n"));
    assert!(!notice.contains("À VÉRIFIER"));
    assert!(notice.contains("Copyright (C) 2026 Sentier contributors"));
    Ok(())
}

#[test]
fn notices_cover_key_components_and_no_local_path() -> Result<(), String> {
    let notices = read("THIRD-PARTY-NOTICES.txt")?;
    for name in
        ["\n- slint ", "\n- russh ", "\n- alacritty_terminal ", "\n- tokio ", "Bibliothèque standard Rust"]
    {
        assert!(notices.contains(name), "{name:?} absent");
    }
    for bad in [":\\Users\\", ":/Users/", ":\\\\Users\\\\", "\\\\?\\", ".cargo\\registry", ".cargo/registry"]
    {
        assert!(!notices.contains(bad), "chemin local dans le fichier d'avis : {bad:?}");
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let lower = notices.to_lowercase();
        assert!(!lower.contains(&profile.to_lowercase()), "chemin du profil dans le fichier d'avis");
        assert!(
            !lower.contains(&profile.replace('\\', "/").to_lowercase()),
            "chemin du profil (/) dans le fichier d'avis"
        );
    }
    Ok(())
}
