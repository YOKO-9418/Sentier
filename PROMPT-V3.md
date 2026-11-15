# Mission : SshClient V3 (sécurité d'abord, puis cinq outils)

Ce document est AUTONOME : tu n'as aucun autre contexte que ce fichier et le dépôt. Lancement prévu : session Claude Code vierge ouverte dans le dossier racine du dépôt `SshClient\` (celui qui contient `Cargo.toml`, `REPRISE.md`, `CLAUDE.md`), avec ce fichier à côté, et la phrase « Lis PROMPT-V3.md en entier puis exécute-le ».

Projet : client SSH + SFTP natif Windows 10/11 x64 en Rust (Slint, russh, alacritty_terminal), V2 terminée. L'utilisateur parle français et se tutoie : écris tes messages et rapports en français. Aucune question : en cas de doute, prends l'option la plus simple et la plus sûre, et note-la dans `REPRISE.md` (section 4) et dans le rapport final.

Priorités, ordre strict ; en cas de conflit l'ordre prévaut :
1. Robustesse et sécurité.
2. RAM et CPU minimaux (CPU ≈ 0 % au repos, aucun minuteur répétitif, aucun thread permanent ajouté).
3. Fonctionnalités.
4. Taille de l'exe (aucune optimisation dédiée).

`CLAUDE.md` et `REPRISE.md` s'appliquent à tout ce document : lis-les EN ENTIER en premier, ce document ne les affaiblit pas. Aucune installation globale autorisée (le contrôle des permissions refuse `cargo install` : ne le tente pas).

## Méthode

- Étapes A à H dans l'ordre. Après CHAQUE étape : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked` verts, `REPRISE.md` à jour (sections 2, 5, 6, 7, 9, 13 si concernées), un commit git local dont le message commence par `V3 Étape X :` (le préfixe `V3` le distingue des commits « Étape X » de la V2), puis la ligne « Étape X terminée ».
- **Reprise après interruption** (limite d'utilisation, contexte plein, fermeture) : au démarrage, lance `git log --oneline` ; si des commits `V3 Étape …` existent, la V3 est déjà en cours : relis `REPRISE.md` (journal, section 13), vérifie que `git status` est propre (sinon, regarde le diff et termine ou annule proprement l'étape inachevée), puis continue à l'étape suivante sans refaire celles déjà commitées. Pour que cette reprise soit possible, commit toujours à la fin de chaque étape et inscris l'avancement dans le journal de `REPRISE.md` AVANT de commencer l'étape suivante.
- Contexte limité : n'ouvre que les fichiers utiles à l'étape en cours, évite de relire un gros fichier en entier plusieurs fois, et confie la revue indépendante (B6) à un sous-agent pour ne pas saturer ton contexte.
- Réversibilité : à l'étape A, tag git `v2-final` (s'il existe déjà, ne le recrée pas). Un commit par étape, jamais de réécriture d'historique. Retour arrière = `git revert` ou retour au tag.
- Une étape qui échoue après deux tentatives : annule-la (`git restore`/revert), consigne-la dans `REPRISE.md` section 9 (symptôme, cause supposée) et passe à la suivante si elle n'en dépend pas ; sinon arrête-toi et rapporte.
- Sources écrites avec l'outil d'édition, jamais avec des heredocs bash. Git Bash : `export PATH="$HOME/.cargo/bin:$PATH"` avant cargo.
- Toute entrée non fiable : bornes dans `core/src/limits.rs`, délais, erreurs propres, tests négatifs. Aucune arithmétique non vérifiée, aucun verrou tenu à travers un `.await`, échec fermé. Données d'application via `core::appfile`. Aucun secret dans un message, un journal, une capture ou le presse-papiers.
- Toute nouvelle dépendance : justifiée dans `REPRISE.md` section 7, features minimales, d'abord `cargo tree`. Cette V3 ne devrait AJOUTER aucune crate (elle peut en retirer).
- Tests et mesures uniquement dans `.\_sandbox` et en boucle locale `127.0.0.1`. Jamais le vrai `%USERPROFILE%\.ssh\`, jamais le vrai agent. Supprime `_sandbox` et les PNG à la fin.
- Interface en français via `@tr`, thèmes clair et sombre. L'interface est traitée dans une autre version : n'ajoute ici que l'interface minimale de chaque fonction.

## Périmètre

Dans le périmètre : étape B (failles), puis C à G. Hors périmètre : tunnels `-R`, ProxyCommand, police de repli CJK, refonte de l'interface et des icônes, optimisation de la taille de l'exe, toute autre fonction.

## État connu des dépendances (audit `cargo audit` du 2026-11-15 sur le `Cargo.lock` V2, 652 crates)

- RUSTSEC-2023-0071 (`rsa` 0.10.0-rc.18, attaque Marvin, 5,9) : AUCUNE version corrigée n'existe (le « >= 0.10.0 » affiché par l'outil est trompeur ; l'avis RustSec précise que 0.9.10 et 0.10.0-rc.18 sont toutes deux touchées). Traité par B1 (retrait du support RSA : l'utilisateur a confirmé le 2026-11-15 que toutes ses clés, locales et serveurs, sont en ed25519).
- Non maintenus : `ttf-parser` 0.25.1 (via `fontdue`), `bincode` 2.0.1 (via `typed-index-collections`), `pin-utils` 0.1.1 (via `spin_on`), `zbus_names`, `zvariant`, `zvariant_derive` (D-Bus, probablement Linux seulement). Sans correctif disponible ; à consigner, pas à contourner.
- `ssh-key` 0.7.0-rc.11 : pré-version tirée par russh, consignée.

## Étape A : préparation

1. Vérifie l'environnement : le répertoire courant contient `Cargo.toml`, `REPRISE.md` et `CLAUDE.md` (sinon arrête-toi et rapporte : mauvais dossier) ; en Git Bash `export PATH="$HOME/.cargo/bin:$PATH"` puis `rustc -vV` doit annoncer l'hôte `x86_64-pc-windows-msvc` (une Rust GNU autonome est parfois en tête du PATH : c'est la toolchain rustup MSVC qui doit être utilisée). Lis `CLAUDE.md`, `REPRISE.md`, `MESURES.md`. `git status` propre (sinon commit « V3 Étape A : état initial » des seuls fichiers de suivi). Tag `v2-final`. Si `PROMPT-V3.md` n'est pas versionné, ajoute-le au même commit.
2. fmt, clippy, `cargo test --locked` verts (222 réussis, 3 ignorés attendus d'après `REPRISE.md` ; un autre décompte vérifié vert est acceptable, note-le). Sinon corrige ou rapporte avant d'aller plus loin.
3. Si `cargo audit` ou `cargo deny` sont installés sur la machine, lance-les (sans les installer) et compare au paragraphe ci-dessus ; sinon consigne « audit exécuté hors machine, voir PROMPT-V3.md ».

## Étape B : correction des failles

### B1. Retrait du support RSA (RUSTSEC-2023-0071)
- Retire la feature `rsa` de `russh` et de `ssh-key` dans `core/Cargo.toml` (et là où elle est activée), puis `cargo tree -i rsa --target x86_64-pc-windows-msvc`. Objectif : `rsa` absent du graphe Windows.
- Si russh ou ssh-key ne compilent pas sans RSA ou le tirent quand même : n'oblige rien (aucun patch de crate tierce), consigne-le (section 9) et ajoute l'avis à `[advisories] ignore` de `deny.toml` avec la raison (« RSA désactivé côté algorithmes, chemin de signature RSA inaccessible : à vérifier par test »).
- Le code refuse proprement une clé RSA (fichier IdentityFile ou clé par défaut) avec un message clair « clé RSA non prise en charge, utilise ed25519 (Outils > Générer une clé) » ; jamais de panique, jamais de repli silencieux. L'authentification n'annonce aucun algorithme RSA. Tests : fichier de clé RSA (fixture générée une fois avec `ssh-keygen -t rsa` dans le bac à sable, puis embarquée dans le test, car la génération RSA n'existera plus) refusé avec ce message ; connexion ed25519 inchangée.
- Mets à jour `REPRISE.md` (sections 4, 7, 8 : « RSA non pris en charge ») et `deny.toml`.

### B2. Paramètres de la sauvegarde chiffrée trop faibles
La dérivation Argon2id mesurée à 12 ms (19 Mio, 2 itérations) est rapide pour un fichier attaquable hors ligne contenant TOUTES les passphrases. Passe les valeurs par défaut de l'EXPORT à 64 Mio / 3 itérations / parallélisme 1 (borne max déjà 64 Mio, ne la dépasse pas) ; l'import continue d'accepter les anciens fichiers (paramètres lus dans l'en-tête, bornés avant dérivation). Cible : 150 à 600 ms, mesure-la ; si hors cible, ajuste les itérations dans les bornes. Le pic de mémoire est transitoire : mesure-le et vérifie le retour au niveau d'avant (test existant `argon2_memory_released_after_derivation`). Ajoute un test d'import d'un fichier à anciens paramètres (19/2). Mot de passe : garde 12 octets minimum et refuse en plus les mots de passe triviaux (tout identique, suite de chiffres, moins de 5 caractères distincts).

### B3. Chargement de DLL
Au tout début de `main` (avant toute création de fenêtre, Hello, CredUI), appelle `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` dans `platform` (nouveau bloc `unsafe` commenté `SAFETY`). Vérifie que l'application démarre, que le banc headless passe, que DPAPI, CredUI et l'API Hello se chargent encore (test platform existant où c'est possible) ; si une DLL légitime n'est plus trouvée, élargis au strict nécessaire (`LOAD_LIBRARY_SEARCH_APPLICATION_DIR` seulement si prouvé nécessaire) et consigne. Aucune DLL ne doit être cherchée dans le répertoire courant ou le PATH.

### B4. Durcissement du binaire
Avec `dumpbin /headers` ou l'équivalent disponible (sinon lecture PE par un petit test Rust), vérifie les drapeaux `DYNAMICBASE`, `HIGHENTROPYVA`, `NXCOMPAT`. Essaie `-C control-flow-guard` (via `.cargo/config.toml`, uniquement pour la cible MSVC) : garde-le seulement si tous les tests restent verts et si la mesure de repos (CPU, mémoire) ne bouge pas ; sinon retire-le et consigne. Consigne les drapeaux réels dans `REPRISE.md` section 5.

### B5. SOCKS5 : exposition locale
Tout compte ou processus local peut se connecter à `127.0.0.1:port` d'un tunnel. Pour les tunnels SOCKS : authentification nom d'utilisateur/mot de passe RFC 1929 (méthode 0x02), identifiants ALÉATOIRES générés à chaque démarrage (`getrandom`, 16 et 24 caractères alphanumériques), affichés dans la fenêtre « Tunnels » tant que le tunnel tourne (jamais copiés dans le presse-papiers, jamais écrits sur disque ni au journal, effacés à l'arrêt), comparaison en temps constant, 3 échecs par connexion puis fermeture. Champ `auth` de `tunnels.json` (défaut vrai quand absent) : case « Sans authentification » décochée par défaut, avec avertissement visible (Chrome ne gère pas l'authentification SOCKS5, Firefox oui). Pour les tunnels Local, ajoute un avertissement dans la fenêtre : « tout compte de cet ordinateur peut utiliser ce port ». Tests : SOCKS5 avec bonnes/mauvaises identifiants, méthode sans authentification refusée quand `auth` est vrai, octets hostiles, comparaison en temps constant (revue de code), identifiants absents du journal et du disque.

### B6. Revue de sécurité indépendante du code
Fais cette revue comme si tu ne connaissais pas le code (de préférence via un sous-agent qui n'a pas écrit le module), module par module, et corrige ce qui est clairement défectueux ; consigne le reste (section 9) :
- **Fichiers locaux Windows (SFTP, actions, sauvegarde, journal, `.part`)** : jonctions et points d'analyse (`reparse points`) jamais suivis à l'envoi récursif ni à la réception ; flux de données alternatifs (`nom:flux`) ; noms réservés (`CON`, `NUL`, `COM1`…, avec ou sans extension) ; points et espaces finaux ; noms 8.3 ; chemins longs `\\?\` ; collisions de casse entre deux noms distants (`A` et `a`) ; création des `.part` et des fichiers finaux avec `CREATE_NEW`/sans fenêtre de course (TOCTOU) entre test d'existence et création. Chaque point : un test s'il est testable, sinon une ligne de revue dans `REPRISE.md`.
- **Terminal** : aucune réponse du terminal ne doit réinjecter du contenu contrôlé par le distant dans la saisie (rapport de titre `CSI 21 t`, `DECRQSS`, réponses d'`ENQ`), hyperliens OSC 8 ignorés, OSC 52 toujours ignoré, titres nettoyés ; tests ajoutés dans `emu::tests`.
- **Parseurs** : `ssh_config`, `known_hosts`, SFTP, SOCKS5, sauvegarde, JSON d'application : revérifie `limits`, arithmétique sur entiers non fiables (`checked_*`), allocations dimensionnées par une valeur lue sur le réseau ou le disque.
- **Secrets** : recherche de tout `String`/`Vec<u8>` qui porte un secret et pourrait devenir `SecretString`/`SecretBytes` (hors limites connues de Slint et de russh) ; vérifie que `Debug`/`Display` ne peuvent pas afficher un secret.
- **Mises à jour** : `cargo update --dry-run` pour lister les versions de correctif disponibles ; applique seulement, une par une, des mises à jour de correctif (même version mineure) de `tokio`, `ring`, `russh`, `russh-sftp`, `slint` si les tests restent verts (`cargo update -p <crate> --precise <version>`), jamais de `cargo update` global.
- **Actions** : au chargement, compare `actions.json` à l'empreinte SHA-256 de la dernière écriture de l'application (conservée dans `settings.json`) ; si le fichier a été modifié en dehors de l'application, affiche un avertissement et force `confirmer = true` sur toutes les actions locales (liste des actions modifiées dans le message). Limite à consigner honnêtement : un programme malveillant du même compte utilisateur peut contourner ce garde-fou ; il détecte les modifications accidentelles ou faites par un autre outil, pas ce programme.

### B7. Clôture de l'étape
Réécris la section 9 de `REPRISE.md` : chaque faille, son état (corrigée `[testé]`/consignée), et ce qui reste (avertissements « non maintenu »). Mets à jour `deny.toml` (ignores motivés pour les avis sans correctif : `rsa` si toujours présent, `ttf-parser`, `bincode`, `pin-utils`, `zbus_*`), sans activer d'`allow` de licence supplémentaire.

## Étape C : « Hôtes connus » par session

Étends la fenêtre « Hôtes connus » aux `UserKnownHostsFile` : une liste déroulante de sources (le `known_hosts` du dossier ssh, plus chaque fichier distinct désigné par une session résolue, ≤ 16 fichiers, chemins validés comme les autres entrées) ; mêmes opérations (liste, rattachement aux alias, suppression sûre avec sauvegarde). Rien d'autre que des fichiers existants ou le fichier par défaut : jamais de création, jamais un chemin hors des cas résolus. Tests : fichier par session, absent, énorme, partagé entre plusieurs sessions, suppression qui préserve les autres lignes octet pour octet.

## Étape D : capture du raccourci dans le formulaire d'action

Remplace l'affichage seul par un champ de capture directement dans le formulaire d'action (même composant et mêmes règles que la fenêtre « Raccourcis clavier » : Effacer, Annuler la capture, détection de conflits 1 à 4, Réaffecter). Tests : le formulaire assigne et efface, conflit détecté, action dupliquée sans raccourci.

## Étape E : une erreur sur un fichier n'arrête plus le job d'un dossier

Dans un job de dossier, l'échec d'un fichier (droits, nom refusé, fichier verrouillé) n'interrompt plus le reste : le fichier est marqué en échec avec sa raison, le job continue, et le job se termine « Terminé avec N erreurs ». Liste des échecs ≤ 1000 entrées (au-delà : comptés seulement), visible dans la file, bouton « Relancer les échecs » (reprise de `.part` existante incluse). L'annulation d'un job interrompt tout ; une coupure réseau garde l'ancien comportement (arrêt, reprise possible). « Déplacer » ne supprime la source que si le job est entièrement réussi (règle actuelle conservée). Tests : dossier de 50 fichiers dont 3 refusés (serveur de test qui répond « permission denied »), résumé exact, relance des échecs, annulation, coupure, déplacement avec échec = source intacte, mémoire stable.

## Étape F : noms distants non UTF-8 (avec porte de décision)

Aujourd'hui un seul nom non UTF-8 fait échouer le listage du dossier (limite de `russh-sftp`). Objectif minimal : le listage réussit, l'entrée fautive est affichée en grisé avec le nom nettoyé (octets invalides remplacés par `\xNN`, longueur bornée) et marquée « nom non UTF-8 : opérations impossibles » ; aucune opération (renommer, supprimer, copier, propriétés) n'est proposée dessus. D'abord étudie le code de `russh-sftp`/`RawSftpSession` : si un décodage tolérant est réalisable avec un décodeur borné écrit dans `core` (limites de paquet inchangées, aucun patch de crate tierce, aucun `unsafe`), fais-le avec un test à serveur de test renvoyant un nom `0xFF 0xFE` ; sinon NE LE FAIS PAS, consigne la conclusion et la raison dans `REPRISE.md` (section 8) et passe à G. Porte : si l'implémentation augmente la surface d'attaque (décodeur de paquets maison non fuzzé), ajoute un test d'octets aléatoires borné comme pour SFTP.

## Étape G : glisser-déposer depuis l'Explorateur (envoi seulement)

Dépose de fichiers et dossiers depuis l'Explorateur Windows vers la vue Fichiers distante = envoi vers le dossier distant courant. N'écris aucun `unsafe` : le backend winit de Slint gère déjà OLE ; utilise le crochet `on_winit_window_event` existant (évènements `DroppedFile` / `HoveredFile`). Règles :
- Ignoré si l'application est verrouillée, si aucune vue Fichiers connectée n'est visible, ou si une boîte de dialogue modale est ouverte.
- Les évènements d'un même dépôt sont regroupés par UN minuteur monocoup (≈ 150 ms), jamais de minuteur répétitif ; au plus `MAX_DROP_ITEMS = 10 000` entrées, au-delà refusé avec message.
- Chaque chemin est validé (existe, fichier ou dossier ordinaire, ni point d'analyse ni lien, nom valide côté distant) ; les éléments refusés sont comptés et signalés.
- Confirmation obligatoire avant l'envoi : « Envoyer N éléments vers <dossier distant> sur <session> ? » ; puis file de transferts existante (conflits, reprise, erreurs par fichier de l'étape E).
- Aucun glisser-déposer SORTANT vers l'Explorateur (il exigerait des fichiers temporaires en clair) : consigne-le comme limite volontaire (section 8).
Tests : regroupement des évènements simulés, dépôt de 0/1/10 000/10 001 éléments, point d'analyse refusé, nom hostile refusé, application verrouillée, aucune file créée sans confirmation, un seul minuteur armé.

## Étape H : clôture

1. Rendu visuel : bancs headless existants étendus à ce qui change (formulaire d'action, fenêtre Tunnels avec identifiants SOCKS, file de transferts avec erreurs, fenêtre Hôtes connus à sources multiples, boîte de confirmation de dépôt) ; PNG clair et sombre inspectés réellement, corrigés, puis supprimés.
2. Mesures (build `measure`, bac à sable, serveur de test) : mets `MESURES.md` à jour : repos 30 s avec terminal connecté (CPU, mémoire, minuteurs), dérivation Argon2id 64 Mio (durée, pic, retour), tunnel SOCKS authentifié sans trafic et 1 000 connexions, job de dossier de 5 000 fichiers avec erreurs (mémoire), dépôt de 10 000 éléments (mémoire, durée). Cibles inchangées (CPU < 0,5 % au repos, mémoire privée au repos ≤ ~50 Mo). Hors cible : un tour d'optimisation ciblé, sinon rapport.
3. Exe livré : `cargo build --release --locked` sans feature ; recherche binaire de `SSHCLIENT_FAKE_AUTH`, `SSHCLIENT_AUTO*`, `fake_auth`, `_sandbox`, `testutil` (0 occurrence) ; aucun `unsafe` hors `platform` ; aucun `unwrap/expect/panic!` hors tests ; taille de l'exe (le retrait de RSA doit la réduire : consigne la valeur).
4. `REPRISE.md` réécrit à partir du code (étiquettes `[testé]`/`[lu]`/`[non vérifié]`) : sections 1 à 13, états V3, limites (RSA non pris en charge, SOCKS authentifié, noms non UTF-8, glisser-déposer entrant seulement), « À tester à la main » (Hello et mot de passe réels, vrai serveur, glisser-déposer depuis l'Explorateur, SOCKS avec Firefox, import d'une ancienne sauvegarde 19/2, démarrage sans DLL dans le PATH), journal. `CLAUDE.md` : ajoute seulement les nouvelles contraintes permanentes (RSA retiré, SOCKS authentifié par défaut, dépôt avec confirmation) et corrige la mention « sections 2 (état F1–F8) » en « (état F1–F8 et V2-F1 à V2-F6, V3) », 60 lignes maximum. Corrige aussi dans `REPRISE.md` section 7 le nombre de paquets du `Cargo.lock` (relis-le avec `cargo metadata` ou en comptant les `[[package]]` : 652 d'après l'audit du 2026-11-15) et indique que l'audit `cargo audit` a été exécuté hors machine à cette date avec le résultat de la section « État connu des dépendances ».
5. Nettoyage : supprime `_sandbox` et les PNG. Dépôt propre, dernier commit `V3 Étape H : clôture`.

## Rapport final (15 lignes maximum)

Étapes terminées / annulées ; failles corrigées / consignées (avec RUSTSEC) ; tests (avant → après) ; mesures RAM/CPU et Argon2id contre les cibles ; taille de l'exe (avant → après) ; choix pris à ta place ; ce que l'utilisateur doit tester à la main.
