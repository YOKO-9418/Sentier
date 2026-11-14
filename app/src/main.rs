//! SshClient : client SSH + SFTP pour Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use sshclient_app::args;

fn main() {
    let (ds, dd) = args::defaults();
    match args::parse(std::env::args_os().skip(1), ds, dd) {
        Ok(a) => {
            let _ = (a.ssh_dir, a.data_dir);
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    }
}
