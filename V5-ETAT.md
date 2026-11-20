# V5-ETAT — point de reprise (PROMPT-V5-COMPLET.md)

- Étape en cours : A [5/6] (préparation) — inventaires A.4 et A.5 faits ; reste A.6 (mesures de base).
- Étapes terminées : aucune.
- Prochaine action exacte : A.6 — `cargo build --profile measure -p sshclient --features dev-fake-auth --locked` + `cargo build --release -p sshclient-core --example test_server`, puis repos 2 × 30 s sans connexion et avec 1 terminal (script PowerShell dans le scratchpad), banc `ui_headless` (minuteurs), noter ms CPU et % ici.
- Dernier commit : voir `git log -1` ; arbre propre (hors `cargo-deny.txt` de l'utilisateur, non suivi, laissé tel quel).
- Tests : verts à la base (A.2).

## Base de l'étape A
- rustc 1.100.0 MSVC `[testé]` ; tag `v4-final` = 54f31b8.
- `sentier.ico` 115 604 o, en-tête `00 00 01 00 07 00` ; `sentier-128.png` PNG 128×128 RGBA (ignoré par `*.png` : `git add -f` à l'étape F).
- Tests : `cargo test --locked` **274 réussis, 7 ignorés** ; platform + `dev-fake-auth` : 10 ; fmt/clippy OK.
- `Cargo.lock` : 649 paquets, SHA-256 `21881ACE15A379AC90680A54DE908E8D4956AA42B3A3DCBE5B1679F6D8790D0D` (= attendue).
- Machine : 24 threads logiques (`[Environment]::ProcessorCount`).

## Inventaire A.4 (chemins venant d'un fichier ou d'un import)
- `ssh_config/resolve.rs` : `Include` → `include_path` (`expand_tilde` + jonction ssh_dir) puis 1er accès disque `expand_glob` (`read_dir`) ou `path.is_file()` (l.254-256). `IdentityFile`/`UserKnownHostsFile` → `finish` → `expand_path` (jetons, `~`, jonction home) ; 1er accès : `ssh/client.rs::try_key_file` (clés), `known_hosts` (chargement à la connexion), `controller/keys.rs` (Hôtes connus), `sessions.rs:262` (détails : affichage seulement ?).
- `known_hosts_edit::sources` (l.200) : refus ad hoc `\\` et `//` AVANT `symlink_metadata`.
- Sauvegarde (`controller/backup.rs::plan`) : `BackupSession.identityfile` → `session_input` → `ConfigFile::validate` (`validate.rs::check_identity_file`) ; `BackupSecret.key` (clé du coffre, aucun accès disque à l'import ; utilisée ensuite comme chemin de clé) ; actions importées (`parse_actions` → `actions::validate`).
- Actions locales (`core/actions.rs`) : seul champ chemin = `commande` (exécutable) ; AUCUN dossier de travail. 1er accès : `run_local` (`Command::spawn`). Chargement : `from_loaded` → `validate`.
- `meta.json`, `tunnels.json`, `raccourcis.json`, `settings.json` : aucun champ chemin.
- `IdentityAgent` : `parse_agent` ; tube `\\.\pipe\openssh-ssh-agent` → `Custom` (agent non utilisé) ; seul `Default` utilise `OPENSSH_AGENT_PIPE` (conns.rs:80). À NE PAS contrôler.

## Inventaire A.5 (logo et nom)
- `app/build.rs` existe (slint-build seul, `exit(1)` sur erreur). Binaire `[[bin]] name = "sshclient"` (`app/Cargo.toml`).
- Affichage (a) : `app.slint:172` titre `@tr("SshClient")` ; `dialogs.slint:215` écran de verrouillage ; `main.rs:22,168` msgbox ; `lock.rs:41,60,197` (Hello, CredUI, message) ; `prefs.rs:260` ; `files.rs:1680` « Quitter SshClient ? » ; `backup.rs:450,474,487` ; `platform/auth.rs:132` légende CredUI ; `core/actions.rs:196` message d'intégrité.
- Interne (b, NE PAS toucher) : `args.rs:59` dossier `%APPDATA%\SshClient` ; noms de crates ; magie de sauvegarde `SSHCBK` ; variables `SSHCLIENT_*`.
- DPAPI : `platform/src/dpapi.rs:52,65` `CryptProtectData(…, None, None, …)` : AUCUNE entropie ni description.
- `sshclient.exe` : `REPRISE.md` l.13, 580, 879, 889, 894, 895 ; aucun test/script/`MESURES.md`/`CLAUDE.md`.

## Décisions prises
- `cargo-deny.txt` (sortie UTF-16 d'un `cargo deny` de l'utilisateur) : ni commitée ni supprimée.
- B : actions locales → contrôle réseau HORS de `actions::validate` (sinon l'action serait jetée au chargement) : à l'enregistrement (`upsert`), à l'import (`parse_actions`), au chargement (avertissement), à l'exécution (`run_local`).
- B : IdentityFile refusé → retiré + avertissement ; si TOUS les IdentityFile explicites sont refusés → erreur de résolution (sinon repli silencieux sur les clés par défaut).

## Pièges rencontrés
- (aucun)

## Écarts à consigner (REPRISE.md section 4)
- (aucun)
