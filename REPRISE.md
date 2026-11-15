# REPRISE — SshClient

Rapport d'état mis à jour le 2026-11-15 (clôture de la V3, `PROMPT-V3.md`) à partir de
la lecture du code et d'exécutions réelles (rapport V2 du 2026-11-14 conservé et
complété étape par étape). Étiquettes : `[testé]` (un test le prouve, nommé), `[lu]` (vu
dans le code, non testé), `[non vérifié]`. Quand un ancien document contredisait le
code, le code a gagné et l'écart est signalé (section 9).

---

## 1. Identité

- **Nom** : SshClient (`sshclient.exe`).
- **Rôle** : client SSH (terminal) + SFTP (gestionnaire de fichiers « Commander »
  inspiré de WinSCP, sans code WinSCP/PuTTY), natif Windows 10/11 x64, en Rust.
  Remplace à terme `SshSessionManager.ps1`, dont il reprend la logique de sécurité
  (sessions ssh_config, passphrases DPAPI, Windows Hello / mot de passe Windows).
  V2 : groupes/tags/favoris et pastilles, verrouillage et journal, actions et
  raccourcis, ProxyJump et tunnels, clés SSH et known_hosts, sauvegarde chiffrée.
  V3 : correction de failles (RSA retiré, Argon2id renforcé, DLL, CFG, SOCKS
  authentifié, revue indépendante), « Hôtes connus » par session, capture du
  raccourci dans le formulaire d'action, erreurs par fichier dans un job de
  dossier, noms distants non UTF-8, glisser-déposer entrant depuis l'Explorateur.
- **Priorités, ordre strict** : 1. robustesse et sécurité ; 2. RAM et CPU minimaux ;
  3. fonctionnalités ; 4. taille de l'exe.
- **Date du rapport** : 2026-11-15.
- **Version du code** : branche `master` (dépôt git local), tags `v1-baseline` (fin V1)
  et `v2-final` (fin V2, `bf51136`) ; commits « Étape A » à « Étape I » pour la V2,
  « V3 Étape A » à « V3 Étape H » pour la V3 ; version Cargo 0.1.0 ; licence
  `GPL-3.0-only` (imposée par Slint). Retour arrière : `git revert` ou tag `v2-final`.
- **Toolchain** : rustc/cargo 1.100.0 stable MSVC (rustup). Une Rust GNU 1.98 autonome
  est en tête du PATH : en Git Bash, `export PATH="$HOME/.cargo/bin:$PATH"` avant cargo.

### Vérifications exécutées pour ce rapport (2026-11-15, clôture V3)

| Commande | Résultat |
|---|---|
| `cargo fmt --all` | OK |
| `cargo clippy --all-targets -- -D warnings` | OK, 0 avertissement (aussi avec `-p sshclient --features dev-fake-auth`, étape B3) |
| `cargo test --locked` | OK : **251 réussis, 0 échec, 4 ignorés** (V2 : 222 / 3 ; V1 : 161 / 2) |
| `cargo test -p sshclient-platform --features dev-fake-auth` | OK : 9 (dont `fake_auth::tests::modes`) |
| Banc headless `ui_headless` (`--ignored`) | OK, 37 captures V2 + 12 V3, clair/sombre, inspectées, corrigées puis supprimées ; repos 10 s : minuteurs 5 → 5 |
| Bancs `measure_v3` (`--ignored`, release, serveur interne et externe) et application réelle | OK (section 6) |
| Recherche de `unsafe` hors `platform` | aucune occurrence dans `core`, `app`, `stubs` |
| `unwrap`/`expect`/`panic!` hors tests | aucun (seul `testutil`, compilé pour les tests uniquement) |
| Commentaires `SAFETY` dans `platform` (src + tests) | 78 `unsafe`, 78 `SAFETY` ; aucune ligne `unsafe` sans `SAFETY` dans les 4 lignes précédentes |
| Exe livré (`cargo build --release --locked`) | 27 403 776 o ; 0 chaîne de test ; PE `C160` (HIGHENTROPYVA, DYNAMICBASE, NXCOMPAT, Control Flow Guard) — section 5 |
| `cargo audit` / `cargo deny` | audit `cargo audit` 0.23.0 exécuté hors machine le 2026-11-15 : 0 vulnérabilité sur le `Cargo.lock` V3 (649 paquets), 6 avis « non maintenu », 6 identifiants de `deny.toml` confirmés ; `cargo deny check licenses advisories` exécuté par l'utilisateur le 2026-11-15 : « advisories ok, licenses ok » (sections 7 et 9) |

Répartition des 251 tests : `sshclient-core` unitaires 168, `core/tests/sftp.rs` 16,
`core/tests/ssh.rs` 12, `core/tests/tunnel.rs` 3, `sshclient` (app) unitaires 38,
`app/tests/flood.rs` 2, `sshclient-platform` unitaires 8, `platform/tests/vault_dpapi.rs` 1,
`platform/tests/backup_dpapi.rs` 2, `platform/tests/dll_search.rs` 1. Ignorés (bancs
manuels) : `term::render::tests::capture_term_png`, `ui_headless::headless_screens`,
`measure_v2::measure_v2`, `measure_v3::measure_v3`. `platform::fake_auth::tests::modes`
n'est compilé qu'avec `--features dev-fake-auth`.

---

## 2. État par fonction (F1 à F8 du cahier des charges V1)

| F | État | Résumé |
|---|---|---|
| F1 Sessions = blocs Host | **Fait** | |
| F2 Passphrases DPAPI | **Fait** | |
| F3 Hello / mot de passe Windows | **Fait** (Hello réel non vérifié) | |
| F4 Clé d'hôte, authentification | **Fait** (agent réel non vérifié) | |
| F5 Terminal | **Fait** (V2 étape B) | taille de police, scrollback et parallélisme réglables dans « Outils > Réglages… » |
| F6 Fichiers SFTP | **Fait** | glisser-déposer par capture du pointeur (pas `DragArea`/`DropArea`) |
| F7 Onglets, groupes, côte à côte | **Fait** | |
| F8 Thème, interface | **Fait** (DPI multi-écrans non vérifié) | |

Bilan : 8 Fait, 0 Partiel, 0 Non fait, 0 Reporté.

### Fonctions V2 (cahier des charges `PROMPT-V2.md`)

| F | État | Résumé |
|---|---|---|
| V2-F1 Groupes, tags, favoris, pastilles, exports | **Fait** (étape C) | rendu visuel à inspecter à l'étape I |
| V2-F2 Verrouillage manuel/automatique, journal | **Fait** (étape D) | raccourci assignable (étape E) ; Hello réel non vérifié |
| V2-F3 Actions et raccourcis clavier | **Fait** (étape E ; V3 D) | AZERTY réel et rendu à vérifier ; capture dans la fenêtre « Raccourcis » ET dans le formulaire d'action (V3) |
| V2-F4 ProxyJump et tunnels | **Fait** (étape F) | ProxyJump réel et tunnel vers un vrai service non vérifiés |
| V2-F5 Clés SSH et known_hosts | **Fait** (étape G) | installation sur un vrai serveur non vérifiée |
| V2-F6 Sauvegarde chiffrée | **Fait** (étape H) | import d'une vraie sauvegarde d'un autre poste non vérifié |

### Étapes V3 (cahier des charges `PROMPT-V3.md`)

| Étape | État | Résumé (détails : sous-sections citées) |
|---|---|---|
| B1 Retrait de RSA | **Fait** `[testé]` | RUSTSEC-2023-0071 éliminé ; clé RSA refusée avec message clair ; aucun algorithme RSA annoncé (F4) |
| B2 Sauvegarde : Argon2id 64 Mio / 8, mots de passe triviaux | **Fait** `[testé]` | 167 ms ; anciens fichiers 19/2 importables (V2-F6) |
| B3 DLL depuis System32 seulement | **Fait** `[testé]` | `SetDefaultDllDirectories` en tête de `main` (section 5) |
| B4 Durcissement PE | **Fait** `[testé]` | CFG activé et gardé, +0,4 Mo au repos (section 5) |
| B5 SOCKS5 authentifié | **Fait** `[testé]` | RFC 1929 par défaut, identifiants aléatoires ; avertissement Local (V2-F4) |
| B6 Revue indépendante | **Fait** | 22 points corrigés/conformes, 11 consignés (section 9) ; empreinte de `actions.json` (V2-F3) ; aucune mise à jour de correctif disponible |
| B7 Clôture B | **Fait** | section 9 réécrite, `deny.toml` |
| C « Hôtes connus » par session | **Fait** `[testé]` (cœur), interface `[lu]` + capture | V2-F5 |
| D Capture du raccourci dans le formulaire d'action | **Fait** `[testé]` (logique), interface `[lu]` + capture | V2-F3 |
| E Erreurs par fichier dans un job de dossier | **Fait** `[testé]` | F6 ; plus correction de l'annulation pendant la préparation |
| F Noms distants non UTF-8 | **Fait (variante sûre)** `[testé]` | décodeur tolérant non écrit (porte de décision) ; noms marqués, jamais utilisés (section 8) |
| G Glisser-déposer depuis l'Explorateur | **Fait** `[testé]` (cœur), dépôt réel `[non vérifié]` | F6 ; entrant seulement |
| H Clôture | **Fait** | rendu, mesures, exe, rapport |

### Étapes V4 (cahier des charges `PROMPT-V4.md` : interface, fenêtres, icônes)

| Étape | État | Résumé |
|---|---|---|
| A Préparation, base de mesure | **Fait** `[testé]` | tag `v3-final` ; base : 13,6 Mo sans connexion, 19,4 Mo avec 1 terminal, CPU 0 %, minuteurs 5 → 5 |
| B Spike des icônes `Path` | **Fait** — porte **GO** `[testé]` | 60 icônes : +0,37 ms de rendu complet, +0,14 Mio ; nettes dès 14 px de 100 à 200 % |
| C Jeu d'icônes (chantier 1) | **Fait** `[testé]` (galerie inspectée, test d'usage) | `ui/icons.slint` : 55 noms, `Icon` (un `Path`), `IconButton`, `ToolButton` ; tous les symboles texte remplacés |
| D Cadre commun des fenêtres (chantier 6) | **Fait** `[testé]` (clavier réel en headless), Tab `[lu]` | en-tête/corps défilant/pied ; Entrée = choix SÛR, Échap = annuler ; aucune touche vers le terminal sous un modal |
| E Panneau latéral non modal (chantier 2) | **Fait** `[testé]` (état de contrôleur, bornes), glisser de la poignée `[lu]` | Journal, Tunnels, Actions, Hôtes connus ; un à la fois ; 20–50 % ; fermé et vidé au verrouillage, rouvert ensuite |
| F Onglets manipulables (chantier 4) | **Fait** `[testé]` (logique pure aléatoire, glisser réel en headless) | réordonner, déposer sur l'autre groupe, Échap, clic milieu, largeur uniforme + chevrons |
| G Palette de commandes (chantier 3) | **Fait** `[testé]` (classement, clavier réel, verrouillage, confirmation) | Ctrl+Maj+P ; sessions, actions, onglets, commandes ; aucune trace ; 4 096 sessions < 1 ms |

#### V4 G — Palette de commandes (chantier 3)
Fichiers : `core/src/{palette,limits,shortcuts,lib}.rs`, `app/src/controller/{palette,mod,actions,lock,tabs,prefs,wire}.rs`, `app/src/term/input.rs`, `app/ui/{palette,app}.slint`, `app/tests/{ui_state,ui_headless}.rs`.
- `core::palette::rank(query, items, limit)` : pur ; repli d'accents écrit à la main (à â ä á ã å ā ą, ç, é è ê ë…, œ → oe, æ → ae, ß → ss, point suscrit ignoré), insensible à la casse ; sous-chaîne (début de libellé, puis début de mot, puis ailleurs ; à égalité le plus court) puis sous-séquence (la plus compacte) ; tri par (score, indice d'origine) : stable et déterministe ; bornes `MAX_PALETTE_QUERY_CHARS` 128 (le reste ignoré ; contrôles, bidi, largeur nulle, BOM retirés), `MAX_PALETTE_RESULTS` 50, `MAX_PALETTE_ITEMS` 5 000 examinés, libellé examiné sur 512 caractères `[testé]` `palette::tests::{ranking_and_accents, bounds, hostile_queries}` (vide, 10 000 « é », libellé de 1 Mo, contrôles/bidi/NUL, 2 000 requêtes aléatoires, doublons, « İstanbul »).
- Éléments reconstruits à CHAQUE ouverture (raccourcis lus à ce moment : fixes + assignés) et détruits à la fermeture : favoris (« Connecter »), commandes courantes (nouvelle session, verrouiller, côte à côte, nouveau terminal, fermer l'onglet, réglages, journal, tunnels, actions, hôtes connus), onglets ouverts (« Aller à »), sessions (« Connecter », « Fichiers (SFTP) », « Ouvrir dans Windows Terminal »), actions (« Exécuter »), autres commandes (actualiser les statuts, générer une clé, sauvegarde export/import, raccourcis, annuler les actions) ; requête vide = cet ordre. Aucun historique : ni requête ni sélection enregistrée ou journalisée `[lu]` `controller/palette.rs`.
- Exécution par les fonctions EXISTANTES : `open_session` (mêmes vérifications que le double-clic : clé d'hôte, Windows Hello avant une passphrase stockée), `open_in_wt`, `action_run` (confirmation si l'action l'exige), `tab_select`, `lock_now`, `panel_open`, `shortcut(…)`… ; alias disparu entre-temps → « Session introuvable » `[testé]` `ui_state::v4_ui_state` (section `palette_keyboard_confirmation_and_lock` : action confirmée → dialogue de confirmation, aucune action lancée).
- UI `CommandPalette` (instanciée seulement ouverte) : champ focalisé, ↑/↓ bornés (interceptés avant le champ), Entrée, Échap, clic hors de la carte = fermer, icône par type, raccourci à droite, ligne choisie gardée visible ; menu « Affichage > Palette de commandes… (Ctrl+Maj+P) » ; compte comme fenêtre modale (aucune touche vers le terminal, pas d'ouverture par-dessus un dialogue) `[testé]` (saisie au clavier « reglages » + Entrée → Réglages) + captures.
- Raccourci fixe **Ctrl+Maj+P** (`input::Shortcut::Palette`, `fixed_global_key`) : refusé à l'assignation (fixe global) `[testé]` `input::tests::shortcuts_and_ignored` (Ctrl+P et Ctrl+K sans Maj restent au distant), `shortcuts::tests::conflict_classification`.
- Verrouillage : `palette_close` dans `lock_with_reason` (requête, lignes et éléments vidés) ; verrouillée : ni ouverture (raccourci, menu, fonction) ni exécution `[testé]` (même section).
- Microbanc release : 4 096 sessions classées en 0,52–0,71 ms selon la requête (cible ≤ 5 ms) `[testé]` `palette::tests::bench_4096_sessions` (ignoré).

#### V4 F — Onglets manipulables (chantier 4)
Fichiers : `app/src/controller/taborder.rs` (nouveau), `app/src/controller/{tabs,wire,mod}.rs`, `app/ui/{tabs,app}.slint`, `app/tests/{ui_state,ui_headless}.rs`.
- Logique pure `taborder` : `reorder(order, from, to)` (avant l'onglet `to`, `to = n` : à la fin), `move_to_group`, `remove_id` (l'actif passe au voisin), `insert_id` (position bornée, rendu actif) ; indices hors bornes : refus sans effet `[testé]` `controller::taborder::tests::{reorder_basic_and_out_of_bounds, move_to_group_and_empty_group, random_sequences_keep_invariants}` (200 séquences × 300 opérations aléatoires, indices jusqu'à 16 : permutation conservée, aucun doublon, actif toujours un onglet du groupe ou `None` si vide). `tabs.rs::move_to_group` (Déplacer, côte à côte, disposition) passe par ces fonctions ; `tab_reorder`, `tab_drop_other` ; rappel UI : indices négatifs refusés (jamais ramenés à 0) `[testé]` `ui_state::v4_ui_state` (section `tabs_reorder_and_drop_other`).
- Barre d'onglets réécrite : largeur UNIFORME `clamp(largeur / n, 140, 240)` en positions absolues (aucune boucle de mise en page) ; au-delà, défilement horizontal avec chevrons (« Onglets précédents/suivants ») : jamais de rognage silencieux ; contenu : pastille d'état (forme + couleur, `accessible-label`), icône du type, titre (déjà nettoyé, élidé), bouton fermer (infobulle « clic milieu ») `[lu]` + captures.
- Glisser : capture du pointeur par la `TouchArea` de l'onglet, démarrage au-delà de 5 px, onglet fantôme bordé d'accent, repère d'insertion (barre de 3 px), position = `round(x / largeur)` bornée à 0..=n ; relâché sur la barre de l'AUTRE groupe (géométrie absolue passée par `AppWindow`) = « Déplacer vers l'autre groupe » (bandeau « Relâcher : déplacer vers l'autre groupe ») ; pendant le glisser, un `FocusScope` dédié prend le clavier : Échap annule, aucune touche ne part au terminal ; à la fin, le focus revient à la vue active `[testé]` `ui_headless::v4_tab_drag` (vrais évènements pointeur et clavier : ordre inversé après relâchement, Échap → ordre inchangé ; capture inspectée).
- Clic milieu = fermer, avec la même confirmation que Ctrl+Maj+W si transferts actifs (`tab_close`) `[lu]`. Aucun raccourci existant modifié (Ctrl+Maj+T/W/D, Ctrl+Tab) `[testé]` `input::shortcuts_and_ignored`.

#### V4 E — Panneau latéral non modal (chantier 2)
Fichiers : `app/src/controller/panel.rs` (nouveau), `app/src/controller/{actions,keys,lock,tunnels,prefs,wire,mod}.rs`, `app/src/{settings,main}.rs`, `core/src/limits.rs`, `app/ui/{frame,app,journal,tunnels,actions,keys,icons}.slint`, `app/tests/ui_state.rs`.
- Journal, Tunnels, Actions (liste + formulaire) et Hôtes connus sont des panneaux NON modaux à droite de la zone des onglets, qu'ils réduisent (un seul à la fois) ; `PanelFrame` (même API que `DialogFrame` : titre, icône, pied de boutons ; sans voile, sans prise de focus ; pas de bouton « Fermer » dans le pied : × de l'en-tête) ; contenu réorganisé en colonne (liste au-dessus du formulaire, champ de capture du raccourci sur sa propre ligne) : tient dans 320 px, aucun panneau laissé modal `[lu]` + captures (1280×800, 800×500 : panneau de 320 px).
- Bande d'icônes permanente (40 px, 4 `IconButton` à bascule : état actif = fond ET barre d'accent ET `accessible-checked`) ; menu Outils : les entrées Journal/Tunnels/Actions/Hôtes connus ouvrent ou referment le panneau (`App::panel_toggle`) ; toute ouverture (menu, barre d'actions « Modifier », bande) passe par `panel_prepare` : le panneau précédent est fermé et VIDÉ `[testé]` `ui_state::v4_ui_state` (section `side_panel_exclusive_non_modal_and_lock`).
- Largeur : `panel_ratio` de `settings.json`, bornée 20–50 % (`MIN/MAX/DEFAULT_PANEL_RATIO`, `limits::bounded_ratio` : NaN/infini → défaut) et au moins 320 px (`MIN_PANEL_WIDTH_PX`) dans la limite de 50 % ; poignée à capture du pointeur, enregistrée au relâchement par le minuteur monocoup existant (`settings_changed`) `[testé]` `limits::tests::ratios_bounded` (10 000 valeurs aléatoires), `settings::tests::panel_ratio_bounded_on_load` (0,05, −3, 0,99, 1e300, chaîne, null), section `side_panel…` (5,0, −1, NaN).
- Contenu instancié seulement panneau ouvert (`if`) ; fermeture = modèles détruits (`panel_clear_models` : lignes du journal, listes, sources, champs des formulaires, identifiants SOCKS affichés) ; aucune mise à jour périodique (journal et compteurs relus à l'ouverture, sur « Actualiser » et sur évènement de tunnel, comme avant) ; retours asynchrones ignorés si le panneau a été fermé/remplacé ou l'application verrouillée entre-temps (`journal_open`, `kh_refresh`) `[lu]`.
- Clavier : panneau NON modal → `modal_open`/`modal-open` ne le comptent plus (raccourcis et dépôt depuis l'Explorateur restent actifs, la frappe va au terminal) `[testé]` ; Échap dans le panneau (focus dedans) le ferme et rend le focus à la vue active (`panel-open` → `refocus-tick`), sans rien envoyer au distant `[lu]`.
- Verrouillage : `panel_lock` (dans `lock_with_reason`) ferme et vide le panneau, mémorise lequel (et le tunnel sélectionné) ; ouverture impossible verrouillé ; `panel_unlock` (dans `relock_done`) le rouvre, contenu relu, tunnel resélectionné (identifiants SOCKS réaffichés s'il tourne, règle V3) `[testé]` (section `side_panel…` : identifiants, commande d'action et listes vides au verrouillage ; panneau Tunnels rouvert après déverrouillage par le faux authentificateur).
- Mémoire (banc `ui_state::measure_panel_memory`, release) : panneau Journal de 500 lignes ouvert +0,32 Mio ; 2 × 30 cycles ouvrir/fermer : 8,65 puis 8,67 Mio (plateau : caches de glyphes, pas de fuite) `[testé]`.

#### V4 D — Cadre commun des fenêtres internes et défauts sûrs
Fichiers : `app/ui/{frame,dialogs,prefs,actions,shortcuts,tunnels,keys,backup,journal,app,term,files}.slint`, `app/src/controller/{dialogs,actions,tabs,files}.rs`, `app/tests/{ui_state,ui_headless}.rs`.
- `DialogFrame` unique pour TOUTES les fenêtres internes (Réglages, Actions, Raccourcis, Tunnels, Génération de clé, Hôtes connus, Sauvegarde, Aperçu d'import, Journal, dialogue générique, formulaire de session, Propriétés) : voile modal (clic sur le fond sans effet), carte `min(largeur nominale, 90 % de la fenêtre)` et hauteur bornée à la fenêtre − 32 px ; en-tête icône + titre + bouton fermer focalisable (`accessible-label` « Fermer (Échap) ») ; corps dans un `ScrollView` (`content-height = max(visible, min-height du corps)` : jamais rogné, défile) ; pied de boutons `[FrameButton]` (`id`, libellé, primaire, actif) `[lu]` + captures 800×500 et 200 % (`ui_headless::v4_frames`, 22 captures inspectées : aucun contenu rogné, formulaire de session défilant à 200 %) `[testé]`.
- Clavier : Échap = `close()` (annuler/refuser) ; Entrée = `default-button` du cadre (jamais destructif ; "" = aucun pour les formulaires Actions, Tunnels, session) ; les autres touches non consommées par un champ s'arrêtent au cadre ; Tab borné au cadre par deux sentinelles de focus (Tab depuis le dernier bouton → bouton fermer ; Maj+Tab depuis le début → dernier bouton) `[lu]` ; à la fermeture d'un modal, `modal-open` repasse à faux et `refocus-tick` rend le focus au terminal ou à la vue Fichiers du groupe actif (approximation de « là où il était ») `[lu]`.
- Dialogue générique : `DialogSpec::default` (`None` = DERNIER bouton : annuler/refuser), `dialogs::safe_default` (hors bornes → dernier) ; ce bouton est primaire ET focalisé à l'ouverture ; Entrée dans une saisie = bouton 0 (valider), Échap = dernier et champ vidé `[testé]` `ui_state::safe_default_rule`, `ui_state::v4_ui_state` (section `dialog_enter_escape_safe_defaults` : vrais évènements clavier sur la fenêtre headless).
- Revue des dialogues critiques (Entrée/Échap = choix sûr) `[testé]` (règle + évènements clavier) / `[lu]` (spécifications) : clé d'hôte inconnue (`conns.rs`, Annuler), conflit de transfert (`files.rs`, Ignorer), suppressions (fichiers, session, action, tunnel, entrée known_hosts : Annuler), action confirmée (`actions.rs`, Annuler), remplacement à l'import (`ImportDialog` : `default-button: "cancel"`, focus sur Annuler `[testé]`), fermeture d'onglet avec transferts actifs (« Garder l'onglet »), quitter avec transferts (Annuler), collage multi-ligne (Annuler), réaffectation de raccourci (Annuler), installation de clé (Annuler), Déplacer (Annuler) ; seule exception explicite : « Copier vers l'autre panneau » (non destructif, conflits demandés ensuite) garde F5 puis Entrée. Invites de mot de passe/passphrase : Entrée valide, Échap annule et efface `[testé]`.
- **Fuite clavier corrigée** : un dialogue sans champ laissait le focus au terminal → les frappes (dont Entrée) partaient au distant pendant la confirmation. `App::keys_blocked` (modal ouvert ou application verrouillée) : `term_key`, `files_key`, `global_key` consomment la touche sans effet `[testé]` `ui_state::v4_ui_state` (section `keys_blocked_under_modal_and_escape_closes_frames` : touche terminal, F5 Fichiers, Ctrl+Maj+T sous un dialogue → aucun effet, aucun onglet) ; et le cadre prend le focus à l'ouverture.
- Verrouillage : inchangé (ferme et vide tout) `[testé]` `vault::tests::relock_cycle_with_lock_screen`, `controller::backup::tests::*` verts.

#### V4 C — Jeu d'icônes vectorielles
Fichiers : `app/ui/icons.slint`, `app/ui/{tabs,sessions,files,app,actions,dialogs,term,tunnels,theme}.slint`, `app/src/controller/{files,list,tabs,tunnels}.rs`, `app/tests/icons_gallery.rs`.
- `export enum IconName` (55 noms : connecter, déconnecter, terminal, fichiers, dossier, fichier + 3 catégories, lien, avertissement, verrou ouvert/fermé, étoile vide/pleine, plus, fermer, réglages, actions, tunnel, journal, clé, bouclier, sauvegarde, actualiser, recherche, copier, coller, envoyer, recevoir, nouveau dossier, supprimer, renommer, modifier, info, erreur, succès, chevrons bas/droite/gauche, côte à côte, superposé, plus d'options, tri croissant/décroissant, annuler, relancer, palette, dossier parent, ouvrir à l'extérieur, déplacer, 4 pastilles de statut) ; tracés dessinés à la main sur la grille 24×24 (lignes, arcs, rectangles arrondis), contour arrondi `taille × 1,75/24`, pleins seulement pour l'étoile pleine, le disque « joignable » et les points ; aucun jeu tiers, aucune image, aucune police d'icônes `[lu]`.
- `Icon` : UN seul `Path` par icône, tracé choisi par la fonction pure `path-of(name)` (le `commands` d'un `Path` accepte une expression, vérifié à l'étape B) ; `IconButton` (icône seule : `accessible-label`, `accessible-action-default`, infobulle `Tooltip`) ; `ToolButton` (icône + texte, le `Button` standard n'acceptant qu'une image) `[lu]`.
- Remplacements : onglets (type terminal/fichiers, pastille d'état connecté/en cours/déconnecté — forme ET couleur —, fermer), liste des sessions (pastilles ● × … ○ → disque/croix épaisse/points/anneau, chevrons des sections, étoile du favori + infobulle, étoile de la section « Favoris »), vue Fichiers (dossier parent, actualiser, icônes de tri, icône par ligne, chevron de la file, envoi/réception, annuler un transfert, barre d'outils Copier/Déplacer/Dossier/Renommer/Supprimer/Propriétés avec la touche en infobulle, Tout annuler, Relancer), barre d'outils (Sessions, Verrouiller, Côte à côte), « + » des actions, écran de verrouillage, bandeau « Reconnecter », barre d'état (tunnels), état des tunnels ; plus aucun symbole texte/emoji servant d'icône dans `ui/*.slint` `[lu]` + captures.
- Fichiers : `files.rs::file_icon` (non UTF-8 → avertissement, lien, dossier, puis `file_category` : table bornée d'extensions texte/archive/image, comparaison ASCII sans casse, dernière extension ≤ 8 octets, aucune allocation) `[testé]` `controller::files::tests::file_icons_by_kind_and_extension` (noms vides, `.bashrc`, extension trop longue, 100 000 caractères, bidi/NUL).
- Tests : `icons_gallery::icon_names_all_used_or_reserved` (chaque nom utilisé par un `.slint` ou le Rust, sinon dans la liste `RESERVED` ; la galerie les montre tous) `[testé]` ; `icons_gallery::icon_gallery` (banc ignoré : 55 icônes à 16/20/24 px, 100 et 150 %, clair et sombre) inspecté `[testé]` (icône « fichiers » redessinée : trop proche de « copier »).
- Correction au passage (défaut V3 vu sur les captures) : la largeur d'un onglet n'était portée que par son rectangle intérieur → l'onglet suivant recouvrait le bouton de fermeture.

#### V2-F6 — Sauvegarde chiffrée (export / import)
Fichiers : `core/src/backup.rs`, `app/src/controller/backup.rs`, `app/ui/backup.slint`, `platform/tests/backup_dpapi.rs`.
- Format : en-tête `SSHCBK\0\x01` | version (1) | mémoire KiB | itérations | parallélisme | sel 16 o | nonce 12 o, AUTHENTIFIÉ comme données associées, puis ChaCha20-Poly1305 (crate RustCrypto `chacha20poly1305`) ; clé de 32 o dérivée par Argon2id (`argon2` ; défaut de l'EXPORT V3 : 64 Mio / 8 itérations / parallélisme 1, ~167 ms mesurés ; V2 : 19 Mio / 2), sel et nonce aléatoires à chaque export (`getrandom`) `[testé]` `backup::tests::roundtrip_and_no_plaintext`.
- Import : lecture bornée (8 Mio), paramètres KDF validés AVANT toute dérivation (hors bornes → refus immédiat), mauvais mot de passe / un octet modifié n'importe où / tronqué / version inconnue → même message générique `[testé]` `backup::tests::{tampering_truncation_wrong_password_same_message, bounds_checked_before_derivation}` (chaque octet du fichier modifié tour à tour). Mot de passe 12–256 octets ; V3 : à l'export, refus des mots de passe triviaux (uniquement des chiffres, < 5 caractères distincts), l'import n'applique que la longueur (anciens fichiers) `[testé]` `backup::tests::trivial_passwords_refused_for_new_exports` ; fichier aux paramètres V2 (19 Mio / 2) toujours importable `[testé]` `backup::tests::import_old_v2_parameters` ; saisi deux fois à l'export, copié dans un `SecretString` (champs vidés) `[testé]`.
- Contenu : sessions gérées (champs structurés `alias, hostname, port, user, identityfile`, plutôt que le texte brut des blocs : chaque champ repasse par la validation de ssh_config à l'import), `meta.json`, `actions.json`, `raccourcis.json`, `tunnels.json`, `settings.json` sans position de fenêtre, passphrases du coffre (déchiffrées pour l'export, REPROTÉGÉES DPAPI à l'import) ; clés privées NON exportées (dit dans le dialogue) ; chemins sous le profil exportés en `~/…` et réexpansés vers le profil courant `[testé]` `backup::tests::home_paths`, `controller::backup::tests::export_import_with_conflicts_invalid_items_and_reprotection`.
- Clair sérialisé dans un tampon alloué une seule fois (taille calculée d'avance, aucune copie résiduelle par réallocation) et effacé (`SecretBytes`, `ZeroizeOnDrop`) ; aucun fichier temporaire en clair ; recherche binaire : aucune passphrase de test en clair (UTF-8 et UTF-16) dans le bac à sable, vrai DPAPI `[testé]` `backup_dpapi::dpapi_secrets_reprotected_after_import`.
- Mémoire : 3 dérivations Argon2id de 64 Mio → mémoire privée revenue au niveau d'avant (< 8 Mio d'écart) `[testé]` `backup_dpapi::argon2_memory_released_after_derivation`.
- Accès : Windows Hello, sinon mot de passe Windows (3 essais), avant l'export et avant l'import (`verify_identity`) `[lu]` ; faux authentificateur `[testé]`.
- Aperçu d'import : un élément par session, action, tunnel, passphrase, plus « raccourcis » et « réglages » ; nouveau = coché, existant = décoché (ignorer) ou coché (remplacer), rejeté par les validateurs = non cochable ; actions importées TOUJOURS avec confirmation (raccourci vidé, à réassigner) et signalées ; `config` sauvegardé (`config.bak-*`) puis écritures atomiques ; journal « sauvegarde exportée/importée » `[testé]` (test applicatif ci-dessus) ; UI `[lu]`.
- Export : jamais d'écrasement silencieux (fichier existant → choisir un autre nom).

#### V2-F5 — Clés SSH et gestion de `known_hosts`
Fichiers : `core/src/{keygen,known_hosts_edit}.rs`, `platform/src/secfile.rs`, `app/src/controller/keys.rs`, `app/ui/keys.slint`, `core/tests/ssh.rs`.
- Génération ed25519 dans le processus (`ssh-key`, aléa système `getrandom::SysRng`), format OpenSSH, passphrase facultative (KDF bcrypt standard d'OpenSSH), copiée dans un `SecretString` et champs vidés aussitôt ; nom de fichier validé (`[A-Za-z0-9._-]`, 64 max, sans `.`/`-` initial, ni `.pub`/`.ppk`), jamais d'écrasement (ni de la privée ni du `.pub`), commentaire nettoyé ; empreinte SHA256 affichée `[testé]` `keygen::tests::generate_with_and_without_passphrase_and_reload` (relue par `keys::read_key_file` avec/sans/mauvaise passphrase, `.pub` revalidé, empreinte recalculée par `ssh-key` ; `ssh-keygen` non utilisé), passphrase absente des fichiers `[testé]`.
- Clé privée créée directement avec une DACL PROTÉGÉE « utilisateur courant seul » (`D:P(A;;FA;;;<SID>)`, `CreateFileW` + `CREATE_NEW`) `[testé]` `secfile::tests::private_file_has_user_only_dacl_and_never_overwrites`.
- Option : renseigner `IdentityFile` de la session sélectionnée (enregistrement standard de la session) et enregistrer la passphrase dans le coffre DPAPI APRÈS vérification Windows Hello (refus → non enregistrée, signalé) `[lu]` `keys.rs::keygen_generate`.
- Installation de la clé publique (menu contextuel d'une session) : `.pub` lu (≤ 8 Kio) et validé strictement (`^ssh-ed25519 [A-Za-z0-9+/=]{1,200}( [A-Za-z0-9._@+-]{0,64})?$` + décodage réel), refus de guillemets, sauts de ligne, `;`, `$(…)`, options `command=` `[testé]` `keygen::tests::hostile_public_lines_refused` ; script `sh` FIXE (umask 077, `~/.ssh` 700, `authorized_keys` 600, `grep -qxF … ||` ajout), clé insérée par échappement entre apostrophes testé, jamais interpolée brute `[testé]` `keygen::tests::install_script_exact_bytes_and_escaping` (octet pour octet) ; confirmation avec empreinte, `exec` sur la session (partagée ou à usage unique), résultat en barre d'état et journal `[lu]` ; idempotence `[testé]` `ssh::install_public_key_idempotent` (VRAI script exécuté par le `sh` de Git pour Windows avec HOME dans le bac à sable : deux installations = une ligne).
- « Hôtes connus » (`<ssh-dir>\known_hosts`) : liste (hôtes/motifs, type, empreinte SHA256, ligne, marqueur), lignes invalides non listées mais conservées, rattachement aux alias (clair, `[hôte]:port`, motifs à jokers, haché `|1|` par HMAC-SHA1), filtre `[testé]` `known_hosts_edit::tests::list_fingerprints_and_aliases`. Suppression : confirmation, relecture et vérification que la ligne n'a pas changé, sauvegarde `.bak-*` (rotation 10), réécriture atomique préservant OCTET POUR OCTET les autres lignes (CRLF/LF, commentaires, invalides, dernière ligne sans fin de ligne) ; ligne à plusieurs hôtes : « retirer seulement cet hôte » ou « toute la ligne » avec avertissement ; `@revoked`/`@cert-authority` affichées, non supprimables `[testé]` `known_hosts_edit::tests::{removal_preserves_other_lines_byte_for_byte, file_removal_backup_rotation_and_hostile_input}` (fichier absent, énorme, aléatoire). **V3 C — sources multiples** : liste déroulante « Fichier » : le `known_hosts` du dossier ssh (toujours, même absent, jamais créé), puis chaque `UserKnownHostsFile` DISTINCT (casse et séparateurs ignorés) désigné par une session résolue, seulement s'il existe et est un fichier ordinaire (ni dossier, ni lien), chemins réseau `\\…` refusés, ≤ 16 sources (`MAX_KNOWN_HOSTS_SOURCES`) ; fichiers écartés comptés en barre d'état ; rattachement aux alias limité aux sessions qui utilisent CE fichier ; mêmes opérations (liste, filtre, suppression avec sauvegarde `<nom>.bak-*` dans le dossier du fichier, réécriture atomique) `[testé]` `known_hosts_edit::tests::sources_per_session_files` (fichier propre, absent, énorme → lecture refusée, partagé par 2 sessions, dédoublonné par casse, dossier, réseau, plafond 16, suppression octet pour octet dans un fichier de session) ; interface `[lu]` `controller/keys.rs::kh_refresh`, `ui/keys.slint`.
- **Correction de sécurité (V1)** : `platform::auth::token_user` renvoyait une COPIE du tampon `TOKEN_USER` ; le pointeur `User.Sid` désignait alors le tampon d'origine libéré (lecture après libération dans `same_user`, vérification du mot de passe Windows). Le tampon d'origine (aligné) est maintenant renvoyé tel quel `[lu]` `auth.rs` ; utilisé aussi par `secfile::current_user_sid` `[testé]`.

#### V2-F4 — ProxyJump et tunnels
Fichiers : `core/src/{jump,socks,tunnel}.rs`, `core/src/ssh/client.rs` (`connect` en chaîne, `connect_over`, `direct_tcpip`, fermeture en cascade), `app/src/controller/{conns,tunnels,sessions}.rs`, `app/ui/tunnels.slint`, serveur de test (`direct-tcpip` vers 127.0.0.1 seulement), `core/tests/{ssh.rs,tunnel.rs}`.
- ProxyJump : liste `[user@]hôte[:port]` (IPv6 entre crochets) ou alias, `none`, ≤ 4 sauts ; boucles (même hôte:port, cible parmi les sauts, alias qui se désigne) refusées ; saut ayant lui-même un ProxyJump/ProxyCommand refusé (pas d'imbrication) ; saut non déclaré = nom d'hôte brut `[testé]` `jump::tests::{parsing, chains_loops_nesting_unknown}`.
- Chaque saut : connexion complète (authentification, known_hosts, TOFU), puis canal `direct-tcpip` vers le suivant ou la cible, sur lequel la session suivante est négociée ; budget 30 s par saut (négociation+auth) et 30 s pour ouvrir le canal ; la fermeture de la cible ferme les sauts ; erreurs préfixées « saut N (hôte:port) », refus de clé d'hôte gardant leur type `[testé]` `ssh::proxy_jump_chains` (1 saut avec shell et SFTP, 2 sauts avec exec, 5 sauts refusés, clé d'hôte inconnue refusée et CHANGÉE au saut, saut muet → délai, fermeture en cascade) ; résolution dans l'appli et « Détails » (chaîne des sauts ou erreur) `[lu]`. ProxyCommand : toujours refusé avec « Ouvrir dans Windows Terminal ».
- Tunnels `tunnels.json` (`id, nom, session, type ("local"|"socks"), port_local, cible, port_cible`) ≤ 16, cible `^[A-Za-z0-9._-]+$` (sans `-` initial) ou IPv4, ports 1–65535 `[testé]` `tunnel::tests::validation_and_file`.
- Écoute sur 127.0.0.1 UNIQUEMENT, port local vérifié libre au démarrage (« déjà utilisé »), démarrage manuel seulement ; ≤ 64 connexions simultanées (la 65e est fermée aussitôt et comptée) ; copie bidirectionnelle à tampons fixes (32 Kio par sens) ; arrêt du tunnel = accepteur fermé et toutes les connexions coupées ; fermeture de la connexion SSH = arrêt du tunnel `[testé]` `tunnel::local_tunnel_echo_limits_and_stop` (écho, 1 Mo, port occupé, pas d'IPv6, 64+1, arrêt avec connexions actives), `tunnel::socks_valid_hostile_and_churn` (SOCKS IPv4 et domaine, hôte injoignable, 40 entrées aléatoires/tronquées, client muet sans blocage des autres, 1 000 connexions ouvertes/fermées sans accumulation, fermeture SSH).
- SOCKS5 (`core::socks`) : CONNECT seul, IPv4 ou nom de domaine transmis tel quel (aucune résolution DNS locale), IPv6 refusé (réponse 0x08), autres commandes refusées (0x07), négociation ≤ 2 112 octets (V2 : 600) et ≤ 10 s `[testé]` `socks::tests::{valid_ipv4_and_domain, refusals_with_proper_reply, random_and_oversized_never_panic}`.
- **V3 B5 — SOCKS authentifié par défaut** : RFC 1929 (méthode 0x02) ; identifiants ALÉATOIRES à chaque démarrage (`getrandom`, 16 et 24 caractères alphanumériques par tirage sans biais), `SocksAuth` (`SecretString`, `Debug` masqué, pas de `Clone`) tenu par le tunnel en marche et ses connexions seulement, détruit à l'arrêt ; comparaison en temps constant (`subtle::ConstantTimeEq`, les deux champs toujours comparés et combinés par `&`, seule la longueur publique court-circuite) `[lu]` `socks.rs::SocksAuth::matches` ; 3 échecs par connexion puis fermeture (réponse `[1, 1]` à chaque échec ; écart volontaire à la RFC qui ferme dès le 1er échec, demandé par le cahier des charges) ; méthode « sans authentification » refusée (`[5, 0xFF]`) quand `auth` est vrai, et 0x02 refusée par un tunnel sans authentification `[testé]` `socks::tests::{generated_credentials, rfc1929_good_bad_and_no_auth_refused, rfc1929_hostile_bytes}` (bons/mauvais identifiants, préfixe/suffixe, 3 échecs, version invalide, troncature à chaque octet, champs de 255 octets dans le budget, au-delà refusé, 300 entrées aléatoires), `tunnel::socks_authenticated_end_to_end` (vrai tunnel : relais avec bons identifiants, 3 mauvais → fermeture, sans authentification refusé, identifiants absents de `tunnels.json` et du journal écrits dans le bac à sable (recherche binaire), plus aucune référence aux identifiants après l'arrêt).
- `tunnels.json` : champ `auth` (absent = VRAI ; Local toujours vrai) `[testé]` `tunnel::tests::validation_and_file`. Fenêtre : case « Sans authentification » décochée par défaut, avertissement visible (rouge si cochée ; « Firefox gère l'authentification SOCKS5 ; Chrome ne la gère pas »), identifiants affichés en texte non sélectionnable tant que le tunnel sélectionné tourne (aucun bouton de copie, jamais au presse-papiers), vidés à l'arrêt, à la fermeture de la fenêtre et au verrouillage (réaffichés au déverrouillage) ; tunnels Local : « Attention : tout compte de cet ordinateur peut utiliser ce port. » `[lu]` `controller/tunnels.rs::refresh_tunnels_window`, `lock.rs::lock_with_reason`, `ui/tunnels.slint`. Limite : les copies `SharedString` de Slint ne sont pas effaçables (section 5).
- UI : fenêtre « Tunnels » (Outils > Tunnels…) : liste, état, ports écoutés, connexions actives/total/refusées (lus à l'ouverture et sur « Actualiser », pas de minuteur), Démarrer/Arrêter ; « N tunnel(s) actif(s) » dans la barre d'état ; connexion de la session réutilisée ou ouverte au besoin (mêmes règles d'authentification) et gardée tant qu'un tunnel l'utilise ; journal démarrage/arrêt `[lu]`.
- Piège rencontré : le serveur de test renvoyait en écho les données de TOUS les canaux (shell), y compris `direct-tcpip` → bannière SSH dupliquée (« Bad packet size ») ; corrigé dans le serveur de test (aucun défaut côté client).

#### V2-F3 — Actions (commandes en un clic) et raccourcis clavier
Fichiers : `core/src/{actions,shortcuts}.rs`, `core/src/ssh/exec.rs`, `platform/src/hotkey.rs`, `app/src/controller/{actions,conns,tabs,files}.rs`, `app/ui/{actions,shortcuts,app}.slint`, serveur de test (`core/tests/common/mod.rs` : `exec`).
- `actions.json` `{version, actions: [{id, nom, type ("distante"|"locale"), session, commande, arguments, delai_s, confirmer, raccourci}]}` (`arguments` ajouté : champs séparés pour les actions locales) ; ≤ 64 actions, nom ≤ 64 caractères, commande ≤ 4096 octets sans NUL, délai borné 5–600 s ; fichier corrompu/hostile/énorme : quarantaine ou entrées écartées et comptées `[testé]` `actions::tests::{validation_bounds, corrupt_hostile_files}`.
- Toute NOUVELLE action (création, duplication) reçoit `confirmer = true` ; décochable ensuite par l'utilisateur `[testé]` `actions::tests::new_actions_always_confirm_and_roundtrip`. Confirmation montrant la commande avant exécution `[lu]`.
- Résultat silencieux : barre d'état « « nom » : code N — première ligne » (≤ 200 caractères, sortie nettoyée : séquences CSI/OSC et contrôles retirés) ; clic sur le message → détails ≤ 4 Kio `[testé]` `actions::tests::output_cleaning_and_summary` ; `[lu]` `controller/actions.rs`.
- Distante : canal `exec` sur la connexion partagée de la session si ouverte, sinon connexion à usage unique (`connect_background` : mêmes règles d'authentification, known_hosts, TOFU, Hello pour une passphrase stockée) fermée après l'action si aucun onglet ne l'utilise ; délai global, annulation (« Outils > Annuler les actions en cours »), sortie bornée `[testé]` `ssh::exec_exit_codes_truncation_timeout_cancel` (code 3, sortie de 1 Mio tronquée à 4 Kio, serveur muet → délai, annulation, connexion intacte) ; usage unique `[lu]`. Aucun mot de passe sudo stocké ni demandé (texte d'aide dans le formulaire).
- Locale : `tokio::process::Command` (exécutable + arguments, AUCUN shell sauf si l'exécutable choisi en est un), `CREATE_NO_WINDOW`, stdin/stdout/stderr nuls (seul le code de retour), tuée au délai et à l'annulation (`kill_on_drop`) `[testé]` `actions::tests::local_exit_code_timeout_and_cancel` (`cmd.exe /c exit 3` → 3 ; délai ; annulation ; exécutable introuvable).
- Session introuvable : bouton désactivé (infobulle « session introuvable ») et refus avec message `[lu]`.
- UI : barre d'actions rapides en bas de la vue principale (un bouton par action, infobulle avec type/session/raccourci, désactivé si session introuvable, masquée quand verrouillé car dans la vue déverrouillée), bouton « ＋ », clic droit Modifier/Dupliquer/Supprimer ; fenêtre « Actions » (liste, formulaire, Tester, Enregistrer, Supprimer) ; menu Outils : « Gérer les actions… », « Raccourcis clavier… », « Annuler les actions en cours » `[lu]`.
- Raccourcis : texte canonique `Ctrl+Alt+Maj+Win+<Touche>` ⇄ combinaison (touche seule, F1–F24, Ctrl+Alt, Win, Tab/Échap/Entrée, noms français), évènement Slint → combinaison (Ctrl+lettre en caractère de contrôle, Maj+Tab, AltGr = Ctrl+Alt+caractère) `[testé]` `shortcuts::tests::{text_roundtrip, from_slint_events}`.
- Conflits à chaque assignation : (1) déjà assigné → « Réaffecter » ; (2) fixe V1 global/terminal → refus, fixe de la vue Fichiers → avertissement ; (3) produit un caractère (touche seule, Maj+touche, AltGr) → « Utiliser quand même » ; (4) sonde `RegisterHotKey` + `UnregisterHotKey` immédiat (thread, sans fenêtre) → avertissement `[testé]` `shortcuts::tests::conflict_classification`, `hotkey::tests::probe_detects_registered_combination` (vrai raccourci Ctrl+Alt+Maj+Win+F23 enregistré par le test, libéré par `Drop`) ; revérification au chargement (conflits bloquants vidés avec message) `[testé]` `shortcuts::tests::bindings_file_and_recheck`, `controller::actions::tests::assignments_recheck_and_reassign`.
- `raccourcis.json` (commandes internes : verrouiller, actualiser-statuts (défaut F5), nouvelle-session, connecter, ouvrir-sftp) ≤ 128 entrées ; raccourcis d'actions dans `actions.json` `[testé]`.
- Déclenchement : fixes V1 d'abord, puis assignés ; dans un terminal ou la vue Fichiers après ses fixes ; dans un terminal ou un champ, seulement Ctrl (hors AltGr) ou touche F ; ignorés si verrouillé ou si une fenêtre modale est ouverte `[testé]` `shortcuts::tests::trigger_rule_and_priority` ; routage `[lu]` `tabs.rs::{term_key, global_key}`, `files.rs::files_key`. Correction au passage : F5 dans la vue Fichiers reste « copier » (l'étape C l'avait capté avant la vue).
- Capture : champ en lecture seule dans la fenêtre « Raccourcis clavier » (clic puis combinaison ; Tab, Échap, Entrée capturés), boutons Effacer / Annuler la capture `[lu]`. **V3 D** : le formulaire d'action contient le MÊME champ `CaptureField` (Effacer, Annuler la capture, Échap annule la capture avant de fermer) ; conflits 1 à 4 identiques (`ActionsState::form_conflicts` → `classify`, sonde `RegisterHotKey`), « Réaffecter » mémorisé et appliqué seulement à « Enregistrer » (`apply_form_shortcut`), comme tout le formulaire ; nouvelle action = propriétaire `Action(0)` jamais attribué ; duplication sans raccourci `[testé]` `controller::actions::tests::form_capture_assign_clear_conflict_and_duplicate` ; interface `[lu]` `ui/actions.slint`. Libellé « Exécutable (chemin complet …) » (chemin absolu exigé depuis B6).

#### V2-F2 — Verrouillage manuel et automatique, journal local
Fichiers : `core/src/{idle,journal,vault}.rs`, `app/src/controller/lock.rs`, `app/src/main.rs` (crochet d'activité), `app/ui/{journal,dialogs,app,prefs}.slint`, `app/src/controller/conns.rs` (événements).
- « Verrouiller maintenant » : bouton « 🔒 Verrouiller » de la barre d'outils et menu Fichier `[lu]` ; raccourci assignable à l'étape E.
- Verrouillage automatique : réglage 0 (désactivé) à 240 min, défaut 10, borné côté UI et contrôleur `[testé]` `settings::prefs_bounds` ; automate `core::idle` : l'activité ne fait qu'horodater, UN minuteur monocoup (`slint::Timer` unique, `start` le remplace) armé pour l'échéance et réarmé pour le temps restant s'il y a eu activité, générations périmées ignorées, nombre d'armements stable au repos `[testé]` `idle::tests::{auto_lock_after_inactivity, activity_postpones_deadline_with_one_rearm, manual_lock_unlock_disabled_and_stale_timers, at_rest_arms_are_stable}`.
- Activité : tout évènement winit clavier/souris (touche, clic, molette, déplacement) via `slint::winit_030::WinitWindowAccessor::on_winit_window_event` → horodatage `[lu]` `main.rs`.
- Verrouillé : `Vault::lock` (aucun clair n'est jamais gardé : chaque lecture redéchiffre par DPAPI), écran de verrouillage par-dessus tout, formulaires/dialogues/Réglages/Journal masqués (propriétés conservées, passphrase et saisie masquée effacées), menus désactivés, clavier global inactif, rendu terminal suspendu, pastilles et minuteur de statut suspendus ; connexions, transferts et état des terminaux conservés `[lu]` `lock.rs::lock_with_reason`, `tabs.rs::render_tab`, `list.rs::can_run_background`. Déverrouillage : Hello puis mot de passe Windows, mêmes automates qu'à l'ouverture (3 échecs → fermeture), « Ouvrir en mode verrouillé » si Hello indisponible `[testé]` `vault::tests::relock_cycle_with_lock_screen` (automate + coffre) ; réel `[non vérifié]`.
- Journal `<data>\journal.log` : `horodatage | type | alias | résultat`, champs neutralisés (contrôles → espace, `|` → `¦`), ligne ≤ 512 o, rotation à 1 Mio vers `journal.log.1`, file bornée (256) : événement perdu compté puis signalé `[testé]` `journal::tests::{neutralization_and_truncation, rotation_keeps_one_copy, full_queue_counts_lost_events, no_secret_and_tail_bounds}`. Événements écrits : connexion ok/échec, déconnexion, clé d'hôte acceptée/refusée, verrouillage (manuel/automatique), déverrouillage (ouverture, ok, échecs) `[lu]` ; action, tunnel, sauvegarde : étapes E, F, H. L'API n'accepte que type/alias/résultat : aucune commande, passphrase, mot de passe ni contenu de terminal.
- Fenêtre « Journal » (Outils > Journal…) : 500 dernières lignes, lecture bornée hors thread UI, lecture seule, nombre d'événements perdus affiché `[lu]`.

#### V2-F1 — Groupes, tags, favoris, pastille de statut, exports
Fichiers : `core/src/{meta,reach,export}.rs`, `app/src/controller/list.rs`, `app/src/controller/sessions.rs`, `app/ui/sessions.slint`, `app/ui/dialogs.slint` (formulaire), `app/ui/app.slint` (menus), `platform/src/filedialog.rs` (`save_file`).
- `<data>\meta.json` (`{version, sessions: {alias: {favori, groupe, tags}}}`), jamais dans `ssh_config` ; lecture bornée (1 Mio, 4096 entrées), entrées invalides écartées et comptées, fichier corrompu/trop gros mis en quarantaine, octets aléatoires sans panique `[testé]` `meta::tests::hostile_corrupt_and_huge_files`.
- Noms ≤ 64 caractères sans contrôle, tags ≤ 16 × 32 caractères (sans `,` ni `#`), doublons retirés ; valeurs piégées (`=cmd`, `+1`, `-x`, `@a`, `"`, `;`) conservées telles quelles (neutralisées à l'export) `[testé]` `meta::tests::tags_and_names_validation`.
- Renommer/supprimer une session met `meta.json` à jour dans la même opération (tâche bloquante), alias disparus purgés à l'enregistrement, ignorés à l'affichage `[testé]` `meta::tests::roundtrip_rename_delete_purge`, `controller::sessions::tests::meta_follows_rename_and_delete`, `controller::list::tests::favorites_first_then_groups_then_ungrouped`.
- Liste : section « ★ Favoris » en tête, puis groupes (ordre alphabétique), puis « Sans groupe » ; sans favori ni groupe, aucune section ; sections repliables (clic sur l'en-tête) ; recherche texte + jetons `#tag` (tous requis) `[testé]` `list::tests::*` ; étoile cliquable et menu contextuel « Ajouter/Retirer des favoris » ; champs Groupe/Tags/Favori dans le formulaire `[lu]`.
- Pastille de statut : TCP vers `HostName:Port` résolus (`resolve`), délai 3 s, 8 en parallèle, ≤ 500 hôtes (au-delà : non testé), ProxyJump/ProxyCommand → « non testé » ; forme ET couleur distinctes (● joignable, × injoignable, ○ non testé, … en cours) et `accessible-label` « Statut : … » `[testé]` `reach::tests::reachable_unreachable_not_tested_and_bounds`, `reach::tests::cancel_and_labels` (boucle locale uniquement) ; délai par hôte `[lu]` (`tokio::time::timeout`). Déclenchement : à la première ouverture de la liste après déverrouillage, menu « Affichage > Actualiser les statuts », F5 hors terminal/vue Fichiers (F5 garde son sens V1 dans Fichiers et va au distant dans un terminal) `[lu]`. Série précédente annulée par jeton, résultats périmés ignorés (génération), mise à jour en place de la ligne `[lu]` `list.rs`.
- Actualisation périodique facultative : réglage « minutes, 0 = jamais » (défaut 0, borne 1440), UN minuteur monocoup armé à la fin d'une série, jamais de test si l'application n'est pas déverrouillée `[lu]` `list.rs::arm_status_timer` ; bornes `[testé]` `settings::prefs_bounds`.
- Exports (menu « Fichier > Exporter la liste > CSV… / JSON… ») : colonnes `alias, hostname, port, user, identityfile, groupe, tags, favori` (valeurs du bloc Host géré, pas les valeurs résolues), aucune passphrase ; CSV RFC 4180 (CRLF, guillemets doublés), UTF-8 avec BOM, neutralisation des formules (`=`, `+`, `-`, `@`, tabulation, CR → apostrophe) `[testé]` `export::tests::csv_formula_injection_and_quoting`, `export::tests::json_is_valid_and_has_no_secret_fields` ; boîte « Enregistrer sous », confirmation avant écrasement, écriture atomique `[lu]` `list.rs::export_list`.

### F1 — Sessions = blocs Host de ssh_config
Fichiers : `core/src/ssh_config/{doc,lex,pattern,edit,validate,store,resolve}.rs`,
`app/src/controller/sessions.rs`, `app/ui/dialogs.slint` (SessionForm), `platform/src/replace.rs`.
- Modèle sans perte, aller-retour octet pour octet (CRLF, LF, BOM, commentaires, Include,
  Match, `Host *`, multi-alias, inconnues) `[testé]` `doc::round_trip_variants`, `doc::eol_detection`, `doc::random_never_panics`.
- Seuls les blocs à alias unique sans joker sont gérables `[testé]` `doc::sessions_and_management`, `edit::duplicate_alias_blocks_are_not_managed`.
- Édition ciblée (seuls HostName/Port/User/IdentityFile), insertion avant `Host *`/`Match`,
  suppression `[testé]` les 10 tests `edit::*` (dont `edit_only_port_changes_one_line`, `insert_before_generic_block`, `create_then_delete_restores_original`).
- Chemins avec espaces et accents `[testé]` `edit::rename_and_add_missing_directives` (« Zoé Ü », guillemets), `store::creates_dir_and_file_when_missing` (« dossier é avec espaces »).
- Écriture sûre : relecture/détection de modification concurrente, contrôle de portée,
  sauvegarde `config.bak-*`, 10 gardées, restauration si la relecture diffère `[testé]` `store::*` (8 tests).
- `ReplaceFileW` avec DACL identique avant/après `[testé]` `platform::replace::tests::replace_preserves_custom_dacl`.
- Validation des saisies `[testé]` `validate::*` (4 tests).
- Résolution OpenSSH (première valeur, `*` `?` `!`, Include relatif + jokers, jetons `%d %u %h %r %%`) `[testé]` `resolve::*` (17 tests).
- `Match` ignoré avec avertissement visible `[testé]` `resolve::match_is_ignored_with_warning` ; affichage dans « Détails » `[lu]` `sessions.rs`.
- ProxyJump/ProxyCommand → refus + « Ouvrir dans Windows Terminal » (aussi au menu contextuel) `[lu]` `conns.rs:50`, `sessions.rs:313` ; résolution des directives `[testé]` `resolve::proxies_and_misc_directives`. Lancement réel de `wt.exe` `[non vérifié]` (interdit pendant les tests).
- Liste avec recherche, formulaire, bouton Parcourir `[lu]` ; rendu visuel inspecté lors du banc headless de l'étape H (banc ignoré, non relancé ici).

### F2 — Passphrases chiffrées DPAPI
Fichiers : `core/src/vault.rs`, `platform/src/dpapi.rs`, `core/src/secret.rs`.
- `secrets.json` indexé par chemin normalisé (casse, séparateurs) `[testé]` `vault::normalization`.
- Aller-retour, suppression conditionnelle (dernière session utilisant la clé) `[testé]` `vault::roundtrip_and_conditional_removal`.
- Aucun clair sur disque (recherche UTF-8 et UTF-16 dans le bac à sable) `[testé]` `vault::plaintext_never_on_disk`, `vault_dpapi::dpapi_vault_roundtrip_and_no_plaintext` (vrai DPAPI).
- DPAPI portée utilisateur, `CRYPTPROTECT_UI_FORBIDDEN` `[lu]` `dpapi.rs:52,65` ; aller-retour réel `[testé]` `dpapi::tests::roundtrip_and_garbage`.
- Coffre verrouillé : tout refusé `[testé]` `vault::locked_vault_refuses_everything`.
- Champ vide = conserver, case « Oublier la passphrase » `[lu]` `dialogs.slint`, `sessions.rs`.
- Format compatible avec l'outil PowerShell (`{ chemin: hex(DPAPI(UTF-16LE)) }`) `[lu]` `vault.rs` ; compatibilité avec un vrai fichier de l'outil PowerShell `[non vérifié]`.

### F3 — Contrôle d'accès Windows Hello / mot de passe Windows
Fichiers : `core/src/access.rs` (automates), `platform/src/auth.rs`, `app/src/controller/lock.rs`, `app/ui/dialogs.slint` (LockScreen).
- Automate d'ouverture (OK / refus → [Réessayer][Mot de passe][Quitter] / indisponible → [Mot de passe][Mode verrouillé][Quitter]), 3 échecs de mot de passe → sortie, compte sans mot de passe → option désactivée `[testé]` `access::startup_ok_refused_unavailable`, `startup_three_password_failures_exit`, `startup_no_password_disables_option`.
- À chaque connexion utilisant une passphrase stockée : nouvelle vérification ; refus → dialogue → 3 échecs → annulé, aucun déchiffrement `[testé]` `access::connection_verified_decrypts`, `connection_refused_dialog_three_failures_cancelled_no_access`, `connection_without_stored_prompts_and_cancel`, `password_after_refusal_decrypts`, `locked_mode_or_absent_secret_never_verifies`.
- Hello via `IUserConsentVerifierInterop::RequestVerificationForWindowAsync` + HWND, repli `RequestVerificationAsync` `[lu]` `auth.rs:53-66`. **Hello réel `[non vérifié]`.**
- Mot de passe Windows par CredUI (`CREDUIWIN_ENUMERATE_CURRENT_USER`) + `LogonUserW` + comparaison du SID avec l'utilisateur courant ; tampons effacés (`zeroize`), erreur 1327 → « sans mot de passe » `[lu]` `auth.rs:132-240`. Saisie réelle `[non vérifié]`.
- Le faux authentificateur (`SSHCLIENT_FAKE_AUTH=ok|deny|unavailable`) existe derrière la feature `dev-fake-auth` `[lu]` `platform/src/fake_auth.rs`.

### F4 — Connexion, clé d'hôte, authentification
Fichiers : `core/src/known_hosts.rs`, `core/src/keys.rs`, `core/src/ssh/{mod,client,budget,shell}.rs`, `app/src/controller/conns.rs`.
- known_hosts : clair, `[hôte]:port`, listes, jokers/négation, haché `|1|`, casse, CRLF, `@revoked` prioritaire, `@cert-authority` ignoré et compté, lignes invalides comptées, ligne trop longue ignorée `[testé]` `known_hosts::*` (22 tests).
- Clé différente → refus sans issue avec empreintes attendue/reçue ; plus strict qu'OpenSSH (clé connue d'un autre type = différente) `[testé]` `known_hosts::changed_lists_expected_keys`, `changed_when_only_other_key_type_known`, `ssh::changed_revoked_and_strict_host_keys_refused`.
- Inconnu → dialogue, ajout en fin de fichier après sauvegarde `.bak-*` (10 gardées) `[testé]` `ssh::key_auth_and_host_key_learning`, `known_hosts::append_*`, `backup_rotation_keeps_ten`.
- `StrictHostKeyChecking yes` → refus sans question ; toute autre valeur (y compris `no`) → question `[testé]` `ssh::changed_revoked_and_strict_host_keys_refused` ; `[lu]` `ssh/mod.rs` (`UnknownHostPolicy`).
- Algorithmes de clé d'hôte : ed25519 et ECDSA seulement (V3 : AUCUN algorithme RSA annoncé, y compris `rsa-sha2-*` que russh annonce par défaut même sans sa feature `rsa`) ; types déjà connus de l'hôte en premier `[testé]` `ssh::client::tests::host_key_preference_never_announces_rsa`, `known_hosts::known_algorithms_order_and_dedup`. Un serveur qui n'a QU'une clé d'hôte RSA est injoignable (échec de négociation, fermé).
- Authentification : IdentityFile (passphrase stockée après F3, sinon invite), clés par défaut, agent `\\.\pipe\openssh-ssh-agent`, mot de passe, keyboard-interactive `[testé]` `ssh::encrypted_key_prompt_and_stored`, `ssh::password_kbd_and_wrong_key` ; **agent `[non vérifié]`** (aucun test ne touche l'agent, interdit) ; `[lu]` `client.rs:262-460`.
- Clés : format OpenSSH, `.ppk` refusé avant décodage, taille bornée `[testé]` `keys::plain_and_encrypted_keys`, `keys::rejects_putty_garbage_and_huge`. **V3 : clé RSA refusée** (IdentityFile ou clé par défaut `id_rsa` ; OpenSSH en clair ou chiffrée, PEM PKCS#1, PKCS#8) avec « clé RSA non prise en charge, utilise ed25519 (Outils > Générer une clé) », jamais proposée au serveur ; clés RSA de l'agent ignorées ; PKCS#8 chiffré par OpenSSH (PBKDF2-HMAC-SHA1) illisible par russh : erreur propre `[testé]` `keys::tests::rsa_keys_refused_with_clear_message` (fixtures `core/tests/fixtures/rsa_*`, générées une fois par `ssh-keygen -t rsa -b 1024`), `ssh::rsa_identity_refused_ed25519_unchanged` (aucun `auth publickey` côté serveur, puis ed25519 acceptée) ; agent `[lu]` `client.rs::try_agent`. Effacement de la clé déchiffrée après authentification `[lu]` (types `ssh-key` effacés à la destruction).
- Une connexion par session, canaux multiplexés ; « Nouvelle connexion » force une connexion `[lu]` `conns.rs`, `tabs.rs`.
- Keepalive, coupure brutale détectée `[testé]` `ssh::brutal_cut_and_keepalive_detect_disconnection` ; bandeau « Déconnecté — Reconnecter » `[lu]` `term.slint`, `files.slint`, `conns.rs`.
- Délais : TCP 10 s, handshake + authentification 30 s (hors dialogues) `[testé]` `ssh::silent_server_times_out`, `ssh::server_silent_after_handshake_times_out_auth`, `budget::*`.

### F5 — Terminal
Fichiers : `app/src/term/{emu,font,input,palette,render,session,view}.rs`, `core/src/sanitize.rs`, `app/ui/term.slint`.
- Émulation alacritty_terminal + VTE nourris par le canal ; PTY `xterm-256color` ; resize → `window-change` `[testé]` `ssh::shell_pty_echo_resize_and_flood`, `emu::resize_changes_grid`.
- Couleurs 16/256/truecolor, attributs, curseur, effacement, écran alternatif, scrollback, caractères larges `[testé]` `emu::colors_16_256_truecolor`, `attributes_cursor_erase`, `alternate_screen_and_scrollback`, `wide_chars`.
- Réponses DSR/DA renvoyées ; OSC 52 ignoré ; titres OSC 0/2 nettoyés (128 car.) `[testé]` `emu::dsr_da_replies`, `emu::titles_and_osc52`, `sanitize::titles`.
- Clavier → séquences xterm, raccourcis de l'application, souris SGR/legacy `[testé]` `input::key_table`, `shortcuts_and_ignored`, `mouse_sgr_and_legacy` ; modes bracketed/curseur applicatif `[testé]` `emu::modes_bracketed_and_app_cursor`.
- Sélection, copie, défilement `[testé]` `emu::select_copy_and_scroll`.
- Collage : `ESC[201~` et contrôles retirés, 4 Mio max `[testé]` `sanitize::paste_neutralised`, `paste_truncated` ; confirmation multi-ligne hors bracketed paste `[lu]` `tabs.rs:721-733`.
- Analyse hors thread UI (tâche réseau), rendu des seules lignes modifiées, minuteur monocoup 16 ms `[testé]` `render::renders_only_damaged_lines`, `flood::fifty_mb_flood_memory_stable`, `flood::hidden_terminal_does_not_render`.
- Polices système Cascadia Mono sinon Consolas, gras synthétique `[testé]` `font::embolden_widens` ; chargement hors thread UI `[lu]` `controller/mod.rs:215`.
- Taille de police (8–48), scrollback (100–100 000) et transferts simultanés (1–4) : fenêtre « Réglages » (menu Outils, `app/ui/prefs.slint`, `controller/prefs.rs`), bornes côté UI (SpinBox) ET côté contrôleur (`Prefs::from_ui`) ET à l'enregistrement (`Settings::sanitized`) `[testé]` `settings::prefs_bounds`, `settings::roundtrip_and_bounds`. Application immédiate : scrollback (`Term::set_options`) et parallélisme de chaque file ouverts ; police recalculée pour les terminaux visibles, les autres à leur prochain affichage `[lu]` `prefs.rs::apply_prefs`.
- AltGr / touches mortes AZERTY : texte Slint envoyé tel quel `[lu]` `input.rs` ; comportement réel `[non vérifié]`.

### F6 — Fichiers SFTP
Fichiers : `core/src/sftp/{mod,names,remote,local,transfer,queue}.rs`, `app/src/controller/files.rs`, `app/ui/files.slint`, `platform/src/drives.rs`.
- Listing incrémental et annulable (20 000 entrées) `[testé]` `sftp::listing_20000_entries_incremental`.
- Transferts 0 o / 1 o / 50 Mo dans les deux sens, SHA-256 identiques `[testé]` `sftp::transfers_0_1_50mb_both_ways` ; extension `limits@openssh.com` `[testé]` `sftp::throughput_with_limits_extension`.
- `.part` + renommage final, reprise `[testé]` `sftp::resume_existing_part_both_ways` ; conflits Écraser/Ignorer/Renommer/Reprendre « pour tous » `[testé]` `sftp::conflicts_overwrite_skip_rename_resume_for_all`.
- Renommer, créer, supprimer récursif, chmod ; repli sans posix-rename `[testé]` `sftp::remote_ops_rename_mkdir_delete_chmod`, `sftp::rename_without_posix_rename`.
- Liens symboliques affichés, jamais suivis `[testé]` `sftp::symlinks_shown_never_followed`.
- Noms hostiles jamais écrits hors destination `[testé]` `sftp::hostile_names_never_escape`, `names::hostile_names_rejected`, `names::random_names_never_escape`.
- Annulation en plein transfert sans fichier final tronqué `[testé]` `sftp::cancel_mid_transfer_leaves_no_file`.
- File : parallélisme 1–4 (défaut 2), relance, limite 10 000, panique isolée `[testé]` `sftp::queue_parallelism_1_and_4_retry_and_limit`, `queue::panic_in_task_is_isolated`, `queue::limits_and_parallelism_validation`.
- **V3 E — erreurs par fichier** : dans un job de DOSSIER, une erreur propre à un fichier (`transfer::is_per_file` : introuvable, accès refusé, existe déjà, erreur locale (verrou, nom), nom refusé, erreur du serveur pour ce fichier, refus) est enregistrée (`FileFailure` : nom affiché, raison, élément de relance d'un seul fichier) et le job CONTINUE ; ≤ 1 000 échecs listés (`MAX_JOB_FAILURES`), au-delà comptés (`JobView::failed`) ; job « Terminé avec N erreur(s) » (rouge), clic → liste (50 premières lignes + « N autres »), « Relancer les échecs » = un travail par fichier (même destination ; `.part` repris via la question de conflit) ; « Relancer les erreurs » (global) inchangé pour les jobs en erreur. Annulation : tout s'arrête ; délai, session fermée, protocole, limite : arrêt du job comme avant (reprise possible). Dossier impossible à créer : avertissement, ses fichiers échouent un par un. « Déplacer » : source supprimée seulement si `JobView::fully_succeeded` (terminé, 0 échec, 0 avertissement) `[testé]` `sftp::folder_job_continues_after_file_errors` (50 fichiers dont 3 refusés par le serveur → résumé exact, relance des 3, envoi avec un refus → source intacte et job non « entièrement réussi », 1 100 refus → 1 000 listés + tous comptés, annulation, coupure) ; interface `[lu]` `controller/files.rs::{job_row, failures_text}`, `ui/files.slint`.
- **Annulation pendant la préparation (défaut V1 corrigé en V3 E)** : une requête de préparation sans réponse (LSTAT, listing…) n'écoutait pas l'annulation → « Annuler » attendait le délai de 60 s ; désormais, après l'annulation, le transfert a `CANCEL_GRACE` (2 s) pour s'arrêter proprement puis est abandonné `[testé]` (même test : réseau figé puis annulation → « Annulé » en ~2 s).
- Délai sans progrès 60 s `[testé]` `sftp::silent_server_times_out`.
- Disposition Commander, colonnes, tri, « Masquer le panneau local », barre de touches F2–F8, Alt+Entrée, file repliable avec Annuler / Tout annuler / Relancer, lecteurs locaux `[lu]` `files.slint`, `files.rs` ; tri/format `[testé]` `files::tests::formatting_and_sorting` ; lecteurs `[testé]` `drives::tests::has_at_least_one_drive`.
- Opérations locales hors thread UI (`spawn_blocking`) `[lu]` `files.rs:1164-1332`.
- Glisser-déposer interne par capture du pointeur (écart au cahier des charges, voir section 4) `[lu]`.
- **V3 G — glisser-déposer depuis l'Explorateur (envoi seulement)** : évènements winit `DroppedFile` reçus par le crochet `on_winit_window_event` existant (OLE géré par le backend winit de Slint, aucun `unsafe`) ; regroupés par `core::dropfiles::DropCollector` : seul le premier évènement d'un dépôt arme UN minuteur monocoup de 150 ms (`DROP_GROUP_DELAY`) ; ≤ 10 000 éléments (`MAX_DROP_ITEMS`, au-delà : chemins non conservés et dépôt refusé avec message) ; porte `dropfiles::gate` : application verrouillée → ignoré sans message, fenêtre modale ouverte ou pas de vue Fichiers connectée visible dans le groupe actif → ignoré avec message ; validation hors thread UI (`dropfiles::validate`) : existe, fichier ou dossier ordinaire, ni lien ni point d'analyse (attribut `REPARSE_POINT`, donc aussi les fichiers OneDrive « à la demande »), nom valide côté distant et sans caractère bidi ; refus comptés et détaillés (20 premiers) ; confirmation OBLIGATOIRE « Envoyer N élément(s) vers « dossier » sur « session » ? » puis file de transferts existante (conflits, reprise, erreurs par fichier) `[testé]` `dropfiles::tests::{collector_groups_events_and_arms_once, collector_limits_10000_and_10001, gate_rules, validation_refuses_reparse_hostile_and_missing}` ; câblage et dialogue `[lu]` `main.rs`, `controller/files.rs::{drop_file, drop_fire, drop_confirm}` ; dépôt réel depuis l'Explorateur `[non vérifié]` (à tester à la main).

### F7 — Onglets, groupes et côte à côte
Fichiers : `app/src/controller/tabs.rs`, `app/ui/{tabs,app}.slint`, `app/src/settings.rs`.
- Onglets Terminal/Fichiers par connexion, 2 groupes, dispositions un groupe / côte à côte / superposé, ratio, « Déplacer vers l'autre groupe », Ctrl+Maj+D, raccourcis fixes, fermeture avec confirmation si transferts actifs `[lu]` `tabs.rs` (dont `:457`, `:538`), `app.slint` (callbacks `tab-move`, `side-by-side`, `layout-changed`, `ratio-committed`).
- Réglages `settings.json` (fenêtre, disposition, ratio, cachés, police, scrollback, transferts, heure de modification) bornés, fichier corrompu mis en quarantaine `[testé]` `settings::roundtrip_and_bounds`, `settings::corrupt_or_hostile_files_never_crash`. Enregistrés **au fil de l'eau** : dans les 2 s qui suivent un changement (disposition, ratio, panneau des sessions, fichiers cachés, parallélisme, fenêtre Réglages), un seul minuteur monocoup armé à la fois, écriture atomique en tâche bloquante, pas de doublon en vol (changement pendant l'écriture → nouveau minuteur) ; aussi à la fermeture `[lu]` `controller/prefs.rs` (`settings_changed`, `settings_save_fire`). La géométrie de la fenêtre n'a pas d'évènement Slint : elle est enregistrée avec tout autre changement et à la fermeture.

Raccourcis (fixes en V1) : terminal et onglets `[testé]` `input::shortcuts_and_ignored` ; vue Fichiers `[lu]` `files.rs:1001-1034` :

| Raccourci | Action |
|---|---|
| Ctrl+Maj+T | nouveau terminal sur la connexion active |
| Ctrl+Maj+W | fermer l'onglet (confirmation si transferts actifs) |
| Ctrl+Tab / Ctrl+Maj+Tab | onglet suivant / précédent (groupe actif) |
| Ctrl+Maj+D | côte à côte (Terminal ↔ Fichiers de la même connexion) ; à nouveau : un seul groupe |
| Ctrl+Maj+P (V4) | palette de commandes (partout, y compris dans un terminal et la vue Fichiers ; Ctrl+P et Ctrl+K restent au distant) |
| Ctrl+Maj+C / Ctrl+Maj+V, Maj+Inser | copier la sélection / coller (nettoyé) |
| Fichiers : F2, F5, F6, F7, F8/Suppr, Alt+Entrée | renommer, copier, déplacer, dossier, supprimer, propriétés |
| Fichiers : Tab, Entrée, Retour arrière, Ctrl+Alt+H, Ctrl+A, Ctrl+R | panneau, ouvrir, remonter, cachés, tout sélectionner, actualiser |

Tout le reste du clavier va au distant dans un terminal (Ctrl+C compris).

### F8 — Thème et interface générale
Fichiers : `platform/src/theme.rs`, `app/ui/theme.slint`, `app/src/term/palette.rs`, `app/src/controller/mod.rs`.
- Thème suivi en direct par `RegNotifyChangeKeyValue` dans un thread dédié (pas d'interrogation) `[testé]` `theme::tests::read_and_watch_start_stop` (lecture du registre, démarrage/arrêt).
- Deux palettes terminal `[testé]` `palette::cube_and_gray`, `palette::resolve_named_bold_and_overrides`.
- Barre d'état, messages d'erreur `[lu]`. Textes via `@tr(...)` : 71 occurrences dans `ui/*.slint` `[lu]` ; quelques symboles (« ✕ », icônes) en dur.
- DPI par écran : géré par winit/Slint (facteur d'échelle appliqué au rendu terminal, `tabs.rs:371`) `[lu]` ; multi-écrans `[non vérifié]`.

---

## 3. Architecture

### Crates
| Crate | Rôle | Règle |
|---|---|---|
| `sshclient-core` (`core/`) | ssh_config, known_hosts (+ édition), clés (+ génération), coffre, contrôle d'accès, verrouillage, connexion SSH (ProxyJump, exec, direct-tcpip), shell, SFTP, file de transferts, tunnels et SOCKS5, actions, raccourcis, métadonnées, pastilles, exports, journal, sauvegarde chiffrée, limites | `#![forbid(unsafe_code)]`, aucune dépendance Windows ni UI |
| `sshclient-platform` (`platform/`) | DPAPI, Hello + mot de passe Windows, restriction du chargement des DLL (`dll`, V3), thème, presse-papiers, lecteurs, `ReplaceFileW` + DACL, boîtes « Ouvrir » et « Enregistrer sous », boîte de message native (`msgbox`), sonde `RegisterHotKey` (`hotkey`), fichier privé à DACL utilisateur (`secfile`), mesures processus (+ pic), faux authentificateur (feature) | SEUL crate avec `unsafe` (`#![allow(unsafe_code)]`) ; chaque bloc ou instruction `unsafe` est précédé d'un commentaire `SAFETY` (V2 B7 : `clipboard`, `replace`, `theme` complétés ; une instruction de `clipboard::set_text` enchaîne deux appels sous un même commentaire) `[testé]` (script : aucune ligne `unsafe` sans `SAFETY` dans les 4 lignes précédentes) |
| `sshclient` (`app/`, bin + lib `sshclient_app`) | interface Slint, terminal, contrôleur | code Slint généré isolé dans `app/src/ui.rs` (lints clippy relâchés, `unsafe_code` toujours refusé) |
| `pageant` (`stubs/pageant/`) | remplace le client Pageant tiré par russh (`[patch.crates-io]`) : aucun code Pageant, toute tentative → `NotFound` | `#![forbid(unsafe_code)]` |

### Modules de `core`
`limits` (toutes les bornes), `ports` (traits `Authenticator`, `SecretStore`, `ThemeSource`, `FileReplacer` + faux), `secret` (`SecretString`/`SecretBytes` : zeroize, `Debug` masqué, pas de `Clone`), `appfile` (écriture atomique, lecture bornée, quarantaine `.corrupt-<date>`), `ssh_config/{lex,doc,pattern,edit,validate,store,resolve}`, `known_hosts`, `keys`, `vault`, `access` (automates F3), `sanitize` (titres, collage, garde OSC), `ssh/{client,budget,shell,exec,pipe}`, `sftp/{names,remote,local,transfer,queue}`, V2 : `meta` (favoris, groupes, tags), `reach` (pastilles), `export` (CSV/JSON), `idle` (verrouillage automatique), `journal`, `actions`, `shortcuts`, `jump` (ProxyJump), `socks`, `tunnel`, `keygen`, `known_hosts_edit`, `backup`, V3 : `dropfiles` (glisser-déposer entrant) ; V4 : `palette` (classement de la palette de commandes) ; `testutil` (bac à sable de test, compilé seulement pour les tests). Platform V3 : `dll` (restriction du chargement des DLL). Configuration V3 : `.cargo/config.toml` (Control Flow Guard, cible MSVC).

### Modules de `app`
`args` (`--ssh-dir`, `--data`), `settings` (+ `Prefs`), `wt` (chemins absolus de Windows Terminal/ssh), `png` (encodeur pour les captures de test), `term/{emu,font,input,palette,render,session,view}`, `controller/{mod,lock,prefs,sessions,list,conns,tabs,files,dialogs,actions,tunnels,keys,backup,wire,panel (V4 E : panneau latéral),taborder (V4 F : ordre des onglets, pur)}`, `ui` (code généré), `ui/*.slint` (theme, icons (V4 : jeu d'icônes `Path`, `Icon`, `IconButton`, `ToolButton`), frame, term, tabs, dialogs, sessions, prefs, actions, shortcuts, tunnels, keys, backup, journal, files, app). `app/examples/spike.rs` : spike de l'étape B (non livré).

### Fils d'exécution `[lu]` `main.rs`, `controller/mod.rs`
- Thread UI Slint : `App` (thread-local), aucun accès direct depuis les autres threads.
- Runtime tokio multi-thread : 2 workers (`sshclient-io`), 8 threads bloquants maximum (fichiers, DPAPI, Hello, CredUI, police).
- Thread dédié de suivi du thème (`RegNotifyChangeKeyValue`).
- V3 : aucun thread permanent ni minuteur répétitif ajouté (dépôt = un minuteur monocoup par dépôt ; SOCKS authentifié dans les tâches existantes).
- Aucun thread permanent ajouté par la V2 : tunnels, pastilles, actions, journal = tâches tokio ; actions locales attendues par `tokio::process` ; verrouillage automatique = UN minuteur monocoup Slint (`State::idle_timer`), activité horodatée par le crochet winit (`main.rs`).
- Retour vers l'UI : `controller::post` → `slint::invoke_from_event_loop`.
- Ordre des verrous : `Emulator` (Mutex) puis événements en attente ; `Vault` jamais tenu pendant un dialogue ; aucun verrou tenu à travers un `.await` (lint `await_holding_lock` en `deny`).
- Mutex V2 : `Ctx::meta` (jamais tenu à travers un `.await` ; tenu pendant l'écriture de `meta.json` en tâche bloquante pour ordonner les écritures).
- Fermeture : réglages enregistrés, onglets puis connexions fermés (déconnexion ≤ 2 s chacune), arrêt du runtime ≤ 3 s.

### Flux de données
- **Terminal** : canal shell russh → tâche réseau `term/session.rs` (tokio) → garde OSC (`sanitize`, ≤ 1 Kio) → parseur VTE + `alacritty_terminal::Term` sous `Mutex` → `TermShared::notify` → un minuteur monocoup ~16 ms dans la boucle UI (jamais répétitif) → `render.rs` redessine les lignes modifiées dans un tampon RGBA (glyphes fontdue, cache ≤ 4096) → `Image` Slint. Onglet masqué : aucun rendu. Saisies : UI → `TermCmd::Input` (file bornée à 256) → canal. Réponses DSR/DA → canal.
- **Tunnels** : `TcpListener` 127.0.0.1 → tâche par connexion (`JoinSet`, ≤ 64) → (SOCKS5 : négociation ≤ 10 s) → `Connection::direct_tcpip` → relais `ssh::pipe` (tampon fixe, attend le CLOSE du serveur) → `copy_bidirectional_with_sizes` (32 Kio par sens).
- **ProxyJump** : `connect` → TCP vers le saut 1 → `direct_tcpip` vers le saut suivant ou la cible → `connect_over` (négociation et authentification complètes sur le flux) ; la cible garde les connexions des sauts et les ferme en cascade.
- **SFTP** : contrôleur `files.rs` → `TransferQueue` (`core/sftp/queue.rs`, tâches tokio isolées, `CancellationToken`) → `transfer.rs` (pipeline de requêtes, `.part`, conflits via canal vers l'UI) → instantanés ≤ 5/s (`watch`) → `post` → UI. Listings par lots (`listing_partial`) → UI.

### Emplacements des données
| Donnée | Emplacement | Notes |
|---|---|---|
| Config OpenSSH | `<ssh-dir>\config` (défaut `%USERPROFILE%\.ssh`) | sauvegardes `config.bak-yyyyMMdd-HHmmss[-n]`, 10 gardées |
| known_hosts | `<ssh-dir>\known_hosts` ou `UserKnownHostsFile` | sauvegardes `known_hosts.bak-*`, 10 gardées |
| Passphrases | `<data>\secrets.json` (défaut `%APPDATA%\SshClient`) | DPAPI, ≤ 1 Mio, ≤ 4096 entrées |
| Réglages | `<data>\settings.json` | ≤ 1 Mio, bornés à la lecture |
| Métadonnées des sessions (V2) | `<data>\meta.json` | ≤ 1 Mio, ≤ 4096 entrées ; favori, groupe, tags |
| Actions (V2) | `<data>\actions.json` | ≤ 1 Mio, ≤ 64 actions |
| Raccourcis (V2) | `<data>\raccourcis.json` | ≤ 1 Mio, ≤ 128 entrées (commandes internes) |
| Tunnels (V2) | `<data>\tunnels.json` | ≤ 1 Mio, ≤ 16 tunnels |
| Fichier corrompu | `<nom>.corrupt-<date>[-n]` | jamais écrasé |
| Journal (V2) | `<data>\journal.log` (+ `journal.log.1`) | ≤ 1 Mio chacun, aucune donnée sensible |

---

## 4. Décisions et raisons (y compris écarts au cahier des charges)

- **Toolchain installée via winget** à la demande de l'utilisateur (le cahier des charges disait « n'installe rien ») : rustup MSVC, Build Tools VS 2022 C++.
- **Noms des crates** `sshclient-core`/`-platform`/`sshclient` : un crate nommé `core` masquerait la bibliothèque `core`.
- **Pageant** : russh en dépend sans condition sous Windows → stub vide via `[patch.crates-io]`. ssh-key sait lire le PPK : le code refuse `.ppk` avant tout décodage.
- **Traits dans `core::ports`** (implémentés par `platform`) : `core` reste testable avec des faux. Ajout d'un trait `FileReplacer` (non demandé) pour l'écriture atomique.
- **secrets.json** au format de l'outil PowerShell (réutilisable), index renormalisé au chargement.
- **Mot de passe Windows saisi par CredUI**, pas dans un champ Slint (chaînes non effaçables) ; SID comparé à l'utilisateur courant. Compte sans mot de passe détecté à la saisie (vide ou erreur 1327), sans test préalable qui compterait un échec de connexion Windows.
- **Clé d'hôte plus stricte qu'OpenSSH** : une clé connue d'un autre type = « clé différente ». Contrepartie : types connus proposés en premier. RSA/SHA-1 retiré. Certificats d'hôte refusés, `@cert-authority` ignoré.
- **RSA retiré entièrement (V3 B1)** : RUSTSEC-2023-0071 (`rsa`, attaque Marvin) n'a aucune version corrigée ; l'utilisateur a confirmé le 2026-11-15 que toutes ses clés (locales et serveurs) sont en ed25519. Features `rsa` retirées de russh (`core`, `app`) : `rsa`, `pkcs1`, `crypto-primes` sortent du `Cargo.lock` (652 → 649 paquets) ; `cargo tree -i rsa --target all` : aucun. Aucun patch de crate tierce ; aucun `ignore` nécessaire dans `deny.toml` pour cet avis.
- **Argon2id de la sauvegarde (V3 B2)** : 64 Mio (borne max conservée) / 3 itérations ne prenait que ~66 ms ici, sous la cible 150–600 ms, et la borne d'itérations (6) ne permettait que ~130 ms : borne relevée à 10 (un fichier importé coûte au plus ~220 ms ici) et défaut de l'export à 8 itérations (~167 ms). Choix pris sans pouvoir demander (option la plus sûre : dérivation plus coûteuse pour l'attaquant hors ligne, import toujours borné). Profil `dev` : `argon2`/`blake2` en `opt-level = 3` pour garder des tests rapides (sans effet sur l'exe livré).
- **Clé acceptée mais non enregistrable** → connexion refusée (échec fermé).
- **Budget 30 s** compté hors dialogues utilisateur (eux-mêmes ≤ 5 min).
- **`StrictHostKeyChecking no`** traité comme « demander » (jamais d'acceptation silencieuse).
- **Nouvelle session insérée avant `Host *`/`Match`** (sinon les valeurs génériques l'emporteraient).
- **BOM** conservé s'il existe, jamais ajouté.
- **Collage** : fins de ligne → `\r`, contrôles retirés, 4 Mio max, confirmation multi-ligne.
- **OSC 52** désactivé dans les deux sens ; requêtes de couleur/taille : réponses minimales.
- **Écart F6** : glisser-déposer interne par capture du pointeur plutôt que `DragArea`/`DropArea` (charge utile opaque dans Slint 1.18).
- **Noms distants interdits sous Windows** : renommage explicite affiché avant copie ; `..`, séparateurs, chemins absolus, lecteurs : refusés.
- **Déplacer** = copie puis suppression de la source seulement si le job est « Terminé » sans avertissement.
- **Annulation explicite** : `.part` supprimé ; coupure réseau : `.part` conservé pour reprise.
- **Polices** : Cascadia Mono sinon Consolas, gras synthétique, pas de police de repli CJK (coût mémoire).
- **Automatisation des mesures** (`SSHCLIENT_AUTOOPEN/AUTOCMD/AUTOQUIT`) compilée seulement avec `dev-fake-auth` `[lu]` `controller/lock.rs:107,120`.
- **Écart taille de l'exe** : 21 Mo contre ~12 Mo indicatifs, aucune optimisation (dernière priorité, `opt-level = 3` imposé).
- **Audit des dépendances non exécuté** : V1 : outils non installés (interdiction d'installer) ; V2 étape B : installation autorisée par `PROMPT-V2.md` mais refusée par le contrôle des permissions de l'environnement (voir section 9, anomalie 10).
- **Hello « appareil occupé » (`DeviceBusy`) = refus** (V2, B7) : traité comme un refus et non comme « indisponible » `[lu]` `auth.rs:56`. Raison : « indisponible » propose « Ouvrir en mode verrouillé » et laisse croire que Hello n'existe pas ; un refus propose « Réessayer Windows Hello » (l'appareil se libère en général en quelques secondes) et le mot de passe Windows, ce qui est l'issue la plus sûre et la plus utile. Échec fermé dans les deux cas (aucun déchiffrement).
- **Fenêtres V2 = fenêtres internes** (Réglages, puis Actions, Tunnels, etc.) : panneaux modaux dans la fenêtre principale (comme les dialogues V1, cadre commun `ui/frame.slint`), pas de fenêtres système séparées : une seule fenêtre Slint, moins de RAM, thème clair/sombre automatique, aucune gestion multi-fenêtre.
- **Menu** : `MenuBar` Slint (Fichier, Outils…) ; ses commandes (sauf Quitter) sont désactivées tant que l'application n'est pas déverrouillée et ignorées par le contrôleur dans ce cas.
- **Géométrie de la fenêtre** : enregistrée avec tout autre changement de réglage et à la fermeture (Slint n'émet pas d'évènement de déplacement/redimensionnement sans interrogation).
- **Choix V4 pris sans pouvoir demander (option la plus simple et la plus sûre)** :
  - C : icônes dessinées à la main (aucun jeu tiers) ; tracé choisi par une fonction pure dans UN `Path` (plus léger qu'un `if` par icône) ; catégories de fichiers limitées à texte/archive/image par une table d'extensions ; noms d'icônes prévus pour les étapes D–I listés comme « réservés » dans le test d'usage jusqu'à leur premier emploi.
  - C : barre d'outils de la vue Fichiers : la touche de fonction passe du libellé (« Copier (F5) ») à l'infobulle (« Copier », infobulle « F5 ») ; la barre de touches en bas de la vue la rappelle toujours.
  - C : `MenuBar` laissé en texte (le `MenuBar` Slint n'accepte pas d'icône `Path`), section 8.
  - F : onglets de largeur uniforme (140–240 px) au lieu d'une largeur par titre (positions absolues, calcul d'insertion simple) ; dépôt sur l'autre groupe = ajout EN FIN de ce groupe (comme le menu « Déplacer ») ; position d'insertion calculée côté Slint, revalidée côté Rust (hors bornes refusé).
  - G : la palette compte comme une fenêtre modale (clavier retenu, pas d'ouverture par-dessus un dialogue) ; clic hors de la carte = fermer (aucune action) ; « Connecter » ouvre un terminal dans le groupe actif comme le double-clic ; libellés et raccourcis reconstruits à chaque ouverture (aucun cache, aucune observation permanente).
  - E : bande d'icônes permanente à droite (40 px) plutôt que des onglets dans le panneau ; panneaux sans bouton « Fermer » au pied (× de l'en-tête, Échap) ; largeur minimale 320 px même si 20 % de la fenêtre est moins ; les 4 panneaux tiennent en colonne (aucun laissé modal) ; Échap tapé hors du panneau ne le ferme pas (non modal).
  - D : défaut d'un dialogue = son DERNIER bouton (annuler/refuser) sauf désignation explicite (seul « Copier » l'est) ; formulaires (Actions, Tunnels, session) : Entrée hors champ ne fait rien ; Réglages, Génération de clé, Sauvegarde : Entrée = action principale (non destructive) ; focus rendu à la vue active du groupe actif (pas à l'élément exact d'avant).
- **Choix V3 pris sans pouvoir demander (option la plus simple et la plus sûre)** :
  - B2 : 64 Mio / 3 itérations = 66 ms (sous la cible 150–600 ms) → 8 itérations et borne d'itérations relevée de 6 à 10.
  - B4 : Control Flow Guard GARDÉ malgré +0,4 Mo de privée au repos (le prompt demandait « ne bouge pas ») : sécurité avant RAM.
  - B5 : 3 essais d'authentification SOCKS par connexion (demandé), alors que la RFC 1929 ferme dès le premier échec.
  - B6 : action locale à exécutable relatif refusée À L'EXÉCUTION (pas au chargement : les actions existantes ne sont pas supprimées) ; `actions.json` sans empreinte (passage V2 → V3) traité comme « modifié » (confirmation forcée, une fois).
  - B6 : après « Annuler », 2 s de grâce puis abandon du transfert (requête de préparation sans réponse).
  - C : sources de « Hôtes connus » limitées aux fichiers existants et non réseau.
  - D : la capture du formulaire d'action s'applique à « Enregistrer » (comme le reste du formulaire).
  - E : « Relancer les échecs » = un travail par fichier.
  - F : pas de décodeur maison ; tout nom contenant U+FFFD est inutilisable (y compris un vrai U+FFFD).
  - G : fichiers « à la demande » (points d'analyse OneDrive) refusés au dépôt ; dépôt traité par le groupe actif.
- **Choix V2 pris sans pouvoir demander (option la plus simple et la plus sûre)** :
  - Exports CSV/JSON : valeurs du bloc Host géré (pas les valeurs résolues par Include/`Host *`).
  - Actualisation périodique des pastilles réglée en minutes (0 = jamais, défaut 0, ≥ 1 min = ≥ 60 s).
  - F5 « Actualiser les statuts » : hors terminal et hors vue Fichiers (où F5 garde son rôle V1).
  - Écran de verrouillage après un verrouillage manuel/automatique : Hello n'est PAS relancé automatiquement (l'utilisateur est absent) ; bouton « Déverrouiller avec Windows Hello ».
  - Activité utilisateur : crochet winit (`slint::winit_030`, feature instable de Slint 1.18 figée par `Cargo.lock`), seul moyen sans interrogation de voir aussi la souris.
  - Actions : champ `arguments` ajouté à `actions.json` (exécutable et arguments séparés, exigé par le cahier des charges) ; dupliquer = nouvelle action confirmée, raccourci vidé.
  - Raccourcis : capture dans la fenêtre « Raccourcis clavier » ; conflit avec un fixe global ou terminal = refus ; fixe de la vue Fichiers = avertissement ; sonde `RegisterHotKey` attachée au thread (pas de fenêtre cachée), désenregistrée aussitôt.
  - ProxyJump : sauts imbriqués refusés (pas d'aplatissement) ; ProxyCommand reste refusé.
  - Tunnels et actions distantes : connexion de la session réutilisée si ouverte, sinon connexion « sans onglet » (mêmes dialogues), fermée quand plus rien ne l'utilise.
  - Sauvegarde : sessions exportées en champs structurés (et non le texte brut des blocs) pour revalider chaque champ à l'import ; réglages et raccourcis = un élément chacun ; export : jamais d'écrasement (choisir un autre nom).
  - Vérification d'identité pour la sauvegarde : Hello, sinon mot de passe Windows (3 essais).
  - Installation de clé testée avec le `sh` de Git pour Windows quand il est présent (bac à sable, HOME redirigé) ; sinon le serveur de test émule le script.
  - Captures d'écran : fenêtres V2 = panneaux modaux de la fenêtre principale.
- **Sous-agents** : `known_hosts`, `ssh_config` et la couche SFTP ont été écrits par des sous-agents dans des worktrees git puis relus et fusionnés (commits de fusion `74e63bf`, `d1982f1`).
- **Ce rapport** : `CLAUDE.md` placé à la racine du dépôt git (`SshClient\`), à côté de `REPRISE.md` (option la plus simple ; il n'est chargé automatiquement que si la session travaille dans `SshClient\`).

---

## 5. Sécurité et robustesse

### Module `limits` (`core/src/limits.rs`, valeurs réelles ; chaque constante est utilisée hors de `limits.rs` `[lu]`)
| Constante | Valeur |
|---|---|
| `MAX_SSH_CONFIG_BYTES` / `MAX_KNOWN_HOSTS_BYTES` | 5 Mio |
| `MAX_LINE_BYTES` | 16 Kio |
| `MAX_INCLUDE_DEPTH` / `MAX_INCLUDE_FILES` | 16 / 256 |
| `MAX_IDENTITY_FILES` | 32 |
| `MAX_APP_FILE_BYTES` | 1 Mio |
| `MAX_SECRETS` | 4096 |
| `MAX_PRIVATE_KEY_BYTES` | 256 Kio |
| `MAX_SFTP_PACKET_BYTES` / `MAX_SFTP_PACKET_HARD_BYTES` | 256 Kio / 1 Mio |
| `DEFAULT_SFTP_CHUNK` | 32 Kio |
| `DEFAULT_SFTP_IN_FLIGHT` / `MAX_SFTP_IN_FLIGHT` | 16 / 64 |
| `MAX_PATH_BYTES` / `MAX_FILE_NAME_BYTES` | 4096 / 1024 |
| `MAX_DIR_ENTRIES` | 1 000 000 |
| V3 : `MAX_LISTING_BYTES` (noms d'un listing ; chemins + composants d'un parcours récursif) | 64 Mio |
| `MAX_RECURSION_DEPTH` | 128 |
| `MAX_TRANSFER_QUEUE` | 10 000 |
| V3 : `MAX_JOB_WARNINGS` (avertissements par travail, puis « omis ») | 100 |
| `MIN/DEFAULT/MAX_PARALLEL_TRANSFERS` | 1 / 2 / 4 |
| `MAX_OSC_BYTES` | 1024 |
| V3 : `MAX_GUARD_CSI_BYTES` / `MAX_ZERO_WIDTH_RUN` (garde du terminal) ; REP borné à `MAX_COLS` | 128 o / 16 |
| V3 : jetons `%x` de ssh_config : résultat ≤ `MAX_PATH_BYTES` | 4096 o |
| `MAX_TITLE_CHARS` | 128 |
| `MAX_PROMPT_INPUT_BYTES` | 1024 |
| `MAX_KBD_INTERACTIVE_PROMPTS` | 16 |
| `MAX_PASTE_BYTES` | 4 Mio |
| `MAX_BANNER_BYTES` | 8 Kio |
| `MIN_SCROLLBACK` / `DEFAULT_SCROLLBACK` / `MAX_SCROLLBACK` | 100 / 2000 / 100 000 |
| `SETTINGS_SAVE_DELAY` | 2 s (minuteur monocoup d'enregistrement des réglages) |
| V2 : `MAX_META_ENTRIES` / `MAX_ACTIONS` / `MAX_SHORTCUTS` / `MAX_TUNNELS` | 4096 / 64 / 128 / 16 (fichiers ≤ `MAX_APP_FILE_BYTES`) |
| V2 : `MAX_NAME_CHARS` / `MAX_TAGS` / `MAX_TAG_CHARS` | 64 / 16 / 32 |
| V2 : `MAX_ACTION_COMMAND_BYTES` / `MAX_ACTION_OUTPUT_BYTES` / `MAX_ACTION_SUMMARY_CHARS` | 4096 / 4096 / 200 |
| V2 : délai d'action `MIN/DEFAULT/MAX_ACTION_TIMEOUT_S` | 5 / 60 / 600 s |
| V2 : `STATUS_PROBE_TIMEOUT` / `STATUS_PROBE_PARALLEL` / `MAX_STATUS_HOSTS` | 3 s / 8 / 500 ; actualisation `MIN/MAX_STATUS_REFRESH_S` 60 s / 24 h |
| V2 : `MAX_TUNNEL_CONNECTIONS` / `SOCKS_HANDSHAKE_TIMEOUT` / `MAX_SOCKS_HANDSHAKE_BYTES` / `TUNNEL_COPY_BUFFER` | 64 / 10 s / 2 112 o (V3 ; V2 : 600) / 32 Kio |
| V3 : `MAX_SOCKS_AUTH_FAILURES` / `SOCKS_USER_CHARS` / `SOCKS_PASS_CHARS` | 3 / 16 / 24 |
| V2 : `MAX_PROXY_JUMPS` / `PROXY_JUMP_TIMEOUT` | 4 / 30 s par saut |
| V2 : `MAX_JOURNAL_LINE_BYTES` / `MAX_JOURNAL_BYTES` / `JOURNAL_QUEUE` / `JOURNAL_VIEW_LINES` | 512 o / 1 Mio (+ `.1`) / 256 / 500 |
| V2 : `MAX_AUTOLOCK_MIN` / `DEFAULT_AUTOLOCK_MIN` | 240 / 10 min (0 = désactivé) |
| V2 : `MAX_BACKUP_BYTES` ; mot de passe `MIN/MAX_BACKUP_PASSWORD_BYTES` ; V3 : `MIN_BACKUP_PASSWORD_DISTINCT` (export) | 8 Mio ; 12 / 256 o ; 5 caractères distincts, pas uniquement des chiffres |
| Argon2id mémoire / itérations / parallélisme (min–max, défaut) | 8–64 Mio (V3 : 64, V2 : 19) / 1–10 (V3 : 8 ; V2 : 1–6, 2) / 1–4 (1) |
| `MIN_COLS`..`MAX_COLS` / `MIN_ROWS`..`MAX_ROWS` | 2..1000 / 1..500 |
| `MIN_FONT_PX` / `DEFAULT_FONT_PX` / `MAX_FONT_PX` | 8 / 14 / 48 |
| `MAX_GLYPH_CACHE` | 4096 |
| `CONFIG_BACKUPS_KEPT` | 10 |
| `MAX_WINDOWS_PASSWORD_FAILURES` | 3 |
| V4 : `MAX_PALETTE_QUERY_CHARS` / `MAX_PALETTE_RESULTS` / `MAX_PALETTE_ITEMS` (palette) | 128 caractères / 50 / 5 000 |
| V4 : `MIN/MAX/DEFAULT_PANEL_RATIO` (panneau latéral) ; `MIN_PANEL_WIDTH_PX` ; `MIN/MAX/DEFAULT_SPLIT_RATIO` (partage des groupes) ; `bounded_ratio` (NaN/infini → défaut) | 0,2 / 0,5 / 0,3 ; 320 px ; 0,15 / 0,85 / 0,5 |

Autre borne hors `limits` : file de commandes du terminal `CMD_QUEUE = 256` (`app/src/term/session.rs`).

### Délais d'attente (`limits.rs`)
TCP 10 s ; handshake + authentification 30 s (hors dialogues) ; ouverture de canal 30 s ; SFTP sans progrès 60 s ; invite 5 min ; agent 5 s ; instantané de la file ≥ 200 ms ; image terminal ≥ 16 ms. `ConnectTimeout` de ssh_config est ignoré (10 s fixe).

### Défauts sûrs de l'interface (V4 D)
- Entrée ne valide jamais un choix destructif ou qui accepte un risque : bouton par défaut = dernier bouton (annuler/refuser) sauf « Copier » ; ce bouton est primaire et focalisé ; Échap = annuler ; clic sur le fond sans effet `[testé]` `ui_state::v4_ui_state`, `ui_state::safe_default_rule`.
- Sous une fenêtre modale ou verrouillé, aucune touche n'est envoyée au terminal distant ni ne déclenche de raccourci (`App::keys_blocked`) `[testé]`.

### Gestion des secrets
- `SecretString`/`SecretBytes` : zeroize à la destruction, `Debug` masqué, pas de `Clone` `[testé]` `secret::debug_is_masked`, `utf16_roundtrip`, `invalid_utf8_rejected`.
- Passphrases : DPAPI sur disque, jamais en clair `[testé]` (section 2, F2).
- Mot de passe Windows : CredUI, tampons effacés, jamais stocké `[lu]`.
- Champs Slint (passphrase du formulaire, invites masquées) : `SharedString` non effaçable, copiée aussitôt dans un `SecretString` puis champ vidé `[lu]` (limite connue).
- Identifiants SOCKS5 (V3) : `SocksAuth` (`SecretString`) côté cœur ; leur affichage passe par deux `SharedString` Slint non effaçables, vidées à l'arrêt, à la fermeture de la fenêtre et au verrouillage `[lu]` (même limite connue ; jamais au presse-papiers, sur disque ni au journal `[testé]` `tunnel::socks_authenticated_end_to_end`).
- Réponses keyboard-interactive : passent par des `String` (API russh) `[lu]`.
- Aucun `eprintln!` : les erreurs fatales et l'échec d'enregistrement des réglages passent par `platform::msgbox` (texte nettoyé, borné, sans secret) `[lu]`.

### Chargement des DLL (V3 B3)
- Première instruction de `main` : `platform::dll::restrict_dll_search` = `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` ; échec → arrêt (`fatal`), jamais de démarrage sans protection. Les DLL chargées PAR NOM ne sont plus cherchées ni dans le répertoire courant ni dans le PATH `[testé]` `dll_search::dll_search_restricted_to_system32` (une copie de `version.dll` plantée dans le répertoire courant se charge AVANT la restriction — témoin —, une autre plantée dans le répertoire courant et une dans le PATH sont refusées APRÈS ; `credui`, `crypt32`, `user32`, `shcore`, `dwmapi`, `uxtheme` toujours chargées ; DPAPI, thème, lecteurs, activation WinRT de Hello (`auth::hello_activation_check`, sans invite) fonctionnent). `LOAD_LIBRARY_SEARCH_APPLICATION_DIR` non nécessaire (aucune DLL livrée à côté de l'exe).
- Application réelle (build `measure`, bac à sable) : démarre, déverrouille (faux authentificateur), se ferme avec le code 0 ; modules chargés hors `%SystemRoot%` : l'exe seul `[testé]` (lancement manuel par l'agent, 2026-11-15). Imports statiques (résolus par le chargeur avant `main`) non concernés. Boîtes « Ouvrir/Enregistrer sous » (extensions du shell chargées par chemin absolu) : `[non vérifié]` (boîte modale), à tester à la main.

### Surfaces d'attaque
Serveur SSH (handshake, bannière ≤ 8 Kio, invites kbd ≤ 16), flux du terminal (VTE, OSC bornée), réponses SFTP (paquets ≤ 256 Kio/1 Mio, noms, listings ≤ 1 M entrées), fichiers locaux (`config`, Include, `known_hosts`, `secrets.json`, `settings.json`, clés privées), presse-papiers (collage), lancement de `wt.exe` (chemins absolus `%LOCALAPPDATA%\…\wt.exe` et `%SystemRoot%\System32\OpenSSH\ssh.exe`, jamais le PATH ; alias validé `^[A-Za-z0-9._-]+$`, sans `-` initial) `[testé]` `wt::tests::*`.
V2 : fichiers `meta.json`, `actions.json`, `raccourcis.json`, `tunnels.json` (bornés, validés, quarantaine) ; sauvegarde chiffrée importée (≤ 8 Mio, paramètres KDF bornés avant dérivation, AEAD) ; sortie des commandes distantes (≤ 4 Kio, nettoyée) ; connexions locales aux tunnels (127.0.0.1, ≤ 64, SOCKS5 ≤ 600 o / 10 s) ; serveurs intermédiaires ProxyJump (vérifiés comme la cible) ; fichier `.pub` à installer (validation stricte, script fixe) ; `known_hosts` réécrit (sauvegarde, préservation octet pour octet) ; exports CSV ouverts par un tableur (neutralisation des formules) ; raccourcis (jamais globaux, sonde `RegisterHotKey` immédiatement libérée) ; processus locaux lancés par les actions (sans shell, confirmation).

### Tests négatifs, point par point (vérification 13 du cahier des charges)
1. `ssh_config` vide/aléatoire/énorme/ligne trop longue/Include profond ou trop nombreux `[testé]` `doc::limits`, `doc::random_never_panics`, `resolve::random_input_never_panics`, `include_depth_limit`, `include_file_count_limit`, `included_file_limits`, `invalid_values_are_clean_errors`, `unknown_token_fails_closed`, `warnings_are_bounded`, `store::oversize_file_refused_on_load`, `store::random_documents_edit_scope`.
2. `known_hosts` aléatoire, ligne longue, fichier absent/vide/énorme `[testé]` `known_hosts::random_garbage_never_panics`, `long_line_skipped`, `load_missing_empty_and_oversize`, `invalid_lines_are_counted`, `append_rejects_bad_hosts`.
3. `secrets.json` corrompu/hostile → quarantaine `[testé]` `vault::corrupt_and_hostile_files`, `appfile::corrupt_file_is_quarantined`, `appfile::oversize_and_invalid_utf8_quarantined`.
4. `settings.json` corrompu/valeurs extrêmes `[testé]` `settings::corrupt_or_hostile_files_never_crash`, `settings::roundtrip_and_bounds`.
5. Flux du terminal aléatoire, mémoire bornée, OSC hostile `[testé]` `emu::random_input_never_panics_and_is_bounded`, `sanitize::osc_guard_cancels_long`, `osc_guard_random_bounded`, `sanitize::titles`.
6. Collage hostile (`ESC[201~`, contrôles, taille) `[testé]` `sanitize::paste_neutralised`, `paste_truncated`.
7. Réponses SFTP : noms hostiles, serveur muet, limites de paquets, octets aléatoires injectés dans les paquets `[testé]` `sftp::hostile_names_never_escape`, `sftp::silent_server_times_out`, `sftp::throughput_with_limits_extension`, `sftp::fuzzed_sftp_replies_never_panic_or_hang`.
8. Serveur SSH muet (connexion, authentification) `[testé]` `ssh::silent_server_times_out`, `ssh::server_silent_after_handshake_times_out_auth`.
9. Clés `.ppk`, données aléatoires, clé énorme `[testé]` `keys::rejects_putty_garbage_and_huge`.
10. Arguments de ligne de commande `[testé]` `args::errors`.
11. Conversions bornées (police, pixels) `[testé]` `font::conversions_are_bounded`.
12. Panique dans une tâche de transfert isolée `[testé]` `queue::panic_in_task_is_isolated`.
13. Aucun secret dans `Debug` `[testé]` `secret::debug_is_masked`.
14. V2, fichiers de données corrompus/hostiles/énormes `[testé]` `meta::tests::hostile_corrupt_and_huge_files`, `actions::tests::corrupt_hostile_files`, `shortcuts::tests::bindings_file_and_recheck`, `tunnel::tests::validation_and_file`, `known_hosts_edit::tests::file_removal_backup_rotation_and_hostile_input`.
15. V2, réseau hostile : SOCKS5 aléatoire/tronqué/IPv6/commandes interdites `[testé]` `socks::tests::*`, `tunnel::socks_valid_hostile_and_churn` ; saut ProxyJump muet ou à clé changée `[testé]` `ssh::proxy_jump_chains` ; commande distante muette, sortie énorme `[testé]` `ssh::exec_exit_codes_truncation_timeout_cancel`.
16. V2, sauvegarde altérée (chaque octet), tronquée, trop grosse, paramètres hors bornes, version inconnue `[testé]` `backup::tests::*`.
17. V2, valeurs piégées : CSV (formules), `.pub` (guillemets, `;`, `$(…)`, sauts de ligne), raccourcis texte invalide `[testé]` `export::tests::csv_formula_injection_and_quoting`, `keygen::tests::hostile_public_lines_refused`, `shortcuts::tests::text_roundtrip`.
18. V2, journal : injection de lignes (CR/LF/contrôles/`|`), troncature, file pleine, aucun secret `[testé]` `journal::tests::*`.

### Vérifications de l'exe livré (point 12 du cahier des charges)
- `target\release\sshclient.exe` reconstruit à la clôture V3 (`cargo build --release --locked`, SANS feature) : **27 403 776 octets** (V2 : 27 062 784 ; V1 : 21 038 080). Le retrait de RSA (`rsa`, `pkcs1`, `crypto-primes`) n'a PAS réduit la taille globale : +341 ko (340 992 octets, soit 333 Kio) au total, dont ~134 Kio dus à Control Flow Guard (B4) et le reste au code V3 ; l'effet propre du retrait de RSA n'a pas été isolé `[non vérifié]`.
- Drapeaux PE de l'exe livré (`dumpbin /headers`) `[testé]` : `C160` = HIGHENTROPYVA, DYNAMICBASE, NXCOMPAT, Control Flow Guard (+ Terminal Server Aware).
- Recherche binaire dans l'exe `[testé]` (clôture V3, même résultat qu'en V2) : `SSHCLIENT_FAKE_AUTH`, `SSHCLIENT_AUTO` (OPEN/CMD/QUIT), `EnvAuthenticator`, `fake_auth`, `_sandbox`, `testutil` : **0 occurrence**.
- Feature `dev-fake-auth` absente des features par défaut `[lu]` `app/Cargo.toml`, `platform/Cargo.toml` ; le module `fake_auth` n'est compilé qu'avec elle `[lu]` `platform/src/lib.rs:16`.
- Aucun `unsafe` hors `platform` `[testé]` (recherche textuelle) ; `core` en `forbid` `[lu]`.
- Profil release : `opt-level 3`, `lto fat`, `codegen-units 1`, `strip symbols`, `panic unwind`, `overflow-checks` ; `windows_subsystem = "windows"` hors debug `[lu]`.
- **Drapeaux PE (V3 B4)** relevés par `dumpbin /headers` et `/loadconfig` (Build Tools VS 2022 14.44) sur le build `measure` (= release + feature) : AVANT : `DLL characteristics 8160` = High Entropy VA (`HIGHENTROPYVA`), Dynamic base (`DYNAMICBASE`), NX compatible (`NXCOMPAT`), Terminal Server Aware ; pas de CFG. APRÈS `-C control-flow-guard` (`.cargo/config.toml`, cible `x86_64-pc-windows-msvc` seulement) : `C160` = les mêmes + **Control Flow Guard** ; `Guard Flags 00017500` (CF instrumented, FID table present, 0x1F7B fonctions) `[testé]`. Tests : 228 verts avec CFG. Repos (3 mesures alternées de 20 s, sans connexion, faux authentificateur) : CPU 0,000 % dans les deux cas ; privée 12,2–12,3 Mo sans CFG → 12,5–12,8 Mo avec (+0,3 à +0,5 Mo, ~3 %) ; working set +0,5 Mo. **Gardé** malgré cet écart mémoire (le prompt demandait « ne bouge pas ») : sécurité avant RAM dans l'ordre des priorités, écart ≈ 1 % de la cible de 50 Mo ; retour arrière = supprimer `.cargo/config.toml`. Exe livré : vérifié à l'étape H.
- clippy et tests verts (section 1).

---

## 6. Mesures et cibles

Source : `MESURES.md` (V1 et V2, mesures du 2026-11-14, build `measure` = release + `dev-fake-auth`, serveur de test local ; banc `app/tests/measure_v2.rs`). `[testé]` pour chaque ligne (mesure réelle).

| Mesure | Résultat | Cible | Verdict |
|---|---|---|---|
| Repos, 1 terminal connecté, 30 s (V1) | CPU 0,00 % ; working set 36,0 Mo ; privée 19,1 Mo | CPU < 0,5 % ; privée ≤ ~50 Mo | OK |
| Repos 30 s V2 : terminal connecté + verrouillage automatique armé + pastilles affichées | CPU 0,000 % ; working set 38,5 Mo ; privée 19,3 Mo | CPU < 0,5 % ; privée ≤ ~50 Mo | OK |
| V3 B4 : repos 20 s sans connexion, avec / sans Control Flow Guard (3 mesures alternées) | CPU 0,000 % / 0,000 % ; privée 12,5–12,8 / 12,2–12,3 Mo ; working set 31,2–32,1 / 30,6–31,5 Mo | CPU < 0,5 % ; privée ≤ ~50 Mo | OK (CFG gardé, +0,4 Mo) |
| Tunnel actif sans trafic, 30 s | CPU 0,000 % | ≈ 0 | OK |
| 3 × 1 000 connexions tunnelisées (client seul) | privée 1,5 → 1,9 Mio (après correction de la fuite russh, voir 9) | stable | OK |
| 500 hôtes avec pastilles | 65 s (ports fermés en boucle locale : ~2 s chacun sous Windows) ; mémoire stable | — | OK |
| Argon2id V3 64 Mio / 8 itérations (export) | 167 ms (release, 3 essais 166–170 ms ; 3 itérations = 66 ms, sous la cible) ; pic de mémoire privée 65,3 Mio transitoire mesuré dans le test platform (processus de test minimal), privée 1,1 → 1,1 Mio après 3 dérivations (V2 19 Mio/2 : 12 ms) ; `MESURES.md` donne 75,9 Mio de pic du processus (banc applicatif `measure_v3`, serveur de test et runtime chargés) : deux mesures différentes | 150–600 ms ; transitoire | OK `[testé]` `backup_dpapi::argon2_memory_released_after_derivation` (`--release --nocapture`) |
| Zéro réveil au repos, 10 s | minuteurs 5 → 5, rendus 5 → 5 | aucun minuteur répétitif | OK |
| Flux massif 50 Mo (appli) | < 1 s, 0,41 s CPU ; privée 25,6 → 25,4 Mo | UI réactive, pas de croissance | OK |
| Flux 50 Mo (`flood::fifty_mb_flood_memory_stable`) | privée 21,3 Mo après 10 Mo et 50 Mo (V1) ; test relancé à la clôture V2 : vert | pas de croissance | OK |
| Liste distante 20 000 fichiers | privée 22,0 Mo ; working set 40,9 Mo | — | OK |
| Débit SFTP local 50 Mo | 231–249 Mo/s, SHA-256 identiques | mesurer | OK |
| Spike étape B, flux 183×112 | 46,7 images/s | ≥ 30 images/s | OK |
| Taille de l'exe livré | 27,1 Mo (27 062 784 o ; V1 : 21,0 Mo) | ~12 Mo indicatif | **Écart** (dernière priorité, aucune optimisation dédiée : interface V2, ssh-key/argon2/chacha20poly1305, menus Slint) |

**V3 (2026-11-15, `MESURES.md` section V3, bancs `measure_v3` et application réelle)** `[testé]` :

| Mesure | Résultat | Cible | Verdict |
|---|---|---|---|
| Repos 30 s, terminal connecté (après stabilisation) | CPU 0,000 % (0 ms) ; privée 19,6 Mo ; working set 38,5 Mo | CPU < 0,5 % ; privée ≤ ~50 Mo | OK |
| Tunnel SOCKS authentifié sans trafic, 30 s | CPU 0,000 % | ≈ 0 | OK |
| 2 × 1 000 connexions SOCKS authentifiées (client seul) | privée 1,7 → 1,9 → 1,9 Mio | stable | OK |
| Job de dossier 5 000 fichiers dont 500 refusés | pic +2,7 Mio, retour +1,2 Mio (liste de 500 échecs) | borné | OK |
| Dépôt de 10 000 éléments | 178 ms, 1 minuteur, mémoire revenue | — | OK |
| Argon2id 64 Mio / 8 | 168 ms ; pic transitoire ; privée inchangée après | 150–600 ms | OK |

Aucune cible RAM/CPU dépassée.

**V4 (2026-11-15, en cours ; base de l'étape A et mesures par étape)** `[testé]` — cible V4 : CPU 0,000 % au repos, privée ≤ base A + 1,5 Mo, minuteurs N → N :

| Mesure | Base A (exe V3) | Après C (icônes) | Verdict |
|---|---|---|---|
| Repos sans connexion, 2 × 30 s | CPU 0 % ; privée 13,5–13,6 Mo | CPU 0 % ; privée 12,6 Mo | OK |
| Repos 1 terminal, 2 × 30 s | CPU 0 % ; privée 19,4 Mo | CPU 0 % ; privée 19,5 Mo | OK |
| Vue Fichiers 20 000 entrées, repos | CPU 0 % ; privée 22,3 Mo | CPU 0 % ; privée 22,5 Mo | OK (+0,2 Mo) |
| Banc headless, repos 10 s | minuteurs 5 → 5 | 5 → 5 | OK |
| Rendu complet 1280×800, 60 icônes (spike B) | — | +0,37 ms ; +0,14 Mio | OK (≤ 1 ms, ≤ 0,5 Mo) |
| Panneau Journal 500 lignes ouvert / 60 cycles (banc `ui_state::measure_panel_memory`) | — | +0,32 Mio ouvert ; plateau 8,65 → 8,67 Mio | OK (aucune fuite) |
| Palette : classement de 4 096 sessions (release, `palette::tests::bench_4096_sessions`) | — | 0,52–0,71 ms | OK (≤ 5 ms) |

---

## 7. Dépendances

Versions réelles de `Cargo.lock` : **649 paquets** en V3 (`[[package]]` comptés le 2026-11-15 ; V2 : 652, et non 651 comme écrit à la clôture V2 — l'audit du 2026-11-15 en compte 652), licences lues dans les `Cargo.toml` du registre. Builds en `--locked`.

| Crate (directe) | Version | Licence | Justification |
|---|---|---|---|
| tokio | 1.54.1 | MIT | imposé ; features minimales (rt, sync, time, net, fs, io-util, macros ; rt-multi-thread dans app) |
| russh | 0.65.1 | Apache-2.0 | imposé ; feature `ring` seule (V3 : `rsa` retirée, RUSTSEC-2023-0071) ; sans compression |
| russh-sftp | 3.0.1 | Apache-2.0 | imposé |
| alacritty_terminal | 0.26.0 | Apache-2.0 | imposé (Term + vte), sans PTY local |
| fontdue | 0.9.5 | MIT OR Apache-2.0 OR Zlib | imposé |
| slint (+ slint-build) | 1.18.1 | GPL-3.0-only OR licences Slint | imposé ; backend-winit + renderer-software + raw-window-handle-06 |
| zeroize | 1.9.1 | Apache-2.0 OR MIT | imposé |
| serde / serde_json | 1.0.229 / 1.0.154 | MIT OR Apache-2.0 | imposés |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | imposé (1.0.69 aussi présent en transitif) |
| windows | 0.62.2 | MIT OR Apache-2.0 | API Win32/WinRT, features listées dans `platform/Cargo.toml` |
| windows-future | 0.3.2 | MIT OR Apache-2.0 | IAsyncOperation de Hello ; déjà tiré par `windows` |
| raw-window-handle | 0.6.2 | MIT OR Apache-2.0 OR Zlib | HWND pour Hello ; déjà tiré par Slint/winit |
| chrono | 0.4.45 | MIT OR Apache-2.0 | horodatages locaux ; déjà tiré par russh-sftp |
| hmac / sha1 / data-encoding | 0.13.0 / 0.11.0 / 2.11.1 | MIT OR Apache-2.0 / idem / MIT | known_hosts hachés `|1|` ; déjà tirés par russh |
| tokio-util | 0.7.20 | MIT | `CancellationToken` ; déjà tiré par russh-sftp |
| chacha20poly1305 (V2, NOUVELLE) | 0.11.0 | Apache-2.0 OR MIT | AEAD de la sauvegarde chiffrée ; seule crate téléchargée par la V2 ; dépend de `aead`, `chacha20`, `poly1305`, `cipher` déjà présents ; features `alloc` |
| argon2 (directe, V2) | 0.6.0 | MIT OR Apache-2.0 | dérivation Argon2id de la sauvegarde ; déjà tiré par ssh-key ; features `alloc, zeroize` |
| ssh-key (directe, V2) | =0.7.0-rc.11 | Apache-2.0 OR MIT | génération ed25519 et chiffrement OpenSSH (bcrypt) ; même version que celle tirée par russh (pré-version, anomalie 7) ; features `std, ed25519, encryption, rand_core` |
| getrandom (directe, V2) / rand_core | 0.4.3 / 0.10.1 | MIT OR Apache-2.0 | aléa système (`SysRng`) pour la génération de clé ; déjà dans `Cargo.lock` |
| tokio, feature `process` (V2) | 1.54.1 | MIT | actions locales : attente du processus sans interrogation, `kill_on_drop` ; aucune nouvelle crate |
| windows, feature `Win32_UI_Input_KeyboardAndMouse` (V2) | 0.62.2 | MIT OR Apache-2.0 | sonde `RegisterHotKey` (conflit 4 des raccourcis) |
| slint, feature `unstable-winit-030` (V2) | 1.18.1 | idem slint | crochet `on_winit_window_event` pour horodater l'activité (verrouillage auto) sans interrogation ; aucune nouvelle crate (`i-slint-backend-winit` déjà compilée), API marquée instable : figée par `Cargo.lock` |
| sha2 (directe, V3) | 0.11.1 | MIT OR Apache-2.0 | empreinte SHA-256 de `actions.json` ; déjà tiré par ssh-key (aucune nouvelle crate, `default-features = false`) |
| unicode-width (directe, V3) | 0.2.3 | MIT OR Apache-2.0 | garde du terminal : MÊME classification « largeur nulle » qu'alacritty_terminal (même version) ; déjà tiré (aucune nouvelle crate) |
| subtle (directe, V3) | 2.6.1 | BSD-3-Clause | comparaison en temps constant des identifiants SOCKS5 ; déjà tiré par russh (aucune nouvelle crate, `default-features = false`) |
| futures-util | 0.3.34 | MIT OR Apache-2.0 | pipeline SFTP ordonné, isolation des paniques ; déjà tiré |
| dev : rand / sha2 | 0.10.3 / 0.11.1 | MIT OR Apache-2.0 | clés et empreintes de test |
| stub `pageant` | 0.2.5 (local) | GPL-3.0-only | remplace le vrai client Pageant |

Transitives notables : ring 0.17.14 (Apache-2.0 AND ISC), vte 0.15.0, **ssh-key 0.7.0-rc.11 (pré-version, tirée par russh)**, ml-kem (V3 : `rsa`, `pkcs1`, `crypto-primes` retirés), winit, parley/fontique/skrifa (texte Slint), dashmap (russh-sftp).

**Audit (V3)** : `cargo audit` a été exécuté HORS de cette machine le 2026-11-15 sur le `Cargo.lock` V2 (652 paquets) ; résultat (repris de `PROMPT-V3.md`) : RUSTSEC-2023-0071 (`rsa` 0.10.0-rc.18, Marvin, 5,9, aucune version corrigée) → **éliminé en V3** (B1) ; crates « non maintenues » sans correctif : `ttf-parser` 0.25.1 (via `fontdue`), `bincode` 2.0.1 (via `typed-index-collections`), `pin-utils` 0.1.1 (via `spin_on`), `zbus_names`, `zvariant`, `zvariant_derive` (D-Bus, Linux) → consignées et ignorées avec raison dans `deny.toml` (section 9) ; `ssh-key` 0.7.0-rc.11 pré-version tirée par russh. **Après V3 (2026-11-15)** : `cargo audit` 0.23.0 exécuté hors machine sur le `Cargo.lock` V3 (649 paquets) : 0 vulnérabilité, 6 avis « non maintenu », les 6 identifiants de `deny.toml` confirmés ; `cargo deny check licenses advisories` exécuté par l'utilisateur : « advisories ok, licenses ok » `[testé]` (relancé ici après resserrement : même résultat ; 4 avertissements « advisory not encountered » attendus pour les crates non compilées sous Windows). 7 licences jamais rencontrées retirées de `allow`. Ancienne mention V2 : non exécuté (section 9 anomalie 10). `deny.toml` à la racine (avis RustSec, licences autorisées : GPL-3.0-only, licences Slint, MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, Unicode-3.0, BSL-1.0, CC0-1.0, Unlicense — seules les licences réellement rencontrées ; `ring` clarifié `Apache-2.0 AND ISC`). Commandes à lancer par l'utilisateur : `cargo install --locked cargo-audit cargo-deny`, puis `cargo audit` et `cargo deny check licenses advisories` ; mise à jour ciblée `cargo update -p <crate>` si un avis a une version corrigée. `ssh-key` 0.7.0-rc.11 : pré-version consignée (anomalie 7).

---

## 8. Limites connues

### ssh_config `[testé]` `resolve::*` / `[lu]` `resolve.rs:216-365`
- Prises en compte (première valeur gagnante) : `Host` (`*` `?` `!`), `Include` (relatif au dossier ssh, `~`, jokers, profondeur 16, 256 fichiers), `HostName` (`%h`), `Port`, `User`, `IdentityFile` (cumulatif ≤ 32 ; `~ %d %u %h %r %%`), `ServerAliveInterval`, `ServerAliveCountMax`, `UserKnownHostsFile` (1er chemin), `StrictHostKeyChecking`, `IdentitiesOnly`, `IdentityAgent` (`none`/défaut ; autre chemin → agent non utilisé), `HostKeyAlias`, `PasswordAuthentication`, `PubkeyAuthentication`, `KbdInteractiveAuthentication`.
- **`Match` : non pris en charge**, bloc ignoré avec avertissement (y compris un `Include` dans un `Match`).
- **`ProxyJump` : géré (V2)** : ≤ 4 sauts, boucles et imbrication refusées, chaque saut authentifié et vérifié (known_hosts, TOFU), `direct-tcpip` de saut en saut. **`ProxyCommand` : non géré**, connexion refusée + « Ouvrir dans Windows Terminal ».
- `LocalForward` / `DynamicForward` de ssh_config : ignorés ; les tunnels se définissent dans l'application (`tunnels.json`). `RemoteForward` (`-R`) : hors périmètre.
- Ignorées (listées dans « Détails ») : toutes les autres, notamment `Ciphers`, `MACs`, `KexAlgorithms`, `HostKeyAlgorithms`, `PubkeyAcceptedAlgorithms`, `GlobalKnownHostsFile`, `CheckHostIP`, `UpdateHostKeys`, `VerifyHostKeyDNS`, `CertificateFile`, `Compression`, `ConnectTimeout`, `ConnectionAttempts`, `TCPKeepAlive`, `ForwardAgent`, `LocalForward`, `RemoteForward`, `DynamicForward`, `ControlMaster/Path/Persist`, `AddKeysToAgent`, `SendEnv`, `SetEnv`, `RequestTTY`, `RemoteCommand`, `LogLevel`, `PreferredAuthentications`, `CanonicalizeHostname`, `BindAddress`.

### Autres limites
- Champs Slint et réponses keyboard-interactive non effaçables en mémoire (section 5).
- CJK et emoji non rendus (petit cadre) ; pas d'IME ni de ligatures.
- **Noms distants non UTF-8 (V3 F, porte de décision)** : l'ancienne mention « échec de lecture du dossier » était INEXACTE pour russh-sftp 3.0.1 : `buf.rs::try_get_string` décode avec `String::from_utf8_lossy` (chaque octet invalide → U+FFFD), le listing réussit déjà ; le vrai risque était qu'un nom non UTF-8 devienne un AUTRE nom valide (`a\xFF\xFE.txt` → `a��.txt`) et qu'une opération vise un autre fichier réel. Conclusion de l'étude : un décodage tolérant exigerait un décodeur de paquets SFTP maison sur tout le flux entrant (surface d'attaque accrue) pour récupérer des octets que russh-sftp a déjà perdus ; **non fait**. Solution retenue, sans nouveau décodeur : toute entrée dont le nom contient U+FFFD est marquée `Entry::non_utf8`, affichée grisée en italique avec chaque octet perdu en `\x??` et « (nom non UTF-8 : opérations impossibles) », jamais visée par une opération (`Side::targets` l'écarte, message en barre d'état), ignorée avec avertissement par les parcours récursifs (copie, déplacement, suppression, droits), et tout chemin distant contenant U+FFFD est refusé par `names::check_remote_path` (toutes les requêtes) `[testé]` `sftp::non_utf8_remote_names_listed_never_used` (vrai nom `0xFF 0xFE` émis par le serveur de test, plus un fichier homonyme UTF-8 `a��.txt` jamais touché). Limites : les octets exacts ne sont pas affichés (`\x??`) ; un nom UTF-8 valide contenant réellement U+FFFD est traité de même (échec fermé) ; l'entrée n'est pas renommable depuis SshClient (à faire dans un terminal).
- V3 : une erreur sur un fichier n'arrête plus le job de dossier (étape E) ; au-delà de 1 000 échecs, ils sont comptés mais pas relançables un par un. L'envoi ne conserve que la date de modification (pas les droits).
- Certificats d'hôte refusés ; certificats utilisateur non gérés.
- **RSA non pris en charge (V3)** : ni clé utilisateur (fichier, `id_rsa`, agent), ni clé d'hôte (serveur à clé d'hôte RSA seule injoignable). Utiliser ed25519 (Outils > Générer une clé SSH…).

### Hors périmètre V1 (cahier des charges)
Actions rapides et raccourcis personnalisables, tunnels, ProxyJump, génération/installation de clés, gestion des entrées known_hosts, export/import chiffré, exports CSV/JSON, groupes/tags/favoris, pastille de statut, verrouillage manuel/automatique, journal, synchronisation, « garder à jour », édition distante, recherche distante, checksum, FTP/WebDAV/S3/SCP, glisser-déposer avec l'Explorateur, IME, emoji couleur, ligatures, recherche dans le terminal, multi-fenêtres.

### Hors périmètre V2 (`PROMPT-V2.md`)
Wake-on-LAN, tunnels distants (`-R`), raccourcis globaux hors fenêtre, ProxyCommand, police de repli CJK, noms distants non UTF-8, reprise par fichier dans un job de dossier, optimisation de la taille de l'exe, glisser-déposer avec l'Explorateur, synchronisation, édition distante, FTP/WebDAV/S3/SCP.

### Limites V4
- **Icônes** : `MenuBar` de la fenêtre (Fichier, Affichage, Outils) en texte seul : le `MenuBar` Slint 1.18 (menu natif) n'accepte pas d'élément `Path` ; ses entrées n'ont donc ni icône ni raccourci aligné.
- Icônes vectorielles dessinées pour l'application (aucun jeu tiers) : la lisibilité réelle aux échelles 125/150/200 % d'un vrai écran reste à vérifier à la main (section 11).

### Limites V3
- **Glisser-déposer : entrant seulement** (Explorateur → vue Fichiers = envoi). Aucun glisser-déposer SORTANT vers l'Explorateur : il exigerait d'écrire des fichiers temporaires en clair sur le disque (limite volontaire). Fichiers OneDrive non présents localement (« à la demande », points d'analyse) refusés.
- RSA non pris en charge (clés utilisateur, clés d'hôte, agent).
- SOCKS authentifié par défaut (Chrome/Edge : cocher « Sans authentification »).
- Noms distants non UTF-8 : affichés, jamais utilisables (section 8, ssh_config/autres limites).

### Autres limites V2
- « Hôtes connus » : `UserKnownHostsFile` des sessions gérés depuis la V3 (étape C), fichiers existants seulement, ≤ 16 ; `GlobalKnownHostsFile` non géré.
- Raccourcis : capture dans la fenêtre « Raccourcis clavier » et dans le formulaire d'action (V3 D) ; dans le formulaire, l'assignation et les réaffectations ne s'appliquent qu'à « Enregistrer ».
- ProxyJump : pas d'imbrication (un saut ayant son propre ProxyJump est refusé) ; forme `ssh://` refusée.
- Pastilles : un port fermé en boucle locale prend ~2 s sous Windows ; 500 hôtes peuvent prendre ~1 min.
- **SOCKS authentifié (V3)** : Chrome/Edge ne savent pas s'authentifier auprès d'un proxy SOCKS5 → pour eux, cocher « Sans authentification » (avertissement affiché) ; Firefox gère l'authentification. Les identifiants changent à chaque démarrage du tunnel (à ressaisir dans le navigateur). Tunnels Local : accessibles à tout compte de l'ordinateur (avertissement).
- Fenêtres V2 = panneaux modaux dans la fenêtre principale (pas de fenêtres système séparées).

---

## 9. Anomalies et pièges

### V3 — failles (étape B) : état
Revue indépendante (B6) faite par 3 sous-agents en lecture seule, qui n'ont pas écrit le code (fichiers locaux Windows ; terminal et secrets ; parseurs), puis corrections par l'agent principal. Gravités données par les réviseurs.

| # | Faille | Gravité | État |
|---|---|---|---|
| 1 | RUSTSEC-2023-0071 `rsa` (Marvin), sans correctif | moyenne | **corrigée** : RSA retiré du graphe (B1) `[testé]` `keys::tests::rsa_keys_refused_with_clear_message`, `ssh::rsa_identity_refused_ed25519_unchanged`, `ssh::client::tests::host_key_preference_never_announces_rsa` |
| 2 | Argon2id de la sauvegarde trop rapide (12 ms), mots de passe triviaux | moyenne | **corrigée** (B2) `[testé]` `backup::tests::{trivial_passwords_refused_for_new_exports, import_old_v2_parameters}`, `backup_dpapi::argon2_memory_released_after_derivation` |
| 3 | DLL cherchées dans le répertoire courant / le PATH | moyenne | **corrigée** (B3) `[testé]` `dll_search::dll_search_restricted_to_system32` |
| 4 | Binaire sans Control Flow Guard | faible | **corrigée** (B4, dumpbin) `[testé]` |
| 5 | Proxy SOCKS local utilisable par tout compte/processus | moyenne | **corrigée** (B5 : RFC 1929 par défaut) `[testé]` `tunnel::socks_authenticated_end_to_end` ; tunnels Local : avertissement seulement (limite) |
| 6 | Terminal : REP (`CSI 65535 b`) après un caractère de largeur nulle et diacritiques sans limite → mémoire sans borne, interface figée | **élevée** | **corrigée** : garde `sanitize::OscGuard` (REP ≤ 1 000, jeté après largeur nulle, ≤ 16 largeurs nulles consécutives, CSI ≤ 128 o sinon annulée) `[testé]` `emu::tests::rep_and_zero_width_are_bounded` |
| 7 | Terminal : OSC 8 stocké par cellule (Arc d'URI ≤ 1 Kio) → mémoire ∝ trafic | moyenne | **corrigée** : OSC 8 jetée par le garde `[testé]` `emu::tests::osc8_hyperlinks_dropped` |
| 8 | Terminal : réinjection de contenu distant (titre `CSI 21 t`, DECRQSS, ENQ, XTGETTCAP, OSC 52…) | — | **conforme** (aucune réponse ne renvoie de contenu distant) `[testé]` `emu::tests::no_reply_echoes_remote_content` |
| 9 | ssh_config : `%h%h…` amplifié (HostName puis IdentityFile) → > 20 Go, arrêt au démarrage (pastilles) | **élevée** | **corrigée** : résultat des jetons ≤ 4096 o `[testé]` `resolve::tests::token_amplification_is_bounded` |
| 10 | known_hosts : ligne non UTF-8 (commentaire Latin-1) ou > 16 Kio ignorée → `@revoked` perdu / clé changée vue « inconnue » (échec ouvert) | moyenne | **corrigée** : décodage tolérant, ligne longue analysée sur sa tête `[testé]` `known_hosts::tests::{non_utf8_comment_never_fails_open, long_line_skipped}` |
| 11 | Bannière SSH : `truncate` au milieu d'un caractère → panique de la tâche | moyenne | **corrigée** : `sanitize::clean_display` (borne en octets sur frontière, bidi retiré ; aussi invites keyboard-interactive) `[testé]` `sanitize::tests::clean_display_bounds_and_bidi` |
| 12 | SFTP : mémoire non bornée en octets (listing 1 M × 1 Kio, parcours récursif, avertissements par entrée) | moyenne | **corrigée** : `MAX_LISTING_BYTES` 64 Mio, `MAX_JOB_WARNINGS` 100 `[testé]` `remote::budget_tests::listing_budget_is_enforced` ; avertissements `[lu]` `transfer.rs::push_bounded` |
| 13 | « Déplacer » un dossier : fichiers « Ignorés » (conflit) puis source supprimée (perte de données) | moyenne | **corrigée** : fichier ignoré dans un dossier = avertissement → source gardée `[testé]` `sftp::v3_skip_in_folder_part_junction_and_case_collision` |
| 14 | `.part` ouvert sans `create_new` ; renommage final testé puis écrasant (TOCTOU) ; `A`/`a` en parallèle fusionnés | moyenne | **corrigée** : `.part` neuf en `create_new`, renommage final sans écrasement par lien dur (atomique ; repli test + renommage sur FAT/réseau) `[testé]` (même test, 3 répétitions parallèles) |
| 15 | `.part` lien/jonction suivi à l'écriture | faible-moyenne | **corrigée** : `.part` non ordinaire refusé, ouverture `FILE_FLAG_OPEN_REPARSE_POINT` puis vérification `[testé]` (même test : jonction, cible intacte) |
| 16 | Noms locaux : formes 8.3 (`LONGFI~1.TXT`), bidi (`\u{202E}gpj.exe`), `COM0`/`LPT0` | faible | **corrigée** `[testé]` `names::tests::v3_reserved_bidi_and_short_names` |
| 17 | Action locale à exécutable relatif (`cmd.exe` cherché d'abord à côté de l'exe) | faible | **corrigée** : chemin absolu exigé à l'exécution (message clair ; l'action n'est pas supprimée) `[testé]` `actions::tests::local_exit_code_timeout_and_cancel` |
| 18 | `backup::relativize` : longueur de `to_lowercase` (İ, signe Kelvin) → passphrase rattachée au mauvais chemin | faible | **corrigée** `[testé]` `backup::tests::home_paths` |
| 19 | Sortie d'action : caractères bidi affichés | faible | **corrigée** (`is_format_char`) `[lu]` `actions::clean_output` |
| 20 | Verrouillage : mots de passe de sauvegarde/génération et aperçu d'import (passphrases déchiffrées) conservés | faible | **corrigée** : `backup_cancel` + `keygen_cancel` au verrouillage `[lu]` `lock.rs::lock_with_reason` ; à vérifier à la main |
| 21 | Réponse keyboard-interactive non effacée sur « Annuler » ; réallocations `String` (UTF-16 → UTF-8, corps PEM) laissant des copies | faible | **corrigée** `[lu]` `conns.rs::kbd_prompts`, `secret.rs`, `keys.rs::pem_body` |
| 22 | `actions.json` modifié hors de l'application | faible | **corrigée** (empreinte SHA-256, confirmation forcée) `[testé]` ; limite : un programme du même compte peut réécrire fichier ET empreinte |

**Consignés (non corrigés, gravité faible, raison)** :
- Suppression récursive locale : course par échange de jonction pendant la suppression (`local.rs`), exploitation locale seulement ; piste : `std::fs::remove_dir_all` (suppression par handle).
- Envoi : un lien symbolique vers un FICHIER est suivi (choix V1 : la cible est envoyée) ; piste : avertissement si la cible sort de la racine envoyée.
- `local_rename` : test puis renommage (TOCTOU local) et renommage limité à la casse refusé.
- `resolve_links` : un STAT parallèle par lien d'un paquet READDIR (`join_all`), borné seulement par la taille du paquet (256 Kio).
- Réception : lecture jusqu'à EOF sans plafond par rapport à la taille annoncée (un serveur hostile peut remplir le disque ; un fichier qui grossit est légitime).
- ssh_config : chaque `resolve()` relit la configuration et ses Include (≤ 256 × 5 Mio) ; coût CPU élevé possible avec une configuration hostile et 500 pastilles.
- Chemins UNC (`\\hôte\partage`) acceptés dans `Include`/`IdentityFile`/`UserKnownHostsFile` (et dans une sauvegarde importée) : authentification SMB possible vers un hôte choisi par l'auteur du fichier `[non vérifié]`.
- serde_json : une passphrase avec `"`, `\` ou contrôle passe par un tampon interne non effacé lors de l'import `[non vérifié]`.
- Collage d'UNE ligne terminée par une fin de ligne hors bracketed paste : envoyé sans confirmation (choix V1).
- `TermCmd::Input` (frappes, dont un éventuel mot de passe sudo) : `Vec<u8>` non effacé (jamais journalisé ni affiché).
- Canal SFTP ouvert par `into_stream()` (la règle « jamais `into_stream` » vise `direct-tcpip`, un canal par tunnel ; SFTP : un canal par connexion, fermé avec elle).

**Ce qui reste côté dépendances (B7)** : audit `cargo audit` exécuté HORS machine le 2026-11-15 sur le `Cargo.lock` V2 (652 paquets ; voir `PROMPT-V3.md`) ; outils absents de cette machine (installation interdite). Après V3 (649 paquets) :
- RUSTSEC-2023-0071 (`rsa`) : **éliminé** (crate hors du graphe, B1).
- « Non maintenu », sans correctif, **consignés et ignorés avec raison dans `deny.toml`** : `ttf-parser` 0.25.1 (RUSTSEC-2026-0192, via `fontdue`, compilé), `pin-utils` 0.1.1 (RUSTSEC-2026-0441, via `spin_on`/Slint, compilé), `bincode` 2.0.1 (RUSTSEC-2025-0141, dans `Cargo.lock` via `typed-index-collections` mais non compilé), `zvariant` / `zbus_names` / `zvariant_derive` (RUSTSEC-2026-0370 / 0371 / 0372, D-Bus Linux, non compilés sous Windows). Identifiants relevés sur l'index rustsec.org le 2026-11-15, puis confirmés : audit `cargo audit` 0.23.0 hors machine (0 vulnérabilité sur le `Cargo.lock` V3 de 649 paquets, 6 avis « non maintenu », 6 identifiants confirmés) et `cargo deny check licenses advisories` exécuté par l'utilisateur le 2026-11-15 : « advisories ok, licenses ok » `[testé]`. Aucun `allow` de licence ajouté ; 7 licences jamais rencontrées retirées après V3.
- `ssh-key` 0.7.0-rc.11 : pré-version tirée par russh (`=rc.11`), rc.12 disponible mais incompatible avec la contrainte de russh (anomalie 7).

### Anomalies du rapport V1 : état après l'étape B de la V2
1. **Écart de documentation** (« ≈ 170 tests ») — **corrigé** : décompte réel tenu à jour (section 1 et journal).
2. **Erreurs invisibles en release** — **corrigé** : `platform::msgbox::show_error` (`MessageBoxW`, texte nettoyé et borné à 1024 caractères, sans secret) pour arguments invalides / démarrage / création de fenêtre (`main.rs::fatal`), erreur de boucle UI, échec d'enregistrement des réglages (une seule fois par session, `Ctx::save_error_shown`) `[testé]` `msgbox::tests::clean_bounds_and_strips_controls` (nettoyage) ; affichage réel `[non vérifié]` (boîte modale, non lancée en test). Fichier mis en quarantaine : dialogue + ligne dans la barre d'état `[lu]` `lock.rs::unlock`. Plus aucun `eprintln!` dans `app`, `core`, `platform` hors tests `[testé]` (recherche textuelle).
3. **Réglages enregistrés seulement à la fermeture** — **corrigé** (F7 ci-dessus).
4. **Police et scrollback sans interface** — **corrigé** (F5 ci-dessus).
5. **Feature `testutil` sans effet** — **corrigé** : `#[cfg(any(test, feature = "testutil"))] pub mod testutil;` ; la feature est activée par les dev-dependencies (`app`, `platform`, et `core` lui-même via une dev-dependency sur son propre chemin pour ses tests d'intégration et son exemple). Exe release : `testutil`, `_sandbox` : 0 occurrence `[testé]` (recherche binaire, étape B).
6. **Lancement de Windows Terminal** — **corrigé** : `app/src/wt.rs` ; `%SystemRoot%\System32\OpenSSH\ssh.exe` et `%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe` par chemins absolus résolus à l'exécution, aucune recherche dans le PATH, message clair si absent ; alias `^[A-Za-z0-9._-]+$` sans `-` initial `[testé]` `wt::tests::absolute_paths_only_no_path_fallback`, `wt::tests::alias_validation`. Lancement réel `[non vérifié]`.
7. **Dépendance en pré-version** `ssh-key 0.7.0-rc.11` (tirée par russh 0.65.1) — **consignée** : pas de version stable compatible avec russh 0.65 ; gravité faible (crate RustCrypto maintenue, utilisée pour le décodage des clés OpenSSH, entrées bornées à 256 Kio et refus `.ppk` avant décodage).
8. **Test du faux authentificateur** — **exécuté** : `cargo test -p sshclient-platform --features dev-fake-auth` → `fake_auth::tests::modes` OK (7 tests platform avec la feature) `[testé]`. Reste hors du décompte par défaut (feature).
9. **Hello « appareil occupé » = refus** — **documenté** (section 4).
10. **Audit des dépendances (B1) non exécuté** — **bloqué** : la commande `cargo install --locked cargo-audit cargo-deny`, autorisée par `PROMPT-V2.md`, a été refusée par le contrôle des permissions de l'environnement d'exécution (Claude Code, mode automatique). `deny.toml` minimal ajouté (licences compatibles GPL-3.0-only, avis RustSec) ; à lancer par l'utilisateur : `cargo install --locked cargo-audit cargo-deny`, puis `cargo audit` et `cargo deny check licenses advisories`. **Résolu après V3 (2026-11-15)** : audit hors machine (0 vulnérabilité, `Cargo.lock` V3 649 paquets) et `cargo deny` réel de l'utilisateur : « advisories ok, licenses ok » (section 7).

### Fuzzing SFTP (étape B7)
`core/tests/sftp.rs::fuzzed_sftp_replies_never_panic_or_hang` `[testé]` : le vrai serveur SFTP de test derrière un relais qui altère ses réponses (40 graines, 5 modes : octets inversés, octets aléatoires insérés, longueur de paquet hostile `0`/`0x7fffffff`/`u32::MAX`, troncature puis fermeture, bruit pur), opérations ouverture/listing/realpath/stat/téléchargement 300 Kio avec délai 1 s. Vérifie : 0 panique (crochet de panique), chaque graine < 10 s, ≥ 20 graines sur 40 en erreur propre (le fuzzing agit), connexion SSH intacte ensuite. Mémoire : bornée par `max_packet_len` (`MAX_SFTP_PACKET_BYTES`) passé à russh-sftp `[lu]` ; une longueur `u32::MAX` est refusée sans allocation (le test ne fait pas d'abandon mémoire) `[testé]`.

### Défauts découverts et corrigés pendant la V2
- **Lecture après libération** (V1) dans `platform::auth::token_user` (copie d'un `TOKEN_USER` dont le SID pointait dans le tampon libéré) : corrigé à l'étape G.
- **Fuite russh 0.65** (~1 Kio par canal `direct-tcpip` fermé d'abord côté client) : contournée par `core::ssh::pipe` (attente du `CHANNEL_CLOSE` du serveur), mesurée avant/après (MESURES.md, étape I).
- F5 dans la vue Fichiers capté par « Actualiser les statuts » (étape C) : corrigé à l'étape E (raccourcis fixes prioritaires).
- Glyphes absents de la police de l'interface (✕, ◌, ▾, ▸) : remplacés (×, …, −, +) après inspection des captures.

### Pièges rencontrés pendant le développement (relevés dans le code et l'historique)
- V2 : le serveur de test renvoyait en écho les données de tous les canaux, `direct-tcpip` compris (bannière SSH dupliquée → « Bad packet size ») : un canal relayé ne doit jamais passer par le gestionnaire d'écho.
- V2 : Perl/sed interpolent `@`, `$`, `` dans les remplacements : préférer l'outil d'édition pour le code contenant ces caractères ; Python absent de la machine.
- V2 : en test, un `RefCell` emprunté dans l'argument d'un appel reste emprunté pendant l'appel (banc headless).
- V2 : rafales de plus de ~4 000 connexions en boucle locale : épuisement des ports éphémères (TIME_WAIT).
- vte (feature `std`) accumule une OSC sans limite → garde en amont qui met l'OSC en tampon et la jette au-delà de 1 Kio (vte dispatche même sur CAN).
- alacritty_terminal panique (dépassement) sur un défilement extrême → delta borné.
- `russh-sftp` (`SftpSession`) n'expose ni les extensions ni la lecture incrémentale → `RawSftpSession` + `init` refait.
- La file de transferts lancée depuis le thread UI paniquait → elle capture le `Handle` du runtime à sa création.
- Le serveur russh retire « password » après un échec : le client respecte la liste et passe à keyboard-interactive.
- Slint : un callback ne peut pas s'appeler `row` ; contraintes de largeur dépendantes de la largeur → boucle de mise en page (colonnes en positionnement absolu) ; interpolation `"\{x}"` perdue quand le source était écrit par un heredoc.
- Heredocs bash : les `\` peuvent être altérés → écrire les sources avec l'outil d'édition. PowerShell 5.1 lit les scripts sans BOM en ANSI.
- Une IdentityFile contenant une espace doit être entre guillemets (l'éditeur le fait).
- L'automatisation des mesures envoyait la commande caractère par caractère → envoi d'un bloc.
- La Rust GNU en tête du PATH masque la toolchain MSVC.

---

## 10. Commandes

```bash
# Git Bash : toolchain MSVC du projet
export PATH="$HOME/.cargo/bin:$PATH"
cd SshClient

cargo fmt --all                                     # (vérif : cargo fmt --check)
cargo clippy --all-targets -- -D warnings
cargo test --locked                                 # 251 tests, ~1 min 30 (ssh.rs ~30 s)
cargo test -p sshclient-platform --features dev-fake-auth   # + fake_auth::tests::modes
cargo test -p sshclient --test ui_headless -- --ignored    # 49 captures PNG dans _sandbox/captures (à inspecter puis supprimer)
# Mesures V3 (serveur interne ; MESURE_PORT/MESURE_DIR = serveur externe, tunnels seulement)
cargo test --release -p sshclient --test measure_v3 -- --ignored --nocapture
cargo test --release -p sshclient-platform --test backup_dpapi argon2 -- --nocapture   # durée Argon2id
cargo test -p sshclient --lib -- --ignored capture_term_png
# Mesures V2 (client seul : serveur de test dans un autre processus)
cargo build --release -p sshclient-core --example test_server
#   lancer target\release\examples\test_server.exe <bac à sable> --seconds 200, puis :
#   MESURE_PORT=<port> MESURE_DIR=<bac à sable> cargo test --release -p sshclient --test measure_v2 -- --ignored --nocapture
#   (MESURE_SERIES=n, MESURE_PASTILLES=1, MESURE_TEMOIN=1 : options)

cargo build --release --locked                      # EXE LIVRÉ : target\release\sshclient.exe (sans dev-fake-auth)
cargo build --profile measure -p sshclient --features dev-fake-auth --locked   # mesures, JAMAIS livré

# Audit (à lancer par l'utilisateur : installation refusée à l'agent)
cargo install --locked cargo-audit cargo-deny
cargo audit
cargo deny check licenses advisories                # deny.toml à la racine
```

Vérification de l'exe livré (PowerShell) :
`Select-String -Path target\release\sshclient.exe -Pattern SSHCLIENT_FAKE_AUTH -SimpleMatch` → aucun résultat attendu.

Lancement dans un bac à sable (jamais le vrai `.ssh`) :
```powershell
New-Item -ItemType Directory -Force .\_sandbox\ssh, .\_sandbox\data
.\target\release\sshclient.exe --ssh-dir .\_sandbox\ssh --data .\_sandbox\data
# mesures : $env:SSHCLIENT_FAKE_AUTH='ok' ; .\target\measure\sshclient.exe --ssh-dir ... --data ...
Remove-Item -Recurse -Force .\_sandbox
```
Défauts sans argument : `%USERPROFILE%\.ssh` et `%APPDATA%\SshClient`.

---

## 11. À tester à la main (par l'utilisateur)

| Point | Statut |
|---|---|
| Windows Hello réel (ouverture, refus, annulation, indisponible, à chaque connexion avec passphrase stockée ; déverrouillage après « Verrouiller » et après inactivité ; avant export/import de sauvegarde ; enregistrement de la passphrase d'une clé générée) | non testé (impossible en automatique) |
| Mot de passe Windows réel via CredUI (3 échecs → fermeture, compte sans mot de passe) | non testé |
| Vrai serveur et vrai `known_hosts` (hôte connu, inconnu, clé différente, haché) ; suppression d'une entrée dans la fenêtre « Hôtes connus » | non testé (réseau limité à 127.0.0.1) |
| Agent OpenSSH Windows réel (`\.\pipe\openssh-ssh-agent`) | non testé (interdit de toucher l'agent) |
| ProxyJump réel (1 à 2 sauts, alias et `user@hôte:port`, clé d'hôte du saut) | non testé |
| Tunnel réel vers un vrai service (ex. base de données en `-L`, navigateur via SOCKS5) | non testé |
| Installation d'une clé publique sur un vrai serveur (authorized_keys créé avec 700/600, pas de doublon) | non testé (script vérifié avec le `sh` de Git en bac à sable) |
| Actions distantes réelles (y compris `sudo` autorisé sans mot de passe par sudoers) et locales | non testé |
| AltGr et touches mortes AZERTY : terminal ET capture de raccourcis (Ctrl+Alt = AltGr) | non testé |
| Verrouillage automatique réel (souris/clavier repoussent l'échéance) | non testé (crochet winit) |
| Boîte de message native (arguments invalides, réglages non enregistrables) | non testé |
| DPI multi-écrans (déplacement de fenêtre entre écrans d'échelles différentes) | non testé |
| `config` réel avec Include / Match / ProxyCommand (avertissements, refus + Windows Terminal) | non testé |
| « Ouvrir dans Windows Terminal » (`wt.exe` dans `%LOCALAPPDATA%\Microsoft\WindowsApps`) | non testé (lancement interdit pendant les tests) |
| Reprise d'un vrai `secrets.json` de `SshSessionManager.ps1` | non testé |
| Import d'une sauvegarde chiffrée sur un autre poste / profil | non testé |
| **V3** : import d'une ANCIENNE sauvegarde V2 (Argon2id 19 Mio / 2) ; nouvel export refusé avec un mot de passe trivial | non testé à la main (`[testé]` en automatique) |
| **V3** : glisser-déposer depuis l'Explorateur (fichiers, dossier, plusieurs éléments, raccourci/jonction refusés, application verrouillée → rien, sans vue Fichiers → message) | non testé (OLE réel) |
| **V3** : tunnel SOCKS authentifié avec Firefox (identifiants de la fenêtre « Tunnels ») ; Chrome avec « Sans authentification » | non testé |
| **V3** : démarrage sans DLL dans le PATH ni le dossier courant (lancer depuis un dossier quelconque, PATH réduit) ; boîtes « Ouvrir / Enregistrer sous » (extensions du shell) toujours fonctionnelles malgré la restriction des DLL | non testé |
| **V3** : clé RSA existante (`id_rsa`) → message « clé RSA non prise en charge… » ; serveur à clé d'hôte RSA seule → échec de négociation | non testé sur un vrai serveur |
| **V3** : verrouillage avec l'aperçu d'import ouvert → aperçu fermé et détruit | non testé |
| **V3** : « Hôtes connus » sur un `UserKnownHostsFile` réel ; capture du raccourci dans le formulaire d'action (AZERTY) ; « Terminé avec N erreur(s) » et « Relancer » sur un vrai serveur | non testé |
| **V3** : premier lancement après la V2 : avertissement « actions.json … n'a pas d'empreinte connue » si des actions locales sans confirmation existent (attendu, une seule fois) | non testé |
| **V4** : icônes nettes à 100/125/150/200 % sur un vrai écran | non testé (captures headless seulement) |
| **V4** : Échap et Entrée sur chaque dialogue critique (clé d'hôte inconnue, conflit « existe déjà », suppressions, action confirmée, aperçu d'import, fermeture avec transferts, collage multi-ligne) : Entrée = Annuler/Ignorer, Échap = Annuler ; Tab reste dans la fenêtre ; à la fermeture, la frappe repart dans le terminal | non testé à la main (`[testé]` en headless) |
| **V4** : panneau latéral : ouvrir Journal/Tunnels/Actions/Hôtes connus (bande d'icônes et menu Outils) en continuant à taper dans un terminal ; glisser la poignée (20–50 %) ; verrouiller avec un panneau ouvert (fermé, rien de visible) puis déverrouiller (rouvert) | non testé à la main |
| **V4** : glisser des onglets à la souris (réordonner, déposer sur l'autre groupe en côte à côte, Échap pendant le glisser, clic milieu) à 100 % et à 150–200 % (DPI) ; beaucoup d'onglets : chevrons | non testé à la main (`[testé]` en headless à 100 %) |
| **V4** : palette Ctrl+Maj+P sur un clavier AZERTY (dans un terminal, la vue Fichiers, un champ) ; Ctrl+P et Ctrl+K restent au shell distant ; connexion par la palette à une session à passphrase stockée (Windows Hello redemandé) ; action confirmée lancée depuis la palette (confirmation affichée) | non testé à la main |

---

## 12. Prochaines étapes candidates, par priorité

1. **Sécurité/robustesse** : (fait le 2026-11-15 : `cargo deny check licenses advisories` réel « advisories ok, licenses ok », identifiants RUSTSEC confirmés ; à relancer à chaque mise à jour de `Cargo.lock`) ; traiter les 11 points consignés de la revue (section 9), en premier les chemins UNC (`Include`/`IdentityFile`/sauvegarde) et la suppression récursive par handle.
2. Signaler en amont à russh 0.65 la fuite des canaux fermés d'abord côté client (contournée par `ssh::pipe`) et la croissance côté serveur observée par le banc V3 ; revoir à chaque mise à jour de russh.
3. Tunnels distants (`-R`), ProxyCommand, police de repli CJK (hors périmètre V3, à arbitrer).
4. Interface (traitée dans une autre version) : refonte, icônes, relance des échecs groupée.
5. Taille de l'exe (`opt-level = "s"` sur les crates UI) : dernière priorité.

Points d'appui : `core::ssh::Connection` (`exec`, `direct_tcpip`, `connect` en chaîne), `core::tunnel`, `core::socks`, `core::backup`, `core::dropfiles`, `core::sftp::{transfer,queue}`, `controller::{list,actions,tunnels,keys,backup,files}`, `ui/*.slint`. Spécifications : `PROMPT-V2.md`, `PROMPT-V3.md` (racine du dépôt).

---

## 13. Journal des modifications

### Entrées détaillées
- **2026-11-15 — V4 Étape G : palette de commandes (chantier 3).** Résumé : `core::palette` (classement pur sans accents, bornes `MAX_PALETTE_*` dans `limits.rs`) ; `controller/palette.rs` (éléments reconstruits à l'ouverture, exécution par les fonctions existantes, fermeture et vidage au verrouillage) ; `CommandPalette` (`ui/palette.slint`) ; raccourci fixe Ctrl+Maj+P (terminal, Fichiers, global ; refusé à l'assignation) ; entrée de menu Affichage. Fichiers : `core/src/{palette,limits,shortcuts,lib}.rs`, `app/src/controller/{palette,mod,actions,lock,tabs,prefs,wire}.rs`, `app/src/term/input.rs`, `app/ui/{palette,app}.slint`, `app/tests/{ui_state,ui_headless,icons_gallery}.rs`, `REPRISE.md`, `V4-ETAT.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**265 OK**, 7 ignorés ; +3 : `palette::tests::{ranking_and_accents, bounds, hostile_queries}` ; section `palette_keyboard_confirmation_and_lock` dans `ui_state::v4_ui_state` ; `input::tests::shortcuts_and_ignored` et `shortcuts::tests::conflict_classification` étendus ; +1 ignoré : `palette::tests::bench_4096_sessions`), microbanc release (≤ 0,71 ms), banc `ui_headless` (palette clair/sombre inspectée ; minuteurs (5, 5) → (5, 5)). Impact sécurité : aucune exécution sans la confirmation exigée, rien d'interrogeable verrouillé, aucune trace ; RAM : éléments seulement palette ouverte ; CPU : classement à la frappe, aucun minuteur. **Étape G terminée.**
- **2026-11-15 — V4 Étape F : onglets manipulables (chantier 4).** Résumé : module pur `controller/taborder.rs` (réordonner, déplacer, retirer/insérer avec actif valide) utilisé par `tabs.rs` (`tab_reorder`, `tab_drop_other`, `move_to_group_at`) ; barre d'onglets réécrite (largeur uniforme, chevrons de défilement, glisser à seuil de 5 px, repère, dépôt sur l'autre groupe, Échap, clic milieu). Fichiers : `app/src/controller/{taborder,tabs,wire,mod}.rs`, `app/ui/{tabs,app}.slint`, `app/tests/{ui_state,ui_headless}.rs`, `REPRISE.md`, `V4-ETAT.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**262 OK**, 6 ignorés ; +4 : `controller::taborder::tests::{reorder_basic_and_out_of_bounds, move_to_group_and_empty_group, random_sequences_keep_invariants, insertion_index_bounds}` ; section `tabs_reorder_and_drop_other` dans `ui_state::v4_ui_state`), banc `ui_headless` (`v4_tab_drag` : glisser réel et Échap ; minuteurs (5, 5) → (5, 5)). Impact sécurité : aucune touche vers le terminal pendant un glisser ; RAM : aucune ; CPU : évènements pointeur seulement, aucun minuteur. **Étape F terminée.**
- **2026-11-15 — V4 Étape E : panneau latéral non modal (chantier 2).** Résumé : `controller/panel.rs` (`Panel`, `panel_toggle/open/prepare/close/clear_models/lock/unlock/ratio_committed`) ; `PanelFrame` ; Journal, Tunnels, Actions, Hôtes connus convertis en panneaux en colonne (≥ 320 px) dans la vue principale, poignée et bande d'icônes ; retirés de `modal_open` ; verrouillage : fermés et vidés, rouverts au déverrouillage (tunnel resélectionné) ; retours asynchrones gardés ; `settings.json` : `panel_ratio` borné (`limits::bounded_ratio`, constantes de disposition V4 dont le partage des groupes 0,15–0,85, jusque-là en dur dans `settings.rs`). Fichiers : `core/src/limits.rs`, `app/src/{settings,main}.rs`, `app/src/controller/{panel,mod,actions,keys,lock,tunnels,prefs,wire}.rs`, `app/ui/{frame,app,journal,tunnels,actions,keys,icons}.slint`, `app/tests/ui_state.rs`, `REPRISE.md`, `V4-ETAT.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**258 OK**, 6 ignorés ; +3 : `limits::tests::ratios_bounded`, `settings::tests::panel_ratio_bounded_on_load`, `controller::panel::tests::panel_codes_roundtrip_and_unknown` ; section `side_panel_exclusive_non_modal_and_lock` ajoutée à `ui_state::v4_ui_state` ; +1 ignoré : `ui_state::measure_panel_memory`), banc `ui_headless` (minuteurs (5, 5) → (5, 5), panneaux inspectés à 1280×800 et 800×500), `measure_panel_memory` en release. Impact sécurité : identifiants SOCKS et contenus vidés à la fermeture et au verrouillage ; RAM : +0,32 Mio panneau Journal ouvert, rien fermé ; CPU : aucun minuteur. **Étape E terminée.**
- **2026-11-15 — V4 Étape D : cadre commun des fenêtres internes, défauts sûrs (chantier 6).** Résumé : `DialogFrame` réécrit (en-tête icône/titre/fermer focalisable, corps `ScrollView`, pied `[FrameButton]`, `default-button`, `focus-default`, sentinelles de Tab, voile non fermant) et appliqué aux 12 fenêtres (dont `GenericDialog`, `SessionForm`, `PermsDialog` qui avaient leur propre carte) ; `DialogSpec::default` + `dialogs::safe_default` (dernier bouton par défaut, primaire et focalisé) ; `App::keys_blocked` (fuite clavier vers le terminal sous un dialogue sans champ, corrigée) ; retour du focus à la vue active (`modal-open`, `refocus-tick`) ; banc de tests d'état `app/tests/ui_state.rs` (application réelle headless, vrais évènements clavier) ; captures de contrôle 800×500 et 200 % (`ui_headless::v4_frames`). Fichiers : `app/ui/{frame,dialogs,prefs,actions,shortcuts,tunnels,keys,backup,journal,app,term,files}.slint`, `app/src/controller/{dialogs,actions,tabs,files}.rs`, `app/tests/{ui_state,ui_headless,icons_gallery}.rs`, `REPRISE.md`, `V4-ETAT.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**255 OK**, 5 ignorés ; +2 : `ui_state::v4_ui_state`, `ui_state::safe_default_rule`), banc `ui_headless` (`--ignored` : minuteurs (5, 5) → (5, 5), 22 captures V4 inspectées). Impact sécurité : + (Entrée ne confirme plus « Coller », « Accepter la clé », « Supprimer »… ; plus aucune frappe vers le distant pendant un dialogue) ; RAM : un `ScrollView` par fenêtre ouverte seulement ; CPU : aucun minuteur. **Étape D terminée.**
- **2026-11-15 — V4 Étape C : jeu d'icônes vectorielles (chantier 1).** Résumé : `app/ui/icons.slint` (`enum IconName` de 55 noms, `Icon` à un seul `Path` dont le tracé est choisi par une fonction pure, `IconButton` avec infobulle et libellé accessible, `ToolButton` icône + texte) ; tous les symboles texte/emoji de l'inventaire remplacés (onglets, sessions et pastilles, sections, favoris, vue Fichiers et sa file, barre d'outils, actions, écran de verrouillage, bandeaux, barre d'état, tunnels) ; `FileRow.icon` calculé par `files.rs::file_icon` (table bornée d'extensions) ; `TabRow.state` (pastille connecté/en cours/déconnecté), `SessionRow.fav_header`, `TransferRow.upload` ; défaut V3 corrigé : bouton de fermeture d'onglet recouvert par l'onglet suivant. Mesures (build `measure`, mêmes méthodes qu'en A) `[testé]` : sans connexion CPU 0 %, privée 12,6 Mo (base A 13,5–13,6) ; 1 terminal CPU 0 %, privée 19,5 Mo (19,4) ; vue Fichiers 20 000 entrées CPU 0 %, privée 22,5 Mo contre **22,3 Mo pour l'exe V3 mesuré juste avant** (+0,2 Mo ; liste virtualisée : seules les lignes visibles instancient une icône) ; banc `ui_headless` : minuteurs (5, 5) → (5, 5), captures principales inspectées. Fichiers : `app/ui/{icons,theme,tabs,sessions,files,app,actions,dialogs,term,tunnels}.slint`, `app/src/controller/{files,list,tabs,tunnels}.rs`, `app/tests/icons_gallery.rs`, `REPRISE.md`, `V4-ETAT.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**253 OK**, 5 ignorés ; +2 : `icons_gallery::icon_names_all_used_or_reserved`, `controller::files::tests::file_icons_by_kind_and_extension` ; +1 ignoré : `icons_gallery::icon_gallery`), bancs `icons_gallery` et `ui_headless` (`--ignored`). Impact sécurité : aucun (affichage) ; RAM : +0,1 à +0,2 Mo ; CPU : 0 % au repos, aucun minuteur. **Étape C terminée.**
- **2026-11-15 — V4 Étape B : spike des icônes `Path` (porte de décision) : GO.** Résumé : banc temporaire `app/tests/icons_spike.rs` (macro `slint!`, `MinimalSoftwareWindow`) : 4 icônes (déconnecter, étoile pleine, dossier, verrou) en `Path` 24×24, trait arrondi `stroke-line-cap/join: round`, épaisseur `taille × 1,75/24`, couleur par propriété, rendues à 14/16/20/24 px et à 100/125/150/200 %, clair et sombre, avec agrandissements ×4 inspectés (outil Read) : nettes et lisibles dès 14 px, bien alignées, aucune fuite hors case `[testé]` (inspection). Microbanc release, écran 1280×800 rendu complet (300 rendus) : vide 0,79–0,80 ms, 60 symboles texte 0,89–0,90 ms, **60 icônes 1,17 ms (+0,37 ms vs vide, +0,27 ms vs texte)** ; mémoire privée **+0,14 Mio** de plus que l'écran vide (deux passes concordantes ; mesure bruitée par le tampon de rendu de 4 Mio) `[testé]`. Critères (≤ +1 ms, ≤ +0,5 Mo, net ≥ 16 px) remplis → **GO**. Constat utile à l'étape C : `commands` accepte une EXPRESSION (choix dynamique du tracé) → un seul `Path` par icône, sans `if`. Aucune nouvelle crate : `zeno`/`lyon_path` (rendu `Path` du moteur logiciel, feature `path` activée par `std`) étaient déjà compilés. Piège : `color` est une propriété réservée d'un composant (`tint` utilisé) ; un `Rectangle` sans `y` explicite est centré dans son parent. Spike supprimé après mesure (la galerie de l'étape C le remplace). Fichiers : `REPRISE.md`, `V4-ETAT.md`. Tests lancés : `cargo test --release -p sshclient --test icons_spike -- --ignored --nocapture` (2 passes), captures supprimées. Impact : aucun sur le code livré. **Étape B terminée.**
- **2026-11-15 — V4 Étape A : préparation et base de mesure.** Résumé : début de la V4 (`PROMPT-V4.md` versionné, point de reprise `V4-ETAT.md`) ; environnement vérifié (`rustc -vV` : hôte `x86_64-pc-windows-msvc`) ; tag `v3-final` posé sur `c2feb38` (Post-V3) ; base verte. Inventaire de l'interface : 15 fichiers `app/ui/*.slint` ; symboles texte/emoji servant d'icônes : onglets `⌨ 🗂 ✕`, vue Fichiers `↑ 🔄 ▲▼ 📁 🔗 📄 ▶▼ ✕`, liste des sessions `● × … ○` (pastilles), `+ −` (sections), `★ ☆`, barre d'outils `◀ ▶ 🔒`, barre d'actions `＋`, écran de verrouillage `🔒`, case « ★ Favori », textes `● actif`/`○ arrêté` des tunnels ; fenêtres internes sur `DialogFrame` (`frame.slint` : voile, carte, titre, Échap = fermer, aucune gestion d'Entrée) : Réglages, Actions, Raccourcis, Tunnels, Génération de clé, Hôtes connus, Sauvegarde, Aperçu d'import, Journal ; cartes propres : `GenericDialog` (Entrée = bouton 0, Échap = dernier : **défaut non sûr** pour « Coller », clé d'hôte, suppression… à corriger en D), `SessionForm`, `PermsDialog`, `LockScreen` ; menus contextuels NATIFS (`ContextMenuArea` + `Menu` : sessions, onglets, boutons d'action ; aucun dans la vue Fichiers ni le terminal) et `MenuBar` Slint ; infobulle : élément `Tooltip` Slint sur les boutons d'action seulement ; `modal_open` (`controller/actions.rs`) ; routage clavier `tabs.rs::{term_key, global_key, fixed_global_key}`, `files.rs::files_key`, `FocusScope` global de `app.slint` (le terminal ne vérifie pas `modal_open` : à corriger en D). `zeno` (rendu `Path` du moteur logiciel) est déjà dans `Cargo.lock`. **Base de mesure** (build `measure`, serveur de test externe, faux authentificateur, bac à sable, 2 fenêtres de 30 s après 25 s) `[testé]` : sans connexion CPU 0,000 % (0 ms), privée 13,5–13,6 Mo, working set 32,9 Mo ; 1 terminal connecté CPU 0,000 % (0 ms), privée 19,4 Mo, working set 38,2 Mo ; banc `ui_headless` : repos 10 s, minuteurs (5, 5) → (5, 5) ; 49 captures « avant » dans `_sandbox\avant` (non versionnées). Fichiers : `PROMPT-V4.md`, `V4-ETAT.md`, `REPRISE.md`. Tests lancés : `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**251 OK**, 4 ignorés), `cargo test -p sshclient --test ui_headless -- --ignored`. Impact sécurité/RAM/CPU : aucun. `cargo-deny.txt` (sortie de l'utilisateur, non suivie) laissé tel quel. **Étape A terminée.**
- **2026-11-15 — Post-V3 : `deny.toml` resserré, corrections de `REPRISE.md`.** Résumé : 7 licences jamais rencontrées retirées de `[licenses].allow` (`Apache-2.0 WITH LLVM-exception`, `CDLA-Permissive-2.0`, `GPL-3.0`, `MIT-0`, `MPL-2.0`, `OFL-1.1`, `Unicode-DFS-2016`) ; 6 `ignore` d'avis gardés (4 non compilés sous Windows mais utiles à `cargo audit`), commentaire : identifiants confirmés par `cargo audit` 0.23.0 hors machine et par le `cargo deny` réel de l'utilisateur ; `REPRISE.md` : écart de taille de l'exe en ko/Kio exacts (section 5), deux pics Argon2id distingués (section 6), état réel de l'audit (sections 1, 7, 9, 12), décompte B6 corrigé (journal). Fichiers : `deny.toml`, `REPRISE.md`. Tests lancés : `cargo deny check licenses advisories` (0.20.2 : « advisories ok, licenses ok », plus aucun avertissement de licence, 4 « advisory not encountered » attendus), `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**251 OK**, 4 ignorés). Impact : aucun sur le code, la sécurité, la RAM ou le CPU.
- **2026-11-15 — V3 Étape H : clôture de la V3.** Résumé : exe livré reconstruit sans feature (27 403 776 o ; 0 occurrence de `SSHCLIENT_FAKE_AUTH`, `SSHCLIENT_AUTO`, `fake_auth`, `_sandbox`, `testutil`, `EnvAuthenticator` ; PE `C160` avec Control Flow Guard) ; aucun `unsafe` hors `platform` (78 `unsafe` / 78 `SAFETY`), aucun `unwrap`/`expect`/`panic!` hors tests ; `REPRISE.md` mis à jour (sections 1, 2 — tableau des étapes V3 —, 3, 4 — choix V3 —, 5, 6, 7 — 649 paquets, audit hors machine —, 8, 9, 10, 11 — points V3 à tester à la main —, 12, 13) ; `CLAUDE.md` : contraintes RSA/SOCKS/dépôt, mention des sections corrigée (60 lignes) ; `_sandbox` et PNG supprimés. Fichiers : `REPRISE.md`, `CLAUDE.md`. Tests lancés : `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**251 OK**, 4 ignorés), `cargo test -p sshclient-platform --features dev-fake-auth` (9 OK), `cargo build --release --locked` + recherche binaire + `dumpbin`. Impact sécurité : bilan V3 section 9 ; RAM : repos 19,6 Mo (V2 19,3) ; CPU : 0 % au repos. **Étape H terminée, V3 terminée.**
- **2026-11-15 — V3 Étape H (partiel 2/3) : mesures.** Résumé : banc `app/tests/measure_v3.rs` (SOCKS authentifié au repos et 2 × 1 000 connexions, témoin Local, job 5 000 fichiers/500 refus, dépôt 10 000 éléments, Argon2id ; mode serveur externe `MESURE_PORT`/`MESURE_DIR`) ; application réelle (build `measure`, serveur externe) : repos 0 % CPU, 19,6 Mo privée. Constat : avec le serveur de test DANS le processus, +4 Mio par 1 000 connexions tunnelisées, Local comme SOCKS ; client seul (serveur externe) stable → croissance du serveur de test russh, pas du client. Fichiers : `app/tests/measure_v3.rs`, `MESURES.md`, `REPRISE.md`. Tests lancés : `cargo clippy --all-targets -- -D warnings` (0), `cargo test --release -p sshclient --test measure_v3 -- --ignored --nocapture` (interne puis externe), build `measure` + 3 mesures PowerShell. Impact : aucun (mesures).
- **2026-11-15 — V3 Étape H (partiel 1/3) : rendu visuel.** Résumé : banc headless étendu (`v3_screens`, flux réels : job de dossier avec 2 refus serveur → « Terminé avec 2 erreur(s) » + liste des échecs, dépôt de 2 éléments → confirmation, formulaire d'action en capture, Tunnels SOCKS en marche avec identifiants (factices), Hôtes connus sur le `UserKnownHostsFile` de `prod-web`) ; 12 captures V3 + écrans V2 touchés (Tunnels Local, sauvegarde) inspectés en clair et sombre ; corrections : lien « Relancer les échecs » coupé dans un groupe étroit → « Relancer », libellé de la liste « Fichier » commençant par les sessions (chemin long coupé) ; captures supprimées. Piège du banc : « côte à côte » envoie en B l'onglet NON actif du groupe A (sélectionner le terminal d'abord). Fichiers : `app/tests/ui_headless.rs`, `app/ui/files.slint`, `app/src/controller/keys.rs`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**251 OK**, 3 ignorés), `cargo test -p sshclient --test ui_headless -- --ignored` (OK, repos 10 s : minuteurs 5 → 5). Impact : aucun.
- **2026-11-15 — V3 Étape G : glisser-déposer depuis l'Explorateur (envoi seulement).** Résumé : `core::dropfiles` (regroupement à un seul minuteur monocoup, ≤ 10 000 éléments, porte verrouillage/modale/vue Fichiers, validation sans lien ni point d'analyse ni nom hostile) ; `DroppedFile` du crochet winit → `App::drop_file` ; confirmation obligatoire puis file existante ; `modal_open` rendu `pub(crate)`. Aucun `unsafe`, aucune nouvelle dépendance, aucun minuteur répétitif. Fichiers : `core/src/{lib,limits,dropfiles}.rs`, `app/src/main.rs`, `app/src/controller/{mod,files,actions}.rs`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**251 OK**, 3 ignorés ; +4 : `dropfiles::tests::*`). Impact sécurité : rien en file sans confirmation, liens/jonctions refusés ; RAM : ≤ 10 000 chemins par dépôt ; CPU : un minuteur monocoup par dépôt. **Étape G terminée.**
- **2026-11-15 — V3 Étape F : noms distants non UTF-8 (porte de décision).** Résumé : étude de russh-sftp (décodage `from_utf8_lossy` : listing déjà réussi, mais nom altéré pouvant désigner un autre fichier) ; décodeur tolérant NON écrit (surface d'attaque, octets déjà perdus) ; `Entry::non_utf8`, `sftp::display_non_utf8`, `NameError::NonUtf8` dans `check_remote_path`, parcours récursifs qui ignorent ces entrées, vue Fichiers : entrée grisée et jamais visée. Serveur de test : mode `PATCH_NON_UTF8` (jeton `@#` → `0xFF 0xFE`). Fichiers : `core/src/sftp/{mod,names,local,remote}.rs`, `core/tests/{sftp.rs,common/sftp_server.rs}`, `app/src/controller/files.rs`, `app/ui/files.slint`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**247 OK**, 3 ignorés ; +1 : `sftp::non_utf8_remote_names_listed_never_used`). Impact sécurité : + (une opération ne peut plus viser un fichier homonyme par décodage altéré) ; RAM/CPU : aucun. **Étape F terminée.**
- **2026-11-15 — V3 Étape E : une erreur sur un fichier n'arrête plus le job d'un dossier.** Résumé : `FileFailure`, `is_per_file`, `execute` qui continue (progression corrigée), `Ctx::fail` (≤ 1 000 + compteur), `JobView::{failures, failed, done_with_errors, fully_succeeded}`, `TransferQueue::retry_failures` ; file : « Terminé avec N erreur(s) », liste au clic, « Relancer les échecs » ; « Déplacer » exige `fully_succeeded` ; correction de l'annulation pendant la préparation (`CANCEL_GRACE` 2 s) ; serveur de test : crochet `set_denied`. Choix pris sans pouvoir demander : relance = un travail par fichier (plus simple qu'un nouveau type d'élément). Fichiers : `core/src/{limits}.rs`, `core/src/sftp/{mod,transfer,queue}.rs`, `core/tests/{sftp.rs,common/sftp_server.rs}`, `app/src/controller/files.rs`, `app/ui/files.slint`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**246 OK**, 3 ignorés ; +1 : `sftp::folder_job_continues_after_file_errors`). Impact sécurité : « Déplacer » plus strict ; RAM : ≤ 1 000 échecs par job (~0,3 Mo au pire), mesure à l'étape H ; CPU : aucun au repos. **Étape E terminée.**
- **2026-11-15 — V3 Étape D : capture du raccourci dans le formulaire d'action.** Résumé : `CaptureField` (composant de la fenêtre « Raccourcis ») dans le formulaire, boutons Effacer / Annuler la capture, conflits 1 à 4 et « Réaffecter » (appliqués à l'enregistrement) ; `ActionsState::{form_owner, form_conflicts, apply_form_shortcut}`. Choix pris sans pouvoir demander : la capture du formulaire suit le cycle du formulaire (rien n'est écrit avant « Enregistrer »), contrairement à la fenêtre « Raccourcis » qui enregistre aussitôt. Fichiers : `app/src/controller/{actions,wire}.rs`, `app/ui/{actions,app}.slint`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**245 OK**, 3 ignorés ; +1 : `controller::actions::tests::form_capture_assign_clear_conflict_and_duplicate`). Impact sécurité : raccourcis toujours jamais globaux ; RAM/CPU : aucun. **Étape D terminée.**
- **2026-11-15 — V3 Étape C : « Hôtes connus » par session.** Résumé : `known_hosts_edit::{KhSource, sources, source_key}` (défaut + `UserKnownHostsFile` existants, distincts, ordinaires, non réseau, ≤ 16) ; fenêtre « Hôtes connus » : liste déroulante « Fichier », rattachement aux seules sessions du fichier, suppression dans le fichier choisi ; `MAX_KNOWN_HOSTS_SOURCES` = 16. Fichiers : `core/src/{limits,known_hosts_edit}.rs`, `app/src/controller/{keys,wire}.rs`, `app/ui/{keys,app}.slint`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**244 OK**, 3 ignorés ; +1 : `known_hosts_edit::tests::sources_per_session_files`). Impact sécurité : aucune création de fichier, aucun chemin hors des cas résolus, réseau refusé ; RAM : un fichier ≤ 5 Mio lu à la fois ; CPU : résolution des sessions à l'ouverture seulement. **Étape C terminée.**
- **2026-11-15 — V3 Étape B7 : clôture de l'étape B.** Résumé : section 9 réécrite (tableau « V3 — failles » : 22 points corrigés, 11 consignés, dépendances restantes) ; `deny.toml` : 6 avis « non maintenu » ignorés avec raison (ttf-parser, pin-utils, bincode, zvariant, zbus_names, zvariant_derive), aucun avis de vulnérabilité ignoré (RSA retiré), aucune licence ajoutée ; identifiants RUSTSEC relevés sur rustsec.org (recherche web). Fichiers : `deny.toml`, `REPRISE.md`. Tests lancés : `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**243 OK**, 3 ignorés). Impact sécurité/RAM/CPU : aucun (documentation et configuration d'audit). **Étape B terminée.**
- **2026-11-15 — V3 Étape B6 (2/2) : revue de sécurité indépendante et corrections.** Résumé : 3 sous-agents en lecture seule (fichiers locaux, terminal + secrets, parseurs) ; 16 corrigés + 1 conforme (point 8) (dont 2 élevés : REP/largeur nulle du terminal, amplification `%h` de ssh_config), 11 consignés (section 9, tableau « V3 — failles »). Dépendance : `unicode-width` 0.2.3 directe (déjà dans le graphe, même version qu'alacritty). Fichiers : `core/Cargo.toml`, `Cargo.lock`, `core/src/{limits,sanitize,known_hosts,keys,secret,backup,actions}.rs`, `core/src/ssh_config/resolve.rs`, `core/src/ssh/client.rs`, `core/src/sftp/{names,remote,transfer}.rs`, `core/tests/sftp.rs`, `app/src/term/emu.rs`, `app/src/controller/{lock,conns}.rs`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**243 OK**, 3 ignorés ; +9 : `emu::tests::{no_reply_echoes_remote_content, rep_and_zero_width_are_bounded, osc8_hyperlinks_dropped}`, `resolve::tests::token_amplification_is_bounded`, `known_hosts::tests::non_utf8_comment_never_fails_open`, `sanitize::tests::clean_display_bounds_and_bidi`, `names::tests::v3_reserved_bidi_and_short_names`, `remote::budget_tests::listing_budget_is_enforced`, `sftp::v3_skip_in_folder_part_junction_and_case_collision` ; `known_hosts::tests::long_line_skipped`, `actions::tests::local_exit_code_timeout_and_cancel`, `backup::tests::home_paths` modifiés). Impact sécurité : ++ ; RAM : bornes nouvelles (listings, avertissements, terminal) ; CPU : décodage UTF-8 du flux terminal dans le garde (négligeable devant VTE).
- **2026-11-15 — V3 Étape B6 (partiel 1/2) : intégrité de actions.json, mises à jour.** Résumé : empreinte SHA-256 de la dernière écriture de `actions.json` par l'application conservée dans `settings.json` (`actions_sha256`, jamais exportée/importée par la sauvegarde) ; au démarrage `Actions::load_verified` : fichier différent (ou empreinte absente/mal formée, cas du passage V2 → V3) → avertissement listant les actions locales dont `confirmer` est forcé à vrai, fichier réécrit et nouvelle référence ; `appfile::load_json_tolerant_raw` (une seule lecture). `cargo update --dry-run` : `tokio` 1.54.1, `ring` 0.17.14, `russh` 0.65.1, `russh-sftp` 3.0.1, `slint` 1.18.1 déjà aux dernières versions compatibles, aucune mise à jour de correctif appliquée (seuls `ssh-key` rc.12, figé par russh `=rc.11`, et `windows-future` 0.100, majeure, sont en retard). Revue indépendante lancée (3 sous-agents) ; corrections dans la partie 2. Dépendance : `sha2` 0.11 directe (déjà dans le graphe). Fichiers : `core/Cargo.toml`, `Cargo.lock`, `core/src/{appfile,actions}.rs`, `app/src/{main,settings}.rs`, `app/src/controller/{actions,backup}.rs`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**234 OK**, 3 ignorés ; +2 : `actions::tests::integrity_fingerprint_forces_confirmation_when_modified`, `settings::tests::actions_fingerprint_kept_or_cleared`). Impact sécurité : + (modification externe d'une action locale détectée) ; RAM/CPU : un SHA-256 de ≤ 1 Mio à chaque écriture/démarrage.
- **2026-11-15 — V3 Étape B5 : SOCKS5 authentifié par défaut.** Résumé : RFC 1929 dans `core::socks` (`SocksAuth` aléatoire 16/24 caractères, temps constant via `subtle`, 3 échecs puis fermeture, méthode sans authentification refusée si `auth`), identifiants générés à chaque démarrage et portés par `RunningTunnel::credentials`, champ `auth` de `tunnels.json` (défaut vrai), fenêtre « Tunnels » (case « Sans authentification », avertissements Chrome/Firefox et Local, identifiants affichés non copiables, vidés à l'arrêt/fermeture/verrouillage). Dépendance : `subtle` 2.6.1 directe (déjà dans le graphe, 649 paquets). Fichiers : `core/Cargo.toml`, `Cargo.lock`, `core/src/{limits,socks,tunnel}.rs`, `core/tests/tunnel.rs`, `app/src/controller/{tunnels,lock}.rs`, `app/ui/{app,tunnels}.slint`, `app/tests/measure_v2.rs`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**232 OK**, 3 ignorés ; +4 : `socks::tests::{generated_credentials, rfc1929_good_bad_and_no_auth_refused, rfc1929_hostile_bytes}`, `tunnel::socks_authenticated_end_to_end` ; `tunnel::tests::validation_and_file` étendu). Impact sécurité : + (proxy local inutilisable sans identifiants par un autre compte/processus). RAM : ~100 o par tunnel SOCKS en marche ; CPU : aucun au repos.
- **2026-11-15 — V3 Étape B4 : durcissement du binaire.** Résumé : drapeaux PE relevés par `dumpbin` (`DYNAMICBASE`, `HIGHENTROPYVA`, `NXCOMPAT` déjà présents) ; Control Flow Guard activé par `.cargo/config.toml` (cible MSVC seulement) et gardé : tests verts, CPU au repos inchangé (0 %), mémoire privée +0,3 à +0,5 Mo (écart consigné, section 5). Fichiers : `.cargo/config.toml`, `REPRISE.md`. Tests lancés : `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**228 OK**, 3 ignorés, avec CFG), build `measure` avec et sans CFG + `dumpbin /headers /loadconfig`, 2 × 4 mesures de repos. Impact sécurité : + (appels indirects vérifiés). RAM : +0,4 Mo de privée au repos ; CPU : aucun ; taille de l'exe : +134 Kio.
- **2026-11-15 — V3 Étape B3 : chargement des DLL limité à System32.** Résumé : `platform::dll::restrict_dll_search` (`SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`, bloc `unsafe` commenté `SAFETY`) appelé en premier dans `main` (échec fermé) ; `auth::hello_activation_check` (activation WinRT sans invite) ; feature `windows` `Win32_System_LibraryLoader` (aucune nouvelle crate). Fichiers : `platform/src/{dll,lib,auth}.rs`, `platform/Cargo.toml`, `platform/tests/dll_search.rs`, `app/src/main.rs`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0, aussi avec `dev-fake-auth`), `cargo test --locked` (**228 OK**, 3 ignorés ; +1 : `dll_search::dll_search_restricted_to_system32`), build `measure` lancé dans `_sandbox` (démarrage, déverrouillage, sortie 0, aucun module hors `%SystemRoot%` sauf l'exe). Impact sécurité : + (plus de DLL planting par le répertoire courant ou le PATH). RAM/CPU : aucun.
- **2026-11-15 — V3 Étape B2 : sauvegarde chiffrée renforcée.** Résumé : défauts de l'export 64 Mio / 8 itérations / parallélisme 1 (mesuré 167 ms en release, pic transitoire 65 Mio, retour à 1,1 Mio) ; borne d'itérations 6 → 10 ; `check_new_password` (export) refuse les mots de passe uniquement numériques ou à moins de 5 caractères distincts ; l'import n'applique que la longueur et lit les paramètres de l'en-tête (fichiers V2 19/2 acceptés) ; textes de la fenêtre mis à jour ; `argon2`/`blake2` optimisés en profil dev. Fichiers : `core/src/{limits,backup}.rs`, `app/src/controller/backup.rs`, `app/ui/backup.slint`, `app/tests/measure_v2.rs` (commentaire), `platform/tests/backup_dpapi.rs` (paramètres par défaut + durée/pic), `Cargo.toml`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**227 OK**, 3 ignorés ; +2 : `backup::tests::{trivial_passwords_refused_for_new_exports, import_old_v2_parameters}`), `cargo test --release -p sshclient-platform --test backup_dpapi argon2 -- --nocapture` (3 mesures). Impact sécurité : + (dérivation ×14 plus coûteuse, mots de passe triviaux refusés). RAM : pic transitoire 65 Mio pendant ~0,2 s à l'export/import seulement ; CPU : aucun au repos.
- **2026-11-15 — V3 Étape B1 : retrait de RSA (RUSTSEC-2023-0071).** Résumé : feature `rsa` de russh retirée (`core`, `app`) ; `rsa`/`pkcs1`/`crypto-primes` hors du `Cargo.lock` (649 paquets) ; `KeyError::Rsa` (message « clé RSA non prise en charge, utilise ed25519 (Outils > Générer une clé) ») levée à la lecture (PEM PKCS#1, OpenSSH clair/chiffré via la clé publique, PKCS#8 par l'OID `rsaEncryption`) et au décodage (défense en profondeur) ; plus aucun algorithme de clé d'hôte RSA annoncé ; clés RSA de l'agent ignorées. Fichiers : `core/Cargo.toml`, `app/Cargo.toml`, `Cargo.lock`, `core/src/keys.rs`, `core/src/ssh/client.rs`, `core/tests/ssh.rs`, `core/tests/fixtures/rsa_*` (5 clés de test RSA 1024 bits jetables), `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**225 OK**, 3 ignorés ; +3 : `keys::tests::rsa_keys_refused_with_clear_message`, `ssh::client::tests::host_key_preference_never_announces_rsa`, `ssh::rsa_identity_refused_ed25519_unchanged`). Impact sécurité : + (avis sans correctif éliminé du graphe) ; RAM/CPU : aucun (moins de code).
- **2026-11-15 — V3 Étape A : préparation.** Résumé : début de la V3 (`PROMPT-V3.md`, versionné dans ce commit) ; environnement vérifié (`rustc -vV` : hôte `x86_64-pc-windows-msvc`) ; tag `v2-final` posé sur `bf51136` (retour arrière possible) ; base verte. `cargo audit`/`cargo deny` absents de la machine (non installés, installation interdite) : audit exécuté hors machine, voir `PROMPT-V3.md` (avis RUSTSEC-2023-0071 `rsa`, crates non maintenues `ttf-parser`, `bincode`, `pin-utils`, `zbus_names`, `zvariant`, `zvariant_derive`). `Cargo.lock` : 652 paquets (`[[package]]`). Fichiers : `PROMPT-V3.md`, `REPRISE.md`. Tests lancés : `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**222 OK**, 3 ignorés). Impact sécurité/RAM/CPU : aucun.
- **2026-11-14 — Étape I (V2) : clôture.** Résumé : banc headless étendu (vue principale V2, Réglages, Actions, Raccourcis + capture, Tunnels, Hôtes connus, Journal, génération de clé, sauvegarde, aperçu d'import, écran verrouillé ; clair et sombre) : 37 captures inspectées, corrections (glyphes ✕ ◌ ▾ ▸ absents de la police → × … − + ; libellé « Déverrouiller avec Windows Hello » non appliqué), captures supprimées ; banc de mesure `app/tests/measure_v2.rs` (tunnel au repos, 3 × 1 000 connexions, 500 pastilles, Argon2id) et pic mémoire dans `platform::process` ; **fuite russh (~1 Kio par canal direct-tcpip) détectée par la mesure et contournée** (`core::ssh::pipe`) ; mesures de l'application réelle (repos 30 s avec verrouillage armé et pastilles : CPU 0 %, privée 19,3 Mo) consignées dans `MESURES.md` ; exe livré reconstruit sans feature (27 062 784 o, 0 chaîne de test) ; aucun `unsafe` hors `platform`, aucun `unwrap`/`expect`/`panic!` hors tests ; `REPRISE.md` réécrit (sections 1 à 13) ; `CLAUDE.md` complété ; `_sandbox` et PNG supprimés. Audit des dépendances toujours bloqué (section 9). Fichiers : `core/src/ssh/{mod,client,pipe}.rs`, `platform/src/process.rs`, `app/tests/{ui_headless,measure_v2}.rs`, `app/ui/{sessions,dialogs}.slint`, `MESURES.md`, `REPRISE.md`, `CLAUDE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0, aussi avec `dev-fake-auth`), `cargo test --locked` (**222 OK**, 3 ignorés), bancs `ui_headless` et `measure_v2` (`--ignored`), `cargo build --release --locked` + recherche binaire. Impact sécurité : aucun recul ; RAM : fuite par connexion supprimée ; CPU : inchangé (0 % au repos).
- **2026-11-14 — Étape H (V2) : V2-F6 sauvegarde chiffrée.** Résumé : `core::backup` (format authentifié, Argon2id, ChaCha20-Poly1305, bornes avant dérivation, message générique, sérialisation sans copie résiduelle, chemins `~`), `controller::backup` (vérification d'identité, rassemblement, aperçu par élément, application validée, reprotection DPAPI), menu « Fichier > Sauvegarde chiffrée », fenêtres d'export/import et d'aperçu, `Vault::{key_paths, home}`. Dépendances : `chacha20poly1305` 0.11.0 téléchargée (seule nouvelle crate), `argon2` direct ; effet de bord de la résolution : `rustix` 0.38 (Linux seulement, non compilé ici) pointe vers `windows-sys` 0.59 déjà présent. Fichiers : `core/src/{lib,backup,vault}.rs`, `core/Cargo.toml`, `Cargo.lock`, `app/src/controller/{mod,backup,actions,wire,prefs}.rs`, `app/ui/{app,backup}.slint`, `platform/tests/backup_dpapi.rs`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**222 OK**, 2 ignorés ; +7 : `backup::tests::*` (4), `controller::backup::tests::*`, `backup_dpapi::*` (2)). Impact sécurité : sauvegarde authentifiée, bornée, sans clair sur disque ; actions importées confirmées. RAM : mémoire Argon2 transitoire libérée (mesurée).
- **2026-11-14 — Étape G (V2) : V2-F5 clés SSH et known_hosts.** Résumé : `core::keygen` (génération ed25519, écriture sans écrasement, validation stricte du `.pub`, script d'installation fixe et échappement), `platform::secfile` (fichier privé à DACL « utilisateur seul »), `core::known_hosts_edit` (liste, rattachement clair/haché, suppression octet pour octet avec sauvegarde), fenêtres « Générer une clé SSH » et « Hôtes connus », menu contextuel « Installer une clé publique… » ; correction du pointeur de SID pendant dans `platform::auth::token_user` (défaut V1). Fichiers : `core/src/{lib,keygen,known_hosts,known_hosts_edit}.rs`, `core/Cargo.toml`, `core/tests/ssh.rs`, `platform/src/{lib,auth,secfile}.rs`, `app/src/controller/{mod,keys,sessions,wire,prefs}.rs`, `app/ui/{app,keys,sessions}.slint`, `Cargo.lock`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**215 OK**, 2 ignorés ; +8 : `keygen::tests::*` (3), `known_hosts_edit::tests::*` (3), `secfile::tests::*`, `ssh::install_public_key_idempotent`). Impact sécurité : + (clé privée protégée dès la création, aucune interpolation shell, suppression known_hosts sûre, correction d'une lecture après libération). RAM/CPU : aucun.
- **2026-11-14 — Étape F (V2) : V2-F4 ProxyJump et tunnels.** Résumé : `core::jump` (analyse, chaîne, boucles), `connect` en chaîne sur `direct-tcpip` avec fermeture en cascade, `core::socks` (SOCKS5 minimal), `core::tunnel` (Local/SOCKS, 127.0.0.1, 64 connexions, tampons fixes, arrêt), serveur de test `direct-tcpip` (127.0.0.1 seulement, écho corrigé), fenêtre « Tunnels », barre d'état, journal, « Détails » avec la chaîne des sauts. Section 8 mise à jour. Fichiers : `core/src/{lib,jump,socks,tunnel}.rs`, `core/src/ssh/{mod,client}.rs`, `core/tests/{ssh.rs,tunnel.rs,common/mod.rs}`, `app/src/main.rs`, `app/src/controller/{mod,conns,tunnels,sessions,wire,prefs}.rs`, `app/ui/{app,tunnels}.slint`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**207 OK**, 2 ignorés ; +9 : `jump::tests::*` (2), `socks::tests::*` (3), `tunnel::tests::validation_and_file`, `ssh::proxy_jump_chains`, `tunnel::{local_tunnel_echo_limits_and_stop, socks_valid_hostile_and_churn}`). Impact sécurité : écoute locale seulement, SOCKS borné sans DNS local, sauts vérifiés comme la cible, boucles refusées. RAM/CPU : tampons fixes, aucun minuteur, connexions bornées.
- **2026-11-14 — Étape E (V2) : V2-F3 actions et raccourcis.** Résumé : `core::actions` (fichier, validation, nettoyage de sortie, exécution locale sans shell), `Connection::exec` (canal exec borné), `core::shortcuts` (texte ⇄ combinaison, conflits 1–4, règle de déclenchement, `raccourcis.json`, revérification), `platform::hotkey` (sonde `RegisterHotKey`), serveur de test `exec` (commandes fixes, 127.0.0.1), connexion à usage unique (`connect_background`, rappels `on_ready`), barre d'actions, fenêtres « Actions » et « Raccourcis clavier », routage clavier fixes → assignés (correction de F5 dans la vue Fichiers). Dépendances : tokio feature `process` (aucune nouvelle crate : `signal-hook-registry` déjà présent dans `Cargo.lock`), windows feature `Win32_UI_Input_KeyboardAndMouse` (section 7). Fichiers : `core/src/{lib,actions,shortcuts}.rs`, `core/src/ssh/{mod,client,exec}.rs`, `core/Cargo.toml`, `core/tests/{ssh.rs,common/mod.rs}`, `platform/src/{lib,hotkey}.rs`, `platform/Cargo.toml`, `app/src/main.rs`, `app/src/controller/{mod,actions,conns,tabs,files,wire,prefs,sessions}.rs`, `app/ui/{app,actions,shortcuts}.slint`, `Cargo.lock`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**198 OK**, 2 ignorés ; +13 : `actions::tests::*` (5), `shortcuts::tests::*` (5), `hotkey::tests::probe_detects_registered_combination`, `ssh::exec_exit_codes_truncation_timeout_cancel`, `controller::actions::tests::assignments_recheck_and_reassign`). Impact sécurité : actions confirmées par défaut, aucune interpolation shell locale, sortie distante nettoyée et bornée, aucun mot de passe sudo, raccourcis jamais globaux. RAM/CPU : aucun minuteur ; processus local attendu sans interrogation.
- **2026-11-14 — Étape D (V2) : fin.** Résumé : champ « Verrouillage automatique (min) » dans Réglages (appliqué à chaud via `idle_set_minutes`), bouton « 🔒 Verrouiller », événements de journal connexion/déconnexion/clé d'hôte, fenêtre « Journal » (`app/ui/journal.slint`). Section 2 (V2-F2) et section 3 (emplacements) mises à jour ; dépendance : feature `unstable-winit-030` de slint (section 7). Fichiers : `app/ui/{app,prefs,journal}.slint`, `app/src/controller/{prefs,conns,lock,wire}.rs`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0, aussi avec `--features dev-fake-auth`), `cargo test --locked` (**185 OK**, 2 ignorés). Impact sécurité : journal sans secret, verrouillage complet. RAM/CPU : rien de nouveau au repos (un seul minuteur monocoup).
- **2026-11-14 — Étape D (V2) : PARTIELLE (interrompue par la limite d'utilisation).** Fait : `core::idle` (automate d'inactivité, un minuteur monocoup, génération anti-périmé) `[testé]` `idle::tests::*` (4) ; `core::journal` (neutralisation, ligne ≤ 512 o, rotation 1 Mio + `.1`, file bornée avec événements perdus comptés, `read_tail` ≤ 500 lignes) `[testé]` `journal::tests::*` (4) ; `Vault::unlock` + cycle verrou/Hello/3 échecs `[testé]` `vault::tests::relock_cycle_with_lock_screen` ; `controller/lock.rs` : « Verrouiller maintenant » (menu Fichier), verrouillage automatique (réglage `autolock_min`, défaut 10, borné 0–240) `[testé]` `settings::prefs_bounds`, coffre fermé, vues et dialogues masqués, rendu terminal suspendu, pastilles suspendues, déverrouillage aux règles de l'ouverture, journal des verrouillages/déverrouillages `[lu]` ; activité clavier/souris via `slint::winit_030` (feature `unstable-winit-030` de slint, aucune nouvelle crate : seul un lien `i-slint-backend-winit` ajouté au `Cargo.lock`) `[lu]`. **Reste à faire pour D** : champ « Verrouillage automatique (min) » dans la fenêtre Réglages (la valeur de `settings.json` est conservée, l'appliquer via `idle_set_minutes`), bouton « Verrouiller » dans la barre d'outils, événements de journal connexion/déconnexion/clé d'hôte dans `conns.rs` (`spawn_connect`, `on_disconnected`, dialogue `UnknownHost`), fenêtre « Journal » (lecture seule, `journal::read_tail` hors thread UI), tests app éventuels, entrée de section 2. Fichiers : `core/src/{lib,idle,journal,vault}.rs`, `app/Cargo.toml`, `Cargo.lock`, `app/src/{main,settings}.rs`, `app/src/controller/{mod,lock,list,tabs,prefs,wire,sessions}.rs`, `app/ui/{app,dialogs}.slint`, `app/tests/ui_headless.rs`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**185 OK**, 2 ignorés). Impact sécurité : + (coffre fermé au verrouillage, aucun secret dans le journal). RAM/CPU : un seul minuteur monocoup d'inactivité ; horodatage seul à chaque entrée.
- **2026-11-14 — Étape C (V2) : V2-F1 groupes, tags, favoris, pastilles, exports.** Résumé : `core::meta` (`meta.json` borné, validé, quarantaine), `core::reach` (test TCP borné, annulable), `core::export` (CSV RFC 4180 + BOM + neutralisation des formules, JSON) ; liste à sections (favoris, groupes repliables, sans groupe), filtre `#tag`, étoile, champs Groupe/Tags/Favori ; pastilles (à l'ouverture, menu, F5, minuteur monocoup facultatif) ; menus Exporter/Affichage ; boîte « Enregistrer sous » ; toutes les bornes V2 ajoutées à `limits.rs`. Fichiers : `core/src/{lib,limits,meta,reach,export}.rs`, `app/src/{main,settings}.rs`, `app/src/controller/{mod,list,sessions,prefs,wire,tabs}.rs`, `app/ui/{theme,app,dialogs,prefs,sessions}.slint`, `app/tests/ui_headless.rs`, `platform/src/filedialog.rs`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**176 OK**, 2 ignorés ; +10 : `meta::tests::*` (3), `reach::tests::*` (2), `export::tests::*` (2), `list::tests::*` (2), `sessions::tests::meta_follows_rename_and_delete` ; `settings::prefs_bounds` étendu). Impact sécurité : exports sans secret et neutralisés ; tests TCP en boucle locale seulement ; aucune résolution/test pendant le verrouillage. RAM/CPU : aucun minuteur répétitif (actualisation périodique désactivée par défaut, monocoup sinon) ; liste mise à jour en place.
- **2026-11-14 — Étape B (V2) : durcissement.** Résumé : boîte de message native pour les erreurs fatales et l'échec d'enregistrement des réglages (une fois par session) ; quarantaine signalée aussi en barre d'état ; réglages enregistrés dans les 2 s (minuteur monocoup, pas de doublon en vol) ; `testutil` conditionné à sa feature ; `wt.exe`/`ssh.exe` par chemins absolus ; fenêtre « Réglages » (police, scrollback, parallélisme) appliquée à chaud ; menu `MenuBar` ; fuzzing des réponses SFTP ; commentaires `SAFETY` complétés ; `deny.toml` ; choix Hello occupé documenté. **B1 (audit) bloqué** : installation refusée par les permissions de l'environnement (section 9, anomalie 10). Fichiers : `platform/src/{msgbox,lib,clipboard,theme,replace}.rs`, `platform/Cargo.toml`, `core/src/{lib,limits}.rs`, `core/Cargo.toml`, `core/tests/{sftp.rs,common/mod.rs,common/sftp_server.rs}`, `app/src/{main,lib,settings,wt}.rs`, `app/src/controller/{mod,prefs,wire,lock,sessions,tabs,files}.rs`, `app/ui/{app,frame,prefs}.slint`, `deny.toml`, `REPRISE.md`. Tests lancés : `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` (0), `cargo test --locked` (**166 OK**, 2 ignorés ; +5 : `settings::prefs_bounds`, `wt::tests::{alias_validation,absolute_paths_only_no_path_fallback}`, `msgbox::tests::clean_bounds_and_strips_controls`, `sftp::fuzzed_sftp_replies_never_panic_or_hang`), `cargo test -p sshclient-platform --features dev-fake-auth` (7 OK dont `fake_auth::tests::modes`), `cargo build --release --locked` + recherche binaire (`SSHCLIENT_FAKE_AUTH`, `SSHCLIENT_AUTO`, `fake_auth`, `_sandbox`, `testutil`, `EnvAuthenticator` : 0 occurrence ; exe 21 430 784 o). Impact sécurité : + (erreurs visibles, plus de recherche dans le PATH, code de test exclu de l'exe, fuzzing SFTP). RAM/CPU : aucun minuteur répétitif ajouté (un monocoup de 2 s seulement après un changement).
- **2026-11-14 — Étape A (V2) : début de la V2.** Résumé : tag git `v1-baseline` posé sur `2b243fe` (retour arrière possible), `PROMPT-V2.md` versionné (commit `d0b13ff`), base vérifiée verte. Fichiers : `REPRISE.md`, `PROMPT-V2.md`. Tests lancés : `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked` (161 OK, 2 ignorés). Impact sécurité/RAM/CPU : aucun.
- **2026-11-14 — Rapport d'état et CLAUDE.md** (ce commit). Résumé : `REPRISE.md` entièrement réécrit à partir du code et d'exécutions ; création de `CLAUDE.md`. Fichiers : `REPRISE.md`, `CLAUDE.md`. Aucun code source modifié. Tests lancés : `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked` (161 OK, 2 ignorés), recherche binaire dans l'exe livré. Impact sécurité/RAM/CPU : aucun.
- **2026-11-14 — `c134a29` Étape H** : mesures finales, REPRISE.md, vérifications de l'exe livré, aucun `unsafe` hors `platform`. Fichiers : `MESURES.md`, `REPRISE.md`, `controller/{lock,tabs}.rs`, `ui.rs`, `tests/ui_headless.rs`, `examples/test_server.rs`.
- **2026-11-14 — `3a9d741`** Banc headless : lint (`app/tests`).
- **2026-11-14 — `1b65c10` Étape G** : vue Fichiers (Commander), opérations, file de transferts, conflits, propriétés ; file utilisable depuis le thread UI (`app/src`, `app/ui`, `core/src`, `core/examples`).
- **2026-11-14 — `d1982f1`** fusion de la branche du sous-agent SFTP.
- **2026-11-14 — `3eb6c52`** Mesures : serveur de test autonome, automatisation réservée au build `measure`.
- **2026-11-14 — `e55d025` Étape F** : verrouillage, sessions, dialogues, connexions, onglets/groupes, côte à côte, banc headless.
- **2026-11-14 — `d11e681` Étape G (cœur)** : SFTP (listing incrémental, opérations, transferts, file) et serveur SFTP de test.
- **2026-11-14 — `2f966b5` Étape F (en cours)** : interface Slint et contrôleur ; premier REPRISE.md.
- **2026-11-14 — `2f8f0af` Étape E** : terminal (émulation, rendu, clavier, souris, sélection, tâche réseau, tests de flux).
- **2026-11-14 — `74e63bf`** fusion du module ssh_config (sous-agent).
- **2026-11-14 — `8fa84af` Étape E (partiel)** : clavier/souris xterm, sélection, défilement.
- **2026-11-14 — `e2b5c7f`** module ssh_config : modèle sans perte, édition ciblée, enregistrement sûr, résolution.
- **2026-11-14 — `c92212e` Étape D** : platform (DPAPI, Hello/mot de passe Windows, thème, presse-papiers, lecteurs, `ReplaceFileW` + DACL).
- **2026-11-14 — `f210a34` Étape C** : serveur SSH de test et tests d'intégration (clé, passphrase, mot de passe, kbd, PTY, 50 Mo, keepalive, coupure, délais).
- **2026-11-14 — `d9cf708` Étape C** : known_hosts (sous-agent), connexion SSH et canal shell.
- **2026-11-14 — `15a6dd3`** connexion SSH (WIP, non branchée).
- **2026-11-14 — `2d51d23`** module known_hosts.
- **2026-11-14 — `6fb110a`** ignore les worktrees locaux.
- **2026-11-14 — `1095693` Étape C (partiel)** : clés OpenSSH, coffre DPAPI, contrôle d'accès F3.

Les tests lancés et l'impact de chaque commit historique n'ont pas été consignés à l'époque `[non vérifié]` ; l'état actuel est vert (section 1).

### Entrées plus anciennes (résumé)
- `11a4e28` Étape A (workspace, lints, `limits`, secrets, traits et faux) et `70b7acb` Étape B (spike terminal Slint, mesures, garde OSC), 2026-11-14.
