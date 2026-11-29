# PROMPT V6 — Apparence : transparence/acrylique du terminal, jeux de couleurs, polices, zoom à la molette

Tu es Claude Code. Tu travailles seul sur le dépôt `SshClient\` (Windows 10/11 x64, Rust, branche `master`, tag de départ `v5-2-1-final`). Ce fichier est AUTONOME : lis-le en entier, puis exécute-le. Lis aussi `CLAUDE.md`, `REPRISE.md` (en entier, par morceaux si besoin) et `MESURES.md` : ils font foi pour tout ce qui n'est pas dit ici. Interlocuteur : l'utilisateur, qui tutoie. Réponds en français. N'écris JAMAIS le prénom de l'utilisateur (ni dans le code, ni dans les commits, ni dans les fichiers) : écris « l'utilisateur ».

## 0. Pourquoi

Avant la publication sur GitHub, l'utilisateur veut l'équivalent de ce que fait Windows Terminal, en restant léger :
1. **Transparence réglable du fond du terminal** : opacité (curseur) + matériau acrylique de Windows (flou DWM).
2. **Plusieurs jeux de couleurs** : les 16 jeux intégrés de Windows Terminal (CGA, Campbell, Campbell Powershell, Dark+, Dimidium, IBM 5153, One Half Dark, One Half Light, Ottosson, Solarized Dark, Solarized Light, Tango Dark, Tango Light, VSCode Dark Modern, VSCode Light Modern, Vintage) + le jeu actuel de Sentier (« Sentier »), qui reste le défaut.
3. **Polices** : celle fournie avec l'application, ou une police à chasse fixe déjà installée sur le PC (dossier `C:\Windows\Fonts` et polices par utilisateur).
4. **Zoom à la molette** très simple, désactivable dans les réglages.

Décisions déjà prises par l'utilisateur (ne les rediscute pas) : transparence sur le FOND DU TERMINAL SEULEMENT (onglets, panneaux, vue Fichiers, dialogues, boîtes de mot de passe et de clé d'hôte restent opaques ; le texte reste toujours opaque) ; zoom = **Ctrl+molette** par défaut, la molette seule continue de faire défiler l'historique, avec une option « molette seule = zoom » désactivée par défaut ; les palettes viennent du fichier `defaults.json` de Windows Terminal que l'utilisateur enregistre lui-même (aucun téléchargement hors crates). La réorganisation des Réglages en onglets et l'onglet Sécurité sont l'objet du prompt suivant (V6.1) : ici, tu ajoutes seulement une section « Apparence » dans les Réglages existants.

## 1. Contraintes (strictes)

1. Priorités : 1) robustesse et sécurité ; 2) RAM et CPU ; 3) fonctionnalités ; 4) taille de l'exe. Pile imposée : Slint 1.18.1 (`backend-winit` + `renderer-software`), russh, alacritty_terminal, fontdue, tokio. Tu ne changes PAS de moteur de rendu.
2. AUCUNE nouvelle dépendance de crate sans accord : si tu en crois une nécessaire, stoppe cette partie et demande à l'utilisateur. Dans `Cargo.lock`, ne fige jamais un seul paquet ; si un `cargo update` entraîne d'autres changements, relis `git diff Cargo.lock` et consigne-les.
3. Conventions de `CLAUDE.md` : pas de `unsafe` hors `platform` ; toute limite dans `core/src/limits.rs` avec test négatif ; pas de crate d'icônes ; AUCUN minuteur répétitif (repos N→N, banc `ui_headless`) ; icône de fenêtre via `platform::window_icon` ; textes via `@tr` / `display::tr` / `tr_fmt!` (fr et en) ; formats stockés ou exportés jamais traduits ; réglages d'affichage bornés (≤ 16 octets) ; `dev-fake-auth` JAMAIS dans l'exe livré ; tests dans `.\_sandbox` seulement, jamais le vrai `%USERPROFILE%\.ssh\` ni le vrai ssh-agent.
4. Défauts = comportement actuel : opacité 100 %, acrylique désactivé, jeu « Sentier », police intégrée, zoom Ctrl+molette activé. Un réglage absent, corrompu, hors bornes ou inconnu retombe sur son défaut, sans panique et sans message d'erreur bloquant.
5. Gates mesurées (comparées à `MESURES.md`) : CPU au repos ≈ 0 % (session ouverte et inactive), minuteurs inchangés, mémoire privée d'une session ouverte : base de `MESURES.md` + 2 Mo au plus, avec transparence activée comme sans. Au-delà : explique, optimise, ou demande à l'utilisateur. Chaque mesure est notée dans `MESURES.md`.
6. RÉVERSIBILITÉ : un commit par fonctionnalité aboutie (messages `V6 : …`), un tag `v6-final` à la fin ; le tag `v5-2-1-final` reste le retour arrière. Le spike (étape B) vit dans `_sandbox\spike-transparence\` hors du workspace du dépôt et ne modifie rien de suivi. Aucune opération destructrice hors celles approuvées à l'étape I (nettoyage final).
7. Git Bash : `export PATH="$HOME/.cargo/bin:$PATH"`. Tout vert avant chaque commit : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked`.
8. Reprise après coupure : l'utilisateur retape « Lis PROMPT-V6.md en entier puis exécute-le. » ; tu fais `git status`, `git log --oneline -10`, tu lis `NETTOYAGE-VALIDE.txt` s'il existe, tu repères les commits `V6 : …` et le tag `v6-final`, et tu reprends à l'étape suivante (si le tag existe, va à l'étape I).
9. AUCUNE suppression de fichier pendant le travail, et AUCUNE suppression sans validation explicite de l'utilisateur : un seul nettoyage, tout à la fin (étape I). Pas de réécriture d'historique git.
10. Niveau de preuve : marque chaque affirmation technique `[lu]` (source lue), `[testé]` (exécuté), `[non vérifié]`. Ne présente jamais une supposition comme un fait. Ne recopie JAMAIS de couleurs de mémoire.

## 2. Étape A — Base (lecture seule)

1. Vérifie : tag `v5-2-1-final`, arbre propre côté fichiers suivis, `cargo test --locked` vert (note le nombre de tests réussis/ignorés comme base), empreinte de `Cargo.lock`.
2. Inventaire des points d'accroche existants : où sont les couleurs du terminal (palette ANSI, fond, premier plan, curseur, sélection), la police et sa taille, le calcul de la grille (cellules, redimensionnement du PTY), la gestion de la molette, le module des réglages et son fichier, la fenêtre des Réglages, la création des fenêtres Slint et la fonction `platform` qui touche déjà à la fenêtre. Écris ce plan en 10 lignes dans le rapport de travail.
3. Mesure de base (session de test dans `_sandbox`, comme dans `MESURES.md`) : mémoire privée et CPU au repos, pour pouvoir comparer à la fin.

## 3. Étape B — Spike transparence (jetable) avec porte GO / NO-GO

Risque connu `[lu]` : le rendu logiciel de Slint passe par `softbuffer` 0.4.8 dont le backend Win32 copie le tampon par `BitBlt(SRCCOPY)` sans traitement du canal alpha ; sa documentation ne promet la transparence que pour X11. La transparence par pixel n'est donc PAS garantie : on la prouve avant d'écrire la fonctionnalité.

1. Crée un mini-programme jetable dans `_sandbox\spike-transparence\` (même Slint 1.18.1 et mêmes features ; copie `Cargo.lock` du dépôt pour figer les mêmes versions ; son propre `[workspace]` vide dans son `Cargo.toml` pour ne pas être membre du workspace du dépôt ; dossier cible séparé) : une fenêtre sans fond opaque, avec un rectangle de 50 % d'opacité et un texte opaque.
2. Teste, dans cet ordre, ce qui est possible sans nouvelle dépendance (cherche d'abord l'accès à la fenêtre `winit` via l'API publique de Slint ; préfère le ré-export de `winit` par Slint à une dépendance directe) :
   - T1 : fenêtre transparente à la création (`with_transparent(true)` ou équivalent Slint) + pixels à alpha < 255 ;
   - T2 : T1 + matériau système `BackdropType` de `winit` 0.30.13 (`set_system_backdrop` / `with_system_backdrop`, acrylique = `TransientWindow`) ;
   - T3 : bascule à chaud (activer/désactiver la transparence sur une fenêtre déjà ouverte).
3. Vérifie aussi `[testé]` : version minimale de Windows pour le matériau (lue à l'exécution, `RtlGetVersion` ou équivalent dans `platform`), comportement quand le matériau n'est pas pris en charge (pas de panique, retour d'erreur), coût CPU/RAM de la fenêtre transparente au repos.
4. VALIDATION VISUELLE : tu ne vois pas l'écran. Lance le spike, puis pose une question à l'utilisateur avec `AskUserQuestion` : « Vois-tu le fond translucide (T1), le flou acrylique (T2), la bascule à chaud (T3) ? ». Prends sa réponse comme preuve. Sans réponse : NO-GO provisoire, consigne-le et poursuis les étapes C à F sans transparence.
5. **GO** si T1 (au minimum) est confirmé : l'opacité réglable est livrée ; l'acrylique est livré seulement si T2 est confirmé (sinon l'interrupteur est masqué avec une explication). **NO-GO** si T1 échoue : n'implémente PAS la transparence, ne change PAS de moteur de rendu, ne contourne pas par une autre technique sans accord ; consigne les résultats dans `REPRISE.md`, signale-le en tête du rapport, et poursuis les étapes C à F (palettes, polices, zoom). L'utilisateur tranchera ensuite.
6. Le spike n'est jamais committé (sauf une courte note de résultats dans `REPRISE.md`). Il est listé pour le nettoyage de l'étape I.

## 4. Étape C — Jeux de couleurs

1. Source : le fichier `defaults.json` de Windows Terminal que l'utilisateur a enregistré dans le dossier du dépôt (cherche `defaults.json` ; sinon pose la question avec `AskUserQuestion` : « Où est `defaults.json` ? »). Sans fichier : n'invente aucune couleur, n'essaie pas de le télécharger, implémente seulement le jeu « Sentier » et signale-le.
2. Lis dans ce fichier la section des jeux de couleurs : les 16 jeux listés plus haut. Pour chacun, relève les 16 couleurs ANSI, `foreground`, `background`, `cursorColor` et `selectionBackground` (s'ils existent ; sinon dérive-les de façon documentée). Aucune couleur recopiée de mémoire.
3. Licence : lis la licence de Windows Terminal (MIT attendue `[non vérifié]`, vérifie le texte du dépôt `microsoft/terminal` si présent sur disque, sinon note « licence à vérifier » dans `REPRISE.md` sans télécharger). Ajoute l'attribution requise dans un fichier `NOTICE` (ou équivalent déjà présent) et mentionne-la dans `REPRISE.md`.
4. Fige les palettes dans une table `const` du crate `core` (pas de lecture de `defaults.json` à l'exécution ; ce fichier n'est ni livré ni embarqué). Test : 17 jeux, 16 couleurs chacun, aucune valeur hors plage, noms uniques, identifiants stables.
5. Réglage : identifiant court stable (≤ 16 octets, par exemple un code court en minuscules ; PAS le nom d'affichage, trop long pour certains). Identifiant inconnu = « Sentier ». Le nom affiché est traduit ou garde le nom d'origine (noms propres), au choix cohérent avec `display::tr`.
6. Les jeux clairs (One Half Light, Solarized Light, Tango Light, VSCode Light Modern) doivent rester lisibles : le curseur, la sélection et le texte du terminal suivent le jeu ; le reste de l'interface ne change pas.
7. Application immédiate à toutes les sessions ouvertes, sans reconnexion, sans reconstruire la grille ; un seul rafraîchissement.

## 5. Étape D — Polices

1. Liste des polices installées : lis le registre Windows (`HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts` et `HKCU\…\Fonts` pour les polices par utilisateur) plutôt que de balayer `C:\Windows\Fonts`. Résous les chemins relatifs vers `%WINDIR%\Fonts` et vers le dossier de polices de l'utilisateur. Gère les collections `.ttc` (`collection_index` de `fontdue` 0.9.5) et ignore les formats non pris en charge (`.fon`, bitmap). La liste est construite seulement à l'ouverture du sélecteur, plafonnée (constante dans `limits.rs`), triée, et libérée à la fermeture (aucun cache résident).
2. Seules les polices à CHASSE FIXE sont proposées : `fontdue` n'a pas d'indicateur « monospace », donc mesure les avances de glyphes sur un échantillon (`i`, `W`, `M`, `.`, `0`, espace) avec une tolérance ; une police non fixe est écartée avec un libellé clair.
3. Sécurité : une police est une entrée non fiable. Chemin canonicalisé, doit rester sous `%WINDIR%\Fonts` ou le dossier de polices utilisateur (pas de lien symbolique sortant, pas de `..`) ; taille de fichier plafonnée (`limits.rs` + test négatif) ; lecture et analyse hors du fil de l'interface, avec `catch_unwind` autour de l'analyse ; échec = retour à la police intégrée, sans panique, avec un message non bloquant. Une seule police chargée à la fois.
4. Réglage : nom de la famille choisie (borné) ; le moteur de rendu retrouve le fichier par la liste à l'ouverture de la session. Police introuvable au démarrage = police intégrée. Ne copie jamais une police système dans le dépôt ni dans l'exe (licences).
5. Mesure : mémoire avec la police intégrée vs une police système (note l'écart dans `MESURES.md`).

## 6. Étape E — Zoom à la molette

1. **Ctrl+molette** change la taille de police du terminal d'un pas fixe (borne basse et haute dans `limits.rs`, test négatif) ; **Ctrl+0** remet la taille par défaut. Une option « Zoom à la molette » (activée par défaut) coupe tout le zoom à la molette. Une option « Molette seule = zoom » (désactivée par défaut) fait zoomer sans Ctrl : quand elle est active, le défilement de l'historique se fait par la barre et Maj+PgPréc/PgSuiv ; dis-le clairement dans le texte du réglage.
2. Les applications en mode souris (vim, tmux) gardent la molette seule ; Ctrl+molette zoome toujours quand l'option est active.
3. Regroupe les événements (un seul recalcul de grille et un seul envoi de nouvelle taille au serveur par image affichée), sans minuteur répétitif. La taille choisie est enregistrée à la fermeture de la fenêtre ou à l'enregistrement des réglages, pas à chaque cran. Le zoom doit conserver la position de défilement et la sélection raisonnablement.
4. Tests : bornes, option désactivée = aucun effet, accumulation de crans dans une même image.

## 7. Étape F — Section « Apparence » dans les Réglages

Dans la fenêtre Réglages EXISTANTE, ajoute une section « Apparence » : curseur d'opacité (bornes dans `limits.rs`, pas de 5 %, minimum raisonnable pour que le texte reste lisible, valeur affichée), interrupteur acrylique (désactivé et expliqué si non pris en charge ou NO-GO), liste des jeux de couleurs avec aperçu, sélecteur de police, deux interrupteurs de zoom, bouton « Réinitialiser l'apparence ». Application en direct, textes fr/en, navigation clavier, état par défaut = comportement actuel. Ne réorganise pas le reste des Réglages (V6.1).

## 8. Étape G — Tests, audit, mesures

1. Tests unitaires : bornes et valeurs corrompues pour chaque réglage ; palettes ; sélection de police (chemins hors dossier refusés, fichier trop gros refusé, police non fixe écartée, police corrompue = repli) ; zoom. Un test négatif par nouvelle limite.
2. `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked`. Si `cargo audit` ou `cargo deny` est déjà installé, relance-le (aucune installation globale) ; vérifie que `Cargo.lock` n'a pas changé (sinon, explique).
3. Exe de livraison : `cargo build --release --locked` sans feature : taille de `sentier.exe` (base `MESURES.md`), absence de `SSHCLIENT_FAKE_AUTH`, drapeaux PE `C160`, icône. Banc `ui_headless` : minuteurs inchangés. Mesures finales mémoire/CPU (transparence activée et désactivée, 17 jeux, police système) face à la base de l'étape A, selon la contrainte 5.
4. Explique tout écart de taille d'exe de plus de 64 Kio.

## 9. Étape H — Documentation et clôture

1. `REPRISE.md` : décisions (transparence terminal seule, Ctrl+molette), résultats du spike avec niveau de preuve, source et licence des palettes, nouvelles limites, journal ; ajoute à la section tests manuels (§11) : transparence 3 niveaux, acrylique, bascule à chaud, 17 jeux, une police système, zoom Ctrl+molette, option molette seule, retour aux défauts, comportement en mode vim/tmux. `MESURES.md` : lignes V6. `CLAUDE.md` : au plus quelques lignes (invariants : la transparence ne touche jamais les dialogues de sécurité ; polices système = entrée non fiable ; palettes figées, pas de lecture de `defaults.json` à l'exécution) en restant ≤ 60 lignes.
2. Commit final et tag `v6-final`. Le nettoyage (étape I) vient APRÈS et n'entre jamais dans ces commits.

## 10. Étape I — Nettoyage final des fichiers inutiles (validation OBLIGATOIRE, tout à la fin)

À faire une fois commit et tag posés, avant le rapport. Règle permanente de l'utilisateur : un seul nettoyage, tout à la fin, et on ne supprime jamais rien sans lui avoir demandé quoi.

1. **Inventaire en lecture seule**, limité au dossier du dépôt (ce qui est ailleurs est seulement signalé). Candidats : caches de build (`target*`), `_sandbox` (dont le spike), captures (`*.png` hors `app/assets/`), exécutables de mesure (`measure-*.exe`), temporaires ou sauvegardes (`*.bak`, `*.orig`, `*.tmp`, `*.log` hors données), fichiers de reprise (`V*-ETAT.md`, `NETTOYAGE-VALIDE.txt`), anciens `PROMPT-*.md` déjà exécutés (autres que celui en cours), worktrees git d'anciens sous-agents (`git worktree list`).
2. **Intouchables, jamais proposés** : `.git`, `Cargo.lock`, `REPRISE.md`, `MESURES.md`, `CLAUDE.md`, `deny.toml`, `NOTICE`, `app/assets/`, le prompt en cours, tout fichier de code, `defaults.json` fourni par l'utilisateur (sauf s'il le demande), les vraies données (`%APPDATA%\SshClient`, `%USERPROFILE%\.ssh`), et `target\release\sentier.exe` (à tester à la main). Un fichier suivi par git n'est proposé que s'il s'agit d'un ancien prompt, avec l'option « retirer du dépôt par `git rm` ».
3. **Présentation** : tableau trié par taille (chemin, taille, nombre de fichiers, raison, régénérable oui/non, mode proposé), puis `AskUserQuestion` à cases à cocher (4 catégories au plus par question) avec toujours « Ne rien supprimer ». `NETTOYAGE-VALIDE.txt` est dans la liste, traité en DERNIER.
4. **Mode** : caches régénérables (`target*`) = suppression définitive ; tout le reste = Corbeille de Windows (PowerShell, `Microsoft.VisualBasic.FileIO.FileSystem`, `SendToRecycleBin`). Si la Corbeille est impossible pour un élément : déplace-le dans `_a_supprimer\` et dis-le ; jamais de suppression définitive non annoncée.
5. **Après validation** : note la décision dans `NETTOYAGE-VALIDE.txt` (non suivi), exécute, puis vérifie : `git status` propre (aucun fichier suivi modifié ou supprimé, sauf ancien prompt explicitement retiré), `git describe --tags` = `v6-final`, `target\release\sentier.exe` présent. Un ancien prompt suivi s'enlève par `git rm` dans un commit dédié posé APRÈS le tag (le tag ne bouge pas).
6. Sans réponse : ne supprime rien et liste les candidats (chemin, taille) dans le rapport. Ne supprime que ce qui a été approuvé ; liste le reste.

## 11. Étape J — Rapport final

Rapport ≤ 10 lignes : résultat du spike (GO/NO-GO, T1/T2/T3 avec preuve), ce qui est livré et ce qui ne l'est pas, gates de mesure (mémoire, CPU, minuteurs, taille de l'exe), état de `Cargo.lock` et de l'audit, nettoyage final (supprimé, mode, espace libéré, candidats non supprimés), tests manuels à faire par l'utilisateur, phrase de reprise.
