🇫🇷 **Français** · [🇺🇸 English (US)](README.en-US.md)

<p align="center">
  <img src="assets/logos/sentier.svg" alt="Logo de Sentier" width="96" height="96">
</p>

<h1 align="center">Sentier</h1>

<p align="center"><b>Client SSH et SFTP natif pour Windows</b></p>

<p align="center">Terminal et fichiers côte à côte, sur vos fichiers OpenSSH, sans installation.</p>

<p align="center">
  <a href="https://github.com/YOKO-9418/Sentier/releases/latest"><img src="assets/readme/telecharger-x64.svg" alt="Télécharger pour Windows x64" height="28"></a>
  <a href="https://github.com/YOKO-9418/Sentier/releases/latest"><img src="assets/readme/telecharger-arm64.svg" alt="Télécharger pour Windows ARM64 (expérimental)" height="28"></a>
</p>

<p align="center">
  <a href="LICENSE"><img src="assets/readme/licence.svg" alt="Licence : GPL-3.0-only" height="20"></a>
</p>

<p align="center">
  <a href="#installation">Installation</a> ·
  <a href="#fonctionnalités">Fonctionnalités</a> ·
  <a href="#sécurité">Sécurité</a> ·
  <a href="#vérifier-lauthenticité-dun-téléchargement">Vérifier un téléchargement</a> ·
  <a href="#windows-arm64-expérimental">ARM64</a> ·
  <a href="#compiler-depuis-les-sources">Compiler</a> ·
  <a href="#contribuer">Contribuer</a>
</p>

<p align="center">
  <img src="assets/readme/sentier-fr.png" alt="Sentier en thème Bleu : à gauche un terminal SSH, à droite la vue Fichiers SFTP à deux panneaux" width="900">
</p>

<p align="center"><sub>À gauche, le terminal (CLI) ; à droite, la vue Fichiers SFTP (GUI) ; groupes côte à côte, thème Bleu.</sub></p>

**Client SSH et SFTP natif pour Windows 10/11 (x64 ; ARM64 expérimental), écrit en Rust.**

Sentier réunit dans une seule fenêtre un terminal SSH et un gestionnaire de fichiers
SFTP à deux panneaux. Il s'appuie sur vos fichiers OpenSSH existants (`ssh_config`,
`known_hosts`, clés) plutôt que sur un format propriétaire. Il est conçu avec des
priorités strictes, dans cet ordre : **1. robustesse et sécurité, 2. mémoire et
processeur minimaux, 3. fonctionnalités, 4. taille de l'exe**.

> **Version actuelle : 7.1.5** · Windows 10/11 x64 (ARM64 expérimental) · licence GPL-3.0-only

## ⚠️ Transparence : un projet entièrement « vibe codé »

**L'auteur de ce dépôt n'a absolument aucune notion de programmation.**
La totalité du code (Rust, interface Slint, tests, scripts de build, documentation) a
été écrite par **Claude Code** (Anthropic), en **Opus 5.5, effort élevé**. L'auteur a
conçu le projet, rédigé les cahiers des charges (`PROMPT-V*.md`), testé le résultat à la
main et validé ou refusé chaque étape ; il n'a ni écrit ni relu le code ligne par ligne.

Ce que cela implique, honnêtement :
- **Aucun audit de sécurité humain ou indépendant** n'a été réalisé. Les « audits »
  mentionnés dans `REPRISE.md` ont été menés par l'IA elle-même sur son propre code.
- Les tests automatiques (environ 470), `clippy` en mode strict et
  `cargo deny` réduisent le risque, mais **ne le suppriment pas**.
- Le logiciel est fourni **sans aucune garantie** (voir la licence). N'y confiez pas,
  sans l'avoir évalué vous-même, des serveurs ou des données critiques.
- L'exe n'est **pas signé** : SmartScreen affichera un avertissement, et Smart App Control
  (Windows 11), s'il est actif, peut le bloquer (voir [Installation](#installation)).
- Le projet est développé et testé sous Windows ; l'auteur ne peut pas corriger seul
  un défaut de code. Les relectures, retours et rapports de bugs sont les bienvenus.

Pour garder cette méthode maîtrisable, tout est documenté : `CLAUDE.md` (règles
imposées à l'IA), `REPRISE.md` (état complet, décisions, mesures, journal de chaque
modification) et `PROMPT-V2.md` à `PROMPT-V6.md` (cahiers des charges successifs ;
ceux des versions 5.2.1, 6.1 et 7 ne sont pas publiés, leur contenu est résumé dans
`REPRISE.md`).

## Fonctionnalités

**Sessions**
- Sessions lues et modifiées directement dans `ssh_config` (`Include`, jokers et
  commentaires conservés).
- Groupes, étiquettes, favoris et pastilles d'état des hôtes.
- ProxyJump (jusqu'à 4 sauts, chaque saut vérifié comme la cible).
- Indicateur **post-quantique** dans la barre d'état : « Post-quantique » quand tous les
  échanges de clés de la session (sauts et renégociations compris) ont utilisé
  `mlkem768x25519-sha256`, « Classique » sinon.

**Terminal**
- Émulation complète (moteur `alacritty_terminal`), avec souris, sélection et défilement.
- Copier-coller sûr : séquences piégées neutralisées, collage de plusieurs lignes
  confirmé.
- 17 jeux de couleurs, polices du système, fond transparent ou flou, zoom à la
  molette ; fond au choix : celui du jeu, celui de Sentier ou celui du logo (bleu
  nuit, texte éclairci s'il serait illisible).
- Onglets, groupes côte à côte, plein écran (F11) et mode épuré (Ctrl+Maj+F11).
- Couleurs 24 bits annoncées au serveur (`COLORTERM=truecolor`) : vim, htop, bat… les
  utilisent toutes.
- Thème de l'interface : Système (suit Windows), Clair, Sombre ou Bleu ; six couleurs
  clés modifiables par thème (un texte illisible est refusé).

**Fichiers (SFTP)**
- Vue « Commander » à deux panneaux : copier, déplacer, renommer, supprimer,
  propriétés et permissions.
- Vue adaptée à la largeur (fenêtre étroite, côte à côte) : boutons en icônes,
  options dans le menu « Affichage », un panneau à la fois, aucune commande hors de
  portée.
- File de transferts avec gestion des conflits.
- Glisser-déposer depuis l'Explorateur (après confirmation).
- Téléchargements marqués « provenance Internet » par Windows.

**Tunnels**
- Redirections locales et proxy SOCKS authentifié, en écoute sur `127.0.0.1`
  uniquement, démarrage manuel, 64 connexions simultanées au maximum.

**Clés et hôtes**
- Génération de clés Ed25519 et installation de la clé publique sur un serveur.
- Gestion des hôtes connus (`known_hosts`).
- Agent OpenSSH de Windows pris en charge pour l'authentification ; il n'est utilisé que
  si son canal appartient au compte Windows courant, au système ou aux administrateurs.

**Confort**
- Palette de commandes (Ctrl+Maj+P) pour retrouver une session ou une commande.
- Tous les raccourcis sont modifiables (Réglages > Clavier > Raccourcis), jamais globaux.
  Dans une console : Ctrl+A sélectionne la commande tapée, puis tout au second appui
  (réglable) ; Ctrl+C copie la sélection, Ctrl+X coupe la commande tapée ou le texte tout
  juste collé (sans rien à copier ni à couper, ils partent au serveur) ; Ctrl+V colle ;
  début de ligne : Début ou Ctrl+Maj+A.
- Suit le clavier choisi dans Windows (QWERTY, QWERTZ, AZERTY, BÉPO, grec, cyrillique…), y
  compris avec Ctrl : sur un clavier russe, Ctrl et la touche C interrompent un programme.
- Actions personnalisées (commandes locales, sans shell, confirmées par défaut),
  journal local, verrouillage manuel et automatique.
- Interface en **français** et en **anglais (États-Unis)**, formats de date et de
  nombre réglables.
- Réglages avec navigation à gauche (Interface, Console, Sécurité), dont un bilan de
  **sécurité** noté de 0 à 100.
- Animations brèves à l'ouverture et à la fermeture des menus, panneaux et fenêtres
  (désactivables) ; jamais sur un dialogue de sécurité ni au verrouillage.
- Espace sur une session : aperçu de ses détails ; barre de menus parcourue au survol.
- Logo au choix (original, symbole sans fond, monochrome noir ou blanc), affiché à
  l'écran de verrouillage, dans « À propos » et comme icône de la fenêtre. Le logo
  est dessiné par l'application (aucun fichier image chargé) ; l'icône de l'exe dans
  l'Explorateur reste le logo original. Sources vectorielles : `assets/logos/`.

## Sécurité

- **Vérification stricte des clés d'hôte** : jamais d'acceptation silencieuse.
  Seuls Ed25519 et ECDSA sont acceptés ; les clés RSA sont refusées, pour éviter
  une faille connue sans correctif dans la bibliothèque RSA de Rust
  (RUSTSEC-2023-0071).
- **Passphrases protégées** par DPAPI (chiffrement lié à votre compte Windows) et
  effacées de la mémoire après usage. Limite : un programme lancé sous votre compte
  Windows peut les déchiffrer ; détail dans [SECURITY.md](SECURITY.md).
- **Verrouillage** par Windows Hello ou mot de passe Windows. Avant chaque connexion
  utilisant une passphrase enregistrée, la vérification est redemandée par défaut ; un délai de
  grâce (5 à 60 min, remis à zéro au verrouillage) ou l'arrêt de cette demande se
  règlent dans Réglages > Sécurité, comme la vérification demandée d'abord (Hello ou
  mot de passe Windows). Compte Windows **sans mot de passe** (confirmé par
  Windows) : un bouton « Déverrouiller » ouvre Sentier sans saisie ; le verrouillage
  n'arrête alors personne devant le PC (voir [SECURITY.md](SECURITY.md)) et Réglages >
  Sécurité conseille d'ajouter un mot de passe. Un compte qui a un mot de passe ne
  s'ouvre jamais sans lui.
- **Sauvegarde chiffrée** des sessions (Argon2id + ChaCha20-Poly1305).
- **Entrées non fiables bornées et validées** (module `limits`). Les chemins réseau
  (UNC) venant d'un fichier ou d'un import sont refusés.
- **Journal minimal** : seuls le type, l'alias et le résultat sont enregistrés,
  jamais de secret.
- **Exe durci** : Control Flow Guard et compatibilité CET (pile fantôme ; x64
  seulement, voir [Windows ARM64](#windows-arm64-expérimental)).
- **Code `unsafe` confiné** à une seule crate (`platform`) ; les crates `core` et `engine`
  l'interdisent (`#![forbid(unsafe_code)]`), ainsi que `unwrap`, `expect`, `panic!` et l'indexation
  directe.
- **Refusés par conception** : PuTTY, Pageant, `.ppk`, `ProxyCommand`, transfert
  d'agent.
- **Aucune donnée personnelle** dans le code, les commits ou l'historique (contrôle
  consigné dans `REPRISE.md`).

## Sobriété (mesures)

Mesurées sur une session ouverte et au repos, avec un serveur de test local
(détails et méthode dans `MESURES.md`) :
- **CPU : 0 ms** cumulé sur 30 s ; aucun minuteur répétitif, rien ne bouge au repos
  (les animations d'ouverture et de fermeture n'utilisent que des minuteurs à un seul
  déclenchement).
- **Mémoire privée : environ 19 Mio**, sans compter le serveur.
- Rendu logiciel (pas de GPU requis), exe unique, sans installation.

Ces chiffres sont ceux de la machine de développement (mesurés en 7.0 ; les 7.1.0 à 7.1.5 n'ont
pas été remesurées) ; ils peuvent varier selon votre configuration.

## Architecture

Un espace de travail Cargo de quatre crates (≈ 65 000 lignes de Rust, ≈ 6 600 lignes
d'interface Slint) :

| Crate | Rôle |
|---|---|
| `core` | Logique pure et testable : SSH/SFTP (`russh`), `ssh_config`, `known_hosts`, tunnels, sauvegarde, limites, score de sécurité. Sans `unsafe`. |
| `engine` | Logique de l'application sans interface graphique : réglages, émulation du terminal, clavier et souris vers octets. Jamais de dépendance à Slint. Sans `unsafe`. |
| `platform` | Tout ce qui touche à Windows : DPAPI, Windows Hello, DWM (transparence), presse-papiers, icône. Seul endroit où `unsafe` est autorisé. |
| `app` | Interface (Slint, rendu logiciel), contrôleurs, dessin du terminal, traductions. Produit `sentier.exe`. |

Bibliothèques principales : `tokio`, `russh`, `russh-sftp`, `alacritty_terminal`,
`fontdue`, `slint`, `zeroize`, `argon2`, `chacha20poly1305`. Toutes les dépendances
sont justifiées (version, licence, raison) dans `REPRISE.md`, section 7.

## Installation

1. Téléchargez, dans les [Releases](../../releases), `sentier-<version>-windows-x64.zip`
   (PC Intel ou AMD, cas le plus courant) ou, à partir de la 7.1.0,
   `sentier-<version>-windows-arm64.zip` (PC ARM64, **expérimental**, voir plus bas).
2. Facultatif : vérifiez l'archive (empreinte SHA-256 et attestation de provenance, à partir
   de la 7.1.0) : voir [Vérifier l'authenticité d'un téléchargement](#vérifier-lauthenticité-dun-téléchargement).
3. Décompressez-la où vous voulez.
4. Lancez `sentier.exe`. Aucune installation n'est nécessaire.

Si Windows SmartScreen affiche un avertissement au premier lancement (exe non
signé), choisissez « Informations complémentaires », puis « Exécuter quand même ».

Si **Smart App Control** (Windows 11) est actif, il peut bloquer l'exe sans proposer de
l'exécuter (« Une stratégie de contrôle d'application a bloqué ce fichier ») : un exe non
signé et récent n'a pas encore de réputation chez Microsoft. Le réglage se trouve dans
Sécurité Windows > Contrôle des applications et du navigateur ; lisez la documentation
de Microsoft avant de le désactiver. Pour un simple essai sans toucher à votre Windows,
`tools\sandbox-test.ps1` (dans le dépôt et l'archive source) lance Sentier dans Windows
Sandbox, où Smart App Control est coupé dans la Sandbox seulement.

**Où sont les données ?**
- Sentier utilise vos fichiers OpenSSH dans `%USERPROFILE%\.ssh\`.
- Ses propres réglages sont dans `%APPDATA%\SshClient\`. Le nom interne
  `SshClient` est conservé volontairement pour ne pas casser les données existantes.

## Vérifier l'authenticité d'un téléchargement

À partir de la 7.1.0, chaque archive peut être vérifiée de deux façons.

**1. Empreinte SHA-256** (Windows, PowerShell) :

```powershell
Get-FileHash .\sentier-v7.1.5-windows-x64.zip -Algorithm SHA256
```

Comparez le résultat à la ligne correspondante de `SHA256SUMS.txt`. Seule, cette
vérification détecte un fichier abîmé ou modifié, mais pas un `SHA256SUMS.txt` lui-même
falsifié : l'attestation ci-dessous couvre aussi ce fichier.

**2. Attestation de provenance** (GitHub, signée par Sigstore), avec la
[CLI GitHub](https://cli.github.com) (`gh`) :

```powershell
gh attestation verify sentier-v7.1.5-windows-x64.zip --repo YOKO-9418/Sentier
```

Variante plus stricte, qui exige le workflow de release exécuté sur `main` :

```powershell
gh attestation verify sentier-v7.1.5-windows-x64.zip --repo YOKO-9418/Sentier `
  --signer-workflow YOKO-9418/Sentier/.github/workflows/release.yml --source-ref refs/heads/main
```

Si `gh` le demande, connectez-vous d'abord (`gh auth login`).

- **Ce que cela prouve** : le fichier a été produit par un workflow GitHub Actions de ce
  dépôt (variante stricte : `release.yml`, sur `main`) et n'a pas été modifié depuis.
- **Ce que cela ne prouve pas** : ce n'est **pas** une signature Authenticode ; Windows ne
  lit pas cette attestation, l'avertissement SmartScreen peut donc rester. Elle ne dit rien
  de la qualité ni de la sûreté du code lui-même (voir l'avertissement de transparence en
  tête de ce document).
- Les versions antérieures à la 7.1.0 n'ont ni attestation ni `SHA256SUMS.txt`.

## Windows ARM64 (expérimental)

**Statut : version ARM64 expérimentale.** Le code est compilé et testé pour
Windows ARM64 (`aarch64-pc-windows-msvc`) par l'intégration continue. À partir de la
7.1.0, les Releases proposent une archive `sentier-<version>-windows-arm64.zip`, de même
contenu et de même forme que l'archive x64, compilée sur un runner ARM64 de GitHub (aucune
compilation croisée) ; on peut aussi compiler depuis les sources (voir
[Compiler depuis les sources](#compiler-depuis-les-sources)).

> ⚠️ **Avertissement.** Le mainteneur ne dispose d'aucun appareil ARM. La seule
> validation est l'intégration continue GitHub : compilation, `clippy` et tests
> automatiques sur un runner Windows 11 ARM64 (`windows-11-arm`). Il n'y a eu
> **aucun test manuel sur du matériel réel** et **aucun test visuel de l'interface**
> (Windows 10 sur ARM : non testé du tout). Des problèmes sont possibles : merci de
> les signaler dans les [issues](../../issues).

Différences entre ARM64 et x64 :

| Différence | Explication | Justification |
|---|---|---|
| Compatibilité CET (`/CETCOMPAT`) : **x64 seulement** | CET (pile fantôme) fait vérifier par le processeur chaque retour de fonction. | C'est une technologie matérielle des processeurs x86-64 Intel et AMD, absente d'ARM64 : l'option n'est appliquée qu'en x64 (`.cargo/config.toml`). |
| Control Flow Guard : **appliqué sur les deux** | Vérifie à l'exécution les appels indirects. | Posé pour les deux cibles ; le test `pe_flags` exige le drapeau `GUARD_CF` en x64 et en ARM64 (CI). |
| PAC / BTI (protections propres à ARM) : **non activés (point incertain)** | PAC signe les adresses de retour, BTI restreint les cibles de saut. | L'option de Rust qui les active (`-Z branch-protection`) n'existe que dans la version *nightly* du compilateur, non utilisée ici ; sa prise en charge sous Windows n'est pas confirmée. Le code de Sentier n'en bénéficie donc pas ; celui de Windows peut en bénéficier, indépendamment de Sentier. |
| Compilation de `ring` (cryptographie SSH) | En ARM64, son code C et son assembleur ARMv8 sont compilés par `clang` ; en x64, par MSVC avec des objets assembleur fournis. | Imposé par le script de build de `ring`. Compiler pour ARM64 demande donc LLVM/clang en plus. |
| `curve25519-dalek` (Ed25519, X25519) : moteur AVX2 en x64, générique en ARM64 | Le moteur vectoriel AVX2 n'existe que sur x86-64. | Choix automatique de la bibliothèque. Effet sur les performances **non mesuré**. |
| Bibliothèque d'import Windows | `windows_aarch64_msvc` au lieu de `windows_x86_64_msvc`. | Propre à chaque architecture ; même version, même licence. C'est, avec la ligne précédente, la seule différence de dépendances. |

Ce qui est identique : le code source (aucun code propre à une architecture dans
le projet, en dehors du test `pe_flags`), donc les fonctionnalités et les limites de
sécurité du projet (vérification des clés d'hôte, DPAPI, Windows Hello, bornes des
entrées, etc.) ; les mêmes tests automatiques (`cargo test --locked`) passent sur les
deux architectures en CI. Le fonctionnement réel de Windows Hello, de DPAPI ou du
rendu à l'écran sur un appareil ARM n'a pas été vérifié.

## Limites connues

- Windows 10/11 x64 ; ARM64 expérimental (voir ci-dessus) ; ni Linux, ni macOS.
- Pas de clés RSA, pas de `ProxyCommand`, pas de transfert d'agent ni de format PuTTY.
- Barre de menus dessinée par l'application : pas d'accélérateurs Alt+lettre ni F10.
- Intégration continue (GitHub Actions) à chaque push sur `main` et chaque pull request :
  `cargo fmt`, `clippy` et `cargo test` sur `windows-latest` et `windows-11-arm` ; le
  cœur (`core`) et le moteur (`engine`) aussi sur Linux x64 et ARM64 ; contrôle des dépendances par `cargo deny`
  (avis de sécurité, licences, sources), aussi chaque semaine et avant toute release.
  Les tests à la main (interface, Windows Hello, mesures) restent manuels.
- Détail complet : `REPRISE.md`, section 8.

## Compiler depuis les sources

Prérequis : Rust stable (1.92 au minimum, exigé par Slint) avec la toolchain MSVC
(`rustup`) et les outils de compilation C++ de Visual Studio.

```powershell
cargo build --release --locked
# ou, pour un exe sans chemin local embarqué (livraison) :
powershell -NoProfile -ExecutionPolicy Bypass -File tools\build-release.ps1
```

Vérifications : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`,
`cargo test --locked`.

Le cœur (`core`) et le moteur (`engine`), sans interface, se compilent et se testent aussi
sous Linux : `cargo test -p sshclient-core -p sshclient-engine --locked`. L'application, elle, ne fonctionne que sous Windows.

ARM64 : sur un PC Windows ARM64, toolchain `stable-aarch64-pc-windows-msvc`, outils
C++ ARM64 de Visual Studio et `clang` (LLVM) dans le `PATH` (exigé par `ring`), puis
`cargo build --release --locked`, ou `tools\build-release.ps1 -Arch arm64` (exe sans
chemin local embarqué ; la toolchain doit être celle de l'architecture, aucune compilation
croisée).

La feature `dev-fake-auth` (faux authentificateur pour les tests) ne doit **jamais**
être activée dans un exe livré.

## Contribuer

Les retours sont bienvenus (issues, pull requests). Rappel : l'auteur ne programme pas ;
toute modification passe par Claude Code, qui doit lire `CLAUDE.md` et `REPRISE.md` avant
d'agir et mettre ce dernier à jour dans la même modification. Les règles, y compris pour
signaler une faille, sont dans [CONTRIBUTING.md](CONTRIBUTING.md) ; les failles de
sécurité se signalent en privé, voir [SECURITY.md](SECURITY.md).

## Licence

Sentier est un logiciel libre distribué sous **GNU GPL version 3 uniquement**
(fichier [LICENSE](LICENSE)). Il est fourni **sans aucune garantie**.

Les composants tiers restent sous leurs propres licences :
- [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) pour les bibliothèques ;
- [NOTICE](NOTICE) pour les jeux de couleurs issus de Windows Terminal.

Copyright (C) 2026 Sentier contributors.
