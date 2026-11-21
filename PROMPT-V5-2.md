# PROMPT V5.2 — Anglais (États-Unis) et formats d'affichage réglables

Tu es Claude Code. Tu travailles seul sur le dépôt `SshClient\` (Windows 10/11 x64, Rust, Slint 1.18.1, branche `master`, tag de départ `v5-1-final` ; s'il n'existe pas, utilise `v5-final` et dis-le). Ce fichier est AUTONOME : lis-le en entier, puis exécute-le. Lis aussi `CLAUDE.md` et `REPRISE.md` (en entier, par morceaux si besoin) : ils font foi pour tout ce qui n'est pas dit ici.

Interlocuteur : l'utilisateur, qui tutoie. Réponds en français.

## 0. Objectif

Ajouter l'interface en anglais (États-Unis) à côté du français, avec des réglages manuels pour les formats d'affichage. Application nommée « Sentier » (interne `SshClient`, ne renomme rien).

Réglages ajoutés (groupe « Langue et formats » dans Réglages), chacun avec une valeur « Automatique » par défaut :
1. **Langue** : Automatique / Français / English (United States). Automatique = français si la langue d'interface de Windows est le français, sinon anglais (États-Unis).
2. **Format de date** : Automatique / JJ/MM/AAAA / MM/DD/YYYY / AAAA-MM-JJ (ISO).
3. **Format d'heure** : Automatique / 24 h / 12 h (AM/PM).
4. **Unités de taille** : Automatique / Binaire (Kio, Mio, Gio ; KiB, MiB, GiB) / Décimal (Ko, Mo, Go ; KB, MB, GB).
5. **Séparateur décimal** : Automatique / virgule / point.

« Automatique » suit la langue EFFECTIVE (pas les réglages régionaux de Windows) : français → JJ/MM/AAAA, 24 h, virgule, unités actuelles de l'application ; English (US) → MM/DD/YYYY, 12 h, point, KB/MB/GB (décimal). Relève à l'étape A les unités réellement affichées aujourd'hui et conserve-les pour le français (aucun changement de comportement en français par défaut).

Hors périmètre : README et documentation GitHub (étape séparée plus tard) ; `REPRISE.md`, `CLAUDE.md`, `MESURES.md` restent en français ; sortie du terminal et des serveurs ; texte des erreurs système de Windows (il reste dans la langue de Windows, c'est attendu).

## 1. Priorités et contraintes (strictes, en cas de conflit l'ordre prévaut)

Priorités : 1) robustesse et sécurité ; 2) RAM et CPU minimaux ; 3) fonctionnalités ; 4) taille de l'exe.

1. Aucune nouvelle crate. `Cargo.lock` IDENTIQUE (SHA-256 `21881ace15a379ac90680a54de908e8d4956aa42b3a3dcbe5b1679f6d8790d0d`, 649 paquets), vérifié après chaque build. Seuls ajouts permis : des FEATURES de crates déjà présentes (feature qui n'ajoute aucun paquet). Si l'empreinte change : arrêt, retour arrière, rapport.
2. `unsafe` uniquement dans `platform` (`core` reste `forbid(unsafe_code)`), chaque bloc avec un commentaire `SAFETY`. Un seul ajout attendu : lecture de la langue d'interface de Windows (`GetUserDefaultUILanguage`, feature `Win32_Globalization` de la crate `windows` ; vérifie le nom exact et la signature dans la source de `windows` du registre local). Pas de `unwrap`/`expect`/`panic!`/indexation directe hors tests.
3. Aucun fichier de langue lu sur le disque à l'exécution : toutes les traductions sont embarquées dans l'exe. Donc aucune nouvelle entrée non fiable. Les 5 réglages sont des valeurs bornées (≤ 16 octets) ; toute valeur inconnue, trop longue ou mal formée → « Automatique », sans erreur.
4. Aucun minuteur, aucun fil, aucune interrogation périodique. Repos : minuteurs N → N (5 → 5 au banc `ui_headless`), CPU 0 ms. Un changement de langue ou de format = un seul recalcul sur évènement.
5. Formats STOCKÉS ou ÉCHANGÉS : inchangés, jamais localisés (clés JSON, `meta.json`, `actions.json`, `raccourcis.json`, `tunnels.json`, `journal.log`, format de sauvegarde, exports CSV/JSON y compris leurs en-têtes, `known_hosts`, `ssh_config`). Les exports gardent des valeurs indépendantes des réglages d'affichage. Prouve-le par des tests « octet pour octet » (voir étape D).
6. Ne touche pas au chiffrement, à la dérivation, au DPAPI, aux noms de dossiers/fichiers de données (`%APPDATA%\SshClient`). `dev-fake-auth` n'est JAMAIS dans l'exe livré. Aucun secret dans les messages, journaux, captures ou presse-papiers.
7. Dialogues : défaut sûr inchangé (Entrée = dernier bouton, Échap = annuler). Seuls les libellés changent, jamais l'ordre ni la position des boutons.
8. Jamais le vrai `%USERPROFILE%\.ssh\` ni le vrai ssh-agent. Tests et mesures dans `.\_sandbox` (`--ssh-dir`, `--data`), boucle locale `127.0.0.1`, puis supprime `_sandbox` et toute capture. Aucune installation globale.
9. RÉVERSIBILITÉ : un commit par étape, tag `v5-1-final` = point de retour, aucune opération destructrice hors `_sandbox`, aucune réécriture d'historique. Annulation complète = `git revert` des commits `V5.2`.
10. Code léger, structure simple. Après CHAQUE modification : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked`, tout vert. Avant de livrer chaque fichier de code : relis-le en entier, réécris ce qui peut l'être plus simplement ou plus sûrement.
11. Git Bash : `export PATH="$HOME/.cargo/bin:$PATH"` avant cargo.

## 2. Méthode et reprise

- Crée la liste de tâches (A à G). Commit par étape : `V5.2 Étape X : titre` (terminée) ou `V5.2 Étape X [n/m] : titre` (partielle). `REPRISE.md` à jour DANS le même commit (sections 2, 3, 4, 5, 6, 11 si concernées + journal section 13).
- Reprise après coupure : l'utilisateur retape « Lis PROMPT-V5-2.md en entier puis exécute-le. » Tu fais `git status`, `git log --oneline -15`, tu repères la dernière étape `V5.2`, tu vérifies l'arbre propre (sinon `git stash push -u -m "V5.2 reprise"` puis inspecte, sans rien perdre), et tu continues à l'étape suivante.
- États dans la documentation : `[testé]` (test nommé), `[lu]`, `[non vérifié]`. Jamais `[testé]` sans exécution.
- Si une décision n'est pas couverte ici et change le comportement visible ou la sécurité : pose la question à l'utilisateur (AskUserQuestion) plutôt que de trancher seul.

## 3. Étape A — Préparation, inventaire, base

1. Vérifie : tag de départ, arbre propre, `cargo test --locked` vert (nombre réussis/ignorés = base), empreinte de `Cargo.lock`, compte des blocs `unsafe` et des commentaires `SAFETY` (base).
2. Inventaire (lecture seule ; résultats chiffrés dans `REPRISE.md` section 3) :
   a. Textes Slint : nombre d'occurrences de `@tr(` dans `app/ui/*.slint` (avec contexte `"ctx" =>` et pluriels `|`), PUIS tous les textes visibles ou accessibles NON enveloppés (littéraux dans `Text`, `accessible-label`, `Tooltip`, titres, placeholders, libellés de menus, `StatusSegment`…).
   b. Textes Rust visibles : messages de la barre d'état et des erreurs, libellés construits à l'exécution (menus V4, palette, onglets, panneaux), invites Windows Hello/CredUI, `msgbox` de `main.rs`, filtres de fichiers, textes de l'écran de verrouillage, `Display` des erreurs de `core` qui arrivent jusqu'à l'utilisateur. Tableau : fichier, nombre, nature (fixe / paramétré / pluriel).
   c. Formats d'affichage existants : tailles (Mo, Mio, Kio…), débits, dates et heures (chrono), durées, nombres décimaux, séparateur de milliers éventuel. Pour chacun : fonction, appelants, et SI la valeur est affichée seulement ou aussi stockée/exportée (contrainte 5).
   d. Raccourcis : `core::shortcuts` (texte ⇄ combinaison). Noms de modificateurs et de touches utilisés (« Maj », « Entrée », « Échap », « Suppr »…) ; forme enregistrée dans `raccourcis.json` ; règle de conflit avec le raccourci réservé Ctrl+Maj+P.
   e. Réglages : structure des préférences (`settings.json`, `Prefs`, bornes de `core/src/limits.rs`) ; le fichier est-il lisible AVANT le déverrouillage (l'écran de verrouillage doit pouvoir s'afficher dans la bonne langue) ? Sinon l'écran de verrouillage suit « Automatique ». Les réglages sont-ils inclus dans la sauvegarde chiffrée ? (contrainte 5 : le format de sauvegarde ne change pas ; si les réglages y sont sérialisés, exclus-en les 5 nouveaux champs ou prouve par test qu'une sauvegarde V5.1 s'importe et qu'une sauvegarde V5.2 reste lisible.)
   f. Journal : texte affiché dans le panneau Journal (types et résultats en français dans le fichier).
   g. Slint : features de `slint` et `slint-build` dans `app/Cargo.toml`. Lis dans la source 1.18.1 du registre local (hors ligne) : `slint_build::CompilerConfiguration::with_bundled_translations`, `slint::select_bundled_translation(&str) -> Result<(), SelectBundledTranslationError>`, disposition attendue `lang/<langue>/LC_MESSAGES/<domaine>.po` (domaine = nom de la crate `sshclient` : vérifie), forme exacte du code de langue (`en`, `en_US`, `en-US` ?), comment revenir à la langue SOURCE (le français est la langue des `msgid` ; vérifie comment la sélectionner : chaîne vide ? absence de traduction ?), et à quel moment l'appel est permis (après la création du premier composant). La détection automatique de Slint ne sera PAS utilisée : l'application sélectionne toujours explicitement la langue effective, pour que Slint et les textes Rust restent d'accord.
   h. Que `cargo build --locked` accepte le bundling des traductions sans changer `Cargo.lock` (le compilateur Slint dépend déjà de `rspolib` dans le lock). Si le lock change ou si la feature n'existe pas : arrêt, retour arrière, et propose à l'utilisateur l'alternative (textes Slint alimentés depuis Rust) sans la réaliser seul.
3. Base mémoire : build `measure` (= release + `dev-fake-auth`, jamais livré) de l'état de départ copié en `measure-base.exe`. Mesures, 25 s de stabilisation puis 2 fenêtres de 30 s, relevé externe PowerShell (`Δ TotalProcessorTime` en ms cumulées d'abord, puis % d'UN cœur ; `PrivateMemorySize64` et `WorkingSet64` en Mio) : repos sans connexion ; repos avec 1 terminal connecté (serveur de test local, `SSHCLIENT_AUTOOPEN`) ; vue Fichiers à 20 000 entrées.
4. Exports « témoins » : avec des données fixes dans `_sandbox`, génère à l'état de départ les sorties de référence (CSV et JSON d'export, `settings.json`, `meta.json`, ligne de journal, sauvegarde avec sel/nonce fixés si le code le permet, sinon seulement la partie claire) pour les comparer à l'étape D.
5. Commit `V5.2 Étape A : base, inventaire`.

## 4. Étape B — Infrastructure (français inchangé, porte mémoire)

1. **`core/src/display.rs`** (pur, sans `unsafe`, testé) :
   - énumérations `LangPref {Auto, Fr, EnUs}`, `Lang {Fr, EnUs}`, `DateFmt`, `TimeFmt`, `SizeUnits`, `DecimalSep` (chacune avec `Auto`), `parse(&str)` tolérant (inconnu/trop long/vide → `Auto`) et `as_str` stable ;
   - `Resolved` : réglages + langue effective → formats effectifs ;
   - fonctions pures d'affichage : `size`, `rate`, `date_time`, `decimal`, `plural`, tous sans panique (arithmétique vérifiée, `u64::MAX`, valeurs négatives ou NaN refusées proprement) ;
   - `lang_from_ui_langid(u16) -> Lang` : identifiant de langue principal `0x0C` = français, tout le reste = anglais (États-Unis).
   Tests : tous les cas limites (0, 1, 1023/1024, `u64::MAX`, dates extrêmes, `parse` hostile : 1 Mo, octets NUL, bidi), cohérence des formats « Automatique » par langue.
2. **`platform/src/locale.rs`** : `ui_language() -> u16` via `GetUserDefaultUILanguage` (un bloc `unsafe`, `SAFETY`), repli sur `0` en cas d'échec ; test : ne panique pas.
3. **Réglages** : champs ajoutés aux préférences avec `#[serde(default)]` (un fichier V5.1 sans ces champs se charge à l'identique) ; bornes dans `limits.rs` ; tests négatifs (valeurs hostiles → Automatique). Conformément à l'inventaire A.2.e pour la sauvegarde.
4. **Slint** : `app/build.rs` active le bundling des traductions (dossier `app/lang/`, fichier `en_US` — ou le nom lu en A.2.g — avec seulement l'en-tête pour l'instant), en conservant la génération de `sentier.res` ; `cargo:rerun-if-changed` pour `app/lang`. Module `app/src/i18n.rs` : `apply(lang)` = `slint::select_bundled_translation(...)` (français = langue source, voir A.2.g) ; erreur ignorée sans panique (l'interface reste en français). Appelé au démarrage (langue effective calculée depuis le réglage et `platform::locale`) et à chaque changement du réglage, sans minuteur.
5. **Interface de réglage** : groupe « Langue et formats » dans Réglages, 5 listes déroulantes avec les composants existants du dépôt (pas de crate, icônes `Icon` si besoin), libellés via `@tr`. Appliqué à chaud. Prévois une fonction unique `refresh_display()` qui recalcule, une seule fois et sur évènement, tout ce que Rust met en forme : barre d'état, liste de sessions, onglets, vue Fichiers (jusqu'à 20 000 lignes : reformate le modèle affiché EN PLACE, sans second modèle ni copie conservée), file de transferts, panneau Journal. Les textes déjà dans un dialogue ouvert restent tels quels jusqu'à sa fermeture.
6. **Porte B (mémoire)** : mêmes mesures qu'en A.3 sur le nouvel exe en français (traductions vides), mesures alternées avec `measure-base.exe` (base, nouveau, base, nouveau). Critère : privée ≤ base + 0,3 Mio, CPU 0 ms, minuteurs 5 → 5. Si dépassé : isole la cause (bundling seul / réglages / module), corrige une fois ; si le budget reste dépassé, arrête-toi, consigne les chiffres et demande à l'utilisateur de trancher. N'ajoute aucune crate pour contourner.
7. Commit `V5.2 Étape B : infrastructure de langue et de formats`.

## 5. Étape C — Textes Slint

1. Enveloppe dans `@tr` tout texte visible ou accessible relevé non enveloppé en A.2.a (français = `msgid`). Ne change pas les `msgid` existants sans raison (une modification casse la traduction sans erreur : voir le test plus bas).
2. Écris `app/lang/<en_US>/LC_MESSAGES/sshclient.po` complet : anglais américain naturel, casse de phrase, orthographe US, vocabulaire cohérent. Glossaire à fixer dans `REPRISE.md` section 4 (≤ 30 lignes), par exemple : session, host key (clé d'hôte), known hosts, tunnel (local / SOCKS), transfer queue, lock/unlock, command palette, side panel. Pluriels avec les formes `@tr` de Slint ; contextes pour les homonymes.
3. Test de complétude dans `app/tests/` (lecteur `.po` minimal écrit dans le test, sans crate, gérant chaînes multilignes et échappements ; scanner `@tr(` minimal des fichiers `.slint`) : tout `msgid` du code existe dans le `.po` ; aucun `msgstr` vide ; aucune entrée « fuzzy » ; mêmes marqueurs de substitution (`{}`, `{0}`, `{n}`) en nombre et en ordre logique entre `msgid` et `msgstr` ; `msgstr` ≠ `msgid` sauf liste blanche explicite (SSH, SFTP, Sentier, noms de touches…) ; aucun `msgid` périmé dans le `.po`.
4. Commit `V5.2 Étape C : traductions des textes Slint`.

## 6. Étape D — Textes Rust, formats, raccourcis

1. **Textes Rust** : table statique dans `app/src/i18n.rs` (ou sous-modules), une clé = une entrée français + une entrée anglais, `match` exhaustif (le compilateur refuse une traduction manquante). Pas de chaîne de format lue dans la table : des fonctions typées avec arguments (pas de désaccord de marqueurs possible). Pluriels par `core::display::plural`. Remplace tous les littéraux visibles relevés en A.2.b, y compris les invites Hello/CredUI, `msgbox`, filtres de fichiers, libellés de menus et de palette (reconstruits à l'ouverture, donc à la bonne langue). Erreurs de `core` : l'application les met en texte par un `match` exhaustif sur les variantes ; un détail variable fourni par Windows reste tel quel après le préfixe traduit. Aucun secret dans les paramètres.
2. **Formats** : tout affichage de taille, débit, date, heure, nombre passe par `core::display` avec les réglages effectifs. Tests : chaque combinaison de réglages, un jeu de valeurs limites, absence de panique.
3. **Raccourcis** : affichage des noms de touches par langue (Maj/Shift, Entrée/Enter, Échap/Esc, Suppr/Del…). La forme ENREGISTRÉE dans `raccourcis.json` ne change pas. La saisie et le chargement acceptent les deux écritures (français et anglais, ASCII insensible à la casse, sans accents) et les ramènent à la MÊME combinaison. Tests : « Ctrl+Shift+P » et « Ctrl+Maj+P » désignent la même combinaison et sont tous deux refusés à l'assignation (raccourci réservé) ; un fichier existant se charge à l'identique ; entrées hostiles sans panique.
4. **Journal** (facultatif, seulement si ≤ 40 lignes) : le panneau affiche des libellés localisés pour les types et résultats CONNUS, le texte brut pour le reste ; le fichier `journal.log` ne change pas.
5. **Formats stockés** : tests « octet pour octet » contre les sorties témoins de A.4, dans les deux langues et avec toutes les combinaisons de réglages : les exports CSV/JSON, `meta.json`, `actions.json`, `raccourcis.json`, `tunnels.json`, la ligne de journal et la partie claire de la sauvegarde sont IDENTIQUES.
6. **Garde-fou** : test qui parcourt `app/src` et `app/ui` et échoue sur un littéral de chaîne contenant des lettres accentuées françaises hors des tables de traduction et d'une liste blanche justifiée (commentaires et noms propres exclus).
7. Commit `V5.2 Étape D : textes Rust, formats et raccourcis`.

## 7. Étape E — Rendu, sécurité d'usage, mesures finales

1. Banc `ui_headless` : rejoue le scénario de captures existant (écrans principaux, Réglages, Actions, Raccourcis, Tunnels, Hôtes connus, Journal, génération de clé, sauvegarde, palette, menus, panneaux, verrouillage, SOCKS, aperçu d'import) en français ET en anglais (États-Unis), clair et sombre, 800×500 et 200 %. Inspecte chaque capture : texte tronqué ou débordant, français restant en mode anglais, anglais en mode français, boutons de dialogue inchangés de place. Corrige, puis supprime toutes les captures.
2. Tests existants de dialogues et de clavier relancés dans les deux langues : défaut sûr, Échap, aucune touche vers le terminal sous un modal.
3. Bascule à chaud : 50 allers-retours français ↔ anglais (et changement de chaque format) avec 1 terminal connecté et la vue Fichiers à 20 000 entrées : mémoire stable (écart ≤ 0,2 Mio entre le 1er et le dernier cycle), minuteurs 5 → 5, aucun message d'erreur.
4. **Porte E (mémoire finale)** : mesures alternées base / nouveau, en français ET en anglais (États-Unis), repos sans connexion, 1 terminal, Fichiers 20 000 : privée ≤ base + 0,3 Mio, CPU 0 ms, minuteurs 5 → 5. Dépassement : même procédure qu'en B.6 (isoler, corriger une fois, sinon arrêter et demander).
5. Commit `V5.2 Étape E : rendu bilingue et mesures`.

## 8. Étape F — Revue indépendante

Deux sous-agents en lecture seule, en parallèle, tableau « V5.2 — revue » dans `REPRISE.md` section 9 :
1. **Sûreté** : `core::display` (débordements, panique, entrées hostiles), analyse des réglages (bornes, valeurs inconnues), module `platform::locale` (`unsafe`), raccourcis (synonymes, contournement du raccourci réservé), formats stockés inchangés, absence de secret dans les textes, état des dialogues.
2. **Qualité de l'anglais** : relecture du `.po` et des tables Rust : cohérence du glossaire, calques du français, orthographe US, ton, ponctuation, pluriels, longueurs.
Corrige ce qui est confirmé ; consigne le reste (section 9) avec sa gravité.

## 9. Étape G — Documentation et clôture

1. `REPRISE.md` : section 2 (état par version), 3 (emplacements), 4 (choix : traductions embarquées, aucune lecture de fichier de langue, langue effective explicite, formats stockés jamais localisés), 5 (sécurité : bloc `unsafe` ajouté et totaux avant/après, entrées bornées), 6 (mesures), 7 (aucune crate ajoutée), 11 (tests manuels : changement de langue Windows avec l'option Automatique, rendu réel en anglais, Hello/CredUI en anglais, formats, 200 % d'échelle), 13 (journal). `MESURES.md` : section « V5.2 », ms cumulées d'abord puis % d'UN cœur. `CLAUDE.md` (≤ 60 lignes) : une règle ajoutée, « Textes visibles : `@tr` (Slint) ou `i18n` (Rust), jamais de littéral en dur ; formats d'affichage par `core::display` ; formats stockés ou exportés jamais localisés ».
2. Build livrable : `cargo build --release --locked` sans feature ; dans `target\release\sentier.exe` : absence de `SSHCLIENT_FAKE_AUTH`, drapeaux PE `C160`, icône de l'exe toujours extraite correctement (ressource intacte), taille notée.
3. Nettoyage : `_sandbox`, captures, `measure-base.exe`, fichiers temporaires.
4. `cargo fmt`, `clippy`, `cargo test --locked` verts ; `Cargo.lock` identique ; totaux `unsafe`/`SAFETY` consignés.
5. Commit `V5.2 Étape G : clôture`, puis tag `v5-2-final`.
6. Rapport final ≤ 10 lignes : GO ou NO-GO par porte (B et E) avec chiffres mémoire base / nouveau (français et anglais), nombre de tests, `unsafe` avant/après, nombre de textes traduits (Slint, Rust), corrections de la revue, ce que l'utilisateur teste à la main, et la phrase de reprise. Rien de plus.
