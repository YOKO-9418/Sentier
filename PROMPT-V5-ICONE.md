# PROMPT V5.1 — Icône de fenêtre par la ressource de l'exe (sans image Slint)

Tu es Claude Code. Tu travailles seul sur le dépôt `SshClient\` (Windows 10/11 x64, Rust, Slint, branche `master`, tag de départ `v5-final`). Ce fichier est AUTONOME : lis-le en entier, puis exécute-le. Lis aussi `CLAUDE.md` et `REPRISE.md` (en entier, par morceaux si besoin) : ils font foi pour tout ce qui n'est pas dit ici.

Interlocuteur : l'utilisateur, qui tutoie. Réponds en français.

## 0. Pourquoi cette tâche

La V5 a retiré la propriété Slint `icon` du `Window` (image 128 px décodée) : elle coûtait +0,42 à +0,47 Mio de mémoire privée au repos (cible ≤ +0,3 Mo). Résultat : l'icône de l'exe est bonne (Explorateur, ressource `sentier.res`), mais la barre de titre et Alt+Tab gardent le logo Windows générique. L'utilisateur veut retirer ce logo générique SANS dépasser le budget mémoire.

Solution à réaliser : la fenêtre n'embarque aucune image. Après sa création, on demande à Windows de lui associer l'icône DÉJÀ présente dans l'exe (groupe d'icônes d'identifiant 1, 7 tailles 16 à 256 px, ajoutée à l'étape F de la V5), avec `LoadImageW` puis `WM_SETICON` (petite et grande icône, à la taille du DPI de la fenêtre). Windows garde l'icône dans ses propres caches partagés (flag `LR_SHARED`) : aucune mémoire d'image côté application.

À ne PAS utiliser : la propriété Slint `icon`, ni `winit::window::Icon::from_rgba`, ni toute image décodée en mémoire (c'est ce qui a coûté la mémoire).

## 1. Priorités et contraintes (strictes, en cas de conflit l'ordre prévaut)

Priorités : 1) robustesse et sécurité ; 2) RAM et CPU minimaux ; 3) fonctionnalités ; 4) taille de l'exe.

1. Aucune nouvelle crate. `Cargo.lock` doit rester IDENTIQUE (SHA-256 `21881ace15a379ac90680a54de908e8d4956aa42b3a3dcbe5b1679f6d8790d0d`, 649 paquets). Seul ajout permis : des FEATURES de la crate `windows` déjà utilisée par `platform` (un ajout de feature ne change pas le lock ; vérifie l'empreinte après chaque build). Si l'empreinte change : arrêt, retour arrière, rapport.
2. `unsafe` uniquement dans `platform` (`core` reste `forbid(unsafe_code)`), chaque bloc avec un commentaire `SAFETY` précis. Pas de `unwrap`/`expect`/`panic!`/indexation directe hors tests (lints `deny`).
3. Aucun minuteur, aucun fil, aucune boucle, aucune interrogation périodique. Repos : minuteurs N → N (5 → 5 au banc `ui_headless`), CPU 0 ms.
4. Échec = silencieux et sans danger : si l'icône ne se charge pas, la fenêtre garde l'icône générique, l'application fonctionne normalement. Rien dans le journal, aucun secret nulle part.
5. Ne touche pas au chiffrement, à la dérivation, au format de fichier, aux constantes, au DPAPI, aux noms de dossiers/fichiers de données (`%APPDATA%\SshClient`). `dev-fake-auth` n'est JAMAIS dans l'exe livré.
6. Jamais le vrai `%USERPROFILE%\.ssh\` ni le vrai ssh-agent. Tests et mesures dans `.\_sandbox` (`--ssh-dir`, `--data`), boucle locale `127.0.0.1`, puis supprime `_sandbox` et toute capture. Aucune installation globale.
7. RÉVERSIBILITÉ : un commit par étape, tag `v5-final` = point de retour. Aucune opération destructrice hors `_sandbox` ; réécriture d'historique interdite. Annulation complète = `git revert` des commits `V5.1`.
8. Code léger, structure simple : un seul petit module `platform/src/window_icon.rs` + quelques lignes de câblage. Après CHAQUE modification : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked`, tout vert.
9. Git Bash : `export PATH="$HOME/.cargo/bin:$PATH"` avant cargo.
10. Avant de livrer chaque fichier de code : relis-le en entier, réécris ce qui peut l'être plus simplement ou plus sûrement.

## 2. Méthode et reprise

- Crée la liste de tâches (A à E). Commit par étape : `V5.1 Étape X : titre` (terminée) ou `V5.1 Étape X [n/m] : titre` (partielle). `REPRISE.md` à jour DANS le même commit (sections concernées + journal section 13).
- Reprise après coupure : l'utilisateur retape « Lis PROMPT-V5-ICONE.md en entier puis exécute-le. » Tu fais `git status`, `git log --oneline -10`, tu repères la dernière étape `V5.1`, tu vérifies que l'arbre est propre (sinon `git stash push -u -m "V5.1 reprise"` puis inspecte, sans rien perdre), et tu continues à l'étape suivante.
- Tout état dans la documentation est étiqueté `[testé]` (test nommé), `[lu]` ou `[non vérifié]`. Ne marque jamais `[testé]` ce qui n'a pas été exécuté.

## 3. Étape A — Préparation, base, inventaire

1. Vérifie : tag `v5-final` présent, arbre propre, `cargo test --locked` vert (note le nombre de tests réussis/ignorés : ce sera la base), empreinte de `Cargo.lock`, compte des blocs `unsafe` et des commentaires `SAFETY` (attendu 83 / 85 ; ce sera la base).
2. Inventaire (lecture seule, tu notes les emplacements dans `REPRISE.md` section 3) :
   a. COMMENT le code actuel obtient le HWND pour Windows Hello / CredUI (cherche `raw_window_handle`, `Win32WindowHandle`, `window_handle`, `hwnd` dans `app/src`). Tu réutiliseras CETTE voie, sans en créer une seconde.
   b. Le crochet winit existant d'horodatage d'activité (`on_winit_window_event`, `app/src/main.rs`) : ce sera le point d'accroche (aucun minuteur nécessaire).
   c. Les fenêtres de niveau supérieur déclarées en Slint (`inherits Window`) et celles réellement créées à l'exécution (les `PopupWindow` du moteur logiciel sont dessinés dans la fenêtre : vérifie qu'il n'y a pas d'autre HWND visible que la fenêtre principale ; si une autre fenêtre existe, signale-la et applique la même icône).
   d. Les features `windows` déclarées dans `platform/Cargo.toml`. Les fonctions à employer et leurs features : `LoadImageW`, `SendMessageW`, `GetSystemMetricsForDpi`, `WM_SETICON`, `ICON_SMALL`, `ICON_BIG`, `IMAGE_ICON`, `LR_SHARED`, `SM_CXICON`, `SM_CXSMICON` (module `Win32_UI_WindowsAndMessaging`) ; `GetModuleHandleW` (`Win32_System_LibraryLoader`) ; `GetDpiForWindow` (`Win32_UI_HiDpi`). Vérifie les NOMS EXACTS et les signatures dans le code source de la version de `windows` présente dans `~/.cargo/registry` (hors ligne), pas de mémoire. N'ajoute que les features manquantes.
   e. L'identifiant du groupe d'icônes écrit par `app/build_res.rs` (attendu : 1) et la présence de la ressource dans les builds `measure` et release.
3. Base mémoire : build `measure` (= release + `dev-fake-auth`, jamais livré) de l'état actuel, copié sous un autre nom (`measure-base.exe`), pour comparer plus tard. Mesure « repos sans connexion » : 25 s de stabilisation puis 2 fenêtres de 30 s, relevé externe PowerShell (`Δ TotalProcessorTime` en ms cumulées d'abord, puis % d'UN cœur ; `PrivateMemorySize64` et `WorkingSet64` en Mio).
4. État « avant » de l'icône : script PowerShell dans `_sandbox` qui lance l'exe de base, récupère le `MainWindowHandle`, envoie `WM_GETICON` (wParam 0 = petite, 1 = grande) avec `SendMessage` (P/Invoke `user32`) et note les valeurs. Si le bureau interactif n'est pas disponible, note `[non vérifié]` et continue.
5. Avis de sécurité du jour : `cargo audit` (base mise à jour) signale un 7e avis « unmaintained », **RUSTSEC-2026-0543 sur `chrono` 0.4.45** (crate directe de `sshclient` et `sshclient-core`), absent de la liste du 2026-11-15. Lis l'avis. Si c'est bien « unmaintained » seulement : ajoute l'identifiant dans les `ignore` de `deny.toml` avec une justification d'une ligne, consigne-le dans `REPRISE.md` section 5, et fais passer `cargo deny check` (s'il est installé) ; AUCUN changement de dépendance. Si c'est une vulnérabilité ou un défaut « unsound » touchant des fonctions que le code utilise : arrête-toi à cette sous-étape, consigne et dis-le à l'utilisateur en tête du rapport final.
6. Commit `V5.1 Étape A : base, inventaire, avis chrono`.

## 4. Étape B — Module `platform::window_icon`

Fichier `platform/src/window_icon.rs`, exporté par `platform/src/lib.rs` (Windows seulement, comme le reste de `platform`).

Interface (garde-la minimale) :
- `pub const APP_ICON_ID: u16 = 1;` (identifiant du groupe d'icônes de la ressource ; une seule définition côté `platform`).
- `pub fn apply(hwnd: isize) -> bool` : `true` si les deux icônes ont été posées. Jamais de panique, jamais d'erreur propagée.

Corps attendu (adapte aux signatures réelles lues en A.2.d) :
1. `hwnd == 0` → `false`.
2. DPI = `GetDpiForWindow(hwnd)` ; `0` → 96.
3. Tailles via une fonction PURE `icon_sizes(small: i32, big: i32) -> Option<(u32, u32)>` appliquée à `GetSystemMetricsForDpi(SM_CXSMICON, dpi)` et `GetSystemMetricsForDpi(SM_CXICON, dpi)` : valeur ≤ 0 ou > 256 → bornée à 16..=256 (jamais de taille hors plage).
4. `GetModuleHandleW(null)` (l'exe), puis `LoadImageW(hinst, MAKEINTRESOURCE(APP_ICON_ID), IMAGE_ICON, cx, cy, LR_SHARED)` pour la petite et la grande taille. `LR_SHARED` : Windows possède l'icône ; ne JAMAIS appeler `DestroyIcon` dessus (dis-le dans le `SAFETY`).
5. `SendMessageW(hwnd, WM_SETICON, ICON_SMALL, hicon_petite)` puis `ICON_BIG` avec la grande. Un chargement nul → on n'envoie rien pour cette taille, retour `false`.
6. Un bloc `unsafe` par appel (ou groupes minimaux), chacun avec `SAFETY` (HWND fourni par l'appelant sur le thread de l'interface ; messages envoyés à une fenêtre du même thread ; icône partagée jamais libérée par nous).

Tests (dans `platform`, aucune fenêtre réelle requise) :
- `icon_sizes` : valeurs normales (16/32, 24/48, 32/64), 0, négatif, 10 000, `i32::MIN`/`MAX`.
- `apply(0)` renvoie `false` sans panique ; `apply` sur un HWND invalide renvoie `false` sans panique.
- Test de cohérence dans `app/tests` : l'identifiant du `RT_GROUP_ICON` produit par `app/build_res.rs` est égal à `platform::window_icon::APP_ICON_ID`.

Commit `V5.1 Étape B : platform::window_icon`.

## 5. Étape C — Câblage dans l'application

Dans le crochet winit existant (A.2.b), SANS changer sa valeur de retour ni son comportement actuel :
- au PREMIER évènement reçu (indicateur `Cell<bool>` local, aucune allocation) et à chaque évènement de changement d'échelle (`ScaleFactorChanged`), obtiens le HWND par la voie existante (A.2.a) et appelle `platform::window_icon::apply`. Le résultat est ignoré (échec silencieux, contrainte 4).
- aucun appel en dehors du thread de l'interface ; aucun minuteur ; aucun nouveau canal.
- si une seconde fenêtre existe (A.2.c), même appel pour elle.

Vérifie par lecture que le crochet n'ajoute qu'une comparaison booléenne par évènement une fois l'icône posée.

Si l'appel direct provoque un problème de réentrance dans le crochet (blocage, panique d'un `RefCell`), le repli permis est `PostMessageW` (asynchrone) à la place de `SendMessageW` : jamais un minuteur ni un fil. Si le problème persiste, arrête-toi et consigne-le (NO-GO documenté à l'étape D).

Commit `V5.1 Étape C : icône de fenêtre posée au premier évènement`.

## 6. Étape D — Vérification réelle et porte GO / NO-GO

Tout dans `_sandbox`, build `measure`, exe de base conservé (`measure-base.exe`).

1. Fonctionnel (si le bureau interactif est disponible) : script PowerShell : `WM_GETICON` petite et grande ≠ 0 ; `GetIconInfo`/taille de l'icône renvoyée plausible ; capture d'une zone de 48×48 px en haut à gauche de la fenêtre (barre de titre) : tu l'inspectes visuellement (logo bleu nuit/turquoise/ambre attendu), puis tu la supprimes. Sans bureau interactif : `[non vérifié]`, à ajouter à la liste de tests manuels (section 11).
2. Mémoire : 2 builds `measure` (base / nouveau), mesures ALTERNÉES (base, nouveau, base, nouveau), repos sans connexion, 25 s + 2 × 30 s, comme à l'étape G de la V5. Critères : privée ≤ base + 0,3 Mio ; CPU 0 ms ; minuteurs 5 → 5 au banc `ui_headless`. Mesure aussi « 1 terminal connecté » une fois (serveur de test local, `SSHCLIENT_AUTOOPEN`) pour confirmer l'absence d'écart.
3. `Cargo.lock` : empreinte identique. Compte des blocs `unsafe` et des commentaires `SAFETY` : base de l'étape A et après, la différence expliquée bloc par bloc.
4. **GO** si tout est vrai. **NO-GO** si la privée dépasse base + 0,3 Mio : (a) mesure séparément « chargement seul » et « chargement + envoi » pour isoler la cause ; (b) essaie la variante « petite icône seulement » (barre de titre) ; (c) si le budget reste dépassé, retire le câblage (`git revert` des commits B et C), consigne les chiffres dans `REPRISE.md` et `MESURES.md`, et explique à l'utilisateur que le logo générique de la barre de titre reste. N'ajoute aucune crate pour contourner.

Commit `V5.1 Étape D : vérification réelle (GO)` ou, en NO-GO, `V5.1 Étape D : NO-GO consigné, retour arrière`.

## 7. Étape E — Revue, documentation, clôture

1. Revue indépendante : UN sous-agent en lecture seule relit `platform/src/window_icon.rs` et le câblage : types et signatures Win32, durée de vie des icônes `LR_SHARED`, thread, absence de panique, bornes des tailles, comportement si la ressource manque (tests unitaires, exe sans ressource). Corrige ce qui est confirmé, consigne le reste (section 9).
2. Documentation, dans le même commit :
   - `REPRISE.md` : section 2 (ligne « Logo / nom » et « G Icône de la fenêtre » mises à jour), section 4 (choix et raison de la voie Win32 ; rappel du coût de la propriété `icon`), section 5 (blocs `unsafe` ajoutés, chiffres), section 6 (mesures), section 11 (tests manuels restants : barre de titre, Alt+Tab, barre des tâches ouverte et épinglée, 100 % et 200 % d'échelle, changement de moniteur), section 13 (journal).
   - `MESURES.md` : section « V5.1 », ms cumulées d'abord puis % d'UN cœur.
   - `CLAUDE.md` : une seule ligne ajoutée dans « Interface » (icône de fenêtre = ressource de l'exe via `platform::window_icon`, jamais la propriété Slint `icon`) ; le fichier reste ≤ 60 lignes.
3. Build livrable : `cargo build --release --locked` sans feature ; vérifie dans `target\release\sentier.exe` : absence de la chaîne `SSHCLIENT_FAKE_AUTH`, drapeaux PE `C160` (`dumpbin /headers`), icône de l'exe toujours extraite correctement, taille notée.
4. Nettoyage : `_sandbox`, captures, `measure-base.exe` et tous les fichiers temporaires.
5. Commit `V5.1 Étape E : clôture`, puis tag `v5-1-final`. `cargo fmt`, `clippy`, `cargo test --locked` verts à la fin, `Cargo.lock` identique.
6. Rapport final ≤ 10 lignes : GO ou NO-GO, chiffres mémoire (base / nouveau), tests (nombre), unsafe avant/après, avis `chrono`, ce que l'utilisateur doit tester à la main, et la phrase de reprise. Rien de plus.
