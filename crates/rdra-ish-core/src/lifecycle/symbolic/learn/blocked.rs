//! The projections a group's step cannot fire from, read off its guards before anything is
//! asked of the move generator.
//!
//! A step fires only where its params can take their slots and every guard holds, and each of
//! those conditions reads few of the cells the group reads. A condition that fails on its own
//! cells rules out every projection that extends them, so the rows a group cannot fire from
//! are a union of small diagrams. The pass that learns as it saturates (`live.rs`) takes them
//! as asked from the start: on insurance-claim-ops' `Investigation` cone at four instances all
//! but under 1,000 of 7.3 million projections asked had no move (2026-12-22).
//!
//! What is ruled out may be less than what has no move, never more: a condition over too many
//! values to list is read part by part, and a `Not` or a `Count` among those is left out.

use crate::lifecycle::expr::{Env, State, StateSlice};
use crate::lifecycle::narrow::id8;
use crate::lifecycle::types::Pred;
use crate::lifecycle::TransitionSystem;

use super::super::mdd::{EMPTY, ONE};
use super::covers::{Projector, NONE};
use super::{Group, Kind};

/// The most values of a condition's cells that are listed to read where it fails.
const MOST_VALUES: usize = 1024;

/// Reads the rows of one group's projections that no step of it fires from.
struct Blocked<'a> {
    ts: &'a TransitionSystem,
    pj: &'a mut Projector,
    /// The group's reads, by descending level, and the tail that reads them.
    reads: &'a [usize],
    tail: u32,
    /// The state the conditions are read in: each reads only cells set before.
    state: State,
    /// How many times a condition was read.
    evals: usize,
}

/// The projections `g`'s step cannot fire from, over `tail`, its reads in `pj`, and how many
/// times a condition was read. Wrong once `pj.p` is `full`. `fill` is any state.
pub(super) fn blocked(
    ts: &TransitionSystem,
    pj: &mut Projector,
    g: &Group,
    tail: u32,
    fill: &[u8],
) -> (u32, usize) {
    let (act, params, way) = match &g.kind {
        Kind::Bound(act, params) => (*act, params, None),
        Kind::Lifted(act, params, way) => (*act, params, Some(way)),
        Kind::Step(_) | Kind::Recanon(_) | Kind::Class => return (EMPTY, 0),
    };
    let mut b = Blocked {
        ts,
        pj,
        reads: &g.reads,
        tail,
        state: State(fill.into()),
        evals: 0,
    };
    let action = &ts.actions[act.index()];
    let mut out = EMPTY;
    for (p, &slot) in action.params.iter().zip(&params[..]) {
        let cells = ts.candidate_cells(p, slot);
        let fails = b.where_fails(cells, &|s| ts.is_candidate(p, slot, s));
        out = b.pj.p.union(out, fails.unwrap_or(EMPTY));
    }
    for (e, slot) in way.iter().flat_map(|w| w.witnesses()) {
        let absent = b.absent(e, slot);
        out = b.pj.p.union(out, absent);
    }
    for (i, guard) in action.guards.iter().enumerate() {
        if guard.reads_successor() {
            continue;
        }
        let fails = match way.and_then(|w| w.parts(i)) {
            Some(parts) => (parts.iter()).fold(EMPTY, |acc, (pred, bound)| {
                let fails = b.fails(pred, params, bound);
                b.pj.p.union(acc, fails)
            }),
            None => b.fails(&guard.pred, params, &[]),
        };
        out = b.pj.p.union(out, fails);
    }
    (out, b.evals)
}

impl Blocked<'_> {
    /// Rows where `pred` fails under `params`, its first binders at `bound`: all of them when
    /// its cells take at most `MOST_VALUES` values.
    fn fails(&mut self, pred: &Pred, params: &[u8], bound: &[u8]) -> u32 {
        let ts = self.ts;
        let mut cells = Vec::new();
        ts.pred_cells_bound(pred, params, bound, &mut cells);
        let holds = |s: &StateSlice| {
            let mut env = Env {
                bound: bound.to_vec(),
                ..Env::new(params)
            };
            ts.eval(pred, s, &mut env)
        };
        if let Some(rows) = self.where_fails(cells, &holds) {
            return rows;
        }
        match pred {
            Pred::And(parts) => parts.iter().fold(EMPTY, |acc, p| {
                let fails = self.fails(p, params, bound);
                self.pj.p.union(acc, fails)
            }),
            Pred::Or(parts) => {
                let mut parts = parts.iter();
                let Some(first) = parts.next() else {
                    return EMPTY;
                };
                let first = self.fails(first, params, bound);
                parts.fold(first, |acc, p| {
                    if acc == EMPTY {
                        return EMPTY;
                    }
                    let fails = self.fails(p, params, bound);
                    self.both(acc, fails)
                })
            }
            Pred::Exists { entity, body } => {
                let mut all = None;
                for slot in 0..ts.slots(*entity) {
                    let at = [bound, &[id8(slot)]].concat();
                    let absent = self.absent(*entity, id8(slot));
                    let fails = self.fails(body, params, &at);
                    let here = self.pj.p.union(absent, fails);
                    let acc = match all {
                        None => here,
                        Some(acc) => self.both(acc, here),
                    };
                    if acc == EMPTY {
                        return EMPTY;
                    }
                    all = Some(acc);
                }
                all.unwrap_or(EMPTY)
            }
            Pred::Forall { entity, body } => (0..ts.slots(*entity)).fold(EMPTY, |acc, slot| {
                let at = [bound, &[id8(slot)]].concat();
                let fails = self.fails(body, params, &at);
                let absent = self.absent(*entity, id8(slot));
                let here = self.pj.p.minus(fails, absent, &mut Default::default());
                self.pj.p.union(acc, here)
            }),
            _ => EMPTY,
        }
    }

    /// The rows in both `a` and `b`.
    fn both(&mut self, a: u32, b: u32) -> u32 {
        let p = &mut self.pj.p;
        let rest = p.minus(a, b, &mut Default::default());
        p.minus(a, rest, &mut Default::default())
    }

    /// The rows where slot `slot` of entity `e` holds no row.
    fn absent(&mut self, e: crate::lifecycle::types::EntId, slot: u8) -> u32 {
        let ts = self.ts;
        let at = usize::from(slot);
        let cell = ts.offset(ts.entity(e).exists) + at;
        (self.where_fails(vec![cell], &|s| s.is_present(ts, e, at))).unwrap_or(EMPTY)
    }

    /// The rows where `holds`, which reads `cells` alone, fails; `None` when the cells take
    /// more than `MOST_VALUES` values or the group does not read one of them.
    fn where_fails(
        &mut self,
        mut cells: Vec<usize>,
        holds: &dyn Fn(&StateSlice) -> bool,
    ) -> Option<u32> {
        cells.sort_unstable();
        cells.dedup();
        let (mut read, mut values, mut tail) = (0, 1usize, self.tail);
        for c in self.reads {
            if cells.binary_search(c).is_ok() {
                read += 1;
                values = values.saturating_mul(self.pj.p.dom(tail as usize));
            }
            tail = self.pj.tails[tail as usize].1;
        }
        debug_assert_eq!(
            read,
            cells.len(),
            "a condition reads a cell its group does not"
        );
        (read == cells.len() && values <= MOST_VALUES)
            .then(|| self.rows(0, self.tail, &cells, holds))
    }

    /// The rows of `where_fails` from the `i`th read down, which `tail` reads, under the values
    /// `state` holds above.
    fn rows(
        &mut self,
        i: usize,
        tail: u32,
        cells: &[usize],
        holds: &dyn Fn(&StateSlice) -> bool,
    ) -> u32 {
        if tail == NONE {
            self.evals += 1;
            return if holds(&self.state) { EMPTY } else { ONE };
        }
        let c = self.reads[i];
        let below = self.pj.tails[tail as usize].1;
        let d = self.pj.p.dom(tail as usize);
        let kids: Vec<u32> = if cells.binary_search(&c).is_ok() {
            (0..d)
                .map(|v| {
                    self.state.0[c] = id8(v);
                    self.rows(i + 1, below, cells, holds)
                })
                .collect()
        } else {
            vec![self.rows(i + 1, below, cells, holds); d]
        };
        self.pj.p.mk(tail as usize, &kids)
    }
}
