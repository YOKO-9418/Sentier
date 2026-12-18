//! Coffre réel (DPAPI + ReplaceFileW) : aller-retour, index normalisé,
//! aucune trace du secret en clair dans le bac à sable, suppression
//! conditionnelle à la dernière session.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
// 7.1.2 : test Windows (platform n'est compilé que sous Windows).
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sshclient_core::secret::SecretString;
use sshclient_core::testutil::{sandbox_root, TempDir};
use sshclient_core::vault::Vault;
use sshclient_platform::dpapi::DpapiStore;
use sshclient_platform::replace::WinReplacer;

const SECRET: &str = "Passphrase-Test-DPAPI-8c1e5d";

fn files(p: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                v.extend(files(&p));
            } else {
                v.push(p);
            }
        }
    }
    v
}

fn contains(h: &[u8], n: &[u8]) -> bool {
    !n.is_empty() && h.windows(n.len()).any(|w| w == n)
}

#[test]
fn dpapi_vault_roundtrip_and_no_plaintext() {
    let d = TempDir::new("vault-dpapi");
    let home = d.path().join("home é");
    let path = d.path().join("data").join("secrets.json");
    let (mut v, w) = Vault::load(path.clone(), home.clone(), Arc::new(DpapiStore), Arc::new(WinReplacer));
    assert!(w.is_none());
    v.set("~/.ssh/id_ed25519", &SecretString::from_str_copy(SECRET)).unwrap();
    // Second enregistrement : passe par ReplaceFileW.
    v.set("~/.ssh/id_rsa", &SecretString::from_str_copy(SECRET)).unwrap();

    let (v2, _) = Vault::load(path.clone(), home.clone(), Arc::new(DpapiStore), Arc::new(WinReplacer));
    let key = home.join(".SSH").join("ID_ED25519");
    assert_eq!(v2.get(&key.to_string_lossy()).unwrap().unwrap().expose(), SECRET);

    // Recherche binaire du secret (UTF-8 et UTF-16LE) dans TOUT le bac à sable.
    let utf16: Vec<u8> = SECRET.encode_utf16().flat_map(u16::to_le_bytes).collect();
    for f in files(&sandbox_root()) {
        let Ok(b) = std::fs::read(&f) else { continue };
        assert!(!contains(&b, SECRET.as_bytes()), "secret en clair (UTF-8) dans {f:?}");
        assert!(!contains(&b, &utf16), "secret en clair (UTF-16) dans {f:?}");
    }

    // Suppression conditionnelle.
    let mut v2 = v2;
    assert!(!v2.remove_if_unused("~/.ssh/id_rsa", ["~\\.ssh\\ID_RSA"]).unwrap());
    assert!(v2.remove_if_unused("~/.ssh/id_rsa", ["~/.ssh/id_ed25519"]).unwrap());
    assert!(!v2.has("~/.ssh/id_rsa"));
    assert!(v2.has("~/.ssh/id_ed25519"));
}
