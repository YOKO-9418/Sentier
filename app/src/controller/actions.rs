//! Actions en un clic et raccourcis clavier personnalisables (V2-F3).
//!
//! - Actions toujours silencieuses : résumé dans la barre d'état, détails
//!   nettoyés (≤ 4 Kio) sur clic du message. Confirmation si demandée.
//! - Distante : connexion partagée de la session si ouverte, sinon
//!   connexion à usage unique (authentification complète) fermée ensuite.
//! - Raccourcis : fenêtre seulement, ignorés si verrouillé ou si une fenêtre
//!   modale est ouverte. 7.1.5 : tous modifiables (portées et conflits :
//!   `core::shortcuts`), dans la fenêtre « Raccourcis » ou la page des Réglages.

use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use sshclient_core::actions::{
    clean_output, run_local, split_arguments, summary, Action, ActionKind, Actions,
};
use sshclient_core::keyboards::by_layout;
use sshclient_core::limits::MAX_ACTION_OUTPUT_BYTES;
use sshclient_core::shortcuts::{
    classify, recheck, Bindings, Combo, Command, Conflict, KeyPress, Owner, Scope,
};
use sshclient_core::ssh::Connection;
use tokio_util::sync::CancellationToken;

use super::dialogs::DialogSpec;
use super::{post, App};
use crate::i18n::actions as tx;
use crate::i18n::actions::{combo_label, stored_combo_label};
use crate::i18n::common;
use crate::slint_keys::key_press;
use crate::ui::{ActionButton, ActionItem, ShortcutRow};

/// État des actions et raccourcis (thread UI).
#[derive(Default)]
pub struct ActionsState {
    pub actions: Actions,
    pub bindings: Bindings,
    /// Action en cours d'édition (`None` : nouvelle).
    pub editing: Option<u64>,
    /// Exécutions en cours (annulables) ; une exécution finie a son jeton annulé.
    pub running: Vec<CancellationToken>,
    /// Détails de la dernière action (affichés au clic sur la barre d'état).
    pub details: Option<(String, String)>,
    /// Lignes de la fenêtre « Raccourcis » et ligne en capture.
    pub rows: Vec<Owner>,
    pub capturing: Option<usize>,
    /// V3 D : raccourci du formulaire d'action (appliqué à l'enregistrement).
    pub form_combo: Option<Combo>,
    /// V3 D : propriétaires dont le raccourci sera retiré à l'enregistrement
    /// (« Réaffecter » choisi pendant la capture dans le formulaire).
    pub form_reassign: Vec<Owner>,
    pub form_capturing: bool,
    /// 7.1.5 : sens d'une touche selon le clavier (`None` : Windows ; bancs : simulé).
    pub key_of: Option<fn(char) -> Option<char>>,
    /// Enregistrements demandés, et dernier écrit (`in_order`).
    save_seq: u64,
    pub(super) saved: Arc<Mutex<u64>>,
    /// Enregistrement dont l'empreinte de `actions.json` est la référence.
    fp_seq: u64,
}

/// Exécute l'enregistrement n° `seq`, un seul à la fois. `None` : un plus récent est
/// déjà écrit (les tâches bloquantes peuvent finir dans le désordre).
fn in_order<T>(saved: &Mutex<u64>, seq: u64, work: impl FnOnce() -> T) -> Option<T> {
    let mut last = saved.lock().unwrap_or_else(PoisonError::into_inner);
    (seq > *last).then(|| {
        *last = seq;
        work()
    })
}

impl ActionsState {
    /// Toutes les assignations (commandes internes puis actions).
    pub fn assigned(&self) -> Vec<(Owner, Combo)> {
        let mut v: Vec<(Owner, Combo)> =
            self.bindings.map.iter().map(|(c, k)| (Owner::Command(*c), *k)).collect();
        for a in &self.actions.list {
            if let Ok(c) = Combo::parse(&a.raccourci) {
                v.push((Owner::Action(a.id), c));
            }
        }
        v
    }

    pub fn owner_name(&self, o: Owner) -> String {
        match o {
            Owner::Command(c) => c.label().to_owned(),
            Owner::Action(id) => self
                .actions
                .get(id)
                .map(|a| tx::action_named(&a.nom))
                .unwrap_or_else(|| tx::action_word().into()),
        }
    }

    /// Revérification au chargement : conflits bloquants vidés (messages).
    pub fn recheck_all(&mut self) -> Vec<String> {
        let mut msgs = Vec::new();
        // V7 : un raccourci venu du DÉFAUT (clé absente) s'efface devant une
        // assignation de l'utilisateur : jamais l'inverse.
        let defaulted: Vec<Command> = self.bindings.defaulted.iter().copied().collect();
        for cmd in defaulted {
            let Some(combo) = self.bindings.map.get(&cmd).copied() else { continue };
            // 7.1.5 : seulement si les portées se gênent (F5 sert à la vue Fichiers
            // ET aux statuts) ; la palette garde toujours le sien (`recheck`).
            let me = Owner::Command(cmd);
            if cmd == Command::Palette {
                continue;
            }
            let taken = self.assigned().into_iter().find(|(o, c)| {
                *c == combo
                    && me.excludes(*o)
                    && match o {
                        Owner::Command(x) => *x != cmd && !self.bindings.defaulted.contains(x),
                        Owner::Action(_) => true,
                    }
            });
            if let Some((o, _)) = taken {
                let who = self.owner_name(o);
                self.bindings.map.remove(&cmd);
                self.bindings.defaulted.remove(&cmd);
                msgs.push(tx::shortcut_default_skipped(cmd.label(), &combo.display_label(), &who));
            }
        }
        let mut assigned = self.assigned();
        let cleared = recheck(&mut assigned);
        for (o, why) in cleared {
            let name = self.owner_name(o);
            self.set_combo(o, None);
            msgs.push(tx::shortcut_removed(&name, &why));
        }
        msgs
    }

    /// 7.1.5 : la palette ne peut pas être vidée (sortie du mode épuré) : ignoré.
    pub fn set_combo(&mut self, o: Owner, c: Option<Combo>) {
        match o {
            Owner::Command(Command::Palette) if c.is_none() => {}
            Owner::Command(cmd) => {
                // V7 : choix explicite : ce n'est plus un défaut.
                self.bindings.defaulted.remove(&cmd);
                match c {
                    Some(c) => {
                        self.bindings.map.insert(cmd, c);
                    }
                    None => {
                        self.bindings.map.remove(&cmd);
                    }
                }
            }
            Owner::Action(id) => {
                if let Some(a) = self.actions.list.iter_mut().find(|a| a.id == id) {
                    a.raccourci = c.map(|c| c.to_string()).unwrap_or_default();
                }
            }
        }
    }

    pub fn combo_of(&self, o: Owner) -> Option<Combo> {
        self.assigned().into_iter().find(|(x, _)| *x == o).map(|(_, c)| c)
    }

    /// `combo` à `owner`, reprise d'un coup à tous les propriétaires `taken`.
    fn reassign(&mut self, owner: Owner, combo: Combo, taken: Vec<Owner>) {
        for o in taken {
            self.set_combo(o, None);
        }
        self.set_combo(owner, Some(combo));
    }

    /// V3 D : propriétaire du formulaire (action éditée, ou nouvelle : id 0,
    /// jamais attribué).
    pub fn form_owner(&self) -> Owner {
        Owner::Action(self.editing.unwrap_or(0))
    }

    /// V3 D : conflits d'une combinaison capturée dans le formulaire d'action
    /// (mêmes règles 1 à 4 que la fenêtre « Raccourcis »), en tenant compte
    /// des réaffectations déjà acceptées dans ce formulaire.
    pub fn form_conflicts(&self, combo: &Combo, os_free: Option<bool>) -> Vec<Conflict> {
        let assigned: Vec<(Owner, Combo)> =
            self.assigned().into_iter().filter(|(o, _)| !self.form_reassign.contains(o)).collect();
        classify(combo, &assigned, self.form_owner(), os_free)
    }

    /// Combinaison acceptée dans le formulaire ; `taken` : propriétaires à qui la
    /// reprendre. Ceux d'une combinaison précédente, abandonnée, gardent la leur.
    fn accept_form_combo(&mut self, combo: Combo, taken: Vec<Owner>) {
        let holders: Vec<Owner> =
            self.assigned().into_iter().filter(|(_, c)| *c == combo).map(|(o, _)| o).collect();
        self.form_reassign.retain(|o| holders.contains(o));
        self.form_reassign.extend(taken);
        self.form_combo = Some(combo);
    }

    /// V3 D : enregistrement du formulaire : raccourci de l'action `id` et
    /// retrait des réaffectations acceptées.
    pub fn apply_form_shortcut(&mut self, id: u64) {
        let me = Owner::Action(id);
        for o in std::mem::take(&mut self.form_reassign) {
            if o != me {
                self.set_combo(o, None);
            }
        }
        self.set_combo(me, self.form_combo);
    }

    /// 7.1.5 : premier raccourci assigné parmi `commands` (texte affiché).
    pub fn first_label(&self, commands: &[Command]) -> String {
        commands.iter().find_map(|c| self.bindings.map.get(c)).map(combo_label).unwrap_or_default()
    }

    /// Commande générale ou action assignée à `combo` (portée `Global`).
    fn global_owner(&self, combo: &Combo) -> Option<Owner> {
        self.assigned().into_iter().find(|(o, c)| c == combo && o.scope() == Scope::Global).map(|(o, _)| o)
    }
}

impl App {
    fn actions_path(&self) -> std::path::PathBuf {
        self.ctx.data_dir.join(crate::datafiles::ACTIONS)
    }

    fn bindings_path(&self) -> std::path::PathBuf {
        self.ctx.data_dir.join(crate::datafiles::SHORTCUTS)
    }

    /// Enregistre `actions.json` et `raccourcis.json` (tâche bloquante, écriture atomique).
    /// L'empreinte SHA-256 des octets écrits devient la référence (V3 B6), même si
    /// `raccourcis.json` échoue ensuite ; jamais celle d'un enregistrement dépassé.
    fn save_actions_and_bindings(self: &Rc<Self>) {
        let (a, b, seq, saved) = {
            let mut st = self.st.borrow_mut();
            let act = &mut st.act;
            act.save_seq = act.save_seq.saturating_add(1);
            (act.actions.to_json(), act.bindings.to_json(), act.save_seq, act.saved.clone())
        };
        let (pa, pb) = (self.actions_path(), self.bindings_path());
        let ctx = self.ctx.clone();
        self.blocking(
            move || {
                in_order(&saved, seq, || {
                    sshclient_core::appfile::write_atomic(&pa, &a, ctx.replacer.as_ref())?;
                    let fp = sshclient_core::actions::fingerprint(&a);
                    Ok::<_, std::io::Error>((
                        fp,
                        sshclient_core::appfile::write_atomic(&pb, &b, ctx.replacer.as_ref()),
                    ))
                })
            },
            move |app, r| {
                let error = match r {
                    None => None,
                    Some(Err(e)) => Some(e),
                    Some(Ok((fp, shortcuts))) => {
                        let newest = {
                            let act = &mut app.st.borrow_mut().act;
                            let newest = seq > act.fp_seq;
                            act.fp_seq = act.fp_seq.max(seq);
                            newest
                        };
                        if newest {
                            app.set_actions_fingerprint(Some(fp));
                        }
                        shortcuts.err()
                    }
                };
                if let Some(e) = error {
                    app.status(tx::not_saved(&e.to_string()), true);
                }
            },
        );
    }

    /// Démarrage : fichier modifié hors de l'application → réécrit tout de
    /// suite (confirmations forcées rendues durables) ; son empreinte devient
    /// la nouvelle référence (l'avertissement n'est montré qu'une fois).
    pub fn apply_actions_integrity(self: &Rc<Self>, i: &sshclient_core::actions::Integrity) {
        if i.modified {
            self.save_actions_and_bindings();
        }
    }

    /// Nouvelle empreinte de référence de `actions.json`, enregistrée dans
    /// `settings.json` (minuteur monocoup existant des réglages).
    pub fn set_actions_fingerprint(self: &Rc<Self>, fp: Option<String>) {
        let fp = fp.unwrap_or_default();
        let changed = {
            let mut st = self.st.borrow_mut();
            let changed = st.settings.actions_sha256 != fp;
            st.settings.actions_sha256 = fp;
            changed
        };
        if changed {
            self.settings_changed();
        }
    }

    /// Barre d'actions rapides.
    pub fn refresh_action_bar(self: &Rc<Self>) {
        let st = self.st.borrow();
        let buttons: Vec<ActionButton> = st
            .act
            .actions
            .list
            .iter()
            .map(|a| {
                let session_ok =
                    a.kind == ActionKind::Local || st.sessions.iter().any(|s| s.alias == a.session);
                let mut tip = match a.kind {
                    ActionKind::Remote => tx::tip_remote(&a.session),
                    ActionKind::Local => tx::tip_local().to_owned(),
                };
                if !a.raccourci.is_empty() {
                    tip.push_str(&tx::tip_shortcut(&stored_combo_label(&a.raccourci)));
                }
                if !session_ok {
                    tip.push_str(tx::tip_session_missing());
                }
                ActionButton {
                    id: i32::try_from(a.id).unwrap_or(0),
                    name: a.nom.as_str().into(),
                    tip: tip.into(),
                    enabled: session_ok,
                }
            })
            .collect();
        drop(st);
        self.ui.set_action_buttons(ModelRc::new(VecModel::from(buttons)));
        self.refresh_key_hints();
    }

    // ----- Exécution -----

    /// Lance l'action `id` (bouton, raccourci).
    pub fn action_run(self: &Rc<Self>, id: i32) {
        let Some(a) = u64::try_from(id).ok().and_then(|id| self.st.borrow().act.actions.get(id).cloned())
        else {
            return;
        };
        self.run_action_value(a);
    }

    /// Exécute une action (enregistrée ou en test), avec confirmation si demandée.
    pub fn run_action_value(self: &Rc<Self>, a: Action) {
        if !self.can_run_background() {
            return;
        }
        if a.kind == ActionKind::Remote && !self.st.borrow().sessions.iter().any(|s| s.alias == a.session) {
            self.status(tx::session_missing(&a.nom, &a.session), true);
            return;
        }
        if a.confirmer {
            // 7.1.2 (audit Rb-2, Rc-2) : ce qui sera exécuté, sans rien de caché
            // (caractères invisibles montrés, début et fin des lignes longues,
            // dernières lignes d'une commande longue, arguments numérotés).
            use sshclient_core::sanitize::{command_preview, reveal_line};
            let what = match a.kind {
                ActionKind::Remote => {
                    tx::confirm_remote(&reveal_line(&a.session), &command_preview(&a.commande))
                }
                ActionKind::Local => tx::confirm_local(
                    &reveal_line(&a.commande),
                    &a.arguments.iter().map(|x| reveal_line(x)).collect::<Vec<_>>(),
                ),
            };
            let spec = DialogSpec {
                title: tx::confirm_title(&reveal_line(&a.nom)),
                detail: what,
                buttons: vec![tx::run().into(), common::cancel().into()],
                ..DialogSpec::default()
            };
            self.dialog(spec, move |app, r| {
                if r.button == 0 {
                    app.execute_action(a);
                }
            });
        } else {
            self.execute_action(a);
        }
    }

    fn execute_action(self: &Rc<Self>, a: Action) {
        let cancel = CancellationToken::new();
        // Annule le jeton à la fin de l'exécution, ou si elle n'a jamais lieu
        // (connexion refusée) : le compteur de la barre d'état redescend toujours.
        let ended = cancel.clone().drop_guard();
        {
            let running = &mut self.st.borrow_mut().act.running;
            running.retain(|c| !c.is_cancelled());
            running.push(cancel.clone());
        }
        self.status_segments_refresh();
        self.status(tx::running(&a.nom), false);
        let timeout = Duration::from_secs(u64::from(a.delai_s));
        match a.kind {
            ActionKind::Local => {
                let (name, exe, args) = (a.nom.clone(), a.commande.clone(), a.arguments.clone());
                self.ctx.rt.spawn(async move {
                    let r = run_local(&exe, &args, timeout, &cancel).await;
                    drop(ended);
                    post(move |app| match r {
                        Ok(code) => app.action_done(&name, "-", Ok((code, String::new(), false))),
                        Err(e) => app.action_done(&name, "-", Err(e)),
                    });
                });
            }
            ActionKind::Remote => {
                let target = a.session.clone();
                let run = move |app: &Rc<App>, conn: Arc<Connection>, oneshot: Option<u64>| {
                    let (name, alias, cmd) = (a.nom.clone(), a.session.clone(), a.commande.clone());
                    app.ctx.rt.spawn(async move {
                        let r = conn.exec(&cmd, timeout, &cancel, MAX_ACTION_OUTPUT_BYTES).await;
                        drop(ended);
                        post(move |app| {
                            let r = r
                                .map(|o| (o.exit.map(i64::from), clean_output(&o.output), o.truncated))
                                .map_err(|e| e.to_string());
                            app.action_done(&name, &alias, r);
                            if let Some(id) = oneshot {
                                // Connexion à usage unique : fermée si aucun onglet ne l'utilise.
                                app.release_conn_if_unused(id);
                            }
                        });
                    });
                };
                match self.live_conn(&target) {
                    Some((_, conn)) => run(self, conn, None),
                    None => {
                        let id_cell = Rc::new(std::cell::Cell::new(0u64));
                        let cell = Rc::clone(&id_cell);
                        let id = self.connect_background(
                            &target,
                            Box::new(move |app, conn| run(app, conn, Some(cell.get()))),
                        );
                        id_cell.set(id);
                    }
                }
            }
        }
    }

    fn action_done(self: &Rc<Self>, name: &str, alias: &str, r: Result<(Option<i64>, String, bool), String>) {
        self.st.borrow_mut().act.running.retain(|c| !c.is_cancelled());
        self.status_segments_refresh();
        match r {
            Ok((code, details, truncated)) => {
                let s = summary(name, code, &details, truncated);
                let failed = code != Some(0);
                self.status(s, failed);
                self.journal(
                    "action",
                    alias,
                    &format!("{name} : code {}", code.map_or("?".into(), |c| c.to_string())),
                );
                if !details.is_empty() {
                    self.st.borrow_mut().act.details = Some((tx::output_of(name), details));
                }
            }
            Err(e) => {
                self.status(tx::action_error(name, &e), true);
                self.journal("action", alias, &format!("{name} : échec"));
            }
        }
    }

    /// Clic sur la barre d'état : détails de la dernière action.
    pub fn status_clicked(self: &Rc<Self>) {
        let d = self.st.borrow().act.details.clone();
        if let Some((title, detail)) = d {
            let spec =
                DialogSpec { title, detail, buttons: vec![common::close().into()], ..DialogSpec::default() };
            self.dialog(spec, |_, _| {});
        }
    }

    pub fn actions_cancel_all(self: &Rc<Self>) {
        let list = std::mem::take(&mut self.st.borrow_mut().act.running);
        let n = list.len();
        for c in list {
            c.cancel();
        }
        self.status(tx::canceled(n), false);
        self.status_segments_refresh();
    }

    // ----- Fenêtre « Actions » -----

    pub(crate) fn refresh_actions_window(&self) {
        let st = self.st.borrow();
        let items: Vec<ActionItem> = st
            .act
            .actions
            .list
            .iter()
            .map(|a| ActionItem {
                id: i32::try_from(a.id).unwrap_or(0),
                name: a.nom.as_str().into(),
                detail: match a.kind {
                    ActionKind::Remote => tx::item_remote(&a.session).into(),
                    ActionKind::Local => tx::item_local().into(),
                },
            })
            .collect();
        self.ui.set_actions_items(ModelRc::new(VecModel::from(items)));
    }

    fn load_action_form(&self, a: Option<&Action>) {
        let d = Action::default();
        let a = a.unwrap_or(&d);
        let ui = &self.ui;
        ui.set_af_name(a.nom.as_str().into());
        ui.set_af_kind(if a.kind == ActionKind::Local { 1 } else { 0 });
        ui.set_af_session(a.session.as_str().into());
        ui.set_af_command(a.commande.as_str().into());
        ui.set_af_args(a.arguments.join("\n").into());
        ui.set_af_delay(i32::try_from(a.delai_s).unwrap_or(60));
        ui.set_af_confirm(a.confirmer);
        ui.set_af_shortcut(stored_combo_label(&a.raccourci).into());
        ui.set_af_error(SharedString::default());
        ui.set_af_editing(a.id != 0);
        ui.set_af_capturing(false);
        let mut st = self.st.borrow_mut();
        st.act.form_combo = Combo::parse(&a.raccourci).ok();
        st.act.form_reassign.clear();
        st.act.form_capturing = false;
    }

    fn show_form_combo(&self) {
        let c = self.st.borrow().act.form_combo.map(|c| combo_label(&c)).unwrap_or_default();
        self.ui.set_af_shortcut(c.into());
    }

    /// V3 D : capture dans le formulaire d'action.
    pub fn action_form_start_capture(self: &Rc<Self>) {
        self.st.borrow_mut().act.form_capturing = true;
        self.ui.set_af_capturing(true);
        self.ui.set_af_error(SharedString::default());
    }

    pub fn action_form_cancel_capture(self: &Rc<Self>) {
        self.st.borrow_mut().act.form_capturing = false;
        self.ui.set_af_capturing(false);
    }

    pub fn action_form_clear_shortcut(self: &Rc<Self>) {
        self.action_form_cancel_capture();
        {
            let act = &mut self.st.borrow_mut().act;
            act.form_combo = None;
            act.form_reassign.clear();
        }
        self.show_form_combo();
        self.ui.set_af_error(tx::form_shortcut_cleared().into());
    }

    /// Touche pressée pendant la capture du formulaire : règles 1 à 4.
    pub fn action_form_key(self: &Rc<Self>, text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) {
        if !self.st.borrow().act.form_capturing {
            return;
        }
        let Some(combo) = self.captured_combo(&key_press(text, ctrl, alt, shift, win)) else { return };
        self.action_form_cancel_capture();
        let probe = sshclient_platform::hotkey::probe(&combo);
        let conflicts = self.st.borrow().act.form_conflicts(&combo, probe);
        self.form_assign_with_conflicts(combo, conflicts, Vec::new());
    }

    /// `taken` : réaffectations déjà acceptées ; sans effet avant la dernière réponse.
    fn form_assign_with_conflicts(
        self: &Rc<Self>,
        combo: Combo,
        conflicts: Vec<Conflict>,
        mut taken: Vec<Owner>,
    ) {
        let explain = |c: &Conflict| {
            let st = self.st.borrow();
            c.explain(|o| st.act.owner_name(o))
        };
        let label = combo_label(&combo);
        if let Some(c) = conflicts.iter().find(|c| c.is_refusal()) {
            self.ui.set_af_error(tx::combo_refused(&label, &explain(c)).into());
            return;
        }
        if let Some(Conflict::Assigned(other)) =
            conflicts.iter().find(|c| matches!(c, Conflict::Assigned(_))).cloned()
        {
            // 7.1.5 : une question par propriétaire (Ctrl+A : console et Fichiers).
            let rest: Vec<Conflict> =
                conflicts.into_iter().filter(|c| *c != Conflict::Assigned(other)).collect();
            let spec = DialogSpec {
                title: tx::combo_in_use(&label),
                text: tx::removed_on_save(&explain(&Conflict::Assigned(other))),
                buttons: vec![tx::reassign().into(), common::cancel().into()],
                ..DialogSpec::default()
            };
            self.dialog(spec, move |app, r| {
                if r.button == 0 {
                    taken.push(other);
                    app.form_assign_with_conflicts(combo, rest, taken);
                }
            });
            return;
        }
        if !conflicts.is_empty() {
            let text: Vec<String> = conflicts.iter().map(&explain).collect();
            let spec = DialogSpec {
                title: tx::warning_for(&label),
                text: text.join("\n"),
                buttons: vec![tx::use_anyway().into(), common::cancel().into()],
                ..DialogSpec::default()
            };
            self.dialog(spec, move |app, r| {
                if r.button == 0 {
                    app.st.borrow_mut().act.accept_form_combo(combo, taken);
                    app.show_form_combo();
                }
            });
            return;
        }
        self.st.borrow_mut().act.accept_form_combo(combo, taken);
        self.show_form_combo();
        self.ui.set_af_error(SharedString::default());
    }

    pub fn actions_open(self: &Rc<Self>, edit: Option<u64>) {
        self.panel_prepare(super::panel::Panel::Actions);
        self.refresh_actions_window();
        let a = edit.and_then(|id| self.st.borrow().act.actions.get(id).cloned());
        let sel = a
            .as_ref()
            .and_then(|a| self.st.borrow().act.actions.list.iter().position(|x| x.id == a.id))
            .and_then(|i| i32::try_from(i).ok())
            .unwrap_or(-1);
        self.ui.set_actions_selected(sel);
        // Nouvelle action distante : session sélectionnée proposée.
        let mut fresh = Action::default();
        if let Some(s) = self.session_at(self.ui.get_selected_session()) {
            fresh.session = s.alias;
        }
        self.load_action_form(Some(a.as_ref().unwrap_or(&fresh)));
        self.st.borrow_mut().act.editing = a.map(|a| a.id);
        self.ui.set_actions_visible(true);
    }

    pub fn actions_select(self: &Rc<Self>, i: i32) {
        let a = usize::try_from(i).ok().and_then(|i| self.st.borrow().act.actions.list.get(i).cloned());
        if let Some(a) = a {
            self.ui.set_actions_selected(i);
            self.load_action_form(Some(&a));
            self.st.borrow_mut().act.editing = Some(a.id);
        }
    }

    pub fn actions_new(self: &Rc<Self>) {
        self.ui.set_actions_selected(-1);
        self.load_action_form(None);
        self.st.borrow_mut().act.editing = None;
    }

    fn action_from_form(&self) -> Action {
        let ui = &self.ui;
        let kind = if ui.get_af_kind() == 1 { ActionKind::Local } else { ActionKind::Remote };
        let editing = self.st.borrow().act.editing;
        // V3 D : raccourci capturé dans le formulaire.
        let raccourci = self.st.borrow().act.form_combo.map(|c| c.to_string());
        Action {
            id: editing.unwrap_or(0),
            nom: ui.get_af_name().to_string(),
            kind,
            session: if kind == ActionKind::Remote { ui.get_af_session().to_string() } else { String::new() },
            commande: ui.get_af_command().to_string(),
            arguments: if kind == ActionKind::Local {
                split_arguments(&ui.get_af_args())
            } else {
                Vec::new()
            },
            delai_s: u32::try_from(ui.get_af_delay()).unwrap_or(60),
            confirmer: ui.get_af_confirm(),
            raccourci: raccourci.unwrap_or_default(),
        }
    }

    pub fn actions_save(self: &Rc<Self>) {
        let a = self.action_from_form();
        let r = self.st.borrow_mut().act.actions.upsert(&a);
        match r {
            Ok(id) => {
                {
                    let mut st = self.st.borrow_mut();
                    st.act.editing = Some(id);
                    st.act.apply_form_shortcut(id);
                }
                self.save_actions_and_bindings();
                self.refresh_actions_window();
                self.refresh_action_bar();
                let saved = self.st.borrow().act.actions.get(id).cloned();
                self.load_action_form(saved.as_ref());
                let pos = self.st.borrow().act.actions.list.iter().position(|x| x.id == id);
                self.ui.set_actions_selected(pos.and_then(|p| i32::try_from(p).ok()).unwrap_or(-1));
                self.status(tx::saved(a.id == 0), false);
            }
            Err(e) => self.ui.set_af_error(e.into()),
        }
    }

    pub fn actions_test(self: &Rc<Self>) {
        match sshclient_core::actions::validate(&self.action_from_form()) {
            Ok(a) => self.run_action_value(a),
            Err(e) => self.ui.set_af_error(e.into()),
        }
    }

    pub fn actions_delete(self: &Rc<Self>) {
        // Copie d'abord : un emprunt tenu par l'en-tête du `if let` durerait tout le bloc.
        let editing = self.st.borrow().act.editing;
        if let Some(id) = editing {
            if let Ok(i) = i32::try_from(id) {
                self.action_remove(i);
            }
        }
    }

    pub fn action_remove(self: &Rc<Self>, id: i32) {
        let Some(a) = u64::try_from(id).ok().and_then(|id| self.st.borrow().act.actions.get(id).cloned())
        else {
            return;
        };
        let spec = DialogSpec {
            title: tx::delete_title(&a.nom),
            danger: true,
            buttons: vec![common::delete().into(), common::cancel().into()],
            ..DialogSpec::default()
        };
        self.dialog(spec, move |app, r| {
            if r.button != 0 {
                return;
            }
            app.st.borrow_mut().act.actions.remove(a.id);
            app.save_actions_and_bindings();
            app.refresh_action_bar();
            app.refresh_actions_window();
            app.actions_new();
        });
    }

    pub fn action_duplicate(self: &Rc<Self>, id: i32) {
        let r = u64::try_from(id)
            .map_err(|e| e.to_string())
            .and_then(|id| self.st.borrow_mut().act.actions.duplicate(id));
        match r {
            Ok(_) => {
                self.save_actions_and_bindings();
                self.refresh_action_bar();
                self.refresh_actions_window();
            }
            Err(e) => self.status(e, true),
        }
    }

    pub fn actions_close(self: &Rc<Self>) {
        self.action_form_cancel_capture();
        self.ui.set_actions_visible(false);
    }

    // ----- Raccourcis -----

    /// 7.1.5 : raccourcis affichés par les boutons et la barre de touches.
    fn refresh_key_hints(&self) {
        let st = self.st.borrow();
        let k = self.ui.global::<crate::ui::KeyHints>();
        let label = |c: &[Command]| SharedString::from(st.act.first_label(c));
        k.set_side_by_side(label(&[Command::SideBySide]));
        k.set_files_rename(label(&[Command::FilesRename]));
        k.set_files_copy(label(&[Command::FilesCopy]));
        k.set_files_move(label(&[Command::FilesMove]));
        k.set_files_mkdir(label(&[Command::FilesMkdir]));
        k.set_files_delete(label(&[Command::FilesDelete, Command::FilesDelete2]));
        k.set_files_props(label(&[Command::FilesProps]));
        k.set_files_hidden(label(&[Command::FilesHidden]));
        k.set_files_refresh(label(&[Command::FilesRefresh]));
    }

    fn refresh_shortcuts_window(&self) {
        let (rows, owners) = {
            let st = self.st.borrow();
            let mut owners: Vec<Owner> = Command::ALL.iter().map(|c| Owner::Command(*c)).collect();
            owners.extend(st.act.actions.list.iter().map(|a| Owner::Action(a.id)));
            let rows: Vec<ShortcutRow> = owners
                .iter()
                .map(|o| ShortcutRow {
                    label: st.act.owner_name(*o).into(),
                    combo: st.act.combo_of(*o).map(|c| combo_label(&c)).unwrap_or_default().into(),
                })
                .collect();
            (rows, owners)
        };
        self.st.borrow_mut().act.rows = owners;
        self.ui.set_shortcuts_rows(ModelRc::new(VecModel::from(rows)));
        let sel = self.ui.get_shortcuts_selected();
        self.update_capture_combo(sel);
    }

    fn update_capture_combo(&self, sel: i32) {
        let st = self.st.borrow();
        let combo = usize::try_from(sel)
            .ok()
            .and_then(|i| st.act.rows.get(i))
            .and_then(|o| st.act.combo_of(*o))
            .map(|c| combo_label(&c))
            .unwrap_or_default();
        self.ui.set_shortcuts_combo(combo.into());
    }

    pub fn shortcuts_open(self: &Rc<Self>) {
        self.shortcuts_fill();
        self.ui.set_shortcuts_visible(true);
    }

    fn shortcuts_fill(self: &Rc<Self>) {
        self.shortcuts_cancel_capture();
        self.ui.set_shortcuts_message(SharedString::default());
        self.ui.set_shortcuts_selected(0);
        self.refresh_shortcuts_window();
    }

    /// 7.1.5 : page « Raccourcis » des Réglages construite (même contenu et mêmes
    /// fonctions que la fenêtre « Raccourcis »).
    pub fn shortcuts_page_open(self: &Rc<Self>) {
        if self.ui.get_prefs_visible() && self.can_run_background() {
            self.shortcuts_fill();
        }
    }

    /// Page quittée ou Réglages fermés : capture arrêtée, lignes vidées.
    pub(super) fn shortcuts_page_leave(&self) {
        if !self.ui.get_shortcuts_visible() {
            self.shortcuts_lock();
        }
    }

    /// Déverrouillage : la fenêtre « Raccourcis » restée ouverte est remplie à neuf (la
    /// page des Réglages l'est à sa reconstruction).
    pub(super) fn shortcuts_unlock(self: &Rc<Self>) {
        if self.ui.get_shortcuts_visible() {
            self.shortcuts_fill();
        }
    }

    /// Verrouillage : capture arrêtée, lignes vidées (audit S-2).
    pub(super) fn shortcuts_lock(&self) {
        self.ui.set_shortcuts_capturing(false);
        self.ui.set_shortcuts_message(SharedString::default());
        self.ui.set_shortcuts_rows(ModelRc::default());
        let mut st = self.st.borrow_mut();
        st.act.capturing = None;
        st.act.rows.clear();
    }

    pub fn shortcuts_select(self: &Rc<Self>, i: i32) {
        self.shortcuts_cancel_capture();
        self.ui.set_shortcuts_selected(i);
        self.update_capture_combo(i);
        // V7 : remarque propre à la commande (ex. plein écran : touche consommée).
        let note = usize::try_from(i)
            .ok()
            .and_then(|r| self.st.borrow().act.rows.get(r).copied())
            .and_then(|o| match o {
                Owner::Command(c) => c.note(),
                Owner::Action(_) => None,
            })
            .unwrap_or_default();
        self.ui.set_shortcuts_message(note.into());
    }

    pub fn shortcuts_start(self: &Rc<Self>) {
        let sel = usize::try_from(self.ui.get_shortcuts_selected()).ok();
        let Some(i) = sel.filter(|i| *i < self.st.borrow().act.rows.len()) else {
            self.ui.set_shortcuts_message(tx::choose_row().into());
            return;
        };
        self.st.borrow_mut().act.capturing = Some(i);
        self.ui.set_shortcuts_capturing(true);
        self.ui.set_shortcuts_message(SharedString::default());
    }

    pub fn shortcuts_cancel_capture(self: &Rc<Self>) {
        self.st.borrow_mut().act.capturing = None;
        self.ui.set_shortcuts_capturing(false);
    }

    pub fn shortcuts_clear(self: &Rc<Self>) {
        self.shortcuts_cancel_capture();
        let o = usize::try_from(self.ui.get_shortcuts_selected())
            .ok()
            .and_then(|i| self.st.borrow().act.rows.get(i).copied());
        match o {
            Some(Owner::Command(Command::Palette)) => {
                self.ui.set_shortcuts_message(tx::palette_keeps_one().into());
            }
            Some(o) => {
                self.st.borrow_mut().act.set_combo(o, None);
                self.shortcuts_changed(tx::shortcut_cleared());
            }
            None => {}
        }
    }

    /// 7.1.5 : raccourci par défaut de la ligne choisie (aucun par défaut : vidé) ;
    /// pris ailleurs : « Réaffecter ? », comme pour une saisie.
    pub fn shortcuts_default(self: &Rc<Self>) {
        self.shortcuts_cancel_capture();
        let o = usize::try_from(self.ui.get_shortcuts_selected())
            .ok()
            .and_then(|i| self.st.borrow().act.rows.get(i).copied());
        let default = match o {
            Some(Owner::Command(c)) => c.default_combo(),
            _ => None,
        };
        match (o, default) {
            (None, _) => self.ui.set_shortcuts_message(tx::choose_row().into()),
            (Some(Owner::Action(_)), _) => self.ui.set_shortcuts_message(tx::no_default().into()),
            (Some(_), None) => self.shortcuts_clear(),
            (Some(o), Some(combo)) => {
                let mut conflicts = classify(&combo, &self.st.borrow().act.assigned(), o, None);
                // Les partages d'origine avec la vue Fichiers (F5) : pas d'avertissement.
                conflicts.retain(Conflict::is_blocking);
                self.assign_with_conflicts(o, combo, conflicts, Vec::new());
            }
        }
    }

    /// 7.1.5 : tous les raccourcis des COMMANDES à leur valeur par défaut, après
    /// confirmation. Ceux des actions sont gardés (un défaut pris par une action
    /// n'est pas rétabli : message).
    pub fn shortcuts_reset_all(self: &Rc<Self>) {
        self.shortcuts_cancel_capture();
        let spec = DialogSpec {
            title: tx::reset_title().into(),
            text: tx::reset_text().into(),
            buttons: vec![tx::reset_button().into(), common::cancel().into()],
            ..DialogSpec::default()
        };
        self.dialog(spec, |app, r| {
            if r.button == 0 {
                let msgs = {
                    let act = &mut app.st.borrow_mut().act;
                    act.bindings = Bindings::default();
                    act.recheck_all()
                };
                let mut text = tx::reset_done().to_owned();
                for m in msgs {
                    text.push('\n');
                    text.push_str(&m);
                }
                app.shortcuts_changed(&text);
            }
        });
    }

    fn shortcuts_changed(self: &Rc<Self>, msg: &str) {
        self.save_actions_and_bindings();
        self.refresh_shortcuts_window();
        self.refresh_action_bar();
        self.ui.set_shortcuts_message(msg.into());
    }

    /// Touche pressée pendant la capture.
    pub fn shortcuts_key(self: &Rc<Self>, text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) {
        let Some(row) = self.st.borrow().act.capturing else { return };
        // Modificateur seul : on attend la touche.
        let Some(combo) = self.captured_combo(&key_press(text, ctrl, alt, shift, win)) else { return };
        self.shortcuts_cancel_capture();
        let Some(owner) = self.st.borrow().act.rows.get(row).copied() else { return };
        let probe = sshclient_platform::hotkey::probe(&combo);
        let (conflicts, assigned) = {
            let st = self.st.borrow();
            let assigned = st.act.assigned();
            (classify(&combo, &assigned, owner, probe), assigned)
        };
        drop(assigned);
        self.ui.set_shortcuts_combo(combo_label(&combo).into());
        self.assign_with_conflicts(owner, combo, conflicts, Vec::new());
    }

    /// `taken` : réaffectations déjà acceptées ; sans effet avant la dernière réponse
    /// (annuler une question suivante ne retire rien à personne).
    fn assign_with_conflicts(
        self: &Rc<Self>,
        owner: Owner,
        combo: Combo,
        conflicts: Vec<Conflict>,
        mut taken: Vec<Owner>,
    ) {
        let explain = |c: &Conflict| {
            let st = self.st.borrow();
            c.explain(|o| st.act.owner_name(o))
        };
        let label = combo_label(&combo);
        // (2) refus sans recours.
        if let Some(c) = conflicts.iter().find(|c| c.is_refusal()) {
            let m = tx::combo_refused(&label, &explain(c));
            self.update_capture_combo(self.ui.get_shortcuts_selected());
            self.ui.set_shortcuts_message(m.into());
            return;
        }
        // (1) déjà assigné : proposer « Réaffecter ».
        if let Some(Conflict::Assigned(other)) =
            conflicts.iter().find(|c| matches!(c, Conflict::Assigned(_))).cloned()
        {
            // 7.1.5 : une question par propriétaire (Ctrl+A : console et Fichiers).
            let rest: Vec<Conflict> =
                conflicts.into_iter().filter(|c| *c != Conflict::Assigned(other)).collect();
            let spec = DialogSpec {
                title: tx::combo_in_use(&label),
                text: explain(&Conflict::Assigned(other)),
                buttons: vec![tx::reassign().into(), common::cancel().into()],
                ..DialogSpec::default()
            };
            self.dialog(spec, move |app, r| {
                if r.button == 0 {
                    taken.push(other);
                    app.assign_with_conflicts(owner, combo, rest, taken);
                } else {
                    app.update_capture_combo(app.ui.get_shortcuts_selected());
                }
            });
            return;
        }
        // (3), (4), (5) : avertissement, « Utiliser quand même ».
        if !conflicts.is_empty() {
            let text: Vec<String> = conflicts.iter().map(&explain).collect();
            let spec = DialogSpec {
                title: tx::warning_for(&label),
                text: text.join("\n"),
                buttons: vec![tx::use_anyway().into(), common::cancel().into()],
                ..DialogSpec::default()
            };
            self.dialog(spec, move |app, r| {
                if r.button == 0 {
                    app.st.borrow_mut().act.reassign(owner, combo, taken);
                    app.shortcuts_changed(&tx::assigned_with_warning(&combo_label(&combo)));
                } else {
                    app.update_capture_combo(app.ui.get_shortcuts_selected());
                }
            });
            return;
        }
        self.st.borrow_mut().act.reassign(owner, combo, taken);
        self.shortcuts_changed(&tx::assigned(&label));
    }

    pub fn shortcuts_close(self: &Rc<Self>) {
        self.shortcuts_cancel_capture();
        self.ui.set_shortcuts_visible(false);
    }

    /// Une fenêtre modale est ouverte (raccourcis ignorés). V4 E : Journal,
    /// Tunnels, Actions et Hôtes connus sont des panneaux latéraux NON modaux.
    pub(crate) fn modal_open(&self) -> bool {
        let ui = &self.ui;
        ui.get_dialog_visible()
            || ui.get_form_visible()
            || ui.get_prefs_visible()
            || ui.get_perms_visible()
            || ui.get_shortcuts_visible()
            || ui.get_keygen_visible()
            || ui.get_backup_visible()
            || ui.get_import_visible()
            || ui.get_palette_visible()
    }

    /// V4 D : clavier de l'interface principale bloqué (fenêtre modale ouverte ou
    /// application verrouillée) : la touche est consommée sans effet, jamais
    /// transmise au terminal distant ni à une commande.
    pub fn keys_blocked(&self) -> bool {
        !self.ui.get_unlocked() || self.modal_open()
    }

    /// 7.1.5 : la frappe relue selon la disposition du clavier (réglage
    /// `ctrl_by_layout`), toujours APRÈS la frappe elle-même. `None` : rien de plus.
    /// Réglage coupé, la palette seule reste trouvée ainsi (toujours atteignable).
    pub fn layout_press<'a>(&self, press: &KeyPress<'a>) -> Option<KeyPress<'a>> {
        let st = self.st.borrow();
        let key_of = st.act.key_of.unwrap_or(sshclient_platform::keyboard::key_of);
        by_layout(press, key_of).filter(|l| {
            st.settings.ctrl_by_layout
                || Combo::from_press(l).as_ref() == st.act.bindings.map.get(&Command::Palette)
        })
    }

    /// Combinaison d'une capture : la touche (Ctrl+0 pour Ctrl+à d'un AZERTY), pour
    /// que les conflits soient vus.
    fn captured_combo(&self, press: &KeyPress<'_>) -> Option<Combo> {
        self.layout_press(press).as_ref().and_then(Combo::from_press).or_else(|| Combo::from_press(press))
    }

    /// Raccourci assigné ? `in_text` : terminal ou champ de saisie (règle de
    /// déclenchement). 7.1.5 : commandes générales et actions seulement (portée
    /// `Global`) ; ceux de la console et de la vue Fichiers sont traités avant, par
    /// leur clavier. Renvoie vrai si traité.
    pub fn user_shortcut(self: &Rc<Self>, press: &KeyPress<'_>, in_text: bool) -> bool {
        if !self.can_run_background() || self.modal_open() {
            return false;
        }
        let Some(combo) = Combo::from_press(press) else { return false };
        if !combo.should_trigger(in_text) {
            return false;
        }
        let owner = self.st.borrow().act.global_owner(&combo);
        let Some(owner) = owner else { return false };
        match owner {
            Owner::Command(c) => self.run_command(c.into()),
            Owner::Action(id) => {
                if let Ok(i) = i32::try_from(id) {
                    self.action_run(i);
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// V3 D : capture dans le formulaire d'action : assigne, efface, conflit
    /// détecté puis réaffecté, nouvelle action, duplication sans raccourci.
    #[test]
    fn form_capture_assign_clear_conflict_and_duplicate() {
        let mut s = ActionsState::default();
        let act = |nom: &str| Action {
            nom: nom.into(),
            session: "web".into(),
            commande: "uptime".into(),
            ..Action::default()
        };
        let a = s.actions.upsert(&act("a")).unwrap();
        let b = s.actions.upsert(&act("b")).unwrap();
        let f9 = Combo::parse("Ctrl+Alt+F9").unwrap();
        // Assigne (édition de « a »).
        s.editing = Some(a);
        assert!(s.form_conflicts(&f9, Some(true)).is_empty());
        s.form_combo = Some(f9);
        s.apply_form_shortcut(a);
        assert_eq!(s.actions.get(a).unwrap().raccourci, "Ctrl+Alt+F9");
        // Sa propre combinaison : pas de conflit avec soi-même.
        assert!(s.form_conflicts(&f9, Some(true)).is_empty());
        // Efface.
        s.form_combo = None;
        s.apply_form_shortcut(a);
        assert_eq!(s.actions.get(a).unwrap().raccourci, "");
        // Conflit (1) : « b » veut la combinaison de « a ».
        s.form_combo = Some(f9);
        s.apply_form_shortcut(a);
        s.editing = Some(b);
        assert_eq!(s.form_conflicts(&f9, Some(true)), vec![Conflict::Assigned(Owner::Action(a))]);
        // Conflit bloquant : Ctrl+Maj+T (nouveau terminal), « Réaffecter » proposé ;
        // celui de la palette : refus sans recours.
        let taken = Combo::parse("Ctrl+Maj+T").unwrap();
        assert_eq!(
            s.form_conflicts(&taken, Some(true)),
            [Conflict::Assigned(Owner::Command(Command::NewTerminal))]
        );
        let palette = Combo::parse("Ctrl+Maj+P").unwrap();
        assert_eq!(s.form_conflicts(&palette, Some(true)), [Conflict::Palette]);
        // (3) produit un caractère, (4) déjà pris par le système : avertissements.
        let plain = Combo::parse("A").unwrap();
        assert!(s.form_conflicts(&plain, Some(true)).contains(&Conflict::ProducesInput));
        assert!(s
            .form_conflicts(&Combo::parse("Ctrl+Alt+F8").unwrap(), Some(false))
            .contains(&Conflict::System));
        // « Réaffecter » : retiré de « a » seulement à l'enregistrement de « b ».
        s.form_reassign.push(Owner::Action(a));
        assert!(s.form_conflicts(&f9, Some(true)).is_empty());
        assert_eq!(s.actions.get(a).unwrap().raccourci, "Ctrl+Alt+F9", "rien avant l'enregistrement");
        s.form_combo = Some(f9);
        s.apply_form_shortcut(b);
        assert_eq!(s.actions.get(a).unwrap().raccourci, "");
        assert_eq!(s.actions.get(b).unwrap().raccourci, "Ctrl+Alt+F9");
        assert!(s.form_reassign.is_empty());
        assert!(s.recheck_all().is_empty(), "aucun doublon");
        // Nouvelle action (id 0) : le propriétaire du formulaire n'est aucune action existante.
        s.editing = None;
        assert_eq!(s.form_owner(), Owner::Action(0));
        assert_eq!(s.form_conflicts(&f9, Some(true)), vec![Conflict::Assigned(Owner::Action(b))]);
        // Duplication : la copie n'a pas de raccourci.
        let d = s.actions.duplicate(b).unwrap();
        assert_eq!(s.actions.get(d).unwrap().raccourci, "");
        assert!(s.actions.get(d).unwrap().confirmer);
    }

    /// 7.1.5 (E-27) : combinaison remplacée ou effacée dans le formulaire : l'action
    /// qui devait perdre la première la garde.
    #[test]
    fn v715_form_abandoned_reassignment_is_forgotten() {
        let mut s = ActionsState::default();
        let act = |nom: &str| Action {
            nom: nom.into(),
            session: "web".into(),
            commande: "uptime".into(),
            ..Action::default()
        };
        let (a, b) = (s.actions.upsert(&act("a")).unwrap(), s.actions.upsert(&act("b")).unwrap());
        let (f8, f9) = (Combo::parse("Ctrl+Alt+F8").unwrap(), Combo::parse("Ctrl+Alt+F9").unwrap());
        s.set_combo(Owner::Action(a), Some(f9));
        s.editing = Some(b);
        s.accept_form_combo(f9, vec![Owner::Action(a)]);
        s.accept_form_combo(f8, Vec::new());
        s.apply_form_shortcut(b);
        assert_eq!(s.combo_of(Owner::Action(a)), Some(f9), "gardée");
        assert_eq!(s.combo_of(Owner::Action(b)), Some(f8));
        // Même combinaison tapée deux fois : la réaffectation acceptée reste.
        s.accept_form_combo(f9, vec![Owner::Action(a)]);
        s.accept_form_combo(f9, Vec::new());
        s.apply_form_shortcut(b);
        assert_eq!((s.combo_of(Owner::Action(a)), s.combo_of(Owner::Action(b))), (None, Some(f9)));
    }

    #[test]
    fn assignments_recheck_and_reassign() {
        let mut s = ActionsState::default();
        let id = s
            .actions
            .upsert(&Action {
                nom: "a".into(),
                session: "web".into(),
                commande: "uptime".into(),
                raccourci: "F5".into(),
                ..Action::default()
            })
            .unwrap();
        // F5 : défaut de « Actualiser les statuts » ET assignation de l'action.
        // V7 : l'assignation de l'utilisateur l'emporte sur un DÉFAUT (avant :
        // l'action perdait F5) ; un seul message.
        let msgs = s.recheck_all();
        assert_eq!(msgs.len(), 1, "{msgs:?}");
        assert!(msgs[0].contains("F5"), "{msgs:?}");
        assert!(s.combo_of(Owner::Command(Command::RefreshStatuses)).is_none());
        // 7.1.5 : la vue Fichiers partage F5 avec l'action.
        assert_eq!(s.combo_of(Owner::Command(Command::FilesCopy)), Combo::parse("F5").ok());
        assert_eq!(s.combo_of(Owner::Action(id)), Combo::parse("F5").ok());
        assert!(!s.bindings.defaulted.contains(&Command::RefreshStatuses));
        // V7 : plein écran (défaut F11, aucun conflit) gardé.
        assert_eq!(s.combo_of(Owner::Command(Command::ToggleFullscreen)), Combo::parse("F11").ok());
        assert!(s.recheck_all().is_empty(), "stable");
        // Un défaut n'efface JAMAIS une commande assignée explicitement.
        let mut t = ActionsState::default();
        t.set_combo(Owner::Command(Command::LockNow), Combo::parse("F11").ok());
        assert_eq!(t.recheck_all().len(), 1);
        assert_eq!(t.combo_of(Owner::Command(Command::LockNow)), Combo::parse("F11").ok());
        assert!(t.combo_of(Owner::Command(Command::ToggleFullscreen)).is_none());
        // Choix explicite d'une commande à défaut : ce n'est plus un défaut.
        t.set_combo(Owner::Command(Command::RefreshStatuses), Combo::parse("Ctrl+F5").ok());
        assert!(!t.bindings.defaulted.contains(&Command::RefreshStatuses));
        s.set_combo(Owner::Command(Command::RefreshStatuses), Combo::parse("F5").ok());
        assert_eq!(s.recheck_all().len(), 1, "doublon explicite : règle d'avant (vidé)");
        assert_eq!(s.combo_of(Owner::Command(Command::RefreshStatuses)), Combo::parse("F5").ok());
        s.set_combo(Owner::Action(id), None);
        // Réaffectation explicite.
        // V7 F : Ctrl+F12 (Ctrl+F9 = défaut de « aller à la session 9 »).
        let f9 = Combo::parse("Ctrl+F12").unwrap();
        s.set_combo(Owner::Action(id), Some(f9));
        assert_eq!(s.actions.get(id).unwrap().raccourci, "Ctrl+F12");
        let c = classify(&f9, &s.assigned(), Owner::Command(Command::LockNow), None);
        assert_eq!(c, vec![Conflict::Assigned(Owner::Action(id))]);
        s.set_combo(Owner::Action(id), None);
        s.set_combo(Owner::Command(Command::LockNow), Some(f9));
        assert!(s.recheck_all().is_empty());
        assert_eq!(s.owner_name(Owner::Action(id)), "action « a »");
        assert!(s.actions.get(id).unwrap().confirmer);
    }

    /// 7.1.5 : deux changements rapprochés, écrits dans le désordre : le plus récent reste.
    #[test]
    fn v715_an_older_save_never_overwrites_a_newer_one() {
        let (saved, file) = (Mutex::new(0), std::cell::Cell::new("départ"));
        assert_eq!(in_order(&saved, 2, || file.set("second")), Some(()));
        assert_eq!(in_order(&saved, 1, || file.set("premier")), None);
        assert_eq!(file.get(), "second");
        assert_eq!(in_order(&saved, 3, || file.set("troisième")), Some(()));
        assert_eq!(file.get(), "troisième");
    }
}
