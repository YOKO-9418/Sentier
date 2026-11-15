# CLAUDE.md — SshClient

Client SSH + SFTP natif Windows 10/11 x64 en Rust (Slint, russh, alacritty_terminal).
L'état complet du projet est dans `REPRISE.md` : c'est la source de vérité, à tenir à jour.

## Priorités (ordre strict ; en cas de conflit, l'ordre prévaut)
1. Robustesse et sécurité ; 2. RAM et CPU minimaux ; 3. Fonctionnalités ; 4. Taille de l'exe.
Une demande qui contredit une priorité ou une contrainte ci-dessous : le signaler et
proposer une alternative au lieu de l'exécuter.

## Début de session
- Lire `REPRISE.md` en entier, puis seulement les fichiers utiles à la tâche.
- Git Bash : `export PATH="$HOME/.cargo/bin:$PATH"` avant cargo (une Rust GNU autonome
  est en tête du PATH ; la toolchain du projet est rustup stable MSVC).

## Méthode de travail
- Avant de coder : plan court. Après CHAQUE modification, tout doit être vert :
  `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked`.
- Mettre à jour `REPRISE.md` DANS LA MÊME MODIFICATION : sections 2 (état F1–F8, V2-F1 à
  V2-F6, V3, V4), 5 (sécurité), 6 (mesures) si concernées, et une entrée au journal
  (section 13 : date, résumé, fichiers, tests lancés, impact sécurité/RAM/CPU).
- Commit git ensuite (dépôt local, `master`) ; tâche non terminée sans `REPRISE.md` à jour.
- Étiqueter tout état dans `REPRISE.md` : `[testé]` (nommer le test), `[lu]` ou `[non vérifié]`.

## Contraintes permanentes
- Jamais le vrai `%USERPROFILE%\.ssh\` ni le vrai ssh-agent. Tests et mesures uniquement
  dans `.\_sandbox` (`--ssh-dir`, `--data`) et en boucle locale `127.0.0.1` ; supprimer
  `_sandbox` et les captures PNG ensuite. Aucune installation globale ; seuls
  téléchargements : crates via cargo.
- Aucun secret dans les messages, journaux, captures ou presse-papiers ; secrets en
  `SecretString`/`SecretBytes` (zeroize, sans `Clone`).
- La feature `dev-fake-auth` n'est JAMAIS dans l'exe livré (`cargo build --release --locked`
  sans feature) ; vérifier l'absence de `SSHCLIENT_FAKE_AUTH` dans l'exe.
- `unsafe` uniquement dans `platform` (`core` est `#![forbid(unsafe_code)]`) ; pas de
  `unwrap`/`expect`/`panic!`/indexation directe hors tests (lints `deny`).
- Toute nouvelle entrée non fiable passe par `core/src/limits.rs`, avec des tests négatifs ;
  toute nouvelle dépendance est justifiée dans `REPRISE.md` (version, licence, raison).
- Interdits : PuTTY, Pageant, `.ppk` ; format de clé OpenSSH uniquement.
- Fichiers de données (`meta`, `actions`, `raccourcis`, `tunnels`.json, `journal.log`) : via
  `core::appfile` et bornes de `limits.rs` ; le journal ne reçoit que type/alias/résultat.
- Tunnels : 127.0.0.1 seulement, démarrage manuel, ≤ 64 connexions ; tout flux
  `direct-tcpip` passe par `core::ssh::pipe` (jamais `into_stream`, fuite russh 0.65).
- ProxyJump : ≤ 4 sauts, chaque saut vérifié comme la cible ; ProxyCommand refusé.
- Actions : confirmées par défaut, locales sans shell, jamais de mot de passe sudo ;
  raccourcis jamais globaux. RSA retiré (RUSTSEC-2023-0071) ; SOCKS authentifié par
  défaut ; dépôt depuis l'Explorateur seulement après confirmation.
- Interface (V4) : icônes = `Icon` (`ui/icons.slint`, un `Path` dessiné), aucune crate
  d'icônes ou d'images, aucune animation ni minuteur répétitif (repos : minuteurs N → N).
- Panneaux latéraux, palette et menus : instanciés seulement ouverts, fermés et VIDÉS au
  verrouillage ; ils appellent les fonctions existantes (aucune confirmation contournée).
- Dialogues : défaut sûr (Entrée = dernier bouton, annuler/refuser), Échap = annuler,
  aucune touche vers le terminal sous un modal. Raccourci fixe Ctrl+Maj+P (palette).

## Opérations destructrices ou irréversibles
Prévenir avant de les exécuter (suppression de fichiers hors `_sandbox`, réécriture
d'historique git, etc.).

## Fin de modification
Rapport de 10 lignes maximum : ce qui change, tests, impact sécurité/RAM/CPU, ce que
l'utilisateur doit tester à la main.
