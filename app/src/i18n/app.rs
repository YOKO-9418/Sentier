//! Textes de la zone « app » (V5.2 D : une fonction par texte, français et anglais).
//! Démarrage (`main`, arguments), contrôleur général, Windows Terminal, terminal.

#[allow(unused_imports)]
use super::{lang, t, Lang};

// --- Démarrage (`main.rs`) : messages des boîtes natives ---

pub fn runtime_failed(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("démarrage du moteur réseau impossible : {e}"),
        Lang::EnUs => format!("could not start the network engine: {e}"),
    }
}
pub fn window_failed(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("création de la fenêtre impossible : {e}"),
        Lang::EnUs => format!("could not create the window: {e}"),
    }
}
pub fn ui_loop_error(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("Erreur de la boucle d'interface : {e}"),
        Lang::EnUs => format!("User interface loop error: {e}"),
    }
}

// --- Arguments de ligne de commande (les noms d'arguments ne sont jamais traduits) ---

pub fn arg_unknown(a: &str) -> String {
    match lang() {
        Lang::Fr => format!("argument inconnu : {a}"),
        Lang::EnUs => format!("unknown argument: {a}"),
    }
}
pub fn arg_missing_value(a: &str) -> String {
    match lang() {
        Lang::Fr => format!("valeur manquante après {a}"),
        Lang::EnUs => format!("missing value after {a}"),
    }
}
pub fn arg_empty_value(a: &str) -> String {
    match lang() {
        Lang::Fr => format!("valeur vide après {a}"),
        Lang::EnUs => format!("empty value after {a}"),
    }
}
pub fn arg_twice(a: &str) -> String {
    match lang() {
        Lang::Fr => format!("{a} donné deux fois"),
        Lang::EnUs => format!("{a} given twice"),
    }
}

// --- Contrôleur général ---

pub fn internal_error(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("Erreur interne (tâche interrompue) : {e}"),
        Lang::EnUs => format!("Internal error (task interrupted): {e}"),
    }
}
pub fn theme_watch_unavailable(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("Suivi du thème indisponible : {e}"),
        Lang::EnUs => format!("Theme tracking unavailable: {e}"),
    }
}
pub fn terminal_font(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("Police du terminal : {e}"),
        Lang::EnUs => format!("Terminal font: {e}"),
    }
}
pub fn no_font() -> &'static str {
    t("aucune police Cascadia Mono ni Consolas trouvée", "no Cascadia Mono or Consolas font found")
}

// --- « Ouvrir dans Windows Terminal » (chemins affichés tels quels) ---

pub fn system_root_missing() -> &'static str {
    t(
        "Variable %SystemRoot% absente ou invalide : ssh.exe introuvable.",
        "%SystemRoot% variable missing or invalid: ssh.exe not found.",
    )
}
pub fn openssh_missing(path: &str) -> String {
    match lang() {
        Lang::Fr => format!(
            "Client OpenSSH de Windows absent ({path}). Installez la fonctionnalité facultative « Client OpenSSH »."
        ),
        Lang::EnUs => {
            format!("Windows OpenSSH client not found ({path}). Install the optional feature “OpenSSH Client”.")
        }
    }
}
pub fn local_appdata_missing() -> &'static str {
    t(
        "Variable %LOCALAPPDATA% absente ou invalide : Windows Terminal introuvable.",
        "%LOCALAPPDATA% variable missing or invalid: Windows Terminal not found.",
    )
}
pub fn wt_missing(path: &str) -> String {
    match lang() {
        Lang::Fr => format!("Windows Terminal introuvable ({path})."),
        Lang::EnUs => format!("Windows Terminal not found ({path})."),
    }
}
/// 7.1.2 : `wt.exe` lit `;` comme un séparateur de commandes.
pub fn wt_semicolon() -> &'static str {
    t(
        "Ouverture refusée : un argument transmis à Windows Terminal contient « ; », que wt.exe lit \
         comme un séparateur de commandes. Renommez le dossier ou le fichier concerné (par exemple \
         le fichier de configuration SSH).",
        "Opening refused: an argument passed to Windows Terminal contains “;”, which wt.exe reads \
         as a command separator. Rename the folder or file involved (for example the SSH \
         configuration file).",
    )
}

// --- « À propos de Sentier » : avis de licence (GPL-3.0 §0 « Appropriate Legal
// Notices » : copyright, absence de garantie, droit de redistribuer, accès au texte) ---

/// Avis de copyright, identique à celui de `NOTICE` (titulaire anonymisé).
pub const COPYRIGHT: &str = "Copyright (C) 2026 Sentier contributors";

pub fn about_title() -> &'static str {
    t("À propos de Sentier", "About Sentier")
}
pub fn about_text(version: &str) -> String {
    let legal = t(
        "Ce programme est un logiciel libre : vous pouvez le redistribuer et/ou le modifier \
         selon les termes de la Licence publique générale GNU (GNU GPL) publiée par la Free \
         Software Foundation, version 3 uniquement.\n\n\
         Ce programme est distribué dans l'espoir qu'il sera utile, mais SANS AUCUNE GARANTIE, \
         sans même la garantie implicite de QUALITÉ MARCHANDE ou d'ADÉQUATION À UN USAGE \
         PARTICULIER. Voir la GNU GPL pour plus de détails.",
        "This program is free software: you can redistribute it and/or modify it under the \
         terms of the GNU General Public License as published by the Free Software Foundation, \
         version 3 only.\n\n\
         This program is distributed in the hope that it will be useful, but WITHOUT ANY \
         WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A \
         PARTICULAR PURPOSE. See the GNU General Public License for more details.",
    );
    match lang() {
        Lang::Fr => format!("Sentier {version} : client SSH et SFTP pour Windows.\n{COPYRIGHT}\n\n{legal}"),
        Lang::EnUs => format!("Sentier {version}: SSH and SFTP client for Windows.\n{COPYRIGHT}\n\n{legal}"),
    }
}
/// Où lire la licence et les avis tiers (fichiers livrés avec l'exe).
pub fn about_files() -> &'static str {
    t(
        "Licence : fichier LICENSE (ou https://www.gnu.org/licenses/gpl-3.0.html)\n\
         Composants tiers : fichier THIRD-PARTY-NOTICES.txt\n\
         Couleurs de Windows Terminal : fichier NOTICE",
        "License: file LICENSE (or https://www.gnu.org/licenses/gpl-3.0.html)\n\
         Third-party components: file THIRD-PARTY-NOTICES.txt\n\
         Windows Terminal colors: file NOTICE",
    )
}
/// 7.1.5 : Windows n'a pas donné la disposition du clavier.
pub fn keyboard_unknown() -> &'static str {
    t("inconnu", "unknown")
}
