//! Stage 4 of docs/design/symbolic-engine.md: the counterexample of a finding, found on the
//! engine's set R instead of by explicit BFS.
//!
//! A reader that finds a violated rule or a violated assert names a projection of R where it
//! holds (`path_with`); the deadlock reader, the set of R's states where a slot is stuck.
//! `Search::path` finds a path from an initial state into such a set: it grows rings backward
//! from the set, each the states of R with a move into the ring before and in no ring yet,
//! by the relations merged into one a level (`Moves`),
//! until a ring holds an initial state; then it walks forward from that initial state, at each
//! step taking the first move of the move generator (`moves`) into the next ring. The
//! relations are exact on R (`deadlock.rs`), so each ring's states have such a move, and the
//! path is a shortest one into the set: for a deadlock, a shortest one to a state where that
//! slot is stuck; for a rule or an assert, to a state with the projection named, which need
//! not be a shortest counterexample (owner decision 4). Each step is a move of the move generator itself,
//! and the caller replays and lifts the path as it does an explicit run's
//! (`TransitionSystem::path_trace`), so a path the engine got wrong is a fault, never a trace.
//!
//! The rings are made in R's diagram, charged to the pool as the deadlock reader's sets are;
//! after each search the diagram drops every node R does not reach (`Mdd::collect`).

use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::narrow::id8;
use crate::lifecycle::reduce::Step;
use crate::lifecycle::TransitionSystem;

use super::deadlock::{Moves, Ops};
use super::learn::Reached;
use super::mdd::{Mdd, EMPTY, ONE};
use super::read::Stop;
use super::saturate::IDENTITY;

/// The row of `s` in R's diagram, top level first.
fn row_of(r: &Reached, s: &StateSlice) -> Vec<u8> {
    r.top_first.iter().map(|&c| s.0[c]).collect()
}

/// The least row of `n`, a set that is not empty, value by value from the top.
fn least_row(m: &Mdd, mut n: u32) -> Vec<u8> {
    let mut out = Vec::new();
    while n > ONE {
        let (v, &k) = (m.kids(n).iter().enumerate())
            .find(|(_, &k)| k != EMPTY)
            .expect("a node that is not EMPTY has a child that is not");
        out.push(id8(v));
        n = k;
    }
    out
}

/// Runs `f` on R's diagram with the set operations, then drops every node R does not reach.
/// A diagram that passed its cap or its pool on the way voids what `f` found.
pub(super) fn on_set<T>(
    r: &mut Reached,
    f: impl FnOnce(&mut Ops, u32) -> Result<T, Stop>,
) -> Result<T, Stop> {
    let whole = r.root;
    let got = {
        let mut ops = Ops::new(&mut r.mdd, &r.rels);
        let got = f(&mut ops, whole);
        match ops.m.full {
            true => Err(Stop::Wide),
            false => got,
        }
    };
    let mut keep = [r.root];
    r.mdd.collect(&mut keep);
    r.root = keep[0];
    got
}

/// A shortest path of `ts` from one of its initial states to a state of R that holds `values`
/// on `cells` (`Search::path`), as its first state and its steps; `Stop::NoTrace` when R holds
/// no such state.
pub(super) fn path_with(
    ts: &TransitionSystem,
    r: &mut Reached,
    cells: &[usize],
    values: &[u8],
) -> Result<(State, Vec<Step>), Stop> {
    let search = Search::new(ts, r)?;
    let level_of = r.level_of.clone();
    on_set(r, |ops, whole| {
        let mut n = whole;
        for (&c, &v) in cells.iter().zip(values) {
            n = ops.select(n, level_of[c], v);
        }
        search.path(ts, ops, whole, n)
    })
}

/// What a search for a path reads of R besides its diagram: the rows of the initial states,
/// the learned relations, and the cells by level.
pub(super) struct Search {
    inits: Vec<Vec<u8>>,
    moves: Moves,
    top_first: Vec<usize>,
    /// An initial state: the cells a row does not name, as `View::states` fills them.
    fill: Vec<u8>,
}

impl Search {
    pub(super) fn new(ts: &TransitionSystem, r: &mut Reached) -> Result<Search, Stop> {
        let mut inits: Vec<Vec<u8>> = (ts.initial_states().iter()).map(|s| row_of(r, s)).collect();
        inits.sort_unstable();
        inits.dedup();
        Ok(Search {
            inits,
            moves: Moves::of(r)?,
            top_first: r.top_first.clone(),
            fill: r.fill.clone(),
        })
    }

    /// The row of `s` in R's diagram, top level first.
    pub(super) fn row(&self, s: &StateSlice) -> Vec<u8> {
        self.top_first.iter().map(|&c| s.0[c]).collect()
    }

    fn state(&self, row: &[u8]) -> State {
        let mut s = self.fill.clone();
        for (&c, &v) in self.top_first.iter().zip(row) {
            s[c] = v;
        }
        State(s.into_boxed_slice())
    }

    /// A path of `ts` from one of its initial states to a state of `target`, a set of R, as
    /// its first state and its steps: a shortest one to any state of `target`. `whole` is R.
    /// `Stop::NoTrace` when there is none, which on a certified set is a bug of the engine.
    pub(super) fn path(
        &self,
        ts: &TransitionSystem,
        ops: &mut Ops,
        whole: u32,
        target: u32,
    ) -> Result<(State, Vec<Step>), Stop> {
        self.find(ts, ops, whole, target)?.ok_or(Stop::NoTrace)
    }

    /// `path`, by states of `whole` alone, a set of R; `None` when no such path reaches `target`.
    pub(super) fn find(
        &self,
        ts: &TransitionSystem,
        ops: &mut Ops,
        whole: u32,
        target: u32,
    ) -> Result<Option<(State, Vec<Step>)>, Stop> {
        let refs: Vec<&[u8]> = self.inits.iter().map(Vec::as_slice).collect();
        let init = ops.m.of_rows(&refs);
        self.path_between(ts, ops, init, whole, target)
    }

    /// The steps of a shortest path from `from` to a state of `target` through states of
    /// `whole`, a set of R that holds `from`: none when `target` holds `from`.
    /// `Stop::NoTrace` when there is none.
    pub(super) fn path_from(
        &self,
        ts: &TransitionSystem,
        ops: &mut Ops,
        from: &State,
        whole: u32,
        target: u32,
    ) -> Result<Vec<Step>, Stop> {
        let from = ops.m.of_rows(&[&self.row(from)]);
        let path = self.path_between(ts, ops, from, whole, target)?;
        path.map(|(_, steps)| steps).ok_or(Stop::NoTrace)
    }

    /// `find`, from a state of `init`.
    fn path_between(
        &self,
        ts: &TransitionSystem,
        ops: &mut Ops,
        init: u32,
        whole: u32,
        target: u32,
    ) -> Result<Option<(State, Vec<Step>)>, Stop> {
        let mut ring = ops.and(target, whole);
        if ring == EMPTY {
            return Ok(None);
        }
        let mut rings = vec![ring];
        let mut seen = ring;
        // The rings, backward from the target, until one holds an initial state.
        let start = loop {
            let met = ops.and(ring, init);
            if met != EMPTY {
                break met;
            }
            let mut before = EMPTY;
            for root in self.moves.iter() {
                let p = ops.pre_in(whole, ring, root);
                before = ops.m.union(before, p);
            }
            #[cfg(any(test, feature = "shadow"))]
            super::deadlock::reference::check_ring(ops, (whole, ring), &self.moves.roots, before);
            ring = ops.minus(before, seen);
            if ops.m.full {
                return Err(Stop::Wide);
            }
            if ring == EMPTY {
                return Ok(None);
            }
            seen = ops.m.union(seen, ring);
            rings.push(ring);
        };
        let first = self.state(&least_row(ops.m, start));
        // Forward, each step into the next ring by a move of the move generator.
        let mut at = first.clone();
        let mut steps: Vec<Step> = Vec::with_capacity(rings.len() - 1);
        for &next in rings.iter().rev().skip(1) {
            let m = (ts.moves(&at)).find(|m| ops.m.contains(next, &self.row(&m.next)));
            let Some(m) = m else {
                return Err(Stop::NoTrace);
            };
            at = m.next.clone();
            steps.push((m.act, m.params, m.next));
        }
        Ok(Some((first, steps)))
    }
}

/// The states of R that `from`, a state of R, reaches, itself included: the least `X` that
/// holds `from` and is closed under the learned relations, made as the deadlock reader makes
/// its sets. `f` reads it on R's diagram before the diagram drops it.
pub(super) fn reached_from<T>(
    r: &mut Reached,
    from: &State,
    f: impl FnOnce(&Mdd, u32) -> Result<T, Stop>,
) -> Result<T, Stop> {
    reached_within(r, from, |_, whole| whole, f)
}

/// `reached_from`, by paths inside the set `within` makes of R, which holds `from`.
pub(super) fn reached_within<T>(
    r: &mut Reached,
    from: &State,
    within: impl FnOnce(&mut Ops, u32) -> u32,
    f: impl FnOnce(&Mdd, u32) -> Result<T, Stop>,
) -> Result<T, Stop> {
    let goal = row_of(r, from);
    let roots: Vec<u32> = (r.roots.iter().copied())
        .filter(|&x| x != IDENTITY)
        .collect();
    on_set(r, |ops, whole| {
        let a = within(ops, whole);
        let mut x = ops.m.of_rows(&[&goal]);
        // Chaotic iteration: each relation's image joins at once.
        loop {
            let before = x;
            for &root in &roots {
                let p = ops.post(x, root);
                let p = ops.and(p, a);
                x = ops.m.union(x, p);
            }
            if ops.m.full {
                return Err(Stop::Wide);
            }
            if x == before {
                break;
            }
        }
        f(ops.m, x)
    })
}
