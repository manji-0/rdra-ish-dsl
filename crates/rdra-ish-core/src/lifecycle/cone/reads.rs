//! `pred_reads`, `pred_cells_at` and `pred_cells_bound` name every cell `eval` reads.
//!
//! `eval_on` sees a state only through `Cells::cell`, so two states that agree on the cells it
//! asks for give it one value: each answer it gets is the same in both, and so is the next cell
//! it asks for. What is left to check is that it asks only for the cells the three sets name.
//! One run shows that, where comparing two states takes two.
//!
//! - `tests` runs `eval_on` as compiled over every predicate of a list and every state of the
//!   system below, whose cells take each value of their domains. It takes the value of a cell
//!   when `eval_on` first asks for it, so it runs once per way the evaluation can go.
//! - `proofs` proves it with Kani for a predicate of each kind with symbolic leaves, every
//!   answer of a cell being any byte and every comparison either result (`compare` sees no
//!   state). It reads no domain.

use super::*;
use crate::lifecycle::expr::{Cells, EnvOn};
use crate::lifecycle::types::{
    Birth, Bounds, CmpOp, Domain, EntityDecl, Ints, ModelRef, Site, Start, Value, VarDecl,
};
use std::num::NonZeroU8;

const WIDTH: usize = 11;
/// The var each state byte belongs to.
const BYTE_VAR: [usize; WIDTH] = [0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5];
/// An entity with an existence, an Int column, a Bool column and an optional owner of `P`.
const E: EntId = EntId(0);
/// An entity with an existence alone.
const P: EntId = EntId(1);
const NOW: VarId = VarId(5);
const INT_MAX: u8 = 3;

/// `E` and `P`, two slots each, and a clock.
fn system() -> TransitionSystem {
    let two = NonZeroU8::new(2).unwrap();
    let mut ts = TransitionSystem::empty(Bounds::uniform(two, INT_MAX));
    let site = || Site::bare(ModelRef::Synthesized);
    let var = |kind, domain| VarDecl {
        kind,
        domain,
        base: Value(0),
        start: Start::Base,
        site: site(),
        ends: Vec::new(),
        numbers: Vec::new(),
    };
    let column = || VarKind::Column {
        entity: E,
        column: String::new(),
        lifecycle: true,
        variation: false,
    };
    let owner = VarKind::Owner {
        child: E,
        parent: P,
        fk: crate::model::FkId::at(0),
        role: None,
    };
    let instance = Domain::Instance {
        parent: P,
        optional: true,
    };
    ts.vars = vec![
        var(VarKind::Exists(E), Domain::Existence),
        var(VarKind::Exists(P), Domain::Existence),
        var(column(), Domain::Int(Ints::up_to(INT_MAX))),
        var(column(), Domain::Bool),
        var(owner, instance),
        var(VarKind::Now, Domain::Int(Ints::up_to(INT_MAX))),
    ];
    let entity = |exists, columns, owners| EntityDecl {
        key: Default::default(),
        id: String::new(),
        label: String::new(),
        birth: Birth::Created,
        slots: two,
        exists,
        columns,
        owners,
    };
    ts.entities = vec![
        entity(VarId(0), vec![VarId(2), VarId(3)], vec![VarId(4)]),
        entity(VarId(1), Vec::new(), Vec::new()),
    ];
    ts.now = Some(NOW);
    // The offsets `layout` gives; it drops the system's `Plans`, whose drop CBMC cannot bound.
    ts.offsets = vec![0, 2, 4, 6, 8, 10];
    ts.width = WIDTH;
    ts
}

/// The vars of an entity's slots.
fn vars_of(e: EntId) -> &'static [VarId] {
    if e == E {
        &[VarId(0), VarId(2), VarId(3), VarId(4)]
    } else {
        &[VarId(1)]
    }
}

/// The cells each of the three sets names, one flag per byte.
struct Named {
    vars: [bool; WIDTH],
    cells: [bool; WIDTH],
    bound: [bool; WIDTH],
}

struct Vars<'a>(&'a mut [bool; 6]);
impl Extend<VarId> for Vars<'_> {
    fn extend<I: IntoIterator<Item = VarId>>(&mut self, vars: I) {
        for v in vars {
            self.0[v.index()] = true;
        }
    }
}

struct Bytes<'a>(&'a mut [bool; WIDTH]);
impl Extend<usize> for Bytes<'_> {
    fn extend<I: IntoIterator<Item = usize>>(&mut self, cells: I) {
        for c in cells {
            self.0[c] = true;
        }
    }
}

impl Named {
    /// Of `pred` at `binding`, under the binders at the slots `bound`.
    fn of(ts: &TransitionSystem, pred: &Pred, binding: &[u8], bound: &[u8]) -> Named {
        let mut vars = [false; 6];
        ts.pred_reads(pred, &mut Vars(&mut vars));
        let v = |i: usize| vars[BYTE_VAR[i]];
        let mut named = Named {
            // Written out: a loop would set the unwind bound of every proof past the width.
            vars: [
                v(0),
                v(1),
                v(2),
                v(3),
                v(4),
                v(5),
                v(6),
                v(7),
                v(8),
                v(9),
                v(10),
            ],
            cells: [false; WIDTH],
            bound: [false; WIDTH],
        };
        ts.pred_cells_at(pred, binding, &mut Bytes(&mut named.cells));
        ts.pred_cells_bound(pred, binding, bound, &mut Bytes(&mut named.bound));
        named
    }

    fn check(&self, at: usize) {
        assert!(self.vars[at], "`pred_reads` leaves out a cell `eval` reads");
        assert!(
            self.cells[at],
            "`pred_cells_at` leaves out a cell `eval` reads"
        );
        assert!(
            self.bound[at],
            "`pred_cells_bound` leaves out a cell `eval` reads"
        );
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;
    use crate::lifecycle::expr::{compare, Operand};

    /// A state whose every cell is any byte each time it is read: more than any state does.
    struct AnyState<'n>(&'n Named);

    impl Cells for AnyState<'_> {
        fn cell(&self, at: usize) -> u8 {
            self.0.check(at);
            kani::cover!(true, "a cell is read");
            kani::any()
        }
    }

    /// Either result. `compare` takes two operands and no state.
    fn either(_: &Operand, _: CmpOp, _: &Operand) -> bool {
        kani::any()
    }

    fn below(n: usize) -> usize {
        let k: usize = kani::any();
        kani::assume(k < n);
        k
    }

    fn any_slot() -> u8 {
        id8(below(2))
    }

    /// A param of `E`, a param of `P`, their successor rows, or a binder, with its entity.
    fn any_at(bound: &[EntId]) -> (At, EntId) {
        let p = below(2);
        let of = if p == 0 { E } else { P };
        match kani::any::<u8>() % 3 {
            0 => (At::Param(id8(p)), of),
            1 => (At::Next(id8(p)), of),
            _ => {
                let b = below(bound.len());
                (At::Bound(id8(b)), bound[b])
            }
        }
    }

    fn any_term(bound: &[EntId]) -> Term {
        match kani::any::<u8>() % 5 {
            0 => {
                let (at, e) = any_at(bound);
                let vars = vars_of(e);
                Term::Slot {
                    var: vars[below(vars.len())],
                    at,
                }
            }
            1 => Term::Lit(Value(kani::any())),
            2 => Term::Int(kani::any()),
            3 => Term::Index(any_at(bound).0),
            _ => Term::Now,
        }
    }

    fn any_cmp(bound: &[EntId]) -> Pred {
        Pred::Cmp(any_term(bound), CmpOp::Eq, any_term(bound))
    }

    /// `eval_on` of `pred`, under one binder of `E`, asks only for cells the three sets name.
    fn reads_what_is_named(pred: Pred) {
        let ts = system();
        let binding = [any_slot(), any_slot()];
        let outer = [any_slot()];
        let named = Named::of(&ts, &pred, &binding, &outer);
        let (state, next) = (AnyState(&named), AnyState(&named));
        let mut env = EnvOn {
            params: &binding,
            bound: vec![outer[0]],
            next: Some(&next),
        };
        let holds = ts.eval_on(&pred, &state, &mut env);
        kani::cover!(holds);
        kani::cover!(!holds);
        std::mem::forget((pred, ts, env));
    }

    #[kani::proof]
    #[kani::unwind(3)]
    #[kani::stub(compare, either)]
    fn an_atom_reads_what_is_named() {
        reads_what_is_named(any_cmp(&[E]));
        reads_what_is_named(Pred::In(any_term(&[E]), vec![]));
        reads_what_is_named(Pred::In(any_term(&[E]), vec![any_term(&[E])]));
        kani::cover!(true, "harness end");
    }

    #[kani::proof]
    #[kani::unwind(3)]
    #[kani::stub(compare, either)]
    fn a_connective_reads_what_is_named() {
        reads_what_is_named(Pred::Not(Box::new(any_cmp(&[E]))));
        reads_what_is_named(Pred::And(vec![any_cmp(&[E])]));
        reads_what_is_named(Pred::Or(vec![any_cmp(&[E])]));
        kani::cover!(true, "harness end");
    }

    #[kani::proof]
    #[kani::unwind(3)]
    #[kani::stub(compare, either)]
    fn a_quantifier_reads_what_is_named() {
        reads_what_is_named(Pred::Forall {
            entity: E,
            body: Box::new(any_cmp(&[E, E])),
        });
        reads_what_is_named(Pred::Exists {
            entity: P,
            body: Box::new(any_cmp(&[E, P])),
        });
        reads_what_is_named(Pred::Count {
            entity: E,
            body: Box::new(any_cmp(&[E, E])),
            op: CmpOp::Ge,
            n: 1,
        });
        kani::cover!(true, "harness end");
    }
}

#[cfg(test)]
mod tests;
