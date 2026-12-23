//! The recanon split (docs/design/symbolic-engine.md, "The recanon split"). A non-steady T
//! action of a reduced system is learned on `Plan::reads` alone, as a `Step` group, through
//! the raw move generator, which applies no `recanon`; its groups may split by binding as any
//! `Step` group's do. The class part of its moves, the representative the S cells move to
//! when a step changes the inputs, is read off the reduction's tables, not asked of the move
//! generator: per projection of the set onto the class key and per values a raw event writes
//! on the key, the S cells after the step (`Reduction::recanon`). The event's relation is the
//! conjunction of its raw relation and that class relation (`Rels::conjoin`), the moves of the
//! unsplit `Recanon` group.
//!
//! A pair of a key projection and written values whose class the tables do not hold has no
//! move in the conjunction. Such a pair may never meet in a reachable state, so the engine
//! does not give up on it while it learns; once the set is closed it checks that no state of
//! the set takes a raw move into such a pair (`Composed::fails`), and gives up with
//! `GaveUp::Class`, as the unsplit learner does, when one does. A set closed under every move
//! but those, with none of its states taking one, is closed under every move.

use std::collections::BTreeMap;

use crate::fasthash::FastMap;
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::types::ActId;
use crate::lifecycle::TransitionSystem;
use crate::parallel::{in_parallel, Helpers};

use std::mem::size_of;

use super::super::mdd::Mdd;
use super::super::meter::{boxed, table, Slot};
use super::super::saturate::{Rels, IDENTITY};
use super::{projection, Bytes, Event, GaveUp};

/// One tuple of a relation: per support level, the value read (any for `None`) and written.
pub(super) type Tuple = Vec<(Option<u8>, u8)>;

/// Whether the engine learns a reduced system's non-steady T actions split: by default, unless
/// `RDRA_ISH_SYMBOLIC_SPLIT=0` keeps each recanon group whole, for comparing and debugging.
pub(in crate::lifecycle::symbolic) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RDRA_ISH_SYMBOLIC_SPLIT").is_none_or(|v| v != "0"))
}

/// What the split reads of a reduced system.
pub(in crate::lifecycle::symbolic) struct Split {
    /// The class key's cells (`Reduction::key_cells`), by descending level.
    pub(super) key: Vec<usize>,
    /// Per cell: whether a raw step that writes it may change the inputs, a cell of the key
    /// outside S.
    moves_inputs: Vec<bool>,
    /// Per cell: whether it is an S cell.
    s: Vec<bool>,
    /// Per action: whether it is learned split, a non-steady T action.
    acts: Vec<bool>,
}

impl Split {
    /// Whether `ts` has a split.
    pub(super) fn applies_to(ts: &TransitionSystem) -> bool {
        ts.reduction().is_some_and(|r| r.rises())
    }

    /// The split of `ts`, its cells at `level_of`; `None` for a plain system or one whose T
    /// steps never move the class.
    pub(in crate::lifecycle::symbolic) fn of(
        ts: &TransitionSystem,
        level_of: &[usize],
    ) -> Option<Split> {
        let r = ts.reduction().filter(|r| r.rises())?;
        let mut key = r.key_cells(ts);
        key.sort_by_key(|&c| std::cmp::Reverse(level_of[c]));
        let mut s = vec![false; ts.width];
        for c in r.s_cells() {
            s[c] = true;
        }
        let mut moves_inputs = vec![false; ts.width];
        for &c in &key {
            moves_inputs[c] = !s[c];
        }
        let acts = (ts.action_ids())
            .map(|a| !r.skips(a) && !r.is_steady(a))
            .collect();
        Some(Split {
            key,
            moves_inputs,
            s,
            acts,
        })
    }

    /// Whether `act`'s groups are learned split.
    pub(in crate::lifecycle::symbolic) fn applies(&self, act: ActId) -> bool {
        self.acts[act.index()]
    }

    /// Whether a raw move of a split action that writes `written` writes an S cell, which
    /// a T step never does: the class part would overwrite it.
    pub(super) fn writes_s(&self, written: &[usize]) -> bool {
        written.iter().any(|&c| self.s[c])
    }

    /// The cells of `written` that may change the inputs, ascending as `written` is.
    pub(super) fn moving(&self, written: &[usize]) -> Vec<usize> {
        (written.iter().copied())
            .filter(|&c| self.moves_inputs[c])
            .collect()
    }

    /// The values each of `tuples`, the moves of an event that writes `written`, writes on
    /// `moving`, some of those cells.
    pub(super) fn moved(
        &self,
        written: &[usize],
        moving: &[usize],
        tuples: &[(Bytes, Bytes)],
    ) -> Vec<Vec<u8>> {
        let at: Vec<usize> = (moving.iter())
            .map(|c| {
                (written.iter())
                    .position(|w| w == c)
                    .expect("a written cell")
            })
            .collect();
        (tuples.iter())
            .map(|(_, v)| at.iter().map(|&i| v[i]).collect())
            .collect()
    }

    /// `parts_of`, the rows shared out among threads when the pairs are many.
    pub(super) fn parts(
        &self,
        ts: &TransitionSystem,
        fills: [&[u8]; 2],
        rows: &[Vec<u8>],
        cells: &[usize],
        values: &[Vec<u8>],
    ) -> Result<(Vec<Tuple>, Vec<Tuple>), GaveUp> {
        if rows.len().saturating_mul(values.len()) < SIDE_BY_SIDE {
            return self.parts_of(ts, fills, rows, cells, values);
        }
        let helpers = Helpers::take();
        let threads = helpers.count() + 1;
        let made = in_parallel(
            rows.chunks(rows.len().div_ceil(threads)).collect(),
            threads,
            |rows| self.parts_of(ts, fills, rows, cells, values),
        );
        drop(helpers);
        let (mut ok, mut lost): (Vec<Tuple>, Vec<Tuple>) = (Vec::new(), Vec::new());
        for part in made {
            let (fine, missed) = part?;
            ok.extend(fine);
            lost.extend(missed);
        }
        // A stable sort merges the threads' sorted runs.
        ok.sort();
        lost.sort();
        Ok((ok, lost))
    }

    /// `part` of each of `rows` with each of `values`, sorted: the tuples of the pairs whose
    /// class the tables hold, and those of the rest.
    fn parts_of(
        &self,
        ts: &TransitionSystem,
        fills: [&[u8]; 2],
        rows: &[Vec<u8>],
        cells: &[usize],
        values: &[Vec<u8>],
    ) -> Result<(Vec<Tuple>, Vec<Tuple>), GaveUp> {
        let r = ts.reduction().expect("the split of a reduced system");
        let mut states = fills.map(|fill| State(fill.into()));
        let mut nexts = states.clone();
        let (mut before, mut after) = ([Vec::new(), Vec::new()], Vec::new());
        let (mut ok, mut lost): (Vec<Tuple>, Vec<Tuple>) = (Vec::new(), Vec::new());
        for kb in rows {
            let mut class = [None; 2];
            for i in 0..2 {
                for (&c, &x) in self.key.iter().zip(kb) {
                    (states[i].0[c], nexts[i].0[c]) = (x, x);
                }
                r.input_bytes_into(ts, &states[i], &mut before[i]);
                class[i] = r.class(ts, &states[i]);
            }
            for v in values {
                let mut fine = [true; 2];
                for (i, next) in nexts.iter_mut().enumerate() {
                    for (&c, &x) in cells.iter().zip(v) {
                        next.0[c] = x;
                    }
                    r.input_bytes_into(ts, next, &mut after);
                    if after != before[i] {
                        match class[i].and_then(|c| r.recanon(c, &before[i], &after)) {
                            Some(to) => r.write(StateSlice::new_mut(&mut next.0), r.rep(to)),
                            None => fine[i] = false,
                        }
                    }
                }
                let [a, b] = &nexts;
                if fine[0] != fine[1] || self.key.iter().any(|&c| a.0[c] != b.0[c]) {
                    return Err(GaveUp::Inexact);
                }
                let tuple: Tuple = (self.key.iter().zip(kb))
                    .map(|(&c, &x)| (Some(x), a.0[c]))
                    .collect();
                #[cfg(any(test, feature = "shadow"))]
                {
                    let want = self.part(ts, &mut fills.map(|f| State(f.into())), kb, cells, v);
                    assert!(
                        want.is_ok_and(|want| want == (fine[0], tuple.clone())),
                        "shadow: Split::parts: the pair of {kb:?} and {v:?} on {cells:?} is not what Split::part makes of it"
                    );
                    #[cfg(feature = "shadow")]
                    crate::shadow::compared(crate::shadow::Twin::ClassParts);
                }
                match fine[0] {
                    true => ok.push(tuple),
                    false => lost.push(tuple),
                }
                // A step writes key cells alone: `cells` and the S cells.
                for next in &mut nexts {
                    for (&c, &x) in self.key.iter().zip(kb) {
                        next.0[c] = x;
                    }
                }
            }
        }
        ok.sort_unstable();
        lost.sort_unstable();
        Ok((ok, lost))
    }

    /// The class part of one key projection `kb` and written values `v` on `cells`: whether
    /// the tables hold its class, and its tuple over the key. `states` fill the cells outside
    /// the key two ways, as the learner's two fills do (`Learner::learn`): parts that differ
    /// read such a cell, `GaveUp::Inexact`. The twin of `parts`.
    #[cfg(any(test, feature = "shadow"))]
    fn part(
        &self,
        ts: &TransitionSystem,
        states: &mut [State; 2],
        kb: &[u8],
        cells: &[usize],
        v: &[u8],
    ) -> Result<(bool, Tuple), GaveUp> {
        let r = ts.reduction().expect("the split of a reduced system");
        let [a, b] = states.each_mut().map(|state| {
            for (&c, &x) in self.key.iter().zip(kb) {
                state.0[c] = x;
            }
            let before = r.input_bytes(ts, state);
            let class = r.class(ts, state);
            let mut next = state.clone();
            for (&c, &x) in cells.iter().zip(v) {
                next.0[c] = x;
            }
            let after = r.input_bytes(ts, &next);
            let mut fine = true;
            if after != before {
                match class.and_then(|c| r.recanon(c, &before, &after)) {
                    Some(to) => r.write(StateSlice::new_mut(&mut next.0), r.rep(to)),
                    None => fine = false,
                }
            }
            let tuple: Tuple = (self.key.iter().zip(kb))
                .map(|(&c, &b)| (Some(b), next.0[c]))
                .collect();
            (fine, tuple)
        });
        match a == b {
            true => Ok(a),
            false => Err(GaveUp::Inexact),
        }
    }
}

/// The relations of one round, the split events' conjoined with their class part.
pub(in crate::lifecycle::symbolic) struct Composed {
    /// Per event, its relation.
    pub(in crate::lifecycle::symbolic) roots: Vec<u32>,
    /// Per split event whose class part misses a pair, the moves into those pairs.
    pub(in crate::lifecycle::symbolic) fails: Vec<u32>,
    /// The cells of the class relations built (`over_cost`).
    pub(super) work: u128,
}

/// The pairs of a key projection and written values from which `Split::parts` works on several
/// threads.
const SIDE_BY_SIDE: usize = 4_096;

/// Conjoins each event of `events` whose group's action is split (`acts`, per event's group)
/// and which writes a cell that may move the inputs with the class part of the set `cur` of
/// `m`; `raw` holds each event's raw relation. `fill` fills the cells outside the key.
#[allow(clippy::too_many_arguments)]
pub(in crate::lifecycle::symbolic) fn compose(
    ts: &TransitionSystem,
    split: &Split,
    m: &Mdd,
    cur: u32,
    level_of: &[usize],
    rels: &mut Rels,
    events: &[Event],
    split_event: &dyn Fn(&Event) -> bool,
    raw: &[u32],
    fills: [&[u8]; 2],
    scratch: &mut Slot,
) -> Result<Composed, GaveUp> {
    // Per cells written that may move the inputs, the values the raw events write there.
    let mut by_cells: BTreeMap<Vec<usize>, Vec<Vec<u8>>> = BTreeMap::new();
    let mut moving_of: Vec<Option<Vec<usize>>> = Vec::with_capacity(events.len());
    for e in events {
        if !split_event(e) {
            moving_of.push(None);
            continue;
        }
        if split.writes_s(&e.written) {
            return Err(GaveUp::Inexact);
        }
        let moving = split.moving(&e.written);
        if moving.is_empty() {
            moving_of.push(None);
            continue;
        }
        let values = by_cells.entry(moving.clone()).or_default();
        values.extend(split.moved(&e.written, &moving, &e.tuples));
        moving_of.push(Some(moving));
    }
    let mut out = Composed {
        roots: raw.to_vec(),
        fails: Vec::new(),
        work: 0,
    };
    if by_cells.is_empty() {
        return Ok(out);
    }
    let (p, root) = projection(m, cur, &split.key, level_of);
    if p.full {
        return Err(GaveUp::Ids);
    }
    let rows_count = p.count(root).ok_or(GaveUp::Count)?;
    let tuple_bytes = size_of::<Tuple>() as u64 + boxed(2 * split.key.len());
    if !scratch.set(super::rows_bytes(rows_count, split.key.len())) {
        return Err(GaveUp::Memory);
    }
    let rows = p.rows_of(root, rows_count);
    drop(p);
    let levels: Vec<usize> = split.key.iter().map(|&c| level_of[c]).collect();
    // Per cells written, the class relation and the relation of the pairs it misses.
    let mut class_of: FastMap<Vec<usize>, (u32, Option<u32>)> = FastMap::default();
    let mut held = 0u64;
    for (cells, mut values) in by_cells {
        values.sort_unstable();
        values.dedup();
        let n = (rows.len() as u64).saturating_mul(values.len() as u64);
        held = held.saturating_add(n.saturating_mul(tuple_bytes));
        if !scratch.set(super::rows_bytes(rows_count, split.key.len()).saturating_add(held)) {
            return Err(GaveUp::Memory);
        }
        let (ok, lost) = split.parts(ts, fills, &rows, &cells, &values)?;
        out.work += ((ok.len() + lost.len()) * split.key.len()) as u128;
        let fail = (!lost.is_empty()).then(|| rels.build(&lost, &levels));
        class_of.insert(cells, (rels.build(&ok, &levels), fail));
    }
    let mut memo = FastMap::default();
    for (i, moving) in moving_of.iter().enumerate() {
        let Some(moving) = moving else { continue };
        let (class, fail) = class_of[moving];
        // An empty conjunction moves no state, as `IDENTITY` does in saturation.
        out.roots[i] = (rels.conjoin(raw[i], class, &mut memo)).unwrap_or(IDENTITY);
        if let Some(fail) = fail {
            out.fails.extend(rels.conjoin(raw[i], fail, &mut memo));
        }
        if !rels.report() {
            return Err(GaveUp::Memory);
        }
    }
    let memo_bytes = table::<((u32, u32), Option<u32>)>(memo.capacity());
    if !scratch.set(held.saturating_add(memo_bytes)) {
        return Err(GaveUp::Memory);
    }
    Ok(out)
}
