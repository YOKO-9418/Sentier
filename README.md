# Sentier

**Client SSH et SFTP natif pour Windows 10/11 (x64), écrit en Rust.**

Sentier réunit dans une seule fenêtre un terminal SSH et un gestionnaire de fichiers
SFTP à deux panneaux. Il s'appuie sur vos fichiers OpenSSH existants (`ssh_config`,
`known_hosts`, clés) plutôt que sur un format propriétaire. Il est conçu avec des
priorités strictes : **sécurité d'abord**, puis **sobriété** (mémoire et processeur
au repos), puis fonctionnalités.

## Fonctionnalités

**Sessions**
- Sessions lues et modifiées directement dans `ssh_config` (`Include`, jokers et
  commentaires conservés).
- Groupes, étiquettes, favoris et pastilles d'état des hôtes.
- ProxyJump (jusqu'à 4 sauts, chaque saut vérifié comme la cible).

**Terminal**
- Émulation complète, avec souris, sélection et défilement.
- Copier-coller sûr : séquences piégées neutralisées, collage de plusieurs lignes
  confirmé.
- 17 jeux de couleurs, polices du système, fond transparent ou flou, zoom à la
  molette.
- Onglets, groupes côte à côte, plein écran (F11) et mode épuré (Ctrl+Maj+F11).

**Fichiers (SFTP)**
- Vue « Commander » à deux panneaux : copier, déplacer, renommer, supprimer,
  propriétés et permissions.
- File de transferts avec gestion des conflits.
- Glisser-déposer depuis l'Explorateur.

**Tunnels**
- Redirections locales et proxy SOCKS, en écoute sur `127.0.0.1` uniquement,
  démarrage manuel.

**Clés et hôtes**
- Génération de clés Ed25519 et installation de la clé publique sur un serveur.
- Gestion des hôtes connus.
- Agent OpenSSH de Windows pris en charge pour l'authentification.

**Confort**
- Palette de commandes (Ctrl+Maj+P) pour retrouver une session ou une commande.
- Raccourcis configurables (Ctrl+F1…F9 : aller à la session N).
- Actions personnalisées, journal, interface en français et en anglais.

## Sécurité

- **Vérification stricte des clés d'hôte** : jamais d'acceptation silencieuse.
  Seuls Ed25519 et ECDSA sont acceptés ; les clés RSA sont refusées, pour éviter
  une faille connue sans correctif dans la bibliothèque RSA de Rust
  (RUSTSEC-2023-0071).
- **Passphrases protégées** par DPAPI (chiffrement lié à votre compte Windows).
- **Verrouillage** par Windows Hello ou mot de passe Windows.
- **Sauvegarde chiffrée** des sessions (Argon2id).
- **Entrées non fiables bornées et validées**. Les chemins réseau (UNC) venant
  d'un fichier ou d'un import sont refusés.
- **Exe durci** : Control Flow Guard et compatibilité CET (pile fantôme).
- **Refusés par conception** : PuTTY, Pageant, `.ppk`, `ProxyCommand`, transfert
  d'agent.

## Installation

1. Téléchargez `sentier-<version>-windows-x64.zip` dans les
   [Releases](../../releases).
2. Décompressez-le où vous voulez.
3. Lancez `sentier.exe`. Aucune installation n'est nécessaire.

Si Windows SmartScreen affiche un avertissement au premier lancement, choisissez
« Informations complémentaires », puis « Exécuter quand même ».

**Où sont les données ?**
- Sentier utilise vos fichiers OpenSSH dans `%USERPROFILE%\.ssh\`.
- Ses propres réglages sont dans `%APPDATA%\SshClient\`.

## Compiler depuis les sources

Prérequis : Rust stable avec la toolchain MSVC (`rustup`) et les outils de
compilation C++ de Visual Studio.

```powershell
cargo build --release --locked
# ou, pour un exe sans chemin local embarqué (livraison) :
powershell -NoProfile -ExecutionPolicy Bypass -File tools\build-release.ps1
```

Tests : `cargo test --locked`.

## Licence

Sentier est un logiciel libre distribué sous **GNU GPL version 3 uniquement**
(fichier [LICENSE](LICENSE)). Il est fourni **sans aucune garantie**.

Les composants tiers restent sous leurs propres licences :
- [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) pour les bibliothèques ;
- [NOTICE](NOTICE) pour les jeux de couleurs issus de Windows Terminal.

Copyright (C) 2026 Sentier contributors.
