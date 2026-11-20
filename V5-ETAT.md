# V5-ETAT — point de reprise (PROMPT-V5-COMPLET.md)

- Étape en cours : F [3/6] — commité : `app/assets/sentier.{ico,png}`, `app/build_res.rs` (`res_from_ico`), `app/build.rs` (ressource, `rustc-link-arg-bins`, `exit(1)` si icône absente/invalide), `app/tests/build_res.rs` (3 tests verts). En cours : F.4 porte GO (build release + extraction PowerShell de l'icône + dumpbin C160).
- Étapes terminées : A ; B (286/7) ; C (porte **GO**, 289/8, essai 20/20) ; D (290/8 ; D.2 non reproduit ; Tunnels 13,1 Mio ; minuteurs 5 → 5) ; E (docs ; `CLAUDE.md` 58 lignes, 2 lignes libres pour H).
- Prochaine action exacte : F.1 — `git mv`/déplacer `sentier.ico` et `sentier-128.png` (`git add -f`, `*.png` ignoré) vers `app/assets/` ; F.2 module `app/build_res.rs` (`res_from_ico`) inclus par `build.rs` (`#[path]`) et testé par `app/tests/build_res.rs` ; F.3 `build.rs` (windows+msvc, `cargo:rustc-link-arg-bins`) ; F.4 porte GO (build release, extraction PowerShell de l'icône, dumpbin C160).
- Dernier commit : « V5 Étape E : … » ; arbre propre (hors `cargo-deny.txt`).
- Tests : verts (290 réussis, 8 ignorés).
- C.1 (comportement V4) : parcours instantané (`walk_local`) puis suppression enfants d'abord ; annulation entre éléments ; arrêt à la 1re erreur (fichier nommé) ; liens/jonctions supprimés seuls ; progression jamais utilisée par l'interface ; lecture seule déjà supprimée par `remove_file` ; aucun contrôle `names` sur la suppression locale.

## Base de l'étape A
- rustc 1.100.0 MSVC ; tag `v4-final` = 54f31b8. Base tests : 274/7 ; platform + `dev-fake-auth` : 10.
- `Cargo.lock` : 649 paquets, SHA-256 `21881ACE15A379AC90680A54DE908E8D4956AA42B3A3DCBE5B1679F6D8790D0D` (= attendue). À la clôture : identique.
- Machine : 24 threads logiques.
- Mesures A.6 (exe V4 rebuild `measure`, copie `scratchpad/sshclient-v4-measure.exe`, script `scratchpad/mesure.ps1` — PowerShell ASCII, Δ`TotalProcessorTime`, 25 s + 2 × 30 s, Mio = 2^20 —, serveur `target/release/examples/test_server.exe _sandbox/mesure --seconds 900`) : sans connexion 0 ms, privée 12,6–12,7 Mio ; 1 terminal 0 ms, 19,1–19,2 Mio ; panneau Tunnels 0 ms, 13,2 Mio ; palette 15,6 ms/30 s = 0,052 % d'un cœur = 0,0022 % machine. Formule : % cœur = ms/30 000×100 ; % machine = ÷24. V4 « 0,004–0,007 % » (31–47 ms) = % MACHINE (confirmé). Banc `ui_headless` : minuteurs (5,5) → (5,5), 83 captures.
- Inventaire nom (A.5) : affichages « SshClient » : `app.slint:172` (titre @tr), `dialogs.slint:215` (verrouillage), `main.rs:22,168` (msgbox), `lock.rs:41,60,197`, `prefs.rs:260`, `files.rs:1680`, `backup.rs:450,474,487`, `platform/auth.rs:132` (légende CredUI), `core/actions.rs:196`. Internes : `args.rs:59` `%APPDATA%\SshClient`, DPAPI sans entropie (`platform/src/dpapi.rs:52,65`), noms de fichiers en littéraux. `sshclient.exe` : `REPRISE.md` (l.13, section 5 « Vérifications de l'exe », section 10).

## Décisions prises
- `cargo-deny.txt` (fichier de l'utilisateur) : ni commité ni supprimé.
- B : voir `REPRISE.md` section 4 « Choix V5 » (actions hors `validate`, toutes IdentityFile refusées → erreur, formulaire de session refusé aussi, résultat de jonction non borné en longueur).

## Pièges rencontrés
- Dans `ssh_config`, `\\` vaut `\` (lexer) : un `Include \\h\p` écrit tel quel devient `\h\p` (local) ; tests : écrire `\\\\h\\p`.
- `source_key` confond `\` et `/` : formes réseau à noms distincts dans les tests.
- clippy `join_absolute_paths` sur la démonstration du piège : `#[allow]` local.
- Slint : dans un composant qui a un rappel `start`, `alignment: start` désigne le rappel → `LayoutAlignment.start`.
- clippy `allow-unwrap-in-tests` ne reconnaît pas `#[cfg(all(test, windows))]` : écrire `#[cfg(test)]` puis `#[cfg(windows)]`.
- Banc headless sans élément focalisé : une touche n'atteint pas le FocusScope racine (appeler `global_key`) ; après une fenêtre modale sans onglet ouvert, le focus reste sur l'élément détruit (Tab sans effet) → clic neutre ; Tab dans un LineEdit sélectionne tout (la sonde remplace le texte). Point à consigner (V4, faible) : sans onglet ouvert, Tab ne fait rien après la fermeture d'une fenêtre modale tant qu'on n'a pas cliqué.

## Écarts à consigner (REPRISE.md section 4)
- (aucun pour l'instant)
