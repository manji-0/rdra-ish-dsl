//! The kept set's inductiveness at one instance per entity, by enumeration and without z3
//! (docs/design/positive-verdicts.md, stage 4 (b)).
//!
//! A proof's kept set K (its proved rules and kept lemmas) is inductive relative to the
//! encoding: z3 found `Decl ∧ ⋀K ∧ Step_a ∧ ¬k'` unsatisfiable for every action `a` and every
//! `k` of K that `a` may break. `Decl` holds of the structure `𝔄(s)` (z3.md, Definition 1) of
//! every native state `s` of the domain, reached or not (each var in its domain, `nil` absent),
//! and the structures at one instance per entity, one slot and `nil` per sort, are among those
//! z3 ruled out. This check enumerates, at one instance (`twin`), the native states of the
//! domain where every formula of K holds as `Enc::holds` encodes it (by `eval_in`, as z3 reads
//! it), takes every native move from each, and evaluates K on the successor the same way. A
//! successor that breaks a formula, from a state where all of K holds, by a move that is one of
//! `Enc::step` (`step_tv::check_move` finds values for its fresh constants), is a model of a
//! query z3 answered `unsat`: a fault. A move that is no step of the encoding is an escape:
//! claim B1 is about reachable states, so the encoding need not over-approximate the native
//! step from a state no run reaches; an escape is counted, not a fault, and the check then
//! shows nothing about inductiveness.
//!
//! The states are not enumerated whole: one instance of a large sample has 2^55 to 2^136
//! states in its domain. K's inductiveness splits by action and formula. A move of `a` writes
//! only the vars `action_writes` names (checked in debug and `shadow` builds,
//! `moves.rs::check_writes`), so it breaks no formula that reads none of them, as Houdini's
//! `breaks` also assumes. Whether `a` moves from `s`, and what it writes, depends on `s` only
//! through the vars it reads (`reads`), and whether a formula `k` holds after the move on those
//! and the vars `k` reads (`formula_reads`, which `explored.rs` and Houdini's `breaks` read
//! too). So each slice `(a, S)`, with `S` the vars `a` reads and those of the formulas of K it
//! may break that the slice checks, is enumerated on its own: every assignment of the cells of
//! `S`, the other cells at base, under which each part of K (`conjuncts`) that reads only
//! cells of `S` holds, and, since a move of `a` binds every param to slot 0 at one instance,
//! each pre-state guard of `a` and each param's existence (`conditions`). That is a superset
//! of the projections onto `S` of K's states `a` moves from, so a slice takes every native
//! move of `a` from a state of K, up to the cells outside `S`. A successor that breaks a
//! formula there is a candidate only: the cells outside `S` are then searched for values under
//! which all of K holds (`components`), the move is taken again from that whole state, and
//! only a successor of it that breaks K is a fault or an escape. A candidate with no such
//! values is not a projection of a state of K and is dropped. One whose whole state does not
//! leave K is open: the slicing missed a read, which leaves the check incomplete.
//!
//! Each slice may visit `cap / slices` partial assignments, its searches for whole states
//! included; one that passes it stops and is not checked, so the check is complete only when
//! every slice finished. Every initial state at one instance must also satisfy K, which with a
//! complete check makes K, as encoded, an inductive invariant of the native system at one
//! instance: every state reachable there satisfies it, whatever z3 answered.

use super::step_tv::{check_move, prepared, start_choices, Model, Prepared};
use super::{Enc, Formula, Frame};
use crate::lifecycle::cone::VarSet;
use crate::lifecycle::expr::{Env, State, StateSlice};
use crate::lifecycle::prove::smt::eval::{eval_in, Val};
use crate::lifecycle::prove::smt::Expr;
use crate::lifecycle::prove::Inductive;
use crate::lifecycle::types::{Action, Effect, Pred, VarId, VarKind};
use crate::lifecycle::TransitionSystem;
use crate::parallel::{in_parallel, jobs};

/// The most partial assignments the check visits, shared evenly among its slices. One costs
/// 0.2 to 2 µs of CPU on the samples' kept sets; the largest slice of a sample's upper bound
/// of K visits 3,300 and the whole check 50,000 to 250,000 (docs/design/positive-verdicts.md,
/// stage 4), so the cap leaves every slice of the samples room, and bounds the check at 3 to
/// 30 s of CPU at those rates on any model.
pub(in crate::lifecycle::prove) const INDUCTIVE_NODES: usize = 1 << 24;

/// A debug build holds the search of a slice of at most this many assignments, pruned by the
/// conditions of a move, to the search without them.
#[cfg(debug_assertions)]
const TWIN_CELLS: u128 = 1 << 14;

/// The check runs only on a system with at most this many initial states at one instance.
const INITIAL_STATES: usize = 1 << 16;

/// What the check found: the faults, and what it read.
#[derive(Debug, Default)]
pub(in crate::lifecycle::prove) struct InductiveCheck {
    /// One line per formula a step from a state of K breaks, naming the step and the state.
    pub faults: Vec<String>,
    pub read: Inductive,
}

/// One byte of a state: its offset, var, and the size of its domain.
#[derive(Clone, Copy)]
struct Cell {
    at: usize,
    var: VarId,
    size: u16,
}

/// A slice: an action, the vars whose cells it enumerates, and the formulas of K it checks
/// after the move (indices into K).
struct Slice {
    action: usize,
    vars: VarSet,
    checks: Vec<usize>,
}

/// The kept set, encoded, with the vars each formula reads, and the parts the searches prune
/// by (`conjuncts`): each formula is the conjunction of its parts, so a state satisfies K
/// exactly when it satisfies every part, and a part reads fewer cells than its formula, so it
/// is decided sooner.
struct Kept<'k> {
    names: Vec<&'k str>,
    terms: Vec<Expr>,
    reads: Vec<VarSet>,
    parts: Vec<Expr>,
    part_reads: Vec<VarSet>,
    /// Per part, its value on every assignment of the cells it reads, when they have at most
    /// `TABLE_CELLS` assignments (`Table`).
    tables: Vec<Option<Table>>,
}

impl Kept<'_> {
    /// The first formula of `among` that does not hold in `s`.
    fn failing(&self, twin: &TransitionSystem, s: &StateSlice, among: &[usize]) -> Option<usize> {
        let at = Model::of(twin, s);
        among.iter().copied().find(|&k| {
            !matches!(
                eval_in(&self.terms[k], &at, &mut Vec::new()),
                Ok(Val::Bool(true))
            )
        })
    }
}

/// The most assignments of a part's cells its table holds.
const TABLE_CELLS: u128 = 1 << 10;

/// A part's value on every assignment of the cells it reads, filled once per proof by
/// `eval_in` with every other cell at base: a part reads only its cells, so the value is the
/// one `eval_in` gives on any state that agrees there. A search reads it in place of
/// evaluating the part on each assignment it visits.
struct Table {
    cells: Vec<Cell>,
    holds: Vec<bool>,
}

impl Table {
    fn of(twin: &TransitionSystem, part: &Expr, reads: &VarSet) -> Option<Table> {
        let cells = cells(twin, reads);
        let n = product(twin, reads);
        if n > TABLE_CELLS {
            return None;
        }
        let mut s = twin.base_state();
        let holds = (0..n as usize)
            .map(|i| {
                let mut rest = i;
                for c in cells.iter().rev() {
                    s.0[c.at] = u8::try_from(rest % usize::from(c.size)).expect("a byte");
                    rest /= usize::from(c.size);
                }
                matches!(
                    eval_in(part, &Model::of(twin, &s), &mut Vec::new()),
                    Ok(Val::Bool(true))
                )
            })
            .collect();
        Some(Table { cells, holds })
    }

    fn holds(&self, s: &StateSlice) -> bool {
        let i = self.cells.iter().fold(0usize, |i, c| {
            i * usize::from(c.size) + usize::from(s.0[c.at])
        });
        self.holds[i]
    }
}

/// The most parts one formula splits into; past it the formula stays whole.
const PARTS: usize = 64;

/// Formulas whose conjunction is `p`: a conjunction's conjuncts, a disjunction distributed
/// over its disjuncts' conjuncts, and a `Forall` over its body's; any other formula, or one
/// past `PARTS`, whole.
fn conjuncts(p: &Pred) -> Vec<Pred> {
    let out = match p {
        Pred::And(ps) => ps.iter().flat_map(conjuncts).collect(),
        Pred::Or(ps) => {
            let mut out: Vec<Vec<Pred>> = vec![Vec::new()];
            for q in ps {
                let cs = conjuncts(q);
                if out.len() * cs.len() > PARTS {
                    return vec![p.clone()];
                }
                out = out
                    .into_iter()
                    .flat_map(|d| {
                        cs.iter().map(move |c| {
                            let mut d = d.clone();
                            d.push(c.clone());
                            d
                        })
                    })
                    .collect();
            }
            out.into_iter().map(Pred::Or).collect()
        }
        Pred::Forall { entity, body } => conjuncts(body)
            .into_iter()
            .map(|b| Pred::Forall {
                entity: *entity,
                body: Box::new(b),
            })
            .collect(),
        _ => vec![p.clone()],
    };
    match out.len() > PARTS {
        true => vec![p.clone()],
        false => out,
    }
}

/// Checks K's inductiveness at one instance on `twin` (module doc), visiting at most `cap`
/// partial assignments.
pub(in crate::lifecycle::prove) fn inductive_faults(
    ts: &TransitionSystem,
    twin: &TransitionSystem,
    cap: usize,
    kept: &[(String, Formula)],
) -> InductiveCheck {
    let mut out = InductiveCheck::default();
    if twin.reduction().is_some() || twin.most_slots() != 1 || start_choices(twin) > INITIAL_STATES
    {
        return out;
    }
    let enc = Enc::of(ts);
    let mut terms = Vec::with_capacity(kept.len());
    let mut parts = Vec::new();
    let mut part_reads = Vec::new();
    for (_, f) in kept {
        // `step_faults` reports a formula that does not encode.
        let Ok(term) = enc.holds(f, Frame::Pre) else {
            return out;
        };
        let split: Vec<Formula> = conjuncts(&f.body)
            .into_iter()
            .map(|body| Formula {
                binders: f.binders.clone(),
                body,
                all_rows: f.all_rows,
            })
            .collect();
        match (split.iter())
            .map(|g| enc.holds(g, Frame::Pre))
            .collect::<Result<Vec<_>, _>>()
        {
            Ok(each) => {
                parts.extend(each);
                part_reads.extend(split.iter().map(|g| formula_reads(twin, g)));
            }
            Err(_) => {
                parts.push(term.clone());
                part_reads.push(formula_reads(twin, f));
            }
        }
        terms.push(term);
    }
    let tables = in_parallel(parts.iter().zip(&part_reads).collect(), jobs(), |(p, r)| {
        Table::of(twin, p, r)
    });
    let kept = Kept {
        names: kept.iter().map(|(n, _)| n.as_str()).collect(),
        terms,
        reads: kept.iter().map(|(_, f)| formula_reads(twin, f)).collect(),
        parts,
        part_reads,
        tables,
    };
    out.read.ran = true;
    let all: Vec<usize> = (0..kept.terms.len()).collect();
    for s in twin.initial_states() {
        if let Some(k) = kept.failing(twin, &s, &all) {
            out.read.broken += 1;
            out.faults.push(format!(
                "the kept formula `{}` does not hold in the initial state at one instance {}",
                kept.names[k],
                shown(twin, &s)
            ));
            return out;
        }
        out.read.initial += 1;
    }

    let slices = slices(twin, &kept);
    out.read.slices = slices.len();
    let limit = cap / slices.len().max(1);
    let steps = prepared(ts, twin);
    let conditions: Vec<Vec<(Test, VarSet)>> =
        twin.actions().iter().map(|a| conditions(twin, a)).collect();
    let ran = in_parallel(slices.iter().collect(), jobs(), |slice| {
        let run = Run {
            twin,
            kept: &kept,
            slice,
            steps: &steps,
            limit,
        };
        let found = run.go(&conditions[slice.action]);
        // The search pruned by the move's conditions against the one without them, on a slice
        // of at most `TWIN_CELLS` assignments and when both finished: a fault in both or
        // neither (each stops at its first, in its own order), and without one the same moves
        // and findings.
        #[cfg(debug_assertions)]
        if product(twin, &slice.vars) <= TWIN_CELLS {
            let plain = run.go(&[]);
            let name = &twin.actions()[slice.action].name;
            if found.finished && plain.finished {
                assert_eq!(
                    found.faults.is_empty(),
                    plain.faults.is_empty(),
                    "shadow: inductive_faults: the pruned search of a slice of {name} finds a fault the plain one does not, or the other way"
                );
                if found.faults.is_empty() {
                    assert_eq!(
                        (found.moves, found.escapes, found.open),
                        (plain.moves, plain.escapes, plain.open),
                        "shadow: inductive_faults: the pruned search of a slice of {name} differs from the plain one"
                    );
                }
            }
        }
        found
    });
    for r in ran {
        out.read.checked += usize::from(r.finished);
        out.read.broken += r.faults.len();
        out.faults.extend(r.faults);
        out.read.states += r.states;
        out.read.moves += r.moves;
        out.read.escapes += r.escapes;
        out.read.open += r.open;
    }
    out
}

/// What a formula reads: its vars and the existence of every entity it binds.
fn formula_reads(ts: &TransitionSystem, f: &Formula) -> VarSet {
    let mut out = VarSet::new();
    ts.pred_reads(&f.body, &mut out);
    out.extend(f.binders.iter().map(|e| ts.entity(*e).exists));
    out
}

/// Every var a move of `action` reads, on either state: the existence of each param's entity
/// (an existing row is present, a new one absent), every guard, every transition's source,
/// the clock it ticks, and what `action_reads` adds for marks and copies.
fn reads(ts: &TransitionSystem, action: &Action) -> VarSet {
    let mut out = ts.action_reads(action);
    out.extend(action.params.iter().map(|p| ts.entity(p.entity).exists));
    for g in &action.guards {
        ts.pred_reads(&g.pred, &mut out);
    }
    for eff in &action.effects {
        match eff {
            Effect::Transition { var, .. } => {
                out.insert(*var);
            }
            Effect::Tick => out.extend(ts.now()),
            _ => {}
        }
    }
    out
}

/// The cells of `vars`, in var order.
fn cells(ts: &TransitionSystem, vars: &VarSet) -> Vec<Cell> {
    let mut out = Vec::new();
    for &v in vars {
        let size = u16::try_from(ts.var(v).domain.size(ts)).unwrap_or(u16::MAX);
        let at = ts.offset(v);
        for slot in 0..ts.slots_of(&ts.var(v).kind) {
            out.push(Cell {
                at: at + slot,
                var: v,
                size,
            });
        }
    }
    out
}

/// How many assignments the cells of `vars` have.
fn product(ts: &TransitionSystem, vars: &VarSet) -> u128 {
    cells(ts, vars)
        .iter()
        .fold(1u128, |n, c| n.saturating_mul(u128::from(c.size)))
}

/// Per action, the formulas of K it may break, grouped into slices: the formula whose vars
/// with the action's have the most assignments first, then each joins a slice of the action
/// whose vars hold its own, or starts one (module doc).
fn slices(ts: &TransitionSystem, kept: &Kept) -> Vec<Slice> {
    let mut out: Vec<Slice> = Vec::new();
    for (a, action) in ts.actions().iter().enumerate() {
        let writes = ts.action_writes(action);
        let base = reads(ts, action);
        let mut broken: Vec<(usize, VarSet)> = (0..kept.terms.len())
            .filter(|&k| kept.reads[k].iter().any(|v| writes.contains(v)))
            .map(|k| {
                let mut vars = base.clone();
                vars.extend(kept.reads[k].iter().copied());
                (k, vars)
            })
            .collect();
        broken.sort_by_cached_key(|(k, vars)| (std::cmp::Reverse(product(ts, vars)), *k));
        let first = out.len();
        for (k, vars) in broken {
            match out[first..].iter_mut().find(|s| vars.is_subset(&s.vars)) {
                Some(s) => s.checks.push(k),
                None => out.push(Slice {
                    action: a,
                    vars,
                    checks: vec![k],
                }),
            }
        }
    }
    out
}

/// A test of a partial state: a part of a formula of K, as the encoding reads it, or, in a
/// slice, a condition of every move of its action at one instance, where each param binds
/// slot 0 (`bindings`): its row's existence as the param's role binds it
/// (`ParamRole::binds_exists`), or a guard on the pre-state (`pre_guards_hold`).
#[derive(Clone, Copy)]
enum Test<'a> {
    Part(usize),
    Exists(usize, u8),
    Guard(&'a Pred),
}

/// The conditions of a move of `action` at one instance, with what each reads (`Test`).
fn conditions<'a>(twin: &TransitionSystem, action: &'a Action) -> Vec<(Test<'a>, VarSet)> {
    let mut out = Vec::new();
    for p in &action.params {
        let exists = twin.entity(p.entity).exists;
        if let Some(v) = p.role.binds_exists() {
            out.push((
                Test::Exists(twin.offset(exists), v.0),
                VarSet::from([exists]),
            ));
        }
    }
    for g in action.guards.iter().filter(|g| !g.reads_successor()) {
        let mut reads = VarSet::new();
        twin.pred_reads(&g.pred, &mut reads);
        out.push((Test::Guard(&g.pred), reads));
    }
    out
}

/// The tests a search prunes by, with what each reads.
struct Tests<'a> {
    tests: Vec<Test<'a>>,
    reads: Vec<&'a VarSet>,
}

impl<'a> Tests<'a> {
    /// The parts of K, then the `conditions` of a move.
    fn of(kept: &'a Kept, conditions: &'a [(Test<'a>, VarSet)]) -> Tests<'a> {
        let mut out = Tests {
            tests: (0..kept.parts.len()).map(Test::Part).collect(),
            reads: kept.part_reads.iter().collect(),
        };
        for (t, reads) in conditions {
            out.tests.push(*t);
            out.reads.push(reads);
        }
        out
    }

    fn holds(
        &self,
        twin: &TransitionSystem,
        kept: &Kept,
        s: &StateSlice,
        i: usize,
        params: &[u8],
    ) -> bool {
        match self.tests[i] {
            Test::Part(i) => match &kept.tables[i] {
                Some(table) => table.holds(s),
                None => matches!(
                    eval_in(&kept.parts[i], &Model::of(twin, s), &mut Vec::new()),
                    Ok(Val::Bool(true))
                ),
            },
            Test::Exists(at, v) => s.0[at] == v,
            Test::Guard(pred) => twin.eval(pred, s, &mut Env::new(params)),
        }
    }
}

/// An order of `cells` that lets the tests prune early, with the tests (of `among`) each depth
/// completes: those that read only cells of `fixed` and of the order, at the depth of the last
/// cell they read. A test reading a cell of neither is left out.
type Plan = (Vec<Cell>, Vec<Vec<usize>>);

fn plan(reads: &[&VarSet], cells: &[Cell], fixed: &[Cell], among: &[usize]) -> Plan {
    let held: VarSet = cells.iter().chain(fixed).map(|c| c.var).collect();
    // Per test of `among` that the order completes, the indices into `cells` it reads.
    let mut forms: Vec<(usize, Vec<usize>)> = Vec::new();
    for &k in among.iter().filter(|&&k| reads[k].is_subset(&held)) {
        let mine: Vec<usize> = (0..cells.len())
            .filter(|&i| reads[k].contains(&cells[i].var))
            .collect();
        if !mine.is_empty() {
            forms.push((k, mine));
        }
    }
    // Most constrained first: next, the cells of the test with the fewest cells left
    // unassigned, so a test that fails, near `fixed` most of all, fails early.
    let mut placed = vec![false; cells.len()];
    let mut order: Vec<usize> = Vec::new();
    let mut open: Vec<usize> = (0..forms.len()).collect();
    loop {
        let left = |f: usize| forms[f].1.iter().filter(|&&i| !placed[i]).count();
        open.retain(|&f| left(f) > 0);
        let Some(&next) = open.iter().min_by_key(|&&f| (left(f), forms[f].0)) else {
            break;
        };
        for &i in &forms[next].1 {
            if !placed[i] {
                placed[i] = true;
                order.push(i);
            }
        }
    }
    order.extend((0..cells.len()).filter(|&i| !placed[i]));
    let mut depth = vec![0; cells.len()];
    for (d, &i) in order.iter().enumerate() {
        depth[i] = d;
    }
    let mut ready: Vec<Vec<usize>> = vec![Vec::new(); order.len()];
    for (k, mine) in forms {
        let last = mine.iter().map(|&i| depth[i]).max().expect("a cell");
        ready[last].push(k);
    }
    (order.into_iter().map(|i| cells[i]).collect(), ready)
}

/// The cells of `cells` that some test of `among` reads, split into the components the tests
/// join (a test joins every cell of `cells` it reads), each planned (`plan`): the tests of one
/// component read only its cells and `fixed`, so the components are searched one by one. A
/// cell no test reads keeps its value.
fn components(reads: &[&VarSet], cells: &[Cell], fixed: &[Cell], among: &[usize]) -> Vec<Plan> {
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut parent: Vec<usize> = (0..cells.len()).collect();
    let mut touched = vec![false; cells.len()];
    let mut forms: Vec<(usize, usize)> = Vec::new();
    for &k in among {
        let mine: Vec<usize> = (0..cells.len())
            .filter(|&i| reads[k].contains(&cells[i].var))
            .collect();
        let Some(&first) = mine.first() else { continue };
        for &i in &mine {
            touched[i] = true;
            let (a, b) = (root(&mut parent, first), root(&mut parent, i));
            parent[a] = b;
        }
        forms.push((k, first));
    }
    let mut groups: Vec<(usize, Vec<Cell>, Vec<usize>)> = Vec::new();
    for i in (0..cells.len()).filter(|&i| touched[i]) {
        let r = root(&mut parent, i);
        match groups.iter_mut().find(|g| g.0 == r) {
            Some(g) => g.1.push(cells[i]),
            None => groups.push((r, vec![cells[i]], Vec::new())),
        }
    }
    for (k, first) in forms {
        let r = root(&mut parent, first);
        if let Some(g) = groups.iter_mut().find(|g| g.0 == r) {
            g.2.push(k);
        }
    }
    groups
        .into_iter()
        .map(|(_, cells, forms)| plan(reads, &cells, fixed, &forms))
        .collect()
}

/// A search of assignments: the tests it prunes by, each depth's (`plan`), and the params a
/// guard reads.
struct Search<'s> {
    twin: &'s TransitionSystem,
    kept: &'s Kept<'s>,
    tests: &'s Tests<'s>,
    plan: &'s Plan,
    params: &'s [u8],
}

impl Search<'_> {
    /// Every assignment of the plan's cells into `s` from `depth` under which each test the
    /// plan names holds, each handed to `leaf`, which returns false to stop. False when
    /// stopped, by `leaf` or once `nodes` passes `limit`.
    fn assign(
        &self,
        s: &mut State,
        depth: usize,
        nodes: &mut usize,
        limit: usize,
        leaf: &mut dyn FnMut(&State, &mut usize) -> bool,
    ) -> bool {
        let (order, ready) = self.plan;
        if depth == order.len() {
            return leaf(s, nodes);
        }
        let cell = order[depth];
        for v in 0..cell.size {
            *nodes += 1;
            if *nodes > limit {
                return false;
            }
            s.0[cell.at] = u8::try_from(v).expect("a domain fits a byte");
            let fails = ready[depth]
                .iter()
                .any(|&i| !self.tests.holds(self.twin, self.kept, s, i, self.params));
            if !fails && !self.assign(s, depth + 1, nodes, limit, leaf) {
                return false;
            }
        }
        true
    }
}

/// What one slice found.
#[derive(Default)]
struct Found {
    /// The search ran to its end within its share of the cap, or stopped at a fault.
    finished: bool,
    faults: Vec<String>,
    states: usize,
    moves: usize,
    escapes: usize,
    open: usize,
}

/// One slice's search (module doc).
struct Run<'r> {
    twin: &'r TransitionSystem,
    kept: &'r Kept<'r>,
    slice: &'r Slice,
    steps: &'r [Prepared],
    limit: usize,
}

impl Run<'_> {
    /// The slice, its assignments pruned by K's parts and by `conditions`, which leave out
    /// only assignments the action makes no move from.
    fn go(&self, conditions: &[(Test, VarSet)]) -> Found {
        let (twin, kept, slice) = (self.twin, self.kept, self.slice);
        let act = slice.action;
        let action = &twin.actions()[act];
        let tests = Tests::of(kept, conditions);
        let zeros = vec![0u8; action.params.len()];
        let mine = cells(twin, &slice.vars);
        let every: Vec<usize> = (0..tests.tests.len()).collect();
        let plan = plan(&tests.reads, &mine, &[], &every);
        let search = Search {
            twin,
            kept,
            tests: &tests,
            plan: &plan,
            params: &zeros,
        };
        let only_kept = Tests::of(kept, &[]);
        // The plans of the searches for the rest of a candidate's state, made at the first.
        let mut rest: Option<Vec<Plan>> = None;
        let mut out = Found::default();
        let mut scratch = twin.base_state();
        let mut nodes = 0usize;
        let mut stopped_at_fault = false;
        let ended = search.assign(
            &mut twin.base_state(),
            0,
            &mut nodes,
            self.limit,
            &mut |s, nodes| {
                out.states += 1;
                let mut candidate = false;
                twin.each_raw_move(
                    s,
                    |a| a.index() != act,
                    &mut scratch,
                    None,
                    |_, _, t| {
                        out.moves += 1;
                        candidate |= kept.failing(twin, t, &slice.checks).is_some();
                    },
                );
                if !candidate {
                    return true;
                }
                // The rest of a state of K around the slice's cells, if there is one: each
                // component on its own, whose values stay in `whole` once found.
                let rest = rest.get_or_insert_with(|| {
                    let mut vars: VarSet = twin.var_ids().collect();
                    vars.retain(|v| !slice.vars.contains(v));
                    let parts: Vec<usize> = (0..kept.parts.len()).collect();
                    components(&only_kept.reads, &cells(twin, &vars), &mine, &parts)
                });
                let mut whole = s.clone();
                for plan in rest.iter() {
                    let completion = Search {
                        twin,
                        kept,
                        tests: &only_kept,
                        plan,
                        params: &[],
                    };
                    let mut found = false;
                    let ended = completion.assign(&mut whole, 0, nodes, self.limit, &mut |_, _| {
                        found = true;
                        false
                    });
                    if !found {
                        // No such state, or the search passed the slice's share.
                        return ended;
                    }
                }
                match self.leaves(&whole, &mut scratch) {
                    Leaves::No => {
                        out.open += 1;
                        true
                    }
                    Leaves::Escapes(n) => {
                        out.escapes += n;
                        true
                    }
                    Leaves::Fault(f) => {
                        out.faults.push(f);
                        stopped_at_fault = true;
                        false
                    }
                }
            },
        );
        out.finished = ended || stopped_at_fault;
        out
    }

    /// Whether a native move of the slice's action from `whole`, a state of K, leaves K, and
    /// by a step of the encoding or not.
    fn leaves(&self, whole: &State, scratch: &mut State) -> Leaves {
        let (twin, kept) = (self.twin, self.kept);
        let act = self.slice.action;
        let step = &self.steps[act];
        let all: Vec<usize> = (0..kept.terms.len()).collect();
        debug_assert!(kept.failing(twin, whole, &all).is_none());
        let mut out = Leaves::No;
        twin.each_raw_move(
            whole,
            |a| a.index() != act,
            scratch,
            None,
            |_, params, t| {
                let Some(k) = kept.failing(twin, t, &all) else {
                    return;
                };
                if matches!(out, Leaves::Fault(_)) {
                    return;
                }
                if step.paired && check_move(twin, step, whole, params, t).is_ok() {
                    out = Leaves::Fault(format!(
                        "the kept formula `{}` fails after the step {}{params:?} at one instance, from a state where every formula of K holds {}: the step is one of `Enc::step`, so z3's check of K against it should have been sat",
                        kept.names[k],
                        twin.actions()[act].name,
                        shown(twin, whole)
                    ));
                    return;
                }
                out = match out {
                    Leaves::Escapes(n) => Leaves::Escapes(n + 1),
                    _ => Leaves::Escapes(1),
                };
            },
        );
        out
    }
}

/// What the moves from a state of K do (`Run::leaves`).
enum Leaves {
    /// None leaves K.
    No,
    /// Some leave K, none by a step of the encoding: how many.
    Escapes(usize),
    /// One leaves K by a step of the encoding.
    Fault(String),
}

/// A state as the cells that differ from base, `var[slot]=value`.
fn shown(twin: &TransitionSystem, s: &StateSlice) -> String {
    let base = twin.base_state();
    let mut parts = Vec::new();
    for v in twin.var_ids() {
        for slot in 0..twin.slots_of(&twin.var(v).kind) {
            let at = twin.offset(v) + slot;
            if s.0[at] != base.0[at] {
                let name = match (&twin.var(v).kind, twin.var_entity(v)) {
                    (VarKind::Column { column, .. }, Some(e)) => {
                        format!("{}.{column}", twin.entity(e).id)
                    }
                    _ => twin.var_name(v),
                };
                parts.push(format!("{name}[{slot}]={}", s.0[at]));
            }
        }
    }
    format!("{{{}}}", parts.join(", "))
}
