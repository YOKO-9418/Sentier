//! Serveur SSH/SFTP de test autonome (mesures uniquement) : écoute sur
//! 127.0.0.1 (port aléatoire), prépare un dossier ssh de bac à sable
//! (`<dossier>/.ssh/config`, clé, known_hosts) et un dossier SFTP de
//! 20 000 fichiers, puis attend `--seconds` secondes.
//!
//! Usage : `cargo run --example test_server -- <dossier-bac-à-sable> --seconds 120`
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, dead_code)]

#[path = "../tests/common/mod.rs"]
mod common;

use std::path::PathBuf;
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let root = PathBuf::from(args.get(1).expect("dossier du bac à sable"));
    let seconds: u64 = args
        .iter()
        .position(|a| a == "--seconds")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(120);
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let ssh = root.join(".ssh");
    let files = root.join("sftp");
    std::fs::create_dir_all(&ssh).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    for i in 0..20_000 {
        let p = files.join(format!("fichier-{i:05}.txt"));
        if !p.exists() {
            std::fs::write(p, b"x").unwrap();
        }
    }
    let (key, public) = common::write_key(&ssh, "id_ed25519", None);
    let srv = rt.block_on(common::TestServer::start(common::ServerOpts {
        authorized: vec![public],
        sftp_root: Some(files),
        ..Default::default()
    }));
    std::fs::write(
        ssh.join("known_hosts"),
        format!("[127.0.0.1]:{} {}\n", srv.port, srv.host_public().to_openssh().unwrap()),
    )
    .unwrap();
    std::fs::write(
        ssh.join("config"),
        format!(
            "Host mesure\n    HostName 127.0.0.1\n    Port {}\n    User alice\n    IdentityFile \"{}\"\n    IdentityAgent none\n",
            srv.port,
            key.to_string_lossy().replace('\\', "/")
        ),
    )
    .unwrap();
    println!("PRET port={}", srv.port);
    std::thread::sleep(Duration::from_secs(seconds));
    for e in srv.events.all() {
        println!("EVENEMENT {e}");
    }
    drop(srv);
}
