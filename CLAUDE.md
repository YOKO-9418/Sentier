# CLAUDE.md — SshClient

Client SSH + SFTP natif Windows 10/11 x64 (ARM64 expérimental : CI et releases, aucun test sur appareil réel) en Rust (Slint, russh, alacritty_terminal).
L'état complet du projet est dans `REPRISE.md` : c'est la source de vérité, à tenir à jour.
Nom affiché : Sentier ; interne `SshClient` (données, DPAPI, crates) À NE PAS RENOMMER sans migration.
## Priorités (ordre strict ; en cas de conflit, l'ordre prévaut)
1. Robustesse et sécurité ; 2. RAM et CPU minimaux ; 3. Fonctionnalités ; 4. Taille de l'exe.
Demande contraire à une priorité ou contrainte : le signaler, proposer une alternative.
## Début de session
- Lire `REPRISE.md` en entier, puis les seuls fichiers utiles. Git Bash : `export PATH="$HOME/.cargo/bin:$PATH"`
  avant cargo (toolchain rustup stable MSVC ; une Rust GNU autonome est en tête du PATH).
## Méthode de travail
- Avant de coder : plan court. Après CHAQUE modification, tout doit être vert :
  `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked`.
  Travail 100 % cloud (Linux : seuls `core` et `engine`, testés, et `platform`, vérifié, y compilent ; l'app non) : clippy et tests = la CI
  `windows-latest` + `windows-11-arm` + jobs Linux, et `security.yml` (déclenchés par le push sur `claude/**`), résultat lu par l'API avant de déclarer vert.
- `REPRISE.md` à jour DANS LA MÊME MODIFICATION : sections 2 (état par version), 5
  (sécurité), 6 (mesures) si concernées, journal section 13 (date, résumé, fichiers, tests
  lancés, impact sécurité/RAM/CPU) ; puis commit git sur une branche `claude/**` (`main` protégée par
  ruleset : entrée par PR à CI verte, fusionnée par l'utilisateur ; push seulement sur demande). Tâche non finie
  sans `REPRISE.md` à jour ; tout état étiqueté `[testé]` (test nommé), `[lu]`, `[non vérifié]`.
- Releases : seulement par le workflow « Release » (brouillon attesté) ; jamais de tag, publication, modification
  ni suppression de release sans accord séparé de l'utilisateur ; releases et tags existants intouchables.
- Audit de cybersécurité obligatoire à chaque changement de version, sur le code figé, avant la release. Tout constat Critique, Élevé, Moyen ou Faible est corrigé avant la release ; les Info sont consignés. Aucun détail exploitable d'une faille non corrigée dans le dépôt, la PR ou les journaux.
## Contraintes permanentes
- Jamais le vrai `%USERPROFILE%\.ssh\` ni le vrai ssh-agent : tests et mesures dans
  `.\_sandbox` (`--ssh-dir`, `--data`), boucle locale `127.0.0.1` ; `_sandbox` et captures
  PNG supprimés au nettoyage final. Aucune installation globale ; seuls téléchargements : crates.
- Aucun secret dans messages, journaux, captures, presse-papiers ; `SecretString`/`SecretBytes` (zeroize, sans `Clone`).
- Ne jamais écrire d'information personnelle (e-mail, nom, nom d'utilisateur, chemin de profil, nom de machine, IP)
  dans le code, les commentaires, les tests, les commits ou les PR ; valeurs neutres (`user@example.com`, `%USERPROFILE%`).
  Commits (config LOCALE, décision du 2026-12-06) : `author.*` = pseudo GitHub du propriétaire et son adresse
  noreply (celle des fusions de PR), `committer.*` = `Claude <noreply@anthropic.com>` (badge « Verified ») ;
  jamais d'e-mail réel ; aucune clé privée du propriétaire dans un conteneur.
- La feature `dev-fake-auth` n'est JAMAIS dans l'exe livré (`cargo build --release --locked`
  sans feature) ; vérifier l'absence de `SSHCLIENT_FAKE_AUTH` dans l'exe.
- `unsafe` uniquement dans `platform` (`core` et `engine` : `#![forbid(unsafe_code)]`) ; aucun type Slint dans
  `core` ni `engine` (codes de touches Slint : `app/src/slint_keys.rs` seul) ; pas de
  `unwrap`/`expect`/`panic!`/indexation directe hors tests (lints `deny`).
- Toute nouvelle entrée non fiable passe par `core/src/limits.rs`, avec des tests négatifs
  (tout correctif d'audit aussi : un test négatif qui échouait avant) ;
  toute nouvelle dépendance est justifiée dans `REPRISE.md` (version, licence, raison).
- Chemins venant d'un fichier ou d'un import : refus des chemins réseau (UNC) par la
  fonction commune (`core::localpath`), AVANT tout accès disque.
- Fichiers de données (`meta`, `actions`, `raccourcis`, `tunnels`.json, `journal.log`) : via
  `core::appfile` et bornes de `limits.rs` ; le journal ne reçoit que type/alias/résultat.
- Tunnels : 127.0.0.1 seulement, démarrage manuel, ≤ 64 connexions ; tout flux
  `direct-tcpip` passe par `core::ssh::pipe` (jamais `into_stream`, fuite russh 0.65).
- ProxyJump : ≤ 4 sauts, chacun vérifié comme la cible ; ProxyCommand refusé. Interdits : PuTTY, Pageant, `.ppk`.
- Actions : confirmées par défaut, locales sans shell, sans mot de passe sudo. RSA retiré (RUSTSEC-2023-0071) ;
  SOCKS authentifié ; dépôt Explorateur après confirmation. Raccourcis jamais globaux ; V7 : plein
  écran, mode épuré, raccourcis de session jamais envoyés au distant, refusés sous un modal et verrouillé.
- Interface : icônes `Icon` (`ui/icons.slint`, un `Path`), aucune crate d'icônes/d'images,
  aucune animation ni minuteur répétitif (repos N → N ; sauf curseur clignotant focalisé). Exception
  7.1.1 : ouverture (~150 ms) et fermeture « Miroir » (100 ms, élément inerte) des menus, panneaux, palette et
  dialogues ordinaires (réglage `ui_animations`, minuteurs à un déclenchement), jamais au verrouillage ni sur un
  dialogue de sécurité (`tests/ui_animation_guard.rs`).
  Icône de fenêtre = ressource de l'exe (`platform::window_icon`), jamais la propriété `icon`.
- Panneaux, palette, menus (barre de menus comprise) : instanciés ouverts seulement, VIDÉS au
  verrouillage, appellent les fonctions existantes. V6 : polices système = entrée non fiable.
- Dialogues : défaut sûr (Entrée = dernier bouton), Échap = annuler, aucune touche au terminal
  sous un modal, JAMAIS sur fond transparent (V7 : seuls les fonds du terminal et de la vue
  Fichiers le sont ; opaques sous tout dialogue de sécurité et au verrouillage). Palettes
  figées (`core::schemes`), `defaults.json` jamais lu à l'exécution. Raccourcis tous
  modifiables (7.1.5, demande de l'utilisateur) ; la palette (Ctrl+Maj+P au départ) n'est jamais sans raccourci.
- Textes visibles : `@tr` (Slint) ou `i18n` (Rust ; `display::tr`/`tr_fmt!` dans core), jamais de
  littéral en dur ; formats d'affichage par `core::display` ; formats stockés/exportés jamais localisés.
- V6.1 : score de sécurité = fonction PURE (`core::security::score`) ; d'une clé, seul l'EN-TÊTE est lu (`core::keyinfo`,
  borné) ; calcul seulement à l'ouverture de l'onglet Sécurité des Réglages ou sur « Recalculer ».
## Nettoyage : une seule fois, à la toute fin de chaque tâche (commit et tag faits)
Inventaire des fichiers inutiles du dépôt (caches `target*`, `_sandbox`, captures, exes de mesure,
temporaires, anciens prompts) présenté à l'utilisateur par `AskUserQuestion` ; aucune suppression sans
son accord ; Corbeille par défaut (définitive : caches régénérables) ; sans réponse, rien. Jamais proposés :
`target\release\sentier.exe`, `.git`, code, vraies données. Réécriture d'historique git : prévenir avant.
## Fin de modification
Rapport ≤ 10 lignes : changements, tests, impact sécurité/RAM/CPU, tests à faire à la main.
