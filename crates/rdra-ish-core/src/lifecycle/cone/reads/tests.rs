use super::*;
use crate::lifecycle::types::{Arith, ArithOp};
use std::cell::RefCell;

/// The values the cells of a state and its successor take in one run, chosen as `eval_on`
/// first asks for each, and the choices made on the way: which value, of how many.
#[derive(Default)]
struct Path {
    /// How many values each cell's domain has.
    values: [u8; WIDTH],
    cells: [[Option<u8>; WIDTH]; 2],
    choices: Vec<(u8, u8)>,
    made: usize,
}

impl Path {
    fn read(&mut self, side: usize, at: usize) -> u8 {
        *self.cells[side][at].get_or_insert_with(|| {
            if self.made == self.choices.len() {
                self.choices.push((0, self.values[at]));
            }
            self.made += 1;
            self.choices[self.made - 1].0
        })
    }

    /// The next path in order: the last choice that has another value takes it.
    fn next(&mut self) -> bool {
        self.cells = Default::default();
        self.made = 0;
        while let Some((value, of)) = self.choices.pop() {
            if value + 1 < of {
                self.choices.push((value + 1, of));
                return true;
            }
        }
        false
    }
}

struct Side<'p> {
    path: &'p RefCell<Path>,
    side: usize,
    named: &'p Named,
}

impl Cells for Side<'_> {
    fn cell(&self, at: usize) -> u8 {
        self.named.check(at);
        self.path.borrow_mut().read(self.side, at)
    }
}

/// Runs `pred` at every binding, on every state and successor, under the binder of `E` at each
/// slot when `under` says so, else under none, as a guard is read. Returns the runs, and whether the predicate held in some and failed in some.
fn check(ts: &TransitionSystem, pred: &Pred, under: bool) -> (usize, bool, bool) {
    let (mut runs, mut held, mut failed) = (0, false, false);
    let values = BYTE_VAR.map(|v| id8(ts.vars[v].domain.size(ts)));
    for bits in 0..if under { 8u8 } else { 4 } {
        let binding = [bits & 1, bits >> 1 & 1];
        let outer: &[u8] = if under { &[bits >> 2] } else { &[] };
        let named = Named::of(ts, pred, &binding, outer);
        let path = RefCell::new(Path {
            values,
            ..Path::default()
        });
        let side = |side| Side {
            path: &path,
            side,
            named: &named,
        };
        let (state, next) = (side(0), side(1));
        loop {
            let mut env = EnvOn {
                params: &binding,
                bound: outer.to_vec(),
                next: Some(&next),
            };
            let holds = ts.eval_on(pred, &state, &mut env);
            held |= holds;
            failed |= !holds;
            runs += 1;
            if !path.borrow_mut().next() {
                break;
            }
        }
    }
    (runs, held, failed)
}

fn check_all(what: &str, preds: impl IntoIterator<Item = Pred>) {
    check_each(what, preds, true);
}

fn check_each(what: &str, preds: impl IntoIterator<Item = Pred>, under: bool) {
    let ts = system();
    let (mut count, mut runs, mut both) = (0, 0, 0);
    for pred in preds {
        let (r, held, failed) = check(&ts, &pred, under);
        count += 1;
        runs += r;
        both += usize::from(held && failed);
    }
    println!("{what}: {count} predicates, {runs} runs, {both} of both values");
    assert!(both > 0, "{what}");
}

/// Every slot a term can read under the binders `bound`.
fn slots(bound: &[EntId]) -> Vec<Term> {
    let rows = [
        (At::Param(0), E),
        (At::Param(1), P),
        (At::Next(0), E),
        (At::Next(1), P),
    ];
    let binders = bound
        .iter()
        .enumerate()
        .map(|(b, e)| (At::Bound(id8(b)), *e));
    rows.into_iter()
        .chain(binders)
        .flat_map(|(at, e)| vars_of(e).iter().map(move |&var| Term::Slot { var, at }))
        .collect()
}

/// The slots, the clock, and a literal, an integer and a slot index of a few values.
fn terms(bound: &[EntId]) -> Vec<Term> {
    let mut out = slots(bound);
    out.push(Term::Now);
    out.extend([0, 1, 255].map(|v| Term::Lit(Value(v))));
    out.extend([-1, 1, 4].map(Term::Int));
    out.extend([At::Param(0), At::Next(1), At::Bound(0)].map(Term::Index));
    out
}

const OPS: [CmpOp; 6] = [
    CmpOp::Eq,
    CmpOp::Ne,
    CmpOp::Lt,
    CmpOp::Le,
    CmpOp::Gt,
    CmpOp::Ge,
];

fn comparisons(bound: &[EntId], ops: &[CmpOp]) -> Vec<Pred> {
    let terms = terms(bound);
    let mut out = Vec::new();
    for a in &terms {
        for b in &terms {
            out.extend(ops.iter().map(|op| Pred::Cmp(a.clone(), *op, b.clone())));
        }
    }
    out
}

/// One comparison for each cell a term can read: a slot or the clock with 1.
fn singles(bound: &[EntId]) -> Vec<Pred> {
    let read = slots(bound).into_iter().chain([Term::Now]);
    read.map(|t| Pred::Cmp(t, CmpOp::Eq, Term::Lit(Value(1))))
        .collect()
}

/// `body` under a quantifier of each kind over `entity`.
fn quantified(entity: EntId, body: &Pred) -> [Pred; 4] {
    let body = || Box::new(body.clone());
    let count = |op, n| Pred::Count {
        entity,
        body: body(),
        op,
        n,
    };
    [
        Pred::Forall {
            entity,
            body: body(),
        },
        Pred::Exists {
            entity,
            body: body(),
        },
        count(CmpOp::Eq, 1),
        count(CmpOp::Le, 0),
    ]
}

/// `And` and `Or` of each pair of `parts`.
fn pairs(parts: &[Pred]) -> Vec<Pred> {
    let mut out = Vec::new();
    for a in parts {
        for b in parts {
            out.push(Pred::And(vec![a.clone(), b.clone()]));
            out.push(Pred::Or(vec![a.clone(), b.clone()]));
        }
    }
    out
}

#[test]
fn an_atom_reads_what_is_named() {
    let terms = terms(&[E]);
    let one = |a: &Term, b: &Term| Pred::In(a.clone(), vec![b.clone()]);
    let two = |a: &Term, b: &Term| Pred::In(a.clone(), vec![b.clone(), Term::Now]);
    let members =
        (terms.iter()).flat_map(|a| terms.iter().flat_map(move |b| [one(a, b), two(a, b)]));
    check_all("comparisons", comparisons(&[E], &OPS));
    check_all("memberships", members);
}

#[test]
fn a_connective_reads_what_is_named() {
    let atoms = singles(&[E]);
    check_all("pairs", pairs(&atoms));
    let not = |p: Pred| Pred::Not(Box::new(p));
    check_all("negated pairs", pairs(&atoms).into_iter().map(not));
}

#[test]
fn a_quantifier_reads_what_is_named() {
    for inner in [E, P] {
        let atoms = comparisons(&[E, inner], &[CmpOp::Eq, CmpOp::Lt]);
        check_all(
            "quantified comparisons",
            atoms.iter().flat_map(|a| quantified(inner, a)),
        );
    }
}

/// With no binder around the quantifier, `eval` keeps the slots in the thread's buffer.
#[test]
fn a_quantifier_of_a_guard_reads_what_is_named() {
    for inner in [E, P] {
        let bodies = pairs(&singles(&[inner]));
        let preds = bodies.iter().flat_map(|b| quantified(inner, b));
        check_each("quantified pairs of a guard", preds, false);
    }
}

#[test]
fn a_quantified_pair_reads_what_is_named() {
    for inner in [E, P] {
        let bodies = pairs(&singles(&[E, inner]));
        check_all(
            "quantified pairs",
            bodies.iter().flat_map(|b| quantified(inner, b)),
        );
    }
}

#[test]
fn a_nested_quantifier_reads_what_is_named() {
    for (outer, inner) in [(E, E), (E, P), (P, E), (P, P)] {
        let bodies = singles(&[E, outer, inner]);
        let nested = (bodies.iter())
            .flat_map(|b| quantified(inner, b))
            .flat_map(|b| quantified(outer, &b));
        check_all("nested quantifiers", nested);
    }
}

#[test]
fn arithmetic_reads_what_is_named() {
    let at = [At::Param(0), At::Next(0), At::Bound(0), At::Bound(1)];
    let ints = at.map(|at| Term::Slot { var: VarId(2), at });
    let numbers: Vec<_> = ints.into_iter().chain([Term::Now, Term::Int(2)]).collect();
    let arith = |lhs: &Term, rhs: &Term| {
        let (lhs, rhs) = (lhs.clone(), rhs.clone());
        Term::Arith(Box::new(Arith {
            column: String::new(),
            lhs,
            op: ArithOp::Add,
            rhs,
        }))
    };
    let mut preds = Vec::new();
    for a in &numbers {
        for b in &numbers {
            for c in &numbers {
                let whole = arith(&arith(a, b), c);
                let body = Pred::Cmp(whole, CmpOp::Lt, Term::Int(5));
                preds.push(Pred::Exists {
                    entity: E,
                    body: Box::new(body),
                });
            }
        }
    }
    check_all("arithmetic", preds);
}
