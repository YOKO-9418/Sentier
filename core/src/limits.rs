//! Limites explicites appliquées à toute entrée non fiable.
//!
//! Toutes les bornes sont regroupées ici pour être auditées d'un coup d'œil.
//! Les tests de robustesse dépassent volontairement chacune d'elles.

use std::time::Duration;

/// Taille maximale d'un fichier `ssh_config` (ou inclus) : au-delà, refus avec message.
pub const MAX_SSH_CONFIG_BYTES: u64 = 5 * 1024 * 1024;
/// Taille maximale d'un fichier `known_hosts`.
pub const MAX_KNOWN_HOSTS_BYTES: u64 = 5 * 1024 * 1024;
/// V3 : fichiers proposés dans « Hôtes connus » (défaut + `UserKnownHostsFile`).
pub const MAX_KNOWN_HOSTS_SOURCES: usize = 16;
/// Longueur maximale d'une ligne de `ssh_config` / `known_hosts`.
pub const MAX_LINE_BYTES: usize = 16 * 1024;
/// Profondeur maximale d'imbrication des `Include` (OpenSSH : 16).
pub const MAX_INCLUDE_DEPTH: usize = 16;
/// Nombre maximal de fichiers lus via `Include` pour une résolution.
pub const MAX_INCLUDE_FILES: usize = 256;
/// Nombre maximal de valeurs `IdentityFile` retenues.
pub const MAX_IDENTITY_FILES: usize = 32;

/// Taille maximale des fichiers de l'application (`secrets.json`, `settings.json`).
pub const MAX_APP_FILE_BYTES: u64 = 1024 * 1024;
/// Nombre maximal d'entrées dans `secrets.json`.
pub const MAX_SECRETS: usize = 4096;
/// Taille maximale d'une clé privée lue sur disque.
pub const MAX_PRIVATE_KEY_BYTES: u64 = 256 * 1024;

/// Paquet SFTP accepté (avant négociation `limits@openssh.com`).
pub const MAX_SFTP_PACKET_BYTES: u32 = 256 * 1024;
/// Plafond absolu d'un paquet SFTP, même si le serveur annonce plus.
pub const MAX_SFTP_PACKET_HARD_BYTES: u64 = 1024 * 1024;
/// Taille de bloc de transfert par défaut (sans `limits@openssh.com`).
pub const DEFAULT_SFTP_CHUNK: u32 = 32 * 1024;
/// Requêtes SFTP en vol par défaut.
pub const DEFAULT_SFTP_IN_FLIGHT: usize = 16;
/// Plafond de requêtes en vol, quelle que soit l'annonce du serveur.
pub const MAX_SFTP_IN_FLIGHT: usize = 64;
/// V7 (audit) : un téléchargement qui reçoit plus que la taille annoncée par le
/// serveur + cette marge est arrêté (un serveur hostile ne remplit plus le disque
/// avec un « fichier de 1 Ko » ; marge large pour un fichier qui grossit).
pub const MAX_DOWNLOAD_OVERRUN_BYTES: u64 = 1024 * 1024 * 1024;
/// Longueur maximale d'un chemin (local ou distant), en octets.
pub const MAX_PATH_BYTES: usize = 4096;
/// V5 : extrait d'un chemin refusé cité dans un message (nettoyé, borné).
pub const MAX_PATH_DISPLAY_BYTES: usize = 200;
/// Longueur maximale d'un nom de fichier reçu du serveur, en octets.
pub const MAX_FILE_NAME_BYTES: usize = 1024;
/// Nombre maximal d'entrées listées dans un dossier distant ou local.
pub const MAX_DIR_ENTRIES: usize = 1_000_000;
/// V3 : octets de noms d'un listing, ou d'un parcours récursif (chemins et
/// composants compris), au plus.
pub const MAX_LISTING_BYTES: usize = 64 * 1024 * 1024;
/// Profondeur maximale d'une opération récursive (copie, suppression, chmod).
pub const MAX_RECURSION_DEPTH: usize = 128;
/// Nombre maximal d'éléments dans la file de transferts.
pub const MAX_TRANSFER_QUEUE: usize = 10_000;
/// V3 : avertissements conservés par travail (au-delà : « omis »).
pub const MAX_JOB_WARNINGS: usize = 100;
/// V3 : échecs par fichier conservés (relançables) par travail ; au-delà : comptés.
pub const MAX_JOB_FAILURES: usize = 1000;
/// V3 : glisser-déposer entrant : éléments d'un dépôt au plus (au-delà :
/// dépôt refusé) et délai de regroupement des évènements (minuteur monocoup).
pub const MAX_DROP_ITEMS: usize = 10_000;
pub const DROP_GROUP_DELAY: Duration = Duration::from_millis(150);
/// Transferts simultanés : bornes et défaut.
pub const MIN_PARALLEL_TRANSFERS: u8 = 1;
pub const MAX_PARALLEL_TRANSFERS: u8 = 4;
pub const DEFAULT_PARALLEL_TRANSFERS: u8 = 2;

/// Titre de terminal ou séquence OSC acceptés (octets).
pub const MAX_OSC_BYTES: usize = 1024;
/// V3 : garde du terminal : CSI mise en tampon (au-delà : annulée) et
/// caractères de largeur nulle consécutifs transmis au plus.
pub const MAX_GUARD_CSI_BYTES: usize = 128;
pub const MAX_ZERO_WIDTH_RUN: usize = 16;
/// Titre d'onglet affiché (caractères).
pub const MAX_TITLE_CHARS: usize = 128;
/// Saisie d'une invite (mot de passe, passphrase, réponse keyboard-interactive).
pub const MAX_PROMPT_INPUT_BYTES: usize = 1024;
/// Nombre maximal de questions dans une requête keyboard-interactive.
pub const MAX_KBD_INTERACTIVE_PROMPTS: usize = 16;
/// Texte collé maximal envoyé au terminal.
pub const MAX_PASTE_BYTES: usize = 4 * 1024 * 1024;
/// 7.1.2 (audit Rb-1, Rc-1) : aperçu d'un collage ou d'une commande d'action :
/// lignes montrées (dont les dernières), puis caractères montrés au début et à
/// la fin de chaque ligne ; le reste est compté, jamais caché.
pub const PASTE_PREVIEW_LINES: usize = 12;
pub const PASTE_PREVIEW_TAIL_LINES: usize = 4;
pub const PASTE_PREVIEW_HEAD_CHARS: usize = 80;
pub const PASTE_PREVIEW_TAIL_CHARS: usize = 60;
/// 7.1.2 (audit Rd-5) : diacritiques empilés montrés tels quels (les suivants
/// en `<U+XXXX>`, jamais de débordement sur les lignes voisines).
pub const PASTE_PREVIEW_MAX_MARKS: usize = 4;
/// 7.1.2 (audit Re-1) : colonnes de contenu par ligne VISUELLE d'un aperçu (non-ASCII
/// compté double) : `core` coupe lui-même, l'interface ne coupe jamais (fenêtre
/// ≥ 640 px, dialogue de 560 px, Consolas 13 px : ≈ 68 colonnes ; marge ≈ 12 ;
/// garde-fou `ui_layout_guard::v712_preview_wrap_fits_the_dialog`).
pub const PREVIEW_WRAP_COLS: usize = 54;
/// Bannière d'authentification affichée (octets).
pub const MAX_BANNER_BYTES: usize = 8 * 1024;
/// 7.1.3 : nom d'algorithme SSH affiché (onglet « Connexion SSH ») : 64 caractères
/// US-ASCII imprimables au plus (RFC 4251, section 6).
pub const MAX_ALGO_NAME_BYTES: usize = 64;
/// V7 (audit) : octets du shell reçus AVANT sa confirmation (rejoués ensuite) ;
/// au-delà, le shell est refusé (un serveur ne peut plus remplir la mémoire).
pub const MAX_SHELL_EARLY_BYTES: usize = 1024 * 1024;
/// 7.1.4 (audit) : coût fixe compté par paquet reçu avant la confirmation du shell
/// (en plus de sa taille) : 1 Mio = au plus 16 384 paquets, même vides ou d'un octet.
pub const SHELL_EARLY_PACKET_COST: usize = 64;
/// 7.1.5 (audit) : messages en attente au plus par canal SSH (données voisines
/// regroupées, bornées à part par la fenêtre de réception).
pub const MAX_CHANNEL_QUEUE_MESSAGES: usize = 4096;
/// 7.1.5 (audit) : textes d'un message `exit-signal` (nom, message, langue), au total :
/// au plus 4 Mio en attente par canal avec la borne ci-dessus (en plus des données).
pub const MAX_EXIT_SIGNAL_BYTES: usize = 1024;
/// 7.1.5 : octets remis au terminal en une fois (un paquet SSH). russh 0.67 regroupe
/// les données en attente (jusqu'à 2 Mio) : sans découpe, l'affichage et les touches
/// (Ctrl+C) attendraient l'analyse du bloc entier.
pub const MAX_SHELL_CHUNK_BYTES: usize = 32 * 1024;
/// 7.1.5 : cellules lues au plus pour retrouver la commande en cours de frappe (au-delà :
/// « tout sélectionner », jamais d'effacement).
pub const MAX_COMMAND_LINE_CELLS: usize = 16 * 1024;
/// V7 : tours keyboard-interactive au plus (valeur V2, déplacée ici).
pub const MAX_KBD_INTERACTIVE_ROUNDS: u32 = 10;

/// Scrollback du terminal : défaut et bornes.
pub const MIN_SCROLLBACK: usize = 100;
pub const DEFAULT_SCROLLBACK: usize = 2000;
pub const MAX_SCROLLBACK: usize = 100_000;
/// Taille de grille : bornes (colonnes, lignes).
pub const MIN_COLS: u16 = 2;
pub const MAX_COLS: u16 = 1000;
pub const MIN_ROWS: u16 = 1;
pub const MAX_ROWS: u16 = 500;
/// Taille de police (pixels logiques).
pub const MIN_FONT_PX: u16 = 8;
pub const MAX_FONT_PX: u16 = 48;
pub const DEFAULT_FONT_PX: u16 = 14;
/// Entrées maximales du cache de glyphes.
pub const MAX_GLYPH_CACHE: usize = 4096;

/// Sauvegardes `config.bak-*` conservées.
pub const CONFIG_BACKUPS_KEPT: usize = 10;

/// Délais d'attente.
pub const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const HANDSHAKE_AUTH_TIMEOUT: Duration = Duration::from_secs(30);
pub const SFTP_NO_PROGRESS_TIMEOUT: Duration = Duration::from_secs(60);
/// Intervalle minimal entre deux instantanés de la file de transferts (~5/s).
pub const TRANSFER_SNAPSHOT_INTERVAL: Duration = Duration::from_millis(200);
/// V3 : après « Annuler », délai laissé au transfert pour s'arrêter proprement
/// avant d'être abandonné (requête sans réponse pendant la préparation).
pub const CANCEL_GRACE: Duration = Duration::from_secs(2);
pub const PROMPT_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Délai pour joindre l'agent OpenSSH (pipe nommé).
pub const AGENT_TIMEOUT: Duration = Duration::from_secs(5);
/// Délai d'ouverture d'un canal (shell ou SFTP) sur une connexion établie.
pub const CHANNEL_OPEN_TIMEOUT: Duration = Duration::from_secs(30);
/// 7.1.4 : délai d'envoi de la fermeture d'un canal abandonné, et attente bornée
/// de la fermeture du serveur (jamais bloquant pour l'appelant).
pub const CHANNEL_CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// 7.1.4 (audit) : plafond du délai global d'une commande distante (`exec`).
pub const EXEC_TIMEOUT_CEILING: Duration = Duration::from_secs(24 * 3600);
/// Fréquence maximale de rafraîchissement du terminal (~60 images/s).
pub const FRAME_INTERVAL: Duration = Duration::from_millis(16);
/// Nombre maximal d'échecs du mot de passe Windows.
pub const MAX_WINDOWS_PASSWORD_FAILURES: u32 = 3;

/// Délai d'enregistrement de `settings.json` après un changement (minuteur monocoup).
pub const SETTINGS_SAVE_DELAY: Duration = Duration::from_secs(2);

// ---------------------------------------------------------------------------
// V2 : fichiers JSON (meta, actions, raccourcis, tunnels) ≤ MAX_APP_FILE_BYTES.
// ---------------------------------------------------------------------------

/// Entrées maximales de `meta.json`.
pub const MAX_META_ENTRIES: usize = 4096;
/// Actions maximales (`actions.json`).
pub const MAX_ACTIONS: usize = 64;
/// Raccourcis maximaux (`raccourcis.json`).
pub const MAX_SHORTCUTS: usize = 128;
/// Tunnels maximaux (`tunnels.json`).
pub const MAX_TUNNELS: usize = 16;
/// Noms (action, tunnel, groupe) : caractères, sans contrôle.
pub const MAX_NAME_CHARS: usize = 64;
/// Tags par session et longueur d'un tag.
pub const MAX_TAGS: usize = 16;
pub const MAX_TAG_CHARS: usize = 32;

/// Commande d'action (octets), sortie capturée, délai.
pub const MAX_ACTION_COMMAND_BYTES: usize = 4096;
pub const MAX_ACTION_OUTPUT_BYTES: usize = 4096;
/// Résumé affiché dans la barre d'état (caractères).
pub const MAX_ACTION_SUMMARY_CHARS: usize = 200;
pub const DEFAULT_ACTION_TIMEOUT_S: u32 = 60;
pub const MIN_ACTION_TIMEOUT_S: u32 = 5;
pub const MAX_ACTION_TIMEOUT_S: u32 = 600;

/// Pastille de statut : délai TCP, tests simultanés, hôtes par série.
pub const STATUS_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
pub const STATUS_PROBE_PARALLEL: usize = 8;
pub const MAX_STATUS_HOSTS: usize = 500;
/// Actualisation périodique facultative : intervalle minimal et maximal (s).
pub const MIN_STATUS_REFRESH_S: u32 = 60;
pub const MAX_STATUS_REFRESH_S: u32 = 24 * 3600;

/// Tunnels : connexions simultanées par tunnel, négociation SOCKS.
pub const MAX_TUNNEL_CONNECTIONS: usize = 64;
pub const SOCKS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Négociation SOCKS5 complète : salut (≤ 257) + 3 essais d'authentification
/// RFC 1929 (≤ 513 chacun) + requête (≤ 262) = 2 058 octets légitimes au plus.
pub const MAX_SOCKS_HANDSHAKE_BYTES: usize = 2112;
/// V3 : échecs d'authentification SOCKS5 tolérés par connexion avant fermeture.
pub const MAX_SOCKS_AUTH_FAILURES: u32 = 3;
/// V3 : longueur des identifiants SOCKS5 aléatoires (alphanumériques).
pub const SOCKS_USER_CHARS: usize = 16;
pub const SOCKS_PASS_CHARS: usize = 24;
/// Tampon de copie d'un sens d'une connexion tunnelisée (fixe, jamais croissant).
pub const TUNNEL_COPY_BUFFER: usize = 32 * 1024;

/// ProxyJump : sauts maximaux et budget par saut.
pub const MAX_PROXY_JUMPS: usize = 4;
pub const PROXY_JUMP_TIMEOUT: Duration = Duration::from_secs(30);

/// Journal local : ligne, taille avant rotation, file d'écriture.
pub const MAX_JOURNAL_LINE_BYTES: usize = 512;
pub const MAX_JOURNAL_BYTES: u64 = 1024 * 1024;
pub const JOURNAL_QUEUE: usize = 256;
/// Lignes affichées dans la fenêtre « Journal ».
pub const JOURNAL_VIEW_LINES: usize = 500;

/// Verrouillage automatique (minutes ; 0 = désactivé).
pub const MAX_AUTOLOCK_MIN: u32 = 240;
pub const DEFAULT_AUTOLOCK_MIN: u32 = 10;

/// 2026-12-12 : délai de grâce de Windows Hello à la connexion (minutes ;
/// 0 = redemander à chaque connexion, défaut). Liste FERMÉE.
pub const HELLO_GRACE_CHOICES_MIN: [u32; 4] = [0, 5, 15, 60];

/// Rang d'un délai de grâce LU (fichier non fiable ou interface) : valeur
/// exacte de [`HELLO_GRACE_CHOICES_MIN`], sinon 0 (« à chaque connexion »).
#[must_use]
pub fn hello_grace_index(min: i64) -> usize {
    HELLO_GRACE_CHOICES_MIN.iter().position(|&c| i64::from(c) == min).unwrap_or(0)
}

/// Délai de grâce de rang `index` (valeur de l'interface) ; hors bornes → 0.
#[must_use]
pub fn hello_grace_min(index: i64) -> u32 {
    usize::try_from(index).ok().and_then(|i| HELLO_GRACE_CHOICES_MIN.get(i)).copied().unwrap_or(0)
}

// --- V4 : disposition de l'interface ---

/// Part de la largeur de la fenêtre occupée par le panneau latéral (Journal,
/// Tunnels, Actions, Hôtes connus) : bornée à la lecture de `settings.json` et
/// au glissement de la poignée. Une valeur non finie revient au défaut.
pub const MIN_PANEL_RATIO: f32 = 0.2;
pub const MAX_PANEL_RATIO: f32 = 0.5;
pub const DEFAULT_PANEL_RATIO: f32 = 0.3;
/// Largeur minimale du panneau latéral (pixels logiques), sous la borne haute.
pub const MIN_PANEL_WIDTH_PX: f32 = 320.0;
/// Partage entre deux groupes d'onglets (côte à côte / superposé), global ou
/// mémorisé par session (`meta.json`).
pub const MIN_SPLIT_RATIO: f32 = 0.15;
pub const MAX_SPLIT_RATIO: f32 = 0.85;
pub const DEFAULT_SPLIT_RATIO: f32 = 0.5;
/// 7.1.4 : arbre de volets (`core::panes`) : volets (feuilles) au plus, et
/// divisions au plus au-dessus d'un volet. Les opérations refusent d'aller
/// au-delà (erreur typée, arbre inchangé).
pub const MAX_PANES: usize = 8;
pub const MAX_PANE_DEPTH: usize = 4;

/// Palette de commandes (V4 G) : requête tronquée à 128 caractères (le reste est
/// ignoré, contrôles retirés), 50 résultats affichés au plus, 5 000 éléments
/// examinés au plus (les suivants sont ignorés).
pub const MAX_PALETTE_QUERY_CHARS: usize = 128;
pub const MAX_PALETTE_RESULTS: usize = 50;
pub const MAX_PALETTE_ITEMS: usize = 5000;

/// V5.2 : longueur maximale d'un réglage de langue ou de format
/// (`settings.json`) ; au-delà, la valeur est ignorée (« Automatique »).
pub const MAX_DISPLAY_PREF_BYTES: usize = 16;

/// V6 : opacité du fond du terminal (pour cent, pas de 5) : en dessous de 30 %,
/// le fond ne sépare plus assez le texte de ce qui est derrière la fenêtre.
pub const MIN_TERM_OPACITY_PCT: u8 = 30;
pub const MAX_TERM_OPACITY_PCT: u8 = 100;
pub const TERM_OPACITY_STEP_PCT: u8 = 5;

/// V6 : opacité bornée et arrondie au pas ; toute valeur hors bornes (négative,
/// énorme) ramenée dans `[MIN, MAX]`.
#[must_use]
pub fn bounded_opacity(v: i64) -> u8 {
    let step = i64::from(TERM_OPACITY_STEP_PCT);
    let c = v.clamp(i64::from(MIN_TERM_OPACITY_PCT), i64::from(MAX_TERM_OPACITY_PCT));
    let rounded = (c + step / 2) / step * step;
    u8::try_from(rounded.clamp(i64::from(MIN_TERM_OPACITY_PCT), i64::from(MAX_TERM_OPACITY_PCT)))
        .unwrap_or(MAX_TERM_OPACITY_PCT)
}

/// V7 : opacité du fond de la vue Fichiers (« console GUI », réglage de
/// l'onglet Interface ; pour cent, pas de 5 ; 100 = opaque, comportement
/// d'avant la V7). Mêmes bornes que la console (demande de l'utilisateur :
/// transparence EXACTEMENT comme celle du terminal ; le texte reste opaque).
pub const MIN_UI_OPACITY_PCT: u8 = 30;
pub const MAX_UI_OPACITY_PCT: u8 = 100;
pub const UI_OPACITY_STEP_PCT: u8 = 5;

/// V7 : opacité de l'interface bornée et arrondie au pas ; toute valeur hors
/// bornes (négative, énorme) ramenée dans `[MIN, MAX]`.
#[must_use]
pub fn bounded_ui_opacity(v: i64) -> u8 {
    let step = i64::from(UI_OPACITY_STEP_PCT);
    let c = v.clamp(i64::from(MIN_UI_OPACITY_PCT), i64::from(MAX_UI_OPACITY_PCT));
    let rounded = (c + step / 2) / step * step;
    u8::try_from(rounded.clamp(i64::from(MIN_UI_OPACITY_PCT), i64::from(MAX_UI_OPACITY_PCT)))
        .unwrap_or(MAX_UI_OPACITY_PCT)
}

/// 7.1.0 : variantes du logo (réglage `ui_logo` de `settings.json`) : liste
/// FERMÉE d'identifiants stables, dans l'ordre de la liste des Réglages ; le
/// rang + 1 est l'identifiant du groupe d'icônes de fenêtre de l'exe
/// (`app/build_res.rs`). Aucun fichier externe : le logo est dessiné par l'exe.
pub const LOGO_IDS: [&str; 4] = ["original", "symbole", "mono-noir", "mono-blanc"];
/// Logo par défaut (original, fond arrondi) : premier de [`LOGO_IDS`].
pub const DEFAULT_LOGO: &str = "original";

/// Rang d'un identifiant de logo LU (fichier non fiable) : correspondance
/// EXACTE seulement (autre casse, espaces, caractères de contrôle, sosies
/// Unicode, plus de [`MAX_DISPLAY_PREF_BYTES`] octets : refusés) → défaut (0).
#[must_use]
pub fn logo_index(id: &str) -> usize {
    if id.len() > MAX_DISPLAY_PREF_BYTES {
        return 0;
    }
    LOGO_IDS.iter().position(|x| *x == id).unwrap_or(0)
}

/// Identifiant du logo de rang `index` (valeur venant de l'interface) ; hors
/// bornes (négatif, énorme) → [`DEFAULT_LOGO`].
#[must_use]
pub fn logo_id(index: i64) -> &'static str {
    usize::try_from(index).ok().and_then(|i| LOGO_IDS.get(i)).copied().unwrap_or(DEFAULT_LOGO)
}

/// Identifiant de logo retenu pour un texte lu : connu, sinon [`DEFAULT_LOGO`].
#[must_use]
pub fn sanitize_logo(id: &str) -> &'static str {
    LOGO_IDS.get(logo_index(id)).copied().unwrap_or(DEFAULT_LOGO)
}

/// 2026-12-12 : thèmes de l'interface, liste FERMÉE (ordre de la liste des
/// Réglages) : « system » (suit Windows : clair ou sombre), clair, sombre, bleu.
pub const UI_THEME_IDS: [&str; 4] = ["system", "light", "dark", "blue"];
/// Thème par défaut : suit Windows (comportement d'avant).
pub const DEFAULT_UI_THEME: &str = "system";

/// Rang d'un thème LU (fichier non fiable) : correspondance EXACTE, sinon 0.
#[must_use]
pub fn ui_theme_index(id: &str) -> usize {
    UI_THEME_IDS.iter().position(|x| *x == id).unwrap_or(0)
}

/// Thème de rang `index` (valeur de l'interface) ; hors bornes → défaut.
#[must_use]
pub fn ui_theme_id(index: i64) -> &'static str {
    usize::try_from(index).ok().and_then(|i| UI_THEME_IDS.get(i)).copied().unwrap_or(DEFAULT_UI_THEME)
}

/// Thème retenu pour un texte lu : connu, sinon [`DEFAULT_UI_THEME`].
#[must_use]
pub fn sanitize_ui_theme(id: &str) -> &'static str {
    UI_THEME_IDS.get(ui_theme_index(id)).copied().unwrap_or(DEFAULT_UI_THEME)
}

/// 7.1.4 : onglets qui ne tiennent plus sur la ligne d'un groupe, liste FERMÉE
/// (ordre de la liste des Réglages) : retirés de la barre et rangés dans la liste
/// du bouton voisin du « + » (défaut), réduits jusqu'aux icônes puis défilement,
/// ou regroupés par session (`core::tabstrip`).
pub const TAB_OVERFLOW_IDS: [&str; 3] = ["list", "compact", "group"];
/// Mode par défaut : surplus dans la liste.
pub const DEFAULT_TAB_OVERFLOW: &str = "list";

/// Rang d'un mode LU (fichier non fiable) : correspondance EXACTE, sinon 0.
#[must_use]
pub fn tab_overflow_index(id: &str) -> usize {
    TAB_OVERFLOW_IDS.iter().position(|x| *x == id).unwrap_or(0)
}

/// Mode de rang `index` (valeur de l'interface) ; hors bornes → défaut.
#[must_use]
pub fn tab_overflow_id(index: i64) -> &'static str {
    usize::try_from(index).ok().and_then(|i| TAB_OVERFLOW_IDS.get(i)).copied().unwrap_or(DEFAULT_TAB_OVERFLOW)
}

/// Mode retenu pour un texte lu : connu, sinon [`DEFAULT_TAB_OVERFLOW`].
#[must_use]
pub fn sanitize_tab_overflow(id: &str) -> &'static str {
    TAB_OVERFLOW_IDS.get(tab_overflow_index(id)).copied().unwrap_or(DEFAULT_TAB_OVERFLOW)
}

/// 2026-12-12 : couleurs clés d'un thème enregistrées (`core::uitheme`) :
/// 6 couleurs « rrggbb » séparées par une espace = 41 octets ; au-delà : refus.
pub const MAX_UI_COLORS_BYTES: usize = 41;
/// Saisie d'UNE couleur dans les Réglages (« #rrggbb », espaces autour tolérées).
pub const MAX_UI_COLOR_INPUT_BYTES: usize = 16;
/// Contraste minimal (×100, WCAG) du texte sur le fond et sur les surfaces :
/// en dessous, les couleurs sont refusées (interface toujours lisible).
pub const MIN_UI_TEXT_CONTRAST_X100: u32 = 450;

/// V6 : nom de famille de police enregistré (`settings.json`) ; au-delà : police intégrée.
pub const MAX_FONT_FAMILY_BYTES: usize = 64;
/// V6 : fichier de police système lu au plus (au-delà : refusé, police intégrée).
pub const MAX_FONT_FILE_BYTES: u64 = 32 * 1024 * 1024;
/// V6 : valeurs du registre des polices examinées au plus (HKLM + HKCU).
pub const MAX_FONT_REGISTRY_VALUES: usize = 4096;
/// V6 : polices proposées au plus dans le sélecteur.
pub const MAX_FONT_CHOICES: usize = 256;
/// V6 : faces examinées dans une collection `.ttc`, tables d'un en-tête de police.
pub const MAX_FONT_COLLECTION_FACES: u32 = 16;
pub const MAX_FONT_TABLES: u16 = 128;
/// V6 : écart d'avance toléré entre glyphes d'une police « à chasse fixe »
/// (fraction de la taille en pixels).
pub const FONT_FIXED_PITCH_TOLERANCE: f32 = 0.02;
/// V7 (audit) : travail de tracé d'une face (octets de contours simples
/// parcourus, composites développés, somme sur tous les glyphes) au plus :
/// une police piégée (glyphes composés en cascade) est refusée AVANT `fontdue`.
pub const MAX_FONT_OUTLINE_WORK_BYTES: u64 = 128 * 1024 * 1024;
/// 7.1.5 : segments de droite qu'une face peut produire (courbes découpées), somme sur tous
/// les glyphes : `fontdue` en garde 64 octets chacun.
pub const MAX_FONT_SEGMENTS: u64 = 8 * 1024 * 1024;
/// 7.1.5 : plus grande coordonnée d'un contour, en multiples de `unitsPerEm` : au-delà, une
/// seule courbe se découperait sans fin.
pub const MAX_FONT_EXTENT_EM: f64 = 32.0;
/// V7 : profondeur des glyphes composés (= limite interne de `ttf-parser`).
pub const MAX_FONT_COMPONENT_DEPTH: u8 = 32;
/// V7 : `unitsPerEm` permis (bornes de la norme OpenType).
pub const MIN_FONT_UNITS_PER_EM: u16 = 16;
pub const MAX_FONT_UNITS_PER_EM: u16 = 16_384;
/// V7 : dimensions d'une police choisie, en fraction de la taille (em) :
/// avance des glyphes, hauteur de ligne, boîte d'un glyphe rastérisé.
pub const FONT_MIN_ADVANCE_EM: f32 = 0.25;
pub const FONT_MAX_ADVANCE_EM: f32 = 1.5;
pub const FONT_MIN_LINE_EM: f32 = 0.8;
pub const FONT_MAX_LINE_EM: f32 = 3.0;
pub const FONT_MAX_GLYPH_EM: f32 = 4.0;

/// V6 : zoom à la molette : pas (pixels de police par cran), crans comptés au
/// plus par image affichée, défilement d'un cran de molette (pixels logiques
/// de Slint : 60 par ligne de winit).
pub const ZOOM_STEP_PX: u16 = 1;
pub const MAX_ZOOM_STEPS_PER_FRAME: i32 = 40;
pub const ZOOM_WHEEL_NOTCH: f32 = 60.0;

/// V6 : taille de police après `steps` crans de zoom, bornée à
/// `[MIN_FONT_PX, MAX_FONT_PX]` (crans bornés à `±MAX_ZOOM_STEPS_PER_FRAME`).
#[must_use]
pub fn zoomed_font_px(current: u16, steps: i32) -> u16 {
    let s = steps.clamp(-MAX_ZOOM_STEPS_PER_FRAME, MAX_ZOOM_STEPS_PER_FRAME);
    let v = i64::from(current).saturating_add(i64::from(s).saturating_mul(i64::from(ZOOM_STEP_PX)));
    u16::try_from(v.clamp(i64::from(MIN_FONT_PX), i64::from(MAX_FONT_PX))).unwrap_or(DEFAULT_FONT_PX)
}

/// Ramène un ratio dans `[min, max]` ; NaN/infini → `default`. Bornes
/// invalides (`min > max` ou NaN, où `f32::clamp` paniquerait) → `default`
/// (audit 7.1.4, Info A-I6).
#[must_use]
pub fn bounded_ratio(v: f32, min: f32, max: f32, default: f32) -> f32 {
    if v.is_finite() && min <= max {
        v.clamp(min, max)
    } else {
        default
    }
}

/// V6.1 : bilan de sécurité. Octets lus au plus au DÉBUT d'un fichier de clé
/// (en-tête seul : magie, chiffrement, type ; jamais la clé entière).
pub const MAX_KEY_HEADER_BYTES: u64 = 4096;
/// V6.1 : caractères base64 décodés au plus dans cet en-tête (multiple de 4 :
/// 1 368 caractères = 1 026 octets, assez pour le type de toute clé).
pub const MAX_KEY_HEADER_B64_CHARS: usize = 1368;
/// V6.1 : chaîne d'en-tête (nom du chiffrement, de la KDF, du type de clé).
pub const MAX_KEY_HEADER_FIELD_BYTES: usize = 64;
/// V6.1 : clés évaluées au plus (au-delà : comptées « non évaluées »).
pub const MAX_SECURITY_KEYS: usize = 64;
/// V6.1 : sessions résolues au plus pour le bilan (au-delà : non évaluées).
pub const MAX_SECURITY_SESSIONS: usize = 512;
/// V6.1 : DACL (texte SDDL) analysée au plus ; au-delà : non évaluée.
pub const MAX_SDDL_BYTES: usize = 64 * 1024;

/// Sauvegarde chiffrée : fichier, mot de passe, paramètres Argon2id.
pub const MAX_BACKUP_BYTES: u64 = 8 * 1024 * 1024;
pub const MIN_BACKUP_PASSWORD_BYTES: usize = 12;
pub const MAX_BACKUP_PASSWORD_BYTES: usize = 256;
/// V3 : caractères distincts exigés pour le mot de passe d'un nouvel export.
pub const MIN_BACKUP_PASSWORD_DISTINCT: usize = 5;
pub const MIN_ARGON2_MEM_KIB: u32 = 8 * 1024;
pub const MAX_ARGON2_MEM_KIB: u32 = 64 * 1024;
/// V3 : défauts de l'EXPORT relevés (V2 : 19 Mio / 2) ; l'import lit l'en-tête.
/// 64 Mio / 3 itérations = ~66 ms mesurés (sous la cible 150–600 ms) : 8
/// itérations (~175 ms) ; borne max relevée de 6 à 10 (import ≤ ~220 ms).
pub const DEFAULT_ARGON2_MEM_KIB: u32 = 64 * 1024;
pub const MIN_ARGON2_ITER: u32 = 1;
pub const MAX_ARGON2_ITER: u32 = 10;
pub const DEFAULT_ARGON2_ITER: u32 = 8;
pub const MIN_ARGON2_PAR: u32 = 1;
pub const MAX_ARGON2_PAR: u32 = 4;
pub const DEFAULT_ARGON2_PAR: u32 = 1;

#[cfg(test)]
mod tests {
    use super::*;

    /// 7.1.0 : réglage du logo : liste fermée, valeurs hostiles → défaut.
    #[test]
    fn v71_logo_closed_list_and_hostile_values() {
        assert_eq!(LOGO_IDS[0], DEFAULT_LOGO, "le défaut est le premier (groupe d'icônes 1)");
        for (i, id) in LOGO_IDS.iter().enumerate() {
            assert_eq!(logo_index(id), i);
            assert_eq!(logo_id(i64::try_from(i).unwrap()), *id);
            assert_eq!(sanitize_logo(id), *id);
            assert!(id.len() <= MAX_DISPLAY_PREF_BYTES);
        }
        // Négatifs : tout ce qui n'est pas EXACTEMENT un identifiant connu.
        let long = "symbole".repeat(1000);
        for bad in [
            "",
            "Original",
            "SYMBOLE",
            " original",
            "mono-noir ",
            "mono-blanc\n",
            "mono-noir\0",
            "mono_noir",
            "monochrome-noir",
            "logo",
            "\u{43e}riginal",  // « о » cyrillique
            "symbole\u{200b}", // espace sans chasse
            "../mono-blanc",
            "C:\\logo.svg",
            "\\\\serveur\\partage\\logo.svg",
            long.as_str(),
        ] {
            assert_eq!(logo_index(bad), 0, "{bad:?}");
            assert_eq!(sanitize_logo(bad), DEFAULT_LOGO, "{bad:?}");
        }
        for bad in [-1, 4, 5, i64::MIN, i64::MAX] {
            assert_eq!(logo_id(bad), DEFAULT_LOGO, "{bad}");
        }
    }

    /// Thème de l'interface : liste fermée, correspondance exacte, défaut « system ».
    #[test]
    fn ui_theme_closed_list() {
        assert_eq!(UI_THEME_IDS[0], DEFAULT_UI_THEME);
        for (i, id) in UI_THEME_IDS.iter().enumerate() {
            assert_eq!(ui_theme_index(id), i);
            assert_eq!(ui_theme_id(i64::try_from(i).unwrap()), *id);
            assert_eq!(sanitize_ui_theme(id), *id);
        }
        for bad in [
            "",
            "Blue",
            "BLUE",
            " blue",
            "blue\u{0}",
            "bleu",
            "../dark",
            "\u{202E}dark",
            "x".repeat(10_000).as_str(),
        ] {
            assert_eq!(sanitize_ui_theme(bad), DEFAULT_UI_THEME, "{bad:?}");
        }
        for bad in [-1, 4, i64::MIN, i64::MAX] {
            assert_eq!(ui_theme_id(bad), DEFAULT_UI_THEME, "{bad}");
        }
    }

    /// 7.1.4 : onglets en trop : liste fermée, correspondance exacte, défaut « list ».
    #[test]
    fn v714_tab_overflow_closed_list() {
        assert_eq!(TAB_OVERFLOW_IDS[0], DEFAULT_TAB_OVERFLOW);
        for (i, id) in TAB_OVERFLOW_IDS.iter().enumerate() {
            assert_eq!(tab_overflow_index(id), i);
            assert_eq!(tab_overflow_id(i64::try_from(i).unwrap()), *id);
            assert_eq!(sanitize_tab_overflow(id), *id);
        }
        for bad in [
            "",
            "List",
            "GROUP",
            " group",
            "group\u{0}",
            "liste",
            "\u{202E}compact",
            "x".repeat(10_000).as_str(),
        ] {
            assert_eq!(sanitize_tab_overflow(bad), DEFAULT_TAB_OVERFLOW, "{bad:?}");
        }
        for bad in [-1, 3, i64::MIN, i64::MAX] {
            assert_eq!(tab_overflow_id(bad), DEFAULT_TAB_OVERFLOW, "{bad}");
        }
    }

    /// Délai de grâce de Hello : liste fermée, défaut 0 (à chaque connexion) ;
    /// toute valeur inconnue, négative ou énorme → 0, jamais un délai plus long.
    #[test]
    fn hello_grace_closed_list() {
        assert_eq!(HELLO_GRACE_CHOICES_MIN[0], 0, "le défaut est le premier");
        for (i, m) in HELLO_GRACE_CHOICES_MIN.iter().enumerate() {
            assert_eq!(hello_grace_index(i64::from(*m)), i);
            assert_eq!(hello_grace_min(i64::try_from(i).unwrap()), *m);
        }
        for bad in [-1, 1, 4, 6, 14, 59, 61, 240, i64::MIN, i64::MAX] {
            assert_eq!(hello_grace_index(bad), 0, "{bad}");
        }
        for bad in [-1, 4, 5, i64::MIN, i64::MAX] {
            assert_eq!(hello_grace_min(bad), 0, "{bad}");
        }
    }

    /// V7 : opacité de la vue Fichiers : bornes (30–100, comme la console),
    /// valeurs hostiles, pas de 5.
    #[test]
    fn v7_ui_opacity_bounded() {
        assert_eq!(bounded_ui_opacity(100), 100);
        assert_eq!(bounded_ui_opacity(50), 50);
        assert_eq!(bounded_ui_opacity(30), 30);
        assert_eq!(bounded_ui_opacity(29), MIN_UI_OPACITY_PCT);
        for v in -300..300 {
            assert_eq!(bounded_ui_opacity(v), bounded_opacity(v), "mêmes bornes et pas que la console");
        }
        assert_eq!(bounded_ui_opacity(0), MIN_UI_OPACITY_PCT);
        assert_eq!(bounded_ui_opacity(-5), MIN_UI_OPACITY_PCT);
        assert_eq!(bounded_ui_opacity(i64::MIN), MIN_UI_OPACITY_PCT);
        assert_eq!(bounded_ui_opacity(101), MAX_UI_OPACITY_PCT);
        assert_eq!(bounded_ui_opacity(i64::MAX), MAX_UI_OPACITY_PCT);
        assert_eq!(bounded_ui_opacity(72), 70);
        assert_eq!(bounded_ui_opacity(73), 75);
        for v in -300..300 {
            let o = bounded_ui_opacity(v);
            assert!((MIN_UI_OPACITY_PCT..=MAX_UI_OPACITY_PCT).contains(&o));
            assert_eq!(o % UI_OPACITY_STEP_PCT, 0);
        }
    }

    /// V6 : opacité et zoom : bornes, valeurs hostiles (négatives, énormes),
    /// arrondi au pas, accumulation démesurée de crans.
    #[test]
    fn v6_opacity_and_zoom_bounded() {
        assert_eq!(bounded_opacity(100), 100);
        assert_eq!(bounded_opacity(30), 30);
        assert_eq!(bounded_opacity(29), MIN_TERM_OPACITY_PCT);
        assert_eq!(bounded_opacity(0), MIN_TERM_OPACITY_PCT);
        assert_eq!(bounded_opacity(-5), MIN_TERM_OPACITY_PCT);
        assert_eq!(bounded_opacity(i64::MIN), MIN_TERM_OPACITY_PCT);
        assert_eq!(bounded_opacity(101), MAX_TERM_OPACITY_PCT);
        assert_eq!(bounded_opacity(i64::MAX), MAX_TERM_OPACITY_PCT);
        assert_eq!(bounded_opacity(52), 50);
        assert_eq!(bounded_opacity(53), 55);
        assert_eq!(bounded_opacity(98), 100);
        for v in -300..300 {
            let o = bounded_opacity(v);
            assert!((MIN_TERM_OPACITY_PCT..=MAX_TERM_OPACITY_PCT).contains(&o));
            assert_eq!(o % TERM_OPACITY_STEP_PCT, 0);
        }
        assert_eq!(zoomed_font_px(14, 1), 15);
        assert_eq!(zoomed_font_px(14, -1), 13);
        assert_eq!(zoomed_font_px(14, 0), 14);
        assert_eq!(zoomed_font_px(MAX_FONT_PX, 1), MAX_FONT_PX);
        assert_eq!(zoomed_font_px(MIN_FONT_PX, -1), MIN_FONT_PX);
        assert_eq!(zoomed_font_px(14, i32::MAX), MAX_FONT_PX);
        assert_eq!(zoomed_font_px(14, i32::MIN), MIN_FONT_PX);
        assert_eq!(zoomed_font_px(0, 0), MIN_FONT_PX);
        assert_eq!(zoomed_font_px(u16::MAX, 0), MAX_FONT_PX);
        // Crans bornés par image : 1 000 crans = au plus MAX_ZOOM_STEPS_PER_FRAME.
        assert_eq!(zoomed_font_px(8, 1000), 8 + u16::try_from(MAX_ZOOM_STEPS_PER_FRAME).unwrap());
    }

    /// V4 : ratios de disposition (panneau, partage des groupes) : bornes,
    /// valeurs hostiles (NaN, infinis, négatifs, énormes, aléatoires).
    #[test]
    fn ratios_bounded() {
        let p = |v| bounded_ratio(v, MIN_PANEL_RATIO, MAX_PANEL_RATIO, DEFAULT_PANEL_RATIO);
        assert!((p(0.3) - 0.3).abs() < f32::EPSILON);
        assert!((p(0.0) - MIN_PANEL_RATIO).abs() < f32::EPSILON);
        assert!((p(-1e30) - MIN_PANEL_RATIO).abs() < f32::EPSILON);
        assert!((p(1.0) - MAX_PANEL_RATIO).abs() < f32::EPSILON);
        assert!((p(f32::MAX) - MAX_PANEL_RATIO).abs() < f32::EPSILON);
        assert!((p(f32::NAN) - DEFAULT_PANEL_RATIO).abs() < f32::EPSILON);
        assert!((p(f32::INFINITY) - DEFAULT_PANEL_RATIO).abs() < f32::EPSILON);
        assert!((p(f32::NEG_INFINITY) - DEFAULT_PANEL_RATIO).abs() < f32::EPSILON);
        let s = |v| bounded_ratio(v, MIN_SPLIT_RATIO, MAX_SPLIT_RATIO, DEFAULT_SPLIT_RATIO);
        assert!((s(f32::NAN) - 0.5).abs() < f32::EPSILON);
        assert!((s(0.01) - MIN_SPLIT_RATIO).abs() < f32::EPSILON);
        // Pseudo-aléatoire : toujours dans les bornes.
        let mut x: u32 = 0x9E37_79B9;
        for _ in 0..10_000 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let v = f32::from_bits(x);
            let r = p(v);
            assert!((MIN_PANEL_RATIO..=MAX_PANEL_RATIO).contains(&r), "{v} → {r}");
            let r = s(v);
            assert!((MIN_SPLIT_RATIO..=MAX_SPLIT_RATIO).contains(&r), "{v} → {r}");
        }
    }

    /// Audit 7.1.4 (Info A-I6) : bornes invalides (inversées ou NaN) → valeur
    /// par défaut, sans panique (`f32::clamp` paniquait avant).
    #[test]
    fn v714_ratio_invalid_bounds_no_panic() {
        assert!((bounded_ratio(0.3, 0.9, 0.1, 0.5) - 0.5).abs() < f32::EPSILON);
        assert!((bounded_ratio(0.3, f32::NAN, 0.9, 0.5) - 0.5).abs() < f32::EPSILON);
        assert!((bounded_ratio(0.3, 0.1, f32::NAN, 0.5) - 0.5).abs() < f32::EPSILON);
        assert!((bounded_ratio(0.3, 0.2, 0.2, 0.5) - 0.2).abs() < f32::EPSILON);
    }
}
