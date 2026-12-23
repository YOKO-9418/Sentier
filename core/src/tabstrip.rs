//! 7.1.4 — Onglets d'une barre qui ne tiennent plus sur sa ligne : calcul PUR
//! des places affichées (aucune dépendance à l'interface ; total, jamais de
//! panique, déterministe).
//!
//! - [`Overflow::List`] (défaut) : les onglets en trop sont retirés de la barre
//!   (rangés dans la liste du bouton voisin du « + ») ; l'onglet actif reste
//!   TOUJOURS affiché (dernière place si besoin).
//! - [`Overflow::Compact`] : rien n'est retiré (l'interface réduit les onglets
//!   jusqu'aux icônes, puis défile).
//! - [`Overflow::Group`] : ligne pleine → les onglets d'une même session sont
//!   représentés par UN onglet (l'actif de la session, sinon le premier) ;
//!   encore trop nombreux → surplus dans la liste comme `List`.

use crate::limits::sanitize_tab_overflow;

/// Comportement des onglets en trop (réglage `ui_tab_overflow`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overflow {
    List,
    Compact,
    Group,
}

impl Overflow {
    /// Mode d'un identifiant LU (liste fermée de `limits`) ; inconnu → `List`.
    #[must_use]
    pub fn from_id(id: &str) -> Self {
        match sanitize_tab_overflow(id) {
            "compact" => Self::Compact,
            "group" => Self::Group,
            _ => Self::List,
        }
    }
}

/// Places des onglets d'une barre (indices = ordre du groupe).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Strip {
    /// Place affichée (`0..shown`), ou `None` : rangé dans la liste, ou
    /// représenté par un autre onglet de sa session.
    pub slots: Vec<Option<usize>>,
    /// Nombre d'onglets que chacun représente : 1, plus pour le représentant
    /// d'une session regroupée, 0 s'il n'est pas affiché.
    pub members: Vec<usize>,
    /// Nombre de places affichées.
    pub shown: usize,
}

impl Strip {
    /// Onglets absents de la barre (rangés dans la liste) : ni affichés, ni
    /// représentés par l'onglet de leur session.
    #[must_use]
    pub fn hidden(&self) -> usize {
        self.slots.len().saturating_sub(self.members.iter().fold(0usize, |a, m| a.saturating_add(*m)))
    }

    /// Position d'insertion dans l'ordre du groupe (`0..=n`) d'un onglet
    /// déposé à la place `slot` : avant l'onglet de cette place ; au-delà de
    /// la dernière place, juste après l'onglet qui l'occupe.
    #[must_use]
    pub fn insert_index(&self, slot: usize) -> usize {
        let at = |s: usize| self.slots.iter().position(|x| *x == Some(s));
        if let Some(i) = at(slot) {
            return i;
        }
        match self.shown.checked_sub(1).and_then(at) {
            Some(last) => last.saturating_add(1),
            None => self.slots.len(),
        }
    }
}

/// Places des onglets `keys` (clé de regroupement : la session de chaque
/// onglet), d'onglet actif `active`, dans une barre de `capacity` places
/// (0 compte pour 1 : l'onglet actif reste visible).
#[must_use]
pub fn strip<K: PartialEq>(keys: &[K], active: Option<usize>, capacity: usize, mode: Overflow) -> Strip {
    let n = keys.len();
    let cap = capacity.max(1);
    let active = active.filter(|a| *a < n);
    if mode == Overflow::Compact || n <= cap {
        return Strip { slots: (0..n).map(Some).collect(), members: vec![1; n], shown: n };
    }
    // Unités affichables : chaque onglet, ou (regroupement) chaque session,
    // dans l'ordre de première apparition.
    let mut units: Vec<Vec<usize>> = Vec::new();
    for (i, k) in keys.iter().enumerate() {
        let same = if mode == Overflow::Group {
            units.iter_mut().find(|u| u.first().and_then(|f| keys.get(*f)) == Some(k))
        } else {
            None
        };
        match same {
            Some(u) => u.push(i),
            None => units.push(vec![i]),
        }
    }
    // Surplus dans la liste ; l'unité de l'onglet actif prend la dernière place.
    let active_unit = active.and_then(|a| units.iter().position(|u| u.contains(&a)));
    let mut visible: Vec<usize> = (0..units.len().min(cap)).collect();
    if let Some(au) = active_unit.filter(|au| *au >= cap) {
        if let Some(last) = visible.last_mut() {
            *last = au;
        }
    }
    let mut out = Strip { slots: vec![None; n], members: vec![0; n], shown: visible.len() };
    for (slot, ui) in visible.iter().enumerate() {
        let Some(u) = units.get(*ui) else { continue };
        let rep = active.filter(|a| u.contains(a)).or_else(|| u.first().copied());
        if let Some(r) = rep {
            if let Some(s) = out.slots.get_mut(r) {
                *s = Some(slot);
            }
            if let Some(m) = out.members.get_mut(r) {
                *m = u.len();
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn shown_tabs(s: &Strip) -> Vec<usize> {
        let mut v: Vec<(usize, usize)> =
            s.slots.iter().enumerate().filter_map(|(i, x)| x.map(|slot| (slot, i))).collect();
        v.sort_unstable();
        v.into_iter().map(|(_, i)| i).collect()
    }

    #[test]
    fn v714_mode_from_stored_id() {
        assert_eq!(Overflow::from_id("list"), Overflow::List);
        assert_eq!(Overflow::from_id("compact"), Overflow::Compact);
        assert_eq!(Overflow::from_id("group"), Overflow::Group);
        for bad in ["", "Group", "groupe", "compact ", "\u{0}"] {
            assert_eq!(Overflow::from_id(bad), Overflow::List, "{bad:?}");
        }
    }

    #[test]
    fn v714_everything_fits_nothing_moves() {
        let k = ["a", "b", "a"];
        for mode in [Overflow::List, Overflow::Compact, Overflow::Group] {
            let s = strip(&k, Some(2), 3, mode);
            assert_eq!(shown_tabs(&s), vec![0, 1, 2], "{mode:?}");
            assert_eq!(s.members, vec![1, 1, 1]);
            assert_eq!(s.hidden(), 0);
        }
        assert_eq!(strip::<&str>(&[], None, 0, Overflow::List), Strip::default());
    }

    #[test]
    fn v714_list_hides_surplus_and_keeps_active() {
        let k = ["a", "b", "c", "d", "e", "f"];
        let s = strip(&k, Some(1), 3, Overflow::List);
        assert_eq!(shown_tabs(&s), vec![0, 1, 2]);
        assert_eq!(s.hidden(), 3);
        // Actif au-delà : dernière place.
        let s = strip(&k, Some(5), 3, Overflow::List);
        assert_eq!(shown_tabs(&s), vec![0, 1, 5]);
        assert_eq!(s.members, vec![1, 1, 0, 0, 0, 1]);
        // Aucun actif, actif hors bornes, capacité nulle (comptée 1).
        assert_eq!(shown_tabs(&strip(&k, None, 2, Overflow::List)), vec![0, 1]);
        assert_eq!(shown_tabs(&strip(&k, Some(99), 2, Overflow::List)), vec![0, 1]);
        assert_eq!(shown_tabs(&strip(&k, Some(4), 0, Overflow::List)), vec![4]);
    }

    #[test]
    fn v714_compact_never_hides() {
        let k = ["a"; 50];
        let s = strip(&k, Some(49), 2, Overflow::Compact);
        assert_eq!(s.shown, 50);
        assert_eq!(s.hidden(), 0);
    }

    #[test]
    fn v714_group_merges_sessions_when_full() {
        // RPI ×3, web ×2, db : 6 onglets, 4 places → 3 sessions.
        let k = ["rpi", "web", "rpi", "db", "web", "rpi"];
        let s = strip(&k, Some(2), 4, Overflow::Group);
        // Représentant : l'actif pour sa session, sinon le premier.
        assert_eq!(shown_tabs(&s), vec![2, 1, 3]);
        assert_eq!(s.members[2], 3);
        assert_eq!(s.members[1], 2);
        assert_eq!(s.members[3], 1);
        assert_eq!(s.members.iter().sum::<usize>(), 6, "tous représentés");
        assert_eq!(s.hidden(), 0, "aucun absent de la barre");
        // Encore trop de sessions : surplus dans la liste, session active visible.
        let s = strip(&k, Some(3), 2, Overflow::Group);
        assert_eq!(shown_tabs(&s), vec![0, 3]);
        assert_eq!(s.members[0], 3);
        assert_eq!(s.hidden(), 2, "web ×2 dans la liste");
    }

    #[test]
    fn v714_insert_index_maps_slots_to_order() {
        let k = ["a", "b", "c", "d", "e", "f"];
        let s = strip(&k, Some(5), 3, Overflow::List);
        assert_eq!(s.insert_index(0), 0);
        assert_eq!(s.insert_index(1), 1);
        assert_eq!(s.insert_index(2), 5, "avant l'actif épinglé");
        assert_eq!(s.insert_index(3), 6, "après le dernier affiché");
        assert_eq!(s.insert_index(usize::MAX), 6);
        let s = strip(&k, None, 3, Overflow::List);
        assert_eq!(s.insert_index(3), 3);
        assert_eq!(Strip::default().insert_index(7), 0);
    }

    /// Invariants sur toutes les combinaisons de taille, capacité, actif et mode.
    #[test]
    fn v714_invariants_exhaustive_small() {
        let pool = ["a", "b", "c", "a", "b", "d", "a", "e", "c", "f"];
        for n in 0..=pool.len() {
            let k = &pool[..n];
            for cap in 0..=n + 1 {
                for active in (0..=n).map(Some).chain([None]) {
                    for mode in [Overflow::List, Overflow::Compact, Overflow::Group] {
                        let s = strip(k, active, cap, mode);
                        let ctx = format!("n={n} cap={cap} active={active:?} {mode:?}");
                        assert_eq!((s.slots.len(), s.members.len()), (n, n), "{ctx}");
                        let mut seen: Vec<usize> = s.slots.iter().flatten().copied().collect();
                        seen.sort_unstable();
                        assert_eq!(seen, (0..s.shown).collect::<Vec<_>>(), "places 0..shown : {ctx}");
                        if mode != Overflow::Compact {
                            assert!(s.shown <= cap.max(1), "{ctx}");
                        }
                        if let Some(a) = active.filter(|a| *a < n) {
                            assert!(s.slots[a].is_some(), "actif affiché : {ctx}");
                        }
                        for i in 0..n {
                            assert_eq!(s.slots[i].is_some(), s.members[i] > 0, "{ctx}");
                        }
                        let represented: usize = s.members.iter().sum();
                        assert_eq!(s.hidden() + represented, n, "{ctx}");
                        if mode == Overflow::List {
                            assert_eq!(s.hidden(), n - s.shown, "{ctx}");
                        }
                        for slot in 0..=s.shown + 1 {
                            assert!(s.insert_index(slot) <= n, "{ctx}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn v714_large_input_bounded() {
        let k: Vec<usize> = (0..5000).map(|i| i % 7).collect();
        // 7 sessions : toutes représentées avec 7 places ; avec 5, deux en liste.
        let s = strip(&k, Some(4999), 7, Overflow::Group);
        assert_eq!(s.shown, 7);
        assert_eq!(s.members.iter().sum::<usize>(), 5000);
        let s = strip(&k, Some(4999), 5, Overflow::Group);
        assert_eq!(s.shown, 5);
        assert!(s.slots[4999].is_some(), "session active représentée par l'actif");
        assert_eq!(s.members[4999], 715, "1, 8, …, 4999");
        let s = strip(&k, Some(4999), 5, Overflow::List);
        assert_eq!(shown_tabs(&s), vec![0, 1, 2, 3, 4999]);
    }
}
