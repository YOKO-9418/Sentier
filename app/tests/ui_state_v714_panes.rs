//! 7.1.4 — l'affichage des groupes A/B dérivé de l'arbre de volets
//! (adaptateur) est IDENTIQUE à celui de la 7.1.3 : après chaque opération
//! d'une séquence pseudo-aléatoire (création, sélection, déplacement vers
//! l'autre groupe, réordonnancement, dépôt sur l'autre barre, fermeture, côte à
//! côte, disposition, groupe actif, bandeaux), les propriétés Slint des deux
//! groupes et la visibilité des terminaux sont comparées à un oracle calculé
//! sur `State` par l'algorithme de `refresh_tabs` de la 7.1.3 (recopié ici).
//! Vérifie aussi le domaine de l'adaptateur sur les états RÉELLEMENT atteints
//! (disposition « un » ⇒ B vide ; B vide ⇒ A actif) et l'aller-retour
//! état → arbre → état ; puis, verrouillé : clavier bloqué, affichage inchangé.
//! Connexions fictives (aucune tâche réseau). Un seul banc par processus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "harness/mod.rs"]
mod harness;

use harness::Harness;
use slint::Model;
use sshclient_app::controller::paneadapter::{from_tree, to_tree};
use sshclient_app::controller::tabs::{tabs_state, NewTab};
use sshclient_app::ui::TabRow;

type Row = (i32, String, i32, bool, i32);

#[derive(Debug, PartialEq)]
struct Shown {
    rows: [Vec<Row>; 2],
    active: [i32; 2],
    banner: [String; 2],
    info: [bool; 2],
    active_group: i32,
}

/// Oracle : algorithme de `refresh_tabs` de la 7.1.3, appliqué à `State`.
/// Renvoie aussi les terminaux qui doivent être visibles.
fn oracle(h: &Harness) -> (Shown, Vec<u64>) {
    let layout = h.ui.get_layout();
    let st = h.app.st.borrow();
    let mut s = Shown {
        rows: [Vec::new(), Vec::new()],
        active: [-1; 2],
        banner: [String::new(), String::new()],
        info: [false; 2],
        active_group: i32::try_from(st.active_group).unwrap(),
    };
    let mut visible = Vec::new();
    for (gi, g) in st.groups.iter().enumerate() {
        for (i, id) in g.order.iter().enumerate() {
            let Some(t) = st.tabs.iter().find(|t| t.id == *id) else { continue };
            let live = st.conns.iter().any(|c| c.id == t.conn_id && c.is_live());
            let state = if live && t.banner.is_empty() {
                1
            } else if t.banner_info {
                0
            } else {
                2
            };
            s.rows[gi].push((
                i32::try_from(t.id % 1_000_000).unwrap(),
                t.title.clone(),
                i32::from(!t.is_term()),
                live && t.banner.is_empty(),
                state,
            ));
            if g.active == Some(*id) {
                s.active[gi] = i32::try_from(i).unwrap();
                s.banner[gi].clone_from(&t.banner);
                s.info[gi] = t.banner_info;
                if t.is_term() && (gi == 0 || layout != 0) {
                    visible.push(t.id);
                }
            }
        }
    }
    (s, visible)
}

fn rows(m: &slint::ModelRc<TabRow>) -> Vec<Row> {
    m.iter().map(|r| (r.id, r.title.to_string(), r.kind, r.connected, r.state)).collect()
}

/// Ce que l'interface affiche réellement.
fn shown(h: &Harness) -> Shown {
    Shown {
        rows: [rows(&h.ui.get_tabs_a()), rows(&h.ui.get_tabs_b())],
        active: [h.ui.get_active_a(), h.ui.get_active_b()],
        banner: [h.ui.get_banner_a().to_string(), h.ui.get_banner_b().to_string()],
        info: [h.ui.get_banner_info_a(), h.ui.get_banner_info_b()],
        active_group: h.ui.get_active_group(),
    }
}

fn tab_ids(h: &Harness) -> Vec<u64> {
    h.app.st.borrow().tabs.iter().map(|t| t.id).collect()
}

fn group_len(h: &Harness, g: usize) -> usize {
    h.app.st.borrow().groups[g].order.len()
}

/// Compare l'affichage à l'oracle ; terminaux : seuls ceux dont la vue existe
/// (créée au premier affichage, police chargée) ont un état de visibilité.
fn check(h: &Harness, step: usize, op: &str) {
    h.app.refresh_tabs();
    let (expected, visible) = oracle(h);
    let now = shown(h);
    assert_eq!(now, expected, "pas {step} ({op}) : affichage A/B différent de la 7.1.3");
    // Audit 7.1.4 (Info B-I2) : chaque onglet ouvert est affiché dans
    // exactement une ligne (aucune session invisible, aucun doublon).
    let mut displayed: Vec<i32> = now.rows.iter().flatten().map(|r| r.0).collect();
    displayed.sort_unstable();
    let mut open: Vec<i32> = tab_ids(h).iter().map(|id| i32::try_from(id % 1_000_000).unwrap()).collect();
    open.sort_unstable();
    assert_eq!(displayed, open, "pas {step} ({op}) : onglet absent ou affiché deux fois");
    for id in tab_ids(h) {
        if let Some(Some(v)) = h.app.with_term(id, |t| t.view.as_ref().map(|v| v.visible)) {
            assert_eq!(v, visible.contains(&id), "pas {step} ({op}) : visibilité du terminal {id}");
        }
    }
    // Domaine de l'adaptateur sur l'état réellement atteint, et aller-retour.
    let layout = h.ui.get_layout();
    let st = h.app.st.borrow();
    if layout == 0 {
        assert!(st.groups[1].order.is_empty(), "pas {step} ({op}) : B non vide en disposition « un »");
    }
    if st.groups[1].order.is_empty() {
        assert_eq!(st.active_group, 0, "pas {step} ({op}) : B vide et actif");
    }
    let s = tabs_state(&st, layout, h.ui.get_ratio());
    assert_eq!(from_tree(&to_tree(&s)).as_ref(), Ok(&s), "pas {step} ({op}) : aller-retour");
}

#[test]
fn v714_display_from_tree_matches_713() {
    let h = Harness::new("ui-state-v714-panes");
    let mut x: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let pick = |r: u64, n: usize| usize::try_from(r).unwrap() % n.max(1);
    check(&h, 0, "départ");
    // Audit 7.1.4 (Info B-I3) : la séquence atteint les états clés.
    let (mut b_focused, mut files_active) = (0, 0);
    for step in 1..=600 {
        let r = next();
        let g = pick(next(), 2);
        let n = group_len(&h, g);
        let op = match next() % 11 {
            0 | 1 => {
                if tab_ids(&h).len() < 12 {
                    let kind = if r % 3 == 0 { NewTab::Files } else { NewTab::Terminal };
                    h.app.create_tab(900_001 + r % 4, "demo", kind, g);
                }
                "créer"
            }
            2 => {
                h.app.tab_select(g, pick(r, n + 1));
                "sélectionner"
            }
            3 => {
                h.app.tab_move(g, pick(r, n + 1));
                "déplacer vers l'autre groupe"
            }
            4 => {
                h.app.tab_reorder(g, pick(r, n + 1), pick(next(), n + 2));
                "réordonner"
            }
            5 => {
                h.app.tab_drop_other(g, pick(r, n + 1), pick(next(), 8));
                "déposer sur l'autre barre"
            }
            6 => {
                let ids = tab_ids(&h);
                if let Some(id) = ids.get(pick(r, ids.len())) {
                    h.app.remove_tab(*id);
                }
                "fermer"
            }
            7 => {
                h.app.layout_changed(i32::try_from(r % 3).unwrap());
                "disposition"
            }
            8 => {
                // Comme l'interface : seul un groupe affiché ET non vide s'active.
                if n > 0 && (g == 0 || h.ui.get_layout() != 0) {
                    h.app.group_activated(g);
                }
                "groupe actif"
            }
            9 => {
                let ids = tab_ids(&h);
                if let Some(id) = ids.get(pick(r, ids.len())) {
                    match next() % 3 {
                        0 => h.app.set_tab_banner(*id, ""),
                        1 => h.app.set_tab_banner(*id, "bandeau"),
                        _ => h.app.set_tab_info(*id, "information"),
                    }
                }
                "bandeau"
            }
            _ => {
                h.app.side_by_side();
                "côte à côte"
            }
        };
        h.pump(2);
        check(&h, step, op);
        let st = h.app.st.borrow();
        if h.ui.get_layout() != 0 && !st.groups[1].order.is_empty() && st.active_group == 1 {
            b_focused += 1;
        }
        let active_files = st
            .groups
            .iter()
            .filter_map(|g| g.active)
            .any(|id| st.tabs.iter().any(|t| t.id == id && !t.is_term()));
        if active_files {
            files_active += 1;
        }
    }
    assert!(b_focused > 0, "groupe B affiché, non vide et actif jamais atteint");
    assert!(files_active > 0, "onglet Fichiers actif jamais atteint");
    // Verrouillé : clavier bloqué (jamais envoyé au distant), affichage
    // toujours dérivé à l'identique.
    h.app.lock_now();
    h.pump(30);
    assert!(h.app.keys_blocked(), "clavier bloqué au verrouillage");
    assert!(h.app.term_key(0, "a", false, false, false), "touche consommée, jamais transmise");
    check(&h, 601, "verrouillé");
}
