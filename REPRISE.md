# REPRISE — SshClient (V1)

Client SSH + SFTP natif pour Windows 10/11 x64, en Rust. Remplace à terme
`SshSessionManager.ps1` (logique de sécurité F1 à F4 reprise).

## État d'avancement

Étapes A à H terminées (un commit par étape, `git log`).

| Fonction | État |
|---|---|
| F1 Sessions = blocs Host (édition sans perte, sauvegardes, `ReplaceFileW` + DACL, résolution OpenSSH) | fait |
| F2 Passphrases DPAPI (`secrets.json`, index = chemin normalisé, compatible avec l'outil PowerShell) | fait |
| F3 Windows Hello / mot de passe Windows (verrouillage, mode verrouillé, vérification à chaque connexion) | fait (Hello réel non testable ici) |
| F4 Clé d'hôte, authentification (clés, défaut, agent, mot de passe, keyboard-interactive) | fait |
| F5 Terminal (alacritty_terminal + rendu logiciel fontdue, xterm, souris SGR, sélection, collage sécurisé) | fait |
| F6 Fichiers SFTP (Commander, opérations, file de transferts, conflits, reprise `.part`, noms hostiles) | fait |
| F7 Onglets, 2 groupes, côte à côte, raccourcis, réglages | fait |
| F8 Thème clair/sombre en direct, DPI, barre d'état | fait |

Tests : `cargo test --workspace --locked` (≈ 170 tests dont 8 SSH + 12 SFTP
d'intégration en boucle locale) ; banc visuel headless :
`cargo test -p sshclient --test ui_headless -- --ignored` (captures dans
`_sandbox/captures`, à inspecter puis supprimer).

## Organisation du code

```
SshClient/
  Cargo.toml          workspace, lints, profils release/measure, [patch] pageant
  clippy.toml         unwrap/expect/panic/indexation tolérés dans les tests seulement
  core/               lib, #![forbid(unsafe_code)], aucune dépendance Windows/UI
    src/limits.rs       TOUTES les bornes (tailles, délais, files…)
    src/ports.rs        traits Authenticator, SecretStore, ThemeSource, FileReplacer + faux
    src/secret.rs       SecretString/SecretBytes (zeroize, Debug masqué, pas de Clone)
    src/appfile.rs      écriture atomique, lecture bornée, quarantaine .corrupt-<date>
    src/ssh_config/     modèle sans perte (doc), édition (edit), validation, store sûr, résolution
    src/known_hosts.rs  lecture (clair, [h]:p, listes, haché, @revoked, @cert-authority), ajout
    src/keys.rs         clés OpenSSH (.ppk refusé), clés par défaut
    src/vault.rs        secrets.json (DPAPI via SecretStore), normalisation des chemins
    src/access.rs       automates F3 (écran de verrouillage, passphrase stockée)
    src/sanitize.rs     titres OSC, collage, garde OSC (borne 1 Kio avant le parseur VTE)
    src/ssh/            connexion (budget de temps hors attente utilisateur), auth, shell
    src/sftp/           session, noms (sécurité), opérations, transferts, file
    tests/              serveur SSH/SFTP de test (russh) + tests d'intégration
    examples/test_server.rs  serveur autonome pour les mesures
  platform/           SEUL crate avec unsafe (crate windows, features minimales)
    dpapi, auth (Hello interop + CredUI/LogonUserW + contrôle du SID), theme
    (RegNotifyChangeKeyValue), clipboard, drives, replace (ReplaceFileW + DACL),
    filedialog, process (mesures), fake_auth (feature dev-fake-auth)
  app/                binaire sshclient.exe + lib sshclient_app
    ui/*.slint          interface (Fluent, @tr), aucune logique métier
    src/term/           émulateur, police, rendu, clavier/souris, tâche réseau, vue
    src/controller/     état UI, verrouillage, sessions, connexions, onglets, fichiers, dialogues
    src/settings.rs     settings.json (bornes, quarantaine)
    tests/              flux 50 Mo, banc headless (captures)
  stubs/pageant/      remplace le client Pageant tiré par russh (aucun code Pageant)
```

Threads : thread UI Slint ; runtime tokio multi-thread à 2 workers (réseau,
analyse du terminal) + threads bloquants (fichiers, DPAPI, Hello). Les tâches
parlent à l'UI par `controller::post` (`invoke_from_event_loop`). Rendu du
terminal : un minuteur monocoup ~16 ms armé seulement quand des octets
arrivent ; onglet masqué = aucun rendu.

Ordre des verrous : `Emulator` (Mutex) puis `Pending` (événements du
terminal) ; `Vault` (Mutex) n'est jamais tenu pendant un dialogue ; aucun
verrou tenu à travers un `.await`.

## Décisions prises seul (et raisons)

- **Toolchain** : installée à la demande via winget (rustup stable MSVC 1.100,
  Build Tools VS 2022 C++). Une Rust GNU autonome reste en tête du PATH :
  `export PATH="$HOME/.cargo/bin:$PATH"` avant cargo.
- **Noms des crates** : `sshclient-core`, `sshclient-platform`, `sshclient`
  (un crate nommé `core` masquerait la bibliothèque standard `core`).
- **Pageant** : russh dépend sans condition de `pageant` sous Windows ; il
  est remplacé par un stub vide (`[patch.crates-io]`). ssh-key sait lire le
  format PPK : le code le refuse explicitement avant tout décodage.
- **Traits** dans `core::ports` (implémentés par `platform`) pour que `core`
  reste sans dépendance Windows et testable avec des faux.
- **secrets.json** : format de l'outil PowerShell (`{ chemin: hex(DPAPI(UTF-16LE)) }`)
  → réutilisable tel quel ; index renormalisé au chargement.
- **Mot de passe Windows** : saisi par CredUI (`CREDUIWIN_ENUMERATE_CURRENT_USER`),
  pas dans un champ Slint (dont les chaînes ne sont pas effaçables) ; le jeton
  obtenu est comparé au SID de l'utilisateur courant. Compte sans mot de passe :
  détecté à la saisie (mot de passe vide ou erreur 1327) puis option désactivée —
  pas de test préalable, qui compterait un échec de connexion Windows.
- **Clé d'hôte** : plus strict qu'OpenSSH : si l'hôte a une clé connue d'un
  autre type, c'est « clé différente » (refus). Pour éviter les faux
  positifs, les algorithmes déjà connus pour l'hôte sont proposés en premier
  à la négociation. RSA/SHA-1 retiré (hôte et authentification). Certificats
  d'hôte : refusés ; `@cert-authority` ignoré (compté).
- **Clé acceptée mais non enregistrable** dans known_hosts → connexion refusée
  (échec fermé).
- **Budget 30 s** handshake + authentification compté en temps réseau
  seulement (suspendu pendant les dialogues, eux-mêmes limités à 5 min).
- **Nouvelle session** insérée avant le premier `Host *`/`Match` (sinon les
  valeurs génériques l'emporteraient : OpenSSH garde la première valeur).
- **BOM** : conservé s'il existe (aller-retour octet pour octet), jamais ajouté.
- **Collage** : fins de ligne normalisées en `\r` ; contrôles retirés ;
  confirmation si plusieurs lignes hors bracketed paste ; 4 Mio maximum.
- **OSC 52** désactivé (lecture et écriture) ; requêtes de couleur et de
  taille de texte : réponses minimales sûres.
- **Glisser-déposer interne** : implémenté par capture du pointeur (relâché
  au-dessus de l'autre panneau → copie avec confirmation) plutôt que
  `DragArea`/`DropArea` (charge utile `data-transfer` opaque).
- **Noms distants interdits sous Windows** (`CON`, `a<b`…) : renommage
  explicite proposé et affiché avant la copie ; `..`, séparateurs, chemins
  absolus, lecteurs : refusés.
- **Déplacement entre panneaux** = copie puis suppression de la source
  seulement si le job est « Terminé » sans avertissement.
- **Annulation explicite** d'un transfert : `.part` supprimé ; coupure réseau :
  `.part` conservé pour reprise.
- **Polices** : Cascadia Mono sinon Consolas, chargées depuis `%WINDIR%\Fonts`
  hors thread UI ; gras synthétique (une seule police en mémoire) ; pas de
  police de repli CJK (coût mémoire) : glyphe absent = petit cadre.
- **Automatisation des mesures** (`SSHCLIENT_AUTOOPEN/AUTOCMD/AUTOQUIT`) :
  compilée uniquement avec `dev-fake-auth` ; absente de l'exe livré (vérifié).

## Pièges rencontrés

- vte (feature `std`) accumule une OSC sans limite → garde en amont ; vte
  dispatche l'OSC même sur CAN → le garde met l'OSC en tampon et la jette
  entière au-delà de 1 Kio.
- alacritty_terminal panique (dépassement) sur un défilement extrême → delta borné.
- `russh-sftp` (`SftpSession`) n'expose ni les extensions ni la lecture de
  dossier incrémentale → `RawSftpSession` + `init` refait (posix-rename, limits).
- La file de transferts lance des tâches : elle capture le runtime à sa
  création (sinon panique si pilotée depuis le thread UI).
- Le serveur russh retire « password » des méthodes après un échec : le
  client respecte la liste et passe à keyboard-interactive.
- Slint : un callback ne peut pas s'appeler `row` ; toute contrainte de
  largeur qui dépend de la largeur crée une boucle de mise en page (colonnes
  de la vue Fichiers en positionnement absolu) ; interpolation `"\{x}"`.
- Heredocs bash : les `\` peuvent être altérés → écrire les sources avec
  l'outil d'édition. PowerShell 5.1 lit les scripts sans BOM en ANSI.
- Une IdentityFile contenant une espace doit être entre guillemets dans
  ssh_config (l'éditeur le fait automatiquement).

## ssh_config : directives prises en compte / ignorées

Prises en compte (première valeur gagnante, IdentityFile cumulatif ≤ 32) :
`Host` (motifs `*`, `?`, `!`), `Include` (relatif au dossier ssh, `~`,
jokers, profondeur 16, 256 fichiers), `HostName` (`%h`), `Port`, `User`,
`IdentityFile` (`~`, `%d %u %h %r %%`), `ServerAliveInterval`,
`ServerAliveCountMax`, `UserKnownHostsFile` (1er chemin), `StrictHostKeyChecking`,
`IdentitiesOnly`, `IdentityAgent` (`none` / défaut ; autre chemin → agent non
utilisé), `HostKeyAlias`, `PasswordAuthentication`, `PubkeyAuthentication`,
`KbdInteractiveAuthentication`, `ProxyJump` / `ProxyCommand` (connexion
refusée avec bouton « Ouvrir dans Windows Terminal »).

`Match` : non pris en charge, bloc ignoré avec avertissement visible dans
« Détails » de la session.

Toutes les autres directives sont ignorées (listées dans « Détails ») :
notamment `Ciphers`, `MACs`, `KexAlgorithms`, `HostKeyAlgorithms`,
`PubkeyAcceptedAlgorithms`, `GlobalKnownHostsFile`, `CheckHostIP`,
`UpdateHostKeys`, `VerifyHostKeyDNS`, `CertificateFile`, `Compression`,
`ConnectTimeout` (délai fixe 10 s), `ConnectionAttempts`, `TCPKeepAlive`,
`ForwardAgent`, `LocalForward`, `RemoteForward`, `DynamicForward`,
`ControlMaster/Path/Persist`, `AddKeysToAgent`, `SendEnv`, `SetEnv`,
`RequestTTY`, `RemoteCommand`, `LogLevel`, `PreferredAuthentications`,
`CanonicalizeHostname`, `BindAddress`.

## Raccourcis (fixes en V1)

| Raccourci | Action |
|---|---|
| Ctrl+Maj+T | nouveau terminal sur la connexion active |
| Ctrl+Maj+W | fermer l'onglet (confirmation si transferts actifs) |
| Ctrl+Tab / Ctrl+Maj+Tab | onglet suivant / précédent (groupe actif) |
| Ctrl+Maj+D | côte à côte (Terminal ↔ Fichiers de la même connexion) ; à nouveau : un seul groupe |
| Ctrl+Maj+C / Ctrl+Maj+V, Maj+Inser | copier la sélection / coller (nettoyé) |
| Vue Fichiers : F2, F5, F6, F7, F8/Suppr, Alt+Entrée | renommer, copier, déplacer, dossier, supprimer, propriétés |
| Vue Fichiers : Tab, Entrée, Retour arrière, Ctrl+Alt+H, Ctrl+A, Ctrl+R | panneau, ouvrir, remonter, cachés, tout sélectionner, actualiser |

Tout le reste du clavier va au distant dans un terminal (Ctrl+C compris).

## Dépendances (directes) et justification

| Crate | Licence | Rôle / justification |
|---|---|---|
| tokio 1.54 | MIT | imposé (rt-multi-thread, net, time, sync, fs, io-util) |
| russh 0.65 (ring, rsa) | Apache-2.0 | imposé ; `rsa` pour les clés RSA existantes ; sans compression (surface réduite) |
| russh-sftp 3.0 | Apache-2.0 | imposé |
| alacritty_terminal 0.26 (sans serde) | Apache-2.0 | imposé (Term + vte) ; son module PTY local n'est pas utilisé |
| fontdue 0.9 | MIT/Apache/Zlib | imposé |
| slint 1.18 (backend-winit, renderer-software, raw-window-handle-06) | GPL-3.0 | imposé ; HWND pour Windows Hello |
| zeroize, serde, serde_json, thiserror | MIT/Apache | imposés |
| windows 0.62 (features minimales) + windows-future 0.3 | MIT/Apache | API Win32/WinRT ; windows-future déjà tiré (IAsyncOperation de Hello) |
| raw-window-handle 0.6 | MIT/Apache/Zlib | HWND de la fenêtre (déjà tiré par Slint/winit) |
| chrono 0.4 (clock) | MIT/Apache | horodatages locaux des sauvegardes et listes ; déjà tiré par russh-sftp |
| hmac 0.13, sha1 0.11, data-encoding 2.11 | MIT/Apache, MIT | known_hosts hachés `|1|` ; déjà tirés par russh |
| tokio-util 0.7 | MIT | `CancellationToken` ; déjà tiré par russh-sftp |
| futures-util 0.3 | MIT/Apache | pipeline SFTP (`FuturesOrdered`), isolation des paniques ; déjà tiré par russh |
| dev : rand 0.10, sha2 0.11 | MIT/Apache | génération de clés de test, empreintes de test (déjà dans l'arbre) |

Transitives notables : ring (Apache-2.0 AND ISC), rsa, ml-kem, ssh-key,
winit, parley/fontique/skrifa (texte Slint), vte, dashmap (russh-sftp).
`Cargo.lock` figé, builds en `--locked`. Aucune nouvelle dépendance hors de
l'arbre déjà tiré par la pile imposée.

**Audit : à faire.** `cargo-audit` et `cargo-deny` ne sont pas installés
(non installés volontairement). Commandes suggérées :
`cargo install --locked cargo-audit cargo-deny` puis `cargo audit` et
`cargo deny check licenses advisories`.

## Commandes

```powershell
# (Git Bash) export PATH="$HOME/.cargo/bin:$PATH"
cargo fmt --all
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test -p sshclient --test ui_headless -- --ignored      # captures PNG
cargo build --release --locked                                # exe livré
cargo build --profile measure -p sshclient --features dev-fake-auth --locked   # mesures (jamais livré)
```

Lancement : `target\release\sshclient.exe [--ssh-dir <dossier>] [--data <dossier>]`
(défauts : `%USERPROFILE%\.ssh`, `%APPDATA%\SshClient`).

## Limites connues

- Les saisies faites dans des champs Slint (passphrase du formulaire, invites
  masquées) transitent par des `SharedString` non effaçables : elles sont
  copiées aussitôt dans un `SecretString` et le champ est vidé, mais la
  mémoire libérée n'est pas mise à zéro. Le mot de passe Windows passe par
  CredUI (tampons effacés).
- Les réponses keyboard-interactive passent par des `String` (API russh).
- Idéogrammes CJK et emoji non rendus dans le terminal (cadre) ; pas d'IME,
  ni ligatures (hors périmètre).
- Liste distante : un nom non UTF-8 fait échouer la lecture du dossier
  (limitation de russh-sftp).
- Une erreur sur un fichier arrête le job de dossier (pas de reprise par fichier) ;
  l'envoi ne conserve que la date de modification (pas les droits).
- Fuzzing des réponses SFTP : couvert par les bornes de paquet (256 Kio),
  les noms hostiles, les lectures courtes et le serveur muet, pas par une
  injection d'octets aléatoires au niveau du protocole.
- Exe de 21 Mo (indicateur ~12 Mo, dernière priorité).

## Prochaines étapes (V2, voir PROMPT-V2.md)

Points d'appui : `core::ssh::Connection` (ajouter tunnels, ProxyJump via
`connect_stream`), `core::known_hosts` (retrait d'entrée), `controller::tabs`
(raccourcis personnalisables), `core::sftp::queue` (synchronisation, reprise
par fichier), `ui/*.slint` (actions rapides, groupes/tags), verrouillage
manuel/automatique (réutiliser `access::LockScreen`), journal.
À tester à la main : Windows Hello réel, vrai serveur et vrai known_hosts,
AltGr/touches mortes AZERTY, DPI multi-écrans, config réel avec
Include/Match/ProxyJump.
