# Passation de la 7.1.5 de Sentier

Écrit le 2026-12-30 pour une nouvelle session Claude Code qui ne connaît pas la conversation d'origine.
Ce fichier suffit pour reprendre ; `REPRISE.md` reste la source de vérité détaillée et `CLAUDE.md` les règles.
Étiquettes : « vérifié » = vu dans la CI ou un essai nommé ; « non vérifié » = le contraire, à ne jamais présenter autrement.

## 1. Où en est le code

| Élément | Valeur |
|---|---|
| Dépôt | `YOKO-9418/Sentier` (client SSH/SFTP Windows, Rust, Slint, GPL-3.0) |
| Branche | `claude/fervent-darwin-apodiu` |
| Base | `main` à `75b70e0` (PR n° 31 fusionnée) ; `main` n'a pas bougé depuis (vérifié le 2026-12-30) |
| Dernier commit de CODE (code figé) | `64cb448` |
| Dernier commit avant cette passation | `6ecf4e6` (documentation seule) ; le commit de ce fichier vient ensuite, documentation seule aussi |
| PR | n° 32, vers `main`, OUVERTE, non fusionnée, sans conflit ; ouverte à la demande de l'utilisateur, qui la fusionnera lui-même |
| Version | 7.1.5 partout ; dernière release publiée : `v7.1.4` |
| Tag, brouillon, release 7.1.5 | aucun |

Rien en cours d'écriture : aucun code inachevé, aucun `stash`, aucune autre branche locale, aucun worktree.

## 2. Prochaine action, précise

1. Lire `CLAUDE.md`, `REPRISE.md`, puis ce fichier.
2. Vérifier que la CI du dernier commit de la branche est verte (API GitHub).
3. **Attendre le retour de l'utilisateur sur l'exe du run `52637005257`** (section 7) : essais non encore commentés. Surtout : Ctrl+X, Ctrl+V répétés sans refaire Ctrl+A.
4. Si un essai échoue : reproduire d'abord, corriger dans un commit séparé, faire relire, CI, nouvel essai à blanc, nouvel exe envoyé dès qu'il est prêt (demande de l'utilisateur).
5. Si tout va bien, dans l'ordre, chaque point sur accord séparé : lever le constat E-2 (section 6) ; audit final sur le code figé (section 5) ; fusion de la PR n° 32 par l'utilisateur ; brouillon de release ; publication ; nettoyage unique ; bilan court.

Ne pas faire sans accord explicite : fusion, tag, brouillon, publication, suppression, surveillance automatique de la PR (proposée, l'utilisateur n'a jamais répondu).

L'exe à essayer expire le 2027-01-05 (artefact `livraison`). Passé cette date, relancer un essai à blanc (section 9).

## 3. Règles à respecter

Les deux prompts d'origine sont recopiés mot pour mot en annexes A et B : ils font foi, avec `CLAUDE.md`. En résumé, plus ce que l'utilisateur a précisé en cours de route :

- Un commit par étape ou par correctif, annulable seul ; une seule PR (la n° 32). Toute correction ou tout ajout demandé en route entre dans le périmètre des relectures indépendantes.
- Aucune nouvelle dépendance externe sans question. `unsafe` seulement dans `platform`. Ni `unwrap`, ni `expect`, ni `panic`, ni indexation hors tests. Entrées non fiables bornées (`core/src/limits.rs`), avec tests négatifs. Ne jamais affaiblir ni retirer un test.
- Aucun format écrit ni nom existant renommé (`SshClient` compris) : clés ajoutées seulement.
- Aucun secret ni information personnelle nulle part (code, tests, commits, PR, ce fichier). Les captures de l'utilisateur montrent des noms et des adresses : ne jamais les recopier. Jamais le vrai `~/.ssh` ni le vrai agent.
- Pour Windows, seule la CI fait foi ; ne jamais écrire « testé » sans l'avoir vu.
- Pousser seulement sur la branche `claude/…` ; jamais `main`, jamais en force. Prévenir avant toute action irréversible.
- Identité des commits : `author` = celle des fusions de PR (`git log`), `committer` = `Claude <noreply@anthropic.com>`, en configuration LOCALE : à reposer dans un nouveau conteneur.
- Nettoyage : UN SEUL, à la toute fin de la 7.1.5, après une liste et une question à l'utilisateur.
- Style demandé : français, tutoiement, réponses par étapes, sans hors sujet ; dire ce qui a été corrigé en route ; sources externes créditées à la fin ; ne jamais dévoiler son identité ; poser une question si un choix est trop complexe. (Les textes de l'APPLICATION vouvoient.)
- Hors périmètre de la 7.1.5 : état des onglets et des connexions dans `engine`, port « Ui », aiguillage des commandes déplacé (étapes 6 et 7, à replanifier), TUI, application sous Linux (7.1.6), interface Volets, IA.

## 4. Travail demandé et état

### Étapes du prompt 7.1.5 (annexe A)

| Étape | État | Commits |
|---|---|---|
| 1 Tests de caractérisation | fait, vérifié (CI Windows, avec l'étape 2) | `65a0f94` |
| 2 Type de touche neutre | fait, vérifié (CI) | `1ff6c89` |
| 3 Liste unique `UserCommand` | fait, vérifié (CI) | `526b63e` |
| 4 Caisse `engine` et réglages | fait, vérifié (CI) ; `stored_formats.rs` reste dans `app` (décision) | `8585fc7` |
| 5 Terminal dans `engine` | fait, vérifié (CI) | `afbea7c` |
| Fin, version et documents | fait | `72e660d` |
| Fin, audit | fait sur `df77c2e` ; suite relue par morceaux (section 5) : **partiel** | `510f054`, `065609a`, `00b4f1a`, `06b5e1d`, `df77c2e`, `0dfc5da` (REPRISE) |
| Fin, mesures | taille des exe : faite ; mémoire et CPU : **non mesuré** (session dans le cloud) | |
| Fin, CI verte 3 fois de suite | faite (section 6) | |
| Fin, tests à la main | **partiel** (section 7) | |
| Fin, nettoyage, bilan final | **non fait**, volontairement | |

### Correctif « Mot de passe Windows » (annexe B)

Fait : `86d6f62`, `05629c4`, `cfb44b6` (à annuler ensemble, dans l'ordre inverse), REPRISE `3242900`, `062b116`, `675d9e0`. Cause confirmée dans la documentation Microsoft : l'ancienne boîte proposait aussi Windows Hello, dont la réponse ne contient aucun mot de passe. La boîte demande maintenant un nom (prérempli) et un mot de passe. Vérifié à la main par l'utilisateur sur un compte LOCAL. Comptes Microsoft, Entra ID et de domaine : non vérifié (E-2, section 6).
Point 7 de ce prompt (pourquoi Hello était jugé indisponible) : cause consignée dans `REPRISE.md` ; comportement non changé.

### Demandes et décisions de l'utilisateur en cours de route

| Date | Demande ou décision | Raison | Commits |
|---|---|---|---|
| 12-24 | `stored_formats.rs` reste dans `app` ; `valid_family` va dans `engine` | dépendances de ces fichiers | `8585fc7` |
| 12-24 | `russh` 0.67.1 dans la 7.1.5 | deux avis de sécurité du 2026-12-22, la 7.1.4 est concernée | `065609a` |
| 12-24 | envoyer chaque nouvel exe dès qu'il est prêt | pour l'essayer | |
| 12-25 | réglage « Vérification préférée » (Hello ou mot de passe Windows) | trop d'étapes pour utiliser le mot de passe quand Hello est actif | `3f525eb`, `b95470f`, `5aef49d`, `6f9c575` |
| 12-26 | Ctrl+A, C, X, V tous utilisables dans la console ; autre touche pour « début de ligne » (Ctrl+Maj+A) ; copier désélectionne | Ctrl+C interrompait malgré une sélection, Ctrl+A revenait en début de ligne | `1930343`, `0af8d55`, `80fa30a`, `91486dc` |
| 12-26 | tous les raccourcis modifiables dans les Réglages | demande directe | `1930343` ; défauts antérieurs trouvés en route : `89a8584` |
| 12-26 | claviers courants (QWERTY, QWERTZ, AZERTY et bien d'autres), réglable | combinaisons avec Ctrl sur ces claviers | `57ae4ef` |
| 12-27 | ouvrir la PR (refusée la veille : « pas encore ») | le bon exe marchait | PR n° 32, `cc7eb14` |
| 12-27 | Ctrl+A : la commande tapée, second appui = tout ; réglage explicatif, activé au départ, et commande associable à un raccourci | il attendait la ligne tapée, pas tout le terminal | `88e81dd`, `d2eda82`, `e00e281`, `8808553`, `d87fcec` |
| 12-27 | Ctrl+X : vraiment couper | « Ctrl+X ne fonctionne pas » (il copiait seulement) | les mêmes |
| 12-28 | (sans demande) `field-offset` 0.3.6 → 0.3.8 | anciennes versions retirées de crates.io : fabrication bloquée par le contrôle de sécurité, qui n'a PAS été assoupli | `149749e` |
| 12-29 | « le clavier se bloque » après Ctrl+A, X, V | le shell surligne lui-même le texte collé ; Ctrl+X sans sélection de Sentier envoyait `^X`, sans effet visible | `64cb448` |

Écart à signaler si l'utilisateur en reparle : il n'y a pas de liste de claviers à choisir à la main, Sentier suit la disposition de Windows (un choix manuel la contredirait) ; une case permet de couper ce comportement.

### Comment marchent Ctrl+A et Ctrl+X (le plus délicat)

`engine/src/term/cmdline.rs` et `term_command` dans `app/src/controller/tabs.rs`.
- L'invite est le texte à gauche du curseur à la première frappe après une validation ; elle est retrouvée par son TEXTE.
- La coupe envoie des flèches droites, puis UN Retour arrière par caractère sélectionné ; `^G` d'abord si une touche est en attente. Jamais « effacer la ligne ».
- Sans sélection, Ctrl+X coupe le texte surligné par le shell SEULEMENT s'il est exactement celui de la dernière saisie, un collage encadré (empreinte à clé aléatoire, jamais le texte). Sinon `^X` part au serveur.
- Une tabulation collée interdit la coupe : copie seule.
- Ctrl+C interrompt toujours si rien n'est sélectionné dans Sentier, même sur un texte collé surligné : choix volontaire, dit à l'utilisateur, à ne pas changer sans lui.

## 5. Audit : relu, et pas relu

Relu, tout constat Critique, Élevé, Moyen ou Faible étant corrigé, sauf E-2 :
- `75b70e0..72e660d` : deux relectures indépendantes (A, B), avec les correctifs 4 à 7 de la 7.1.4 (`e415c4c`, `901e613..bb5b80e`) ; `72e660d..df77c2e` : ré-audit C, quatre passes. `cargo audit`, `cargo deny` et avis GitHub de russh et russh-sftp : bases du 2026-12-24.
- « Mot de passe Windows » (jusqu'à `cfb44b6`), « Vérification préférée » (jusqu'à `5aef49d`), raccourcis et claviers (jusqu'à `80fa30a`) : relectures D (sécurité) et E (comportement).
- Ctrl+A et Ctrl+X, `88e81dd` à `8808553` : D et E, quatre passages. `d87fcec` et `149749e` : D seulement, aucun constat.
- `64cb448` (Ctrl+X après un collage) : D seulement, deux passes ; 2 Faibles trouvés et corrigés avant l'envoi.

Pas relu, ou relu par une seule personne :
- `91486dc` (chiffres refusés pour la palette) : proposé par D, écrit ensuite, non relu.
- Dans `64cb448`, le refus des caractères invisibles (`zerowidth`) ajouté après la seconde passe : testé, non relu.
- `d87fcec`, `149749e`, `64cb448` : pas de relecture E.
- **Aucun audit d'ENSEMBLE sur `64cb448`** : le prompt demande deux relectures de tout le diff après le dernier changement de code, et `CLAUDE.md` un audit sur le code figé avant la release. Seul `df77c2e` a eu cet audit global. À refaire avant la release, avec les avis GitHub de russh et russh-sftp relus (non relus depuis le 2026-12-24 ; ils n'apparaissent pas toujours dans `cargo deny`) et `cargo audit` à jour.

Les constats Info sont en section 9 de `REPRISE.md`, les synthèses en section 5.

## 6. CI, problèmes ouverts, pistes écartées

**CI (vérifiée par l'API)** : code figé `64cb448`, runs `52636989356` (push) et `52636994851` (PR) ; puis `6ecf4e6`, documentation seule, runs `52640495512` et `52640501058`. Windows x64 et ARM64 : 585 réussis / 0 échec / 10 ignorés (7.1.4 : 513 / 0 / 10) ; Linux x64 et ARM64 : 416 / 0 / 2 ; Rust minimal 1.92 et « Sécurité » verts. Aucun test en échec dans la CI. La CI du commit de cette passation est à lire.

**Essai à blanc « Release »** : run `52637005257` sur `64cb448`, vert ; attestation et brouillon sautés (normal hors `main`).
- [Artefact `livraison`](https://github.com/YOKO-9418/Sentier/actions/runs/52637005257/artifacts/18193424316), jusqu'au 2027-01-05.
- SHA-256 de `sentier-v7.1.5-windows-x64.zip` : `9c4226493fb388d4ccee470fb233a41aae5a33ff92a65e7d049b1e312df6f4ab`
- SHA-256 de `sentier-v7.1.5-windows-arm64.zip` : `0450202005a8c4213c1eacfa2270e8265de4fef875bdc372ab5a52e38caa7b43`
- Tailles de l'exe : x64 35 242 496 o, ARM64 31 397 376 o (7.1.4 : 35 953 664 et 31 744 000). La baisse d'environ 700 Ko vient avec `field-offset` 0.3.8, seul composant changé ; cause exacte non vérifiée.

**Problèmes ouverts**
1. **E-2 (Faible), bloque la release** : avec un compte Microsoft jamais ouvert par mot de passe sur ce PC, ou un compte Entra ID, le nom prérempli peut être refusé et compter un échec malgré le bon mot de passe. Non vérifiable sans vrai compte ; l'utilisateur a un compte local. À trancher avec lui : essai réel, accord écrit pour consigner, ou correction (piste : préremplir l'adresse, `NetUserGetInfo` niveau 24).
2. Mémoire et CPU : non mesuré avec le protocole (section 10 de `REPRISE.md`, « Mesure 7.1.5 »). L'utilisateur a dit « CPU RAM OK », sans chiffres.
3. L'utilisateur a dit « réglages presque ok » le 12-26 ; ce qui manquait hors raccourcis n'a pas été précisé : à demander.
4. Raison du retrait des anciennes versions de `field-offset` : non trouvée. Aucun avis de sécurité signalé.

**Limites connues, acceptées** : Ctrl+X seul ne coupe pas un collage de plusieurs lignes, avec tabulation, accent combinant ou caractère invisible ; `^X^E` de bash juste après un collage demande une frappe entre les deux ; fish, `cmd.exe` et PowerShell non essayés pour la coupe.

**Pistes écartées**
- Couper avec `^E^U` (« effacer la ligne ») : après une touche en attente, bash pouvait exécuter la commande.
- Couper tout texte surligné par le shell : un serveur pouvait forger la surbrillance et changer le presse-papiers ; une tabulation faisait effacer trop.
- Faire copier Ctrl+C sur un texte surligné par le shell : on perdrait l'interruption attendue.
- Assouplir `yanked = "deny"` dans `deny.toml` : refusé, le paquet a été mis à jour.
- `CREDUIWIN_ENUMERATE_CURRENT_USER` pour le mot de passe Windows : propose Hello, d'où le blocage d'origine.
- Choix manuel du clavier : contredirait Windows.

## 7. Tests à la main

La liste complète est en section 11 de `REPRISE.md`, ligne « 7.1.5 ».

**Faits par l'utilisateur**
- « Mot de passe Windows », compte local : ouverture, reverrouillage, mauvais mot de passe (2 essais restants), connexion SSH/SFTP. Le retour de Hello signalé ensuite venait d'un ancien exe.
- Windows Hello par le visage.
- Ctrl+A, Ctrl+X, Ctrl+V une première fois (exe du run `52248736020`) : « ça fonctionne bien », mais impossible à répéter ; corrigé ensuite par `64cb448`.
- Réglages : « presque ok » ; CPU et RAM : « OK » (sans mesure).

**Restants (aucun retour)**, avec l'exe du run `52637005257`. Fermer et supprimer l'ancien exe d'abord : les deux affichent « 7.1.5 ».
1. Taper une commande sans valider, Ctrl+A, Ctrl+X, Ctrl+V : elle disparaît, puis revient surlignée.
2. Sans refaire Ctrl+A : Ctrl+X, Ctrl+V plusieurs fois de suite.
3. La même chose avec un long texte sur plusieurs rangées.
4. Taper `echo `, coller un mot, Ctrl+X : seul le mot collé disparaît.
5. Coller un mot, taper une lettre, Ctrl+A puis Ctrl+X : tout est coupé.
6. Second Ctrl+A : tout le texte ; ancien texte sélectionné à la souris, puis Ctrl+X : copié seulement, avec un message.
7. Case « Tout sélectionner : d'abord la commande tapée » (Réglages > Console > Comportement) ; raccourci à donner à « Console : sélectionner la commande tapée » (Réglages > Clavier > Raccourcis).
8. « Vérification préférée » ; annulation de la boîte sans échec compté ; export d'une sauvegarde.
9. Le reste de la section 11 : réglages conservés depuis la 7.1.4, AltGr et touches de fonction, disposition du clavier, collage, palette, menus, verrouillage, vim, nano et top, connexions SSH avec russh 0.67.1 (dont une session de plus d'une heure), mémoire et CPU.
10. Compte Microsoft ou Entra ID, si l'utilisateur peut en essayer un (E-2).

## 8. Ce qui n'est pas dans Git

- L'exe et les archives : artefacts GitHub, à durée limitée.
- Le dossier temporaire de l'ancienne session : caches de compilation, Rust 1.101, Wine, zsh extrait, copies de travail et scripts des relecteurs, captures. Tout se refait ; l'essentiel est en annexe C. Un script de 42 scénarios bash (modes emacs et vi) n'est pas repris : ses résultats sont dans `REPRISE.md`.
- `_sandbox/` à la racine : fichiers de test jetables, dont des clés SSH de test ; ignoré par Git, à ne jamais commiter.
- Les rapports complets des relecteurs : seules leurs synthèses sont dans `REPRISE.md`.
- La description de la PR n° 32 est à jour jusqu'à `64cb448`, sur GitHub.

Ce fichier est sur la branche de la PR : il entrerait donc dans `main` à la fusion. Demander à l'utilisateur s'il faut le retirer avant (aucune suppression sans son accord).

## 9. Commandes utiles

- `gh api` (REST) seulement ; `gh pr` et GraphQL sont refusés dans l'environnement cloud.
- CI d'un commit : `gh api "repos/yoko-9418/sentier/actions/runs?head_sha=<sha>"`. Un nouveau push annule la CI en cours.
- Essai à blanc : `gh api -X POST repos/yoko-9418/sentier/actions/workflows/release.yml/dispatches -f ref=claude/fervent-darwin-apodiu`, puis vérifier le `head_sha` du run : lancé juste après un push, il peut partir du commit précédent.
- Le contenu des artefacts ne se télécharge pas depuis le conteneur (hôte refusé) : lire les empreintes dans le journal du job « empreintes et contrôle ».
- Linux : `cargo test --locked -p sshclient-core -p sshclient-engine`. L'application ne compile pas sous Linux ; essai indicatif avec `--target x86_64-pc-windows-gnu` (mingw) et Wine. Trois échecs y sont propres à Wine et réussissent dans la CI : `agent_pipe_owner`, `sshclient_app` (`v6_font_paths_outside_folders_refused`), `ui_state_v7`. Les bancs qui collent partagent le presse-papiers : les lancer un par un en cas d'échec.
- Clippy : la CI utilise le dernier Rust stable (1.101), parfois plus strict que celui du conteneur.
- Tout changement de `Cargo.lock` impose de mettre à jour `THIRD-PARTY-NOTICES.txt` (empreinte ; test `third_party_notices`).

## Annexe A. PROMPT 7.1.5, texte intégral

~~~markdown
# PROMPT 7.1.5 — Sentier (à coller dans Claude Code)

Tu travailles sur le dépôt Sentier (client SSH/SFTP en Rust, GPL-3.0). Ce prompt est autonome. Objectif : la version 7.1.5 sort une première partie de la logique hors de l'interface Slint, dans une nouvelle caisse `sshclient-engine` (dossier `engine/`), SANS AUCUN CHANGEMENT VISIBLE. Elle prépare un futur mode TUI. Seules les étapes 1 à 5 ci-dessous sont au programme.

## 0. Règles (priorité absolue)

1. Lis d'abord CLAUDE.md et REPRISE.md en entier. Respecte-les.
2. `git fetch --prune`, pars de `main` à jour (au moins 75b70e0, PR #31 fusionnée). Crée une branche `claude/…`. Si une autre branche ou PR 7.1.5 existe, demande-moi.
3. Un commit par étape, chacun annulable seul. Correctifs dans des commits séparés, rattachés à leur étape. Une seule PR, ouverte seulement avec mon accord.
4. Code léger et robuste. Aucune nouvelle dépendance EXTERNE (sinon AskUserQuestion avec justification). `unsafe` uniquement dans `platform` ; `core` et `engine` en `forbid(unsafe_code)`. Pas de unwrap/expect/panic/indexation hors tests. Entrées non fiables bornées (core/src/limits.rs), avec tests négatifs.
5. Aucun secret ni information personnelle, nulle part. Jamais le vrai `~/.ssh` ni le vrai agent ssh dans les tests.
6. Après chaque changement : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked`. Pour Windows, seule la CI fait foi ; n'écris jamais « testé » sans l'avoir vu.
7. Ne jamais affaiblir ni retirer un test. Les tests déplacés restent identiques dans leurs vérifications.
8. Aucune release, aucun tag, aucune publication, aucune suppression sans mon accord explicite. Préviens-moi avant toute action irréversible.
9. Relis ton code en entier avant chaque commit ; réécris si besoin. Réponds en français.
10. Ne change aucun format écrit (`meta.json`, réglages, sauvegardes) ni aucun nom existant (`SshClient` compris). Des fichiers écrits par la 7.1.4 doivent se relire à l'identique, et inversement.
11. Aucun changement visible. Si je te demande une correction ou un ajout en cours de route : commit séparé, et il entre dans le périmètre des relectures indépendantes. Si une étape ne peut pas rester invisible, arrête-toi et demande avec AskUserQuestion.
12. Hors périmètre : état des onglets et des connexions dans `engine`, port « Ui », aiguillage des commandes déplacé, TUI, application sous Linux (7.1.6), interface Volets, IA.

## Étape 1 : tests de caractérisation (aucun code déplacé)

Fige le comportement actuel AVANT tout déplacement. Privilégie des tests exécutables sous Linux ; quand le code n'est compilable que sous Windows, écris-les pour la CI Windows et dis-le.
- Chaque `Command`, `AppCmd`, identifiant de menu et `Shortcut` → action attendue (table exhaustive).
- Refus des raccourcis sous un dialogue et quand l'application est verrouillée.
- `map_key` et `Combo::from_slint` : table exhaustive (flèches, F1-F12, Inser, Ctrl droit seul, AltGr, Ctrl+V, Ctrl+Maj+V, Maj+Inser).
- Collage : `literal_armed` → `paste_plan` → confirmation.
- Verrouillage : liste exhaustive des contenus vidés.
- Connexions : réouverture ailleurs, connexions pleines, vue en attente.

## Étape 2 : type de touche neutre

Dans `core::shortcuts`, un type de touche indépendant de Slint (touche + modificateurs). La traduction depuis l'encodage Slint (codes privés U+F700…) se fait en un seul endroit, côté `app` ou à la frontière. Les octets envoyés au serveur doivent être STRICTEMENT identiques : test d'équivalence exhaustif avant/après. Ne rouvre pas les failles corrigées (Ctrl droit et Ctrl+V, AltGr, ^V jamais envoyé par le raccourci de collage).

## Étape 3 : liste unique des commandes utilisateur

Un enum `UserCommand` unique, avec des tables pures et testées depuis `Command`, `AppCmd`, les identifiants de menu et `Shortcut`. `app` GARDE l'exécution et les garde-fous (`can_run_background`, `modal_open`, verrouillage) : aucun chemin ne doit les contourner.

## Étape 4 : caisse `engine` et réglages

1. Crée `engine/` (`sshclient-engine`), membre de l'espace de travail, dépendant de `core`, jamais de Slint ni de `app`.
2. Ajoute-la à la CI Linux x64 et ARM64 (fmt, clippy, test) et au job Rust minimal, sans renommer les jobs existants. Ajoute une vérification CI avec `cargo tree` : aucune caisse `slint*` dans le graphe de `engine`.
3. Déplace à l'identique `settings.rs`, `prefs_tabs.rs` et `stored_formats.rs`. Si un fichier dépend de Slint, de `app/i18n` ou de Windows, ne force pas : signale-le et demande.

## Étape 5 : terminal

Déplace `term/emu.rs`, `term/palette.rs`, `term/input.rs` et `term/session.rs` dans `engine`. `render.rs`, `view.rs`, `font.rs`, `fontlist.rs` et `zoom.rs` restent dans `app`. La notification vers l'interface passe par un rappel simple, sans type Slint. Vérifie les notices tierces et `cargo deny`.

## Fin : audit obligatoire, mesures, version

Tout constat Critique, Élevé, Moyen ou Faible bloque la release ; seuls les Info sont consignés.
1. Fige le code. `cargo audit` et `cargo deny` (bases à jour), avis GitHub de russh et russh-sftp.
2. Deux relectures indépendantes en lecture seule par des sous-agents, APRÈS le dernier changement de code, sur : tout le diff de la 7.1.5 ET les correctifs 4 à 7 de la 7.1.4 (e415c4c, 901e613..bb5b80e), qui n'ont eu qu'une relecture.
3. Vérifie chaque constat, corrige tout ce qui n'est pas Info, fais ré-auditer. Consigne dans REPRISE : commit audité, outils, constats, corrections, ce qui n'est PAS couvert.
4. Mesures : taille des exe (référence 7.1.4 : x64 35 953 664 o, ARM64 31 744 000 o) ; mémoire et CPU avec le protocole de REPRISE section 10. Si impossible chez toi : « non mesuré », et donne-moi le protocole à exécuter. N'invente aucun chiffre.
5. Version 7.1.5 partout (Cargo.toml/lock, release.yml `VERSION` et branche, `.github/release-notes/v7.1.5.md`, README). REPRISE à jour (dont la nouvelle caisse et les étapes 6-7 à replanifier) ; CLAUDE.md : règle « aucun type Slint dans core ni engine ».
6. CI verte au moins 3 fois de suite. Release : essai à blanc seulement, aucun brouillon ni publication sans mon accord.
7. Dis-moi quoi tester à la main (réglages conservés, saisie au clavier dont AltGr et touches de fonction, collage, palette, menus, raccourcis, verrouillage, vim et top dans le terminal) et attends mon retour.
8. Nettoyage : un seul, tout à la fin, jamais au début. Liste ce que tu proposes de supprimer et demande-moi avec AskUserQuestion.
9. Bilan final court : fait, non fait, non vérifié, restant.
~~~

## Annexe B. Correctif « Mot de passe Windows », texte intégral

~~~markdown
# Correctif à ajouter à la 7.1.5 : « Mot de passe Windows » (Sentier)

Autonome. Dépôt Sentier (client SSH/SFTP en Rust). Lis CLAUDE.md et REPRISE.md. Travaille sur la branche de la 7.1.5 (si elle n'existe pas, ou si la 7.1.5 est déjà fusionnée, demande-moi). Cette correction est une exception autorisée à la règle « aucun changement visible ».

## Symptôme (7.1.4, sur mon PC)

L'écran de verrouillage n'affiche pas « Réessayer Hello ». [Mot de passe Windows] ouvre la boîte Windows qui propose une authentification Hello, puis Sentier affiche « Vérification du mot de passe impossible : lecture des identifiants impossible ». Chaque nouvel essai échoue pareil : je suis bloqué hors du coffre.

## Cause probable (à confirmer, non reproduite)

`platform/src/auth.rs`, `windows_password` : `CredUIPromptForWindowsCredentialsW` avec `CREDUIWIN_ENUMERATE_CURRENT_USER` propose les fournisseurs PIN, visage et empreinte. La documentation Microsoft indique que les identifiants Hello arrivent dans un tampon de type carte à puce, que `CredUnPackAuthenticationBufferW` + `LogonUserW` ne savent pas traiter.

## À faire

1. Confirme la cause dans la documentation Microsoft avant de coder.
2. La boîte doit demander un nom et un mot de passe, jamais Hello (piste : `CREDUIWIN_GENERIC`). Vérifie la compatibilité des drapeaux (dont `CRED_PACK_PROTECTED_CREDENTIALS`), ne la suppose pas. Pré-remplis le compte courant si c'est simple.
3. Garde les garanties actuelles : même utilisateur vérifié (SID), compte vide (7.1.2), compte de domaine jamais essayé à vide, 3 échecs → sortie, mot de passe et tampons effacés (`zeroize`) dans TOUS les chemins, rien de journalisé.
4. Cas à prendre en compte : compte local, compte Microsoft (nom = adresse e-mail), compte de domaine, annulation.
5. Si une réponse illisible arrive quand même : message clair qui dit quoi faire (saisir le mot de passe), sans compter d'échec.
6. Ce chemin sert aussi au dialogue de repli à la connexion : vérifie les deux.
7. Cherche pourquoi Hello est jugé indisponible sur cet écran et dis-le-moi. Ne change pas ce comportement sans mon accord.

## Règles

- Un commit séparé, annulable seul. Code léger, aucune nouvelle dépendance, `unsafe` seulement dans `platform`, chaque bloc justifié. Pas de unwrap/expect/panic hors tests.
- Tests pour la partie pure ; dis clairement ce qui n'est pas testable en CI.
- Ce commit entre dans les deux relectures indépendantes de la 7.1.5 et dans son audit.
- Relis tout avant de committer. `cargo fmt`, `clippy -D warnings`, `cargo test --locked`.
- Ajoute à ma liste de tests à la main : mot de passe correct, mauvais mot de passe, annulation, démarrage et reverrouillage, connexion avec passphrase stockée.
- Aucune release ni publication sans mon accord. Nettoyage : uniquement celui de la fin de la 7.1.5, après m'avoir demandé quoi supprimer.
- Réponds en français.
~~~

## Annexe C. Simulateur Ctrl+A, Ctrl+X, Ctrl+V face à un vrai shell

Outil de vérification, hors du produit. Il relie un vrai bash au vrai `Emulator`, avec les mêmes règles que `tabs.rs`, et a servi à reproduire puis à vérifier le correctif de `64cb448`. À placer dans un dossier temporaire `$S`, jamais dans le dépôt.

`$S/sim/Cargo.toml` (copier le `Cargo.lock` du dépôt à côté ; adapter le chemin) :

~~~toml
[package]
name="sim"
version="0.0.0"
edition="2021"
[dependencies]
sshclient-engine={path="/home/user/Sentier/engine"}
[workspace]
~~~

`$S/sim/src/main.rs` :

~~~rust
// Memes regles que tabs.rs (term_command, send_input). Une commande par ligne.
use std::io::{BufRead, Write};
use sshclient_engine::term::emu::{Emulator, GridSize};
fn hex(s:&str)->Vec<u8>{(0..s.len()/2).map(|i|u8::from_str_radix(&s[2*i..2*i+2],16).unwrap()).collect()}
fn out(b:&[u8])->String{b.iter().map(|b|format!("{b:02x}")).collect()}
fn main(){
  let a:Vec<u16>=std::env::args().skip(1).map(|x|x.parse().unwrap()).collect();
  let mut e=Emulator::with_defaults(GridSize{cols:a[0],rows:a[1]}); let mut armed=false;
  for l in std::io::stdin().lock().lines(){ let l=l.unwrap(); let (c,x)=l.split_once(' ').unwrap();
    let r=match c{
      "O"=>{e.feed(&hex(x));String::new()}
      "I"=>{let b=hex(x);e.scroll_to_bottom();e.clear_selection();e.note_input(&b);armed=x=="1"||matches!(b.last(),Some(0x18|0x1b|0x16|0x11|0x1d));String::new()}
      "A"=>{if e.select_command(){"C".into()}else{e.select_all();"T".into()}}
      "X"=>{if e.selection_text().is_none()&&!armed{e.select_highlighted();} match e.selection_text(){None=>"RIEN".into(),Some(t)=>match e.cut_keys(armed){Some(k)=>format!("COUPE {} {}",out(t.as_bytes()),out(&k)),None=>{e.clear_selection();format!("COPIE {}",out(t.as_bytes()))}}}},
      "G"=>{e.selection_text().map(|t|out(t.as_bytes())).unwrap_or_default()}
      _=>panic!()};
    println!("{r}");std::io::stdout().flush().unwrap();}
}
~~~

Construire, puis copier l'exécutable en `$S/simbin`. `$S/seq.py`, à lancer avec `S=<dossier> python3 -I seq.py` :

~~~python
import os,pty,time,select,subprocess,struct,fcntl,termios,sys
from concurrent.futures import ThreadPoolExecutor
S=os.environ['S']+'/'
def run(a):
    name,keys,cols,rows,shell=a; out=['== '+name]
    pid,fd=pty.fork()
    if pid==0:
        os.environ.update(TERM='xterm-256color',PS1='u@h:~ $ ',HISTFILE='/dev/null',LANG='C.UTF-8',INPUTRC='/dev/null')
        os.execvp(shell[0],shell)
    fcntl.ioctl(fd,termios.TIOCSWINSZ,struct.pack('HHHH',rows,cols,0,0))
    p=subprocess.Popen([S+'simbin',str(cols),str(rows)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
    def ask(c,x='-'): p.stdin.write(c+' '+x+'\n'); p.stdin.flush(); return p.stdout.readline().strip()
    def rd(t=.3):
        end=time.time()+t; b=b''
        while time.time()<end:
            if select.select([fd],[],[],.05)[0]:
                try: d=os.read(fd,65536)
                except OSError: break
                b+=d; ask('O',d.hex()); end=max(end,time.time()+.12)
        return b
    def send(b): ask('I',b.hex()); os.write(fd,b); return rd()
    rd(1.0); clip=b''
    for k in keys:
        if k=='A':
            r=ask('A'); t=bytes.fromhex(ask('G')).decode(); out.append('  Ctrl+A : %s %r'%({'C':'commande','T':'TOUT'}[r],t[:20]+'..'+t[-12:]))
        elif k=='X':
            r=ask('X').split()
            if r[0]=='RIEN': e=send(b'\x18'); out.append('  Ctrl+X : RIEN de selectionne -> ^X au serveur, echo %r'%e[-50:])
            elif r[0]=='COUPE': clip=bytes.fromhex(r[1]); e=send(bytes.fromhex(r[2])); g=ask('A'); left=bytes.fromhex(ask('G')).decode(); out.append('  Ctrl+X : coupe %d car. ; reste %r'%(len(clip),(left if g=='C' else ''))); ask('I','')
            else: clip=bytes.fromhex(r[1]); out.append('  Ctrl+X : COPIE seulement (%d)'%len(clip))
        elif k=='V': e=send(b'\x1b[200~'+clip.replace(b'\r\n',b'\r').replace(b'\n',b'\r')+b'\x1b[201~'); out.append('  Ctrl+V : colle %d, inverse=%s'%(len(clip),b'\x1b[7m' in e))
        elif k[:2]=='P:': clip=k[2:].encode(); e=send(b'\x1b[200~'+clip+b'\x1b[201~'); out.append('  colle %r'%k[2:])
        else: e=send(k.encode()); out.append('  tape %r -> %r'%(k[:20],e[-60:]))
    os.close(fd); p.kill(); return '\n'.join(out)
B=['bash','--norc','--noprofile']; T='ls -l '+'x'*140
J=[('collage repete',[T,'A','X','V','X','V','X','V','A','X'],58,16,B),
   ('tape puis colle',['abc','A','X','echo un ','V','X','V','X','A','X'],58,16,B),
   ('tabulation',['echo ABCDEF ','P:a\tb\tc','X','A','X'],58,16,B),
   ('colle puis tape',['abc','A','X','V','d','X','A','X'],58,16,B)]
if __name__=='__main__':
    with ThreadPoolExecutor(4) as ex:
        for r in ex.map(run,J): print(r)
~~~
