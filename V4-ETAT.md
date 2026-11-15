# V4-ETAT — point de reprise de la V4 (PROMPT-V4.md)

Fichier < 60 lignes, tenu à jour en continu. Supprimé à la clôture (étape K).

## En cours
- Étape D, sous-point 1/5 : nouveau `frame.slint` écrit, mis de côté dans le scratchpad
  (`frame-d.slint`, peut disparaître : en-tête icône+titre+CloseButton focalisable,
  ScrollView corps, pied `[FrameButton]{id,label,primary,enabled}`, `default-button`,
  `focus-default`, sentinelles de focus, Échap=close, Entrée=default-button).

## Étapes terminées
- A : tag `v3-final` = c2feb38 ; 251 OK / 4 ignorés ; inventaire ; base (ci-dessous) ;
  49 captures « avant » dans `_sandbox\avant`.
- B : porte **GO** : net ≥ 14 px à 100–200 % ; 60 icônes +0,37 ms (vs vide), +0,14 Mio.
  `commands:` accepte une expression → un seul Path par icône. Spike supprimé.
- C : icons.slint (55 noms), symboles remplacés ; 253 OK / 5 ign. ; mesures : 12,6 /
  19,5 / Fichiers 20k 22,5 Mo (V3 22,3), CPU 0, minuteurs 5→5.

## Prochaine action exacte
- D.1 : remettre `frame-d.slint` dans `app/ui/frame.slint`, convertir chaque dialogue
  (Prefs, Actions, Shortcuts, Tunnels, Keygen, KnownHosts, Backup, Import, Journal,
  GenericDialog [boutons → FrameButton, default = dernier sauf spec.default],
  SessionForm, PermsDialog) ; Rust : `DialogSpec::default: Option<usize>` (défaut =
  dernier bouton), garde `modal_open` dans term_key/files_key/fixed_global_key ;
  `refocus-tick` (focus rendu au terminal/Fichiers à la fermeture d'un modal).
- Script de mesure réutilisable : scratchpad `mesure.ps1` (peut disparaître ; recopie :
  test_server dans `_sandbox\srv`, measure + FAKE_AUTH=ok, 25 s puis 2×30 s).

## Inventaire (A.4, résumé)
- ui/*.slint : actions, app, backup, dialogs, files, frame, journal, keys, prefs, sessions,
  shortcuts, tabs, term, theme, tunnels.
- Symboles-icônes : tabs ⌨ 🗂 ✕ ; files ↑ 🔄 ▲▼ 📁🔗📄 ▶▼ ✕ ; sessions ●×…○ +− ★☆ ;
  app ◀▶ 🔒 ; actions ＋ ; dialogs 🔒 (écran verrou), ★ (case favori) ; tunnels.rs ●○ (texte).
- Menus contextuels : NATIFS (`ContextMenuArea` + `Menu`) : sessions, onglets, boutons
  d'action. Aucun menu dans la vue Fichiers ni dans le terminal. MenuBar Slint.
- Infobulle : `Tooltip { … }` Slint dans ActionBar (boutons d'action) seulement.
- Fenêtres `DialogFrame` (frame.slint, Échap=close, pas d'Entrée) : Prefs, Actions,
  Shortcuts, Tunnels, Keygen, KnownHosts, Backup, Import, Journal. Cartes propres :
  GenericDialog (Entrée = bouton 0 !, Échap = dernier), SessionForm, PermsDialog, LockScreen.
- Défaut NON sûr : GenericDialog → Entrée = bouton 0 (Coller, Accepter clé…) : à corriger D.
- `modal_open` : controller/actions.rs:789 ; clavier : tabs.rs::{term_key:777,
  global_key:799, fixed_global_key}, files.rs::files_key:1067 ; FocusScope global app.slint.

## Dépôt
- Dernier commit : c2feb38 Post-V3 : deny.toml resserré, corrections de REPRISE.md
- Arbre : WIP (PROMPT-V4.md + V4-ETAT.md à commiter) ; `cargo-deny.txt` non suivi
  (sortie de l'utilisateur, laissé tel quel, ni commité ni supprimé).
- Tests : non relancés dans cette session.

## Base de mesure (étape A)
- Sans connexion : CPU 0,000 % (0 ms/30 s), privée 13,5–13,6 Mo, WS 32,9 Mo.
- 1 terminal : CPU 0,000 %, privée 19,4 Mo, WS 38,2 Mo. Headless : minuteurs (5,5)→(5,5).
- Cible V4 : privée ≤ 13,6 + 1,5 = 15,1 Mo (sans connexion), ≤ 20,9 Mo (1 terminal).

## Décisions (à ne pas rediscuter)
- `cargo-deny.txt` (UTF-16, sortie de `cargo deny` de l'utilisateur) : non commité,
  non supprimé (fichier de l'utilisateur).

## Pièges rencontrés
- (aucun)

## Écarts à consigner en section 4 de REPRISE.md
- (aucun)
