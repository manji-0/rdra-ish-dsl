//! The ways an action's guards can hold at one binding, each learned as a group of its own
//! (`learn::Kind::Lifted`): rules L2 and L3 of the symbolic engine's design
//! (docs/design/symbolic-engine.md#witnesses-and-disjuncts).
//!
//! A guard reached from its root through `And`, `Or` and `Exists` only is the disjunction of
//! its ways: each multi-part `Or` holds when one of its parts does (L3), and an `Exists` whose
//! body reads no successor holds when its body does at some present slot of its entity, the
//! witness (L2). A way fixes a disjunct of each such `Or` and a witness of each such `Exists`,
//! and reads the cells of those alone: one slot of the witness's entity rather than every
//! slot. The moves of an action at a binding are the union of its ways' moves, each labelled
//! with the binding, so the relation, the set and its count do not change. Nothing is lifted
//! through `Not`, `Forall` or `Count`, whose ways are not a disjunction.

use crate::lifecycle::expr::{Env, StateSlice};
use crate::lifecycle::narrow::id8;
use crate::lifecycle::types::{Action, EntId, Pred};
use crate::lifecycle::TransitionSystem;

/// The most ways of one guard, past which it is read whole.
const MOST_SHAPES: usize = 16;

/// A part of a guard that a way reads as it is: `pred` with its first binders fixed at the
/// witnesses `chain` names, in binder order.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Conj {
    pred: Pred,
    chain: Vec<usize>,
}

/// A way a guard can hold, before its witnesses are fixed: the parts it reads, all of which
/// hold, and the witnesses they use, by index into the guard's `Shapes::ents`.
#[derive(Clone, Debug)]
struct Shape {
    conjs: Vec<Conj>,
    vars: Vec<usize>,
}

/// The ways of one guard: its shapes, and the entity of each lifted `Exists`.
struct Shapes {
    shapes: Vec<Shape>,
    ents: Vec<EntId>,
}

/// The parts of a guard that must hold one way, each with the slots of its first binders.
type Parts = Vec<(Pred, Vec<u8>)>;

/// One way the guards of an action hold at one binding, its witnesses fixed: per guard read
/// this way, the parts that must hold, each with its binders' slots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Way {
    guards: Vec<(usize, Parts)>,
    /// The witnesses: each an entity and the present slot it takes.
    witnesses: Vec<(EntId, u8)>,
}

impl Way {
    /// The witnesses, each an entity and the slot whose row it takes.
    pub(super) fn witnesses(&self) -> impl Iterator<Item = (EntId, u8)> + '_ {
        self.witnesses.iter().copied()
    }

    /// The parts of guard `g` that all hold this way, each with the slots of its first
    /// binders; `None` for a guard this way reads whole.
    pub(super) fn parts(&self, g: usize) -> Option<&[(Pred, Vec<u8>)]> {
        let (_, parts) = self.guards.iter().find(|(i, _)| *i == g)?;
        Some(parts)
    }

    /// Whether guard `g` holds this way in `s` (its successor `next`, for a post-state guard)
    /// under `params`, or `None` for a guard this way reads whole.
    pub(super) fn holds(
        &self,
        ts: &TransitionSystem,
        params: &[u8],
        g: usize,
        s: &StateSlice,
        next: Option<&StateSlice>,
    ) -> Option<bool> {
        let (_, conjs) = self.guards.iter().find(|(i, _)| *i == g)?;
        let present =
            (self.witnesses.iter()).all(|&(e, slot)| s.is_present(ts, e, usize::from(slot)));
        Some(
            present
                && conjs.iter().all(|(pred, bound)| {
                    let mut env = Env {
                        params,
                        bound: bound.clone(),
                        next,
                    };
                    ts.eval(pred, s, &mut env)
                }),
        )
    }

    /// The cells a step of `action` at `binding` reads this way: `step_cells`, with each guard
    /// it lifts read at its witnesses (`pred_cells_bound`) and the witnesses' existence.
    pub(super) fn cells(
        &self,
        ts: &TransitionSystem,
        action: &Action,
        binding: &[u8],
    ) -> Vec<usize> {
        let mut out = ts.step_cells_but(action, binding, |g| {
            self.guards.iter().any(|(i, _)| *i == g)
        });
        for (_, conjs) in &self.guards {
            for (pred, bound) in conjs {
                ts.pred_cells_bound(pred, binding, bound, &mut out);
            }
        }
        for &(e, slot) in &self.witnesses {
            out.push(ts.offset(ts.entity(e).exists) + usize::from(slot));
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// The ways `action`'s guards hold at a binding, at most `most` of them, or `None` when no
/// guard has more than one way or there would be more than `most`. A way fixes one shape of
/// each guard and a present-or-not slot of each witness its shapes use; the generator checks
/// presence (`Way::holds`).
pub(super) fn ways(ts: &TransitionSystem, action: &Action, most: usize) -> Option<Vec<Way>> {
    let per_guard: Vec<(usize, Shapes)> = (action.guards.iter().enumerate())
        .filter_map(|(g, guard)| {
            let mut ents = Vec::new();
            let shapes = shapes(&guard.pred, &[], &mut ents);
            let whole = shapes.len() == 1 && shapes[0].vars.is_empty();
            (!whole && shapes.len() <= MOST_SHAPES).then_some((g, Shapes { shapes, ents }))
        })
        .collect();
    if per_guard.is_empty() {
        return None;
    }
    // Every combination of one shape per guard, then every slot of each witness it uses.
    let mut out: Vec<Way> = vec![Way {
        guards: Vec::new(),
        witnesses: Vec::new(),
    }];
    for (g, Shapes { shapes, ents }) in &per_guard {
        let mut next = Vec::new();
        for way in &out {
            for shape in shapes {
                let mut slots: Vec<Vec<u8>> = vec![Vec::new()];
                for &v in &shape.vars {
                    slots = (slots.into_iter())
                        .flat_map(|prefix| {
                            (0..ts.slots(ents[v])).map(move |s| {
                                let mut p = prefix.clone();
                                p.push(id8(s));
                                p
                            })
                        })
                        .collect();
                }
                for at in slots {
                    // `at[i]` is the slot of witness `shape.vars[i]`.
                    let slot_of =
                        |v: usize| at[shape.vars.iter().position(|&x| x == v).expect("used")];
                    let mut w = way.clone();
                    let conjs = (shape.conjs.iter())
                        .map(|c| {
                            (
                                c.pred.clone(),
                                c.chain.iter().map(|&v| slot_of(v)).collect(),
                            )
                        })
                        .collect();
                    w.guards.push((*g, conjs));
                    w.witnesses
                        .extend(shape.vars.iter().map(|&v| (ents[v], slot_of(v))));
                    next.push(w);
                    if next.len() > most {
                        return None;
                    }
                }
            }
        }
        out = next;
    }
    Some(out)
}

/// The shapes of `pred` under the lifted binders `chain` (indices into `ents`, in binder
/// order): see the module comment.
fn shapes(pred: &Pred, chain: &[usize], ents: &mut Vec<EntId>) -> Vec<Shape> {
    let whole = || {
        vec![Shape {
            conjs: vec![Conj {
                pred: pred.clone(),
                chain: chain.to_vec(),
            }],
            vars: Vec::new(),
        }]
    };
    match pred {
        Pred::And(parts) => {
            let mut out = vec![Shape {
                conjs: Vec::new(),
                vars: Vec::new(),
            }];
            for part in parts {
                let theirs = shapes(part, chain, ents);
                out = (out.iter())
                    .flat_map(|a| {
                        theirs.iter().map(move |b| Shape {
                            conjs: a.conjs.iter().chain(&b.conjs).cloned().collect(),
                            vars: a.vars.iter().chain(&b.vars).copied().collect(),
                        })
                    })
                    .collect();
                if out.len() > MOST_SHAPES {
                    return whole();
                }
            }
            out
        }
        Pred::Or(parts) if parts.len() > 1 => {
            let out: Vec<Shape> = parts.iter().flat_map(|p| shapes(p, chain, ents)).collect();
            if out.len() > MOST_SHAPES {
                return whole();
            }
            out
        }
        Pred::Or(parts) if parts.len() == 1 => shapes(&parts[0], chain, ents),
        Pred::Exists { entity, body } if !body.reads_next() => {
            let v = ents.len();
            ents.push(*entity);
            let inner: Vec<usize> = chain.iter().copied().chain([v]).collect();
            let mut out = shapes(body, &inner, ents);
            for s in &mut out {
                s.vars.insert(0, v);
            }
            out
        }
        _ => whole(),
    }
}

#[cfg(test)]
mod tests {
    use super::shapes;
    use crate::lifecycle::types::{At, CmpOp, EntId, Pred, Term, VarId};

    const E: EntId = EntId(0);

    fn reads(at: At) -> Pred {
        Pred::Cmp(Term::Slot { var: VarId(0), at }, CmpOp::Eq, Term::Int(1))
    }

    fn exists(body: Pred) -> Pred {
        Pred::Exists {
            entity: E,
            body: Box::new(body),
        }
    }

    /// (shapes, witnesses per shape) of `pred`.
    fn of(pred: &Pred) -> Vec<usize> {
        shapes(pred, &[], &mut Vec::new())
            .iter()
            .map(|s| s.vars.len())
            .collect()
    }

    #[test]
    fn an_exists_reached_through_and_and_or_is_lifted() {
        assert_eq!(of(&exists(reads(At::Bound(0)))), [1]);
        let or = Pred::Or(vec![reads(At::Param(0)), exists(reads(At::Bound(0)))]);
        assert_eq!(of(&or), [0, 1]);
        let and = Pred::And(vec![reads(At::Param(0)), or]);
        assert_eq!(of(&and), [0, 1]);
        assert_eq!(of(&exists(exists(reads(At::Bound(1))))), [2]);
    }

    #[test]
    fn nothing_is_lifted_through_not_forall_count_or_a_successor() {
        let body = || Box::new(reads(At::Bound(0)));
        assert_eq!(of(&Pred::Not(Box::new(exists(reads(At::Bound(0)))))), [0]);
        assert_eq!(
            of(&Pred::Forall {
                entity: E,
                body: body()
            }),
            [0]
        );
        let count = Pred::Count {
            entity: E,
            body: body(),
            op: CmpOp::Ge,
            n: 1,
        };
        assert_eq!(of(&count), [0]);
        let next = Pred::And(vec![reads(At::Bound(0)), reads(At::Next(0))]);
        assert_eq!(of(&exists(next)), [0]);
    }
}
