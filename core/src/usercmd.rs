//! 7.1.5 : liste UNIQUE des commandes utilisateur, sans interface.
//!
//! Chaque entrée (raccourci clavier, palette, menus) se traduit
//! ici, par une table pure, en une [`UserCommand`]. L'interface garde ce qui
//! n'est pas pur : l'exécution, la cible (session, onglet, fichier visés) et les
//! garde-fous (verrouillage, fenêtre modale), vérifiés AVANT toute exécution.

use crate::shortcuts::Command;

/// Panneaux latéraux (ordre de la bande d'icônes ; valeur = code de l'UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Journal = 1,
    Tunnels = 2,
    Actions = 3,
    KnownHosts = 4,
}

impl Panel {
    pub const ALL: [Panel; 4] = [Panel::Journal, Panel::Tunnels, Panel::Actions, Panel::KnownHosts];

    /// Code de l'interface → panneau (inconnu : `None`).
    #[must_use]
    pub fn from_code(code: i32) -> Option<Panel> {
        Panel::ALL.into_iter().find(|p| *p as i32 == code)
    }
}

/// Commande de l'application exécutable depuis la palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCmd {
    NewSession,
    Lock,
    Prefs,
    Panel(Panel),
    SideBySide,
    NewTerminal,
    CloseTab,
    RefreshStatuses,
    Keygen,
    BackupExport,
    BackupImport,
    Shortcuts,
    CancelActions,
    /// V7 : plein écran (bascule).
    Fullscreen,
    /// V7 : mode épuré (bascule).
    CleanView,
    /// V7 F : sessions.
    NextSession,
    PrevSession,
    ToggleConsoleFiles,
}

/// Menu d'où vient un identifiant : le même texte n'a pas le même sens partout
/// (« delete » : une session, une action ou des fichiers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    /// Barre de menus de la fenêtre.
    Main,
    Session,
    Tab,
    /// Bouton « + » d'une barre d'onglets.
    NewTab,
    TabList,
    Action,
    Files,
    /// Menu « Affichage » de la vue Fichiers étroite.
    FilesView,
    Term,
    RunningActions,
}

impl MenuKind {
    pub const ALL: [MenuKind; 10] = [
        MenuKind::Main,
        MenuKind::Session,
        MenuKind::Tab,
        MenuKind::NewTab,
        MenuKind::TabList,
        MenuKind::Action,
        MenuKind::Files,
        MenuKind::FilesView,
        MenuKind::Term,
        MenuKind::RunningActions,
    ];
}

/// Sur la session visée par le menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCmd {
    Terminal,
    Files,
    NewConnection,
    WindowsTerminal,
    ToggleFavorite,
    InstallKey,
    Details,
    Edit,
    ResetLayout,
    Delete,
}

/// Sur l'onglet visé par le menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabCmd {
    NewTerminal,
    Files,
    NewConnection,
    Move,
    Close,
}

/// Bouton « + » d'une barre d'onglets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewTabCmd {
    Terminal,
    Files,
    OtherSession,
}

/// Sur l'action visée par le menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionCmd {
    Run,
    Edit,
    Duplicate,
    Delete,
}

/// Sur les fichiers visés par le menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilesCmd {
    Copy,
    Move,
    Rename,
    Mkdir,
    Props,
    Refresh,
    Delete,
}

/// Affichage de la vue Fichiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilesViewCmd {
    ToggleLocal,
    ToggleHidden,
}

/// Tout ce que l'utilisateur peut demander. Les variantes à contenu `…Cmd`
/// visent la cible du menu ouvert : sans menu, elles ne font rien.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserCommand {
    // Application.
    Quit,
    Lock,
    Prefs,
    About,
    Shortcuts,
    Palette,
    Keygen,
    BackupExport,
    BackupImport,
    ExportCsv,
    ExportJson,
    RefreshStatuses,
    CancelActions,
    /// Palette : ouvre (déjà ouvert : rien).
    OpenPanel(Panel),
    /// Menu Outils : ouvre, ou ferme s'il est déjà ouvert.
    TogglePanel(Panel),
    Fullscreen,
    CleanView,
    // Sessions et onglets.
    NewSession,
    /// Session sélectionnée dans la liste.
    ConnectSelected,
    OpenSelectedFiles,
    NextSession,
    PrevSession,
    /// Rang de 1 à 9.
    GoSession(usize),
    ToggleConsoleFiles,
    // Onglet actif.
    SideBySide,
    NewTerminal,
    CloseTab,
    Copy,
    Paste,
    // Cible d'un menu.
    Session(SessionCmd),
    Tab(TabCmd),
    NewTab(NewTabCmd),
    /// Ligne `n` de la liste des onglets.
    SelectTab(usize),
    Action(ActionCmd),
    Files(FilesCmd),
    FilesView(FilesViewCmd),
    /// 7.1.5 : raccourci propre à la console ou à la vue Fichiers, exécuté par
    /// leur clavier seul (`term_key`, `files_key`), qui connaît la cible.
    InView(Command),
}

impl From<Command> for UserCommand {
    fn from(c: Command) -> Self {
        match c {
            Command::LockNow => UserCommand::Lock,
            Command::RefreshStatuses => UserCommand::RefreshStatuses,
            Command::NewSession => UserCommand::NewSession,
            Command::Connect => UserCommand::ConnectSelected,
            Command::OpenSftp => UserCommand::OpenSelectedFiles,
            Command::ToggleFullscreen => UserCommand::Fullscreen,
            Command::ToggleCleanView => UserCommand::CleanView,
            Command::NextSession => UserCommand::NextSession,
            Command::PrevSession => UserCommand::PrevSession,
            Command::GoSession1 => UserCommand::GoSession(1),
            Command::GoSession2 => UserCommand::GoSession(2),
            Command::GoSession3 => UserCommand::GoSession(3),
            Command::GoSession4 => UserCommand::GoSession(4),
            Command::GoSession5 => UserCommand::GoSession(5),
            Command::GoSession6 => UserCommand::GoSession(6),
            Command::GoSession7 => UserCommand::GoSession(7),
            Command::GoSession8 => UserCommand::GoSession(8),
            Command::GoSession9 => UserCommand::GoSession(9),
            Command::ToggleConsoleFiles => UserCommand::ToggleConsoleFiles,
            Command::NewTerminal => UserCommand::NewTerminal,
            Command::CloseTab => UserCommand::CloseTab,
            Command::SideBySide => UserCommand::SideBySide,
            Command::Palette => UserCommand::Palette,
            Command::TermCopy
            | Command::TermCopyOnly
            | Command::TermCut
            | Command::TermPaste
            | Command::TermPaste2
            | Command::TermPaste3
            | Command::TermSelectAll
            | Command::TermSelectCommand
            | Command::TermLineStart
            | Command::TermTextSize
            | Command::FilesRename
            | Command::FilesCopy
            | Command::FilesMove
            | Command::FilesMkdir
            | Command::FilesDelete
            | Command::FilesDelete2
            | Command::FilesProps
            | Command::FilesHidden
            | Command::FilesSelectAll
            | Command::FilesRefresh => UserCommand::InView(c),
        }
    }
}

impl From<AppCmd> for UserCommand {
    fn from(c: AppCmd) -> Self {
        match c {
            AppCmd::NewSession => UserCommand::NewSession,
            AppCmd::Lock => UserCommand::Lock,
            AppCmd::Prefs => UserCommand::Prefs,
            AppCmd::Panel(p) => UserCommand::OpenPanel(p),
            AppCmd::SideBySide => UserCommand::SideBySide,
            AppCmd::NewTerminal => UserCommand::NewTerminal,
            AppCmd::CloseTab => UserCommand::CloseTab,
            AppCmd::RefreshStatuses => UserCommand::RefreshStatuses,
            AppCmd::Keygen => UserCommand::Keygen,
            AppCmd::BackupExport => UserCommand::BackupExport,
            AppCmd::BackupImport => UserCommand::BackupImport,
            AppCmd::Shortcuts => UserCommand::Shortcuts,
            AppCmd::CancelActions => UserCommand::CancelActions,
            AppCmd::Fullscreen => UserCommand::Fullscreen,
            AppCmd::CleanView => UserCommand::CleanView,
            AppCmd::NextSession => UserCommand::NextSession,
            AppCmd::PrevSession => UserCommand::PrevSession,
            AppCmd::ToggleConsoleFiles => UserCommand::ToggleConsoleFiles,
        }
    }
}

impl UserCommand {
    /// Identifiant d'une ligne du menu `menu` → commande (inconnu : `None`).
    #[must_use]
    pub fn from_menu(menu: MenuKind, id: &str) -> Option<UserCommand> {
        use UserCommand as U;
        Some(match (menu, id) {
            (MenuKind::Main, "session-new") => U::NewSession,
            (MenuKind::Main, "lock") => U::Lock,
            (MenuKind::Main, "export-csv") => U::ExportCsv,
            (MenuKind::Main, "export-json") => U::ExportJson,
            (MenuKind::Main, "backup-export") => U::BackupExport,
            (MenuKind::Main, "backup-import") => U::BackupImport,
            (MenuKind::Main, "quit") => U::Quit,
            (MenuKind::Main, "refresh-statuses") => U::RefreshStatuses,
            (MenuKind::Main, "palette") => U::Palette,
            (MenuKind::Main, "fullscreen") => U::Fullscreen,
            (MenuKind::Main, "clean-view") => U::CleanView,
            (MenuKind::Main, "session-next") => U::NextSession,
            (MenuKind::Main, "session-prev") => U::PrevSession,
            (MenuKind::Main, "console-files") => U::ToggleConsoleFiles,
            (MenuKind::Main, "prefs") => U::Prefs,
            (MenuKind::Main, "actions") => U::TogglePanel(Panel::Actions),
            (MenuKind::Main, "keygen") => U::Keygen,
            (MenuKind::Main, "known-hosts") => U::TogglePanel(Panel::KnownHosts),
            (MenuKind::Main, "tunnels") => U::TogglePanel(Panel::Tunnels),
            (MenuKind::Main, "shortcuts") => U::Shortcuts,
            (MenuKind::Main, "actions-cancel") => U::CancelActions,
            (MenuKind::Main, "journal") => U::TogglePanel(Panel::Journal),
            (MenuKind::Main, "about") => U::About,

            (MenuKind::Session, "terminal") => U::Session(SessionCmd::Terminal),
            (MenuKind::Session, "files") => U::Session(SessionCmd::Files),
            (MenuKind::Session, "new-conn") => U::Session(SessionCmd::NewConnection),
            (MenuKind::Session, "wt") => U::Session(SessionCmd::WindowsTerminal),
            (MenuKind::Session, "fav") => U::Session(SessionCmd::ToggleFavorite),
            (MenuKind::Session, "install-key") => U::Session(SessionCmd::InstallKey),
            (MenuKind::Session, "details") => U::Session(SessionCmd::Details),
            (MenuKind::Session, "edit") => U::Session(SessionCmd::Edit),
            (MenuKind::Session, "reset-layout") => U::Session(SessionCmd::ResetLayout),
            (MenuKind::Session, "delete") => U::Session(SessionCmd::Delete),

            (MenuKind::Tab, "new-term") => U::Tab(TabCmd::NewTerminal),
            (MenuKind::Tab, "files") => U::Tab(TabCmd::Files),
            (MenuKind::Tab, "new-conn") => U::Tab(TabCmd::NewConnection),
            (MenuKind::Tab, "move") => U::Tab(TabCmd::Move),
            (MenuKind::Tab, "close") => U::Tab(TabCmd::Close),

            (MenuKind::NewTab, "terminal") => U::NewTab(NewTabCmd::Terminal),
            (MenuKind::NewTab, "files") => U::NewTab(NewTabCmd::Files),
            (MenuKind::NewTab, "other") => U::NewTab(NewTabCmd::OtherSession),

            (MenuKind::TabList, "all") => U::Palette,
            (MenuKind::TabList, n) => U::SelectTab(n.parse().ok()?),

            (MenuKind::Action, "run") => U::Action(ActionCmd::Run),
            (MenuKind::Action, "edit") => U::Action(ActionCmd::Edit),
            (MenuKind::Action, "duplicate") => U::Action(ActionCmd::Duplicate),
            (MenuKind::Action, "delete") => U::Action(ActionCmd::Delete),

            (MenuKind::Files, "copy") => U::Files(FilesCmd::Copy),
            (MenuKind::Files, "move") => U::Files(FilesCmd::Move),
            (MenuKind::Files, "rename") => U::Files(FilesCmd::Rename),
            (MenuKind::Files, "mkdir") => U::Files(FilesCmd::Mkdir),
            (MenuKind::Files, "props") => U::Files(FilesCmd::Props),
            (MenuKind::Files, "refresh") => U::Files(FilesCmd::Refresh),
            (MenuKind::Files, "delete") => U::Files(FilesCmd::Delete),

            (MenuKind::FilesView, "hide-local") => U::FilesView(FilesViewCmd::ToggleLocal),
            (MenuKind::FilesView, "show-hidden") => U::FilesView(FilesViewCmd::ToggleHidden),

            (MenuKind::Term, "copy") => U::Copy,
            (MenuKind::Term, "paste") => U::Paste,

            (MenuKind::RunningActions, "cancel") => U::CancelActions,
            _ => return None,
        })
    }
}

impl FilesCmd {
    /// Nom de l'opération dans la vue Fichiers.
    #[must_use]
    pub fn action(self) -> &'static str {
        match self {
            FilesCmd::Copy => "copy",
            FilesCmd::Move => "move",
            FilesCmd::Rename => "rename",
            FilesCmd::Mkdir => "mkdir",
            FilesCmd::Props => "props",
            FilesCmd::Refresh => "refresh",
            FilesCmd::Delete => "delete",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::Scope;

    #[test]
    fn v715_shortcuts_and_palette_to_user_command() {
        for (c, n) in Command::ALL.into_iter().filter_map(|c| c.session_number().map(|n| (c, n))) {
            assert_eq!(UserCommand::from(c), UserCommand::GoSession(n));
        }
        // Le reste des tables est exhaustif par construction (`match` sans `_`).
        // Deux commandes assignables ne font jamais la même chose.
        let mut seen: Vec<UserCommand> = Vec::new();
        for c in Command::ALL {
            let u = UserCommand::from(c);
            assert!(!seen.contains(&u), "{c:?}");
            seen.push(u);
        }
        // 7.1.5 : « propre à une vue » exactement quand la portée le dit.
        for c in Command::ALL {
            let in_view = UserCommand::from(c) == UserCommand::InView(c);
            assert_eq!(in_view, c.scope() != Scope::Global, "{c:?}");
        }
        // La palette OUVRE un panneau, le menu Outils le BASCULE.
        for p in Panel::ALL {
            assert_eq!(UserCommand::from(AppCmd::Panel(p)), UserCommand::OpenPanel(p));
            assert_eq!(Panel::from_code(p as i32), Some(p));
        }
        assert_eq!((Panel::from_code(0), Panel::from_code(5)), (None, None));
        let same = [
            (UserCommand::from(AppCmd::NewTerminal), UserCommand::from(Command::NewTerminal)),
            (UserCommand::from(AppCmd::CloseTab), UserCommand::from(Command::CloseTab)),
            (UserCommand::from(AppCmd::SideBySide), UserCommand::from(Command::SideBySide)),
            (UserCommand::from(AppCmd::Lock), UserCommand::from(Command::LockNow)),
            (UserCommand::from(AppCmd::NextSession), UserCommand::from(Command::NextSession)),
            (UserCommand::from(AppCmd::PrevSession), UserCommand::from(Command::PrevSession)),
        ];
        for (a, b) in same {
            assert_eq!(a, b);
        }
    }

    /// Tous les identifiants de menus connus, avec les menus qui les acceptent :
    /// un identifiant d'un autre menu, inconnu ou mal formé ne fait rien.
    #[test]
    fn v715_menu_ids_table_and_refusals() {
        use MenuKind as M;
        let table: [(&str, &[MenuKind]); 45] = [
            ("session-new", &[M::Main]),
            ("lock", &[M::Main]),
            ("export-csv", &[M::Main]),
            ("export-json", &[M::Main]),
            ("backup-export", &[M::Main]),
            ("backup-import", &[M::Main]),
            ("quit", &[M::Main]),
            ("refresh-statuses", &[M::Main]),
            ("palette", &[M::Main]),
            ("fullscreen", &[M::Main]),
            ("clean-view", &[M::Main]),
            ("session-next", &[M::Main]),
            ("session-prev", &[M::Main]),
            ("console-files", &[M::Main]),
            ("prefs", &[M::Main]),
            ("actions", &[M::Main]),
            ("keygen", &[M::Main]),
            ("known-hosts", &[M::Main]),
            ("tunnels", &[M::Main]),
            ("shortcuts", &[M::Main]),
            ("actions-cancel", &[M::Main]),
            ("journal", &[M::Main]),
            ("about", &[M::Main]),
            ("terminal", &[M::Session, M::NewTab]),
            ("files", &[M::Session, M::Tab, M::NewTab]),
            ("new-conn", &[M::Session, M::Tab]),
            ("wt", &[M::Session]),
            ("fav", &[M::Session]),
            ("install-key", &[M::Session]),
            ("details", &[M::Session]),
            ("edit", &[M::Session, M::Action]),
            ("reset-layout", &[M::Session]),
            ("delete", &[M::Session, M::Action, M::Files]),
            ("new-term", &[M::Tab]),
            ("move", &[M::Tab, M::Files]),
            ("close", &[M::Tab]),
            ("other", &[M::NewTab]),
            ("all", &[M::TabList]),
            ("run", &[M::Action]),
            ("duplicate", &[M::Action]),
            ("copy", &[M::Files, M::Term]),
            ("rename", &[M::Files]),
            ("mkdir", &[M::Files]),
            ("props", &[M::Files]),
            ("refresh", &[M::Files]),
        ];
        let more: [(&str, &[MenuKind]); 14] = [
            ("hide-local", &[M::FilesView]),
            ("show-hidden", &[M::FilesView]),
            ("paste", &[M::Term]),
            ("cancel", &[M::RunningActions]),
            ("0", &[M::TabList]),
            ("99", &[M::TabList]),
            // Inconnus, vides, hostiles.
            ("", &[]),
            ("-1", &[]),
            ("99999999999999999999999999", &[]),
            ("Quit", &[]),
            ("quit ", &[]),
            ("delete\0", &[]),
            ("retry", &[]),
            ("cd", &[]),
        ];
        for (id, menus) in table.iter().chain(&more) {
            for m in M::ALL {
                assert_eq!(UserCommand::from_menu(m, id).is_some(), menus.contains(&m), "{id:?} {m:?}");
            }
        }
        // Même texte, sens différent selon le menu.
        assert_eq!(
            UserCommand::from_menu(M::Session, "delete"),
            Some(UserCommand::Session(SessionCmd::Delete))
        );
        assert_eq!(UserCommand::from_menu(M::Action, "delete"), Some(UserCommand::Action(ActionCmd::Delete)));
        assert_eq!(UserCommand::from_menu(M::Files, "delete"), Some(UserCommand::Files(FilesCmd::Delete)));
        assert_eq!(UserCommand::from_menu(M::Term, "copy"), Some(UserCommand::Copy));
        assert_eq!(UserCommand::from_menu(M::TabList, "7"), Some(UserCommand::SelectTab(7)));
        for (id, p) in [
            ("journal", Panel::Journal),
            ("tunnels", Panel::Tunnels),
            ("actions", Panel::Actions),
            ("known-hosts", Panel::KnownHosts),
        ] {
            assert_eq!(UserCommand::from_menu(M::Main, id), Some(UserCommand::TogglePanel(p)));
        }
        // Le nom d'une opération de fichiers est l'identifiant qui l'a donnée.
        for id in ["copy", "move", "rename", "mkdir", "props", "refresh", "delete"] {
            let Some(UserCommand::Files(c)) = UserCommand::from_menu(M::Files, id) else { panic!("{id}") };
            assert_eq!(c.action(), id);
        }
    }
}
