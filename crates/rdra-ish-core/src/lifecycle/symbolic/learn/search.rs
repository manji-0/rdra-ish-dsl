//! A search for the order of the cells, on a small system that stands for the large one.
//!
//! Which order takes the fewest nodes cannot be told from the supports, but it can be tried: the
//! moves whose bindings name the first `SLOTS` slots alone close a set in milliseconds, and the
//! order that closes it with the least work was, on every large cone measured, the one that
//! closes the whole set with the least (2026-12-23). So the engine learns those moves once
//! (`close`), weighs an order by the work of closing the initial states under them (`weigh`),
//! and moves cells about for as long as the result is worth its work.
//!
//! An order tried is a sequence of blocks of vars (`Blocks`). A block lays its vars out a slot
//! at a time, so a block of one var keeps the var's slots together and a block of an entity's
//! vars keeps each row together; `Order::Rows` is one block an entity.
//!
//! The search draws from a fixed seed and weighs work, not time, and it settles each batch of
//! tries at once, so the order it finds depends neither on the machine nor on its threads.

use crate::fasthash::FastMap;
use crate::lifecycle::types::{EntId, VarId};
use crate::lifecycle::TransitionSystem;
use crate::memory::MemoryPool;
use crate::parallel::{in_parallel, jobs};

use super::super::mdd::Mdd;
use super::super::meter::{Meter, Part};
use super::super::saturate::{Kernel, Rels, Saturate, IDENTITY};
use super::live::Live;
use super::{
    initial_set, relation_of, split_all, Before, Event, Group, Kind, Layout, Learner, Order, Rows,
};

#[cfg(test)]
mod tests;

/// The slots of each entity the first moves tried bind. With one slot no move of two rows shows,
/// and with three a try takes ten times as long, so those wait for a set that takes long to close
/// (`Search::deepen`): on five instances two slots ranked the orders wrong.
const SLOTS: usize = 2;

/// The most work of learning the tried moves, and of weighing the first order.
const MOST_LEARNING: u128 = 2_000_000;

/// The most work of learning the moves of one more slot, and of weighing an order on them.
const MOST_DEEP: u128 = 8_000_000;

/// The orders weighed side by side.
const BATCH: usize = 8;

/// A move of the tried ones, with the cells its group reads.
type Moves = Vec<(Event, Vec<usize>)>;

/// Vars side by side, block after block from the top.
type Blocks = Vec<Vec<VarId>>;

/// What closing the tried set took: its work, and the nodes made per var.
struct Weight {
    work: u128,
    /// The work with that of building the relations, which no order changes much.
    spent: u128,
    nodes: Vec<usize>,
}

/// The search as far as it went.
pub(super) struct Search<'a> {
    ts: &'a TransitionSystem,
    moves: Moves,
    /// Per var, the vars it is read or written with, once a move.
    near: Vec<Vec<VarId>>,
    /// Per cell, its var.
    var_of: Vec<VarId>,
    /// Each entity's rows side by side, where the search started.
    start: Blocks,
    blocks: Blocks,
    weight: Weight,
    /// The best of the orders given at the start, while no blocks weigh less.
    given: Option<(Vec<usize>, u128)>,
    /// The states met while the moves were learned, all reachable, already hold more rows than
    /// the caller takes (`Rows`).
    pub(super) over: bool,
    /// The moves of one more slot, and the weight of `blocks` on them (`deepen`).
    deep: Option<(Moves, Weight)>,
    random: Random,
}

impl<'a> Search<'a> {
    /// Learns the tried moves of `ts` and weighs `orders`, the cells of each top first; what
    /// that took. `None` when no entity has more slots than the tried moves bind, or they take
    /// too much work.
    pub(super) fn new(
        ts: &'a TransitionSystem,
        orders: Vec<Vec<usize>>,
        rows: Vec<usize>,
        memory: Option<&'static MemoryPool>,
        takes: Option<Rows>,
    ) -> Option<(Search<'a>, u128)> {
        if ts.most_slots() <= SLOTS {
            return None;
        }
        let (live, mut spent) = close(ts, rows.clone(), memory, SLOTS, MOST_LEARNING)?;
        let over = takes.is_some_and(|t| live.rows_on(t.cells).is_some_and(|n| n > t.most as u128));
        let moves = live.events();
        let mut var_of = vec![VarId::at(0); ts.width];
        for v in ts.var_ids() {
            var_of[cells(ts, v)].fill(v);
        }
        let mut near = vec![Vec::new(); ts.vars.len()];
        for (e, reads) in &moves {
            let mut vars: Vec<VarId> = (reads.iter().chain(&e.written))
                .map(|&c| var_of[c])
                .collect();
            vars.sort_unstable();
            vars.dedup();
            for &a in &vars {
                near[a.index()].extend(vars.iter().filter(|&&b| b != a));
            }
        }
        let start = by_entity(ts, &rows, &var_of);
        let mut weigh_all = |order: Vec<usize>, most: u128| {
            let got = weigh(ts, &moves, &var_of, order, most);
            spent += got.as_ref().map_or(most, |w| w.spent);
            got
        };
        let weight = weigh_all(laid(ts, &start), MOST_LEARNING)?;
        let blocks = start.clone();
        let mut given: Option<(Vec<usize>, u128)> = None;
        for order in orders {
            let most = given.as_ref().map_or(weight.work, |g| g.1);
            if let Some(w) = weigh_all(order.clone(), most).filter(|w| w.work < most) {
                given = Some((order, w.work));
            }
        }
        let search = Search {
            ts,
            moves,
            near,
            var_of,
            start,
            blocks,
            weight,
            given,
            over,
            deep: None,
            random: Random::new(),
        };
        Some((search, spent))
    }

    /// The best order found so far, top first.
    pub(super) fn best(&self) -> Vec<usize> {
        match &self.given {
            Some((order, _)) => order.clone(),
            None => laid(self.ts, &self.blocks),
        }
    }

    /// The weight of `best`, on the moves the orders are chosen by.
    pub(super) fn lightest(&self) -> u128 {
        self.given.as_ref().map_or(self.of_blocks(), |g| g.1)
    }

    /// Whether the best order weighs at least a tenth less than `order`.
    pub(super) fn beats(&self, order: &[usize]) -> bool {
        let moves = self.deep.as_ref().map_or(&self.moves, |(moves, _)| moves);
        let most = self.lightest() * 10 / 9;
        weigh(self.ts, moves, &self.var_of, order.to_vec(), most).is_none()
    }

    /// Weighs orders on the moves of one more slot too from now on, while some entity has more
    /// slots than that; the work it took.
    pub(super) fn deepen(&mut self, memory: Option<&'static MemoryPool>) -> u128 {
        let slots = SLOTS + 1;
        if self.deep.is_some() || self.ts.most_slots() <= slots {
            return 0;
        }
        let order = self.best();
        let Some((live, took)) = close(self.ts, order.clone(), memory, slots, MOST_DEEP) else {
            return MOST_DEEP;
        };
        let moves = live.events();
        let mut spent = took;
        let mut best: Option<(Blocks, Weight)> = None;
        // What is lightest on two slots may be heavier on three than the rows side by side.
        for blocks in [&self.start, &self.blocks] {
            let most = best.as_ref().map_or(MOST_DEEP, |(_, w)| w.work);
            let weight = weigh(self.ts, &moves, &self.var_of, laid(self.ts, blocks), most);
            spent += weight.as_ref().map_or(most, |w| w.spent);
            if let Some(weight) = weight {
                best = Some((blocks.clone(), weight));
            }
        }
        let Some((blocks, weight)) = best else {
            return spent;
        };
        if let Some((order, _)) = self.given.take() {
            let given = weigh(self.ts, &moves, &self.var_of, order.clone(), weight.work);
            spent += given.as_ref().map_or(weight.work, |w| w.spent);
            self.given = given.map(|w| (order, w.work));
        }
        if blocks == self.start {
            let order = laid(self.ts, &blocks);
            let on_two = weigh(self.ts, &self.moves, &self.var_of, order, u128::MAX);
            self.weight = on_two.expect("no bound on the work");
            spent += self.weight.spent;
        }
        self.blocks = blocks;
        self.deep = Some((moves, weight));
        spent
    }

    /// Weighs orders near the best until they took `most` units of work, and on to four times
    /// that while the last quarter of `most` still made the best a tenth lighter; what they took.
    pub(super) fn go(&mut self, most: u128) -> u128 {
        let mut spent = 0;
        loop {
            let was = self.of_blocks();
            spent += self.try_near(most / 4);
            let better = 10 * self.of_blocks() <= 9 * was;
            if spent >= 4 * most || (spent >= most && !better) {
                return spent;
            }
        }
    }

    /// The weight of the best blocks, on the moves they are chosen by.
    fn of_blocks(&self) -> u128 {
        self.deep.as_ref().map_or(&self.weight, |(_, w)| w).work
    }

    /// Weighs orders near the best until they took `most` units of work; what they took.
    fn try_near(&mut self, most: u128) -> u128 {
        let mut spent = 0;
        while spent < most {
            let tries: Vec<Blocks> = (0..BATCH).map(|_| self.near_best()).collect();
            let (best, deep) = (self.weight.work, self.deep.as_ref());
            // With more moves to weigh on, those of two slots only sort out the worst.
            let near = if deep.is_some() { best * 5 / 4 } else { best };
            let got = in_parallel(tries, jobs(), |blocks| {
                let order = laid(self.ts, &blocks);
                let weight = weigh(self.ts, &self.moves, &self.var_of, order.clone(), near);
                let full = (deep.filter(|_| weight.is_some()))
                    .map(|(moves, best)| weigh(self.ts, moves, &self.var_of, order, best.work));
                (weight, full, blocks)
            });
            for (weight, full, blocks) in got {
                spent += weight.as_ref().map_or(self.weight.spent, |w| w.spent);
                if let (Some(full), Some((_, best))) = (&full, &self.deep) {
                    spent += full.as_ref().map_or(best.spent, |w| w.spent);
                }
                let Some(weight) = weight else { continue };
                // One that weighs the same is taken too, to leave a plateau.
                match (full, &mut self.deep) {
                    (Some(Some(full)), Some((_, best))) if full.work <= best.work => *best = full,
                    (None, _) if weight.work <= self.weight.work => {}
                    _ => continue,
                }
                (self.weight, self.blocks) = (weight, blocks);
            }
            let work = self.of_blocks();
            self.given.take_if(|g| g.1 >= work);
        }
        spent
    }

    /// The best blocks with one change: six times in ten a var, drawn by the nodes made at it,
    /// goes beside one it moves with; else a block or a var goes elsewhere, or a block is cut in
    /// two or joined to another.
    fn near_best(&mut self) -> Blocks {
        let Search {
            blocks,
            weight,
            near,
            random,
            deep,
            ..
        } = self;
        let mut b = blocks.clone();
        match random.below(10) {
            0 | 1 => {
                let block = b.remove(random.below(b.len()));
                b.insert(random.below(b.len() + 1), block);
            }
            2 if b.len() > 1 => {
                let block = b.remove(random.below(b.len()));
                let to = random.below(b.len());
                b[to].extend(block);
            }
            2 | 3 => {
                let i = random.below(b.len());
                if b[i].len() > 1 {
                    let at = 1 + random.below(b[i].len() - 1);
                    let tail = b[i].split_off(at);
                    b.insert(random.below(b.len() + 1), tail);
                }
            }
            4..=9 => {
                let nodes = &deep.as_ref().map_or(&*weight, |(_, w)| w).nodes;
                let mut k = random.below(nodes.iter().sum());
                let heavy = (nodes.iter()).position(|&n| {
                    let here = k < n;
                    k = k.saturating_sub(n);
                    here
                });
                let v = VarId::at(heavy.expect("a node of some var"));
                let Some(&by) = pick(random, &near[v.index()]) else {
                    return b;
                };
                take_out(&mut b, v);
                let (i, at) = (b.iter().enumerate())
                    .find_map(|(i, x)| Some((i, x.iter().position(|&y| y == by)?)))
                    .expect("every var is in some block");
                match random.below(6) {
                    0 => b.insert(i, vec![v]),
                    1 => b.insert(i + 1, vec![v]),
                    k => b[i].insert(at + k % 2, v),
                }
            }
            _ => unreachable!("drawn below 10"),
        }
        b
    }
}

/// Takes `v` out of its block, which goes when it is left empty.
fn take_out(blocks: &mut Blocks, v: VarId) {
    for block in blocks.iter_mut() {
        block.retain(|&x| x != v);
    }
    blocks.retain(|block| !block.is_empty());
}

fn pick<'v, T>(random: &mut Random, of: &'v [T]) -> Option<&'v T> {
    (!of.is_empty()).then(|| &of[random.below(of.len())])
}

/// Marsaglia's xorshift: the same draws on every machine.
pub(super) struct Random(u64);

impl Random {
    pub(super) fn new() -> Random {
        Random(88_172_645_463_325_252)
    }

    /// A number below `n`, which is not 0.
    pub(super) fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % n as u64).expect("below a usize")
    }
}

/// The cells of `v`, a slot each.
fn cells(ts: &TransitionSystem, v: VarId) -> std::ops::Range<usize> {
    let at = ts.offset(v);
    at..at + ts.slots_of(&ts.var(v).kind)
}

/// One block an entity, and one of the vars of none, each as they first come in `order`.
fn by_entity(ts: &TransitionSystem, order: &[usize], var_of: &[VarId]) -> Blocks {
    let mut out: Vec<(Option<EntId>, Vec<VarId>)> = Vec::new();
    for &c in order {
        let v = var_of[c];
        let e = ts.var(v).kind.entity();
        match out.iter_mut().find(|(of, _)| *of == e) {
            Some((_, vars)) if vars.contains(&v) => {}
            Some((_, vars)) => vars.push(v),
            None => out.push((e, vec![v])),
        }
    }
    out.into_iter().map(|(_, vars)| vars).collect()
}

/// The cells of `blocks`, top first: within a block, the first slot of each var, then the
/// second, and so on.
fn laid(ts: &TransitionSystem, blocks: &Blocks) -> Vec<usize> {
    let mut out = Vec::with_capacity(ts.width);
    for block in blocks {
        let most = block.iter().map(|&v| cells(ts, v).len()).max().unwrap_or(0);
        for slot in 0..most {
            out.extend((block.iter()).filter_map(|&v| cells(ts, v).nth(slot)));
        }
    }
    out
}

/// The initial states of `ts` closed in `order` under the moves whose bindings name the first
/// `slots` slots alone, by a pass that learned those moves, and the work that took; `None` past
/// `most` or for a set the pass cannot close. An action not split by binding
/// (`MOST_BINDINGS`) keeps all its moves.
fn close<'a>(
    ts: &'a TransitionSystem,
    order: Vec<usize>,
    memory: Option<&'static MemoryPool>,
    slots: usize,
    most: u128,
) -> Option<(Live<'a>, u128)> {
    let meter = Meter::new(memory);
    let layout = Layout::ordered(ts, order);
    let mut groups: Vec<Group> = Group::of(ts).into_iter().map(|(g, _)| g).collect();
    for g in &mut groups {
        layout.top_down(&mut g.reads);
    }
    let (mut groups, _, _) = split_all(ts, groups, &layout);
    groups.retain(|g| match &g.kind {
        Kind::Bound(_, b) | Kind::Lifted(_, b, _) => b.iter().all(|&s| usize::from(s) < slots),
        Kind::Step(_) | Kind::Recanon(_) | Kind::Class => true,
    });
    let mut m = Mdd::new(layout.levels()).metered(Some(&meter), Part::Diagram);
    let set = initial_set(ts, &layout, &mut m);
    let learner = Learner::new(ts, &layout.dom, ts.initial_states().first());
    let nothing = Before::default();
    let mut live = Live::new(
        ts,
        layout,
        Order::Searched,
        m,
        set,
        learner,
        groups,
        None,
        nothing,
    );
    live.go(most).ok()?;
    let work = live.work();
    Some((live, work))
}

/// The weight of `order`, `None` past `most` units of work: that of closing the initial states
/// under `moves`.
fn weigh(
    ts: &TransitionSystem,
    moves: &Moves,
    var_of: &[VarId],
    order: Vec<usize>,
    most: u128,
) -> Option<Weight> {
    let layout = Layout::ordered(ts, order);
    let dom = layout.levels();
    let mut m = Mdd::new(dom.clone());
    let set = initial_set(ts, &layout, &mut m);
    let mut k = Kernel::new(m, Rels::new());
    let mut memo = FastMap::default();
    for (e, reads) in moves {
        let r = relation_of(&mut k.rels, e, 0, reads, &layout.level_of);
        if r != IDENTITY {
            k.fire(r, &dom, &mut memo);
        }
    }
    let mut pass = Weighing { k, most };
    pass.saturate(set);
    pass.goes().then(|| {
        let mut nodes = vec![0; ts.vars.len()];
        for n in pass.k.m.each_node() {
            let cell = layout.top_first[ts.width - 1 - pass.k.m.level(n)];
            nodes[var_of[cell].index()] += 1;
        }
        Weight {
            work: pass.work(),
            spent: pass.work() + 3 * pass.k.rels.lvl.len() as u128 / 4,
            nodes,
        }
    })
}

/// A pass under relations all known, up to `most` units of work.
struct Weighing {
    k: Kernel,
    most: u128,
}

impl Weighing {
    /// The work so far, weighed as `Live::work` does.
    fn work(&self) -> u128 {
        (2 * self.k.m.made() + 3 * self.k.imaged / 4) as u128
    }
}

impl Saturate for Weighing {
    fn kernel(&mut self) -> &mut Kernel {
        &mut self.k
    }

    fn goes(&self) -> bool {
        !self.k.m.full && self.work() <= self.most
    }

    fn check_soon(&mut self) {}
}
