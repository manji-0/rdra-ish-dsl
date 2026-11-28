//! The run-time certificate of step (a) of Lemma 6 of docs/theory/cones.md, the field `exact`
//! of `proofs/lean/RdraIsh/Restrict.lean::Lemma6Hyp`: the bit `Fold::holds` computes for a
//! `FoldKey::Param` fold at slot `c` of its key holds exactly when some binding of the
//! action's params, the key at `c`, puts each `T` param whose role needs a present row on one
//! and makes every folded guard true (`Lemma6Syntax.lean::holdsB`, the bit `exact_holdsB`
//! proves exact).
//!
//! For each such fold of the extended sub-lifecycle `X`, when its read projection is small,
//! the check enumerates it: every value of every slot of the vars `Fold::reads` names (the
//! other bytes at the cone's first initial state), times every slot of the key, at most
//! `MAX_POINTS` points. At each point it compares `holds_fast` with the spec below, and a
//! mismatch makes `reduced_with` decide the cone unreduced. One state buffer is rewritten in
//! place, so nothing is kept once the fold is done.
//!
//! The spec is transcribed from `holdsB`, not from `holds_fast` or its twin
//! (`fold/reference.rs`): the `T` params and whether each needs a present row are recomputed
//! from the action's roles and the split's `S_v`, not read from `Fold::t_params`; every
//! binding of the `T` params is walked by an odometer with the key pinned at `c`, and the
//! params outside `T` other than the key are left at slot 0, which `folded_names`
//! (`lemma6hyp.rs`) makes immaterial. It shares `eval`, `is_present`, `Fold::reads` (and so
//! `pred_reads`) and the domains' sizes with the code it checks.
//!
//! What the check leaves read from the code (and to the Kani harnesses of `fold.rs`):
//!
//! - a `Param` fold whose projection is past `MAX_POINTS` (`Seen::too_large`);
//! - node folds (`FoldKey::Linked`), whose bit `holds_fast` reads off the body `strip_links`
//!   made, so an evaluation of that body would repeat it (`Seen::linked`).
//!
//! For each group of folds that share a bit it also checks the bit's width: every fold of the
//! group is keyed over as many slots as the group's bit var has in `X` (`Clause::Width`), so
//! the disjunction `push_bits` takes over the group reads each fold at a slot of its own key.
//! The disjunction is `any` over folds each of which the enumeration certifies.

use std::fmt;

use super::extended::Extended;
use super::fold::{Fold, FoldKey};
use super::lemma6hyp::needs_present;
use super::split::Split;
use crate::lifecycle::expr::{Env, StateSlice};
use crate::lifecycle::narrow::id8;
use crate::lifecycle::TransitionSystem;

/// The most points (states of the projection times slots of the key) the check enumerates
/// for one fold.
pub(super) const MAX_POINTS: usize = 1 << 16;

/// What a fault breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::lifecycle) enum Clause {
    /// `holds_fast` and the spec differ at a point.
    Bit,
    /// A fold of a group is keyed over another number of slots than the group's bit var.
    Width,
}

/// One fault: the clause and what breaks it.
#[derive(Debug)]
pub(in crate::lifecycle) struct ExactFault {
    pub(in crate::lifecycle) clause: Clause,
    what: String,
}

impl fmt::Display for ExactFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let clause = match self.clause {
            Clause::Bit => "the bit",
            Clause::Width => "the bit's width",
        };
        write!(f, "Lemma 6, exact, {clause}: {}", self.what)
    }
}

/// What the check read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::lifecycle) struct Seen {
    /// `Param` folds whose projection was enumerated.
    pub(in crate::lifecycle) enumerated: usize,
    /// `Param` folds whose projection is past `MAX_POINTS`, left unchecked.
    pub(in crate::lifecycle) too_large: usize,
    /// Node folds, left unchecked.
    pub(in crate::lifecycle) linked: usize,
    /// Points compared, over the enumerated folds.
    pub(in crate::lifecycle) points: usize,
}

impl fmt::Display for Seen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "exact_enumerated={} exact_too_large={} exact_linked={}",
            self.enumerated, self.too_large, self.linked
        )
    }
}

/// The bit a fold computes at a slot of its key in a state: `Fold::holds_fast` in a run, a
/// planted one in a test.
pub(super) type Bit<'a> = &'a dyn Fn(&Fold, &StateSlice, u8) -> bool;

/// A `Param` fold's action, read for the spec: the key, the params that range (every `T`
/// param but the key, with its slots), and the params that must be on a present row.
struct Spec<'a> {
    fold: &'a Fold,
    key: usize,
    ranging: Vec<(usize, u8)>,
    present: Vec<usize>,
}

impl TransitionSystem {
    /// Every fault of the bits of `ext`, the extended sub-lifecycle `Extended::of` built from
    /// `split`, against step (a) of Lemma 6, with `bit` as each fold's bit (the module doc);
    /// empty when there is none. Also returns what it read.
    pub(super) fn exact_faults(
        &self,
        split: &Split,
        ext: &Extended,
        bit: Bit,
    ) -> (Vec<ExactFault>, Seen) {
        let mut out = Vec::new();
        let mut seen = Seen::default();
        let x = &ext.system;
        for (group, var) in ext.bits.iter().zip(&ext.bit_vars) {
            let width = x.slots_of(&x.var(*var).kind);
            for f in group {
                let slots = self.slots(f.key_entity(self));
                if slots != width {
                    out.push(ExactFault {
                        clause: Clause::Width,
                        what: format!(
                            "{}'s fold is keyed over {slots} slots, its bit var has {width}",
                            self.actions[f.act.index()].name
                        ),
                    });
                }
            }
        }
        let base: Vec<u8> = match self.initial_states().first() {
            Some(s) => s.0.to_vec(),
            None => vec![0; self.width],
        };
        for f in ext.bits.iter().flatten() {
            let FoldKey::Param(key) = f.key else {
                seen.linked += 1;
                continue;
            };
            // The projection: each slot of each var the bit reads, with its domain's size.
            let cells: Vec<(usize, usize)> = f
                .reads(self)
                .iter()
                .flat_map(|v| {
                    let var = self.var(*v);
                    let size = var.domain.size(self);
                    (0..self.slots_of(&var.kind)).map(move |k| (self.offset(*v) + k, size))
                })
                .collect();
            let a = &self.actions[f.act.index()];
            let key = usize::from(key);
            let key_slots = self.slots(a.params[key].entity);
            let points = (cells.iter().map(|(_, n)| *n))
                .try_fold(key_slots, |acc, n| acc.checked_mul(n))
                .filter(|p| *p <= MAX_POINTS);
            let Some(points) = points else {
                seen.too_large += 1;
                continue;
            };
            seen.enumerated += 1;
            seen.points += points;
            if points == 0 {
                continue;
            }
            let on_t = |e| !split.s.contains(&self.entity(e).exists);
            let spec = Spec {
                fold: f,
                key,
                ranging: (a.params.iter().enumerate())
                    .filter(|(j, p)| *j != key && on_t(p.entity))
                    .map(|(j, p)| (j, id8(self.slots(p.entity))))
                    .collect(),
                present: (a.params.iter().enumerate())
                    .filter(|(_, p)| on_t(p.entity) && needs_present(p.role))
                    .map(|(j, _)| j)
                    .collect(),
            };
            let mut state = base.clone();
            for (at, _) in &cells {
                state[*at] = 0;
            }
            let mut binding = vec![0u8; a.params.len()];
            'points: loop {
                let s = StateSlice::new(&state);
                for c in 0..id8(key_slots) {
                    let (got, want) = (bit(f, s, c), self.spec_bit(&spec, s, c, &mut binding));
                    if got != want {
                        out.push(ExactFault {
                            clause: Clause::Bit,
                            what: format!(
                                "{}'s bit at slot {c} is {got} where its fold's conditions give {want}, in state {:?}",
                                a.name, state
                            ),
                        });
                        break 'points;
                    }
                }
                // The next point: the cells as an odometer, the first one fastest.
                let mut i = 0;
                loop {
                    let Some(&(at, n)) = cells.get(i) else {
                        break 'points;
                    };
                    if usize::from(state[at]) + 1 < n {
                        state[at] += 1;
                        break;
                    }
                    state[at] = 0;
                    i += 1;
                }
            }
        }
        (out, seen)
    }

    /// `holdsB` of `spec`'s fold at slot `c` of its key in `s`: some binding with the key at
    /// `c` puts each param of `spec.present` on a present row and makes every folded guard
    /// true. `binding` is scratch, as long as the action's params.
    fn spec_bit(&self, spec: &Spec, s: &StateSlice, c: u8, binding: &mut [u8]) -> bool {
        let a = &self.actions[spec.fold.act.index()];
        binding.fill(0);
        binding[spec.key] = c;
        loop {
            let present = (spec.present.iter())
                .all(|&j| s.is_present(self, a.params[j].entity, usize::from(binding[j])));
            if present
                && spec.fold.guards.iter().all(|&g| {
                    let mut env = Env::new(binding);
                    self.eval(&a.guards[g].pred, s, &mut env)
                })
            {
                return true;
            }
            let mut i = 0;
            loop {
                let Some(&(j, n)) = spec.ranging.get(i) else {
                    return false;
                };
                if binding[j] + 1 < n {
                    binding[j] += 1;
                    break;
                }
                binding[j] = 0;
                i += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::num::NonZeroU8;

    use super::{Clause, Fold, FoldKey, Seen};
    use crate::lifecycle::cone::Seed;
    use crate::lifecycle::explore::symmetry::witnesses::dropping;
    use crate::lifecycle::explore::Caps;
    use crate::lifecycle::expr::{Env, StateSlice};
    use crate::lifecycle::narrow::id8;
    use crate::lifecycle::reduce::extended::Extended;
    use crate::lifecycle::reduce::lemma6hyp::tests::cone_systems;
    use crate::lifecycle::types::Pred;
    use crate::lifecycle::TransitionSystem;

    /// A bug in the bit, one per clause of the spec.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    enum Bug {
        /// The key ranges like a free param, not pinned at the slot.
        KeyFree,
        /// No param needs a present row.
        NoPresence,
        /// Some folded guard holds, not every one.
        AnyGuard,
        /// Only the binding with every free `T` param at slot 0 is tried.
        FirstBinding,
    }

    const BUGS: [Bug; 4] = [
        Bug::KeyFree,
        Bug::NoPresence,
        Bug::AnyGuard,
        Bug::FirstBinding,
    ];

    /// The bit `holds_fast` computes, written out with `bug` planted.
    fn planted(bug: Bug, f: &Fold, ts: &TransitionSystem, s: &StateSlice, c: u8) -> bool {
        let FoldKey::Param(key) = f.key else {
            unreachable!("the check reads Param folds")
        };
        let a = &ts.actions[f.act.index()];
        let ranging: Vec<u8> = (f.t_params.iter().map(|(p, _)| *p))
            .filter(|p| *p != key || bug == Bug::KeyFree)
            .collect();
        let radix: Vec<usize> = (ranging.iter())
            .map(|p| ts.slots(a.params[usize::from(*p)].entity))
            .collect();
        let bindings = match bug {
            Bug::FirstBinding => 1,
            _ => radix.iter().product(),
        };
        let mut params = vec![0u8; a.params.len()];
        params[usize::from(key)] = c;
        (0..bindings).any(|n| {
            let mut rest = n;
            for (p, r) in ranging.iter().zip(&radix) {
                params[usize::from(*p)] = id8(rest % r);
                rest /= r;
            }
            let present = f.t_params.iter().all(|(p, must)| {
                !must
                    || bug == Bug::NoPresence
                    || s.is_present(
                        ts,
                        a.params[usize::from(*p)].entity,
                        usize::from(params[usize::from(*p)]),
                    )
            });
            let mut env = Env::new(&params);
            let mut held = (f.guards.iter()).map(|g| ts.eval(&a.guards[*g].pred, s, &mut env));
            present
                && match bug {
                    Bug::AnyGuard => held.any(|h| h),
                    _ => held.all(|h| h),
                }
        })
    }

    /// `sys` with the first folded guard of its first `Param` fold that has one conjoined
    /// with its negation, as a guard of its own: a fold of two guards, whose bit is false.
    fn with_negated_guard(
        sys: &TransitionSystem,
        seeds: &[Seed],
        inputs: bool,
    ) -> TransitionSystem {
        let mut out = sys.clone();
        let split = sys.split_with(seeds, inputs);
        let found = (split.folds.iter())
            .find(|f| matches!(f.key, FoldKey::Param(_)) && !f.guards.is_empty());
        if let Some(f) = found {
            let a = &mut out.actions[f.act.index()];
            let mut g = a.guards[f.guards[0]].clone();
            g.pred = Pred::Not(Box::new(g.pred));
            a.guards.push(g);
        }
        out
    }

    /// On the cones of `lemma6hyp`'s tests, with and without inputs, each also with a folded
    /// guard's negation added to its fold (`with_negated_guard`): `holds_fast` passes the
    /// check, which enumerates a fold with a free `T` param, one with a `T` param that must be
    /// on a present row, and one with two folded guards; each bug planted in the bit, and a
    /// bit var widened, fails the clause it breaks on some cone. Then one fault planted end to
    /// end: with the presence rule dropped (`fold_presence`), a reduced cone with a bit is
    /// decided unreduced.
    #[test]
    fn a_planted_fault_fails_the_clause_it_breaks() {
        let mut caught: BTreeSet<Bug> = BTreeSet::new();
        let mut width = false;
        let mut total = Seen::default();
        let (mut free, mut must, mut guards) = (false, false, false);
        for (cone, seeds) in cone_systems() {
            for inputs in [true, false] {
                for sys in [cone.clone(), with_negated_guard(&cone, &seeds, inputs)] {
                    let split = sys.split_with(&seeds, inputs);
                    if split.s.is_empty() || split.s.is_subset(&split.obs) {
                        continue;
                    }
                    let ext = Extended::of(&sys, &split);
                    let fast = |f: &Fold, s: &StateSlice, c: u8| f.holds_fast(&sys, s, c);
                    let (faults, seen) = sys.exact_faults(&split, &ext, &fast);
                    assert!(faults.is_empty(), "holds_fast passes: {faults:?}");
                    total.enumerated += seen.enumerated;
                    total.too_large += seen.too_large;
                    total.linked += seen.linked;
                    for f in ext.bits.iter().flatten() {
                        if let FoldKey::Param(key) = f.key {
                            free |= f.t_params.iter().any(|(p, _)| *p != key);
                            must |= f.t_params.iter().any(|(_, m)| *m);
                            guards |= f.guards.len() >= 2;
                        }
                    }
                    for bug in BUGS {
                        let bit = |f: &Fold, s: &StateSlice, c: u8| planted(bug, f, &sys, s, c);
                        let (faults, _) = sys.exact_faults(&split, &ext, &bit);
                        if faults.iter().any(|f| f.clause == Clause::Bit) {
                            caught.insert(bug);
                        }
                    }
                    let mut wide = Extended::of(&sys, &split);
                    if let Some(var) = wide.bit_vars.first().copied() {
                        let e = (wide.system.var(var).kind.entity()).expect("a bit var is per row");
                        let slots = &mut wide.system.entities[e.index()].slots;
                        *slots = NonZeroU8::new(slots.get() + 1).expect("one more slot");
                        let (faults, _) = sys.exact_faults(&split, &wide, &fast);
                        width |= faults.iter().any(|f| f.clause == Clause::Width);
                    }
                }
            }
        }
        assert!(total.enumerated > 0, "a fold is enumerated: {total:?}");
        assert!(
            free && must && guards,
            "free {free}, must {must}, two guards {guards}"
        );
        assert_eq!(caught, BUGS.into_iter().collect(), "every bug is caught");
        assert!(width, "a widened bit var is caught");

        let caps = Caps::new(usize::MAX, 200_000);
        let mut fell_back = 0;
        for (sys, seeds) in cone_systems() {
            let reduced = sys.reduced(&seeds, caps);
            if reduced.reduction().is_none_or(|r| r.bits.is_empty()) {
                continue;
            }
            if dropping("fold_presence", || sys.reduced(&seeds, caps)) == sys {
                fell_back += 1;
            }
        }
        assert!(fell_back > 0, "a reduced cone with a bit falls back");
    }
}
