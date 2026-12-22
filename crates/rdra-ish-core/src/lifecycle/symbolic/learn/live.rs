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

use std::collections::BTreeMap;
use std::mem::size_of;
use std::sync::Arc;

use crate::fasthash::FastMap;
use crate::lifecycle::expr::State;
use crate::lifecycle::TransitionSystem;

use super::super::mdd::{Mdd, EMPTY, ONE};
use super::super::meter::{table, Memo, Part, Slot};
use super::super::saturate::{sources, Rels, IDENTITY};
use super::blocked::blocked;
use super::covers::{Asked, Asks, Covers, Projector, NONE};
use super::split::{Split, Tuple};
use super::{
    asked_bytes, relation_of, work, Before, FastSet, GaveUp, Group, Kind, Layout, Learned, Learner,
    Order, Reached, Round, CHECK_EVERY,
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

/// One pass of saturation over a set, which learns the moves of the groups as it goes. The pass
/// stops where its work passes what `go` allows, and goes on from there: the memos keep every
/// node closed so far.
pub(super) struct Live<'a> {
    ts: &'a TransitionSystem,
    layout: Layout,
    order: Order,
    m: Mdd,
    /// The set the pass started from, and the closed one once it ends.
    set: u32,
    learner: Learner<'a>,
    groups: Vec<Group>,
    split: Option<Split>,
    /// What was asked and built, the rounds before the pass included.
    spent: Before,
    /// The work the pass may do, `spent` and the nodes `m` made included.
    most: u128,
    rels: Rels,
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
    /// Per level, the relation of every event whose top it is.
    fire_at: Vec<Option<u32>>,
    /// Per event.
    fired: Vec<Fired>,
    /// Per level, how many values it has.
    dom: Vec<usize>,
    /// The steps of the memo entries `forget` dropped, times four (`steps`).
    gone: u128,
    saturated: Memo<u32, u32>,
    images: Memo<(u32, u32), u32>,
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
            rels: Rels::metered(Some(&meter)),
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
            fire_at: vec![None; m.levels()],
            fired: Vec::new(),
            dom: layout.levels(),
            gone: 0,
            saturated: Memo::new(Some(&meter), Part::Memos),
            images: Memo::new(Some(&meter), Part::Memos),
            asked_slot: meter.slot(Part::Asked),
            learned_slot: meter.slot(Part::Learned),
            scratch: meter.slot(Part::Scratch),
            stop: None,
            layout,
            m,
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
            mut m,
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
        let pj = std::mem::replace(&mut self.pj, Projector::new(&self.m));
        Asks::Sets(Box::new(pj), rows)
    }

    /// Per group, the projections of the closed set it cannot fire from, unless over `most`.
    #[cfg(any(test, feature = "shadow"))]
    pub(super) fn skipped(&mut self, most: u128) -> Vec<(usize, Vec<Vec<u8>>)> {
        let mut out = Vec::new();
        for (gi, &(tail, blocked)) in self.blocked.iter().enumerate() {
            let all = self.pj.missing(&self.m, self.set, tail, EMPTY);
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
        work(calls, relwork, self.m.made(), self.steps())
    }

    /// A lower bound of the set's count while the pass is not done: a saturated node holds
    /// states that agree on the levels above it, each reachable.
    pub(super) fn seen(&self) -> u128 {
        let mut memo = FastMap::default();
        (self.saturated.values())
            .map(|&n| self.m.count_in(n, &mut memo).unwrap_or(u128::MAX))
            .max()
            .unwrap_or(0)
    }

    /// The steps of the walks and the images, in the work budget's units. An image took about
    /// 0.75 us and a step of a walk 0.3 (2026-12-22, oidc-auth's `Interaction` cone at three
    /// instances); a relation node made is weighed as an image.
    fn steps(&self) -> u128 {
        let images = self.images.len() + self.rels.lvl.len();
        let walks = self.covers.memo.len() + self.pj.of.len() + self.evals;
        (self.gone + (3 * images + walks) as u128) / 4
    }

    /// Empties each memo past `MOST_KEPT` entries that only saves working its entries out
    /// again: what the walks read, and the unions. The pass comes back to few of them.
    fn forget(&mut self) {
        self.gone += (self.covers.memo.trim(MOST_KEPT) + self.pj.of.trim(MOST_KEPT)) as u128;
        self.m.trim_memo(MOST_KEPT);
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
        } else if self.m.full || self.pj.p.full {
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

    /// Whether the pass goes on.
    fn goes(&self) -> bool {
        self.stop.is_none()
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

    /// Sets what the relations and the memos of their operations hold.
    fn hold_relations(&mut self) {
        self.rels.report();
        let bytes = table::<((u32, u32), u32)>(self.unite.capacity())
            + table::<((u32, u32), Option<u32>)>(self.join.capacity())
            + table::<((u32, u32), u32)>(self.merge.capacity())
            + (self.keys.len() * (size_of::<Vec<u8>>() + self.m.levels())) as u64;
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
        let new = relation_of(&mut self.rels, e, from, &g.reads, &self.layout.level_of);
        let raw = match self.fired[ei].raw {
            None => new,
            Some(old) => self.rels.unite(old, new, &mut self.unite),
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
        let new = self.rels.build(&tuples, &levels);
        let part = self.parts.get_mut(moving).expect("the events' part");
        part.root = Some(match part.root {
            None => new,
            Some(old) => self.rels.unite(old, new, &mut self.unite),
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
                .and_then(|class| self.rels.conjoin(raw, class, &mut self.join)),
        };
        // An event's relation only grows, so the level's holds what it held of it before.
        let Some(r) = root.filter(|_| root != self.fired[ei].root) else {
            return;
        };
        self.fired[ei].root = Some(r);
        let at = &mut self.fire_at[self.rels.level(r)];
        *at = Some(match *at {
            None => r,
            Some(old) => self.rels.merge(old, r, &self.dom, &mut self.merge),
        });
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
                match asked.fresh(&self.m, &mut self.pj, (v, n), &mut self.scratch) {
                    Some(rows) if rows.is_empty() => {}
                    Some(rows) => self.ask(gi, rows),
                    None => self.check(),
                }
                if !self.goes() {
                    return;
                }
            }
            if let Some(key) = self.key.as_mut().filter(|k| k.top == l) {
                let fresh = key.fresh(&self.m, &mut self.pj, (v, n), &mut self.scratch);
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
        let key = self.key.as_ref().filter(|k| k.top == l);
        let mut members = Vec::new();
        for a in (self.ask_at[l].iter())
            .filter_map(|&g| self.asked[g].as_ref())
            .chain(key)
        {
            match a.done[v] {
                EMPTY => return false,
                asked if a.below != NONE && asked != self.pj.tails[a.below as usize].2 => {
                    members.push((a.below, asked));
                }
                _ => {}
            }
        }
        let set = self.covers.intern(&self.pj.tails, members);
        let all = self.covers.covered(&self.m, &self.pj, n, set);
        if self.covers.over {
            self.check();
        }
        all
    }

    /// The least set that holds `p` and is closed under the moves of every event whose top is
    /// at or below its level, its projections onto the groups asked there all asked. Wrong once
    /// the pass stopped.
    fn saturate(&mut self, p: u32) -> u32 {
        if p <= ONE || !self.goes() {
            return p;
        }
        if let Some(&r) = self.saturated.get(&p) {
            return r;
        }
        let l = self.m.level(p);
        let mut ch: Vec<u32> = self.m.kids(p).to_vec();
        for c in &mut ch {
            *c = self.saturate(*c);
        }
        // The node is asked once no move learned adds a row to it, so few nodes on the way are.
        loop {
            let fired = self.fire_at[l];
            let grew = fired.is_some_and(|r| self.fire_once(&mut ch, r));
            if !self.goes() {
                return p;
            }
            // An image may have learned a move of this level.
            if grew || self.fire_at[l] != fired {
                continue;
            }
            self.learn(l, &ch);
            if !self.goes() {
                return p;
            }
            if self.fire_at[l] == fired {
                break;
            }
        }
        let r = self.m.mk(l, &ch);
        let kept = self.saturated.put(p, r) && self.saturated.put(r, r);
        if !kept || self.m.full {
            self.check();
        }
        r
    }

    /// Fires relation `r` of the level of children `ch` once from each value; whether a child
    /// grew.
    fn fire_once(&mut self, ch: &mut [u32], r: u32) -> bool {
        let mut grew = false;
        for k in 0..self.rels.ents[r as usize].len() {
            let (x, y, below) = self.rels.ents[r as usize][k];
            for from in sources(x, ch.len()) {
                if ch[from] == EMPTY {
                    continue;
                }
                let image = self.image(ch[from], below);
                let to = usize::from(y);
                let u = self.m.union(ch[to], image);
                grew |= u != ch[to];
                ch[to] = u;
            }
        }
        grew
    }

    /// The image of `s`, a saturated set, under relation node `r`, saturated. Wrong once the
    /// pass stopped.
    fn image(&mut self, s: u32, r: u32) -> u32 {
        if s == EMPTY || !self.goes() {
            return EMPTY;
        }
        if r == IDENTITY {
            return s;
        }
        if let Some(&t) = self.images.get(&(s, r)) {
            return t;
        }
        let l = self.m.level(s);
        let d = self.m.dom(l);
        let mut ch = vec![EMPTY; d];
        if l > self.rels.level(r) {
            for (v, c) in ch.iter_mut().enumerate() {
                *c = self.image(self.m.kid(s, v), r);
            }
        } else {
            for k in 0..self.rels.ents[r as usize].len() {
                let (x, y, below) = self.rels.ents[r as usize][k];
                for from in sources(x, d) {
                    let f = self.image(self.m.kid(s, from), below);
                    let to = usize::from(y);
                    ch[to] = self.m.union(ch[to], f);
                }
            }
        }
        let t = self.m.mk(l, &ch);
        let t = self.saturate(t);
        if !self.goes() {
            // Part of the image may be missing.
            return EMPTY;
        }
        let kept = self.images.put((s, r), t);
        if !kept || self.m.full || self.images.len().is_multiple_of(CHECK_EVERY) {
            self.check();
        }
        t
    }
}
