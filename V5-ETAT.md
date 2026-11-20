# V5-ETAT — point de reprise (PROMPT-V5-COMPLET.md)

- Étape en cours : B [3/6] — WIP non commité : `core/src/localpath.rs` (fonction commune + tests), `resolve.rs` (Include/IdentityFile/UserKnownHostsFile + 4 tests v5_*), `known_hosts_edit.rs` (contrôle commun AVANT `symlink_metadata` + test parité), `actions.rs` (`check_paths`, upsert, chargement, `run_local` + test), `validate.rs` (IdentityFile réseau refusé), `limits.rs` (`MAX_PATH_DISPLAY_BYTES`). Tests `-p sshclient-core --lib` : 185 verts.
- Étapes terminées : A (commit « V5 Étape A : … »).
- Prochaine action exacte : B.3 — import de sauvegarde (`app/src/controller/backup.rs::plan` : chemin de clé des passphrases via `localpath::check_local` après `backup::expand` ; `parse_actions` + `actions::check_paths`) + test `v5_import_network_paths_refused` dans ses tests ; puis fmt/clippy/tests complets, docs B (sections 5, 8, 9, 11), commit « V5 Étape B ».
- Dernier commit : voir `git log -1` ; arbre : WIP B (voir ci-dessus) + `cargo-deny.txt` de l'utilisateur (non suivi, laissé tel quel).
- Tests : base verte (A.2) ; WIP B : cœur vert.

## Base de l'étape A
- rustc 1.100.0 MSVC `[testé]` ; tag `v4-final` = 54f31b8.
- `sentier.ico` 115 604 o, en-tête `00 00 01 00 07 00` ; `sentier-128.png` PNG 128×128 RGBA (ignoré par `*.png` : `git add -f` à l'étape F).
- Tests : `cargo test --locked` **274 réussis, 7 ignorés** ; platform + `dev-fake-auth` : 10 ; fmt/clippy OK.
- `Cargo.lock` : 649 paquets, SHA-256 `21881ACE15A379AC90680A54DE908E8D4956AA42B3A3DCBE5B1679F6D8790D0D` (= attendue).
- Machine : 24 threads logiques (`[Environment]::ProcessorCount`).
- Mesures A.6 (exe V4 rebuild `measure`, copie `scratchpad/sshclient-v4-measure.exe`, script `scratchpad/mesure.ps1`, 25 s + 2 × 30 s, Mio = 2^20) : sans connexion 0 ms, privée 12,6–12,7 Mio ; 1 terminal 0 ms, 19,1–19,2 Mio ; panneau Tunnels 0 ms, 13,2 Mio ; palette 15,6 ms/30 s = 0,052 % d'un cœur = 0,0022 % machine. Formule : % cœur = ms/(30 000)×100 ; % machine = ÷24. V4 « 0,004–0,007 % » (31–47 ms) = % MACHINE (confirmé). Banc `ui_headless` : minuteurs (5,5) → (5,5), 83 captures.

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
