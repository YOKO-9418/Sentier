# REPRISE — état d'avancement (interrompu : limite d'utilisation atteinte)

## Fait (commits par étape)
- A : workspace 3 crates (`core`, `platform`, `app`), lints, profil release/measure, feature `dev-fake-auth`, traits `Authenticator`/`SecretStore`/`ThemeSource`/`FileReplacer` + faux. Stub `stubs/pageant` (aucun code Pageant).
- B : spike validé (MESURES.md) — ≥46 img/s sous flux, ~0 % CPU au repos, mémoire stable.
- C : ssh_config (sans perte, édition, store sûr, résolution), known_hosts, clés OpenSSH (.ppk refusé), coffre DPAPI, contrôle F3, connexion SSH + serveur de test (8 tests d'intégration : clé, passphrase, mot de passe, kbd, PTY, 50 Mo, keepalive, coupure, délais).
- D : platform (DPAPI, Hello + CredUI/LogonUserW avec contrôle du SID, thème RegNotifyChangeKeyValue, presse-papiers, lecteurs, ReplaceFileW + DACL, sélecteur de fichier).
- E : terminal (émulation, garde OSC, rendu par lignes, clavier/souris xterm, sélection, tâche réseau, tests de flux 50 Mo).
- F (en cours, compile) : UI Slint (`app/ui/*.slint`) + contrôleur (`app/src/controller/*`) : verrouillage, sessions, dialogues, connexions, onglets/groupes, côte à côte.

## Reste à faire
1. F : `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test`, essai réel en mode `dev-fake-auth` sur `_sandbox`, commit « Étape F ».
2. G : fusionner la branche `worktree-agent-ae66e248827d75ffc` (module `core/src/sftp` + serveur SFTP de test, réalisé par un agent), puis remplacer le stub `app/src/controller/files.rs` (vue Commander : `app/ui/files.slint` est prêt).
3. H : captures PNG headless (clair/sombre), mesures `measure`, build livrable `cargo build --release --locked`, recherche de `SSHCLIENT_FAKE_AUTH` dans l'exe, nettoyage (`_sandbox`, PNG, `.claude/worktrees`), REPRISE.md complet, rapport.

## Build / test
`export PATH="$HOME/.cargo/bin:$PATH"` (une Rust GNU autonome précède dans le PATH), puis `cargo test --workspace --locked`.
