# V4-ETAT — point de reprise de la V4 (PROMPT-V4.md)

Fichier < 60 lignes, tenu à jour en continu. Supprimé à la clôture (étape K).

## En cours
- Étape G, sous-point 1/6 (palette de commandes) : rien de commencé.

## Étapes terminées
- A : tag `v3-final` = c2feb38 ; 251 OK / 4 ignorés ; inventaire ; base (ci-dessous) ;
  49 captures « avant » dans `_sandbox\avant`.
- B : porte **GO** : net ≥ 14 px à 100–200 % ; 60 icônes +0,37 ms (vs vide), +0,14 Mio.
- C : icons.slint (55 noms), symboles remplacés ; mesures 12,6 / 19,5 / Fichiers 20k 22,5
  Mo (V3 22,3), CPU 0, minuteurs 5→5.
- D : DialogFrame commun (12 fenêtres), défaut sûr = dernier bouton, keys_blocked ;
  `app/tests/ui_state.rs` (Harness headless réutilisable, UN test `v4_ui_state` à
  sections : la plateforme Slint est globale au processus) ; 255 OK / 5 ignorés.
- E : panneau latéral non modal (panel.rs, PanelFrame), lock/unlock, panel_ratio borné ;
  258 OK / 6 ignorés ; Journal ouvert +0,32 Mio, plateau sans fuite.
- F : taborder.rs pur + barre réécrite (glisser, chevrons) ; 262 OK / 6 ignorés.

## Prochaine action exacte
- G.1 : `core/src/palette.rs` : `rank(query, items, limit)` (repli d'accents à la main,
  sous-chaîne puis sous-séquence, score stable), bornes `limits.rs` (requête ≤ 128 car.,
  ≤ 50 résultats, ≤ 5 000 examinés, contrôles retirés), tests `ranking_and_accents`,
  `bounds`, `hostile_queries`. Puis Ctrl+Maj+P (input.rs Shortcut + shortcuts.rs fixes),
  UI (`if palette-visible`), exécution via fonctions existantes, verrouillage.

## Dépôt
- Dernier commit : voir `git log -1` (V4 Étape D). `cargo-deny.txt` non suivi (utilisateur).

## Base de mesure (étape A)
- Sans connexion : CPU 0,000 % (0 ms/30 s), privée 13,5–13,6 Mo, WS 32,9 Mo.
- 1 terminal : CPU 0,000 %, privée 19,4 Mo, WS 38,2 Mo. Headless : minuteurs (5,5)→(5,5).
- Cible V4 : privée ≤ 15,1 Mo (sans connexion), ≤ 20,9 Mo (1 terminal).
- Script : scratchpad `mesure2.ps1 -Root <dépôt> -Label x -Modes "aucune,mesure,mesure:fichiers"`.

## Décisions (à ne pas rediscuter)
- `cargo-deny.txt` : non commité, non supprimé (fichier de l'utilisateur).
- Icônes : un Path, `path-of()` ; RESERVED dans icons_gallery.rs à vider au fil des étapes.
- Dialogues : Entrée = dernier bouton sauf `DialogSpec::default` (Copier seulement).

## Pièges rencontrés
- `color` réservé dans un composant Slint (→ `tint`) ; Rectangle sans y = centré.
- Rappels `changed` différés : `update_timers_and_animations()` avant capture.
- `set_platform` global au processus : un seul test headless par fichier de test.
- `ContextMenuArea` dans un layout : lui donner la largeur de l'enfant.
- Bash : sed avec apostrophes françaises → préférer l'outil Edit.

## Écarts à consigner en section 4 de REPRISE.md
- (consignés au fil de l'eau : C, D)
