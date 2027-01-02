//! Textes de la zone « actions » (V5.2 D : une fonction par texte, français et anglais).

#[allow(unused_imports)]
use super::{fr, lang, t, Lang};
use sshclient_core::display::plural;
use sshclient_core::shortcuts::Combo;

/// Combinaison AFFICHÉE dans la langue courante (la forme ENREGISTRÉE reste
/// `Combo::to_string()`). (`Combo::display_label`).
pub fn combo_label(c: &Combo) -> String {
    c.display_label()
}

/// Combinaison enregistrée (`raccourcis.json`, `actions.json`) → affichage ;
/// illisible : texte brut inchangé.
pub fn stored_combo_label(s: &str) -> String {
    Combo::parse(s).map(|c| combo_label(&c)).unwrap_or_else(|_| s.to_owned())
}

pub fn action_named(name: &str) -> String {
    match lang() {
        Lang::Fr => format!("action « {name} »"),
        Lang::EnUs => format!("action “{name}”"),
    }
}
pub fn action_word() -> &'static str {
    t("action", "action")
}
pub fn shortcut_removed(name: &str, why: &str) -> String {
    match lang() {
        Lang::Fr => format!("Raccourci retiré pour {name} ({why})."),
        Lang::EnUs => format!("Shortcut removed for {name} ({why})."),
    }
}
pub fn not_saved(e: &str) -> String {
    match lang() {
        Lang::Fr => format!("Actions/raccourcis non enregistrés : {e}"),
        Lang::EnUs => format!("Actions/shortcuts not saved: {e}"),
    }
}
pub fn tip_remote(session: &str) -> String {
    match lang() {
        Lang::Fr => format!("Distante sur « {session} »"),
        Lang::EnUs => format!("Remote on “{session}”"),
    }
}
pub fn tip_local() -> &'static str {
    t("Locale", "Local")
}
pub fn tip_shortcut(combo: &str) -> String {
    match lang() {
        Lang::Fr => format!(" — raccourci {combo}"),
        Lang::EnUs => format!(" — shortcut {combo}"),
    }
}
pub fn tip_session_missing() -> &'static str {
    t(" — session introuvable", " — session not found")
}
pub fn session_missing(name: &str, session: &str) -> String {
    match lang() {
        Lang::Fr => format!("Action « {name} » : session « {session} » introuvable."),
        Lang::EnUs => format!("Action “{name}”: session “{session}” not found."),
    }
}
pub fn confirm_remote(session: &str, command: &str) -> String {
    match lang() {
        Lang::Fr => format!("Sur « {session} » :\n{command}"),
        Lang::EnUs => format!("On “{session}”:\n{command}"),
    }
}
/// 7.1.2 (audit Rb-2, Rc-2, Rd-4, Rd-6, Re-1) : exécutable puis arguments
/// NUMÉROTÉS et délimités (un argument vide, à blancs finaux ou contenant un saut
/// de ligne se voit), chaque ligne marquée et coupée par `sanitize::preview_wrap`.
pub fn confirm_local(exe: &str, args: &[String]) -> String {
    use sshclient_core::sanitize::preview_wrap;
    let mut out = String::new();
    preview_wrap(exe, &mut out);
    for (i, a) in args.iter().enumerate() {
        let n = i.saturating_add(1);
        out.push('\n');
        let line = match lang() {
            Lang::Fr => format!("{n}. « {a} »"),
            Lang::EnUs => format!("{n}. “{a}”"),
        };
        preview_wrap(&line, &mut out);
    }
    out
}
pub fn confirm_title(name: &str) -> String {
    match lang() {
        Lang::Fr => format!("Exécuter « {name} » ?"),
        Lang::EnUs => format!("Run “{name}”?"),
    }
}
pub fn run() -> &'static str {
    t("Exécuter", "Run")
}
pub fn running(name: &str) -> String {
    match lang() {
        Lang::Fr => format!("Action « {name} » en cours…"),
        Lang::EnUs => format!("Action “{name}” running…"),
    }
}
pub fn output_of(name: &str) -> String {
    match lang() {
        Lang::Fr => format!("Sortie de « {name} »"),
        Lang::EnUs => format!("Output of “{name}”"),
    }
}
pub fn action_error(name: &str, e: &str) -> String {
    match lang() {
        Lang::Fr => format!("Action « {name} » : {e}"),
        Lang::EnUs => format!("Action “{name}”: {e}"),
    }
}
pub fn canceled(n: usize) -> String {
    match lang() {
        Lang::Fr => {
            format!("{n} {}.", fr(u64::try_from(n).unwrap_or(u64::MAX), "action annulée", "actions annulées"))
        }
        Lang::EnUs => {
            let w = plural(Lang::EnUs, u64::try_from(n).unwrap_or(u64::MAX), "action", "actions");
            format!("{n} {w} canceled.")
        }
    }
}
pub fn item_remote(session: &str) -> String {
    match lang() {
        Lang::Fr => format!("distante · {session}"),
        Lang::EnUs => format!("remote · {session}"),
    }
}
pub fn item_local() -> &'static str {
    t("locale", "local")
}
pub fn form_shortcut_cleared() -> &'static str {
    t("Raccourci effacé (appliqué à l'enregistrement).", "Shortcut cleared (applied when saved).")
}
pub fn combo_refused(combo: &str, why: &str) -> String {
    match lang() {
        Lang::Fr => format!("{combo} refusé : {why}"),
        Lang::EnUs => format!("{combo} refused: {why}"),
    }
}
pub fn combo_in_use(combo: &str) -> String {
    match lang() {
        Lang::Fr => format!("{combo} est déjà utilisé"),
        Lang::EnUs => format!("{combo} is already in use"),
    }
}
pub fn removed_on_save(explain: &str) -> String {
    match lang() {
        Lang::Fr => format!("{explain} (retiré à l'enregistrement de cette action)"),
        Lang::EnUs => format!("{explain} (removed when this action is saved)"),
    }
}
pub fn reassign() -> &'static str {
    t("Réaffecter", "Reassign")
}
pub fn warning_for(combo: &str) -> String {
    match lang() {
        Lang::Fr => format!("Avertissement pour {combo}"),
        Lang::EnUs => format!("Warning for {combo}"),
    }
}
pub fn use_anyway() -> &'static str {
    t("Utiliser quand même", "Use anyway")
}
/// `new` : nouvelle action (confirmation activée par défaut).
pub fn saved(new: bool) -> String {
    match (lang(), new) {
        (Lang::Fr, true) => "Action enregistrée (confirmation avant exécution activée).".to_owned(),
        (Lang::Fr, false) => "Action enregistrée.".to_owned(),
        (Lang::EnUs, true) => "Action saved (confirmation before running enabled).".to_owned(),
        (Lang::EnUs, false) => "Action saved.".to_owned(),
    }
}
pub fn delete_title(name: &str) -> String {
    match lang() {
        Lang::Fr => format!("Supprimer l'action « {name} » ?"),
        Lang::EnUs => format!("Delete action “{name}”?"),
    }
}
pub fn choose_row() -> &'static str {
    t("Choisissez d'abord une ligne.", "Choose a row first.")
}
/// 7.1.5 : « Par défaut » sur une action : rien à rétablir.
pub fn no_default() -> &'static str {
    t(
        "Une action n'a pas de raccourci par défaut : utilisez « Effacer » pour retirer le sien.",
        "An action has no default shortcut: use “Clear” to remove it.",
    )
}
pub fn palette_keeps_one() -> &'static str {
    t(
        "La palette de commandes garde toujours un raccourci : choisissez-en un autre au lieu de l'effacer.",
        "The command palette always keeps a shortcut: choose another one instead of clearing it.",
    )
}
pub fn reset_title() -> &'static str {
    t("Rétablir tous les raccourcis ?", "Reset all shortcuts?")
}
pub fn reset_text() -> &'static str {
    t(
        "Tous les raccourcis des commandes reprennent leur valeur par défaut. Ceux de vos actions sont gardés.",
        "All command shortcuts return to their default values. Those of your actions are kept.",
    )
}
pub fn reset_button() -> &'static str {
    t("Rétablir", "Reset")
}
pub fn reset_done() -> &'static str {
    t("Raccourcis par défaut rétablis.", "Default shortcuts restored.")
}
pub fn shortcut_cleared() -> &'static str {
    t("Raccourci effacé.", "Shortcut cleared.")
}
pub fn assigned_with_warning(combo: &str) -> String {
    match lang() {
        Lang::Fr => format!("{combo} assigné (avec avertissement)."),
        Lang::EnUs => format!("{combo} assigned (with warning)."),
    }
}
pub fn assigned(combo: &str) -> String {
    match lang() {
        Lang::Fr => format!("{combo} assigné."),
        Lang::EnUs => format!("{combo} assigned."),
    }
}

/// V7 : défaut d'une commande non appliqué (combinaison déjà assignée par
/// l'utilisateur).
pub fn shortcut_default_skipped(cmd: &str, combo: &str, who: &str) -> String {
    match lang() {
        Lang::Fr => {
            format!("Raccourci par défaut {combo} non attribué à « {cmd} » : déjà utilisé par {who}.")
        }
        Lang::EnUs => format!("Default shortcut {combo} not given to “{cmd}”: already used by {who}."),
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use sshclient_core::display::{set_thread_override, Lang, LangPref, Prefs};

    /// Langue anglaise sur le fil du test (jamais `set_current` : global).
    pub(crate) fn english<R>(f: impl FnOnce() -> R) -> R {
        set_thread_override(Some(Prefs { lang: LangPref::EnUs, ..Prefs::default() }.resolve(Lang::EnUs)));
        let r = f();
        set_thread_override(None);
        r
    }

    #[test]
    fn english_and_french_texts() {
        use super::*;
        english(|| {
            assert_eq!(action_named("a"), "action “a”");
            assert_eq!(confirm_title("x"), "Run “x”?");
            assert_eq!(canceled(1), "1 action canceled.");
            assert_eq!(canceled(3), "3 actions canceled.");
            assert_eq!(saved(true), "Action saved (confirmation before running enabled).");
            assert_eq!(reassign(), "Reassign");
            assert_eq!(combo_refused("F1", "why"), "F1 refused: why");
        });
        assert_eq!(action_named("a"), "action « a »");
        // 7.1.4 : accord exact, 0 au singulier en français (avant : « action(s) annulée(s) »).
        assert_eq!(canceled(0), "0 action annulée.");
        assert_eq!(canceled(3), "3 actions annulées.");
        assert_eq!(saved(false), "Action enregistrée.");
        assert_eq!(stored_combo_label("pas une combinaison"), "pas une combinaison");
    }

    /// 7.1.2 (audit Rc-2) : arguments locaux numérotés et délimités : vide, blancs
    /// finaux et argument contenant un saut de ligne (déjà révélé) se distinguent.
    #[test]
    fn v712_confirm_local_numbered() {
        use super::*;
        use sshclient_core::sanitize::PREVIEW_LINE_START as M;
        let args = vec![String::new(), "x y ".to_owned(), "a<U+000A>b".to_owned()];
        let want = format!("{M}prog.exe\n{M}1. «  »\n{M}2. « x y  »\n{M}3. « a<U+000A>b »");
        assert_eq!(confirm_local("prog.exe", &args), want);
        english(|| assert_eq!(confirm_local("p", &["z".to_owned()]), format!("{M}p\n{M}1. “z”")));
    }
}
