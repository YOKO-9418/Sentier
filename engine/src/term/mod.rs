//! Terminal, sans interface : émulation (`alacritty_terminal`), clavier et
//! souris → octets, couleurs, tâche réseau. Le dessin reste dans l'interface.

pub mod cmdline;
pub mod emu;
pub mod input;
pub mod palette;
pub mod session;
pub mod shared;
