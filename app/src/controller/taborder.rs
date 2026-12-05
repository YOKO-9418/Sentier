//! V4 F — logique PURE de l'ordre des onglets d'un groupe (réordonner par
//! glisser, déplacer vers l'autre groupe). Invariants : l'ensemble des onglets
//! est conservé (aucun perdu, aucun doublon) ; l'onglet actif d'un groupe est
//! toujours l'un de ses onglets, ou `None` si le groupe est vide. Indices hors
//! bornes : refus sans effet (`false`).

/// Retire `id` de `order` ; l'actif passe au voisin (même position, sinon le
/// dernier) s'il s'agissait de lui. Renvoie l'ancienne position.
pub fn remove_id(order: &mut Vec<u64>, active: &mut Option<u64>, id: u64) -> Option<usize> {
    let i = order.iter().position(|x| *x == id)?;
    order.remove(i);
    if *active == Some(id) || active.is_some_and(|a| !order.contains(&a)) {
        *active = order.get(i.min(order.len().saturating_sub(1))).copied();
    }
    Some(i)
}

/// Insère `id` à la position `at` (bornée à la fin ; `None` = à la fin) et le
/// rend actif. Sans effet si `id` est déjà présent.
pub fn insert_id(order: &mut Vec<u64>, active: &mut Option<u64>, id: u64, at: Option<usize>) {
    if order.contains(&id) {
        return;
    }
    let at = at.map_or(order.len(), |a| a.min(order.len()));
    order.insert(at, id);
    *active = Some(id);
}

/// Réordonne : l'onglet en position `from` va AVANT l'onglet qui était en
/// position `to` (`to == len` : à la fin), comme le repère d'insertion du
/// glisser. Renvoie `true` si l'ordre a changé ; indices hors bornes : `false`.
pub fn reorder(order: &mut Vec<u64>, from: usize, to: usize) -> bool {
    if from >= order.len() || to > order.len() {
        return false;
    }
    let dest = if to > from { to - 1 } else { to };
    if dest == from {
        return false;
    }
    let id = order.remove(from);
    order.insert(dest, id);
    true
}

/// Déplace l'onglet `from` du groupe source vers le groupe destination, inséré
/// en `at` (`None` = à la fin) et rendu actif. Hors bornes : `false`.
pub fn move_to_group(
    src: (&mut Vec<u64>, &mut Option<u64>),
    dst: (&mut Vec<u64>, &mut Option<u64>),
    from: usize,
    at: Option<usize>,
) -> bool {
    let Some(id) = src.0.get(from).copied() else { return false };
    if dst.0.contains(&id) {
        return false;
    }
    remove_id(src.0, src.1, id);
    insert_id(dst.0, dst.1, id, at);
    true
}

/// Position d'insertion sous le pointeur dans une barre d'onglets de largeur
/// uniforme `tab_w` (pixels logiques), `x` mesuré depuis le début du contenu
/// (défilement compris) : 0..=n. Valeurs hostiles (NaN, négatives, énormes)
/// bornées.
#[must_use]
pub fn insertion_index(x: f32, tab_w: f32, n: usize) -> usize {
    if !x.is_finite() || !tab_w.is_finite() || tab_w <= 0.0 || x <= 0.0 {
        return 0;
    }
    let slots = (x / tab_w + 0.5).floor();
    if slots >= n as f32 {
        n
    } else {
        // `slots` est fini, ≥ 0 et < n : conversion sûre.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let s = slots as usize;
        s.min(n)
    }
}

/// V7 F — ordre UNIQUE des sessions (consoles ET vues Fichiers) : celui de
/// l'affichage, groupe 1 puis groupe 2 (seulement en côte à côte, sinon le
/// groupe 2 n'est pas visible). Éléments : (groupe, position, identifiant).
#[must_use]
pub fn session_order(groups: &[&[u64]], second_visible: bool) -> Vec<(usize, usize, u64)> {
    groups
        .iter()
        .enumerate()
        .take(if second_visible { 2 } else { 1 })
        .flat_map(|(g, order)| order.iter().enumerate().map(move |(i, id)| (g, i, *id)))
        .collect()
}

/// V7 F — session suivante (`forward`) ou précédente, avec bouclage. `None`
/// (aucune action) s'il y a au plus UNE session ; sans session courante
/// connue : la première (suivante) ou la dernière (précédente).
#[must_use]
pub fn step(len: usize, current: Option<usize>, forward: bool) -> Option<usize> {
    if len <= 1 {
        return None;
    }
    let last = len - 1;
    Some(match (current.filter(|c| *c < len), forward) {
        (None, true) => 0,
        (None, false) => last,
        (Some(c), true) => {
            if c >= last {
                0
            } else {
                c + 1
            }
        }
        (Some(c), false) => {
            if c == 0 {
                last
            } else {
                c - 1
            }
        }
    })
}

/// V7 F — rang `n` (1 à 9, compté depuis 1) → position ; `None` hors bornes.
#[must_use]
pub fn nth(len: usize, n: usize) -> Option<usize> {
    (1..=len.min(9)).contains(&n).then(|| n - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// V7 F : ordre mixte console/Fichiers des deux groupes, bouclage, une
    /// seule session, rang hors bornes, valeurs hostiles.
    #[test]
    fn v7f_session_order_step_nth() {
        let a = [10u64, 11, 12];
        let b = [20u64, 21];
        let o = session_order(&[&a, &b], true);
        assert_eq!(o.iter().map(|x| x.2).collect::<Vec<_>>(), [10, 11, 12, 20, 21]);
        assert_eq!(o[3], (1, 0, 20));
        // Groupe 2 non visible (un seul groupe) : ignoré.
        assert_eq!(session_order(&[&a, &b], false).len(), 3);
        assert!(session_order(&[], true).is_empty());
        // Bouclage dans les deux sens.
        assert_eq!(step(5, Some(4), true), Some(0));
        assert_eq!(step(5, Some(0), false), Some(4));
        assert_eq!(step(5, Some(2), true), Some(3));
        assert_eq!(step(5, Some(2), false), Some(1));
        // Une seule session ou aucune : aucune action.
        assert_eq!(step(1, Some(0), true), None);
        assert_eq!(step(0, None, false), None);
        // Courante inconnue ou hors bornes.
        assert_eq!(step(3, None, true), Some(0));
        assert_eq!(step(3, None, false), Some(2));
        assert_eq!(step(3, Some(usize::MAX), true), Some(0));
        // Rang N.
        assert_eq!(nth(5, 1), Some(0));
        assert_eq!(nth(5, 5), Some(4));
        assert_eq!(nth(5, 6), None);
        assert_eq!(nth(5, 0), None);
        assert_eq!(nth(20, 9), Some(8));
        assert_eq!(nth(20, 10), None);
        assert_eq!(nth(0, 1), None);
        assert_eq!(nth(3, usize::MAX), None);
    }

    fn valid(order: &[u64], active: Option<u64>) -> bool {
        match active {
            None => order.is_empty(),
            Some(a) => order.contains(&a),
        }
    }

    #[test]
    fn reorder_basic_and_out_of_bounds() {
        let mut o = vec![1, 2, 3, 4];
        assert!(reorder(&mut o, 0, 2));
        assert_eq!(o, [2, 1, 3, 4]);
        assert!(reorder(&mut o, 3, 0));
        assert_eq!(o, [4, 2, 1, 3]);
        assert!(reorder(&mut o, 1, 4));
        assert_eq!(o, [4, 1, 3, 2]);
        // Même place : aucun changement.
        assert!(!reorder(&mut o, 1, 1));
        assert!(!reorder(&mut o, 1, 2));
        // Hors bornes.
        assert!(!reorder(&mut o, 4, 0));
        assert!(!reorder(&mut o, 0, 5));
        assert!(!reorder(&mut o, usize::MAX, usize::MAX));
        assert_eq!(o, [4, 1, 3, 2]);
        let mut empty: Vec<u64> = Vec::new();
        assert!(!reorder(&mut empty, 0, 0));
    }

    #[test]
    fn move_to_group_and_empty_group() {
        let (mut a, mut aa) = (vec![1, 2, 3], Some(2));
        let (mut b, mut ba) = (Vec::new(), None);
        assert!(move_to_group((&mut a, &mut aa), (&mut b, &mut ba), 1, None));
        assert_eq!((a.as_slice(), aa), (&[1, 3][..], Some(3)));
        assert_eq!((b.as_slice(), ba), (&[2][..], Some(2)));
        assert!(move_to_group((&mut a, &mut aa), (&mut b, &mut ba), 0, Some(0)));
        assert_eq!(b, [1, 2]);
        assert!(move_to_group((&mut a, &mut aa), (&mut b, &mut ba), 0, Some(99)));
        // Groupe source vidé : actif `None`.
        assert_eq!((a.as_slice(), aa), (&[][..], None));
        assert_eq!(b, [1, 2, 3]);
        // Hors bornes / groupe vide : refus.
        assert!(!move_to_group((&mut a, &mut aa), (&mut b, &mut ba), 0, None));
        assert!(!move_to_group((&mut b, &mut ba), (&mut a, &mut aa), 3, None));
        assert!(!move_to_group((&mut b, &mut ba), (&mut a, &mut aa), usize::MAX, Some(usize::MAX)));
    }

    #[test]
    fn insertion_index_bounds() {
        assert_eq!(insertion_index(0.0, 100.0, 3), 0);
        assert_eq!(insertion_index(49.0, 100.0, 3), 0);
        assert_eq!(insertion_index(51.0, 100.0, 3), 1);
        assert_eq!(insertion_index(260.0, 100.0, 3), 3);
        assert_eq!(insertion_index(1e30, 100.0, 3), 3);
        assert_eq!(insertion_index(-5.0, 100.0, 3), 0);
        assert_eq!(insertion_index(f32::NAN, 100.0, 3), 0);
        assert_eq!(insertion_index(50.0, 0.0, 3), 0);
        assert_eq!(insertion_index(50.0, f32::INFINITY, 3), 0);
        assert_eq!(insertion_index(500.0, 100.0, 0), 0);
    }

    /// Séquences aléatoires : permutation conservée, pas de doublon, actif valide.
    #[test]
    fn random_sequences_keep_invariants() {
        let mut x: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for round in 0..200 {
            let n = usize::try_from(next() % 12).unwrap();
            let all: Vec<u64> = (1..=n as u64).collect();
            let mut g = [(all.clone(), all.first().copied()), (Vec::new(), None)];
            for _ in 0..300 {
                let op = next() % 3;
                let gi = usize::try_from(next() % 2).unwrap();
                let i = usize::try_from(next() % 16).unwrap();
                let j = usize::try_from(next() % 16).unwrap();
                match op {
                    0 => {
                        reorder(&mut g[gi].0, i, j);
                    }
                    1 => {
                        let (l, r) = g.split_at_mut(1);
                        let (s, d) = if gi == 0 { (&mut l[0], &mut r[0]) } else { (&mut r[0], &mut l[0]) };
                        move_to_group((&mut s.0, &mut s.1), (&mut d.0, &mut d.1), i, Some(j));
                    }
                    _ => {
                        // Sélection d'un onglet (comme un clic) quand il existe.
                        if let Some(id) = g[gi].0.get(i).copied() {
                            g[gi].1 = Some(id);
                        }
                    }
                }
                let mut seen: Vec<u64> = g[0].0.iter().chain(g[1].0.iter()).copied().collect();
                seen.sort_unstable();
                assert_eq!(seen, all, "permutation perdue (tour {round})");
                assert!(valid(&g[0].0, g[0].1) && valid(&g[1].0, g[1].1), "actif invalide (tour {round})");
            }
        }
    }
}
