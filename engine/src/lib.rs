//! 7.1.5 : logique de l'application indépendante de toute interface graphique.
//!
//! Aucun type Slint, aucune dépendance Windows : compilée et testée aussi sous
//! Linux. `app` (interface) réexporte ces modules sous leurs anciens chemins.
#![forbid(unsafe_code)]

pub mod fontname;
pub mod prefs_tabs;
pub mod settings;
pub mod term;

/// Traduction des touches de Slint, incluse pour les tests seulement : les octets
/// envoyés au distant sont vérifiés depuis les frappes telles que livrées.
#[cfg(test)]
#[path = "../../app/src/slint_keys.rs"]
mod slint_keys;
