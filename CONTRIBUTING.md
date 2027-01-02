# Contribuer à Sentier

Merci de votre intérêt. Avant tout, une précision : **le mainteneur ne programme pas**.
Tout le code est écrit par une IA (Claude Code) sous sa direction (voir le
[README](README.md)). Les relectures humaines sont donc précieuses, mais les réponses
peuvent prendre du temps et une contribution peut être refusée sans longue discussion.

## Avant de commencer

- **Plateforme** : Sentier ne cible que Windows 10/11 x64, et Windows ARM64 à titre
  expérimental (compilé et testé par la CI, archive livrée dans les releases, jamais
  testé sur un vrai appareil ; voir le README). Une contribution
  doit se compiler et se tester sous Windows (toolchain Rust stable MSVC, 1.92 au minimum).
- **Priorités, dans cet ordre strict** : 1. robustesse et sécurité, 2. mémoire et CPU
  minimaux, 3. fonctionnalités, 4. taille de l'exe. En cas de conflit, l'ordre prévaut.
- **Refusés par conception** : PuTTY, Pageant, `.ppk`, `ProxyCommand`, clés RSA,
  transfert d'agent. Inutile de les proposer.
- Lisez [`CLAUDE.md`](CLAUDE.md) (règles) puis [`REPRISE.md`](REPRISE.md) (état complet
  du projet, décisions, mesures). Lisez les parties qui concernent votre changement.

## Signaler un bug ou proposer une idée

Ouvrez une **issue** en indiquant : la version (menu « À propos »), votre version de
Windows, les étapes pour reproduire et le résultat attendu.

> **Ne publiez jamais** de clé privée, de mot de passe, de passphrase, de nom d'hôte
> réel, d'adresse IP, de nom d'utilisateur ni de contenu de `known_hosts` ou de
> `ssh_config`. Remplacez-les par des valeurs neutres (`user@example.com`,
> `192.0.2.1`). Caviardez aussi vos captures d'écran.

## Signaler une faille de sécurité

**N'ouvrez pas d'issue publique avec les détails.** Utilisez le signalement privé de
GitHub (onglet **Security**, puis **Report a vulnerability**) : voir
[SECURITY.md](SECURITY.md).

## Proposer une modification (pull request)

1. **Forkez** le dépôt, puis créez une **branche** à partir de `main`.
2. Faites un changement **petit et ciblé** : un sujet par pull request.
3. Vérifiez que tout est vert :

```powershell
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test --locked
```

4. Ouvrez la pull request vers `main` et décrivez : ce qui change, pourquoi, les tests
   lancés, l'impact sur la sécurité, la mémoire et le CPU.

Une **intégration continue** (GitHub Actions, `.github/workflows/ci.yml`) relance ces
trois vérifications sur `windows-latest` (x64) et `windows-11-arm` (ARM64), et vérifie le
cœur sur Linux (`ubuntu-22.04` et `ubuntu-22.04-arm` : `fmt`, `clippy` et tests de `core` et `engine`,
compilation de `platform`) ; `.github/workflows/security.yml` contrôle les dépendances
avec `cargo deny check advisories licenses sources` (aussi chaque semaine). Les deux
tournent pour chaque pull request et chaque push sur `main` (jeton en lecture seule,
aucun secret). La branche
`main` est protégée : toute modification y entre par une pull request dont le contrôle
`fmt, clippy, test (windows-latest)` est vert (ni push direct, ni réécriture d'historique).
Lancez quand même les vérifications avant d'ouvrir la pull request : la CI ne remplace
pas vos propres tests, ni les tests à la main.

## Règles de code

- `unsafe` uniquement dans la crate `platform` ; `core` et `engine` l'interdisent, et ne
  contiennent aucun type Slint. Pas de `unwrap`,
  `expect`, `panic!` ni d'indexation directe hors tests (lints en `deny`).
- Toute **nouvelle entrée non fiable** (fichier, import, réseau) passe par
  `core/src/limits.rs` avec des **tests négatifs**. Un correctif de sécurité doit
  s'accompagner d'un test qui échouait avant.
- Les **chemins** venant d'un fichier ou d'un import refusent les chemins réseau (UNC)
  via `core::localpath`, avant tout accès au disque.
- **Secrets** : `SecretString` / `SecretBytes` (effacés de la mémoire, sans `Clone`),
  jamais dans les messages, journaux, captures ou presse-papiers.
- **Textes visibles** : jamais de littéral en dur ; utilisez `@tr` (Slint) ou `i18n`
  (Rust), en français et en anglais (États-Unis).
- **Pas d'animation ni de minuteur répétitif** : le CPU doit rester à zéro au repos.
- **Nouvelle dépendance** : à justifier (version, licence, raison) dans `REPRISE.md`,
  section 7. Licence compatible avec la GPL-3.0 exigée.
- **`REPRISE.md` à jour dans la même modification** : état, sécurité, mesures si
  concernées, et une entrée au journal (section 13).
- La feature `dev-fake-auth` ne doit **jamais** figurer dans un exe livré.

## Données personnelles

N'écrivez aucune information personnelle dans le code, les commentaires, les tests, les
commits ou les pull requests : ni e-mail, ni nom, ni nom d'utilisateur, ni chemin de
profil, ni nom de machine, ni adresse IP réelle. Configurez git avec une identité
neutre ou l'adresse `noreply` de GitHub.

## Usage de l'IA

Les contributions assistées par IA sont acceptées, comme le projet lui-même, à
condition de **l'indiquer** dans la pull request et d'avoir **vérifié le résultat**
(compilation, tests, relecture).

## Licence

En contribuant, vous acceptez que votre contribution soit publiée sous
**GNU GPL version 3 uniquement** (fichier [LICENSE](LICENSE)), comme le reste du projet.
