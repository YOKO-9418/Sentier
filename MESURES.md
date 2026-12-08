# Mesures — SshClient

Machine de mesure : Windows 11 Pro 10.0.26300, x64, **24 threads logiques**
(`[Environment]::ProcessorCount`). Rust 1.100.0 (MSVC).
Toutes les mesures utilisent le bac à sable `_sandbox` (supprimé à la fin).

## Convention de mesure du CPU (V5 E)

- **Mesure de référence : millisecondes de CPU cumulé** du processus sur la
  fenêtre (`Δ Process.TotalProcessorTime`, échantillonnage PowerShell externe).
- Formules : % d'UN cœur = `ms ÷ (durée_s × 1000) × 100` ; % de la machine =
  % d'un cœur ÷ 24 (threads logiques).
- Les pourcentages des sections **V3 et V4** sont rapportés à la **machine
  entière** (vérifié à la V5 : 15,6 ms / 30 s mesurés par le script V5 donnent
  0,052 % d'un cœur = 0,0022 % de la machine, et les 31–47 ms de la V4 donnent
  exactement les « 0,004–0,007 % » publiés). Leurs équivalents en % d'un cœur
  sont ajoutés entre crochets, chiffres d'origine inchangés. Le spike (étape B)
  donnait déjà un % d'un cœur.
- **V5** : ms cumulées d'abord, puis % d'un cœur.

## Étape B — spike (porte de décision)

Binaire : `cargo build --release --example spike` (release, LTO fat), fenêtre
Slint `backend-winit` + `renderer-software`, terminal alimenté par un
générateur synthétique, table `StandardTableView` de 20 000 lignes factices.

| Mesure | Résultat | Critère | Verdict |
|---|---|---|---|
| Taille de l'exe du spike | 11,1 Mo (11 072 512 o) | indicateur | — |
| Repos 35 s (1 terminal, contenu statique) | CPU 0,02 s cumulés, démarrage compris (≈ 0,06 %) ; 1 minuteur armé, 1 image | CPU ≈ 0, aucun minuteur répétitif | OK |
| Mémoire au repos | working set 43,4 Mo, privée 29,9 Mo | ≤ ~50 Mo privée | OK |
| Flux massif 81×43 (15 s) | 49,6 images/s, 149 Mo/s analysés, CPU 109 % d'un cœur (générateur compris) | ≥ 30 images/s | OK |
| Flux massif 183×112 (police 6 px, 10 s) | 46,7 images/s, 150 Mo/s, privée 47,9 Mo | ≥ 30 images/s, grille ≥ 200×60 en surface | OK |
| Stabilité : 3 × 10 Mo aléatoires + séquences invalides | aucune panique ni blocage ; 0,74 s par passe ; privée 33,2 → 32,6 → 34,7 Mo | pas de croissance | OK (bruit ± 2 Mo, pas de tendance) |
| Grilles 80×24, 132×43, 200×60 | rendu correct (test `sizes_80x24_to_200x60`), captures inspectées en clair et sombre | lisible et correcte | OK |

Notes :
- Le CPU « flux massif » inclut le thread générateur qui produit et analyse
  ~150 Mo/s en continu : en usage réel, le débit est limité par le réseau.
- Un garde OSC a été ajouté en amont du parseur VTE : avec la feature `std`,
  vte accumule une OSC sans limite (croissance mémoire possible sur un flux
  hostile). Le garde borne l'OSC à 1 Kio et jette les séquences plus longues.
- Seuls les glyphes absents de la police (idéogrammes CJK avec Cascadia Mono)
  sont dessinés comme un petit cadre ; aucune police de repli n'est chargée
  (une police CJK coûterait des dizaines de Mo de RAM).

Décision : le rendu terminal dans Slint (renderer logiciel) est **faisable** ;
on continue avec la pile imposée.

## Étape H — mesures finales de l'application réelle

Build `measure` (= release + `dev-fake-auth`) lancé avec `--ssh-dir` / `--data`
du bac à sable, connecté au serveur SSH/SFTP de test en boucle locale
(`core/examples/test_server.rs`, port aléatoire), session ouverte
automatiquement (variables `SSHCLIENT_AUTO*`, compilées seulement avec
`dev-fake-auth`), fenêtre fermée en fin de mesure. Échantillonnage externe
(PowerShell : `TotalProcessorTime`, `WorkingSet64`, `PrivateMemorySize64`).
Preuve de connexion : journal du serveur (`auth publickey true`,
`pty xterm-256color 116x38`, `shell`, `sftp init`).

| Scénario | Mesure | Cible | Verdict |
|---|---|---|---|
| Repos, 1 terminal connecté, 30 s | CPU 0,00 % (0,016 s cumulés depuis le lancement) ; working set 36,0 Mo ; privée 19,1 Mo | CPU < 0,5 % ; privée ≤ ~50 Mo | OK |
| Zéro réveil au repos, 10 s (banc headless, terminal connecté) | minuteurs armés 5 → 5, rendus 5 → 5 | aucun minuteur répétitif | OK |
| Flux massif 50 Mo dans le terminal | traité en moins d'une seconde, 0,41 s de CPU cumulé ; privée 25,6 Mo puis 25,4 Mo (stable sur 30 s) | UI réactive, pas de croissance | OK |
| Flux 50 Mo (test `app/tests/flood.rs`, rendu inclus) | privée 21,3 Mo après 10 Mo et après 50 Mo | pas de croissance | OK |
| Liste distante de 20 000 fichiers (vue Fichiers) | privée 22,0 Mo ; working set 40,9 Mo ; CPU 0 % au repos ensuite | — | OK |
| Liste de 20 001 entrées (test cœur, release) | 201 lots, 1er lot à 24 ms, total 42 ms | lecture incrémentale | OK |
| Débit SFTP en boucle locale, 50 Mo (release) | envoi 231–233 Mo/s, réception 232–249 Mo/s ; SHA-256 identiques | — | OK |
| Taille de l'exe livré (`cargo build --release --locked`) | 21,0 Mo (21 038 080 octets) | ~12 Mo, simple indicateur | Écart |

Écart de taille (dernière priorité, aucune optimisation dédiée conformément
au cahier des charges) : la pile texte de Slint (parley/fontique/skrifa),
winit, la cryptographie de russh (ring, RSA, ML-KEM) et le crate `windows`
en sont les principaux contributeurs. `opt-level = 3` est imposé (le CPU
passe avant la taille). Pistes si besoin : `opt-level = "s"` sur les crates
de l'UI uniquement, retrait de RSA si les clés RSA ne sont plus utilisées.

Aucune cible RAM/CPU n'est dépassée : pas de tour d'optimisation nécessaire.

## V2 (étape I) — mesures du 2026-11-14

Bac à sable `_sandbox` (supprimé ensuite), boucle locale uniquement.

### Application réelle (build `measure` = release + `dev-fake-auth`, jamais livré)

Serveur de test autonome (`core/examples/test_server.rs`, processus séparé),
session ouverte automatiquement (`SSHCLIENT_AUTO*`), échantillonnage externe
PowerShell (`TotalProcessorTime`, `WorkingSet64`, `PrivateMemorySize64`).
Preuve : journal `journal.log` (« deverrouillage | ouverture », « connexion | mesure | ok »).

| Scénario | Mesure | Cible | Verdict |
|---|---|---|---|
| Repos 30 s : 1 terminal connecté, verrouillage automatique ARMÉ (10 min), pastilles affichées (série initiale terminée) | CPU 0,000 % (31 ms cumulés depuis le lancement) ; working set 38,5 Mo ; privée 19,4 → 19,3 Mo | CPU < 0,5 % ; privée ≤ ~50 Mo | OK (V1 : 19,1 Mo) |
| Minuteurs au repos 10 s (banc headless, terminal connecté) | armés 5 → 5, rendus 5 → 5 | aucun minuteur répétitif | OK |
| Minuteur d'inactivité au repos (automate `core::idle`) | 1 armement puis aucun (1 000 essais au repos) | un seul monocoup | OK (`idle::tests::at_rest_arms_are_stable`) |
| Scénarios V1 relancés | flux 50 Mo (mémoire stable), listing 20 000 entrées, transferts 0/1/50 Mo (SHA-256) : verts dans `cargo test --locked` | — | OK (durées non remesurées) |

### Banc `app/tests/measure_v2.rs` (release, `--ignored`)

Client seul mesuré : serveur SSH de test dans un PROCESSUS SÉPARÉ
(`MESURE_PORT`/`MESURE_DIR`) ; serveur d'écho TCP dans le processus du banc.

| Scénario | Mesure | Cible | Verdict |
|---|---|---|---|
| Tunnel local actif sans trafic, 30 s | CPU 0,000 % ; privée 1,6 → 1,5 Mio | CPU ≈ 0 | OK |
| 3 × 1 000 connexions tunnelisées ouvertes/fermées (AVANT correction) | privée +1,7 / +1,0 / +1,1 Mio par série | stable | **Fuite** → corrigée |
| 3 × 1 000 connexions tunnelisées (APRÈS correction, relais `core::ssh::pipe`) | privée 1,5 → 1,6 → 1,8 → 1,9 Mio ; 1 000 canaux bruts : 1,9 → 1,9 Mio | stable | OK |
| Témoin : 1 000 connexions TCP brutes (sans SSH) | 1,7 → 1,7 Mio | — | référence |
| 500 hôtes avec pastilles (250 joignables, 250 ports fermés, 8 en parallèle, 3 s) | 65 s ; privée 6,4 → 6,4 Mio | mémoire stable | OK (durée : sous Windows, un port fermé en boucle locale répond en ~2 s) |
| Dérivation Argon2id (19 Mio, 2 itérations, parallélisme 1) | 12 ms ; privée revenue au niveau d'avant ; pic du processus ≈ 21 Mio | mémoire transitoire | OK (+ `backup_dpapi::argon2_memory_released_after_derivation` : 3 × 64 Mio, < 8 Mio d'écart) |

Correction issue des mesures : avec russh 0.65, le flux `Channel::into_stream()`
ferme le canal à sa destruction ; si cette fermeture précède le `CHANNEL_CLOSE`
du serveur, russh ne retire jamais l'entrée du canal côté client (~1 Kio par
connexion). Le relais `core::ssh::pipe::channel_duplex` attend le `CLOSE` du
serveur (5 s au plus après l'EOF) avant de fermer.

Limite de l'environnement : au-delà de ~4 000 connexions en rafale, Windows
épuise ses ports éphémères de boucle locale (TIME_WAIT) : « connexion abandonnée ».

Aucune cible RAM/CPU dépassée après correction.

## V3 (étape H) — mesures du 2026-11-15

Bac à sable `_sandbox` (supprimé ensuite), boucle locale uniquement. Exe
compilé avec Control Flow Guard (V3 B4).

### Application réelle (build `measure` = release + `dev-fake-auth`, jamais livré)

Serveur de test autonome (`core/examples/test_server.rs`, processus séparé),
session `mesure` ouverte automatiquement, échantillonnage externe PowerShell.
Preuve : `journal.log` (« deverrouillage | ouverture », « connexion | mesure | ok »).

| Scénario | Mesure | Cible | Verdict |
|---|---|---|---|
| Repos, 1 terminal connecté, 2 fenêtres de 30 s après 25 s de stabilisation | CPU 0,002 % (16 ms) [0,053 % d'un cœur] puis 0,000 % (0 ms) ; privée 19,8 → 19,6 → 19,6 Mo ; working set 38,5 Mo | CPU < 0,5 % ; privée ≤ ~50 Mo | OK (V2 : 19,3 Mo) |
| Même scénario, fenêtre de 30 s après 15 s seulement | CPU 0,009 % (63 ms : fin du démarrage) [0,21 % d'un cœur] ; privée 19,7 → 19,6 Mo | idem | OK |
| Minuteurs au repos 10 s (banc headless, terminal connecté) | armés 5 → 5, rendus 5 → 5 | aucun minuteur répétitif | OK |
| Repos sans connexion, avec / sans CFG (B4) | CPU 0 % ; privée 12,5–12,8 / 12,2–12,3 Mo | — | OK (+0,4 Mo pour CFG) |

### Banc `app/tests/measure_v3.rs` (release, `--ignored`)

| Scénario | Mesure | Cible | Verdict |
|---|---|---|---|
| Tunnel SOCKS AUTHENTIFIÉ actif sans trafic, 30 s (serveur externe, client seul) | CPU 0,000 % ; privée 1,8 → 1,7 Mio | CPU ≈ 0 | OK |
| 2 × 1 000 connexions SOCKS authentifiées (RFC 1929) ouvertes/fermées, client seul | 6,6–6,8 s par série ; privée 1,7 → 1,9 → 1,9 Mio | stable | OK |
| Témoin : 2 × 1 000 connexions par un tunnel Local, client seul | privée 1,9 → 2,1 → 2,1 Mio | stable | OK |
| Mêmes séries avec le serveur de test DANS le processus | +3,6 à +4,4 Mio par série, Local comme SOCKS | — | croissance côté SERVEUR de test russh (le client seul est stable) : pas un défaut du client |
| Job de dossier : 5 000 fichiers dont 500 refusés par le serveur (serveur dans le processus) | 21,2 s ; 500 échecs (500 listés) ; privée 9,8 → pic 12,5 → fin 11,0 Mio, inchangée après retrait du job | mémoire bornée | OK |
| Dépôt de 10 000 éléments (regroupement + validation sur disque) | 178 ms ; 1 minuteur armé ; 10 000 acceptés ; privée 13,9 → 13,1 Mio, 11,8 après libération | — | OK |
| Argon2id par défaut V3 (64 Mio, 8 itérations) | 168 ms (B2 : 166–170 ms) ; pic du processus 75,9 Mio (transitoire) ; privée 11,8 → 11,8 Mio | 150–600 ms ; retour au niveau d'avant | OK |

Aucune cible RAM/CPU dépassée : pas de tour d'optimisation nécessaire.

## V4 (étapes A à K) — mesures du 2026-11-15

Bac à sable `_sandbox` (supprimé ensuite), boucle locale uniquement. Base = exe V3
mesuré à l'étape A avec les mêmes méthodes.

### Application réelle (build `measure` = release + `dev-fake-auth`, jamais livré)

Serveur de test autonome (`core/examples/test_server.rs`), session `mesure` ouverte
par `SSHCLIENT_AUTOOPEN`, panneau ou palette ouverts par `SSHCLIENT_AUTOUI`
(automatisation compilée seulement avec la feature), 25 s de stabilisation puis
2 fenêtres de 30 s, échantillonnage PowerShell (`TotalProcessorTime`, `PrivateMemorySize64`).

| Scénario | Base A (V3) | Clôture V4 | Cible | Verdict |
|---|---|---|---|---|
| Repos sans connexion | CPU 0 % ; privée 13,5–13,6 Mo | CPU 0,000 % (0 ms) ; privée 12,8 Mo ; WS 32,0 Mo | CPU 0 % ; ≤ base + 1,5 Mo | OK |
| Repos, 1 terminal connecté | CPU 0 % ; privée 19,4 Mo | CPU 0,000 % (0 ms) ; privée 19,4–19,5 Mo ; WS 38,2 Mo | idem | OK |
| Vue Fichiers 20 000 entrées (icônes par ligne) | CPU 0 % ; privée 22,3 Mo | CPU 0,000 % ; privée 22,4 Mo ; WS 43,3 Mo | idem | OK |
| Panneau Journal ouvert 30 s | — | CPU 0,000 % ; privée 12,9 Mo | CPU 0 % | OK |
| Palette ouverte 30 s | — | CPU 0,004–0,007 % (31–47 ms) [0,10–0,16 % d'un cœur] ; privée 12,9 Mo | CPU 0 % | **Écart** : curseur clignotant du champ (Windows `GetCaretBlinkTime`) |

### Bancs

| Scénario | Mesure | Verdict |
|---|---|---|
| Spike B : rendu complet 1280×800 avec 60 icônes `Path` (release) | +0,37 ms vs vide (+0,27 ms vs 60 symboles texte) ; +0,14 Mio | OK (porte GO) |
| `ui_headless` : repos 10 s, terminal connecté | minuteurs (5, 5) → (5, 5) | OK |
| `measure_v4` : minuteurs Slint en attente sur 10 s de repos — rien / panneau Journal / palette sans clignotement | 0 / 0 / 0 (palette avec clignotement : 98 relevés sur 100) | OK |
| `measure_v4` : panneau Journal 500 lignes ouvert ; palette ; 2 × 30 cycles | +0,23 à +0,33 Mio ; +0,00 Mio ; 8,77 → 8,80 Mio (plateau) | OK |
| Classement de la palette, 4 096 sessions (release) | 0,52–0,71 ms selon la requête | OK (≤ 5 ms) |
| Exe livré | 30 034 944 o (V3 : 27 403 776) | écart de taille (dernière priorité) |

Aucune cible RAM dépassée. Seul écart CPU : palette ouverte (curseur de texte
clignotant, état de saisie), consigné dans `REPRISE.md` (sections 6 et 8).

## V5 (étapes A à J) — mesures du 2026-11-20

Bac à sable `_sandbox` (supprimé ensuite), boucle locale uniquement. Base A = exe
V4 reconstruit en build `measure` (même code que `v4-final`). Convention : ms de
CPU cumulé d'abord, puis % d'UN cœur (en tête de ce fichier). Application réelle :
build `measure` (= release + `dev-fake-auth`, jamais livré), serveur de test
autonome, session `mesure` (`SSHCLIENT_AUTOOPEN`), panneau par `SSHCLIENT_AUTOUI`,
25 s de stabilisation puis 2 fenêtres de 30 s ; script PowerShell (Δ
`TotalProcessorTime`, `PrivateMemorySize64` et `WorkingSet64` en Mio).

| Scénario | Base A (V4) | Clôture V5 (J) | Cible | Verdict |
|---|---|---|---|---|
| Repos sans connexion | 0 ms (0 %) ; privée 12,6–12,7 Mio | 0 ms (0 % d'un cœur) ; privée 12,7–12,8 Mio ; WS 32,9 Mio | CPU ≤ base ; ≤ base + 0,5 Mo | OK |
| Repos, 1 terminal connecté | 0 ms (0 %) ; privée 19,1–19,2 Mio | 0 ms (0 % d'un cœur) ; privée 19,2–19,3 Mio ; WS 38,0 Mio | idem | OK |
| Panneau Tunnels ouvert (D) | 0 ms ; 13,2 Mio | 0 ms ; 13,1 Mio | ± 0,2 Mio | OK |
| Palette ouverte (référence de la convention) | 15,6 ms / 30 s = 0,052 % d'un cœur (0,0022 % machine) | — | — | curseur clignotant (V4) |
| Icône de fenêtre (G), 2 builds successifs alternés | sans : 12,57–12,65 Mio | avec : 13,04–13,06 Mio (+0,42 à +0,47) | ≤ +0,3 Mo | **Écart** : propriété `icon` retirée |

### Bancs

| Scénario | Mesure | Verdict |
|---|---|---|
| `ui_headless` : repos 10 s, terminal connecté (A, D, J) | minuteurs (5, 5) → (5, 5) | OK |
| Essai de contrainte : suppression de ~2 000 fichiers, sous-dossiers remplacés en boucle par une jonction vers un canari, 20 itérations | 5 à 7 substitutions par itération, canari intact 20/20 | OK (essai, pas une preuve) |
| Exe livré `sentier.exe` | 30 319 616 o (V4 : 30 034 944) | écart de taille (dernière priorité) |

Aucune cible RAM/CPU dépassée hors l'icône de fenêtre, retirée pour cette raison.

## V5.1 (icône de fenêtre par la ressource de l'exe) — mesures du 2026-11-20

Bac à sable `_sandbox` (supprimé ensuite), boucle locale uniquement. Deux builds
`measure` (= release + `dev-fake-auth`, jamais livré) : base = état `v5-final`
(copié en `measure-base.exe`), nouveau = étape C (`window_icon::apply` au premier
évènement winit). Mesures ALTERNÉES (base, nouveau, base, nouveau), 25 s de
stabilisation puis 2 fenêtres de 30 s ; script PowerShell (Δ`TotalProcessorTime`,
`PrivateMemorySize64` et `WorkingSet64` en Mio, `WM_GETICON` + `GetIconInfo`).
Convention : ms de CPU cumulé d'abord, puis % d'UN cœur.

| Scénario | Base (`v5-final`) | V5.1 | Cible | Verdict |
|---|---|---|---|---|
| Repos sans connexion | 0 ms (0 % d'un cœur) ; privée 12,32–12,41 Mio ; WS 31,2 Mio | 0 ms (0 % d'un cœur) ; privée 12,43–12,50 Mio ; WS 31,2–31,3 Mio | ≤ base + 0,3 Mio ; 0 ms | OK (+0,05 à +0,18) |
| Repos, 1 terminal connecté (serveur de test, `SSHCLIENT_AUTOOPEN`, preuve : `auth publickey true` + `shell` ×4) | 0 ms ; privée 19,30–19,45 Mio ; WS 38,1–38,2 Mio | 0 ms ; privée 19,30–19,41 Mio ; WS 38,1–38,2 Mio | idem | OK (aucun écart) |
| Après corrections de la revue (étape E), repos | — | 0 ms ; privée 12,41–12,49 Mio | idem | OK |
| `WM_GETICON` petite / grande (100 %) | 0 / 0 | 16×16 / 32×32 | ≠ 0 | OK |
| Banc `ui_headless` : minuteurs au repos 10 s | (5, 5) | (5, 5) → (5, 5) | N → N | OK |

Rappel V5 G : la propriété Slint `icon` (PNG 128 px décodé) coûtait +0,42 à +0,47 Mio.
L'icône partagée (`LR_SHARED`) reste dans le cache de Windows : écart dans le bruit.

## V5.2 (anglais des États-Unis, formats d'affichage réglables) — mesures du 2026-11-21

Bac à sable `_sandbox` (supprimé ensuite), boucle locale uniquement. Base = build `measure`
de l'état `v5-1-final` (`measure-base.exe`) ; porte B = étape B (français, traductions vides) ;
porte E = étape E (traductions complètes), mesurée en français PUIS en anglais (réglage
`lang` écrit dans `settings.json`). Mesures ALTERNÉES (base, nouveau, base, nouveau), dossier
de données propre à chaque exe, serveur de test externe (20 000 fichiers), 25 s de
stabilisation puis 2 fenêtres de 30 s. Convention : ms de CPU cumulé d'abord, puis % d'UN cœur.

| Scénario | Base (`v5-1-final`) | V5.2 | Cible | Verdict |
|---|---|---|---|---|
| Porte B, repos | 0 ms ; privée 12,56–12,70 Mio | 0 ms ; 12,67–12,73 Mio | ≤ base + 0,3 Mio ; 0 ms | OK |
| Porte B, 1 terminal (4 couples) | 0 ms ; 19,11–19,39 Mio | 0 ms ; 19,09–19,53 Mio (1er couple +0,34, non reproduit) | idem | OK (bruit) |
| Porte B, Fichiers 20 000 | 0 ms ; 22,39–22,76 Mio | 0 ms ; 22,34–22,60 Mio | idem | OK |
| Isolement : même code SANS traductions embarquées, 1 terminal | — | 18,87–18,98 Mio | — | bundling ≤ bruit |
| Porte E français : repos / terminal / Fichiers | 12,55–12,73 / 19,21–19,52 / 22,53–22,78 Mio | 12,48–12,64 / 19,23–19,34 / 22,56–22,60 Mio ; 0 ms | ≤ base + 0,3 Mio ; 0 ms | OK |
| Porte E anglais : repos / terminal / Fichiers | 12,46–12,69 / 19,07–19,16 / 22,46–22,63 Mio | 12,62–12,75 / 19,26–19,30 / 22,41–22,52 Mio ; 0 ms (1 fenêtre sur 24 à 31,2 ms = 2 quanta ; la base en a 4) | idem | OK (+0,26 au pire) |
| Bascule à chaud : 50 allers-retours FR ↔ EN (+ formats), terminal + Fichiers 20 000 | — | 25,02 → 24,93 Mio (−0,09) ; aucune erreur | ≤ 0,2 Mio d'écart | OK |
| Banc `ui_headless` : minuteurs au repos 10 s, français et anglais | (5, 5) | (5, 5) → (5, 5) | N → N | OK |

Aucune cible RAM/CPU dépassée.

## V5.2.1 (`url` 2.5.9, correctif de RUSTSEC-2026-0592) — 2026-11-27

V5.2.1 : aucune mesure de mémoire (aucun code changé), exe = 30 626 816 octets.

## V6 (apparence du terminal) — mesures du 2026-11-29

Bac à sable `_sandbox`, boucle locale uniquement. Base = build `measure` de l'état
`v5-2-1-final` (`_sandbox\measure-base.exe`), serveur de test externe (`test_server`),
session `mesure` ouverte par `SSHCLIENT_AUTOOPEN`, dossier de données neuf par lancement,
25 s de stabilisation puis 2 fenêtres de 30 s. Convention : ms de CPU cumulé, puis % d'UN cœur.

| Scénario | Résultat | Cible | Verdict |
|---|---|---|---|
| Base A, session ouverte au repos (2 lancements) | CPU 0 / 0 / 0 / 15,6 ms (0,05 % d'un cœur, 1 quantum) ; privée 19,24–19,45 Mio ; WS 38,2–38,3 Mio | référence | — |
| Spike B (exe jetable, 20 s × 2, 2 lancements chacun) : opaque / transparent (50 %) | CPU 0 ms partout ; privée 4,79–4,89 / 5,02–5,12 Mio | CPU ≈ 0 ; écart faible | OK (+0,2 Mio) |
| V6 étape D (build `measure` = commit `1e80792`), mesures alternées base / V6 opaque / V6 transparent 60 % + flou, 2 couples, session ouverte au repos | base : 0 ms ; 19,29–19,42 Mio ; WS 38,3–38,4 Mio — V6 opaque : 0 ms ; 18,90–19,00 Mio ; WS 37,0–37,1 Mio — V6 transparent + flou : 0 ms ; 18,85–19,05 Mio ; WS 37,0–37,1 Mio | CPU ≈ 0 ; privée ≤ base + 2 Mo | OK (−0,3 à −0,4 Mio : barre de menus native retirée ; transparence sans écart mesurable) |
| V6 clôture : base / police intégrée / « Lucida Console » / transparent 60 % + flou (Campbell Powershell), 2 couples alternés, session ouverte au repos | base : 0–15,6 ms ; 19,27–19,38 Mio — intégrée : 0 ms ; 19,04–19,16 Mio — Lucida Console : 0–15,6 ms ; 16,43–16,56 Mio — transparent : 0 ms ; 18,87–19,31 Mio | CPU ≈ 0 ; privée ≤ base + 2 Mo | OK |
| Banc `ui_headless` : minuteurs au repos 10 s | (5, 5) → (5, 5) | N → N | OK |
| Exe livré (`cargo build --release --locked`, sans feature) | 30 977 024 o (base 30 626 816 o, +350 208 o) | écart > 64 Kio expliqué dans `REPRISE.md` section 5 | Écart (dernière priorité) |

## V6.1 (Réglages en onglets, onglet Sécurité) — mesures du 2026-11-30

Bac à sable `_sandbox\m61`, boucle locale uniquement. Base = build `measure` de `v6-final`
(worktree `_sandbox\wt-v6`, `measure-base.exe`) ; V6.1 = build `measure` du commit `6bf4166`
+ automatisation `SSHCLIENT_AUTOUI=prefsN` (Réglages ouverts sur l'onglet N après 6 s ; build
`measure` seulement). Serveur de test externe, session `mesure` connectée (`SSHCLIENT_AUTOOPEN`,
journal : 9/9 « connexion ok »), dossier de données neuf par lancement, 25 s de stabilisation
puis 2 fenêtres de 30 s ; mémoire privée relevée à 25, 55 et 85 s. Un premier jeu (session NON
connectée : `IdentityFile` relatif écrit par le serveur lancé avec une racine relative) a été
écarté.

| Scénario | Résultat (2 lancements alternés quand indiqué) | Cible | Verdict |
|---|---|---|---|
| Base `v6-final`, Réglages fermés (×2) | CPU 0 / 0 ms ; privée 19,06–19,18 et 19,33–19,45 Mio ; WS 37,0–37,2 Mio | référence | — |
| V6.1, Réglages fermés (×2) | CPU 0 / 0 ms ; privée 19,36–19,48 et 19,13–19,24 Mio ; WS 37,1–37,3 Mio | ≈ base | OK (écart dans le bruit) |
| V6.1, onglet Sécurité ouvert et CALCULÉ (×2) | CPU 0 / 0 ms ; privée 19,54–19,67 et 19,95–20,06 Mio ; WS 38,6–38,9 Mio | ≤ base + 1 Mo | OK (+0,2 à +0,9 Mio) |
| V6.1, onglet Général ouvert | CPU 0 / 0 ms ; privée 19,39–19,51 Mio | ≤ base + 1 Mo | OK |
| V6.1, onglet Terminal ouvert | CPU 0 / 0 ms ; privée 19,11–19,22 Mio | ≤ base + 1 Mo | OK |
| V6.1, onglet Apparence ouvert | CPU 0 / 0 ms ; privée 19,68–19,80 Mio | ≤ base + 1 Mo | OK |
| Banc `ui_headless` : minuteurs au repos 10 s | (5, 5) → (5, 5) | N → N | OK |
| Bilan dans le banc `ui_headless` (sessions du banc, 1 clé) | ~100 ms entre l'ouverture de l'onglet et l'affichage | — | — |
| Exe livré (`cargo build --release --locked`, sans feature) | 32 180 736 o (base V6 30 977 024 o, +1 203 712 o) | écart > 64 Kio expliqué (`REPRISE.md` section 5) | Écart (dernière priorité) |

## V7 (audit, Réglages Console/Interface, transparence de l'interface, plein écran, raccourcis de sessions) — mesures du 2026-12-05

Bac à sable `_sandbox\m7`, boucle locale uniquement. Base = build `measure` de `v6-1-final`
(`measure-base.exe`) ; V7 = build `measure` du commit `971fd3a` (étape F, `measure-v7g.exe`).
Script `mesure.ps1` : serveur de test externe, session `mesure` connectée (`SSHCLIENT_AUTOOPEN`,
journal : 26/26 « connexion ok »), dossier de données neuf par lancement, 25 s de stabilisation
puis 2 fenêtres de 30 s ; mémoire privée relevée à 25, 55 et 85 s. Série `serie-g.ps1`, base et
V7 ALTERNÉES, deux passes. Une première passe s'est arrêtée au 8e lancement (application
fermée avant la fin, aucun plantage dans le journal d'événements, non reproduit en relançant le
même cas) ; le script note désormais un arrêt prématuré avec son code au lieu de s'interrompre,
et la série complète a été refaite. Étapes D (vue Fichiers translucide), E (plein écran) et E+
(mode épuré) : séries dédiées, `REPRISE.md` section 6.

| Scénario (V7 / base, 2 passes alternées) | Résultat | Cible | Verdict |
|---|---|---|---|
| Session au repos, Réglages fermés | V7 : CPU 0 / 0 ms ; privée 19,17–19,32 et 19,29–19,44 Mio ; base : 19,25–19,38 et 19,10–19,22 Mio | CPU ≈ 0 ; ≤ base + 1 Mo | OK (dans le bruit) |
| Console 60 % + vue Fichiers 60 % + flou acrylique | V7 : CPU 0 ; 19,32–19,48 et 19,06–19,21 Mio ; base (console 60 % + flou ; `ui_opacity` ignoré) : 19,17–19,29 et 19,27–19,39 Mio | ≤ base + 1 Mo | OK |
| Réglages, onglet Interface (GUI) · Général (V7 0) / Général (base 0) | V7 : CPU 0 ; 20,01–20,16 puis 19,48–19,64 Mio ; base : 19,40–19,52 et 19,52–19,64 Mio | ≤ base + 1 Mo | OK (+0,6 Mio sur une passe, 0 sur l'autre) |
| Interface (GUI) · Apparence (V7 1) / Terminal (base 1) | V7 : CPU 0 ; 19,28–19,43 et 19,45–19,61 Mio ; base : 19,12–19,24 (78 ms une fois, base) et 19,50–19,61 Mio | ≤ base + 1 Mo | OK |
| Console (CLI) · Apparence (V7 2) / Apparence (base 2) | V7 : CPU 0 ; 19,61–19,77 et 19,63–19,79 Mio ; base : 19,64–19,75 et 19,79–19,90 Mio | ≤ base + 1 Mo | OK |
| Console (CLI) · Comportement (V7 3) / Sécurité (base 3) | V7 : CPU 0 ; 19,68–19,84 et 19,49–19,64 Mio ; base : 19,79–19,91 et 19,92–20,04 Mio | ≤ base + 1 Mo | OK |
| Sécurité, bilan CALCULÉ (V7 4) | V7 : CPU 0 ; 19,75–19,91 et 19,78–19,93 Mio (base, Sécurité : 19,79–20,04) | ≤ base + 1 Mo | OK |
| Banc `ui_headless` : minuteurs au repos 10 s (français et anglais) | (5, 5) → (5, 5) | N → N | OK |
| Exe livré (`cargo build --release --locked`, sans feature) | 32 678 400 o (base V6.1 32 180 736 o, +497 664 o) | écart > 64 Kio expliqué (`REPRISE.md` section 5) | Écart (dernière priorité) |

## 7.1.0 (CI ARM64, logo au choix, fond de terminal du logo, release) — 2026-12-07

**Aucune mesure de RAM ni de CPU** : travail 100 % cloud (conteneur Linux, projet Windows
seulement), l'application réelle n'a pas pu être lancée. Méthode de la V7 à rejouer sur le
PC de l'utilisateur (`REPRISE.md`, sections 6 et 11). Attendu `[lu]` : aucun minuteur ni
animation ajoutés ; le logo n'est instancié qu'avec l'écran de verrouillage, « À propos » ou
les Réglages ouverts ; aucune image décodée par l'application.

| Mesure | Résultat | Cible | Verdict |
|---|---|---|---|
| Ressources de l'exe (groupes d'icônes 2 à 4 du logo) | +129 744 o (`.res` 245 624 o contre 115 880 o, banc `build_res`) | écart expliqué | Écart (dernière priorité) |
| Exe x64 du brouillon 7.1.0 (CI, `windows-latest`, commit `a397479`) | 32 924 160 o (V7 : 32 678 400 o, +245 760 o ; écart non décomposé : machine de compilation différente, ressources du logo comprises) | indicateur | `[non vérifié]` |
| Exe ARM64 du brouillon 7.1.0 (CI, `windows-11-arm`, commit `a397479`) | 29 051 392 o | indicateur (première version ARM64) | — |
| RAM et CPU au repos, minuteurs `ui_headless` | non mesurés | ≤ base + 1 Mio, CPU ≈ 0, N → N | `[non vérifié]` |
