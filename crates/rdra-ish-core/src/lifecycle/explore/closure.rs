//! The closure check of a complete run (stage 1 of docs/design/positive-verdicts.md): what a
//! safety `ok` reads of the run, held to its definition without the explorer's own
//! bookkeeping. A safety cone's `ok` says that no stored state breaks a rule and no move from
//! one breaks an `after` assertion (N5), and N1 says the stored states are every reachable
//! one. The check recomputes both from the stored states alone:
//!
//! - `Initial`: every initial state (`initial_states`) is stored.
//! - `Successor`: every successor of every stored state is stored (`moves_from`).
//! - `Rule`: every stored state satisfies every state rule the run evaluated and reported no
//!   violation of (`invariant_violation`).
//! - `AfterAssert`: every move of the second clause with `s' != s` satisfies every `after`
//!   assertion the run evaluated and reported no violation of (`after_violation`).
//! - `Duplicate`: no state is stored twice.
//!
//! Membership is read in a hash set built here from the stored states, unpacked one by one
//! (`States::read_into`), not in the run's packed state table (`arena::Seen`), and the moves
//! are computed again state by state, not read from the workers, the parent edges or the edge
//! list. Then the stored set holds the initial states and is closed under the step, so it
//! holds every state reachable by it, and no rule the run passed fails on one: the run's
//! `ok` of those rules is the definition's, whatever the table, the threads and the BFS order
//! did.
//!
//! On an unreduced system the moves are D13's as their definition states them (`bindings`,
//! `pre_guards_hold`, `successors`, the post-state guards, each guard read by `eval`), not
//! through the guard plans (`each_masked`). On a reduced system they are the reduced step
//! BFS takes (`TransitionSystem::moves`), so the check shows the reduced graph complete, not
//! that the reduction keeps the cone's verdicts (Lemma 6, which other run-time checks hold
//! the reduction to). Either way the check shares the built system with the run (its initial
//! states, its effects through `each_successor`, and `eval`), so a fault of the builder or of
//! the evaluator still passes it (residual risk 1 of docs/theory/README.md). It reads no run
//! up to symmetry (`OrbitRun`).
//!
//! A release `verify` does not run it: that the BFS loop stores exactly the reachable states
//! and evaluates every rule and assertion on them is proved over an abstract loop
//! (`proofs/lean/RdraIsh/BfsClosure.lean`, N1 of docs/theory/native.md). A `shadow` build runs
//! it on every complete plain run of a safety cone (`ComponentRun::shadow_closure`), as a
//! twin of that proof's reading of the code, and the tests run it on BFS runs and on runs
//! with a planted fault (`lifecycle/tests/closure.rs`).

use std::collections::HashSet;
use std::fmt;
use std::hash::BuildHasherDefault;

use crate::fasthash::FastHasher;
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::expr::{Env, State, StateSlice};
use crate::lifecycle::types::ActId;

use super::{ComponentRun, Moves};
use crate::lifecycle::TransitionSystem;
use crate::parallel::{in_parallel, Helpers};

#[cfg(feature = "shadow")]
mod reference;

/// The most stored states a run may have for a `shadow` build to check its closure. The check
/// holds a second, unpacked copy of them in a hash set, about `width + 20` bytes a state,
/// which the memory limit does not count, and costs about what the run's own expansion did.
pub const CLOSURE_STATES: usize = 1 << 20;

/// The most moves a run may have read for a `shadow` build to check its closure: the check
/// computes each again, on the helpers the run's budget has left.
pub const CLOSURE_MOVES: u64 = 1 << 24;

/// The clause of the closure check a run fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ClosureClause {
    /// An initial state is not stored.
    Initial,
    /// A successor of a stored state is not stored.
    Successor,
    /// A stored state breaks a state rule the run reported no violation of.
    Rule,
    /// A move from a stored state breaks an `after` assertion the run reported no violation
    /// of.
    AfterAssert,
    /// A state is stored twice.
    Duplicate,
}

const CLAUSES: usize = 5;

/// One fault of the closure check: its clause and the first place that breaks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosureFault {
    pub clause: ClosureClause,
    what: String,
}

impl fmt::Display for ClosureFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.clause, self.what)
    }
}

/// Why the closure of a run was not checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosureSkip {
    /// The run stopped before it reached every reachable state: it decides no `ok`.
    Incomplete,
    /// The run stored more than the cap's states, or read more than its moves.
    Cap { states: usize, moves: u64 },
}

/// What the closure check found of a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Closure {
    /// Every clause holds: `states` stored states and `moves` moves were read.
    Checked {
        states: usize,
        moves: u64,
    },
    Skipped(ClosureSkip),
    /// At most one fault per clause, in clause order: a tool bug, never a finding about the
    /// model.
    Faults(Vec<ClosureFault>),
}

impl ComponentRun {
    /// A `shadow` build's closure check of this run, a plain run of a safety cone whose
    /// violations all lifted, under `CLOSURE_STATES` and `CLOSURE_MOVES`: a fault panics,
    /// naming the cone and the clause, a pass is counted as the `closure` twin, and a run past
    /// the cap is counted as skipped. A run that stopped has no closure to check.
    #[cfg(feature = "shadow")]
    pub fn shadow_closure(&self, cone: &str) {
        use crate::shadow::{self, Skip, Twin};
        match self.closure(CLOSURE_STATES, CLOSURE_MOVES) {
            Closure::Checked { .. } => shadow::compared(Twin::Closure),
            Closure::Skipped(ClosureSkip::Cap { .. }) => {
                shadow::skipped(Twin::Closure, Skip::OverCap)
            }
            Closure::Skipped(ClosureSkip::Incomplete) => {}
            Closure::Faults(faults) => {
                let faults: Vec<String> = faults.iter().map(ToString::to_string).collect();
                panic!("shadow: closure of {cone}: {}", faults.join("; "));
            }
        }
    }

    /// The closure check of this run (module docs), skipped past `most_states` stored states
    /// or `most_moves` moves read (`moves`).
    pub fn closure(&self, most_states: usize, most_moves: u64) -> Closure {
        if !self.complete {
            return Closure::Skipped(ClosureSkip::Incomplete);
        }
        let (n, moves) = (self.states.len(), self.moves());
        if n > most_states || moves > most_moves {
            return Closure::Skipped(ClosureSkip::Cap { states: n, moves });
        }
        let ts = &self.system;
        let reported: Vec<&str> = (self.diags.iter())
            .filter_map(|d| match &d.diag {
                StateDiag::ConstraintViolated { name, .. }
                | StateDiag::AfterAssertViolated { name, .. }
                | StateDiag::TraceFault { name, .. }
                | StateDiag::LiftFault { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        let open = |name: &str| self.checks.reads(name) && !reported.contains(&name);
        let rules: Vec<usize> = (0..ts.invariants().len())
            .filter(|&i| open(&ts.invariants()[i].name))
            .collect();
        let afters: Vec<usize> = (0..ts.after_asserts().len())
            .filter(|&i| open(&ts.after_asserts()[i].name))
            .collect();
        let mut first: Firsts = Default::default();
        let w = self.states.width();
        let mut bytes = vec![0u8; n * w];
        for (i, out) in bytes.chunks_exact_mut(w.max(1)).enumerate().take(n) {
            self.states.read_into(i, out);
        }
        let row = |i: usize| &bytes[i * w..(i + 1) * w];
        let mut stored: Stored = HashSet::default();
        stored.reserve(n);
        for i in 0..n {
            if !stored.insert(row(i)) {
                add(&mut first, ClosureClause::Duplicate, || {
                    format!("state {i} is stored twice")
                });
            }
        }
        for (k, s) in ts.initial_states().iter().enumerate() {
            if !stored.contains(&s.0[..]) {
                add(&mut first, ClosureClause::Initial, || {
                    format!("initial state {k} is not stored")
                });
            }
        }
        // The states in chunks, on the helpers the process-wide budget has left; each chunk's
        // first fault per clause, kept in chunk order, is the first in state order.
        let helpers = Helpers::take();
        let chunks: Vec<std::ops::Range<usize>> = (0..n.div_ceil(CHUNK))
            .map(|c| c * CHUNK..((c + 1) * CHUNK).min(n))
            .collect();
        let found = in_parallel(chunks, helpers.count() + 1, |range| {
            let mut first: Firsts = Default::default();
            let mut read = 0u64;
            // The moves of one state at a time, in buffers kept for the next.
            let mut buffers = Buffers::new(row(range.start));
            for i in range {
                let s = StateSlice::new(row(i));
                moves_from(ts, s, &mut buffers);
                let moves = &buffers.moves;
                #[cfg(feature = "shadow")]
                reference::check_moves(ts, s, moves);
                read += check_state(ts, (&rules, &afters), &stored, (i, s), moves, &mut first);
            }
            (first, read)
        });
        drop(helpers);
        let mut read = 0u64;
        for (chunk, moves) in found {
            read += moves;
            for (to, from) in first.iter_mut().zip(chunk) {
                if to.is_none() {
                    *to = from;
                }
            }
        }
        let faults: Vec<ClosureFault> = (first.into_iter().enumerate())
            .filter_map(|(c, what)| {
                Some(ClosureFault {
                    clause: CLAUSE_ORDER[c],
                    what: what?,
                })
            })
            .collect();
        match faults.is_empty() {
            true => Closure::Checked {
                states: n,
                moves: read,
            },
            false => Closure::Faults(faults),
        }
    }
}

/// The stored states, as the closure check reads membership.
type Stored<'a> = HashSet<&'a [u8], BuildHasherDefault<FastHasher>>;

/// The first fault per clause.
type Firsts = [Option<String>; CLAUSES];

/// The states one item of the closure check's parallel step reads.
const CHUNK: usize = 4096;

/// Keeps `what` when `clause` has no fault yet.
fn add(first: &mut Firsts, clause: ClosureClause, what: impl FnOnce() -> String) {
    first[clause as usize].get_or_insert_with(what);
}

/// The `Rule`, `Successor` and `AfterAssert` clauses on stored state `i`, `s`, whose moves are
/// `moves` (`moves_from`): `rules` and `afters` are the state rules and `after` assertions the
/// run passed. The moves it read.
fn check_state(
    ts: &TransitionSystem,
    (rules, afters): (&[usize], &[usize]),
    stored: &Stored,
    (i, s): (usize, &StateSlice),
    moves: &Moves,
    first: &mut Firsts,
) -> u64 {
    for &r in rules {
        if ts.invariant_violation(r, s).is_some() {
            add(first, ClosureClause::Rule, || {
                format!("stored state {i} breaks {}", ts.invariants()[r].name)
            });
        }
    }
    for m in 0..moves.len() {
        let (act, params, next) = moves.get(m);
        let name = || &ts.actions()[act.index()].name;
        if !stored.contains(next) {
            add(first, ClosureClause::Successor, || {
                format!(
                    "a successor of stored state {i} under {} {params:?} is not stored",
                    name(),
                )
            });
        }
        if *next == s.0 {
            continue;
        }
        let next = StateSlice::new(next);
        for &a in afters {
            if (ts.after_violation(a, act, params, next)).is_some() {
                add(first, ClosureClause::AfterAssert, || {
                    format!(
                        "the move {} {params:?} from stored state {i} breaks {}",
                        name(),
                        ts.after_asserts()[a].name
                    )
                });
            }
        }
    }
    moves.len() as u64
}

/// What `moves_from` writes the moves of one state into and reuses for the next.
struct Buffers {
    /// The moves.
    moves: Moves,
    /// Any state of the system, overwritten by the reduced step.
    scratch: State,
    /// Per param of an action, its candidate slots.
    slots: Vec<Vec<u8>>,
    /// The binding being read, and per param its place in the param's slots.
    params: Vec<u8>,
    at: Vec<usize>,
}

impl Buffers {
    /// Buffers for the moves of `s`'s system.
    fn new(s: &[u8]) -> Self {
        Buffers {
            moves: Moves::default(),
            scratch: State(s.into()),
            slots: Vec::new(),
            params: Vec::new(),
            at: Vec::new(),
        }
    }
}

/// The moves from `s` the closure check reads, into `buffers.moves`, which it clears first. On
/// an unreduced system, as D13 states them: every binding `bindings` lists whose pre-state
/// guards hold, each successor `successors` gives it whose post-state guards hold, each guard
/// read by `eval`, not through the guard plans. The bindings are walked in `bindings` order,
/// each param on one of its `candidate_slots` and the last param varying fastest, rather than
/// listed. On a reduced system, the reduced step BFS takes (`moves_into`), whose class moves
/// have no such statement. A `shadow` build holds them to `reference::moves_from`, the
/// bindings listed by `bindings` and each move in a `Move` of its own.
fn moves_from(ts: &TransitionSystem, s: &StateSlice, buffers: &mut Buffers) {
    let Buffers {
        moves: out,
        scratch,
        slots,
        params,
        at,
    } = buffers;
    out.clear();
    if ts.reduction().is_some() {
        return ts.moves_into(s, scratch, out);
    }
    for (ai, action) in ts.actions().iter().enumerate() {
        let act = ActId::at(ai);
        let n = action.params.len();
        slots.resize_with(slots.len().max(n), Vec::new);
        for (p, slots) in action.params.iter().zip(slots.iter_mut()) {
            slots.clear();
            slots.extend(ts.candidate_slots(p, s));
        }
        if slots[..n].iter().any(Vec::is_empty) {
            continue;
        }
        // The binding's place in each param's slots: an odometer, the last param fastest.
        at.clear();
        at.resize(n, 0);
        loop {
            params.clear();
            params.extend((0..n).map(|p| slots[p][at[p]]));
            if ts.pre_guards_hold(action, s, params) {
                for next in ts.successors(act, params, s) {
                    let mut env = Env {
                        next: Some(&next),
                        ..Env::new(params)
                    };
                    let posts = (action.guards.iter())
                        .filter(|g| g.reads_successor())
                        .all(|g| ts.eval(&g.pred, s, &mut env));
                    if posts {
                        out.push(act, params, &next);
                    }
                }
            }
            let Some(p) = (0..n).rev().find(|&p| at[p] + 1 < slots[p].len()) else {
                break;
            };
            at[p] += 1;
            at[p + 1..n].fill(0);
        }
    }
}

const CLAUSE_ORDER: [ClosureClause; CLAUSES] = [
    ClosureClause::Initial,
    ClosureClause::Successor,
    ClosureClause::Rule,
    ClosureClause::AfterAssert,
    ClosureClause::Duplicate,
];
