//! The deadlock reader (claim N14) on the engine's set: per open state `v` of a state model
//! and slot `k`, the states that can leave are the least `X` with
//! `X = Leave ∪ (A ∩ pre(X))` inside `A = R ∩ present_k ∩ c_k = v`, where `Leave` is the
//! states of `A` with a move out of `A` (`pre(R \ A)`), and `pre` the pre-image under the
//! learned relations. A state of `A` outside `X` holds an instance no path moves off `v`: a
//! `Deadlock`. This is `leave_cells` and `mark_backward` of `findings.rs`, on sets: a move
//! that writes nothing stays in `A`, as a self-loop does there.
//!
//! The relations are exact on R: each was learned from every projection of R onto its
//! action's reads, so `pre(Y) ∩ R` is the states of R with a move into `Y`.
//!
//! The least `X` is a saturation backward and within `A` (Zhao and Ciardo, ATVA 2009): over
//! one relation a level (`merged`), each node is closed under the relations below it before
//! its own fire, and no node outside `A` is made.
//!
//! The sets of one value and slot are made in R's diagram and are of no use to the next, so
//! after each the diagram drops every node R does not reach (`Mdd::collect`), and the memos,
//! keyed by those nodes, go with it. The memos are charged to the engine's meter as
//! saturation's are, so a pool that refuses them stops the reader as it stops the diagram.
//! The pool alone bounds the diagram while the reader reads it.

use std::collections::HashMap;

use crate::fasthash::FastMap;
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::explore::BoundSteps;
use crate::lifecycle::expr::State;
use crate::lifecycle::findings::{bound_tests, ExitArm, Progress, ValueProgress};
use crate::lifecycle::narrow::{id32, id8};
use crate::lifecycle::reduce::Step;
use crate::lifecycle::types::{ActId, EntId, Value, VarId};
use crate::lifecycle::TransitionSystem;

use super::learn::{Reached, MOST_BINDINGS};
use super::mdd::{Mdd, Row, EMPTY, ONE};
use super::meter::{table_with, Memo, Part, Slot};
use super::read::{project_rows, Reader, Stop, PRESENT};
use super::saturate::{sources, Rels, IDENTITY};
use super::witness::{on_set, reached_from, Search};

#[cfg(any(test, feature = "shadow"))]
pub(super) mod reference;

/// Rows as a tree by their values in order, equal subtrees shared.
#[derive(Default)]
struct RowTree {
    kids: Vec<Vec<(u8, u32)>>,
    ids: FastMap<Vec<(u8, u32)>, u32>,
}

impl RowTree {
    /// The node of `rows`, which ascend and agree on their first `depth` values.
    fn of(&mut self, rows: &[&[u8]], depth: usize) -> u32 {
        let kids: Vec<(u8, u32)> = match depth == rows[0].len() {
            true => Vec::new(),
            false => (rows.chunk_by(|a, b| a[depth] == b[depth]))
                .map(|same| (same[0][depth], self.of(same, depth + 1)))
                .collect(),
        };
        if let Some(&id) = self.ids.get(&kids) {
            return id;
        }
        let id = id32(self.kids.len());
        self.kids.push(kids.clone());
        self.ids.insert(kids, id);
        id
    }
}

/// The set operations of the reader, with their memos, on one diagram. The traces of
/// `witness.rs` use them too.
pub(super) struct Ops<'a> {
    pub(super) m: &'a mut Mdd,
    pub(super) rels: &'a Rels,
    and: FastMap<(u32, u32), u32>,
    minus: FastMap<(u32, u32), u32>,
    pre: FastMap<(u32, u32), u32>,
    post: FastMap<(u32, u32), u32>,
    select: FastMap<(u32, usize, u8), u32>,
    /// `closed`'s and `closed_pre`'s.
    closed: FastMap<(u32, u32), u32>,
    closed_pre: FastMap<(u32, u32, u32), u32>,
    pre_in: FastMap<(u32, u32, u32), u32>,
    /// `within`'s, of one call of `with_rows`.
    within: FastMap<(u32, u32), u32>,
    /// What the memos hold of the engine's meter, as `Part::Memos`.
    slot: Option<Slot>,
}

impl<'a> Ops<'a> {
    pub(super) fn new(m: &'a mut Mdd, rels: &'a Rels) -> Ops<'a> {
        let slot = m.meter().map(|meter| meter.slot(Part::Memos));
        Ops {
            m,
            rels,
            and: HashMap::default(),
            minus: HashMap::default(),
            pre: HashMap::default(),
            post: HashMap::default(),
            select: HashMap::default(),
            closed: HashMap::default(),
            closed_pre: HashMap::default(),
            pre_in: HashMap::default(),
            within: HashMap::default(),
            slot,
        }
    }

    /// Whether the memos may take one more entry; when the meter refuses the growth, the
    /// diagram is made `full` and the caller stores nothing. Once the diagram is `full` every
    /// result is wrong, so the operations stop there, as saturation does.
    fn fits(&mut self) -> bool {
        let (a, m, p, s) = (&self.and, &self.minus, &self.pre, &self.select);
        let (q, c, b) = (&self.post, &self.closed, &self.closed_pre);
        let (i, w) = (&self.pre_in, &self.within);
        let room = |len: usize, cap: usize| len < cap;
        if room(a.len(), a.capacity())
            && room(m.len(), m.capacity())
            && room(p.len(), p.capacity())
            && room(q.len(), q.capacity())
            && room(s.len(), s.capacity())
            && room(c.len(), c.capacity())
            && room(b.len(), b.capacity())
            && room(i.len(), i.capacity())
            && room(w.len(), w.capacity())
        {
            return !self.m.full;
        }
        let bytes = table_with::<((u32, u32), u32)>(a.len(), a.capacity(), 1)
            + table_with::<((u32, u32), u32)>(m.len(), m.capacity(), 1)
            + table_with::<((u32, u32), u32)>(p.len(), p.capacity(), 1)
            + table_with::<((u32, u32), u32)>(q.len(), q.capacity(), 1)
            + table_with::<((u32, usize, u8), u32)>(s.len(), s.capacity(), 1)
            + table_with::<((u32, u32), u32)>(c.len(), c.capacity(), 1)
            + table_with::<((u32, u32, u32), u32)>(b.len(), b.capacity(), 1)
            + table_with::<((u32, u32, u32), u32)>(i.len(), i.capacity(), 1)
            + table_with::<((u32, u32), u32)>(w.len(), w.capacity(), 1);
        let fits = self.slot.as_mut().is_none_or(|s| s.set(bytes));
        self.m.full |= !fits;
        fits
    }

    pub(super) fn and(&mut self, a: u32, b: u32) -> u32 {
        if a == EMPTY || b == EMPTY || self.m.full {
            return EMPTY;
        }
        if a == b || a == ONE {
            return b;
        }
        let key = (a.min(b), a.max(b));
        if let Some(r) = self.and.get(&key) {
            return *r;
        }
        let l = self.m.level(a);
        let ch: Vec<u32> = (0..self.m.dom(l))
            .map(|i| {
                let (x, y) = (self.m.kid(a, i), self.m.kid(b, i));
                self.and(x, y)
            })
            .collect();
        let r = self.m.mk(l, &ch);
        if self.fits() {
            self.and.insert(key, r);
        }
        r
    }

    pub(super) fn minus(&mut self, a: u32, b: u32) -> u32 {
        if a == EMPTY || a == b || self.m.full {
            return EMPTY;
        }
        if b == EMPTY {
            return a;
        }
        if let Some(r) = self.minus.get(&(a, b)) {
            return *r;
        }
        let l = self.m.level(a);
        let ch: Vec<u32> = (0..self.m.dom(l))
            .map(|i| {
                let (x, y) = (self.m.kid(a, i), self.m.kid(b, i));
                self.minus(x, y)
            })
            .collect();
        let r = self.m.mk(l, &ch);
        if self.fits() {
            self.minus.insert((a, b), r);
        }
        r
    }

    /// The rows of `a` whose value at `level` is `value`.
    pub(super) fn select(&mut self, a: u32, level: usize, value: u8) -> u32 {
        if a <= ONE || self.m.full {
            return a;
        }
        if let Some(r) = self.select.get(&(a, level, value)) {
            return *r;
        }
        let l = self.m.level(a);
        let ch: Vec<u32> = match l == level {
            true => (0..self.m.dom(l))
                .map(|i| match i == usize::from(value) {
                    true => self.m.kid(a, i),
                    false => EMPTY,
                })
                .collect(),
            false => (0..self.m.dom(l))
                .map(|i| {
                    let k = self.m.kid(a, i);
                    self.select(k, level, value)
                })
                .collect(),
        };
        let r = self.m.mk(l, &ch);
        if self.fits() {
            self.select.insert((a, level, value), r);
        }
        r
    }

    /// The rows of `a` that `holds`, a test that reads only `cells`, each a cell of the system
    /// and where `state` holds it. The other cells of `state` keep what they hold.
    fn those(
        &mut self,
        a: u32,
        level_of: &[usize],
        cells: &[(usize, usize)],
        state: &mut State,
        mut holds: impl FnMut(&State) -> bool,
    ) -> Result<u32, Stop> {
        let own: Vec<usize> = cells.iter().map(|c| c.0).collect();
        let p = project_rows(self.m, a, level_of, &own)?;
        let (own, rows) = &*p;
        let at: Vec<usize> = (own.iter())
            .map(|c| {
                cells
                    .iter()
                    .find(|x| x.0 == *c)
                    .expect("a cell of the test")
                    .1
            })
            .collect();
        let held: Vec<&[u8]> = (rows.iter())
            .filter(|row| {
                for (&c, &v) in at.iter().zip(*row) {
                    state.0[c] = v;
                }
                holds(state)
            })
            .map(Vec::as_slice)
            .collect();
        if held.len() == rows.len() {
            return Ok(a);
        }
        let levels: Vec<usize> = own.iter().map(|&c| level_of[c]).collect();
        let out = self.with_rows(a, &levels, &held);
        match self.m.full {
            true => Err(Stop::Wide),
            false => Ok(out),
        }
    }

    /// The rows of `a` whose values at `levels`, which descend, are one of `rows`, which ascend.
    fn with_rows(&mut self, a: u32, levels: &[usize], rows: &[&[u8]]) -> u32 {
        if rows.is_empty() {
            return EMPTY;
        }
        let mut tree = RowTree::default();
        let root = tree.of(rows, 0);
        self.within.clear();
        self.within(a, levels, &tree, root)
    }

    /// `with_rows` below the first levels, whose values led to node `at` of `tree`.
    fn within(&mut self, a: u32, levels: &[usize], tree: &RowTree, at: u32) -> u32 {
        let Some((&level, below)) = levels.split_first() else {
            return a;
        };
        if a == EMPTY || self.m.full {
            return EMPTY;
        }
        if let Some(r) = self.within.get(&(a, at)) {
            return *r;
        }
        let l = self.m.level(a);
        let mut ch = vec![EMPTY; self.m.dom(l)];
        if l == level {
            for &(v, next) in &tree.kids[at as usize] {
                let k = self.m.kid(a, usize::from(v));
                ch[usize::from(v)] = self.within(k, below, tree, next);
            }
        } else {
            for (i, c) in ch.iter_mut().enumerate() {
                let k = self.m.kid(a, i);
                *c = self.within(k, levels, tree, at);
            }
        }
        let r = self.m.mk(l, &ch);
        if self.fits() {
            self.within.insert((a, at), r);
        }
        r
    }

    /// The rows with a step under relation node `r` into a row of `s`: `Sat::image`, backward.
    pub(super) fn pre(&mut self, s: u32, r: u32) -> u32 {
        if s == EMPTY || self.m.full {
            return EMPTY;
        }
        if r == IDENTITY {
            return s;
        }
        if let Some(x) = self.pre.get(&(s, r)) {
            return *x;
        }
        let l = self.m.level(s);
        let d = self.m.dom(l);
        let mut ch = vec![EMPTY; d];
        if l > self.rels.lvl[r as usize] {
            for (i, c) in ch.iter_mut().enumerate() {
                let k = self.m.kid(s, i);
                *c = self.pre(k, r);
            }
        } else {
            let rels = self.rels;
            for &(x, y, below) in &rels.ents[r as usize] {
                let k = self.m.kid(s, usize::from(y));
                let f = self.pre(k, below);
                let from = match x {
                    None => 0..d,
                    Some(x) => usize::from(x)..usize::from(x) + 1,
                };
                for i in from {
                    ch[i] = self.m.union(ch[i], f);
                }
            }
        }
        let t = self.m.mk(l, &ch);
        if self.fits() {
            self.pre.insert((s, r), t);
        }
        t
    }

    /// The rows of `a` with a step under relation node `r` into a row of `s`. No node outside
    /// `a` is made.
    pub(super) fn pre_in(&mut self, a: u32, s: u32, r: u32) -> u32 {
        if a == EMPTY || s == EMPTY || self.m.full {
            return EMPTY;
        }
        if r == IDENTITY {
            return self.and(a, s);
        }
        if let Some(x) = self.pre_in.get(&(a, s, r)) {
            return *x;
        }
        let t = self.step_back(a, s, r, Self::pre_in);
        if self.fits() {
            self.pre_in.insert((a, s, r), t);
        }
        t
    }

    /// One level of the pre-image of `s` under `r` within `a`, `below` giving the level under
    /// it.
    fn step_back(
        &mut self,
        a: u32,
        s: u32,
        r: u32,
        mut below: impl FnMut(&mut Self, u32, u32, u32) -> u32,
    ) -> u32 {
        let l = self.m.level(s);
        let d = self.m.dom(l);
        let mut ch = vec![EMPTY; d];
        if l > self.rels.lvl[r as usize] {
            for (i, c) in ch.iter_mut().enumerate() {
                let (x, y) = (self.m.kid(a, i), self.m.kid(s, i));
                *c = below(self, x, y, r);
            }
        } else {
            let rels = self.rels;
            for &(x, y, next) in &rels.ents[r as usize] {
                let to = self.m.kid(s, usize::from(y));
                for from in sources(x, d) {
                    let f = below(self, self.m.kid(a, from), to, next);
                    ch[from] = self.m.union(ch[from], f);
                }
            }
        }
        self.m.mk(l, &ch)
    }

    /// The rows of `a` with a path inside `a` to a row of `s`, a subset of `a`, that steps by
    /// the relations of `by_top` (`merged`) whose support lies in the levels of `a`.
    fn closed(&mut self, a: u32, s: u32, by_top: &[Option<u32>]) -> u32 {
        // All of `a` holds nothing more.
        if s == EMPTY || s == a || self.m.full {
            return s;
        }
        if let Some(x) = self.closed.get(&(a, s)) {
            return *x;
        }
        let l = self.m.level(s);
        let mut ch: Vec<u32> = (0..self.m.dom(l))
            .map(|i| {
                let (x, y) = (self.m.kid(a, i), self.m.kid(s, i));
                self.closed(x, y, by_top)
            })
            .collect();
        // A union of sets closed under the relations below this level is closed under them.
        let rels = self.rels;
        let ents = by_top[l].map_or(&[][..], |r| &rels.ents[r as usize]);
        let mut changed = true;
        while changed && !self.m.full {
            changed = false;
            for &(x, y, below) in ents {
                for from in sources(x, ch.len()) {
                    let to = ch[usize::from(y)];
                    let f = self.closed_pre(self.m.kid(a, from), to, below, by_top);
                    let u = self.m.union(ch[from], f);
                    changed |= u != ch[from];
                    ch[from] = u;
                }
            }
        }
        let t = self.m.mk(l, &ch);
        if self.fits() {
            self.closed.insert((a, s), t);
        }
        t
    }

    /// The rows of `a` with a step under relation node `r` into a row of `s`, then `closed`.
    fn closed_pre(&mut self, a: u32, s: u32, r: u32, by_top: &[Option<u32>]) -> u32 {
        if a == EMPTY || s == EMPTY || self.m.full {
            return EMPTY;
        }
        if r == IDENTITY {
            // `s` was closed within another set than `a`.
            let both = self.and(a, s);
            return self.closed(a, both, by_top);
        }
        if let Some(x) = self.closed_pre.get(&(a, s, r)) {
            return *x;
        }
        let t = self.step_back(a, s, r, |ops, a, s, r| ops.closed_pre(a, s, r, by_top));
        let t = self.closed(a, t, by_top);
        if self.fits() {
            self.closed_pre.insert((a, s, r), t);
        }
        t
    }

    /// The rows a step under relation node `r` takes a row of `s` to: `Sat::image`, without
    /// saturating.
    pub(super) fn post(&mut self, s: u32, r: u32) -> u32 {
        if s == EMPTY || self.m.full {
            return EMPTY;
        }
        if r == IDENTITY {
            return s;
        }
        if let Some(x) = self.post.get(&(s, r)) {
            return *x;
        }
        let l = self.m.level(s);
        let d = self.m.dom(l);
        let mut ch = vec![EMPTY; d];
        if l > self.rels.lvl[r as usize] {
            for (i, c) in ch.iter_mut().enumerate() {
                let k = self.m.kid(s, i);
                *c = self.post(k, r);
            }
        } else {
            let rels = self.rels;
            for &(x, y, below) in &rels.ents[r as usize] {
                for from in sources(x, d) {
                    let k = self.m.kid(s, from);
                    let f = self.post(k, below);
                    let to = usize::from(y);
                    ch[to] = self.m.union(ch[to], f);
                }
            }
        }
        let t = self.m.mk(l, &ch);
        if self.fits() {
            self.post.insert((s, r), t);
        }
        t
    }
}

/// `state_model_findings`' deadlocks of `e` on R: an instance that can get stuck is a finding.
/// With `every`, each value's first stuck slot at the highest severity is a `Progress::Stuck`,
/// with what blocks each way out and a trace the engine found (`witness.rs`); without, the
/// first is `Stop::Found`.
#[cfg(test)]
pub(super) fn deadlocks(
    ts: &TransitionSystem,
    r: &mut Reached,
    e: EntId,
    every: bool,
) -> Result<Vec<ValueProgress>, Stop> {
    deadlocks_at(ts, r, e, every).map(|(found, _)| found)
}

/// Where a `Progress::Stuck` of `deadlocks` is: the stuck slot and the trace's last state, not
/// lifted.
pub(super) type StuckAt = Option<(usize, State)>;

/// `deadlocks`, with where each deadlock it traced is, by value.
pub(super) fn deadlocks_at(
    ts: &TransitionSystem,
    r: &mut Reached,
    e: EntId,
    every: bool,
) -> Result<(Vec<ValueProgress>, Vec<StuckAt>), Stop> {
    let open = ts.open_states(e, &ts.state_model_values(e));
    let mut at = Vec::with_capacity(open.len());
    if open.is_empty() {
        return Ok((Vec::new(), at));
    }
    let moves = Moves::of(r)?;
    let exists = ts.offset(ts.entity(e).exists);
    let level_of = r.level_of.clone();
    let search = Search::new(ts, r)?;
    let slots = ts.slots(e);
    let mut out = Vec::with_capacity(open.len());
    for (var, value, exits) in open {
        let levels = |k: usize| [level_of[exists + k], level_of[ts.offset(var) + k]];
        let levels: Vec<[usize; 2]> = (0..slots).map(levels).collect();
        let mut progress = Progress::Leaves;
        let mut stuck_at = None;
        if !every {
            // One slot's sets at a time: the diagram drops them before the next.
            for &l in &levels {
                if on_set(r, |ops, whole| stuck_set(ops, whole, &moves, l, value.0))? != EMPTY {
                    return Err(Stop::Found(Reader::Deadlock));
                }
            }
        } else {
            let found = on_set(r, |ops, whole| {
                let mut sets = Vec::with_capacity(levels.len());
                let (mut any, mut errors) = (EMPTY, EMPTY);
                for (k, &l) in levels.iter().enumerate() {
                    let set = stuck_set(ops, whole, &moves, l, value.0)?;
                    let seeds = boundary_states(ts, ops, set, &level_of, &exits, (var, id8(k)))?;
                    let permanent = if seeds == EMPTY {
                        set
                    } else {
                        without_path_to(ops, set, &moves, seeds)?
                    };
                    any = ops.m.union(any, set);
                    errors = ops.m.union(errors, permanent);
                    sets.push((set, permanent));
                }
                if any == EMPTY {
                    return Ok(None);
                }
                let target = if errors != EMPTY { errors } else { any };
                let (first, steps) = search.path(ts, ops, whole, target)?;
                let last = steps.last().map_or(&first, |s| &s.2);
                let row = search.row(last);
                let k = (sets.iter())
                    .position(|&(set, permanent)| {
                        ops.m
                            .contains(if errors != EMPTY { permanent } else { set }, &row)
                    })
                    .ok_or(Stop::NoTrace)?;
                Ok(Some((k, first, steps)))
            })?;
            if let Some((k, first, steps)) = found {
                let last = steps.last().map_or(&first, |s| &s.2).clone();
                let diag = stuck_diag(ts, r, (e, var, value, k), &exits, (first, steps))?;
                stuck_at = Some((k, last));
                // `at` indexes an explicit run's states, which a set has none of.
                progress = Progress::Stuck {
                    at: 0,
                    diag: Box::new(diag),
                };
            }
        }
        out.push(ValueProgress {
            var,
            value,
            progress,
        });
        at.push(stuck_at);
    }
    Ok((out, at))
}

/// The cells that say what blocks the way out `x`: those its step reads, those of each step
/// that would create a row for it, and every entity's existence.
fn exit_cells(ts: &TransitionSystem, x: &ExitArm) -> Vec<usize> {
    let mut cells = Vec::new();
    for act in ts.wide_exit(x.act()).acts() {
        for &(offset, len) in ts.plans()[act.index()].reads.iter() {
            cells.extend(offset..offset + len);
        }
    }
    for decl in ts.entities() {
        let at = ts.offset(decl.exists);
        cells.extend(at..at + ts.slots_of(&ts.var(decl.exists).kind));
    }
    cells
}

/// The most stuck states a bound is tested on at once, not a binding at a time.
const FEW: u128 = 4096;

/// `boundary_set`'s states, held to `reference::boundary_set` in a test or `shadow` build, with
/// each bound tested both ways.
fn boundary_states(
    ts: &TransitionSystem,
    ops: &mut Ops,
    stuck: u32,
    level_of: &[usize],
    exits: &[ExitArm],
    at: (VarId, u8),
) -> Result<u32, Stop> {
    let got = boundary_set(ts, ops, stuck, level_of, exits, at, FEW)?;
    #[cfg(any(test, feature = "shadow"))]
    reference::check_boundary_set(ts, ops, stuck, level_of, exits, at, got)?;
    Ok(got)
}

/// Stuck states with a direct exit at a wider bound (`WideExit`). Each bound is tested on the
/// rows of the cells its test reads, over the stuck states no earlier test took; past `few` of
/// them a binding at a time, which reads fewer cells.
fn boundary_set(
    ts: &TransitionSystem,
    ops: &mut Ops,
    stuck: u32,
    level_of: &[usize],
    exits: &[ExitArm],
    (var, k): (VarId, u8),
    few: u128,
) -> Result<u32, Stop> {
    let mut rest = stuck;
    if stuck == EMPTY {
        return Ok(EMPTY);
    }
    let mut state = ts.base_state();
    for test in bound_tests(ts, exits, var, k) {
        if rest == EMPTY {
            break;
        }
        // A bound on rows blocks only where some entity the step creates has no free slot.
        let tested = match test.full() {
            None => rest,
            Some(full) => {
                let mut tested = EMPTY;
                for cells in full {
                    // A deleted row's slot is not free either.
                    let full = cells.fold(rest, |s, c| {
                        let free = ops.select(s, level_of[c], Value::ABSENT.0);
                        ops.minus(s, free)
                    });
                    tested = ops.m.union(tested, full);
                }
                tested
            }
        };
        if tested == EMPTY {
            continue;
        }
        let steps = match ops.m.count(tested) {
            Some(n) if n <= few => None,
            _ => test.steps(MOST_BINDINGS),
        };
        let left = match steps {
            None => {
                let cells: Vec<(usize, usize)> = test.cells().iter().map(|&c| (c, c)).collect();
                let blocked =
                    ops.those(tested, level_of, &cells, &mut state, |s| test.blocks(s))?;
                ops.minus(tested, blocked)
            }
            Some(steps) => not_taken(ops, tested, level_of, &steps)?,
        };
        let taken = ops.minus(tested, left);
        rest = ops.minus(rest, taken);
        if ops.m.full {
            return Err(Stop::Wide);
        }
    }
    Ok(ops.minus(stuck, rest))
}

/// The states of `set` where no step of `steps` takes the way out.
fn not_taken(ops: &mut Ops, set: u32, level_of: &[usize], steps: &BoundSteps) -> Result<u32, Stop> {
    let mut left = set;
    let mut state = steps.room.base_state();
    let firsts: Vec<Option<(ActId, &[u8])>> = match &steps.first {
        None => vec![None],
        Some((act, all)) => all.iter().map(|b| Some((*act, b.as_slice()))).collect(),
    };
    for first in firsts {
        let mut from = match first {
            None => left,
            Some(at) => {
                let cells = steps.first_cells(at);
                ops.those(left, level_of, &cells, &mut state, |s| steps.runs(at, s))?
            }
        };
        for last in &steps.last {
            if from == EMPTY {
                break;
            }
            let cells = steps.cells(first, last);
            let taken = ops.those(from, level_of, &cells, &mut state, |s| {
                steps.takes(first, last, s)
            })?;
            from = ops.minus(from, taken);
            left = ops.minus(left, taken);
        }
    }
    Ok(left)
}

/// The `Deadlock` of slot `k` of `e` at `value` of `var` at the end of `path`, a path to a
/// state of R where no path moves it: each of `exits` with what blocks it over the states that
/// state reaches, as `state_model_findings` reads them (`TransitionSystem::exit_of`), and the
/// path as its trace.
/// The states are read on R's projection onto the cells the exit's action reads
/// (`Plan::reads`) and every entity's existence, filled from `at`: what blocks a step is
/// read off those cells alone, as the step cache keys a step by them.
fn stuck_diag(
    ts: &TransitionSystem,
    r: &mut Reached,
    (e, var, value, k): (EntId, VarId, Value, usize),
    exits: &[ExitArm],
    (first, steps): (State, Vec<Step>),
) -> Result<StateDiag, Stop> {
    let level_of = r.level_of.clone();
    let at = steps.last().map_or(&first, |s| &s.2);
    // The slot is present at `value` at the trace's end and in every state it reaches there.
    let cells = [ts.offset(ts.entity(e).exists) + k, ts.offset(var) + k];
    let read = reached_from(r, at, |m, held| {
        let p = project_rows(m, held, &level_of, &cells)?;
        let (read, kept) = &*p;
        let want: Vec<u8> = (read.iter())
            .map(|&c| if c == cells[0] { PRESENT } else { value.0 })
            .collect();
        if *kept != [want] || at.0[cells[0]] != PRESENT || at.0[cells[1]] != value.0 {
            return Err(Stop::NoTrace);
        }
        let mut out = Vec::with_capacity(exits.len());
        for x in exits {
            let p = project_rows(m, held, &level_of, &exit_cells(ts, x))?;
            let (cells, rows) = &*p;
            let states: Vec<State> = (rows.iter())
                .map(|row| {
                    let mut s = at.clone();
                    for (&c, &v) in cells.iter().zip(row) {
                        s.0[c] = v;
                    }
                    s
                })
                .collect();
            out.push(ts.exit_of(var, x, k, &states));
        }
        Ok(out)
    })?;
    let mut diag = ts.deadlock_of(e, var, value, k, read);
    // A path that fails to replay or lift is the engine's, not the model's: explicit BFS
    // runs the cone and prints its own.
    let (trace, _) = ts.path_trace(&first, &steps).map_err(|_| Stop::NoTrace)?;
    *diag.trace_mut().expect("a deadlock has a trace") = trace;
    Ok(diag)
}

/// Relations of R's moves, merged so that a set is taken through one a level.
pub(super) struct Moves {
    /// Per level, the union of the relations whose top support level it is.
    pub(super) by_top: Vec<Option<u32>>,
    /// The relations, which `by_top` is held to.
    #[cfg(any(test, feature = "shadow"))]
    pub(super) roots: Vec<u32>,
}

impl Moves {
    /// The moves of `r`, their unions made in its relations.
    pub(super) fn of(r: &mut Reached) -> Result<Moves, Stop> {
        let roots: Vec<u32> = (r.roots.iter().copied())
            .filter(|&x| x != IDENTITY)
            .collect();
        Moves::merged(r, roots)
    }

    /// The moves of `roots`, relations of `r` that are not `IDENTITY`.
    pub(super) fn merged(r: &mut Reached, roots: Vec<u32>) -> Result<Moves, Stop> {
        let dom: Vec<usize> = (0..r.top_first.len()).map(|l| r.mdd.dom(l)).collect();
        let mut memo = FastMap::default();
        let mut by_top: Vec<Option<u32>> = vec![None; dom.len()];
        for &root in &roots {
            let at = &mut by_top[r.rels.level(root)];
            *at = Some(match *at {
                None => root,
                Some(old) => r.rels.merge(old, root, &dom, &mut memo),
            });
        }
        match r.rels.report() {
            true => Ok(Moves {
                by_top,
                #[cfg(any(test, feature = "shadow"))]
                roots,
            }),
            false => Err(Stop::Wide),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.by_top.iter().all(Option::is_none)
    }

    /// The merged relations, the one of the lowest level first.
    pub(super) fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.by_top.iter().copied().flatten()
    }
}

/// The rows with a step that moves a slot off a value: to one where the slot is absent, or its
/// column holds another. Every step from a row of R stays in R, so where a step ends need not be
/// looked up in the set, and the walk makes nodes of the source rows alone.
struct Left {
    /// The levels of the slot's existence and of its column, and the value left.
    levels: [usize; 2],
    value: u8,
    /// Per relation node, whether some step of it writes the slot so.
    can: FastMap<u32, bool>,
    /// Per set and relation node, and whether the slot moved above, the rows.
    memo: Memo<(u32, u32, bool), u32>,
}

impl Left {
    fn new(ops: &Ops, levels: [usize; 2], value: u8) -> Left {
        Left {
            levels,
            value,
            can: FastMap::default(),
            memo: Memo::new(ops.m.meter(), Part::Memos),
        }
    }

    /// Whether a step to `y` at level `l` moves the slot off.
    fn off(&self, l: usize, y: u8) -> bool {
        (l == self.levels[0] && y != PRESENT) || (l == self.levels[1] && y != self.value)
    }

    fn can(&mut self, rels: &Rels, r: u32) -> bool {
        if r == IDENTITY {
            return false;
        }
        if let Some(&c) = self.can.get(&r) {
            return c;
        }
        let l = rels.level(r);
        let c = (rels.ents[r as usize].iter())
            .any(|&(_, y, below)| self.off(l, y) || self.can(rels, below));
        self.can.insert(r, c);
        c
    }

    /// The rows of `a`, which all hold the value, with a step under `r` that moves the slot
    /// off, or with any step once `moved`.
    fn of(&mut self, ops: &mut Ops, a: u32, r: u32, moved: bool) -> u32 {
        if a == EMPTY || ops.m.full {
            return EMPTY;
        }
        if r == IDENTITY {
            return if moved { a } else { EMPTY };
        }
        if !moved && !self.can(ops.rels, r) {
            return EMPTY;
        }
        if let Some(&x) = self.memo.get(&(a, r, moved)) {
            return x;
        }
        let l = ops.m.level(a);
        let mut ch = Row::new(ops.m.dom(l));
        if l > ops.rels.level(r) {
            for (i, c) in ch.iter_mut().enumerate() {
                *c = self.of(ops, ops.m.kid(a, i), r, moved);
            }
        } else {
            let rels = ops.rels;
            for &(x, y, below) in &rels.ents[r as usize] {
                let moved = moved || self.off(l, y);
                for from in sources(x, ch.len()) {
                    let k = ops.m.kid(a, from);
                    // Nothing is left to find once every row there has a step.
                    if ch[from] != k {
                        let f = self.of(ops, k, below, moved);
                        ch[from] = ops.m.union(ch[from], f);
                    }
                }
            }
        }
        let t = ops.m.mk(l, &ch);
        ops.m.full |= !self.memo.put((a, r, moved), t);
        t
    }
}

/// The states of R that hold a present slot at `levels[0]` whose column at `levels[1]` holds
/// `value` and no path moves off it: the states of `A` outside the least `X` above.
fn stuck_set(
    ops: &mut Ops,
    whole: u32,
    moves: &Moves,
    levels: [usize; 2],
    value: u8,
) -> Result<u32, Stop> {
    let present = ops.select(whole, levels[0], PRESENT);
    let a = ops.select(present, levels[1], value);
    // Each relation is read on the rows no relation before it moves.
    let (mut stay, mut left) = (a, Left::new(ops, levels, value));
    for &root in moves.by_top.iter().flatten() {
        if stay == EMPTY {
            break;
        }
        let moving = left.of(ops, stay, root, false);
        stay = ops.minus(stay, moving);
    }
    let leave = ops.minus(a, stay);
    #[cfg(any(test, feature = "shadow"))]
    {
        let rest = ops.minus(whole, a);
        reference::check_leave(ops, (a, rest), &moves.roots, leave);
    }
    without_path_to(ops, a, moves, leave)
}

/// The states of `a` with a path inside `a` into `to`, a subset of `a`: the backward closure of
/// `to` within `a` (`SetClosure.lean::grow_iff`).
pub(super) fn into(ops: &mut Ops, a: u32, moves: &Moves, to: u32) -> Result<u32, Stop> {
    let paths = ops.closed(a, to, &moves.by_top);
    #[cfg(any(test, feature = "shadow"))]
    reference::check_paths(ops, (a, to), &moves.roots, paths);
    match ops.m.full {
        true => Err(Stop::Wide),
        false => Ok(paths),
    }
}

/// `a` minus the backward closure of `leave`, a subset of it, within `a`.
fn without_path_to(ops: &mut Ops, a: u32, moves: &Moves, leave: u32) -> Result<u32, Stop> {
    let paths = into(ops, a, moves, leave)?;
    let stuck = ops.minus(a, paths);
    match ops.m.full {
        true => Err(Stop::Wide),
        false => Ok(stuck),
    }
}
