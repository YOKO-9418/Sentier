🇫🇷 **Français** · [🇺🇸 English (US)](README.en-US.md)

# Sentier

**Client SSH et SFTP natif pour Windows 10/11 (x64), écrit en Rust.**

Sentier réunit dans une seule fenêtre un terminal SSH et un gestionnaire de fichiers
SFTP à deux panneaux. Il s'appuie sur vos fichiers OpenSSH existants (`ssh_config`,
`known_hosts`, clés) plutôt que sur un format propriétaire. Il est conçu avec des
priorités strictes, dans cet ordre : **1. robustesse et sécurité, 2. mémoire et
processeur minimaux, 3. fonctionnalités, 4. taille de l'exe**.

> **Version actuelle : 7.0.1** · Windows 10/11 x64 uniquement · licence GPL-3.0-only

## ⚠️ Transparence : un projet entièrement « vibe codé »

**L'auteur de ce dépôt n'a absolument aucune notion de programmation.**
La totalité du code (Rust, interface Slint, tests, scripts de build, documentation) a
été écrite par **Claude Code** (Anthropic), en **Opus 5.5, effort élevé**. L'auteur a
conçu le projet, rédigé les cahiers des charges (`PROMPT-V*.md`), testé le résultat à la
main et validé ou refusé chaque étape ; il n'a ni écrit ni relu le code ligne par ligne.

Ce que cela implique, honnêtement :
- **Aucun audit de sécurité humain ou indépendant** n'a été réalisé. Les « audits »
  mentionnés dans `REPRISE.md` ont été menés par l'IA elle-même sur son propre code.
- Les tests automatiques (environ 350 fonctions de test), `clippy` en mode strict et
  `cargo deny` réduisent le risque, mais **ne le suppriment pas**.
- Le logiciel est fourni **sans aucune garantie** (voir la licence). N'y confiez pas,
  sans l'avoir évalué vous-même, des serveurs ou des données critiques.
- L'exe n'est **pas signé** : SmartScreen affichera un avertissement.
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

**Terminal**
- Émulation complète (moteur `alacritty_terminal`), avec souris, sélection et défilement.
- Copier-coller sûr : séquences piégées neutralisées, collage de plusieurs lignes
  confirmé.
- 17 jeux de couleurs, polices du système, fond transparent ou flou, zoom à la
  molette.
- Onglets, groupes côte à côte, plein écran (F11) et mode épuré (Ctrl+Maj+F11).

**Fichiers (SFTP)**
- Vue « Commander » à deux panneaux : copier, déplacer, renommer, supprimer,
  propriétés et permissions.
- File de transferts avec gestion des conflits.
- Glisser-déposer depuis l'Explorateur (après confirmation).
- Téléchargements marqués « provenance Internet » par Windows.

**Tunnels**
- Redirections locales et proxy SOCKS authentifié, en écoute sur `127.0.0.1`
  uniquement, démarrage manuel, 64 connexions simultanées au maximum.

**Clés et hôtes**
- Génération de clés Ed25519 et installation de la clé publique sur un serveur.
- Gestion des hôtes connus (`known_hosts`).
- Agent OpenSSH de Windows pris en charge pour l'authentification.

**Confort**
- Palette de commandes (Ctrl+Maj+P) pour retrouver une session ou une commande.
- Raccourcis configurables (par défaut Ctrl+F1…F9 : aller à la session N), jamais
  globaux et jamais envoyés au serveur distant.
- Actions personnalisées (commandes locales, sans shell, confirmées par défaut),
  journal local, verrouillage manuel et automatique.
- Interface en **français** et en **anglais (États-Unis)**, formats de date et de
  nombre réglables.
- Réglages en 5 onglets, dont un onglet **Sécurité** qui affiche un score de 0 à 100.

## Sécurité

- **Vérification stricte des clés d'hôte** : jamais d'acceptation silencieuse.
  Seuls Ed25519 et ECDSA sont acceptés ; les clés RSA sont refusées, pour éviter
  une faille connue sans correctif dans la bibliothèque RSA de Rust
  (RUSTSEC-2023-0071).
- **Passphrases protégées** par DPAPI (chiffrement lié à votre compte Windows) et
  effacées de la mémoire après usage.
- **Verrouillage** par Windows Hello ou mot de passe Windows.
- **Sauvegarde chiffrée** des sessions (Argon2id + ChaCha20-Poly1305).
- **Entrées non fiables bornées et validées** (module `limits`). Les chemins réseau
  (UNC) venant d'un fichier ou d'un import sont refusés.
- **Journal minimal** : seuls le type, l'alias et le résultat sont enregistrés,
  jamais de secret.
- **Exe durci** : Control Flow Guard et compatibilité CET (pile fantôme).
- **Code `unsafe` confiné** à une seule crate (`platform`) ; la crate `core` l'interdit
  (`#![forbid(unsafe_code)]`) ainsi que `unwrap`, `expect`, `panic!` et l'indexation
  directe.
- **Refusés par conception** : PuTTY, Pageant, `.ppk`, `ProxyCommand`, transfert
  d'agent.
- **Aucune donnée personnelle** dans le code, les commits ou l'historique (contrôle
  consigné dans `REPRISE.md`).

## Sobriété (mesures)

Mesurées sur une session ouverte et au repos, avec un serveur de test local
(détails et méthode dans `MESURES.md`) :
- **CPU : 0 ms** cumulé sur 30 s, aucune animation et aucun minuteur répétitif.
- **Mémoire privée : environ 19 Mio**, sans compter le serveur.
- Rendu logiciel (pas de GPU requis), exe unique, sans installation.

Ces chiffres sont ceux de la machine de développement ; ils peuvent varier selon
votre configuration.

## Architecture

Un espace de travail Cargo de trois crates (≈ 52 000 lignes de Rust, ≈ 5 000 lignes
d'interface Slint) :

| Crate | Rôle |
|---|---|
| `core` | Logique pure et testable : SSH/SFTP (`russh`), `ssh_config`, `known_hosts`, tunnels, sauvegarde, limites, score de sécurité. Sans `unsafe`. |
| `platform` | Tout ce qui touche à Windows : DPAPI, Windows Hello, DWM (transparence), presse-papiers, icône. Seul endroit où `unsafe` est autorisé. |
| `app` | Interface (Slint, rendu logiciel), contrôleurs, terminal, traductions. Produit `sentier.exe`. |

Bibliothèques principales : `tokio`, `russh`, `russh-sftp`, `alacritty_terminal`,
`fontdue`, `slint`, `zeroize`, `argon2`, `chacha20poly1305`. Toutes les dépendances
sont justifiées (version, licence, raison) dans `REPRISE.md`, section 7.

## Installation

1. Téléchargez `sentier-<version>-windows-x64.zip` dans les
   [Releases](../../releases).
2. Décompressez-le où vous voulez.
3. Lancez `sentier.exe`. Aucune installation n'est nécessaire.

Si Windows SmartScreen affiche un avertissement au premier lancement (exe non
signé), choisissez « Informations complémentaires », puis « Exécuter quand même ».

**Où sont les données ?**
- Sentier utilise vos fichiers OpenSSH dans `%USERPROFILE%\.ssh\`.
- Ses propres réglages sont dans `%APPDATA%\SshClient\`. Le nom interne
  `SshClient` est conservé volontairement pour ne pas casser les données existantes.

## Limites connues

- Windows 10/11 x64 uniquement (ni Linux, ni macOS, ni ARM).
- Pas de clés RSA, pas de `ProxyCommand`, pas de transfert d'agent ni de format PuTTY.
- Barre de menus dessinée par l'application : pas d'accélérateurs Alt+lettre ni F10.
- Intégration continue (GitHub Actions, `windows-latest`) : `cargo fmt`, `clippy` et
  `cargo test` à chaque push sur `main` et chaque pull request ; les tests à la main
  (interface, Windows Hello, mesures) restent manuels.
- Détail complet : `REPRISE.md`, section 8.

## Compiler depuis les sources

Prérequis : Rust stable avec la toolchain MSVC (`rustup`) et les outils de
compilation C++ de Visual Studio.

```powershell
cargo build --release --locked
# ou, pour un exe sans chemin local embarqué (livraison) :
powershell -NoProfile -ExecutionPolicy Bypass -File tools\build-release.ps1
```

Vérifications : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`,
`cargo test --locked`.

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
