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
