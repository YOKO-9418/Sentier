//! Sauvegarde chiffrée (V2-F6) avec le VRAI DPAPI dans le bac à sable :
//! passphrases déchiffrées pour l'export, reprotégées à l'import, jamais en
//! clair sur disque ; mémoire privée revenue au niveau d'avant après une
//! dérivation Argon2id de 64 Mio.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use sshclient_core::backup::{self, BackupData, BackupSecret, KdfParams};
use sshclient_core::secret::SecretString;
use sshclient_core::testutil::TempDir;
use sshclient_core::vault::Vault;
use sshclient_platform::dpapi::DpapiStore;
use sshclient_platform::replace::WinReplacer;

const SECRET: &str = "Passphrase-Sauvegarde-DPAPI-5b7f";

#[test]
fn dpapi_secrets_reprotected_after_import() {
    let d = TempDir::new("backup-dpapi");
    let (a_home, b_home) = (d.path().join("a"), d.path().join("b"));
    let (mut va, _) = Vault::load(
        a_home.join("data").join("secrets.json"),
        a_home.clone(),
        Arc::new(DpapiStore),
        Arc::new(WinReplacer),
    );
    let key_a = format!("{}\\.ssh\\id", a_home.display());
    va.set(&key_a, &SecretString::from_str_copy(SECRET)).unwrap();
    // Export : déchiffré (DPAPI) puis chiffré par mot de passe.
    let data = BackupData {
        version: 1,
        secrets: va
            .key_paths()
            .iter()
            .map(|k| BackupSecret {
                key: backup::relativize(k, &a_home),
                passphrase: va.get(k).unwrap().unwrap().expose().to_owned(),
            })
            .collect(),
        ..Default::default()
    };
    assert_eq!(data.secrets[0].key, "~/.ssh/id");
    let json = backup::to_json(&data).unwrap();
    let pw = SecretString::from_str_copy("mot-de-passe-de-sauvegarde");
    let file = backup::seal(&pw, KdfParams::default(), json.expose()).unwrap();
    let out = d.path().join("sauvegarde.sshcbk");
    std::fs::write(&out, &file).unwrap();
    // Import dans un autre profil : reprotégé par DPAPI.
    let back = backup::from_json(&backup::open(&pw, &std::fs::read(&out).unwrap()).unwrap()).unwrap();
    let (mut vb, _) = Vault::load(
        b_home.join("data").join("secrets.json"),
        b_home.clone(),
        Arc::new(DpapiStore),
        Arc::new(WinReplacer),
    );
    for s in &back.secrets {
        vb.set(&backup::expand(&s.key, &b_home), &SecretString::from_str_copy(&s.passphrase)).unwrap();
    }
    let key_b = format!("{}/.ssh/id", b_home.display());
    assert_eq!(vb.get(&key_b).unwrap().unwrap().expose(), SECRET);
    // Recherche binaire : aucune passphrase en clair (UTF-8 et UTF-16) nulle part.
    let utf16: Vec<u8> = SECRET.encode_utf16().flat_map(u16::to_le_bytes).collect();
    for p in walk(d.path()) {
        let raw = std::fs::read(&p).unwrap();
        assert!(!raw.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()), "{}", p.display());
        assert!(!raw.windows(utf16.len()).any(|w| w == utf16.as_slice()), "{}", p.display());
    }
}

fn walk(p: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(p).unwrap().flatten() {
        if e.path().is_dir() {
            v.extend(walk(&e.path()));
        } else {
            v.push(e.path());
        }
    }
    v
}

#[test]
fn argon2_memory_released_after_derivation() {
    let pw = SecretString::from_str_copy("mot-de-passe-de-sauvegarde");
    let p = KdfParams { mem_kib: 64 * 1024, iterations: 1, parallelism: 1 };
    // Première dérivation : chauffe (allocations paresseuses du processus).
    backup::derive(&pw, &[1u8; 16], p).unwrap();
    let before = sshclient_platform::process::memory().unwrap().private;
    for _ in 0..3 {
        backup::derive(&pw, &[2u8; 16], p).unwrap();
    }
    let after = sshclient_platform::process::memory().unwrap().private;
    let grew = after.saturating_sub(before);
    assert!(grew < 8 * 1024 * 1024, "mémoire privée +{} octets après 3 dérivations de 64 Mio", grew);
}
