//! Application SshClient : interface, terminal et colle avec `core`.
//!
//! L'interface (Slint) peut être remplacée sans toucher à `core`.

pub mod args;
pub mod controller;
pub mod datafiles;
pub mod i18n;
pub mod notices;
pub mod png;
pub mod prefs_tabs;
pub mod settings;
pub mod slint_keys;
#[cfg(test)]
mod stored_formats;
pub mod term;
pub mod ui;
pub mod window_geometry;
pub mod window_restore;
pub mod wt;
