//! 7.1.5 : logique de l'application indépendante de toute interface graphique.
//!
//! Aucun type Slint, aucune dépendance Windows : compilée et testée aussi sous
//! Linux. `app` (interface) réexporte ces modules sous leurs anciens chemins.
#![forbid(unsafe_code)]

pub mod fontname;
pub mod prefs_tabs;
pub mod settings;
