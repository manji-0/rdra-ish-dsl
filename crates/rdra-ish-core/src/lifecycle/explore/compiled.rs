//! Predicates compiled for the state layout of one system (#938): what `TransitionSystem::eval`
//! answers, without walking the `Pred` tree. BFS reads through them the guards the row tests
//! leave (`Plan`, `plan.rs`) and the rules (`Rules`, below).
//!
//! `Compiled::of` rewrites a predicate in three ways, none of which changes its value:
//!
//! - **Negation goes inward.** `¬∃x. p` becomes `∀x. ¬p`, and De Morgan's laws do the same for
//!   `And` and `Or`, so a negation is left on the atoms alone, where it flips a table.
//! - **An atom becomes a table.** An atom compares two values, each a byte of the state or the
//!   slot of a binding, or arithmetic over some. When it reads at most two bytes, its answers for
//!   every such byte, or pair of bytes, are worked out once by `compare`, which `eval` calls too,
//!   so table and tree agree by construction. Arithmetic over more is worked out when read.
//! - **A condition leaves a quantifier that does not bind what it reads.** `∃x. (p ∧ q(x))` is
//!   `p ∧ ∃x. q(x)`, and `∀x. (p ∨ q(x))` is `p ∨ ∀x. q(x)`, over no rows too. A rule along a
//!   chain of owners is built as nested quantifiers around one conjunction; this way each link
//!   is read as soon as its rows are bound, and prunes the rows below it.
//!
//! The parts of an `And` or an `Or` are read cheapest first. No part has an effect, so the
//! order changes no answer.
//!
//! `eval` stays the definition: a build with the `shadow` feature holds every answer to it, and
//! `tests.rs` random predicates. The closure check (claim N5 of docs/theory/claims.md) reads the rules by
//! `eval` alone, in every build.

use crate::lifecycle::expr::{
    calculated, compare, compare_numbers, ordered, Env, Operand, StateSlice,
};
use crate::lifecycle::types::{
    arith, ActId, AfterStep, ArithOp, At, CmpOp, Domain, EntId, Guard, Ints, Pred, Term, Value,
};
use crate::lifecycle::TransitionSystem;

/// The most binders a compiled predicate nests, the rule's own included. One with more is
/// left to `eval`.
const BOUND: usize = 16;

/// A predicate, compiled for the system it was compiled in.
pub(crate) struct Compiled(Body);

enum Body {
    Node(Node),
    /// Too deep (`BOUND`), or with a total in it: the rule's binders, and the predicate for `eval`.
    Tree(Box<[EntId]>, Pred),
}

enum Node {
    Const(bool),
    /// Bit `b` of `values` is the answer when `cell` reads `b`.
    Byte {
        cell: Cell,
        values: [u64; 4],
    },
    /// `values[a * cols + b]` is the answer when the cells read `a` and `b`.
    Pair {
        cells: [Cell; 2],
        cols: usize,
        values: Box<[bool]>,
    },
    /// The third cell reads the first plus the second, or less it, and `ints` holds the sum:
    /// the cases of `Sum::pred`, which are some 32,000 at `--int-range-max 255`.
    Sum {
        cells: [Cell; 3],
        minus: bool,
        ints: Ints,
    },
    /// `lhs op rhs` is `holds`: a comparison of arithmetic that reads more than two cells.
    Numbers {
        lhs: Num,
        op: CmpOp,
        rhs: Num,
        holds: bool,
    },
    All(Box<[Node]>),
    Any(Box<[Node]>),
    /// Over the present rows of an entity, each bound in turn as binder `bound`.
    Rows {
        exists: usize,
        slots: usize,
        bound: usize,
        over: Over,
        body: Box<Node>,
    },
}

/// A number a comparison reads; `None` is null.
enum Num {
    Fixed(i64),
    /// The number of `ints` at the byte, or at one less, 0 for null, when the column has a null.
    Cell {
        cell: Cell,
        nullable: bool,
        ints: Ints,
    },
    Arith(Box<(Num, ArithOp, Num)>),
}

impl Num {
    fn read(&self, read: &Read) -> Option<i64> {
        match self {
            Num::Fixed(n) => Some(*n),
            Num::Cell {
                cell,
                nullable,
                ints,
            } => usize::from(read.byte(*cell))
                .checked_sub(usize::from(*nullable))
                .map(|i| ints.at(i)),
            Num::Arith(a) => Some(arith(a.1, a.0.read(read)?, a.2.read(read)?)),
        }
    }

    fn cells(&self, out: &mut impl FnMut(&Cell)) {
        match self {
            Num::Fixed(_) => {}
            Num::Cell { cell, .. } => out(cell),
            Num::Arith(a) => {
                a.0.cells(out);
                a.2.cells(out);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Over {
    /// Every row meets the body.
    Every,
    /// Some row does.
    Some,
    /// The rows that do, counted.
    Count(CmpOp, u8),
}

/// Where an atom reads a byte.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cell {
    /// Of the state: at this offset.
    Fixed(usize),
    /// Of the state: at this offset and the slot bound here.
    State(usize, Slot),
    /// Of the successor: at this offset and the param's slot.
    Next(usize, u8),
    /// The slot itself.
    Index(Slot),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Param(u8),
    Bound(u8),
}

/// What a compiled predicate is read on.
struct Read<'a> {
    state: &'a [u8],
    next: Option<&'a [u8]>,
    params: &'a [u8],
    bound: [u8; BOUND],
}

impl Read<'_> {
    #[inline]
    fn slot(&self, slot: Slot) -> u8 {
        match slot {
            Slot::Param(p) => self.params[usize::from(p)],
            Slot::Bound(b) => self.bound[usize::from(b)],
        }
    }

    #[inline]
    fn byte(&self, cell: Cell) -> u8 {
        match cell {
            Cell::Fixed(at) => self.state[at],
            Cell::State(at, slot) => self.state[at + usize::from(self.slot(slot))],
            Cell::Next(at, p) => {
                let next = self.next.expect("a successor guard without a successor");
                next[at + usize::from(self.params[usize::from(p)])]
            }
            Cell::Index(slot) => self.slot(slot),
        }
    }
}

impl Node {
    fn holds(&self, read: &mut Read) -> bool {
        match self {
            Node::Const(holds) => *holds,
            Node::Byte { cell, values } => {
                let b = read.byte(*cell);
                values[usize::from(b >> 6)] >> (b & 63) & 1 == 1
            }
            Node::Pair {
                cells: [a, b],
                cols,
                values,
            } => {
                let (a, b) = (usize::from(read.byte(*a)), usize::from(read.byte(*b)));
                assert!(b < *cols, "a cell holds a value outside its domain");
                values[a * cols + b]
            }
            Node::Sum { cells, minus, ints } => {
                let cells = cells.map(|c| usize::from(read.byte(c)));
                let [before, amount, after] = cells.map(|i| ints.at(i));
                let sum = before + if *minus { -amount } else { amount };
                sum == after && cells[2] < ints.len()
            }
            Node::Numbers {
                lhs,
                op,
                rhs,
                holds,
            } => compare_numbers(lhs.read(read), *op, rhs.read(read)) == *holds,
            Node::All(parts) => parts.iter().all(|p| p.holds(read)),
            Node::Any(parts) => parts.iter().any(|p| p.holds(read)),
            Node::Rows {
                exists,
                slots,
                bound,
                over,
                body,
            } => {
                let state = read.state;
                let rows = (state[*exists..*exists + *slots].iter().zip(0u8..))
                    .filter(|(&e, _)| e == Value::PRESENT.0);
                let mut met = |slot: u8| {
                    read.bound[*bound] = slot;
                    body.holds(read)
                };
                match over {
                    Over::Every => rows.into_iter().all(|(_, s)| met(s)),
                    Over::Some => rows.into_iter().any(|(_, s)| met(s)),
                    Over::Count(op, n) => {
                        let count = rows.filter(|&(_, s)| met(s)).count();
                        ordered(count.cmp(&usize::from(*n)), *op)
                    }
                }
            }
        }
    }

    /// Whether it reads the slot of binder `bound`.
    fn names(&self, bound: usize) -> bool {
        let named = |c: &Cell| match c {
            Cell::State(_, s) | Cell::Index(s) => {
                matches!(s, Slot::Bound(b) if usize::from(*b) == bound)
            }
            Cell::Fixed(_) | Cell::Next(..) => false,
        };
        match self {
            Node::Const(_) => false,
            Node::Byte { cell, .. } => named(cell),
            Node::Pair { cells, .. } => cells.iter().any(named),
            Node::Sum { cells, .. } => cells.iter().any(named),
            Node::Numbers { lhs, rhs, .. } => {
                let mut any = false;
                for side in [lhs, rhs] {
                    side.cells(&mut |c| any |= named(c));
                }
                any
            }
            Node::All(parts) | Node::Any(parts) => parts.iter().any(|p| p.names(bound)),
            Node::Rows { body, .. } => body.names(bound),
        }
    }

    /// The order parts are read in, cheapest first.
    fn cost(&self) -> usize {
        match self {
            Node::Const(_) => 0,
            Node::Byte { .. } => 1,
            Node::Pair { .. } => 2,
            Node::Sum { .. } | Node::Numbers { .. } => 3,
            Node::All(parts) | Node::Any(parts) => 2 + parts.iter().map(Node::cost).sum::<usize>(),
            Node::Rows { slots, body, .. } => 4 + slots * body.cost(),
        }
    }

    /// The conjunction (`all`) or disjunction of `parts`: nested ones of its kind flattened, a
    /// constant folded, the tables on one cell made one, the rest cheapest first.
    fn join(all: bool, parts: impl IntoIterator<Item = Node>) -> Node {
        let mut out: Vec<Node> = Vec::new();
        let mut left: Vec<Node> = parts.into_iter().collect();
        left.reverse();
        while let Some(part) = left.pop() {
            match part {
                Node::Const(c) if c == all => {}
                Node::Const(c) => return Node::Const(c),
                Node::All(inner) if all => left.extend(inner.into_vec().into_iter().rev()),
                Node::Any(inner) if !all => left.extend(inner.into_vec().into_iter().rev()),
                Node::Byte { cell, values } => {
                    let same = out.iter_mut().find_map(|n| match n {
                        Node::Byte { cell: c, values } if *c == cell => Some(values),
                        _ => None,
                    });
                    match same {
                        Some(held) => {
                            for (h, v) in held.iter_mut().zip(values) {
                                *h = if all { *h & v } else { *h | v };
                            }
                        }
                        None => out.push(Node::Byte { cell, values }),
                    }
                }
                part => out.push(part),
            }
        }
        out.sort_by_key(Node::cost);
        match out.len() {
            0 => Node::Const(all),
            1 => out.remove(0),
            _ if all => Node::All(out.into()),
            _ => Node::Any(out.into()),
        }
    }

    /// `∀` (`every`) or `∃` over the present rows of `entity`, each bound as `bound`, the
    /// parts of `body` that do not read the row taken out where the quantifier allows it.
    fn quantified(
        ts: &TransitionSystem,
        entity: EntId,
        bound: usize,
        every: bool,
        body: Node,
    ) -> Node {
        let parts = match body {
            Node::Any(parts) if every => parts.into_vec(),
            Node::All(parts) if !every => parts.into_vec(),
            body => vec![body],
        };
        let (mut inner, mut outer): (Vec<Node>, Vec<Node>) =
            parts.into_iter().partition(|p| p.names(bound));
        let body = Node::join(!every, inner.drain(..));
        // `∀x. true` holds and `∃x. false` fails over any rows; the other two ask for a row.
        outer.push(match body {
            Node::Const(c) if c == every => Node::Const(c),
            body => Node::rows(
                ts,
                entity,
                bound,
                if every { Over::Every } else { Over::Some },
                body,
            ),
        });
        Node::join(!every, outer)
    }

    fn rows(ts: &TransitionSystem, entity: EntId, bound: usize, over: Over, body: Node) -> Node {
        Node::Rows {
            exists: ts.offset(ts.entity(entity).exists),
            slots: ts.slots(entity),
            bound,
            over,
            body: Box::new(body),
        }
    }
}

/// Compiles the predicates of `ts`.
struct Compiler<'a> {
    ts: &'a TransitionSystem,
}

impl<'a> Compiler<'a> {
    /// `pred`, negated when `holds` is false, under `depth` binders; `None` past `BOUND`,
    /// and for a total.
    fn node(&self, pred: &Pred, holds: bool, depth: usize) -> Option<Node> {
        let join = |all: bool, parts: &[Pred]| {
            let parts: Option<Vec<Node>> =
                (parts.iter()).map(|p| self.node(p, holds, depth)).collect();
            Some(Node::join(all == holds, parts?))
        };
        let quantified = |entity: EntId, body: &Pred, every: bool| {
            let body = self.node(body, holds, self.binder(depth)?)?;
            Some(Node::quantified(
                self.ts,
                entity,
                depth,
                every == holds,
                body,
            ))
        };
        Some(match pred {
            Pred::True => Node::Const(holds),
            Pred::False => Node::Const(!holds),
            Pred::Not(inner) => self.node(inner, !holds, depth)?,
            Pred::And(parts) => join(true, parts)?,
            Pred::Or(parts) => join(false, parts)?,
            Pred::Forall { entity, body } => quantified(*entity, body, true)?,
            Pred::Exists { entity, body } => quantified(*entity, body, false)?,
            Pred::Count {
                entity,
                body,
                op,
                n,
            } => {
                let op = if holds { *op } else { negated(*op) };
                let body = self.node(body, true, self.binder(depth)?)?;
                Node::rows(self.ts, *entity, depth, Over::Count(op, *n), body)
            }
            // `eval` adds up.
            Pred::Total(_) => return None,
            Pred::Cmp(lhs, op, rhs) => self.atom(lhs, *op, rhs, holds),
            Pred::In(lhs, values) => {
                let parts = values.iter().map(|v| self.atom(lhs, CmpOp::Eq, v, holds));
                Node::join(!holds, parts)
            }
        })
    }

    /// The depth under one more binder.
    fn binder(&self, depth: usize) -> Option<usize> {
        (depth < BOUND).then_some(depth + 1)
    }

    /// `lhs op rhs`, negated when `holds` is false: the table of what `compare` says.
    fn atom(&self, lhs: &Term, op: CmpOp, rhs: &Term, holds: bool) -> Node {
        let mut cells: Vec<(Cell, usize)> = Vec::new();
        for (cell, size) in lhs
            .leaves()
            .chain(rhs.leaves())
            .filter_map(|t| self.cell(t))
        {
            if cells.iter().all(|(c, _)| *c != cell) {
                cells.push((cell, size));
            }
        }
        // What it says when the first cell reads `a` and the second `b`.
        let says = |a: u8, b: u8| {
            let first = cells.first().map(|c| c.0);
            let byte = |cell: Cell| if first == Some(cell) { a } else { b };
            compare(&self.operand(lhs, &byte), op, &self.operand(rhs, &byte)) == holds
        };
        match cells[..] {
            [] => Node::Const(says(0, 0)),
            [(cell, _)] => {
                let mut values = [0u64; 4];
                for b in (0..=u8::MAX).filter(|&b| says(b, 0)) {
                    values[usize::from(b >> 6)] |= 1 << (b & 63);
                }
                Node::Byte { cell, values }
            }
            [(a, rows), (b, cols)] => {
                let bytes = |n: usize| (0..=u8::MAX).take(n);
                Node::Pair {
                    cells: [a, b],
                    cols,
                    values: (bytes(rows))
                        .flat_map(|a| bytes(cols).map(move |b| (a, b)))
                        .map(|(a, b)| says(a, b))
                        .collect(),
                }
            }
            _ => Node::Numbers {
                lhs: self.number(lhs),
                op,
                rhs: self.number(rhs),
                holds,
            },
        }
    }

    /// `term`, a side of a comparison of arithmetic.
    fn number(&self, term: &Term) -> Num {
        match term {
            Term::Arith(a) => {
                Num::Arith(Box::new((self.number(&a.lhs), a.op, self.number(&a.rhs))))
            }
            Term::Int(n) => Num::Fixed(*n),
            Term::Slot { .. } | Term::Now | Term::Index(_) | Term::Lit(_) => Num::Cell {
                cell: self
                    .cell(term)
                    .expect("arithmetic is compared with numbers")
                    .0,
                nullable: matches!(term, Term::Slot { var, .. }
                    if matches!(self.ts.var(*var).domain, Domain::NullableInt(_))),
                ints: match term {
                    Term::Slot { var, .. } => self.ts.var(*var).domain.ints().cloned(),
                    _ => None,
                }
                .unwrap_or(Ints::up_to(u8::MAX)),
            },
        }
    }

    /// Where `term` reads its byte, and how many values the byte takes; `None` for a literal.
    fn cell(&self, term: &Term) -> Option<(Cell, usize)> {
        let slot = |at: &At| match at {
            At::Param(p) | At::Next(p) => Slot::Param(*p),
            At::Bound(b) => Slot::Bound(*b),
        };
        let var = |var| (self.ts.offset(var), self.ts.var(var).domain.size(self.ts));
        Some(match term {
            Term::Slot { var: v, at } => {
                let (offset, size) = var(*v);
                let cell = match at {
                    At::Next(p) => Cell::Next(offset, *p),
                    at => Cell::State(offset, slot(at)),
                };
                (cell, size)
            }
            Term::Index(at) => (Cell::Index(slot(at)), self.ts.most_slots()),
            Term::Now => {
                let (offset, size) = var(self.ts.now.expect("predicate reads now without a clock"));
                (Cell::Fixed(offset), size)
            }
            Term::Lit(_) | Term::Int(_) | Term::Arith(_) => return None,
        })
    }

    /// What `TransitionSystem::operand` reads for `term` where its cells hold what `byte` says.
    fn operand(&self, term: &Term, byte: &dyn Fn(Cell) -> u8) -> Operand<'a> {
        let read = || byte(self.cell(term).expect("the term reads a cell").0);
        match term {
            Term::Slot { var, .. } => {
                let domain: &'a Domain = &self.ts.var(*var).domain;
                Operand::Value(Value(read()), Some(domain))
            }
            Term::Lit(value) => Operand::Value(*value, None),
            Term::Int(n) => Operand::Number(*n),
            Term::Index(_) => Operand::Slot(read()),
            Term::Now => Operand::Number(i64::from(read())),
            Term::Arith(a) => calculated(
                a.op,
                &self.operand(&a.lhs, byte),
                &self.operand(&a.rhs, byte),
            ),
        }
    }
}

/// The comparison that holds of two counts exactly when `op` does not.
fn negated(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Eq => CmpOp::Ne,
        CmpOp::Ne => CmpOp::Eq,
        CmpOp::Lt => CmpOp::Ge,
        CmpOp::Ge => CmpOp::Lt,
        CmpOp::Gt => CmpOp::Le,
        CmpOp::Le => CmpOp::Gt,
    }
}

impl Compiled {
    /// The predicate of `guard`, a guard of an action of `ts`. A sum over Int slots is read as
    /// one, not in its cases.
    pub(crate) fn guard(ts: &TransitionSystem, guard: &Guard) -> Compiled {
        let compiler = Compiler { ts };
        let int = |t: &Term| match t {
            Term::Slot { var, .. } if matches!(ts.var(*var).domain, Domain::Int(_)) => {
                compiler.cell(t)
            }
            _ => None,
        };
        let sum = (guard.sum()).filter(|s| s.pred(s.ints(ts)) == guard.pred);
        let node = sum.and_then(|s| {
            let cells = [int(&s.before)?.0, int(&s.amount)?.0, int(&s.after)?.0];
            Some(Node::Sum {
                cells,
                minus: s.minus,
                ints: s.ints(ts).clone(),
            })
        });
        match node {
            Some(node) => Compiled(Body::Node(node)),
            None => Compiled::of(ts, &guard.pred),
        }
    }

    /// `pred`, a part of a guard of an action of `ts`.
    pub(crate) fn of(ts: &TransitionSystem, pred: &Pred) -> Compiled {
        Compiled::rule(ts, &[], pred)
    }

    /// `body` under `binders`, each over the present rows of its entity: it holds where
    /// `find_violation` finds nothing.
    fn rule(ts: &TransitionSystem, binders: &[EntId], body: &Pred) -> Compiled {
        let compiler = Compiler { ts };
        let node = (binders.len() <= BOUND)
            .then(|| compiler.node(body, true, binders.len()))
            .flatten();
        Compiled(match node {
            None => Body::Tree(binders.into(), body.clone()),
            Some(node) => Body::Node(
                (binders.iter().enumerate().rev()).fold(node, |node, (bound, &entity)| {
                    Node::quantified(ts, entity, bound, true, node)
                }),
            ),
        })
    }

    /// Whether it holds in `state` under `params`, `next` the successor it may read.
    #[inline]
    pub(crate) fn holds(
        &self,
        ts: &TransitionSystem,
        state: &StateSlice,
        params: &[u8],
        next: Option<&StateSlice>,
    ) -> bool {
        match &self.0 {
            Body::Node(node) => node.holds(&mut Read {
                state: &state.0,
                next: next.map(|n| &n.0),
                params,
                bound: [0; BOUND],
            }),
            Body::Tree(binders, pred) if binders.is_empty() => {
                let mut env = Env {
                    next,
                    ..Env::new(params)
                };
                ts.eval(pred, state, &mut env)
            }
            Body::Tree(binders, pred) => ts.find_violation(binders, pred, state, params).is_none(),
        }
    }
}

/// `TransitionSystem::eval` of a guard that reads the successor `next`. Of the cases of a sum it
/// evaluates the one that names what the first two slots hold: every other names another value of
/// one of them, and a sum has some 32,000 at `--int-range-max 255`.
#[cfg(any(test, feature = "shadow"))]
pub(super) fn eval_guard(
    ts: &TransitionSystem,
    guard: &Guard,
    state: &StateSlice,
    params: &[u8],
    next: &StateSlice,
) -> bool {
    let mut env = Env {
        next: Some(next),
        ..Env::new(params)
    };
    // `TransitionSystem::with_more_ints` widens the range of one action's guards alone: the cases
    // of another's sum are those of the narrower range.
    let (sum, cases) = match (guard.sum(), &guard.pred) {
        (Some(sum), Pred::Or(cases)) if cases.len() == sum.cases(sum.ints(ts)) => (sum, cases),
        _ => return ts.eval(&guard.pred, state, &mut env),
    };
    let read = |t: &Term| match t {
        Term::Slot {
            var,
            at: At::Param(p),
        } => state.get(ts, *var, usize::from(params[usize::from(*p)])),
        Term::Slot {
            var,
            at: At::Next(p),
        } => next.get(ts, *var, usize::from(params[usize::from(*p)])),
        _ => panic!("a sum reads slots of the step's rows"),
    };
    let case = sum.case(read(&sum.before).0, read(&sum.amount).0, sum.ints(ts));
    case.is_some_and(|i| ts.eval(&cases[i], state, &mut env))
}

/// `got`, what a compiled predicate said, held to `want`, what the tree says.
#[cfg(feature = "shadow")]
pub(crate) fn check(got: bool, want: bool, pred: &Pred, state: &StateSlice, params: &[u8]) {
    assert!(
        got == want,
        "shadow: Compiled::holds({pred:?}, params {params:?}) in state {:?}: {got}, eval {want}",
        &state.0
    );
    crate::shadow::compared(crate::shadow::Twin::CompiledPred);
}

/// What an after-assert asks of a step.
enum Post {
    Of(Compiled),
    /// Of the rows the pre-state says the step changed (`AfterStep::of`).
    Changed(AfterStep),
}

/// The rules one BFS run evaluates, compiled.
pub(super) struct Rules {
    /// Per invariant given to `of`, in its order.
    invariants: Box<[Compiled]>,
    /// Per action, each after-assert given to `of` that has a step of it: its place in that
    /// list, and the step's post.
    after: Box<[Vec<(usize, Post)>]>,
}

impl Rules {
    pub(super) fn of(ts: &TransitionSystem, invariants: &[usize], after: &[usize]) -> Rules {
        let mut by_action: Vec<Vec<(usize, Post)>> = Vec::new();
        by_action.resize_with(ts.actions.len(), Vec::new);
        for (k, &i) in after.iter().enumerate() {
            for step in &ts.after[i].steps {
                let post = match step.of {
                    Pred::True => Post::Of(Compiled::rule(ts, &step.binders, &step.post)),
                    _ => Post::Changed(step.clone()),
                };
                by_action[step.act.index()].push((k, post));
            }
        }
        Rules {
            invariants: (invariants.iter())
                .map(|&i| Compiled::rule(ts, &ts.invariants[i].binders, &ts.invariants[i].body))
                .collect(),
            after: by_action.into(),
        }
    }

    /// Whether the `k`th invariant, `ts.invariants[i]`, holds in `s`.
    pub(super) fn holds(
        &self,
        ts: &TransitionSystem,
        (k, i): (usize, usize),
        s: &StateSlice,
    ) -> bool {
        let holds = self.invariants[k].holds(ts, s, &[], None);
        #[cfg(feature = "shadow")]
        {
            let inv = &ts.invariants[i];
            let want = ts.find_violation(&inv.binders, &inv.body, s, &[]).is_none();
            check(holds, want, &inv.body, s, &[]);
        }
        let _ = i;
        holds
    }

    /// Whether an after-assert on `act` reads the state before the step (`AfterStep::of`).
    pub(super) fn reads_before(&self, act: ActId) -> bool {
        (self.after[act.index()].iter()).any(|(_, post)| matches!(post, Post::Changed(_)))
    }

    /// The places of the after-asserts that the step of `act` with `params` into `next` breaks,
    /// in order.
    pub(super) fn broken(
        &self,
        ts: &TransitionSystem,
        act: ActId,
        params: &[u8],
        s: &StateSlice,
        next: &StateSlice,
    ) -> Vec<usize> {
        let mut out: Vec<usize> = (self.after[act.index()].iter())
            .filter(|(_, post)| match post {
                Post::Of(post) => !post.holds(ts, next, params, None),
                Post::Changed(step) => ts.after_break(step, params, s, next).is_some(),
            })
            .map(|(k, _)| *k)
            .collect();
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests;
