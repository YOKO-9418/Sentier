//! 7.1.2 (audit Rb-4) : `platform::agentpipe` lit le propriétaire d'un VRAI tube
//! nommé (tube de test propre au processus, jamais celui de l'agent) : un tube
//! créé par le compte courant est admis.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(windows)]

use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};

#[tokio::test]
async fn v712_agent_pipe_owner_of_own_pipe_is_trusted() {
    let name = format!(r"\\.\pipe\sentier-test-owner-{}", std::process::id());
    let _server = ServerOptions::new().first_pipe_instance(true).create(&name).unwrap();
    let client = ClientOptions::new().open(&name).unwrap();
    let owner = sshclient_platform::agentpipe::owner_sid(&client).expect("propriétaire lisible");
    let me = sshclient_platform::secfile::current_user_sid().unwrap();
    // Compte courant, ou Administrateurs pour un jeton élevé (runner de la CI).
    assert!(owner == me || owner == "S-1-5-32-544" || owner == "S-1-5-18", "{owner}");
    assert!(sshclient_platform::agentpipe::trusted(&client));
}
