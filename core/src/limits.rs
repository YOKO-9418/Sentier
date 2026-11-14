//! Limites explicites appliquées à toute entrée non fiable.
//!
//! Toutes les bornes sont regroupées ici pour être auditées d'un coup d'œil.
//! Les tests de robustesse dépassent volontairement chacune d'elles.

use std::time::Duration;

/// Taille maximale d'un fichier `ssh_config` (ou inclus) : au-delà, refus avec message.
pub const MAX_SSH_CONFIG_BYTES: u64 = 5 * 1024 * 1024;
/// Taille maximale d'un fichier `known_hosts`.
pub const MAX_KNOWN_HOSTS_BYTES: u64 = 5 * 1024 * 1024;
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
/// Longueur maximale d'un chemin (local ou distant), en octets.
pub const MAX_PATH_BYTES: usize = 4096;
/// Longueur maximale d'un nom de fichier reçu du serveur, en octets.
pub const MAX_FILE_NAME_BYTES: usize = 1024;
/// Nombre maximal d'entrées listées dans un dossier distant ou local.
pub const MAX_DIR_ENTRIES: usize = 1_000_000;
/// Profondeur maximale d'une opération récursive (copie, suppression, chmod).
pub const MAX_RECURSION_DEPTH: usize = 128;
/// Nombre maximal d'éléments dans la file de transferts.
pub const MAX_TRANSFER_QUEUE: usize = 10_000;
/// Transferts simultanés : bornes et défaut.
pub const MIN_PARALLEL_TRANSFERS: u8 = 1;
pub const MAX_PARALLEL_TRANSFERS: u8 = 4;
pub const DEFAULT_PARALLEL_TRANSFERS: u8 = 2;

/// Titre de terminal ou séquence OSC acceptés (octets).
pub const MAX_OSC_BYTES: usize = 1024;
/// Titre d'onglet affiché (caractères).
pub const MAX_TITLE_CHARS: usize = 128;
/// Saisie d'une invite (mot de passe, passphrase, réponse keyboard-interactive).
pub const MAX_PROMPT_INPUT_BYTES: usize = 1024;
/// Nombre maximal de questions dans une requête keyboard-interactive.
pub const MAX_KBD_INTERACTIVE_PROMPTS: usize = 16;
/// Texte collé maximal envoyé au terminal.
pub const MAX_PASTE_BYTES: usize = 4 * 1024 * 1024;
/// Bannière d'authentification affichée (octets).
pub const MAX_BANNER_BYTES: usize = 8 * 1024;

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
pub const PROMPT_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Délai pour joindre l'agent OpenSSH (pipe nommé).
pub const AGENT_TIMEOUT: Duration = Duration::from_secs(5);
/// Délai d'ouverture d'un canal (shell ou SFTP) sur une connexion établie.
pub const CHANNEL_OPEN_TIMEOUT: Duration = Duration::from_secs(30);
/// Fréquence maximale de rafraîchissement du terminal (~60 images/s).
pub const FRAME_INTERVAL: Duration = Duration::from_millis(16);
/// Nombre maximal d'échecs du mot de passe Windows.
pub const MAX_WINDOWS_PASSWORD_FAILURES: u32 = 3;

/// Délai d'enregistrement de `settings.json` après un changement (minuteur monocoup).
pub const SETTINGS_SAVE_DELAY: Duration = Duration::from_secs(2);
