//! 7.1.4 — Adaptateur entre l'état actuel des onglets (deux groupes A et B,
//! groupe actif, disposition un / côte à côte / superposé) et l'arbre de
//! volets de `core::panes` (2 volets au plus). Fonctions PURES (ni Slint, ni
//! état de l'application) : `to_tree` puis `from_tree` rend l'état de départ,
//! `from_tree` puis `to_tree` rend l'arbre de départ (tests ci-dessous).
//!
//! Domaine sans perte = états atteignables par l'application (`tabs.rs`) :
//! disposition « un » ⇒ groupe B vide et groupe A actif ; identifiants
//! d'onglets uniques ; onglet actif d'un groupe = l'un de ses onglets (aucun
//! si le groupe est vide). Hors de ce domaine (jamais atteint : audit 7.1.4,
//! Info B-I1), `to_tree` reste total et ne panique pas, mais n'est plus une
//! copie conforme de la 7.1.3 : en disposition « un », le groupe B (masqué)
//! n'entre pas dans l'arbre et le focus va à A ; un actif absent devient le
//! premier onglet du groupe ; un doublon d'onglet n'est gardé qu'une fois.
//!
//! Le format de `meta.json` ne change pas : rien de l'arbre n'est enregistré.

use sshclient_core::panes::{Direction, Node, Pane, PaneError, PaneId, PaneTree, Ratio, TabId, TabRef};

/// Volet du groupe A (à gauche ou en haut) et du groupe B.
pub const PANE_A: PaneId = PaneId::new(1);
pub const PANE_B: PaneId = PaneId::new(2);

/// Disposition des groupes (propriété `layout` de l'interface : 0, 1, 2) et
/// partage (`ratio`, part du groupe A) quand il y a deux groupes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Layout {
    One,
    SideBySide(Ratio),
    Stacked(Ratio),
}

impl Layout {
    /// Depuis l'interface ; code inconnu : un seul groupe (comme `layout_changed`).
    #[must_use]
    pub fn from_ui(code: i32, ratio: f32) -> Self {
        match code {
            1 => Self::SideBySide(Ratio::new(ratio)),
            2 => Self::Stacked(Ratio::new(ratio)),
            _ => Self::One,
        }
    }

    /// Code de l'interface (0, 1, 2).
    #[must_use]
    pub const fn code(self) -> i32 {
        match self {
            Self::One => 0,
            Self::SideBySide(_) => 1,
            Self::Stacked(_) => 2,
        }
    }
}

/// Un groupe d'onglets : ordre d'affichage et onglet actif.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupState {
    pub tabs: Vec<TabRef>,
    pub active: Option<TabId>,
}

/// État actuel des onglets (lu dans `State` et l'interface par `tabs.rs`).
#[derive(Debug, Clone, PartialEq)]
pub struct TabsState {
    pub groups: [GroupState; 2],
    /// 0 : A, 1 : B.
    pub active_group: usize,
    pub layout: Layout,
}

/// Volet d'un groupe ; état hors domaine (doublon, actif absent) : doublons
/// retirés, actif ramené à un onglet du groupe (jamais d'onglet perdu).
fn pane_of_group(id: PaneId, g: &GroupState, exclude: &[TabRef]) -> Pane {
    let mut tabs: Vec<TabRef> = Vec::with_capacity(g.tabs.len());
    for t in &g.tabs {
        if !tabs.iter().chain(exclude).any(|u| u.id == t.id) {
            tabs.push(*t);
        }
    }
    let active = g.active.filter(|a| tabs.iter().any(|t| t.id == *a)).or_else(|| tabs.first().map(|t| t.id));
    Pane::with_tabs(id, tabs, active).unwrap_or_else(|_| Pane::empty(id))
}

/// État des groupes → arbre (1 volet en disposition « un », sinon 2).
#[must_use]
pub fn to_tree(s: &TabsState) -> PaneTree {
    let [ga, gb] = &s.groups;
    let a = pane_of_group(PANE_A, ga, &[]);
    let b_excluded = a.tabs().to_vec();
    let mut tree = PaneTree::new(a);
    let split = match s.layout {
        Layout::One => None,
        Layout::SideBySide(r) => Some((Direction::Horizontal, r)),
        Layout::Stacked(r) => Some((Direction::Vertical, r)),
    };
    if let Some((dir, r)) = split {
        // Ne peut échouer : 2 volets, profondeur 1, B sans onglet de A.
        let _ = tree.split(PANE_A, dir, r, pane_of_group(PANE_B, gb, &b_excluded));
    }
    let focus = if s.active_group == 1 && tree.pane(PANE_B).is_some() { PANE_B } else { PANE_A };
    let _ = tree.set_focus(focus);
    tree
}

fn group_of_pane(p: &Pane) -> GroupState {
    GroupState { tabs: p.tabs().to_vec(), active: p.active() }
}

/// Arbre (2 volets au plus) → état des groupes : premier volet = A, second = B.
///
/// # Errors
/// `PaneError::TooManyPanes` : plus de 2 volets (non représentable en A/B).
pub fn from_tree(t: &PaneTree) -> Result<TabsState, PaneError> {
    let (layout, a, b) = match t.root() {
        Node::Leaf(a) => (Layout::One, a, None),
        Node::Split(s) => match (s.first(), s.second()) {
            (Node::Leaf(a), Node::Leaf(b)) => {
                let layout = match s.dir() {
                    Direction::Horizontal => Layout::SideBySide(s.ratio()),
                    Direction::Vertical => Layout::Stacked(s.ratio()),
                };
                (layout, a, Some(b))
            }
            _ => return Err(PaneError::TooManyPanes),
        },
    };
    let active_group = usize::from(b.is_some_and(|b| b.id() == t.focus()));
    Ok(TabsState {
        groups: [group_of_pane(a), b.map(group_of_pane).unwrap_or_default()],
        active_group,
        layout,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sshclient_core::panes::{SessionId, ViewKind};

    fn tab(id: u64, files: bool) -> TabRef {
        TabRef {
            id: TabId::new(id),
            session: SessionId::new(id % 3),
            kind: if files { ViewKind::Files } else { ViewKind::Terminal },
        }
    }

    /// Groupes de `n` onglets, types selon les bits de `kinds`, identifiants
    /// à partir de `first`.
    fn group(first: u64, n: u64, kinds: u64, active: Option<u64>) -> GroupState {
        let tabs: Vec<TabRef> = (0..n).map(|i| tab(first + i, (kinds >> (i % 64)) & 1 == 1)).collect();
        GroupState { tabs, active: active.map(|i| TabId::new(first + i)) }
    }

    fn actives(n: u64) -> Vec<Option<u64>> {
        if n == 0 {
            vec![None]
        } else {
            (0..n).map(Some).collect()
        }
    }

    /// Tous les états atteignables jusqu'à 3 onglets par groupe : nombres,
    /// types Terminal/Fichiers, onglet actif de chaque groupe, groupe actif,
    /// dispositions (un, côte à côte, superposé ; partages bornes et milieu).
    fn reachable_states(max: u64) -> Vec<TabsState> {
        let splits = [
            Layout::SideBySide(Ratio::new(0.15)),
            Layout::SideBySide(Ratio::new(0.5)),
            Layout::Stacked(Ratio::new(0.85)),
            Layout::Stacked(Ratio::new(0.333)),
        ];
        let mut out = Vec::new();
        for na in 0..=max {
            for nb in 0..=max {
                for kinds in 0..(1u64 << (na + nb)) {
                    for aa in actives(na) {
                        for ab in actives(nb) {
                            let ga = group(100, na, kinds, aa);
                            let gb = group(200, nb, kinds >> na, ab);
                            if nb == 0 {
                                out.push(TabsState {
                                    groups: [ga.clone(), gb.clone()],
                                    active_group: 0,
                                    layout: Layout::One,
                                });
                            }
                            for layout in splits {
                                for active_group in 0..2 {
                                    // Groupe B vide : jamais actif (`tabs.rs`).
                                    if nb == 0 && active_group == 1 {
                                        continue;
                                    }
                                    out.push(TabsState {
                                        groups: [ga.clone(), gb.clone()],
                                        active_group,
                                        layout,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }

    #[test]
    fn v714_round_trip_every_reachable_state() {
        let states = reachable_states(3);
        // Dénombrement fixe : l'énumération ne se vide pas en silence.
        assert_eq!(states.len(), 9_695);
        for s in &states {
            let t = to_tree(s);
            assert!(t.pane_count() <= 2);
            assert_eq!(t.pane_count(), if s.layout == Layout::One { 1 } else { 2 });
            assert_eq!(from_tree(&t).as_ref(), Ok(s), "aller-retour : {s:?}");
            // Dans l'autre sens : l'arbre obtenu se retrouve à l'identique.
            assert_eq!(to_tree(&from_tree(&t).unwrap()), t);
        }
    }

    #[test]
    fn v714_round_trip_many_tabs() {
        for n in [0u64, 1, 7, 40, 200] {
            let s = TabsState {
                groups: [
                    group(1_000, n, 0x5555_5555, n.checked_sub(1)),
                    group(5_000, n / 2, !0, (n / 2).checked_sub(1)),
                ],
                active_group: usize::from(n >= 2),
                layout: Layout::SideBySide(Ratio::new(0.7)),
            };
            assert_eq!(from_tree(&to_tree(&s)), Ok(s));
        }
    }

    #[test]
    fn v714_layout_codes_and_tree_shape() {
        assert_eq!(Layout::from_ui(0, 0.4), Layout::One);
        assert_eq!(Layout::from_ui(1, 0.4), Layout::SideBySide(Ratio::new(0.4)));
        assert_eq!(Layout::from_ui(2, f32::NAN), Layout::Stacked(Ratio::default()));
        assert_eq!(Layout::from_ui(-7, 0.4), Layout::One);
        assert_eq!(Layout::from_ui(99, 0.4), Layout::One);
        for code in 0..=2 {
            assert_eq!(Layout::from_ui(code, 0.5).code(), code);
        }
        let s = TabsState {
            groups: [group(1, 2, 0b10, Some(1)), group(10, 1, 0, Some(0))],
            active_group: 1,
            layout: Layout::Stacked(Ratio::new(0.25)),
        };
        let t = to_tree(&s);
        assert_eq!(t.focus(), PANE_B);
        let order: Vec<PaneId> = t.panes().iter().map(|p| p.id()).collect();
        assert_eq!(order, [PANE_A, PANE_B]);
        match t.root() {
            Node::Split(sp) => {
                assert_eq!(sp.dir(), Direction::Vertical);
                assert!((sp.ratio().get() - 0.25).abs() < f32::EPSILON);
            }
            Node::Leaf(_) => panic!("division attendue"),
        }
        let a = t.pane(PANE_A).unwrap();
        assert_eq!(a.active_tab().map(|x| x.kind), Some(ViewKind::Files));
    }

    /// États hors domaine (jamais atteints) : aucune panique, aucun onglet de
    /// A perdu, groupe B masqué hors de l'arbre en disposition « un ».
    #[test]
    fn v714_out_of_domain_states_are_total() {
        // B non vide en disposition « un » : B n'entre pas dans l'arbre (masqué
        // à l'écran aujourd'hui) ; focus ramené sur A.
        let s = TabsState {
            groups: [group(1, 2, 0, Some(0)), group(10, 2, 0, Some(1))],
            active_group: 1,
            layout: Layout::One,
        };
        let t = to_tree(&s);
        assert_eq!((t.pane_count(), t.focus()), (1, PANE_A));
        assert_eq!(t.pane(PANE_A).unwrap().tabs().len(), 2);
        // Doublons, actif absent, groupe non vide sans actif, identifiants extrêmes.
        let dup = GroupState {
            tabs: vec![tab(5, false), tab(5, true), tab(u64::MAX, false)],
            active: Some(TabId::new(9)),
        };
        let none = GroupState { tabs: vec![tab(0, true)], active: None };
        let s = TabsState {
            groups: [
                dup,
                GroupState { tabs: vec![tab(5, false), tab(6, true)], active: Some(TabId::new(5)) },
            ],
            active_group: 7,
            layout: Layout::SideBySide(Ratio::new(f32::INFINITY)),
        };
        let t = to_tree(&s);
        let ids = |p: PaneId| -> Vec<u64> { t.pane(p).unwrap().tabs().iter().map(|x| x.id.get()).collect() };
        assert_eq!(ids(PANE_A), [5, u64::MAX]);
        assert_eq!(ids(PANE_B), [6]);
        assert_eq!(t.pane(PANE_A).unwrap().active(), Some(TabId::new(5)));
        assert_eq!(t.focus(), PANE_A);
        let s = TabsState { groups: [none, GroupState::default()], active_group: 0, layout: Layout::One };
        assert_eq!(to_tree(&s).pane(PANE_A).unwrap().active(), Some(TabId::new(0)));
    }

    /// Arbre de plus de 2 volets : refusé (non représentable en A/B).
    #[test]
    fn v714_from_tree_refuses_more_than_two_panes() {
        let mut t = PaneTree::new(Pane::empty(PANE_A));
        t.split(PANE_A, Direction::Horizontal, Ratio::default(), Pane::empty(PANE_B)).unwrap();
        assert!(from_tree(&t).is_ok());
        t.split(PANE_B, Direction::Vertical, Ratio::default(), Pane::empty(PaneId::new(3))).unwrap();
        assert_eq!(from_tree(&t), Err(PaneError::TooManyPanes));
    }
}
