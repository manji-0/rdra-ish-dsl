//! The reference twin of the miner's record (`mine`). The fast path records each run on the
//! run's thread into sets of its own, with one buffer for the patterns it looks up, and merges
//! them in cone order (`Seen::merge`). The twin is the record as it was before: every run
//! folded into one `Seen` per system, run after run, on the calling thread, `record` moved
//! here unchanged. A `shadow` build runs it and panics when the two differ.

use crate::lifecycle::narrow::id8;
use std::collections::{BTreeMap, BTreeSet};

use crate::lifecycle::cone::{Cone, Target};
use crate::lifecycle::explore::ComponentRun;
use crate::lifecycle::restrict::Remap;
use crate::lifecycle::types::{EntId, VarId, VarKind};
use crate::lifecycle::TransitionSystem;

use super::{is_row_value, Atom, Pattern, Seen};

/// Holds `seen`, the merged sets of `runs`, to the serial fold of `record` over them.
pub(super) fn check(
    systems: &[&TransitionSystem],
    runs: &[(usize, Target, Cone, Remap, ComponentRun)],
    counted: &BTreeSet<VarId>,
    seen: &[Seen],
) {
    let mut serial: Vec<Seen> = systems.iter().map(|_| Seen::default()).collect();
    for (k, _, _, map, run) in runs {
        // At one row per entity, every row value goes with the one row of each other entity,
        // so the twin's ∀∃ guesses would be many and mostly false: they come from the run's.
        record(systems[*k], map, run, counted, *k == 0, &mut serial[*k]);
    }
    for (k, (fast, slow)) in seen.iter().zip(&serial).enumerate() {
        let differ = [
            ("rows", fast.rows == slow.rows),
            ("keys", fast.keys == slow.keys),
            ("siblings", fast.siblings == slow.siblings),
            ("families", fast.families == slow.families),
            ("exists", fast.exists == slow.exists),
        ]
        .into_iter()
        .filter(|(_, same)| !same)
        .map(|(name, _)| name)
        .collect::<Vec<_>>();
        assert!(
            differ.is_empty(),
            "shadow: mine's recorded sets of system {k} differ from the serial record in: {}",
            differ.join(", ")
        );
    }
    crate::shadow::compared(crate::shadow::Twin::MinedSeen);
}

/// What one cone's run reached, added to `seen` in `ts`'s ids. Families are kept only for the
/// keys in `counted`, the ones a guard counts children by, and ∀∃ facts only `with_exists`.
fn record(
    ts: &TransitionSystem,
    map: &Remap,
    run: &ComponentRun,
    counted: &BTreeSet<VarId>,
    with_exists: bool,
    seen: &mut Seen,
) {
    let back: BTreeMap<VarId, VarId> = ts
        .var_ids()
        .filter_map(|v| map.var_of(v).map(|s| (s, v)))
        .collect();
    let sys = &run.system;
    // Per sub entity: the whole system's entity and its row vars, sub and whole ids.
    let entities: Vec<(EntId, EntId, Vec<VarId>, Vec<VarId>)> = sys
        .entity_ids()
        .filter_map(|se| {
            let whole = ts.entity_ids().find(|e| map.ent_of(*e) == Some(se))?;
            let sub_vars: Vec<VarId> = sys
                .var_ids()
                .filter(|v| sys.var_entity(*v) == Some(se) && is_row_value(sys, *v))
                .collect();
            let whole_vars = sub_vars.iter().map(|v| back[v]).collect();
            Some((se, whole, sub_vars, whole_vars))
        })
        .collect();
    let pattern = |s: &crate::lifecycle::StateSlice, vars: &[VarId], slot: usize| -> Pattern {
        vars.iter().map(|v| s.get(sys, *v, slot).0).collect()
    };
    // Per row value some present row took (an atom, by index): the atoms of other entities
    // present in every state that showed it, in this cone, as bits.
    let mut universe: Vec<Atom> = Vec::new();
    let mut owner: Vec<usize> = Vec::new();
    let mut offsets: Vec<Vec<usize>> = Vec::new();
    if with_exists {
        for (i, (_, _, sub_vars, whole_vars)) in entities.iter().enumerate() {
            let mut of_entity = Vec::new();
            for (v, w) in sub_vars.iter().zip(whole_vars) {
                of_entity.push(universe.len());
                for x in 0..sys.var(*v).domain.size(sys) {
                    universe.push((*w, id8(x)));
                    owner.push(i);
                }
            }
            offsets.push(of_entity);
        }
    }
    let words = universe.len().div_ceil(64);
    let mut own = vec![vec![0u64; words]; entities.len()];
    for (a, i) in owner.iter().enumerate() {
        own[*i][a / 64] |= 1 << (a % 64);
    }
    let mut along: Vec<Option<Vec<u64>>> = vec![None; universe.len()];
    for s in &run.states {
        if with_exists {
            let mut bits = vec![0u64; words];
            for (i, (se, _, sub_vars, _)) in entities.iter().enumerate() {
                for slot in (0..sys.slots(*se)).filter(|&k| s.is_present(sys, *se, k)) {
                    for (j, v) in sub_vars.iter().enumerate() {
                        let a = offsets[i][j] + usize::from(s.get(sys, *v, slot).0);
                        bits[a / 64] |= 1 << (a % 64);
                    }
                }
            }
            for (wi, word) in bits.iter().enumerate() {
                let mut rest = *word;
                while rest != 0 {
                    let a = wi * 64 + rest.trailing_zeros() as usize;
                    rest &= rest - 1;
                    match &mut along[a] {
                        Some(w) => w.iter_mut().zip(&bits).for_each(|(x, y)| *x &= y),
                        none => {
                            let of_row = &own[owner[a]];
                            *none = Some(bits.iter().zip(of_row).map(|(x, m)| x & !m).collect());
                        }
                    }
                }
            }
        }
        for (se, whole, sub_vars, whole_vars) in &entities {
            for slot in (0..sys.slots(*se)).filter(|&k| s.is_present(sys, *se, k)) {
                seen.rows
                    .entry((*whole, whole_vars.clone()))
                    .or_default()
                    .insert(pattern(&s, sub_vars, slot));
            }
        }
        for o in sys.var_ids() {
            let VarKind::Owner { child, parent, .. } = sys.var(o).kind else {
                continue;
            };
            let (Some(c), Some(p)) = (
                entities.iter().find(|x| x.0 == child),
                entities.iter().find(|x| x.0 == parent),
            ) else {
                continue;
            };
            let pairs = seen.siblings.entry((back[&o], c.3.clone())).or_default();
            let linked: Vec<(usize, u8)> = (0..sys.slots(child))
                .filter(|&k| s.is_present(sys, child, k))
                .filter_map(|k| Some((k, sys.var(o).domain.slot(s.get(sys, o, k))?)))
                .collect();
            for (i, (k1, p1)) in linked.iter().enumerate() {
                for (k2, p2) in &linked[i + 1..] {
                    if p1 == p2 {
                        let (a, b) = (pattern(&s, &c.2, *k1), pattern(&s, &c.2, *k2));
                        pairs.insert((a.clone(), b.clone()));
                        pairs.insert((b, a));
                    }
                }
            }
            if counted.contains(&back[&o]) {
                let families = seen
                    .families
                    .entry((back[&o], c.3.clone(), p.3.clone()))
                    .or_default();
                for ps in (0..sys.slots(parent)).filter(|&k| s.is_present(sys, parent, k)) {
                    let mut kids: Vec<Pattern> = linked
                        .iter()
                        .filter(|(_, p)| usize::from(*p) == ps)
                        .map(|(k, _)| pattern(&s, &c.2, *k))
                        .collect();
                    kids.sort();
                    families.insert((pattern(&s, &p.2, ps), kids));
                }
            }
            for slot in (0..sys.slots(child)).filter(|&k| s.is_present(sys, child, k)) {
                let Some(ps) = sys.var(o).domain.slot(s.get(sys, o, slot)) else {
                    continue;
                };
                let ps = usize::from(ps);
                if !s.is_present(sys, parent, ps) {
                    continue;
                }
                seen.keys
                    .entry((back[&o], c.3.clone(), p.3.clone()))
                    .or_default()
                    .insert((pattern(&s, &c.2, slot), pattern(&s, &p.2, ps)));
            }
        }
    }
    if !with_exists {
        return;
    }
    let held: BTreeSet<VarId> = entities.iter().flat_map(|x| x.3.iter().copied()).collect();
    for (a, w) in along.iter().enumerate() {
        let Some(w) = w else { continue };
        let w: BTreeSet<Atom> = (0..universe.len())
            .filter(|b| w[b / 64] >> (b % 64) & 1 == 1)
            .map(|b| universe[b])
            .collect();
        let (vars, kept) = seen.exists.entry(universe[a]).or_default();
        // A value another cone kept stays only if this cone, when it holds its var, kept it
        // too; one this cone keeps joins only if no cone before held its var.
        kept.retain(|b| !held.contains(&b.0) || w.contains(b));
        kept.extend(w.into_iter().filter(|b| !vars.contains(&b.0)));
        vars.extend(held.iter().copied());
    }
}
