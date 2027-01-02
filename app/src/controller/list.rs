//! Liste des sessions (V2-F1) : favoris en tête, sections par groupe
//! repliables, filtre texte + `#tag`, pastilles de statut, exports CSV/JSON.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use slint::{Model, ModelRc, VecModel};
use sshclient_core::export::{to_csv, to_json, ExportRow};
use sshclient_core::meta::{Meta, SessionMeta};
use sshclient_core::reach::{probe_all_default, Probe, Reach};
use sshclient_core::ssh_config::{resolve, Session};
use tokio_util::sync::CancellationToken;

use super::dialogs::DialogSpec;
use super::sessions::resolve_ctx;
use super::{post, App};
use crate::i18n::list as tr;
use crate::ui::SessionRow;

/// Clé de section des favoris (ne peut pas être un nom de groupe : contrôle).
pub const FAV_KEY: &str = "\u{1}fav";

/// Ligne de la liste : en-tête de section ou session (index dans `sessions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowRef {
    Header { key: String, title: String, count: usize, collapsed: bool },
    Session(usize),
}

/// Filtre de recherche : jetons `#tag` (tous requis, casse ignorée) + texte.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub tags: Vec<String>,
    pub text: String,
}

pub fn parse_query(q: &str) -> Query {
    let mut out = Query::default();
    let mut words = Vec::new();
    for w in q.split_whitespace() {
        match w.strip_prefix('#') {
            Some(t) if !t.is_empty() => out.tags.push(t.to_lowercase()),
            Some(_) => {}
            None => words.push(w.to_lowercase()),
        }
    }
    out.text = words.join(" ");
    out
}

/// Texte de détail d'une session (`user@host:port`).
pub fn detail_of(s: &Session, local_user: &str) -> String {
    let host = s.host_name.clone().unwrap_or_else(|| s.alias.clone());
    let user = s.user.clone().unwrap_or_else(|| local_user.to_owned());
    format!("{user}@{host}:{}", s.port.unwrap_or(22))
}

fn matches(s: &Session, m: &SessionMeta, q: &Query, local_user: &str) -> bool {
    for t in &q.tags {
        if !m.tags.iter().any(|x| x.to_lowercase() == *t) {
            return false;
        }
    }
    if q.text.is_empty() {
        return true;
    }
    let hay =
        format!("{} {} {} {}", s.alias, detail_of(s, local_user), m.groupe, m.tags.join(" ")).to_lowercase();
    hay.contains(&q.text)
}

/// Construit la liste : favoris, puis groupes (ordre alphabétique), puis
/// sessions sans groupe. Sans favori ni groupe : aucune section.
pub fn build_list(
    sessions: &[Session],
    meta: &Meta,
    query: &str,
    collapsed: &HashSet<String>,
    local_user: &str,
) -> Vec<RowRef> {
    let q = parse_query(query);
    let mut fav = Vec::new();
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    let mut none = Vec::new();
    for (i, s) in sessions.iter().enumerate() {
        let m = meta.get(&s.alias);
        if !matches(s, &m, &q, local_user) {
            continue;
        }
        if m.favori {
            fav.push(i);
        } else if m.groupe.is_empty() {
            none.push(i);
        } else {
            match groups.iter_mut().find(|(g, _)| *g == m.groupe) {
                Some((_, v)) => v.push(i),
                None => groups.push((m.groupe.clone(), vec![i])),
            }
        }
    }
    groups.sort_by_key(|(g, _)| g.to_lowercase());
    let sectioned = !fav.is_empty() || !groups.is_empty();
    let mut out = Vec::new();
    let section = |key: &str, title: String, items: Vec<usize>, out: &mut Vec<RowRef>| {
        if items.is_empty() {
            return;
        }
        let is_collapsed = collapsed.contains(key);
        if sectioned {
            out.push(RowRef::Header {
                key: key.to_owned(),
                title,
                count: items.len(),
                collapsed: is_collapsed,
            });
        }
        if !(sectioned && is_collapsed) {
            out.extend(items.into_iter().map(RowRef::Session));
        }
    };
    section(FAV_KEY, tr::favorites().into(), fav, &mut out);
    for (g, items) in groups {
        let title = g.clone();
        section(&g, title, items, &mut out);
    }
    section("", tr::no_group().into(), none, &mut out);
    out
}

/// Probe d'une session : `None` si non testable (ProxyJump, ProxyCommand).
fn probe_for(ctx: &super::Ctx, alias: &str) -> Probe {
    let addr = match resolve(&resolve_ctx(ctx), alias) {
        Ok(r) if r.proxy_jump.is_none() && r.proxy_command.is_none() => Some((r.host_name, r.port)),
        _ => None,
    };
    Probe { alias: alias.to_owned(), addr }
}

/// État des pastilles (thread UI).
#[derive(Default)]
pub struct ReachState {
    pub map: HashMap<String, Reach>,
    pub gen: u64,
    pub cancel: Option<CancellationToken>,
    /// Minuteur monocoup d'actualisation périodique armé.
    pub timer: bool,
    /// Première série lancée après l'ouverture de la liste.
    pub initial_done: bool,
}

impl App {
    /// Installe le modèle de la liste (une fois ; ensuite mis à jour en place).
    pub fn install_session_model(&self) {
        let rc = self.st.borrow().list_model.clone();
        self.ui.set_sessions(ModelRc::from(rc));
    }

    fn session_model(&self) -> Rc<VecModel<SessionRow>> {
        self.st.borrow().list_model.clone()
    }

    fn row_for(&self, r: &RowRef) -> Option<SessionRow> {
        let st = self.st.borrow();
        match r {
            RowRef::Header { key, title, count, collapsed } => Some(SessionRow {
                kind: 1,
                alias: title.as_str().into(),
                detail: count.to_string().into(),
                collapsed: *collapsed,
                fav_header: key == FAV_KEY,
                ..SessionRow::default()
            }),
            RowRef::Session(i) => {
                let s = st.sessions.get(*i)?;
                let m = self.ctx.meta.lock().map(|m| m.get(&s.alias)).unwrap_or_default();
                let reach = st.reach.map.get(&s.alias).copied().unwrap_or_default();
                Some(SessionRow {
                    kind: 0,
                    alias: s.alias.as_str().into(),
                    detail: detail_of(s, &self.ctx.local_user).into(),
                    connected: st.conns.iter().any(|c| c.alias == s.alias && c.is_live()),
                    favorite: m.favori,
                    tags: m.tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ").into(),
                    reach: reach.code(),
                    reach_label: tr::reach_label(reach.label()).into(),
                    collapsed: false,
                    fav_header: false,
                })
            }
        }
    }

    /// Met à jour la liste affichée (recherche, sections, état connecté).
    pub fn refresh_session_list(self: &Rc<Self>) {
        let query = self.ui.get_search().to_string();
        let refs = {
            let st = self.st.borrow();
            let meta = self.ctx.meta.lock().map(|m| m.clone()).unwrap_or_default();
            build_list(&st.sessions, &meta, &query, &st.collapsed, &self.ctx.local_user)
        };
        let rows: Vec<SessionRow> = refs.iter().filter_map(|r| self.row_for(r)).collect();
        let model = self.session_model();
        // La sélection suit la session choisie, pas son rang : une liste triée ou filtrée
        // ne doit pas faire ouvrir un autre serveur.
        let selected = usize::try_from(self.ui.get_selected_session()).ok().and_then(|i| model.row_data(i));
        let kept = selected.and_then(|s| rows.iter().position(|r| r.kind == s.kind && r.alias == s.alias));
        let pick = kept.or_else(|| refs.iter().position(|r| matches!(r, RowRef::Session(_))));
        self.st.borrow_mut().rows = refs;
        super::tabs::sync_rows(&ModelRc::from(model), rows);
        self.ui.set_selected_session(pick.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1));
    }

    /// 7.1.5 (relecture R2-7) : session `old` renommée `new` : si elle est choisie, elle le
    /// reste (`refresh_session_list` cherche l'alias de la ligne choisie).
    pub(crate) fn selection_follows(&self, old: &str, new: &str) {
        let model = self.session_model();
        let Ok(i) = usize::try_from(self.ui.get_selected_session()) else { return };
        if let Some(mut r) = model.row_data(i).filter(|r| r.alias == old) {
            r.alias = new.into();
            model.set_row_data(i, r);
        }
    }

    /// Session affichée à l'index `i` de la liste (`None` pour un en-tête).
    pub fn session_at(&self, i: i32) -> Option<Session> {
        let st = self.st.borrow();
        match st.rows.get(usize::try_from(i).ok()?)? {
            RowRef::Session(idx) => st.sessions.get(*idx).cloned(),
            RowRef::Header { .. } => None,
        }
    }

    pub fn session_toggle_group(self: &Rc<Self>, i: i32) {
        let key = {
            let st = self.st.borrow();
            match usize::try_from(i).ok().and_then(|i| st.rows.get(i)) {
                Some(RowRef::Header { key, .. }) => key.clone(),
                _ => return,
            }
        };
        {
            let mut st = self.st.borrow_mut();
            if !st.collapsed.remove(&key) {
                st.collapsed.insert(key);
            }
        }
        self.refresh_session_list();
    }

    pub fn session_toggle_favorite(self: &Rc<Self>, i: i32) {
        let Some(s) = self.session_at(i) else { return };
        let ctx = self.ctx.clone();
        let live: Vec<String> = self.st.borrow().sessions.iter().map(|s| s.alias.clone()).collect();
        self.blocking(
            move || {
                let mut meta = ctx.meta.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let mut m = meta.get(&s.alias);
                m.favori = !m.favori;
                meta.set(&s.alias, &m)?;
                meta.save(&ctx.meta_path(), ctx.replacer.as_ref(), live.iter().map(String::as_str))
                    .map_err(|e| tr::meta_not_saved(&e.to_string()))?;
                Ok::<_, String>((s.alias, m.favori))
            },
            |app, r| {
                match r {
                    Ok((a, fav)) => {
                        app.status(if fav { tr::favorite_added(&a) } else { tr::favorite_removed(&a) }, false)
                    }
                    Err(e) => app.status(e, true),
                }
                app.refresh_session_list();
            },
        );
    }

    // ----- Pastilles de statut -----

    /// Actualise les statuts (menu, F5, ouverture de la liste, minuteur).
    /// Jamais pendant que l'application est verrouillée.
    pub fn refresh_statuses(self: &Rc<Self>) {
        if !self.can_run_background() {
            return;
        }
        let aliases: Vec<String> = self.st.borrow().sessions.iter().map(|s| s.alias.clone()).collect();
        let (gen, token) = {
            let mut st = self.st.borrow_mut();
            if let Some(c) = st.reach.cancel.take() {
                c.cancel();
            }
            st.reach.gen = st.reach.gen.wrapping_add(1);
            let token = CancellationToken::new();
            st.reach.cancel = Some(token.clone());
            st.reach.initial_done = true;
            for a in &aliases {
                st.reach.map.insert(a.clone(), Reach::InProgress);
            }
            (st.reach.gen, token)
        };
        self.refresh_session_list();
        let ctx = self.ctx.clone();
        let rt = self.ctx.rt.clone();
        self.ctx.rt.spawn(async move {
            let ctx2 = ctx.clone();
            let probes = rt
                .spawn_blocking(move || aliases.iter().map(|a| probe_for(&ctx2, a)).collect::<Vec<_>>())
                .await
                .unwrap_or_default();
            probe_all_default(probes, token, |alias, r| post(move |app| app.reach_result(gen, alias, r)))
                .await;
            post(move |app| app.reach_done(gen));
        });
    }

    fn reach_result(self: &Rc<Self>, gen: u64, alias: String, r: Reach) {
        if self.st.borrow().reach.gen != gen {
            return;
        }
        self.st.borrow_mut().reach.map.insert(alias.clone(), r);
        // Mise à jour en place de la ligne concernée.
        let idx = {
            let st = self.st.borrow();
            st.rows.iter().position(|row| match row {
                RowRef::Session(i) => st.sessions.get(*i).is_some_and(|s| s.alias == alias),
                RowRef::Header { .. } => false,
            })
        };
        if let Some(idx) = idx {
            let model = self.st.borrow().list_model.clone();
            if let Some(mut row) = model.row_data(idx) {
                row.reach = r.code();
                row.reach_label = tr::reach_label(r.label()).into();
                model.set_row_data(idx, row);
            }
        }
    }

    fn reach_done(self: &Rc<Self>, gen: u64) {
        let minutes = {
            let mut st = self.st.borrow_mut();
            if st.reach.gen != gen {
                return;
            }
            st.reach.cancel = None;
            // Hôtes restés « en cours » (série annulée) : non testés.
            for v in st.reach.map.values_mut() {
                if *v == Reach::InProgress {
                    *v = Reach::NotTested;
                }
            }
            st.settings.status_refresh_min
        };
        self.refresh_session_list();
        self.arm_status_timer(minutes);
    }

    /// Actualisation périodique facultative : UN minuteur monocoup, réarmé à l'échéance.
    pub fn arm_status_timer(self: &Rc<Self>, minutes: u32) {
        if minutes == 0 || self.st.borrow().reach.timer {
            return;
        }
        self.st.borrow_mut().reach.timer = true;
        let weak = Rc::downgrade(self);
        let delay = std::time::Duration::from_secs(u64::from(minutes).saturating_mul(60).max(60));
        slint::Timer::single_shot(delay, move || {
            if let Some(app) = weak.upgrade() {
                app.st.borrow_mut().reach.timer = false;
                let still = app.st.borrow().settings.status_refresh_min > 0;
                if still && app.can_run_background() {
                    app.refresh_statuses();
                }
            }
        });
    }

    /// Première série à l'ouverture de la liste (après déverrouillage).
    pub fn initial_statuses(self: &Rc<Self>) {
        if !self.st.borrow().reach.initial_done {
            self.refresh_statuses();
        }
    }

    /// L'application est ouverte (ni écran de verrouillage ni verrouillage manuel).
    pub fn can_run_background(&self) -> bool {
        let st = self.st.borrow();
        st.unlocked && !st.locked_now
    }

    // ----- Exports -----

    fn export_rows(&self) -> Vec<ExportRow> {
        let st = self.st.borrow();
        let meta = self.ctx.meta.lock().map(|m| m.clone()).unwrap_or_default();
        st.sessions
            .iter()
            .map(|s| {
                let m = meta.get(&s.alias);
                ExportRow {
                    alias: s.alias.clone(),
                    hostname: s.host_name.clone().unwrap_or_default(),
                    port: s.port.unwrap_or(22),
                    user: s.user.clone().unwrap_or_default(),
                    identityfile: s.identity_file.clone().unwrap_or_default(),
                    groupe: m.groupe,
                    tags: m.tags,
                    favori: m.favori,
                }
            })
            .collect()
    }

    /// Export CSV (`csv` vrai) ou JSON : boîte « Enregistrer sous », confirmation
    /// avant écrasement, écriture atomique.
    pub fn export_list(self: &Rc<Self>, csv: bool) {
        let rows = self.export_rows();
        let bytes = if csv { to_csv(&rows) } else { to_json(&rows) };
        let ctx = self.ctx.clone();
        let (name, filter, ext) = if csv {
            ("sessions.csv", ("CSV", "*.csv"), "csv")
        } else {
            ("sessions.json", ("JSON", "*.json"), "json")
        };
        let dir = self.ctx.home.clone();
        self.blocking(
            move || {
                sshclient_platform::filedialog::save_file(
                    ctx.window(),
                    tr::export_title(),
                    Some(&dir),
                    name,
                    filter,
                    ext,
                )
            },
            move |app, path| {
                let Some(path) = path else { return };
                if path.exists() {
                    let spec = DialogSpec {
                        title: tr::replace_file_title().into(),
                        text: tr::replace_file_text(&path.display().to_string()),
                        danger: true,
                        buttons: vec![
                            crate::i18n::common::replace().into(),
                            crate::i18n::common::cancel().into(),
                        ],
                        ..DialogSpec::default()
                    };
                    app.dialog(spec, move |app, r| {
                        if r.button == 0 {
                            app.export_write(path, bytes, rows.len());
                        }
                    });
                } else {
                    app.export_write(path, bytes, rows.len());
                }
            },
        );
    }

    fn export_write(self: &Rc<Self>, path: PathBuf, bytes: Vec<u8>, n: usize) {
        let ctx = self.ctx.clone();
        self.blocking(
            move || {
                sshclient_core::appfile::write_atomic(&path, &bytes, ctx.replacer.as_ref()).map(|()| path)
            },
            move |app, r| match r {
                Ok(p) => app.status(tr::exported(n, &p.display().to_string()), false),
                Err(e) => app.message(tr::export_failed(), e.to_string(), true),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(alias: &str) -> Session {
        Session {
            alias: alias.into(),
            host_name: Some(format!("{alias}.example")),
            port: Some(22),
            user: Some("u".into()),
            identity_file: None,
            other_directives: Vec::new(),
        }
    }

    fn meta(entries: &[(&str, bool, &str, &[&str])]) -> Meta {
        let mut m = Meta::default();
        for (a, f, g, t) in entries {
            m.set(
                a,
                &SessionMeta {
                    favori: *f,
                    groupe: (*g).into(),
                    tags: t.iter().map(|x| x.to_string()).collect(),
                    ..SessionMeta::default()
                },
            )
            .unwrap();
        }
        m
    }

    #[test]
    fn query_parsing() {
        assert_eq!(
            parse_query("  #Prod web  #a  # "),
            Query { tags: vec!["prod".into(), "a".into()], text: "web".into() }
        );
        assert_eq!(parse_query(""), Query::default());
    }

    #[test]
    fn favorites_first_then_groups_then_ungrouped() {
        let sessions = vec![s("z"), s("a"), s("db"), s("web"), s("misc")];
        let m = meta(&[
            ("web", true, "Prod", &["nginx"]),
            ("db", false, "Prod", &["pg"]),
            ("a", false, "Dev", &[]),
        ]);
        let none = HashSet::new();
        let l = build_list(&sessions, &m, "", &none, "me");
        let titles: Vec<String> = l
            .iter()
            .map(|r| match r {
                RowRef::Header { title, count, .. } => format!("[{title}:{count}]"),
                RowRef::Session(i) => sessions[*i].alias.clone(),
            })
            .collect();
        assert_eq!(
            titles,
            ["[Favoris:1]", "web", "[Dev:1]", "a", "[Prod:1]", "db", "[Sans groupe:2]", "z", "misc"]
        );
        // Repli d'un groupe : en-tête conservé, sessions masquées.
        let mut c = HashSet::new();
        c.insert("Prod".to_string());
        let l = build_list(&sessions, &m, "", &c, "me");
        assert!(l.contains(&RowRef::Header {
            key: "Prod".into(),
            title: "Prod".into(),
            count: 1,
            collapsed: true
        }));
        assert!(!l.contains(&RowRef::Session(2)));
        // Filtre par tag et texte.
        let l = build_list(&sessions, &m, "#PG", &none, "me");
        assert_eq!(l.iter().filter(|r| matches!(r, RowRef::Session(_))).count(), 1);
        let l = build_list(&sessions, &m, "nginx", &none, "me");
        assert!(l.contains(&RowRef::Session(3)));
        // Sans favori ni groupe : aucune section.
        let l = build_list(&sessions, &Meta::default(), "", &none, "me");
        assert_eq!(l.len(), 5);
        assert!(l.iter().all(|r| matches!(r, RowRef::Session(_))));
        // Métadonnées d'un alias disparu : ignorées.
        let m2 = meta(&[("fantome", true, "X", &[])]);
        let l = build_list(&sessions, &m2, "", &none, "me");
        assert_eq!(l.len(), 5);
    }
}
