# Mission : SshClient V2 (évolution de la V1 terminée)

Tu travailles en totale autonomie sur le dépôt `SshClient` (Rust, Slint, russh, alacritty_terminal), V1 terminée. Aucune question : en cas de doute, prends l'option la plus simple et la plus sûre, et note-la dans `REPRISE.md` (section 4) et dans le rapport final.

Priorités, ordre strict ; en cas de conflit l'ordre prévaut :
1. Robustesse et sécurité.
2. RAM et CPU minimaux (CPU ≈ 0 % au repos, aucun minuteur répétitif).
3. Fonctionnalités.
4. Taille de l'exe (aucune optimisation dédiée).

`CLAUDE.md` et `REPRISE.md` s'appliquent à tout ce document : lis-les EN ENTIER en premier. Ce document ne les affaiblit pas. Seule exception explicite : l'installation de `cargo-audit` et `cargo-deny` à l'étape B (voir B1).

## Méthode

- Commence tout de suite, sans plan long. Étapes A à I dans l'ordre. Après CHAQUE étape : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked` verts, `REPRISE.md` à jour (sections 2, 5, 6 si concernées + une entrée au journal), puis un commit git local dont le message commence par `Étape X :`. Termine l'étape par la ligne « Étape X terminée ».
- Réversibilité : à l'étape A, crée le tag git `v1-baseline`. Un commit par étape, jamais de réécriture d'historique. Retour arrière = `git revert` ou retour au tag.
- Une étape qui échoue après deux tentatives de correction : annule-la (`git restore`/revert), consigne-la dans `REPRISE.md` section 9 (symptôme, cause supposée) et passe à la suivante si elle n'en dépend pas ; sinon arrête-toi et rapporte.
- Écris les sources avec l'outil d'édition, jamais avec des heredocs bash (les `\` sont altérés). En Git Bash : `export PATH="$HOME/.cargo/bin:$PATH"` avant cargo.
- Pièges Slint déjà rencontrés (REPRISE.md section 9) : un callback ne peut pas s'appeler `row` ; pas de contraintes de largeur dépendantes de la largeur (boucle de mise en page, positionner en absolu) ; vérifie les interpolations `"\{x}"`.
- Toute entrée non fiable (fichier, réseau, presse-papiers, saisie) : bornes dans `core/src/limits.rs`, délais, erreurs propres, tests négatifs. Aucune arithmétique non vérifiée, aucun verrou tenu à travers un `.await`, échec fermé.
- Les nouveaux fichiers de données utilisent `core::appfile` (écriture atomique, lecture bornée, quarantaine `.corrupt-<date>`). Aucun secret dans un message, un journal, une capture ou le presse-papiers ; secrets en `SecretString`/`SecretBytes`.
- Toute nouvelle dépendance : justifiée dans `REPRISE.md` section 7 (version, licence, raison), features minimales, vérifiée d'abord avec `cargo tree` (préfère ce qui est déjà dans `Cargo.lock`). Interdits : PuTTY, Pageant, `.ppk`, code WinSCP.
- Tests et mesures uniquement dans `.\_sandbox` (`--ssh-dir`, `--data`) et en boucle locale `127.0.0.1`. Jamais le vrai `%USERPROFILE%\.ssh\`, jamais le vrai ssh-agent, jamais un vrai serveur. Supprime `_sandbox` et les PNG à la fin.
- Interface en français via `@tr`. Thèmes clair et sombre pour tout nouvel élément. Aucun nouveau thread permanent ni minuteur répétitif : minuteurs monocoup uniquement, réarmés à l'échéance.

## Périmètre

Dans le périmètre : étape B (durcissement), puis les fonctions V2-F1 à V2-F6 ci-dessous (étapes C à H). Hors périmètre (ne PAS faire) : Wake-on-LAN, tunnels distants (`-R`), raccourcis globaux hors fenêtre, ProxyCommand, police de repli CJK, noms distants non UTF-8, reprise par fichier dans un job de dossier, optimisation de la taille de l'exe, glisser-déposer avec l'Explorateur, synchronisation, édition distante, FTP/WebDAV/S3/SCP, et tout ajout non listé.

## Bornes à ajouter à `limits.rs` (valeurs de départ, ajustables si un test le justifie, à consigner)

| Domaine | Borne |
|---|---|
| Fichiers JSON de V2 (meta, actions, raccourcis, tunnels) | ≤ 1 Mio chacun, entrées : 4096 (meta), 64 (actions), 128 (raccourcis), 16 (tunnels) |
| Noms (action, tunnel, groupe) | ≤ 64 caractères, sans contrôles ; tags ≤ 16 par session, ≤ 32 caractères |
| Commande d'action | ≤ 4096 octets ; sortie capturée ≤ 4 Kio ; délai 60 s (réglable 5–600) |
| Pastille de statut | délai TCP 3 s, 8 tests en parallèle, ≤ 500 hôtes |
| Tunnels | ≤ 64 connexions simultanées par tunnel ; négociation SOCKS ≤ 10 s et ≤ 600 octets |
| ProxyJump | ≤ 4 sauts, détection de boucle |
| Journal | ligne ≤ 512 octets, fichier ≤ 1 Mio + 1 copie `.1` |
| Sauvegarde chiffrée | fichier ≤ 8 Mio ; mot de passe 12 à 256 octets ; Argon2id : mémoire 8–64 Mio, itérations 1–6, parallélisme 1–4 |

## Étape A : préparation

1. Lis `CLAUDE.md`, `REPRISE.md`, `MESURES.md`. Vérifie `git status` propre (sinon : commit « Étape A : état initial » des seuls fichiers de suivi, sans toucher au code).
2. Tag `v1-baseline`. Lance fmt, clippy, `cargo test --locked` : la base doit être verte (161 réussis, 2 ignorés d'après REPRISE.md). Sinon, corrige ou rapporte avant d'aller plus loin.
3. Note dans `REPRISE.md` section 13 le début de la V2.

## Étape B : durcissement (anomalies de REPRISE.md section 9)

- **B1. Audit des dépendances.** `cargo install --locked cargo-audit cargo-deny` (seule installation globale autorisée, réversible par `cargo uninstall`), puis `cargo audit` et `cargo deny check licenses advisories` avec un `deny.toml` minimal (licences compatibles GPL-3.0-only). Avis de sécurité : mets à jour la dépendance concernée si une version corrigée existe (`cargo update -p <crate>` ciblé, jamais `cargo update` global), sinon consigne-le avec sa gravité. Consigne `ssh-key` en pré-version.
- **B2. Erreurs visibles (anomalie 2).** Une fonction dans `platform` affiche une boîte de message native (`MessageBoxW`, texte borné, sans secret) pour : arguments invalides, création de fenêtre impossible, échec d'enregistrement des réglages (une seule fois par session). Remplace les `eprintln!` correspondants. Quand un fichier d'application est mis en quarantaine (`.corrupt-<date>`), affiche aussi une ligne dans la barre d'état.
- **B3. Réglages enregistrés au fil de l'eau (anomalie 3).** Enregistre `settings.json` dans les 2 s qui suivent un changement (un seul minuteur monocoup réarmé, aucune boucle), en tâche bloquante, écriture atomique, sans doublon en vol. Conserve l'enregistrement à la fermeture.
- **B4. `testutil` (anomalie 5).** Conditionne `pub mod testutil;` à `cfg(any(test, feature = "testutil"))`, fais activer la feature par les `dev-dependencies`/exemples qui en ont besoin. Vérifie que l'exe release n'en contient aucune trace.
- **B5. `wt.exe` et `ssh.exe` (anomalie 6).** Résous `%SystemRoot%` à l'exécution ; lance `%SystemRoot%\System32\OpenSSH\ssh.exe` par chemin absolu, sans repli sur le PATH (s'il est absent : message clair). Pour `wt.exe`, utilise le chemin absolu `%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe` s'il existe, sinon message clair (aucune recherche dans le PATH). L'alias reste validé par `^[A-Za-z0-9._-]+$`, sans `-` initial.
- **B6. Interface de réglages (F5 « Partiel »).** Fenêtre « Réglages » (menu) : taille de police (8–48), scrollback (100–100 000), parallélisme des transferts (1–4). Application immédiate aux terminaux ouverts quand c'est possible, sinon « au prochain terminal ». Valeurs bornées côté UI ET à l'enregistrement. Test sur les bornes.
- **B7. Tests oubliés.** Compile et lance `platform::fake_auth::tests::modes` (`cargo test -p sshclient-platform --features dev-fake-auth`). Ajoute un test de fuzzing aléatoire borné sur les réponses du serveur SFTP de test (octets aléatoires injectés dans les paquets) : jamais de panique, jamais de blocage au-delà du délai, mémoire bornée. Ajoute le commentaire `SAFETY` manquant sur les blocs `unsafe` de `clipboard`, `replace`, `theme` (REPRISE.md section 3 : 61 blocs / 58 commentaires). Documente le choix « Hello occupé = refus » (anomalie 9) dans la section 4.
- **B8.** Corrige le nombre de tests dans `REPRISE.md` si nécessaire. Étape terminée quand les anomalies 1 à 9 sont corrigées ou consignées avec raison.

## Étape C : V2-F1 — groupes, tags, favoris, pastille de statut, exports

- `meta.json` dans `<data>` (jamais dans `ssh_config`, qui reste standard) : par alias, `favori` (bool), `groupe` (texte ou vide), `tags` (liste). Clé = alias exact. Entrées d'alias disparus ignorées à l'affichage et purgées à l'enregistrement. Renommer/supprimer une session met `meta.json` à jour dans la même opération.
- Liste des sessions : favoris en tête, sections par groupe repliables, filtre par tag dans la recherche existante, étoile et champs Groupe/Tags dans le formulaire de session.
- **Pastille de statut** : test de joignabilité TCP vers `HostName:Port` résolu (3 s, 8 en parallèle, ≤ 500 hôtes), à la demande (« Actualiser les statuts », F5 par défaut dans la liste) et à l'ouverture de la liste. Sessions à ProxyJump : « non testé » (gris). Actualisation périodique OPTIONNELLE, désactivée par défaut, intervalle ≥ 60 s, un seul minuteur monocoup ; jamais de test pendant que l'appli est verrouillée. Pastilles : joignable / injoignable / non testé / en cours, avec libellé accessible (pas seulement la couleur).
- **Exports** (menu « Exporter ») CSV et JSON de la liste : colonnes `alias, hostname, port, user, identityfile, groupe, tags, favori`. Aucune passphrase, aucun secret. CSV : RFC 4180, UTF-8 avec BOM, et neutralisation de l'injection de formules (valeur commençant par `=`, `+`, `-`, `@`, tabulation ou retour chariot préfixée d'une apostrophe). Écriture atomique, confirmation avant écrasement.
- Tests : `meta.json` corrompu/hostile/énorme ; synchronisation avec renommage/suppression ; valeurs piégées (`=cmd`, `+1`, `-x`, `@a`, guillemets, retours ligne, `;`) dans groupe/tags/alias ; JSON valide ; aucune passphrase dans la sortie.

## Étape D : V2-F2 — verrouillage manuel et automatique, journal local

- **Verrouiller maintenant** (bouton + raccourci assignable) et **verrouillage automatique** après inactivité (réglage 0 = désactivé, 1–240 min ; défaut 10). Réutilise `access::LockScreen` et l'écran de verrouillage existants. Verrouillé : coffre verrouillé (état déchiffré effacé), vues masquées derrière l'écran de verrouillage, saisies, actions, raccourcis et pastilles suspendus. Les connexions et transferts en cours continuent ; l'état d'un terminal est conservé et seule sa vue est masquée. Déverrouillage : Hello puis mot de passe Windows, mêmes règles que l'ouverture (3 échecs max).
- Inactivité : horodate de dernière entrée utilisateur sur le thread UI, UN minuteur monocoup réglé à l'échéance, réarmé pour le temps restant s'il y a eu activité. Aucune interrogation périodique.
- **Journal** `<data>\journal.log` : une ligne par événement (horodatage local, type, alias, résultat) pour connexion, déconnexion, clé d'hôte acceptée/refusée, verrouillage/déverrouillage (succès/échec), action (nom + code retour), tunnel (démarrage/arrêt), sauvegarde exportée/importée. JAMAIS de commande, passphrase, mot de passe ni contenu de terminal. Caractères de contrôle et sauts de ligne neutralisés (anti-injection de journal), ligne ≤ 512 octets, rotation à 1 Mio avec une copie. Écriture par une tâche tokio via file bornée (si pleine, l'événement est perdu mais compté), aucun minuteur. Fenêtre « Journal » en lecture seule (≤ 500 dernières lignes, hors thread UI).
- Tests (automates de `core`, faux `Authenticator`) : verrouillage manuel, auto, échéance reportée par une activité, déverrouillage ok/refus/3 échecs, coffre effacé, minuteur monocoup (nombre de minuteurs armés stable au repos, comme dans le banc existant) ; journal : neutralisation, troncature, rotation, file pleine, aucun secret (recherche des valeurs de test dans le fichier).

## Étape E : V2-F3 — actions (commandes en un clic) et raccourcis clavier

### Actions
- `actions.json` : `{ id, nom, type ("distante"|"locale"), session (alias, si distante), commande, delai_s, confirmer (bool, vrai par défaut), raccourci }`. Créées par l'utilisateur uniquement, toujours **silencieuses** : résultat dans la barre d'état (code de retour + première ligne de sortie nettoyée, ≤ 200 caractères) ; détails nettoyés ≤ 4 Kio via un clic sur le message. Pas de mode « onglet visible ».
- **Distante** : canal `exec` russh sur la connexion partagée de la session si elle est ouverte ; sinon connexion à usage unique (authentification complète, `known_hosts` et dialogue TOFU compris) fermée après l'action. Mêmes règles que la V1 (F3 et F4) : vérification Hello/mot de passe Windows à chaque usage d'une passphrase stockée, 3 échecs max. Délai global, annulation possible, sortie bornée. JAMAIS de mot de passe sudo stocké ni demandé : texte d'aide « sudo doit être autorisé sans mot de passe via sudoers pour cette seule commande ».
- **Locale** : exécutable + arguments (champs séparés), lancée sans shell (`CreateProcessW` via `std::process::Command`, fenêtre cachée, tuée au délai), aucune sortie interprétée au-delà du code de retour. Un shell n'est invoqué que si l'utilisateur renseigne explicitement `powershell.exe`/`cmd.exe` comme exécutable.
- Confirmation avant exécution quand `confirmer` est vrai ; toute nouvelle action la reçoit activée.
- UI : barre d'actions rapides en bas de la vue principale (un bouton par action, raccourci en info-bulle, désactivé si la session est introuvable, masquée quand verrouillé), bouton « ＋ » (création directe), clic droit sur un bouton : Modifier / Dupliquer / Supprimer ; fenêtre « Actions » thémée (liste + formulaire + Tester). Menu « Outils » : « Gérer les actions… », « Raccourcis clavier… ».

### Raccourcis (fenêtre seulement, cartographie libre)
- Assignables à toute action et aux commandes internes : « Verrouiller maintenant », « Actualiser les statuts » (défaut F5), « Nouvelle session », « Connecter » et « Ouvrir SFTP » (session sélectionnée). Stockés dans `raccourcis.json` (actions : dans `actions.json`). Aucun raccourci global (pas de `RegisterHotKey` pour déclencher).
- Représentation = (modificateurs, touche) en texte canonique `Ctrl+Alt+Maj+Win+<Touche>` ; toute combinaison valide est acceptable (au moins une touche non modificatrice). Champ de capture en lecture seule qui enregistre la combinaison, y compris Tab/Échap/Entrée, avec boutons Effacer / Annuler la capture ; claviers AZERTY (AltGr, touches mortes) gérés comme la V1 le fait.
- **Détection de conflits à chaque assignation**, avec explication : (1) autre action ou commande interne déjà assignée (proposer « Réaffecter ») ; (2) raccourci fixe de l'application (V1 : terminal, onglets, Fichiers) ; (3) combinaison qui produit un caractère saisi (touche seule, Maj+touche, Ctrl+Alt+touche = AltGr sur AZERTY) : avertissement « ne se déclenchera pas dans un terminal ou un champ de saisie », assignation possible avec « Utiliser quand même » ; (4) combinaison réservée par Windows ou par un autre programme, détectée par une sonde `RegisterHotKey` immédiatement désenregistrée (avertissement seulement, dans `platform`). Conflits revérifiés au chargement ; un raccourci conflictuel est laissé vide avec message.
- Règle de déclenchement : dans un terminal ou un champ de saisie, seules les combinaisons avec Ctrl ou une touche F (hors AltGr) se déclenchent, tout le reste va au distant ou au champ ; hors de ces contextes, toute combinaison assignée se déclenche. Ignoré quand verrouillé ou quand une boîte de dialogue modale est ouverte. Les raccourcis fixes de la V1 gardent la priorité.
- Tests : conversion texte ⇄ combinaison dans les deux sens (touche seule, F1–F24, Ctrl+Alt, Win) ; classification des conflits 1 à 4 ; priorité fixe/assigné ; règle de déclenchement ; sonde `RegisterHotKey` avec un vrai raccourci enregistré par le test sur une fenêtre cachée (combinaison improbable, désenregistrée dans un `finally`) ; actions : fichier corrompu/hostile, noms et commandes hors bornes, exécution distante contre le serveur de test (exec, code de retour, sortie énorme tronquée, délai, annulation), exécution locale avec un exécutable inoffensif (ex. `cmd /c exit 3`), confirmation, session introuvable.
- Étends le serveur SSH de test (`core/examples/test_server.rs` / `testutil`) pour gérer `exec` (commandes de test fixes) sans élargir sa surface au-delà de `127.0.0.1`.

## Étape F : V2-F4 — ProxyJump et tunnels

- **ProxyJump** : prise en charge de `ProxyJump` (liste séparée par virgules, `[user@]hôte[:port]` ou alias de `ssh_config`), ≤ 4 sauts, boucles refusées. Chaque saut : connexion complète (authentification, `known_hosts` vérifié, dialogue TOFU inclus), puis canal `direct-tcpip` vers le saut suivant ou la cible, sur lequel la session SSH suivante est ouverte (`connect_stream`). Budget de délai global par saut (30 s). La fermeture de la connexion cible ferme les sauts. `ProxyCommand` reste refusé avec « Ouvrir dans Windows Terminal ». Mets à jour la résolution (`resolve.rs`), l'avertissement « Détails » et `REPRISE.md` section 8.
- **Tunnels** (`tunnels.json`) : « Local » (`-L`) et « SOCKS » (`-D`) seulement. Champs : `id, nom, session, type, port_local, cible, port_cible`. Écoute sur `127.0.0.1` UNIQUEMENT ; ports 1–65535 ; cible `^[A-Za-z0-9._-]+$` ou IPv4 ; port local vérifié libre avant démarrage ; ≤ 16 tunnels. Démarrage manuel, jamais automatique. Chaque connexion locale ouvre un canal `direct-tcpip` sur la connexion de la session (ouverte au besoin, mêmes règles d'authentification que la V1, Hello compris), 64 connexions simultanées maximum, copie bidirectionnelle bornée sans tampon croissant, arrêt propre de tout à la fermeture, du tunnel ou de la connexion.
- **SOCKS5** minimal écrit dans `core` : sans authentification, commande CONNECT seule, adresses IPv4 ou nom de domaine, IPv6 refusé, négociation ≤ 10 s et ≤ 600 octets, toute autre commande refusée avec la réponse SOCKS adaptée. Aucune résolution DNS locale.
- UI : fenêtre « Tunnels » thémée (liste, état, Démarrer/Arrêter, ports effectivement écoutés, nombre de connexions), état en barre d'état. Journal : démarrage/arrêt.
- Tests : ProxyJump à 1, 2 sauts et 5 sauts (refusé), boucle, alias inconnu, clé d'hôte inconnue/changée à un saut, saut muet (délai), cible via saut avec shell et SFTP, fermeture en cascade ; tunnel local (écho TCP de test à travers `direct-tcpip`), SOCKS5 valide et octets aléatoires/tronqués/hostiles (jamais de panique ni de blocage), 64 connexions + 1 refusée, port occupé, arrêt avec connexions actives, écoute vérifiée sur `127.0.0.1` seulement, mémoire stable après 1 000 connexions ouvertes/fermées. Étends le serveur de test pour `direct-tcpip` vers `127.0.0.1` uniquement et lance-en deux en processus pour les sauts.

## Étape G : V2-F5 — clés SSH et gestion de `known_hosts`

### Génération et installation de clé
- Génération **ed25519** dans le processus (crate `ssh-key`, aucune dépendance à `ssh-keygen`), au format OpenSSH. Dialogue : nom de fichier (dans le dossier ssh, jamais d'écrasement, chemin validé), commentaire (nettoyé), passphrase optionnelle (saisie en champ masqué, confirmation, copiée dans un `SecretString`, KDF bcrypt standard). Clé privée écrite avec DACL limitée à l'utilisateur courant (via `platform`), `.pub` à côté, empreinte SHA256 affichée. Option : renseigner `IdentityFile` de la session et enregistrer la passphrase dans le coffre DPAPI (après vérification Hello).
- **Installation de la clé publique** sur le serveur, via une session déjà authentifiée (canal `exec`) : script `sh` fixe et idempotent (création de `~/.ssh` en 700, `authorized_keys` en 600, ajout seulement si la ligne est absente). La clé publique est insérée après validation stricte (`^ssh-ed25519 [A-Za-z0-9+/=]{1,200}( [A-Za-z0-9._@+-]{0,64})?$`, aucune citation ni saut de ligne ni `;`) et passée par un échappement testé ; jamais d'interpolation brute. Confirmation avant exécution, résultat dans la barre d'état et le journal.
- Tests : génération avec et sans passphrase (relue ensuite par le code de chargement existant et par `ssh-keygen -lf` si disponible dans l'environnement, sinon empreinte recalculée par `ssh-key`), refus d'écraser, `.pub` valide, DACL propre, `.pub` piégé (guillemet, retour ligne, `;`, `$(…)`) refusé, script d'installation attendu octet pour octet, idempotence contre le serveur de test (deux installations = une ligne), passphrase absente de tout fichier en clair.

### Gestion de `known_hosts`
- Fenêtre « Hôtes connus » : liste des entrées (hôte/motif, type, empreinte SHA256), rattachement aux alias de la liste (entrées en clair ET hachées `|1|` retrouvées par calcul HMAC), filtre. **Suppression** d'une entrée obsolète : confirmation, sauvegarde `.bak-*` (rotation 10 déjà existante), réécriture atomique qui préserve OCTET POUR OCTET toutes les autres lignes (CRLF/LF, commentaires, lignes invalides) ; lignes à marqueur (`@revoked`, `@cert-authority`) affichées mais non supprimables ; lignes à motifs multiples : on ne supprime que l'hôte choisi si la liste le permet, sinon la ligne entière après avertissement explicite.
- Tests : fichier d'exemple (clair, `[hôte]:port`, listes, hachées, commentaires, `@cert-authority`, CRLF et LF), liste, rattachement, empreintes, suppression qui préserve les autres lignes octet pour octet, sauvegarde et rotation, marqueurs protégés, fichier énorme/aléatoire/absent.

## Étape H : V2-F6 — sauvegarde chiffrée (export / import)

- Contenu : blocs `Host` gérés (texte), `meta.json`, `actions.json`, `raccourcis.json`, `tunnels.json`, `settings.json` (sans position de fenêtre), passphrases du coffre (déchiffrées DPAPI pour l'export, REPROTÉGÉES DPAPI à l'import). Les fichiers de clés privées ne sont PAS exportés : le dire dans le dialogue (« à copier à la main »).
- Accès : vérification Hello/mot de passe Windows (règles V1 F3) avant l'export et avant l'import.
- Mot de passe de sauvegarde : 12–256 octets, saisi deux fois à l'export, copié dans un `SecretString`. Dérivation **Argon2id** (par défaut 19 Mio, 2 itérations, parallélisme 1 ; mémoire transitoire, tout est libéré et effacé juste après) puis chiffrement authentifié (**ChaCha20-Poly1305**, nonce aléatoire unique, en-tête authentifié : magie, version, paramètres, sel). Dépendances : privilégie ce qui est déjà dans `Cargo.lock`, sinon `argon2` et `chacha20poly1305` (RustCrypto) avec features minimales, justifiées section 7. Aucune cryptographie maison.
- Import : lecture bornée (8 Mio), paramètres KDF validés AVANT toute dérivation (hors bornes = refus), mauvais mot de passe / octet modifié / fichier tronqué / version inconnue = même message générique. Aperçu des éléments, conflits par élément (ignorer / remplacer), toutes les valeurs repassent par les validateurs existants (alias, noms, commandes, raccourcis, chemins ; chemins `~` réexpansés vers le profil courant), actions importées toujours avec `confirmer` activé et signalées à l'utilisateur, écriture atomique avec sauvegarde de `config`. Aucun secret en clair dans un fichier temporaire.
- Tests : aller-retour ; mauvais mot de passe ; un octet modifié partout (en-tête et corps) ; fichier tronqué ; paramètres hors bornes ; trop gros ; version inconnue ; recherche binaire prouvant qu'aucune passphrase de test n'est en clair dans le fichier ; import avec conflits ; éléments invalides rejetés ; passphrases reprotégées DPAPI (vrai DPAPI dans le bac à sable) ; mot de passe trop court refusé ; mémoire privée revenue au niveau d'avant après une dérivation.

## Étape I : clôture

1. Rendu visuel : pour la vue principale remplie (barre d'actions, pastilles, groupes) et chaque nouvelle fenêtre (Réglages, Actions, Raccourcis, Tunnels, Hôtes connus, Journal, dialogues de clé et de sauvegarde), produis un PNG en clair et en sombre avec le banc headless existant, inspecte-les réellement (lisibilité, contraste, états désactivés, champ de capture), corrige, puis supprime les PNG.
2. Mesures (build `measure`, bac à sable, serveur de test) : mets à jour `MESURES.md` avec, en plus des scénarios V1 relancés : repos 30 s avec verrouillage automatique armé et pastilles affichées (CPU, minuteurs armés avant/après), tunnel actif sans trafic (CPU, mémoire), 1 000 connexions de tunnel ouvertes/fermées (mémoire stable), liste de 500 hôtes avec pastilles (mémoire, durée), dérivation Argon2id (pic de mémoire transitoire et retour). Cibles inchangées : CPU < 0,5 % au repos, mémoire privée au repos ≤ ~50 Mo. Si une cible est dépassée : un tour d'optimisation ciblé, sinon rapport.
3. Exe livré : `cargo build --release --locked` SANS feature ; recherche binaire de `SSHCLIENT_FAKE_AUTH`, `SSHCLIENT_AUTO*`, `fake_auth`, `_sandbox`, `testutil` (0 occurrence attendue) ; aucun `unsafe` hors `platform` ; aucun `unwrap/expect/panic!` hors tests ; `cargo audit` et `cargo deny` relancés.
4. `REPRISE.md` : réécris-le à partir du code (étiquettes `[testé]`/`[lu]`/`[non vérifié]`), sections 1 à 13 comme la V1, mets à jour : états des fonctions (garde F1 à F8 de la V1 et ajoute V2-F1 à V2-F6), architecture, limites (section 8), « À tester à la main » (section 11 : Hello et mot de passe réels, vrais serveurs, agent, ProxyJump réel, tunnel réel vers un vrai service, installation de clé sur un vrai serveur, AZERTY pour les raccourcis, DPI multi-écrans, import d'un vrai `secrets.json` de l'outil PowerShell), prochaines étapes, journal. `CLAUDE.md` : ajoute seulement les nouvelles contraintes permanentes (nouveaux fichiers de données, règles ProxyJump/tunnels/actions) en restant à 60 lignes ou moins.
5. Nettoyage : supprime `_sandbox` et les PNG. Dépôt propre, dernier commit `Étape I : clôture V2`.

## Rapport final (15 lignes maximum)

Étapes terminées / annulées, nombre de tests (avant → après), résultat de l'audit des dépendances, mesures RAM/CPU contre les cibles, taille de l'exe, anomalies restantes, choix pris à ta place (liste courte), et ce que l'utilisateur doit tester à la main.
