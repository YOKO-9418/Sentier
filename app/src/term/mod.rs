//! Terminal : police (`fontdue`), rendu logiciel et colle avec l'UI. L'émulation,
//! le clavier, les couleurs et la tâche réseau sont dans `engine` (7.1.5), réexportés
//! ici sous leurs anciens chemins.

pub mod font;
pub mod fontlist;
pub mod render;
pub mod view;
pub mod zoom;

pub use sshclient_engine::term::{cmdline, emu, input, palette, session};
