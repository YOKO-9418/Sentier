# V4-ETAT — point de reprise de la V4 (PROMPT-V4.md)

Fichier < 60 lignes, tenu à jour en continu. Supprimé à la clôture (étape K).

## En cours
- Étape A, sous-point 5/6 (base de mesure). A.1–A.4 faits : tag `v3-final` = c2feb38 ;
  base verte 251 OK / 4 ignorés ; inventaire fait (à résumer au journal, voir ci-dessous).

## Étapes terminées
- (aucune)

## Prochaine action exacte
- A.5 : `cargo build --profile measure -p sshclient --features dev-fake-auth --locked` et
  `cargo build --release -p sshclient-core --example test_server` ; serveur dans
  `_sandbox\srv`, appli `target\measure\sshclient.exe --ssh-dir _sandbox\srv\.ssh --data
  _sandbox\data`, `SSHCLIENT_FAKE_AUTH=ok`, mesures PowerShell 2×30 s sans connexion puis
  avec `SSHCLIENT_AUTOOPEN=mesure`. Puis A.6 : banc ui_headless → `_sandbox\avant`.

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
- (à remplir : repos sans connexion, avec 1 terminal, minuteurs armés, CPU)

## Décisions (à ne pas rediscuter)
- `cargo-deny.txt` (UTF-16, sortie de `cargo deny` de l'utilisateur) : non commité,
  non supprimé (fichier de l'utilisateur).

## Pièges rencontrés
- (aucun)

## Écarts à consigner en section 4 de REPRISE.md
- (aucun)
