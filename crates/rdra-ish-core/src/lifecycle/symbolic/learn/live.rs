//! Saturation that learns as it goes (the on-the-fly saturation of Meijer and van de Pol, NFM
//! 2019): each node's projections are asked of the move generator when the node is saturated,
//! so one pass closes the set. The rounds of `reach_refined` project the whole set, build every
//! relation again and saturate the whole set with empty memos, once per round, and each round's
//! set on the way takes nodes of its own.
//!
//! - **A node is closed for good.** A group is asked at the level of its highest read, on the
//!   children of the node there, which hold every cell it reads. A saturated node's projections
//!   were therefore all asked, and a move learned later starts from a projection no saturated
//!   node holds, so no memo of saturation is ever void.
//! - **One relation a level.** The relations of the events whose top is one level are merged
//!   into one (`Rels::merge`), so the image of a node is saturated once for all of them, not
//!   once per event.
//! - **One walk for every group.** Whether a node holds a projection not asked yet is read in
//!   one walk down it beside what every group asked (`Covers`); only a node that holds one is
//!   projected, group by group (`Projector`).
//!
//! The groups are split into their bindings and ways from the start (`parts_of`).

use std::collections::{BTreeMap, VecDeque};
use std::mem::size_of;
use std::sync::Arc;

use crate::fasthash::FastMap;
use crate::lifecycle::expr::State;
use crate::lifecycle::narrow::id8;
use crate::lifecycle::TransitionSystem;

use super::super::certify::by_level;
use super::super::mdd::{Mdd, EMPTY, ONE};
use super::super::meter::{table, Memo, Part, Slot};
use super::super::saturate::{Kernel, Rels, Saturate};
use super::blocked::blocked;
use super::covers::{Asked, Asks, Covers, Projector, NONE};
use super::search::Random;
use super::split::{Split, Tuple};
use super::{
    asked_bytes, projection, relation_of, rows_bytes, work, Before, Event, FastSet, GaveUp, Group,
    Kind, Layout, Learned, Learner, Order, Reached, Round, CHECK_EVERY,
};

#[cfg(test)]
mod tests;

/// An event's relation as learned so far.
#[derive(Clone, Default)]
struct Fired {
    /// How many of the event's tuples `raw` holds.
    built: usize,
    /// The relation of its raw moves.
    raw: Option<u32>,
    /// The cells it writes that may move the inputs of S, when it is learned split.
    moving: Option<Vec<usize>>,
    /// The relation merged into its level's: `raw`, or its join with the class part.
    root: Option<u32>,
}

/// The class part (`split.rs`) of the events that write one set of cells that move the inputs.
#[derive(Default)]
struct ClassPart {
    /// The values written there.
    values: Vec<Vec<u8>>,
    known: FastSet<Vec<u8>>,
    /// The relation of the pairs the reduction's tables hold.
    root: Option<u32>,
    events: Vec<usize>,
}

/// The entries past which `Live::forget` empties a memo.
const MOST_KEPT: usize = 1 << 24;

/// How many states in a row `Live::drop_unreached` draws that hold nothing it looks for before
/// it stops drawing.
const DRY: usize = 50;

/// The most nodes of a level `Live::seen` counts.
const MOST_COUNTED: usize = 64;

/// The most projections a group is asked ahead (`Live::ask_every`).
const MOST_AHEAD: u128 = 2000;

/// One pass of saturation over a set, which learns the moves of the groups as it goes. The pass
/// stops where its work passes what `go` allows, and goes on from there: the memos keep every
/// node closed so far.
pub(super) struct Live<'a> {
    ts: &'a TransitionSystem,
    layout: Layout,
    order: Order,
    /// The set's diagram, and per level the relation of every event whose top it is.
    k: Kernel,
    /// The set the pass started from, and the closed one once it ends.
    set: u32,
    learner: Learner<'a>,
    groups: Vec<Group>,
    split: Option<Split>,
    /// What was asked and built, the rounds before the pass included.
    spent: Before,
    /// The work the pass may do, `spent` and the nodes `m` made included.
    most: u128,
    /// The memos of `Rels::unite`, `conjoin` and `merge`, and what they hold of the meter.
    unite: FastMap<(u32, u32), u32>,
    join: FastMap<(u32, u32), Option<u32>>,
    merge: FastMap<(u32, u32), u32>,
    rel_slot: Slot,
    pj: Projector,
    covers: Covers,
    /// Per group, what it asked or cannot fire from; `None` for a group that reads nothing.
    asked: Vec<Option<Asked>>,
    /// Per group, the tail that reads its cells, `NONE` for none, and the rows over it that it
    /// cannot fire from (`blocked.rs`).
    blocked: Vec<(u32, u32)>,
    /// How many times a guard was read for them.
    evals: usize,
    /// The class key's projections taken up, and each as a row.
    key: Option<Asked>,
    keys: Vec<Vec<u8>>,
    /// Per cells written that move the inputs, the class part.
    parts: BTreeMap<Vec<usize>, ClassPart>,
    /// Per level, the groups asked there.
    ask_at: Vec<Vec<usize>>,
    /// Per event.
    fired: Vec<Fired>,
    /// Per level, how many values it has.
    dom: Vec<usize>,
    /// The steps of the memo entries `forget` dropped, times four (`steps`).
    gone: u128,
    /// The first group not yet asked its open projections ahead (`ask_every`).
    eager: usize,
    /// The groups that asked theirs.
    ahead: Vec<usize>,
    /// What the projections asked, the moves learned and the rows on the way hold.
    asked_slot: Slot,
    learned_slot: Slot,
    scratch: Slot,
    stop: Option<GaveUp>,
}

impl<'a> Live<'a> {
    /// A pass over the set `set` of `m`, laid out as `layout`, that asks `groups` through
    /// `learner`, neither of which holds anything yet, after what `spent` tells.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        ts: &'a TransitionSystem,
        layout: Layout,
        order: Order,
        m: Mdd,
        set: u32,
        learner: Learner<'a>,
        groups: Vec<Group>,
        split: Option<Split>,
        spent: Before,
    ) -> Live<'a> {
        let meter = Arc::clone(m.meter().expect("the set's diagram is metered"));
        let rels = Rels::metered(Some(&meter));
        let mut pj = Projector::new(&m);
        let levels_of =
            |cells: &[usize]| -> Vec<usize> { cells.iter().map(|&c| layout.level_of[c]).collect() };
        let key = (split.as_ref()).map(|s| Asked::new(&m, &mut pj, &levels_of(&s.key)));
        let mut ask_at = vec![Vec::new(); m.levels()];
        let (mut out_of, mut evals) = (Vec::with_capacity(groups.len()), 0);
        let asked = (groups.iter().enumerate())
            .map(|(gi, g)| {
                let levels = levels_of(&g.reads);
                let tail = pj.tail(&m, &levels);
                let (rows, read) = match levels.is_empty() || pj.p.full {
                    true => (EMPTY, 0),
                    false => blocked(ts, &mut pj, g, tail, &learner.fills[0]),
                };
                out_of.push((tail, rows));
                evals += read;
                ask_at[*levels.first()?].push(gi);
                Some(Asked::of(&m, &mut pj, &levels, rows))
            })
            .collect();
        Live {
            ts,
            order,
            set,
            learner,
            groups,
            split,
            spent,
            most: 0,
            unite: FastMap::default(),
            join: FastMap::default(),
            merge: FastMap::default(),
            rel_slot: meter.slot(Part::Relations),
            pj,
            covers: Covers::new(&m),
            asked,
            blocked: out_of,
            evals,
            key,
            keys: Vec::new(),
            parts: BTreeMap::new(),
            ask_at,
            fired: Vec::new(),
            dom: layout.levels(),
            gone: 0,
            eager: 0,
            ahead: Vec::new(),
            asked_slot: meter.slot(Part::Asked),
            learned_slot: meter.slot(Part::Learned),
            scratch: meter.slot(Part::Scratch),
            stop: None,
            layout,
            k: Kernel::new(m, rels),
        }
    }

    /// Closes the set under every group's moves, every projection of it asked, or tells why the
    /// pass stopped. Past `most` units of work, the rounds' and earlier calls' included, it
    /// stops at `GaveUp::Budget` or `GaveUp::Nodes`, and another call goes on from there.
    pub(super) fn go(&mut self, most: u128) -> Result<(), GaveUp> {
        (self.most, self.stop) = (most, None);
        self.check();
        // A group that reads nothing has one projection.
        for gi in 0..self.groups.len() {
            if self.goes() && self.groups[gi].reads.is_empty() && self.groups[gi].asked.is_empty() {
                self.ask(gi, vec![Vec::new()]);
            }
        }
        while self.goes() && self.eager < self.groups.len() {
            self.ask_every(self.eager);
            self.eager += 1;
        }
        let set = self.saturate(self.set);
        self.check();
        match self.stop {
            Some(why) => Err(why),
            None => {
                self.set = set;
                Ok(())
            }
        }
    }

    /// The set a call of `go` closed, as the readers read it.
    pub(super) fn finish(mut self) -> Result<Reached, GaveUp> {
        #[cfg(any(test, feature = "shadow"))]
        super::reference::check_blocked(&mut self);
        // The set is closed: what it takes to read it is no part of a turn.
        self.most = u128::MAX;
        #[cfg(any(test, feature = "shadow"))]
        let before = self.learner.keys();
        self.drop_unreached();
        #[cfg(any(test, feature = "shadow"))]
        super::reference::check_unreached(&self, &before);
        let steps = self.steps();
        let asked = self.asks();
        self.check();
        if let Some(why) = self.stop {
            return Err(why);
        }
        let Live {
            ts,
            layout,
            order,
            k,
            set,
            learner,
            groups,
            split,
            mut spent,
            mut asked_slot,
            mut learned_slot,
            mut scratch,
            ..
        } = self;
        let mut m = k.m;
        let refused = |fits: bool| if fits { Ok(()) } else { Err(GaveUp::Memory) };
        refused(asked_slot.set(asked_bytes(&groups)))?;
        refused(learned_slot.set(learner.bytes()))?;
        let mut kept = [set];
        m.collect(&mut kept);
        let cur = kept[0];
        let meter = Arc::clone(asked_slot.meter());
        refused(!meter.over())?;
        let round = Round {
            ts,
            layout: &layout,
            set: (&m, cur),
            learner: &learner,
            groups: &groups,
            split: split.as_ref(),
        };
        let built = round.relations(&meter, &mut scratch)?;
        drop(scratch);
        spent.relwork += built.work;
        let learned = Learned {
            layout,
            order,
            m,
            cur,
            learner,
            groups,
            split: split.is_some(),
            held: [asked_slot, learned_slot],
            built,
            pass: Some((steps, asked)),
        };
        learned.reached(spent)
    }

    /// What every group asked, for the certificate; the projections of the set's nodes go.
    fn asks(&mut self) -> Asks {
        let meter = Arc::clone(self.scratch.meter());
        self.pj.of = Memo::new(Some(&meter), Part::Projection);
        let rows = (self.blocked.iter().zip(&self.asked).zip(&self.groups))
            .map(|((&(tail, _), asked), g)| match asked {
                Some(asked) => (tail, asked.rows(&mut self.pj, tail)),
                None => (NONE, if g.asked.is_empty() { EMPTY } else { ONE }),
            })
            .collect();
        let pj = std::mem::replace(&mut self.pj, Projector::new(&self.k.m));
        Asks::Sets(Box::new(pj), rows)
    }

    /// Per group, the projections of the closed set it cannot fire from, unless over `most`.
    #[cfg(any(test, feature = "shadow"))]
    pub(super) fn skipped(&mut self, most: u128) -> Vec<(usize, Vec<Vec<u8>>)> {
        let mut out = Vec::new();
        for (gi, &(tail, blocked)) in self.blocked.iter().enumerate() {
            let all = self.pj.missing(&self.k.m, self.set, tail, EMPTY);
            let p = &mut self.pj.p;
            let rest = p.minus(all, blocked, &mut FastMap::default());
            let rows = p.minus(all, rest, &mut FastMap::default());
            if blocked != EMPTY && !p.full {
                out.extend(
                    (p.count(rows).filter(|&n| n <= most)).map(|n| (gi, p.rows_of(rows, n))),
                );
            }
        }
        out
    }

    /// Every row of the cells group `gi` reads, unless over `most`, and whether its guards rule
    /// it out.
    #[cfg(test)]
    fn every_row(&self, gi: usize, most: u128) -> Vec<(Vec<u8>, bool)> {
        let (tail, blocked) = self.blocked[gi];
        if tail == NONE {
            return Vec::new();
        }
        let (p, every) = (&self.pj.p, self.pj.tails[tail as usize].2);
        let holds = |row: &[u8]| {
            let at = |n: u32, &v: &u8| match n {
                EMPTY => EMPTY,
                n => p.kid(n, usize::from(v)),
            };
            row.iter().fold(blocked, at) == ONE
        };
        let rows = (p.count(every).filter(|&n| n <= most)).map(|n| p.rows_of(every, n));
        (rows.into_iter().flatten())
            .map(|row| (row.clone(), holds(&row)))
            .collect()
    }

    /// The set's projections onto the cells group `gi` reads, `None` when they outgrow their
    /// diagram, and those the pass has moves from.
    #[cfg(any(test, feature = "shadow"))]
    pub(super) fn projected(&self, gi: usize) -> (Option<(Mdd, u32)>, FastSet<super::Bytes>) {
        let (reads, level_of) = (&self.groups[gi].reads, &self.layout.level_of);
        let (p, root) = projection(&self.k.m, self.set, reads, level_of);
        let kept = self.learner.keys().into_iter();
        let kept = kept.filter(|(g, _)| *g == gi).map(|(_, key)| key);
        ((!p.full).then_some((p, root)), kept.collect())
    }

    /// How many moves the move generator finds for group `gi` from projection `row`.
    #[cfg(any(test, feature = "shadow"))]
    pub(super) fn moves_from(&self, gi: usize, row: &[u8]) -> usize {
        let (g, mut state) = (&self.groups[gi], self.learner.fills[0].clone());
        for (&c, &v) in g.reads.iter().zip(row) {
            state[c] = v;
        }
        let (mut next, mut out) = (State(state.clone().into()), Vec::new());
        let s = crate::lifecycle::expr::StateSlice::new(&state);
        super::moves(self.ts, &g.kind, s, &mut next, &mut out).expect("a step of no class");
        out.len()
    }

    /// Whether the pass lays its cells out as `other` does, which then makes the same nodes.
    pub(super) fn lies_as(&self, other: &Live) -> bool {
        self.layout.top_first == other.layout.top_first
    }

    /// The work done so far, the rounds' included.
    pub(super) fn work(&self) -> u128 {
        let (calls, relwork) = (self.spent.calls as u128, self.spent.relwork);
        work(calls, relwork, self.k.m.made(), self.steps())
    }

    /// How many distinct rows on `cells` the set a call of `go` closed holds; `None` when a
    /// table is refused.
    pub(super) fn rows_on(&self, cells: &[usize]) -> Option<u128> {
        let mut cells = cells.to_vec();
        self.layout.top_down(&mut cells);
        let (p, root) = projection(&self.k.m, self.set, &cells, &self.layout.level_of);
        p.count(root).filter(|_| !p.full)
    }

    /// The events learned so far, each with the cells its group reads.
    pub(super) fn events(self) -> Vec<(Event, Vec<usize>)> {
        let groups = self.groups;
        (self.learner.events.into_iter())
            .map(|e| {
                let reads = groups[e.group].reads.clone();
                (e, reads)
            })
            .collect()
    }

    /// A lower bound of the set's count while the pass is not done: a saturated node holds
    /// states that agree on the levels above it, each reachable.
    pub(super) fn seen(&self) -> u128 {
        let m = &self.k.m;
        // The nodes at the highest levels hold the most, and there the last ones made.
        let mut saturated = vec![VecDeque::new(); m.levels()];
        for n in m.each_node().filter(|&n| m.mark(n) == n) {
            let of = &mut saturated[m.level(n)];
            if of.len() == MOST_COUNTED {
                of.pop_front();
            }
            of.push_back(n);
        }
        let mut memo = FastMap::default();
        let highest = saturated.into_iter().rev().filter(|of| !of.is_empty());
        (highest.take(4).flatten())
            .map(|n| m.count_in(n, &mut memo).unwrap_or(u128::MAX))
            .max()
            .unwrap_or(0)
    }

    /// The steps of the walks and the images, in the work budget's units. An image took about
    /// 0.75 us and a step of a walk 0.3 (2026-12-22, oidc-auth's `Interaction` cone at three
    /// instances); a relation node made is weighed as an image.
    fn steps(&self) -> u128 {
        let images = self.k.imaged + self.k.rels.lvl.len();
        let walks = self.covers.memo.len() + self.pj.of.len() + self.evals;
        (self.gone + (3 * images + walks) as u128) / 4
    }

    /// Empties each memo past `MOST_KEPT` entries that only saves working its entries out
    /// again: what the walks read, and the unions. The pass comes back to few of them.
    fn forget(&mut self) {
        self.gone += (self.covers.memo.trim(MOST_KEPT) + self.pj.of.trim(MOST_KEPT)) as u128;
    }

    /// Stops the pass once a diagram or a table is past what it may hold, or the work past
    /// `most`.
    fn check(&mut self) {
        if self.stop.is_some() {
            return;
        }
        self.forget();
        self.stop = if self.scratch.meter().over() {
            Some(GaveUp::Memory)
        } else if self.k.m.full || self.pj.p.full {
            Some(GaveUp::Ids)
        } else if work(self.spent.calls as u128, self.spent.relwork, 0, 0) > self.most {
            Some(GaveUp::Budget)
        } else if self.work() > self.most {
            Some(GaveUp::Nodes)
        } else {
            None
        };
    }

    /// The bytes the pass holds.
    pub(super) fn held(&self) -> u64 {
        self.scratch.meter().held()
    }

    /// Asks group `gi` its projections `rows` and takes up the moves they have.
    fn ask(&mut self, gi: usize, rows: Vec<Vec<u8>>) {
        let g = &mut self.groups[gi];
        for key in rows {
            self.spent.calls += 1;
            match g.kind {
                Kind::Step(_) | Kind::Bound(..) | Kind::Lifted(..) => {}
                Kind::Recanon(_) => self.spent.recanon_calls += 1,
                Kind::Class => self.spent.class_calls += 1,
            }
            if let Err(why) = self.learner.learn(gi, g, &key) {
                self.stop = Some(why);
                return;
            }
            if key.is_empty() {
                g.asked.insert(key.into_boxed_slice());
            }
            if self.spent.calls.is_multiple_of(CHECK_EVERY) {
                self.learned_slot.set(self.learner.bytes());
            }
        }
        self.absorb_grown();
    }

    /// Takes the moves learned since the last call into the relations.
    fn absorb_grown(&mut self) {
        let mut grown = std::mem::take(&mut self.learner.grown);
        grown.sort_unstable();
        grown.dedup();
        (self.fired).resize(self.learner.events.len(), Fired::default());
        for ei in grown {
            self.absorb(ei);
        }
        self.hold_relations();
        self.check();
    }

    /// Asks group `gi` every projection it did not ask that its guards do not rule out, if they
    /// are at most `MOST_AHEAD`: their moves are then known before the first node is saturated,
    /// so no node is saturated under part of them, and no walk looks for them.
    ///
    /// The set may never hold some of them. The move generator is asked of a state that may not
    /// be reachable there, and where it finds none of the moves it can answer for, the
    /// projection is left for the set to bring up; `drop_unreached` drops the moves of the rest.
    fn ask_every(&mut self, gi: usize) {
        let g = &self.groups[gi];
        let split = |act| (self.split.as_ref()).is_some_and(|sp| sp.applies(act));
        let raw = matches!(g.kind, Kind::Step(_) | Kind::Bound(..) | Kind::Lifted(..));
        let (tail, ruled_out) = self.blocked[gi];
        if tail == NONE || !raw || g.kind.act().is_some_and(split) {
            return;
        }
        let pj = &mut self.pj;
        let every = pj.tails[tail as usize].2;
        let open = pj.p.minus(every, ruled_out, &mut FastMap::default());
        let Some(n) = pj.p.count(open).filter(|&n| n <= MOST_AHEAD) else {
            return;
        };
        let mut rows = pj.p.rows_of(open, n);
        if !self.scratch.set(rows_bytes(n, self.groups[gi].reads.len())) {
            return self.check();
        }
        let learned = |(i, row): (usize, &Vec<u8>)| {
            self.spent.calls += 1;
            let got = self.learner.learn(gi, &self.groups[gi], row);
            got.is_err().then_some(i)
        };
        let failed: Vec<usize> = rows.iter().enumerate().filter_map(learned).collect();
        for i in failed.into_iter().rev() {
            rows.remove(i);
        }
        let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
        let pj = &mut self.pj;
        let known = pj.of_rows(&rows, tail);
        let known = pj.p.union(known, ruled_out);
        let asked = self.asked[gi].as_mut().expect("a group that reads a cell");
        *asked = asked.but(pj, known);
        self.ahead.push(gi);
        self.scratch.set(0);
        self.absorb_grown();
    }

    /// Drops the moves of the projections asked ahead that the closed set does not hold: the
    /// readers take every move learned as one some state of the set has. The set's nodes are
    /// walked as `learn` walks them, with every projection but those that have a move taken as
    /// asked, so one walk tells that a node holds none still looked for.
    fn drop_unreached(&mut self) {
        let mut rows: Vec<Vec<&[u8]>> = vec![Vec::new(); self.groups.len()];
        for e in &self.learner.events {
            rows[e.group].extend(e.tuples.iter().map(|(key, _)| &key[..]));
        }
        for (gi, _, key) in &self.learner.loops {
            rows[*gi].push(key);
        }
        // Every projection of a group not asked ahead was one of the set's nodes.
        let mut found = Vec::with_capacity(self.groups.len());
        let mut ahead = self.ahead.iter().peekable();
        for (gi, (asked, &(tail, _))) in self.asked.iter().zip(&self.blocked).enumerate() {
            let Some(asked) = asked else {
                found.push(None);
                continue;
            };
            let pj = &mut self.pj;
            let every = pj.tails[tail as usize].2;
            let mut done = every;
            if ahead.next_if(|&&a| a == gi).is_some() {
                let rows = &mut rows[gi];
                rows.sort_unstable();
                rows.dedup();
                let moving = pj.of_rows(rows, tail);
                done = pj.p.minus(every, moving, &mut FastMap::default());
            }
            found.push(Some(asked.but(pj, done)));
        }
        let (asked, key) = (std::mem::replace(&mut self.asked, found), self.key.take());
        // Most are held by many states, so states drawn from the set find them.
        let mut row = vec![0; self.dom.len()];
        let mut random = Random::new();
        let mut left = self.ahead.clone();
        let mut dry = 0;
        while dry < DRY && !left.is_empty() {
            self.draw(self.set, &mut row, &mut random);
            dry = if self.find(&left, &row) { 0 } else { dry + 1 };
            left.retain(|&gi| {
                let every = self.pj.tails[self.blocked[gi].0 as usize].2;
                let found = self.asked[gi].as_ref().expect("a group that reads a cell");
                found.done != self.pj.p.kids(every)
            });
        }
        // Then the set's nodes are walked, each left once it holds no row still looked for.
        let mut at = vec![Vec::new(); self.dom.len()];
        for gi in left {
            at[self.asked[gi]
                .as_ref()
                .expect("a group that reads a cell")
                .top]
                .push(gi);
        }
        let nodes = by_level(&self.k.m, self.set);
        for (l, nodes) in nodes.iter().enumerate().filter(|&(l, _)| !at[l].is_empty()) {
            let d = self.dom[l];
            for (&n, v) in nodes.iter().flat_map(|n| (0..d).map(move |v| (n, v))) {
                let n = self.k.m.kid(n, v);
                while n != EMPTY && !self.pj.p.full && !self.covers.over {
                    let set = self.asked_set(l, v);
                    let Some(set) = set else {
                        self.draw(n, &mut row, &mut random);
                        row[l] = id8(v);
                        self.find(&at[l], &row);
                        continue;
                    };
                    let held = (self.covers).uncovered(&self.k.m, &self.pj, n, set, &mut row);
                    let Some(rest) = held else { break };
                    row[l] = id8(v);
                    self.draw(rest, &mut row, &mut random);
                    let found = self.find(&at[l], &row);
                    debug_assert!(found, "a row still looked for");
                }
            }
        }
        let found = std::mem::replace(&mut self.asked, asked);
        self.key = key;
        self.learner
            .retain(|gi, row| (found[gi].as_ref()).is_none_or(|found| found.holds(&self.pj, row)));
    }

    /// Draws a row of the set `n` into `row`, its values by level.
    fn draw(&self, mut n: u32, row: &mut [u8], random: &mut Random) {
        while n > ONE {
            let kids = self.k.m.kids(n);
            let held = kids.iter().filter(|&&k| k != EMPTY).count();
            let mut some = (kids.iter().enumerate()).filter(|(_, &k)| k != EMPTY);
            let (v, &k) = some.nth(random.below(held)).expect("a node has a child");
            row[self.k.m.level(n)] = id8(v);
            n = k;
        }
    }

    /// Takes what the groups `of` read of `row`, its values by level, as found; whether that
    /// was new for some.
    fn find(&mut self, of: &[usize], row: &[u8]) -> bool {
        let mut new = false;
        let mut key = Vec::new();
        for &gi in of {
            let reads = self.groups[gi].reads.iter();
            key.clear();
            key.extend(reads.map(|&c| row[self.layout.level_of[c]]));
            let found = self.asked[gi].as_mut().expect("a group that reads a cell");
            if !found.holds(&self.pj, &key) {
                found.add(&mut self.pj, self.blocked[gi].0, &key);
                new = true;
            }
        }
        new
    }

    /// Sets what the relations and the memos of their operations hold.
    fn hold_relations(&mut self) {
        self.k.rels.report();
        let bytes = table::<((u32, u32), u32)>(self.unite.capacity())
            + table::<((u32, u32), Option<u32>)>(self.join.capacity())
            + table::<((u32, u32), u32)>(self.merge.capacity())
            + (self.keys.len() * (size_of::<Vec<u8>>() + self.k.m.levels())) as u64;
        self.rel_slot.set(bytes);
    }

    /// Takes the tuples event `ei` gained into its relation.
    fn absorb(&mut self, ei: usize) {
        if !self.goes() {
            return;
        }
        let e = &self.learner.events[ei];
        let from = self.fired[ei].built;
        let g = &self.groups[e.group];
        self.spent.relwork += ((e.tuples.len() - from) * (g.reads.len() + e.written.len())) as u128;
        let new = relation_of(&mut self.k.rels, e, from, &g.reads, &self.layout.level_of);
        let raw = match self.fired[ei].raw {
            None => new,
            Some(old) => self.k.rels.unite(old, new, &mut self.unite),
        };
        self.fired[ei].built = e.tuples.len();
        self.fired[ei].raw = Some(raw);
        let split = (self.split.as_ref()).filter(|sp| g.kind.act().is_some_and(|a| sp.applies(a)));
        if let Some(sp) = split {
            if sp.writes_s(&e.written) {
                self.stop = Some(GaveUp::Inexact);
                return;
            }
            let moving = sp.moving(&e.written);
            if !moving.is_empty() {
                let part = self.parts.entry(moving.clone()).or_default();
                if from == 0 {
                    part.events.push(ei);
                }
                let mut new = sp.moved(&e.written, &moving, &e.tuples[from..]);
                new.retain(|v| part.known.insert(v.clone()));
                part.values.extend(new.iter().cloned());
                self.fired[ei].moving = Some(moving.clone());
                let keys = std::mem::take(&mut self.keys);
                self.grow_class_part(&moving, &keys, &new);
                self.keys = keys;
            }
        }
        self.fire(ei);
    }

    /// Adds to the class part of `moving` the pairs of `keys` and `values`, and joins it anew
    /// with its events' raw relations.
    fn grow_class_part(&mut self, moving: &[usize], keys: &[Vec<u8>], values: &[Vec<u8>]) {
        if keys.is_empty() || values.is_empty() {
            return;
        }
        let sp = (self.split.as_ref()).expect("a class part of a split system");
        let levels: Vec<usize> = (sp.key.iter()).map(|&c| self.layout.level_of[c]).collect();
        let mut states = (self.learner.fills.clone()).map(|f| State(f.into_boxed_slice()));
        let mut tuples: Vec<Tuple> = Vec::new();
        for kb in keys {
            for v in values {
                match sp.part(self.ts, &mut states, kb, moving, v) {
                    Err(why) => {
                        self.stop = Some(why);
                        return;
                    }
                    // A pair the tables do not hold: the closed set is checked against it.
                    Ok((false, _)) => {}
                    Ok((true, tuple)) => tuples.push(tuple),
                }
            }
        }
        self.spent.relwork += (keys.len() * values.len() * levels.len()) as u128;
        if tuples.is_empty() {
            return;
        }
        tuples.sort_unstable();
        let new = self.k.rels.build(&tuples, &levels);
        let part = self.parts.get_mut(moving).expect("the events' part");
        part.root = Some(match part.root {
            None => new,
            Some(old) => self.k.rels.unite(old, new, &mut self.unite),
        });
        for ei in part.events.clone() {
            self.fire(ei);
        }
    }

    /// Merges the relation of event `ei` as it stands into its level's.
    fn fire(&mut self, ei: usize) {
        let Some(raw) = self.fired[ei].raw else {
            return;
        };
        let root = match &self.fired[ei].moving {
            None => Some(raw),
            Some(moving) => (self.parts[moving].root)
                .and_then(|class| self.k.rels.conjoin(raw, class, &mut self.join)),
        };
        // An event's relation only grows, so the level's holds what it held of it before.
        let Some(r) = root.filter(|_| root != self.fired[ei].root) else {
            return;
        };
        self.fired[ei].root = Some(r);
        self.k.fire(r, &self.dom, &mut self.merge);
    }

    /// Asks the projections of the node of children `ch` at level `l` that the groups read
    /// from there did not ask yet.
    fn learn(&mut self, l: usize, ch: &[u32]) {
        for (v, &n) in ch.iter().enumerate() {
            if n == EMPTY || self.asked_all(l, v, n) {
                continue;
            }
            for i in 0..self.ask_at[l].len() {
                let gi = self.ask_at[l][i];
                let asked = self.asked[gi].as_mut().expect("a group that reads a cell");
                match asked.fresh(&self.k.m, &mut self.pj, (v, n), &mut self.scratch) {
                    Some(rows) if rows.is_empty() => {}
                    Some(rows) => self.ask(gi, rows),
                    None => self.check(),
                }
                if !self.goes() {
                    return;
                }
            }
            if let Some(key) = self.key.as_mut().filter(|k| k.top == l) {
                let fresh = key.fresh(&self.k.m, &mut self.pj, (v, n), &mut self.scratch);
                let rows = fresh.unwrap_or_default();
                let parts: Vec<(Vec<usize>, Vec<Vec<u8>>)> = (self.parts.iter())
                    .map(|(k, p)| (k.clone(), p.values.clone()))
                    .collect();
                for (moving, values) in parts {
                    self.grow_class_part(&moving, &rows, &values);
                }
                self.keys.extend(rows);
                self.hold_relations();
                self.check();
            }
            if !self.goes() {
                return;
            }
        }
        self.scratch.set(0);
    }

    /// Whether every projection of child `n` under value `v` of level `l` onto the reads of a
    /// group asked there, or onto the class key, was asked.
    fn asked_all(&mut self, l: usize, v: usize, n: u32) -> bool {
        let Some(set) = self.asked_set(l, v) else {
            return false;
        };
        let all = self.covers.covered(&self.k.m, &self.pj, n, set);
        if self.covers.over {
            self.check();
        }
        all
    }

    /// The set of `Covers` that covers the children under value `v` of level `l` whose every
    /// projection onto the reads of a group asked there, or onto the class key, was asked;
    /// `None` where some group asked nothing under the value.
    fn asked_set(&mut self, l: usize, v: usize) -> Option<u32> {
        let key = self.key.as_ref().filter(|k| k.top == l);
        let mut members = Vec::new();
        for a in (self.ask_at[l].iter())
            .filter_map(|&g| self.asked[g].as_ref())
            .chain(key)
        {
            match a.done[v] {
                EMPTY => return None,
                asked if a.below != NONE && asked != self.pj.tails[a.below as usize].2 => {
                    members.push((a.below, asked));
                }
                _ => {}
            }
        }
        Some(self.covers.intern(&self.pj.tails, members))
    }
}

impl Saturate for Live<'_> {
    fn kernel(&mut self) -> &mut Kernel {
        &mut self.k
    }

    fn goes(&self) -> bool {
        self.stop.is_none()
    }

    fn check_soon(&mut self) {
        if self.k.m.full || self.k.imaged.is_multiple_of(CHECK_EVERY) {
            self.check();
        }
    }

    /// The node is asked once no move learned adds a row to it, so few nodes on the way are.
    fn settled(&mut self, l: usize, ch: &[u32]) {
        self.learn(l, ch);
    }
}
