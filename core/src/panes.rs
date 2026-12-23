//! 7.1.4 — Arbre de volets : modèle PUR de la future interface à volets.
//!
//! Une feuille est un VOLET : une liste ordonnée d'onglets (chacun Terminal
//! ou Fichiers, rattaché à une session ouverte) et son onglet actif. Une
//! division partage sa place entre deux sous-arbres (côte à côte ou
//! superposés) selon une proportion bornée. Aucune dépendance à l'interface,
//! au réseau ni à l'horloge ; opérations totales (jamais de panique), erreurs
//! typées, résultat déterministe (aucune table de hachage, aucun aléa).
//!
//! Invariants, tenus par TOUTES les opérations (la structure n'est
//! modifiable que par elles) :
//! - entre 1 et `MAX_PANES` volets ; un volet n'a jamais plus de
//!   `MAX_PANE_DEPTH` divisions au-dessus de lui ;
//! - identifiants de volets uniques ; identifiants d'onglets uniques dans tout
//!   l'arbre ;
//! - onglet actif : l'un des onglets du volet, aucun si le volet est vide ;
//! - le volet focalisé est l'une des feuilles ;
//! - toute division a exactement deux enfants (aucune feuille orpheline).
//!
//! 7.1.4 : rien n'est enregistré (`meta.json` inchangé) ; l'application lit
//! cet arbre par un adaptateur depuis ses deux groupes A et B.

use crate::limits::{
    bounded_ratio, DEFAULT_SPLIT_RATIO, MAX_PANES, MAX_PANE_DEPTH, MAX_SPLIT_RATIO, MIN_SPLIT_RATIO,
};

macro_rules! id_type {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u64);

        impl $name {
            #[must_use]
            pub const fn new(v: u64) -> Self {
                Self(v)
            }

            #[must_use]
            pub const fn get(self) -> u64 {
                self.0
            }
        }
    };
}

id_type!(
    /// Session ouverte (connexion) à laquelle un onglet est rattaché.
    SessionId
);
id_type!(
    /// Volet (feuille de l'arbre).
    PaneId
);
id_type!(
    /// Onglet (vue Terminal ou Fichiers) d'un volet.
    TabId
);

/// Type de vue d'un onglet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewKind {
    Terminal,
    Files,
}

/// Onglet tel que l'arbre le connaît : identifiant, session, type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabRef {
    pub id: TabId,
    pub session: SessionId,
    pub kind: ViewKind,
}

/// Sens d'une division.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Côte à côte : premier enfant à gauche, second à droite.
    Horizontal,
    /// Superposés : premier enfant en haut, second en bas.
    Vertical,
}

/// Part du PREMIER enfant d'une division, toujours finie et bornée
/// (`MIN_SPLIT_RATIO` à `MAX_SPLIT_RATIO` ; non finie : `DEFAULT_SPLIT_RATIO`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ratio(f32);

impl Ratio {
    #[must_use]
    pub fn new(v: f32) -> Self {
        Self(bounded_ratio(v, MIN_SPLIT_RATIO, MAX_SPLIT_RATIO, DEFAULT_SPLIT_RATIO))
    }

    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }
}

impl Default for Ratio {
    fn default() -> Self {
        Self(DEFAULT_SPLIT_RATIO)
    }
}

/// Refus d'une opération (l'arbre reste alors inchangé).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneError {
    /// Aucun volet de cet identifiant.
    UnknownPane,
    /// Aucun onglet de cet identifiant (dans le volet ou dans l'arbre).
    UnknownTab,
    /// Identifiant de volet déjà présent.
    DuplicatePane,
    /// Identifiant d'onglet déjà présent.
    DuplicateTab,
    /// Volet non vide sans onglet actif.
    NoActiveTab,
    /// `MAX_PANES` volets atteints.
    TooManyPanes,
    /// La division dépasserait `MAX_PANE_DEPTH` niveaux.
    TooDeep,
    /// Le dernier volet ne se ferme pas (l'arbre n'est jamais vide).
    LastPane,
}

/// Feuille : un volet et ses onglets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pane {
    id: PaneId,
    tabs: Vec<TabRef>,
    active: Option<TabId>,
}

impl Pane {
    /// Volet sans onglet.
    #[must_use]
    pub const fn empty(id: PaneId) -> Self {
        Self { id, tabs: Vec::new(), active: None }
    }

    /// Volet et ses onglets, dans l'ordre ; `active` doit être l'un d'eux
    /// (`None` seulement si `tabs` est vide).
    ///
    /// # Errors
    /// `DuplicateTab`, `UnknownTab` (actif absent des onglets), `NoActiveTab`.
    pub fn with_tabs(id: PaneId, tabs: Vec<TabRef>, active: Option<TabId>) -> Result<Self, PaneError> {
        for (i, t) in tabs.iter().enumerate() {
            if tabs.iter().skip(i + 1).any(|u| u.id == t.id) {
                return Err(PaneError::DuplicateTab);
            }
        }
        match active {
            Some(a) if !tabs.iter().any(|t| t.id == a) => return Err(PaneError::UnknownTab),
            None if !tabs.is_empty() => return Err(PaneError::NoActiveTab),
            _ => {}
        }
        Ok(Self { id, tabs, active })
    }

    #[must_use]
    pub const fn id(&self) -> PaneId {
        self.id
    }

    #[must_use]
    pub fn tabs(&self) -> &[TabRef] {
        &self.tabs
    }

    #[must_use]
    pub const fn active(&self) -> Option<TabId> {
        self.active
    }

    /// Onglet actif (avec sa session et son type).
    #[must_use]
    pub fn active_tab(&self) -> Option<&TabRef> {
        let a = self.active?;
        self.tabs.iter().find(|t| t.id == a)
    }

    fn contains(&self, tab: TabId) -> bool {
        self.tabs.iter().any(|t| t.id == tab)
    }

    /// Retire `tab` ; s'il était actif, l'actif passe au voisin (même
    /// position, sinon le dernier), comme la fermeture d'un onglet aujourd'hui.
    fn take(&mut self, tab: TabId) -> Option<TabRef> {
        let i = self.tabs.iter().position(|t| t.id == tab)?;
        let t = self.tabs.remove(i);
        if self.active == Some(tab) {
            self.active = self.tabs.get(i.min(self.tabs.len().saturating_sub(1))).map(|t| t.id);
        }
        Some(t)
    }

    /// Insère en position `at` (bornée ; `None` : à la fin) et rend actif.
    fn put(&mut self, tab: TabRef, at: Option<usize>) {
        let at = at.map_or(self.tabs.len(), |a| a.min(self.tabs.len()));
        self.tabs.insert(at, tab);
        self.active = Some(tab.id);
    }
}

/// Division : deux enfants, toujours présents.
#[derive(Debug, Clone, PartialEq)]
pub struct Split {
    dir: Direction,
    ratio: Ratio,
    first: Box<Node>,
    second: Box<Node>,
}

impl Split {
    #[must_use]
    pub const fn dir(&self) -> Direction {
        self.dir
    }

    #[must_use]
    pub const fn ratio(&self) -> Ratio {
        self.ratio
    }

    /// Enfant de gauche (côte à côte) ou du haut (superposés).
    #[must_use]
    pub fn first(&self) -> &Node {
        &self.first
    }

    #[must_use]
    pub fn second(&self) -> &Node {
        &self.second
    }
}

/// Nœud de l'arbre (lecture seule hors de ce module : une division ne se
/// construit que par `PaneTree::split`).
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Leaf(Pane),
    Split(Split),
}

/// Arbre de volets et volet focalisé.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneTree {
    root: Node,
    focus: PaneId,
}

/// Résultat interne de la fermeture d'une feuille.
enum Removal {
    /// Feuille absente de ce sous-arbre (rendu intact).
    Kept(Node),
    /// Feuille retirée : reste du sous-arbre (aucun s'il n'était que la
    /// feuille), volet retiré et héritier (première feuille du voisin qui a
    /// repris la place).
    Removed { rest: Option<Node>, pane: Pane, heir: Option<PaneId> },
}

impl PaneTree {
    /// Arbre d'un seul volet, focalisé.
    #[must_use]
    pub fn new(pane: Pane) -> Self {
        Self { focus: pane.id, root: Node::Leaf(pane) }
    }

    #[must_use]
    pub const fn root(&self) -> &Node {
        &self.root
    }

    #[must_use]
    pub const fn focus(&self) -> PaneId {
        self.focus
    }

    /// Volet focalisé (toujours présent par invariant).
    #[must_use]
    pub fn focused(&self) -> Option<&Pane> {
        self.pane(self.focus)
    }

    /// Volets dans l'ordre d'affichage (premier enfant avant le second).
    #[must_use]
    pub fn panes(&self) -> Vec<&Pane> {
        let mut out = Vec::new();
        visit(&self.root, 0, &mut |p, _| out.push(p));
        out
    }

    #[must_use]
    pub fn pane_count(&self) -> usize {
        let mut n = 0;
        visit(&self.root, 0, &mut |_, _| n += 1);
        n
    }

    /// Nombre maximal de divisions au-dessus d'un volet (0 : un seul volet).
    #[must_use]
    pub fn depth(&self) -> usize {
        let mut d = 0;
        visit(&self.root, 0, &mut |_, depth| d = d.max(depth));
        d
    }

    #[must_use]
    pub fn pane(&self, id: PaneId) -> Option<&Pane> {
        self.panes().into_iter().find(|p| p.id == id)
    }

    /// Volet qui contient l'onglet `tab`.
    #[must_use]
    pub fn pane_of(&self, tab: TabId) -> Option<PaneId> {
        self.panes().into_iter().find(|p| p.contains(tab)).map(|p| p.id)
    }

    fn depth_of(&self, id: PaneId) -> Option<usize> {
        let mut found = None;
        visit(&self.root, 0, &mut |p, d| {
            if p.id == id {
                found = Some(d);
            }
        });
        found
    }

    /// Divise le volet `target` : il garde la première place, `new` prend la
    /// seconde (`dir`, part `ratio` pour `target`) et reçoit le focus.
    ///
    /// # Errors
    /// `UnknownPane`, `DuplicatePane`, `DuplicateTab`, `TooManyPanes`,
    /// `TooDeep` ; l'arbre est alors inchangé.
    pub fn split(
        &mut self,
        target: PaneId,
        dir: Direction,
        ratio: Ratio,
        new: Pane,
    ) -> Result<(), PaneError> {
        let depth = self.depth_of(target).ok_or(PaneError::UnknownPane)?;
        if self.pane(new.id).is_some() {
            return Err(PaneError::DuplicatePane);
        }
        if new.tabs.iter().any(|t| self.pane_of(t.id).is_some()) {
            return Err(PaneError::DuplicateTab);
        }
        if self.pane_count() >= MAX_PANES {
            return Err(PaneError::TooManyPanes);
        }
        if depth >= MAX_PANE_DEPTH {
            return Err(PaneError::TooDeep);
        }
        let node = leaf_node_mut(&mut self.root, target).ok_or(PaneError::UnknownPane)?;
        let new_id = new.id;
        let old = std::mem::replace(node, Node::Leaf(Pane::empty(target)));
        *node = Node::Split(Split { dir, ratio, first: Box::new(old), second: Box::new(Node::Leaf(new)) });
        self.focus = new_id;
        Ok(())
    }

    /// Ferme le volet `target` et le rend (avec ses onglets, à libérer par
    /// l'appelant) : son voisin reprend toute la place de la division. Le focus
    /// passe au voisin s'il était sur `target`.
    ///
    /// # Errors
    /// `UnknownPane`, `LastPane` (le dernier volet reste) ; arbre inchangé.
    pub fn close(&mut self, target: PaneId) -> Result<Pane, PaneError> {
        if self.pane(target).is_none() {
            return Err(PaneError::UnknownPane);
        }
        if self.pane_count() <= 1 {
            return Err(PaneError::LastPane);
        }
        let root = std::mem::replace(&mut self.root, Node::Leaf(Pane::empty(target)));
        match remove_leaf(root, target) {
            Removal::Removed { rest: Some(rest), pane, heir } => {
                self.root = rest;
                if self.focus == target {
                    self.focus = heir.unwrap_or_else(|| first_leaf(&self.root));
                }
                Ok(pane)
            }
            // Inatteignables (présence et nombre vérifiés) : arbre rétabli.
            Removal::Removed { rest: None, pane, .. } => {
                self.root = Node::Leaf(pane);
                Err(PaneError::LastPane)
            }
            Removal::Kept(root) => {
                self.root = root;
                Err(PaneError::UnknownPane)
            }
        }
    }

    /// Déplace l'onglet `tab` dans le volet `to`, en position `at` (bornée ;
    /// `None` : à la fin), où il devient actif ; `to` reçoit le focus. Le volet
    /// d'origine garde un actif valide (voisin) et peut rester vide.
    ///
    /// # Errors
    /// `UnknownTab`, `UnknownPane` ; arbre inchangé.
    pub fn move_tab(&mut self, tab: TabId, to: PaneId, at: Option<usize>) -> Result<(), PaneError> {
        let from = self.pane_of(tab).ok_or(PaneError::UnknownTab)?;
        if self.pane(to).is_none() {
            return Err(PaneError::UnknownPane);
        }
        let t = pane_mut(&mut self.root, from).and_then(|p| p.take(tab)).ok_or(PaneError::UnknownTab)?;
        match pane_mut(&mut self.root, to) {
            Some(p) => p.put(t, at),
            // Inatteignable (présence vérifiée) : l'onglet revient à sa source.
            None => {
                if let Some(p) = pane_mut(&mut self.root, from) {
                    p.put(t, None);
                }
                return Err(PaneError::UnknownPane);
            }
        }
        self.focus = to;
        Ok(())
    }

    /// Donne le focus au volet `pane`.
    ///
    /// # Errors
    /// `UnknownPane` ; focus inchangé.
    pub fn set_focus(&mut self, pane: PaneId) -> Result<(), PaneError> {
        if self.pane(pane).is_none() {
            return Err(PaneError::UnknownPane);
        }
        self.focus = pane;
        Ok(())
    }

    /// Rend l'onglet `tab` actif dans son volet et donne le focus à ce volet.
    ///
    /// # Errors
    /// `UnknownTab` ; arbre inchangé.
    pub fn select_tab(&mut self, tab: TabId) -> Result<(), PaneError> {
        let id = self.pane_of(tab).ok_or(PaneError::UnknownTab)?;
        let p = pane_mut(&mut self.root, id).ok_or(PaneError::UnknownTab)?;
        p.active = Some(tab);
        self.focus = id;
        Ok(())
    }
}

/// Parcours dans l'ordre d'affichage : `f(volet, divisions au-dessus)`.
/// Récursion bornée par `MAX_PANE_DEPTH` (structure construite par les seules
/// opérations de ce module).
fn visit<'a>(node: &'a Node, depth: usize, f: &mut impl FnMut(&'a Pane, usize)) {
    match node {
        Node::Leaf(p) => f(p, depth),
        Node::Split(s) => {
            visit(&s.first, depth + 1, f);
            visit(&s.second, depth + 1, f);
        }
    }
}

fn first_leaf(node: &Node) -> PaneId {
    let mut n = node;
    loop {
        match n {
            Node::Leaf(p) => return p.id,
            Node::Split(s) => n = &s.first,
        }
    }
}

fn leaf_node_mut(node: &mut Node, id: PaneId) -> Option<&mut Node> {
    if matches!(node, Node::Leaf(p) if p.id == id) {
        return Some(node);
    }
    match node {
        Node::Leaf(_) => None,
        Node::Split(s) => match leaf_node_mut(&mut s.first, id) {
            Some(n) => Some(n),
            None => leaf_node_mut(&mut s.second, id),
        },
    }
}

fn pane_mut(node: &mut Node, id: PaneId) -> Option<&mut Pane> {
    match leaf_node_mut(node, id)? {
        Node::Leaf(p) => Some(p),
        Node::Split(_) => None,
    }
}

fn remove_leaf(node: Node, target: PaneId) -> Removal {
    match node {
        Node::Leaf(p) if p.id == target => Removal::Removed { rest: None, pane: p, heir: None },
        Node::Leaf(p) => Removal::Kept(Node::Leaf(p)),
        Node::Split(Split { dir, ratio, first, second }) => {
            let join = |first: Node, second: Node| {
                Node::Split(Split { dir, ratio, first: Box::new(first), second: Box::new(second) })
            };
            match remove_leaf(*first, target) {
                // Le voisin (second) reprend toute la place.
                Removal::Removed { rest: None, pane, .. } => {
                    let heir = Some(first_leaf(&second));
                    Removal::Removed { rest: Some(*second), pane, heir }
                }
                Removal::Removed { rest: Some(f), pane, heir } => {
                    Removal::Removed { rest: Some(join(f, *second)), pane, heir }
                }
                Removal::Kept(f) => match remove_leaf(*second, target) {
                    Removal::Removed { rest: None, pane, .. } => {
                        let heir = Some(first_leaf(&f));
                        Removal::Removed { rest: Some(f), pane, heir }
                    }
                    Removal::Removed { rest: Some(s), pane, heir } => {
                        Removal::Removed { rest: Some(join(f, s)), pane, heir }
                    }
                    Removal::Kept(s) => Removal::Kept(join(f, s)),
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: u64, kind: ViewKind) -> TabRef {
        TabRef { id: TabId::new(id), session: SessionId::new(id / 10), kind }
    }

    fn pane(id: u64, tabs: &[u64]) -> Pane {
        let tabs: Vec<TabRef> = tabs
            .iter()
            .map(|t| tab(*t, if t % 2 == 0 { ViewKind::Terminal } else { ViewKind::Files }))
            .collect();
        let active = tabs.first().map(|t| t.id);
        Pane::with_tabs(PaneId::new(id), tabs, active).unwrap()
    }

    /// Vérifie TOUS les invariants du module ; renvoie les onglets présents (triés).
    fn check(t: &PaneTree) -> Vec<u64> {
        let panes = t.panes();
        assert!(!panes.is_empty() && panes.len() <= MAX_PANES, "volets : {}", panes.len());
        assert_eq!(panes.len(), t.pane_count());
        assert!(t.depth() <= MAX_PANE_DEPTH, "profondeur {}", t.depth());
        let mut ids: Vec<u64> = panes.iter().map(|p| p.id().get()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), panes.len(), "volet en double");
        let mut tabs: Vec<u64> = panes.iter().flat_map(|p| p.tabs().iter().map(|t| t.id.get())).collect();
        tabs.sort_unstable();
        let n = tabs.len();
        tabs.dedup();
        assert_eq!(tabs.len(), n, "onglet en double");
        for p in &panes {
            match p.active() {
                None => assert!(p.tabs().is_empty(), "volet non vide sans actif"),
                Some(a) => assert!(p.contains(a), "actif hors du volet"),
            }
        }
        assert!(t.focused().is_some(), "focus hors des feuilles");
        // Aucune division vide : chaque nœud est une feuille ou a deux enfants
        // (garanti par le type) ; chaque feuille est atteinte une fois.
        fn leaves(n: &Node) -> usize {
            match n {
                Node::Leaf(_) => 1,
                Node::Split(s) => leaves(s.first()) + leaves(s.second()),
            }
        }
        assert_eq!(leaves(t.root()), panes.len());
        tabs
    }

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn v714_types_are_send_sync() {
        assert_send_sync::<PaneTree>();
        assert_send_sync::<Pane>();
        assert_send_sync::<PaneError>();
    }

    #[test]
    fn v714_pane_construction_refuses_hostile_input() {
        let t = |i| tab(i, ViewKind::Terminal);
        let id = PaneId::new(1);
        assert!(Pane::with_tabs(id, vec![], None).is_ok());
        assert_eq!(Pane::with_tabs(id, vec![t(1), t(1)], Some(TabId::new(1))), Err(PaneError::DuplicateTab));
        assert_eq!(Pane::with_tabs(id, vec![t(1)], Some(TabId::new(2))), Err(PaneError::UnknownTab));
        assert_eq!(Pane::with_tabs(id, vec![], Some(TabId::new(2))), Err(PaneError::UnknownTab));
        assert_eq!(Pane::with_tabs(id, vec![t(1)], None), Err(PaneError::NoActiveTab));
        let p = Pane::with_tabs(id, vec![t(u64::MAX), t(0)], Some(TabId::new(0))).unwrap();
        assert_eq!(p.active_tab().map(|x| x.id), Some(TabId::new(0)));
    }

    #[test]
    fn v714_ratio_bounded() {
        assert!((Ratio::new(0.3).get() - 0.3).abs() < f32::EPSILON);
        assert!((Ratio::new(f32::NAN).get() - DEFAULT_SPLIT_RATIO).abs() < f32::EPSILON);
        assert!((Ratio::new(f32::INFINITY).get() - DEFAULT_SPLIT_RATIO).abs() < f32::EPSILON);
        assert!((Ratio::new(-1e30).get() - MIN_SPLIT_RATIO).abs() < f32::EPSILON);
        assert!((Ratio::new(2.0).get() - MAX_SPLIT_RATIO).abs() < f32::EPSILON);
        assert!((Ratio::default().get() - DEFAULT_SPLIT_RATIO).abs() < f32::EPSILON);
    }

    #[test]
    fn v714_split_close_focus_and_order() {
        let mut t = PaneTree::new(pane(1, &[10, 11]));
        t.split(PaneId::new(1), Direction::Horizontal, Ratio::new(0.3), pane(2, &[20])).unwrap();
        assert_eq!(t.focus(), PaneId::new(2));
        t.split(PaneId::new(1), Direction::Vertical, Ratio::default(), pane(3, &[])).unwrap();
        // Ordre d'affichage : 1 (haut gauche), 3 (bas gauche), 2 (droite).
        let order: Vec<u64> = t.panes().iter().map(|p| p.id().get()).collect();
        assert_eq!(order, [1, 3, 2]);
        assert_eq!(t.depth(), 2);
        assert_eq!(t.pane_of(TabId::new(20)), Some(PaneId::new(2)));
        assert_eq!(t.pane_of(TabId::new(99)), None);
        check(&t);
        // Fermer 1 : son voisin (3) reprend sa place ; le focus (3) reste.
        let closed = t.close(PaneId::new(1)).unwrap();
        assert_eq!(closed.tabs().len(), 2);
        assert_eq!(t.focus(), PaneId::new(3));
        let order: Vec<u64> = t.panes().iter().map(|p| p.id().get()).collect();
        assert_eq!(order, [3, 2]);
        match t.root() {
            Node::Split(s) => {
                assert_eq!(s.dir(), Direction::Horizontal);
                assert!((s.ratio().get() - 0.3).abs() < f32::EPSILON);
            }
            Node::Leaf(_) => panic!("division attendue"),
        }
        // Fermer le volet focalisé : le focus passe au voisin.
        t.set_focus(PaneId::new(2)).unwrap();
        t.close(PaneId::new(2)).unwrap();
        assert_eq!(t.focus(), PaneId::new(3));
        assert_eq!(t.pane_count(), 1);
        // Dernier volet : refusé, arbre inchangé.
        let before = t.clone();
        assert_eq!(t.close(PaneId::new(3)), Err(PaneError::LastPane));
        assert_eq!(t, before);
        check(&t);
    }

    #[test]
    fn v714_limits_8_panes_depth_4() {
        // 8 volets au plus (arbre équilibré, profondeur 3).
        let mut t = PaneTree::new(pane(1, &[]));
        for i in 2..=8 {
            let target = PaneId::new(1 + (i - 2) / 2);
            t.split(target, Direction::Horizontal, Ratio::default(), pane(i, &[])).unwrap();
        }
        assert_eq!(t.pane_count(), MAX_PANES);
        let before = t.clone();
        assert_eq!(
            t.split(PaneId::new(1), Direction::Vertical, Ratio::default(), pane(9, &[])),
            Err(PaneError::TooManyPanes)
        );
        assert_eq!(t, before);
        // Profondeur 4 au plus : chaîne de divisions du dernier volet.
        let mut t = PaneTree::new(pane(1, &[]));
        for i in 2..=5 {
            t.split(PaneId::new(i - 1), Direction::Vertical, Ratio::default(), pane(i, &[])).unwrap();
        }
        assert_eq!(t.depth(), MAX_PANE_DEPTH);
        let before = t.clone();
        assert_eq!(
            t.split(PaneId::new(5), Direction::Vertical, Ratio::default(), pane(6, &[])),
            Err(PaneError::TooDeep)
        );
        assert_eq!(t, before);
        // Un volet moins profond se divise encore.
        t.split(PaneId::new(1), Direction::Horizontal, Ratio::default(), pane(6, &[])).unwrap();
        check(&t);
    }

    #[test]
    fn v714_hostile_operations_refused_unchanged() {
        let mut t = PaneTree::new(pane(1, &[10, 11]));
        t.split(PaneId::new(1), Direction::Horizontal, Ratio::new(f32::NAN), pane(2, &[20])).unwrap();
        let before = t.clone();
        let p = |i| PaneId::new(i);
        assert_eq!(
            t.split(p(99), Direction::Horizontal, Ratio::default(), pane(3, &[])),
            Err(PaneError::UnknownPane)
        );
        assert_eq!(
            t.split(p(1), Direction::Horizontal, Ratio::default(), pane(2, &[])),
            Err(PaneError::DuplicatePane)
        );
        assert_eq!(
            t.split(p(1), Direction::Horizontal, Ratio::default(), pane(1, &[])),
            Err(PaneError::DuplicatePane)
        );
        assert_eq!(
            t.split(p(1), Direction::Horizontal, Ratio::default(), pane(3, &[11])),
            Err(PaneError::DuplicateTab)
        );
        assert_eq!(t.close(p(u64::MAX)), Err(PaneError::UnknownPane));
        assert_eq!(t.move_tab(TabId::new(77), p(1), None), Err(PaneError::UnknownTab));
        assert_eq!(t.move_tab(TabId::new(10), p(77), None), Err(PaneError::UnknownPane));
        assert_eq!(t.set_focus(p(0)), Err(PaneError::UnknownPane));
        assert_eq!(t.select_tab(TabId::new(u64::MAX)), Err(PaneError::UnknownTab));
        assert_eq!(t, before);
        // Position hors bornes : à la fin.
        t.move_tab(TabId::new(10), p(2), Some(usize::MAX)).unwrap();
        let ids: Vec<u64> = t.pane(p(2)).unwrap().tabs().iter().map(|x| x.id.get()).collect();
        assert_eq!(ids, [20, 10]);
        // L'actif du volet d'origine passe au voisin.
        assert_eq!(t.pane(p(1)).unwrap().active(), Some(TabId::new(11)));
        t.move_tab(TabId::new(11), p(2), Some(0)).unwrap();
        assert_eq!(t.pane(p(1)).unwrap().active(), None);
        assert_eq!(t.focus(), p(2));
        check(&t);
        // Déplacement dans le même volet = réordonner.
        t.move_tab(TabId::new(10), p(2), Some(0)).unwrap();
        let ids: Vec<u64> = t.pane(p(2)).unwrap().tabs().iter().map(|x| x.id.get()).collect();
        assert_eq!(ids, [10, 11, 20]);
        t.select_tab(TabId::new(20)).unwrap();
        assert_eq!(t.pane(p(2)).unwrap().active(), Some(TabId::new(20)));
        check(&t);
    }

    /// Séquences pseudo-aléatoires (déterministes) de toutes les opérations,
    /// valides ou non : invariants tenus après chacune, aucun onglet perdu ni
    /// créé (fermés = rendus à l'appelant), même graine = même arbre.
    #[test]
    fn v714_random_sequences_keep_invariants_and_are_deterministic() {
        fn run(seed: u64) -> (PaneTree, Vec<PaneError>, usize, usize) {
            let mut x = seed;
            let mut next = move || {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x
            };
            let mut t = PaneTree::new(pane(1, &[1000, 1001]));
            let mut all: Vec<u64> = vec![1000, 1001];
            let mut closed: Vec<u64> = Vec::new();
            let mut next_pane = 2u64;
            let mut next_tab = 2000u64;
            let mut refused: Vec<PaneError> = Vec::new();
            let (mut max_panes, mut max_depth) = (1, 0);
            for _ in 0..400 {
                let panes: Vec<u64> = t.panes().iter().map(|p| p.id().get()).collect();
                // Cible : volet existant le plus souvent, parfois inconnu.
                let pick = |r: u64| {
                    if r.is_multiple_of(7) {
                        PaneId::new(r)
                    } else {
                        let i = usize::try_from(r).unwrap() % panes.len();
                        PaneId::new(panes[i])
                    }
                };
                let r = next();
                let before = t.clone();
                let ok = match next() % 6 {
                    0 | 1 => {
                        let n = usize::try_from(next() % 3).unwrap();
                        let mut tabs: Vec<u64> = (0..n as u64).map(|k| next_tab + k).collect();
                        // Parfois un identifiant DÉJÀ présent : volet, ou onglet (refusés).
                        let mut id = next_pane;
                        match next() % 16 {
                            0 => id = panes[usize::try_from(r).unwrap() % panes.len()],
                            1 => {
                                let live: Vec<u64> =
                                    t.panes().iter().flat_map(|p| p.tabs()).map(|x| x.id.get()).collect();
                                if let Some(dup) = live.get(usize::try_from(r).unwrap() % live.len().max(1)) {
                                    tabs.push(*dup);
                                }
                            }
                            _ => {}
                        }
                        let dir = if r % 2 == 0 { Direction::Horizontal } else { Direction::Vertical };
                        let ratio = Ratio::new(f32::from_bits(u32::try_from(next() >> 32).unwrap()));
                        let res = t.split(pick(r), dir, ratio, pane(id, &tabs));
                        if res.is_ok() {
                            next_pane += 1;
                            next_tab += n as u64;
                            all.extend(tabs);
                        }
                        res
                    }
                    2 => t.close(pick(r)).map(|p| closed.extend(p.tabs().iter().map(|x| x.id.get()))),
                    3 => {
                        let tab = TabId::new(all.get(usize::try_from(r % 64).unwrap()).copied().unwrap_or(r));
                        let at = usize::try_from(next() % 5).unwrap();
                        t.move_tab(tab, pick(next()), if at == 4 { None } else { Some(at) })
                    }
                    4 => t.set_focus(pick(r)),
                    _ => {
                        let tab = TabId::new(all.get(usize::try_from(r % 64).unwrap()).copied().unwrap_or(r));
                        t.select_tab(tab)
                    }
                };
                if let Err(e) = ok {
                    // Un refus laisse l'arbre (focus compris) INCHANGÉ.
                    assert_eq!(t, before, "refus {e:?} non atomique (graine {seed:#x})");
                    refused.push(e);
                }
                max_panes = max_panes.max(t.pane_count());
                max_depth = max_depth.max(t.depth());
                let mut present = check(&t);
                present.extend(closed.iter().copied());
                present.sort_unstable();
                let mut expected = all.clone();
                expected.sort_unstable();
                assert_eq!(present, expected, "onglet perdu ou créé (graine {seed:#x})");
            }
            (t, refused, max_panes, max_depth)
        }
        let mut seen: Vec<PaneError> = Vec::new();
        let (mut max_panes, mut max_depth) = (0, 0);
        for k in 1..=60u64 {
            let seed = 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(k);
            let (a, refused, panes, depth) = run(seed);
            let (b, refused_b, _, _) = run(seed);
            assert_eq!((a, refused.clone()), (b, refused_b), "résultat non déterministe (graine {seed:#x})");
            seen.extend(refused);
            max_panes = max_panes.max(panes);
            max_depth = max_depth.max(depth);
        }
        // Le générateur atteint les deux limites et exerce chaque refus des
        // opérations (`NoActiveTab` : constructeur seulement, testé à part).
        assert_eq!((max_panes, max_depth), (MAX_PANES, MAX_PANE_DEPTH));
        for e in [
            PaneError::DuplicatePane,
            PaneError::DuplicateTab,
            PaneError::UnknownPane,
            PaneError::UnknownTab,
            PaneError::TooManyPanes,
            PaneError::TooDeep,
            PaneError::LastPane,
        ] {
            assert!(seen.contains(&e), "refus jamais exercé : {e:?}");
        }
    }
}
