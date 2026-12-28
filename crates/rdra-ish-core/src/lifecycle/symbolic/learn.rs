//! The reachable set of a system, its relations learned on the fly from the move generator
//! (Blom, van de Pol and Weber, CAV 2010), as LTSmin's symbolic back-end learns them through
//! PINS.
//!
//! Each action of a plain system is a group that reads the cells of `Plan::reads`, the step
//! cache's key. Once the set has many projections onto them, an action's group may be split
//! into one group per binding of its params, each reading the cells a step at that binding
//! reads (`TransitionSystem::step_cells`, `Kind::Bound`, `Refine`). An action's moves are the
//! union of its bindings' moves, so the learned relation, the set and its count are the same
//! either way; a binding's group reads fewer cells than its action's, so the set can have far
//! fewer distinct projections onto it. A reduced system is learned through its reduced move function
//! (`moves_of_into`), in groups of three kinds (`Kind`): a T action whose steps leave the
//! class where it is reads `Plan::reads`; one whose steps may move the class also reads the
//! class key (`Reduction::key_cells`) and moves the successor's S part to the representative
//! of the class it enters (`recanon`); and the class moves form one group that reads the key.
//! The S actions are no group: the class moves stand for them. In each
//! round the engine projects the set onto each group's cells, asks the move generator
//! (`each_raw_move`) for the moves of each projection it has not asked before, and saturates
//! the set under every move learned so far. A round that finds no new projection ends the
//! search: the set is then closed under the moves of every projection it holds, so it is the
//! reachable set. The move generator is the only semantics; the engine has no interpreter of
//! its own.
//!
//! A projection is asked twice, the cells outside it filled once from an initial state and
//! once from that state with every value moved up by one. A cell the step leaves as it was
//! differs between the two; a cell it writes does not. Moves that differ in any other way
//! mean the step read a cell outside its group's reads, and the engine gives up.

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasherDefault;
use std::mem::size_of;
use std::sync::Arc;

use crate::fasthash::{FastHasher, FastMap};
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::narrow::id8;
use crate::lifecycle::types::ActId;
use crate::lifecycle::TransitionSystem;
use crate::memory::MemoryPool;

use super::lift::{ways, Way};
use super::mdd::Mdd;
use super::meter::{boxed, table, vec, Meter, Part, Slot};
use super::order::{force, least};
use super::saturate::{Rels, Sat};

mod blocked;
mod covers;
mod live;
mod reference;
mod search;
mod split;

pub(super) use covers::{every_asked, Asks};
use live::Live;
use search::Search;
pub(super) use split::{compose, Split};

/// Why the engine gave up on a system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GaveUp {
    /// The projections asked and the relations built passed the work budget (`work`,
    /// `Budget::within`).
    Budget,
    /// The set passed the run's state cap (`Budget::states`).
    States,
    /// A step's moves depended on a cell outside its action's `Plan::reads`.
    Inexact,
    /// A state held a value outside its cell's domain.
    OutOfDomain,
    /// The set's diagram made more nodes than the work budget leaves it (`Budget::within`,
    /// `Mdd::make_at_most`).
    Nodes,
    /// A diagram passed the most nodes its numbers name (`mdd::id_room`), or the most it holds
    /// with no pool: no work budget lifts it.
    Ids,
    /// The count passed `u128::MAX`.
    Count,
    /// A reduced state's class, or a rise of it, is not in the reduction's tables.
    Class,
    /// The engine's work passed what explicit BFS would spend on the set (`over_cost`).
    Cost,
    /// The set has more rows on the cells its caller reads than the caller takes (`Rows`).
    Rows,
    /// The run's memory pool refused what the engine's structures would hold (`meter.rs`).
    Memory,
}

impl GaveUp {
    /// Whether the engine stopped at its work budget, which `verify --work` raises.
    pub(crate) fn at_work(self) -> bool {
        matches!(self, GaveUp::Budget | GaveUp::Nodes)
    }
}

/// The cost guard: whether the engine's work, `calls` projections asked of the move generator
/// and `relwork` cells of relations built, passes `explicit`, what explicit BFS would spend on
/// the set so far (`Fanout::explicit`), which only grows. All are counts, not times, so the
/// guard stops a cone at the same point on every machine.
///
/// The weights are times measured on the samples (#743), in microseconds: a projection costs
/// about 2 (two calls of the move generator; 0.4 to 4.7 across cones), a cell of a relation
/// about 1/40 (`relation` builds every relation again each round; 26 ns, steady across
/// cones), and explicit BFS about 1 a state (0.3 to 2.3), more on a set of many moves a state
/// (`Fanout`). The slack lets every cone spend about 5 ms before the guard compares. On the six large samples it stops, within 4 to 40 ms,
/// every cone where the engine took over 10 ms and lost (clinic-ops' reduced cones of 8,723
/// and 38,533 states among them), and no cone where the engine won by more than a few percent.
/// The slack lets small losers through, at up to about 7 ms each. The cones whose verdict a
/// halved or doubled weight flips are listed in docs/design/symbolic-engine.md ("The cost
/// guard"). The diagram's nodes are no term: food-permit-ops' winning cone of 4.8 M states
/// makes 129 k of them, more than its count in its early rounds.
fn over_cost(calls: u128, relwork: u128, explicit: u128) -> bool {
    const SLACK: u128 = 5_000;
    2 * calls + relwork / 40 > SLACK + explicit
}

/// The states the cost guard reads the moves of (`Fanout::stops`): 64 take 0.05 to 0.35 ms, and
/// give the mean of 1,024 within a tenth on most of the samples' sets.
const FANOUT_SAMPLES: u128 = 64;

/// The moves a state of the set so far has, which the cost guard weighs a state of explicit BFS
/// by. A state took explicit BFS about 0.25 us and 0.05 more a move (2026-12-22, 84 runs of
/// 20,000 states or more, 3 to 49 moves a state; median error 14%), and the move generator
/// alone 0.04 to 0.05 a move on sets of up to 1,950 moves a state, so a state of over 15 moves
/// costs more than the guard's 1. Below that the weight stays 1: a lower one stops
/// food-permit-ops' winning cone of 138,298 states.
///
/// The moves are read only once the engine's work passes the set at 1 a state, and again once
/// the set has doubled since, so a cone that stays under pays nothing.
#[derive(Default)]
struct Fanout {
    /// The moves of `of` states of the set when it held `at`; no state read yet when `of` is 0.
    moves: u128,
    of: u128,
    at: u128,
}

impl Fanout {
    /// Whether the cost guard stops the engine on the set `root` of `m`, of `count` states,
    /// after `calls` projections and `relwork` cells. `top_first` is the cells by descending
    /// level, `fill` a state, and `scratch` the slot the read's table is charged to.
    fn stops(
        &mut self,
        ts: &TransitionSystem,
        (m, root, count): (&Mdd, u32, u128),
        (top_first, fill): (&[usize], &[u8]),
        (calls, relwork): (u128, u128),
        scratch: &mut Slot,
    ) -> bool {
        if !over_cost(calls, relwork, count) {
            return false;
        }
        if self.of == 0 || count / 2 >= self.at {
            // With no room for the read a state weighs 1, and the guard stops the engine.
            if !scratch.set(m.walk_bytes::<(u32, u128)>()) {
                return true;
            }
            let of = count.min(FANOUT_SAMPLES);
            assert!(of > 0, "the set holds the initial states");
            self.moves = super::fit::moves_of_samples(ts, (m, root, count), top_first, fill, of);
            (self.of, self.at) = (of, count);
            scratch.set(0);
        }
        over_cost(calls, relwork, self.explicit(count))
    }

    /// What explicit BFS would spend on `count` states, in the guard's units, by the moves read
    /// last: each
    /// `max(1, 0.25 + 0.05 * moves a state)`.
    fn explicit(&self, count: u128) -> u128 {
        let per = (5 * self.of + self.moves).max(20 * self.of);
        count.saturating_mul(per) / (20 * self.of)
    }
}

/// The engine's work, in the cost guard's units, that the work budget bounds
/// (`super::work_of`): `calls` projections and `relwork` cells as the guard weighs them,
/// two per node of the `made` nodes the set's diagram made, and the `steps` of the pass that
/// learns as it saturates (`live.rs`), which weighs them. A node took 0.9 to 2.3 µs on
/// the samples and about 2 on insurance-claim-ops' `Investigation` cone at three instances,
/// whose nodes took 14 of its 16 s; the guard has no node term (`over_cost`), the budget
/// has, since a run the guard lets through can spend most of its time making nodes.
fn work(calls: u128, relwork: u128, made: usize, steps: u128) -> u128 {
    2 * calls + relwork / 40 + 2 * made as u128 + steps
}

impl Kind {
    /// The action whose steps the group asks; the class moves have none.
    fn act(&self) -> Option<ActId> {
        match self {
            Kind::Step(a) | Kind::Bound(a, _) | Kind::Lifted(a, ..) | Kind::Recanon(a) => Some(*a),
            Kind::Class => None,
        }
    }
}

/// The reachable set of a system, as an MDD, and what the engine learned of its moves, which
/// the readers read (`read.rs`, `deadlock.rs`).
pub(super) struct Reached {
    pub(super) mdd: Mdd,
    pub(super) root: u32,
    /// The cells, top level first.
    pub(super) top_first: Vec<usize>,
    /// Per cell, its level.
    pub(super) level_of: Vec<usize>,
    /// Per group, its action (`None` for the class moves of a reduced system) and the cells
    /// it reads, by descending level. A plain system has one group per action, in action order.
    pub(super) groups: Vec<(Option<ActId>, Vec<usize>)>,
    /// The projections each group asked, which the certificate reads (`certify.rs`).
    pub(super) asked: Asks,
    /// The events learned, in the order first learned, and the relation of each in `rels`.
    pub(super) events: Vec<Event>,
    pub(super) rels: Rels,
    pub(super) roots: Vec<u32>,
    /// The moves that write nothing, which no relation holds: per group, binding and
    /// projection.
    pub(super) loops: Vec<(usize, Bytes, Bytes)>,
    /// An initial state: the cells outside a projection a reader fills in.
    pub(super) fill: Vec<u8>,
    pub(super) count: u128,
    /// The projections asked of the move generator, each asked twice.
    pub(super) calls: usize,
    /// Of `calls`, those of groups that apply `recanon`, and those of the class moves.
    pub(super) recanon_calls: usize,
    pub(super) class_calls: usize,
    pub(super) rounds: usize,
    /// The nodes the diagram made, and the most it held at once (`Mdd::collect`).
    pub(super) nodes: usize,
    pub(super) peak: usize,
    /// The cells of relations built, over every round (`over_cost`).
    pub(super) relwork: u128,
    /// The work the run took, in the work budget's units (`work`).
    pub(super) work: u128,
    /// What the projections asked and the moves learned hold of the meter, which the diagram
    /// and the relations count too: the set's charge lasts while it is read.
    pub(super) held: [Slot; 2],
    /// The actions split into groups per binding, or per binding and way (`Refine`).
    pub(super) refined: usize,
    /// Of those, the bindings split into their ways (`lift.rs`).
    pub(super) lifted: usize,
    /// The supports the cells were ordered by.
    pub(super) order: Order,
    /// Whether the non-steady T actions were learned split (`split.rs`): their events'
    /// relations are conjoined with their class part.
    pub(super) split: bool,
    /// Whether one pass closed the set (`live.rs`), not the rounds.
    #[cfg_attr(not(feature = "shadow"), allow(dead_code))]
    pub(super) live: bool,
}

impl Reached {
    /// The meter the set's structures are counted in.
    pub(super) fn meter(&self) -> &Arc<Meter> {
        self.held[0].meter()
    }

    /// Whether the set holds `state`.
    pub(super) fn contains(&self, state: &[u8]) -> bool {
        let row: Vec<u8> = self.top_first.iter().map(|&c| state[c]).collect();
        self.mdd.contains(self.root, &row)
    }
}

pub(super) type FastSet<T> = HashSet<T, BuildHasherDefault<FastHasher>>;

pub(super) type Bytes = Box<[u8]>;
/// A move from a filled projection: its binding and its successor.
type Move = (Bytes, Bytes);
/// An event's key: its group, its binding, and the cells it writes.
type EventKey = (usize, Bytes, Vec<usize>);

/// What a group asks of the move generator.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// One action's steps as they are: an action of a plain system, or a T action of a
    /// reduced one whose steps leave the class where it is.
    Step(ActId),
    /// The steps of a `Step` action at one binding, its params' slots (`Refine`).
    Bound(ActId, Bytes),
    /// The steps of a `Step` action at one binding whose guards hold one way, its witnesses
    /// fixed (`lift::Way`), labelled with the binding alone.
    Lifted(ActId, Bytes, Box<Way>),
    /// A T action's steps, each successor that changes the inputs of S moved to the
    /// representative of the class it enters (`Reduction::recanon`).
    Recanon(ActId),
    /// The class moves of a reduced system.
    Class,
}

/// A group: what it asks, and the cells it reads, by descending level.
struct Group {
    kind: Kind,
    reads: Vec<usize>,
    /// The projections the rounds asked. The pass keeps its own as diagrams (`covers::Asked`),
    /// and here only the one projection of a group that reads nothing.
    asked: FastSet<Box<[u8]>>,
}

/// How the engine groups the steps of a `Step` action: in one group, as `Group::of` makes it,
/// or in one group per binding of its params (`Kind::Bound`), each reading the cells a step at
/// that binding reads (`TransitionSystem::step_cells`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refine {
    /// One group per action: `Group::of`'s groups, the `shadow` twin's.
    #[cfg_attr(not(feature = "shadow"), allow(dead_code))]
    Never,
    /// An action's group is split into its groups per binding once the set's projections onto
    /// its reads pass the given count (`SPLIT_AT` in `reach`), or twice the count it was last
    /// weighed at, and the groups per binding would ask at most half as many (`split`).
    Asked(u128),
    /// Every action with at most `MOST_BINDINGS` bindings is split from the start: what a
    /// `shadow` build does under `RDRA_ISH_FORCE_SPLIT`, which holds the groups per binding,
    /// and the readers on them, to their twins on every cone.
    Always,
}

/// The most bindings an action has for the engine to give it a group per binding: every group
/// projects the set once a round, and once more in the certificate.
pub(super) const MOST_BINDINGS: usize = 729;

/// The projections of the set onto an action's reads past which the engine weighs splitting
/// its group, and again each time they double. Below it the action keeps its one group: the
/// cones of the samples at their `// expect` flags gain nothing from a split there, and each
/// group costs a projection of the set every round.
pub(super) const SPLIT_AT: u128 = 1024;

/// The groups per binding of `Step` action `act`, each reading the cells of `step_cells` by
/// descending level (`layout`), in `bindings` order; `None` past `MOST_BINDINGS` bindings.
fn per_binding(ts: &TransitionSystem, act: ActId, layout: &Layout) -> Option<Vec<Group>> {
    let action = &ts.actions[act.index()];
    let sizes: Vec<usize> = (action.params.iter()).map(|p| ts.slots(p.entity)).collect();
    if sizes.iter().product::<usize>() > MOST_BINDINGS {
        return None;
    }
    let groups = (every_binding(&sizes).into_iter())
        .map(|b| {
            let mut reads = ts.step_cells(action, &b);
            layout.top_down(&mut reads);
            Group {
                kind: Kind::Bound(act, b.into()),
                reads,
                asked: HashSet::default(),
            }
        })
        .collect();
    Some(groups)
}

/// The groups `Step` action `act` splits into: one per binding (`per_binding`), each split
/// into one per way its guards hold (`lift::ways`, the same at every binding) reading the
/// cells of its way (`Way::cells`) by descending level; and how many bindings were split into
/// ways. The bindings are left whole when the guards have one way or the groups would pass
/// `MOST_PARTS`; `None` past `MOST_BINDINGS` bindings.
fn parts_of(ts: &TransitionSystem, act: ActId, layout: &Layout) -> Option<(Vec<Group>, usize)> {
    let bound = per_binding(ts, act, layout)?;
    let action = &ts.actions[act.index()];
    let ways = (ways(ts, action, MOST_WAYS))
        .filter(|ways| ways.len().saturating_mul(bound.len()) <= MOST_PARTS);
    let Some(ways) = ways else {
        return Some((bound, 0));
    };
    let mut out = Vec::with_capacity(ways.len() * bound.len());
    for part in &bound {
        let Kind::Bound(_, b) = &part.kind else {
            unreachable!("per_binding makes Bound groups")
        };
        for way in &ways {
            let mut reads = way.cells(ts, action, b);
            layout.top_down(&mut reads);
            out.push(Group {
                kind: Kind::Lifted(act, b.clone(), Box::new(way.clone())),
                reads,
                asked: HashSet::default(),
            });
        }
    }
    Some((out, bound.len()))
}

/// `groups` with each `Step` group split into its bindings and ways where it can be
/// (`parts_of`), nothing asked of any; how many were split, and how many of their bindings into
/// ways.
fn split_all(
    ts: &TransitionSystem,
    groups: Vec<Group>,
    layout: &Layout,
) -> (Vec<Group>, usize, usize) {
    let (mut refined, mut lifted) = (0, 0);
    let mut out = Vec::with_capacity(groups.len());
    for g in groups {
        let parts = match g.kind {
            Kind::Step(act) => parts_of(ts, act, layout),
            _ => None,
        };
        match parts {
            Some((parts, ways)) => {
                refined += 1;
                lifted += ways;
                out.extend(parts);
            }
            None => out.push(Group {
                asked: HashSet::default(),
                ..g
            }),
        }
    }
    (out, refined, lifted)
}

/// The most groups one action splits into, its bindings times its ways.
const MOST_PARTS: usize = 4096;

/// The most ways of one action at one binding for the engine to learn them apart.
const MOST_WAYS: usize = 128;

/// Every binding of params with `sizes` slots each, the last param varying fastest, as
/// `TransitionSystem::bindings` lists them.
pub(crate) fn every_binding(sizes: &[usize]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = vec![Vec::new()];
    for &n in sizes {
        out = (out.into_iter())
            .flat_map(|prefix| {
                (0..n).map(move |s| {
                    let mut b = prefix.clone();
                    b.push(id8(s));
                    b
                })
            })
            .collect();
    }
    out
}

/// Whether to split a `Step` action's group of `whole` projections into `parts`, its groups
/// per binding, on the set `cur` of `m`: when the parts' projections, which they would ask
/// afresh, are at most half of `whole`. `None` when a projection passed what its numbers name
/// or the pool refused it or its count's table (`scratch`).
fn split(
    m: &Mdd,
    cur: u32,
    whole: u128,
    parts: &[Group],
    level_of: &[usize],
    scratch: &mut Slot,
) -> Option<bool> {
    let mut sum = 0u128;
    for g in parts {
        if !scratch.set(m.walk_bytes::<(u32, u32)>()) {
            return None;
        }
        let (p, root) = projection(m, cur, &g.reads, level_of);
        if p.full || !scratch.set(p.walk_bytes::<(u32, Option<u128>)>()) {
            return None;
        }
        sum += p.count(root)?;
        if 2 * sum > whole {
            return Some(false);
        }
    }
    Some(true)
}

/// The moves of one group, binding and written cells, learned so far: per projection, the
/// values written.
pub(super) struct Event {
    pub(super) group: usize,
    /// The binding.
    pub(super) params: Bytes,
    pub(super) written: Vec<usize>,
    /// Per projection, the values written.
    pub(super) tuples: Vec<(Bytes, Bytes)>,
}

/// The cells and levels of a system's diagram.
struct Layout {
    /// Per cell, how many values it has.
    dom: Vec<usize>,
    /// The cells, top level first.
    top_first: Vec<usize>,
    /// Per cell, its level.
    level_of: Vec<usize>,
}

/// The supports FORCE moves a system's cells by (`order.rs`; docs/design/symbolic-engine.md,
/// "Variable order").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    /// The actions' supports, `Group::of`'s.
    Actions,
    /// Their bindings' supports (`binding_supports`).
    Bindings,
    /// The actions' supports, then each cell moved where the reads of the actions' ways
    /// (`parts_of`) span the fewest levels in all (`order::sift`).
    Ways,
    /// Each row's cells side by side, the rows of an entity side by side: the entities and the
    /// cells of a row as they come in the actions' order.
    Rows,
    /// The order found by trying orders on a small part of the system (`search.rs`), which no
    /// other tells: whoever lays cells out so has them (`Lay`).
    Searched,
}

/// An order, and the cells top first where it was searched for.
#[derive(Clone, Copy, Debug)]
struct Lay<'c> {
    order: Order,
    cells: Option<&'c [usize]>,
}

impl From<Order> for Lay<'_> {
    fn from(order: Order) -> Self {
        Lay { order, cells: None }
    }
}

impl Order {
    /// The order the engine lays `ts` out in: of FORCE's orders over the actions' supports and
    /// over their bindings' supports, the one under which the actions' supports span the
    /// fewest levels, `Actions` on a tie (`order::least`); `Actions` under
    /// `RDRA_ISH_SYMBOLIC_ORDER=actions`.
    pub(crate) fn of(ts: &TransitionSystem) -> Order {
        if actions_only() {
            return Order::Actions;
        }
        let (groups, supports): (Vec<Group>, Vec<Vec<usize>>) = Group::of(ts).into_iter().unzip();
        let fine = binding_supports(ts, &groups, &supports);
        match least(ts.width, &supports, &fine) {
            true => Order::Bindings,
            false => Order::Actions,
        }
    }

    /// The orders the engine tries `ts` in, the one of `of` first.
    pub(crate) fn all(ts: &TransitionSystem) -> Vec<Order> {
        match Order::of(ts) {
            _ if actions_only() => vec![Order::Actions],
            Order::Bindings => vec![
                Order::Bindings,
                Order::Rows,
                Order::Ways,
                Order::Actions,
                Order::Searched,
            ],
            first => vec![first, Order::Rows, Order::Ways, Order::Searched],
        }
    }
}

impl Order {
    /// Those of `given` that a run in rounds in `first` tries once its nodes pass `TRY_AT`:
    /// not `Actions` and `Bindings`, which `Order::of` weighed against each other.
    fn rivals(given: &[Order], first: Order) -> Vec<Order> {
        (given.iter().copied())
            .filter(|&o| o != first && matches!(o, Order::Rows | Order::Ways))
            .collect()
    }

    /// The cells of `ts` top first in each order that is not searched for, and in `Rows`.
    fn laid(ts: &TransitionSystem) -> (Vec<Vec<usize>>, Vec<usize>) {
        let (groups, supports): (Vec<Group>, Vec<Vec<usize>>) = Group::of(ts).into_iter().unzip();
        let flat = Layout::of(ts, &supports);
        let rows = by_rows(ts, &flat);
        let bindings = Layout::of(ts, &binding_supports(ts, &groups, &supports)).top_first;
        let ways = way_reads(ts, &groups, &supports, &flat);
        let actions = flat.top_first.clone();
        let ways = super::order::sift(flat.top_first, &ways);
        (vec![rows.clone(), ways, bindings, actions], rows)
    }
}

/// Whether `RDRA_ISH_SYMBOLIC_ORDER=actions` lays every system out in the actions' order.
fn actions_only() -> bool {
    static ACTIONS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ACTIONS
        .get_or_init(|| std::env::var_os("RDRA_ISH_SYMBOLIC_ORDER").is_some_and(|v| v == "actions"))
}

/// Per group, the supports FORCE moves the cells by under `Order::Bindings`: a `Step` action
/// with at most `MOST_BINDINGS` bindings has one per binding, the cells a step at that binding
/// reads or writes (`TransitionSystem::step_cells`); any other group its own, from `supports`.
fn binding_supports(
    ts: &TransitionSystem,
    groups: &[Group],
    supports: &[Vec<usize>],
) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    for (g, support) in groups.iter().zip(supports) {
        let Kind::Step(act) = g.kind else {
            out.push(support.clone());
            continue;
        };
        let action = &ts.actions[act.index()];
        let sizes: Vec<usize> = (action.params.iter()).map(|p| ts.slots(p.entity)).collect();
        if sizes.iter().product::<usize>() > MOST_BINDINGS {
            out.push(support.clone());
            continue;
        }
        out.extend(
            every_binding(&sizes)
                .iter()
                .map(|b| ts.step_cells(action, b)),
        );
    }
    out
}

/// Per group, the cells its order under `Order::Ways` keeps together: a `Step` action has one
/// set of them per way of each binding, the cells the way reads (`parts_of`); any other group,
/// and an action not split, its support. Each once, however many ways read it.
fn way_reads(
    ts: &TransitionSystem,
    groups: &[Group],
    supports: &[Vec<usize>],
    layout: &Layout,
) -> Vec<Vec<usize>> {
    let mut out = std::collections::BTreeSet::new();
    for (g, support) in groups.iter().zip(supports) {
        let parts = match g.kind {
            Kind::Step(act) => parts_of(ts, act, layout),
            _ => None,
        };
        match parts {
            Some((parts, _)) => out.extend(parts.into_iter().map(|p| {
                let mut reads = p.reads;
                reads.sort_unstable();
                reads
            })),
            None => {
                out.insert(support.clone());
            }
        }
    }
    out.into_iter().collect()
}

/// The cells of `flat` with each row's side by side (`Order::Rows`), top first.
fn by_rows(ts: &TransitionSystem, flat: &Layout) -> Vec<usize> {
    let mean = |cells: &mut dyn Iterator<Item = usize>| -> usize {
        let (sum, n) = cells.fold((0, 0), |(s, n), c| (s + flat.level_of[c], n + 1));
        1000 * sum / usize::max(n, 1)
    };
    // Per cell, where its entity goes, its slot, and where its var goes.
    let mut key = vec![(0, 0, 0, 0, 0); ts.width];
    let cells_of = |v| ts.offset(v)..ts.offset(v) + ts.slots_of(&ts.var(v).kind);
    for v in ts.var_ids() {
        let e = ts.var(v).kind.entity();
        let of_entity = |w: &crate::lifecycle::types::VarId| ts.var(*w).kind.entity() == e;
        let entity = mean(&mut ts.var_ids().filter(of_entity).flat_map(cells_of));
        let var = mean(&mut cells_of(v));
        for (slot, c) in cells_of(v).enumerate() {
            key[c] = (
                usize::MAX - entity,
                e.map_or(0, |e| e.0.into()),
                slot,
                usize::MAX - var,
                c,
            );
        }
    }
    let mut out: Vec<usize> = (0..ts.width).collect();
    out.sort_by_key(|&c| key[c]);
    out
}

impl Layout {
    /// The layout of `ts`, its cells ordered by FORCE over `supports`, the groups' or their
    /// bindings' (`Order`).
    fn of(ts: &TransitionSystem, supports: &[Vec<usize>]) -> Layout {
        Layout::ordered(ts, force(ts.width, supports))
    }

    /// The layout of `ts` with its cells as `top_first` lists them.
    fn ordered(ts: &TransitionSystem, top_first: Vec<usize>) -> Layout {
        let w = ts.width;
        let mut dom = vec![1usize; w];
        for v in ts.var_ids() {
            let decl = ts.var(v);
            let size = decl.domain.size(ts).max(1);
            let at = ts.offset(v);
            dom[at..at + ts.slots_of(&decl.kind)].fill(size);
        }
        let mut level_of = vec![0; w];
        for (i, &c) in top_first.iter().enumerate() {
            level_of[c] = w - 1 - i;
        }
        Layout {
            dom,
            top_first,
            level_of,
        }
    }

    /// The diagram's domains, per level.
    fn levels(&self) -> Vec<usize> {
        let w = self.top_first.len();
        (0..w)
            .map(|l| self.dom[self.top_first[w - 1 - l]])
            .collect()
    }

    /// `cells` sorted by descending level.
    fn top_down(&self, cells: &mut [usize]) {
        cells.sort_by_key(|&c| std::cmp::Reverse(self.level_of[c]));
    }
}

/// What the engine may spend on a system before it gives up.
#[derive(Clone, Copy, Debug)]
pub(super) struct Budget {
    /// The most work it does, in the units of `work`.
    pub(super) work: u128,
    /// The run's state cap: a set past it falls back whatever the engine finds, so the engine
    /// stops there (`GaveUp::States`).
    pub(super) states: u128,
    /// Whether the cost guard applies (`over_cost`) while the set holds at most `bfs_most`.
    pub(super) cost: bool,
    /// The most states explicit BFS could finish the run at (`fit::Room::most_states`): past
    /// them it cannot, so the guard no longer compares against it.
    pub(super) bfs_most: u128,
    /// Whether a reduced system's non-steady T actions are learned split (`split.rs`).
    pub(super) split: bool,
    /// Whether the engine closes the set in one pass that learns as it saturates (`live.rs`),
    /// once the cost guard no longer applies; otherwise in rounds to the end.
    pub(super) live: bool,
}

impl Budget {
    /// A cone's run under a state cap of `states`, which explicit BFS could finish at
    /// `bfs_most` states at the most: up to `work` units, the work budget (`super::work_of`),
    /// and the cost guard.
    pub(super) fn run(work: u128, states: u128, bfs_most: usize) -> Budget {
        Budget {
            work,
            states,
            cost: true,
            bfs_most: bfs_most as u128,
            split: split::on(),
            live: true,
        }
    }

    /// This budget without the cost guard: a cone explicit BFS cannot finish
    /// (`fit::Room::capped`).
    pub(super) fn unguarded(self) -> Budget {
        Budget {
            cost: false,
            ..self
        }
    }

    /// `work` units, without the cost guard: what the tests of the set give it.
    #[cfg(test)]
    pub(super) fn work(work: u128) -> Budget {
        Budget {
            work,
            states: u128::MAX,
            cost: false,
            bfs_most: 0,
            split: false,
            live: false,
        }
    }

    /// Whether `calls` projections, `relwork` cells and `made` nodes are within the work
    /// budget (`work`): `GaveUp::Budget` when the projections and relations alone pass it, and
    /// `GaveUp::Nodes` when the nodes do, which the other order of the cells may make fewer of
    /// (`reach_seen`).
    fn within(&self, calls: u128, relwork: u128, made: usize) -> Result<(), GaveUp> {
        if work(calls, relwork, 0, 0) > self.work {
            return Err(GaveUp::Budget);
        }
        match work(calls, relwork, made, 0) > self.work {
            true => Err(GaveUp::Nodes),
            false => Ok(()),
        }
    }

    /// Whether the cost guard applies at `count` states. Past `bfs_most` explicit BFS cannot
    /// finish the run (`fit.rs`), so the engine goes on.
    fn guards(&self, count: u128) -> bool {
        self.cost && count <= self.bfs_most
    }
}

/// The nodes a run in rounds makes before it tries its other orders (`rounds_among`), about
/// a tenth of a second's; it tries them again each time it has made `TRY_AGAIN` times as many.
const TRY_AT: usize = 50_000;
const TRY_AGAIN: usize = 4;

/// The part of the run's work so far that one try of an order may take. The nodes of two
/// orders are either within a few times of each other or some 30 times apart
/// (docs/design/symbolic-engine.md, "Variable order"), so a small part tells them apart, and
/// the tries together cost at most a sixth of the run.
const TRY_SHARE: u128 = 16;

/// The run in rounds that a try of an order is held against.
struct Race<'r> {
    /// The round the run is at. Every order holds the same set there.
    round: usize,
    count: u128,
    /// The work the try may take to get to that round.
    share: u128,
    /// The work done in other orders before the try.
    lost: u128,
    /// Set once the try got there: it then has the whole budget, and the run ends.
    won: &'r mut bool,
}

/// How many projections the engine asks between two checks of what its learning holds.
const CHECK_EVERY: usize = 1024;

/// The bytes the projections asked of `groups` hold: each group's table and its boxed keys.
fn asked_bytes(groups: &[Group]) -> u64 {
    (groups.iter())
        .map(|g| table::<Bytes>(g.asked.capacity()) + g.asked.len() as u64 * boxed(g.reads.len()))
        .sum()
}

/// The bytes the rows of a projection of `n` rows of `len` values hold (`Mdd::rows_of`): the
/// vector of `n` rows, and each row.
pub(super) fn rows_bytes(n: u128, len: usize) -> u64 {
    rows_left(n, 0, len)
}

/// `rows_bytes` once `taken` rows were moved out of the vector or dropped: the vector stays.
fn rows_left(n: u128, taken: u128, len: usize) -> u64 {
    let n = u64::try_from(n).unwrap_or(u64::MAX);
    let left = n.saturating_sub(u64::try_from(taken).unwrap_or(u64::MAX));
    let slots = n.saturating_mul(size_of::<Vec<u8>>() as u64);
    slots.saturating_add(left.saturating_mul(boxed(len)))
}

/// The reachable set of `ts`, or why the engine gave up: past `budget`'s work (`work`), or
/// past its cost guard (`over_cost`), or past what `memory`, the run's
/// pool, lets its structures hold (`meter.rs`), among others. The set of a reduced system is
/// that of its reduced run, whose states explicit BFS counts. A `shadow` build learns every
/// system again on `Group::of`'s groups alone, and holds the sets to each other
/// (`reference::twin`).
pub(super) fn reach(
    ts: &TransitionSystem,
    budget: Budget,
    memory: Option<&'static MemoryPool>,
) -> Result<Reached, GaveUp> {
    reach_seen(ts, budget, memory, &mut 0)
}

/// `reach`, with `seen` set to the count of each set the engine saturated before the next round.
pub(super) fn reach_seen(
    ts: &TransitionSystem,
    budget: Budget,
    memory: Option<&'static MemoryPool>,
    seen: &mut u128,
) -> Result<Reached, GaveUp> {
    reach_among(ts, budget, &Order::all(ts), memory, seen)
}

/// The work of an order's first turn in `reach_among`; each later turn may do four times the
/// one before. Most sets close within the first (insurance-claim-ops' `Investigation` cone at
/// three instances, 6.04 * 10^12 states, takes 3 M units).
const TURN: u128 = 8_000_000;

/// `reach_seen` in the first of `orders` that closes the set. Which order takes the fewest
/// nodes cannot be told from the system (docs/design/symbolic-engine.md, "Variable order"), so
/// the orders take turns, each going on from where its last turn stopped, and share the work
/// budget. The turns are measured in work, so the order that ends first does not depend on the
/// machine.
pub(super) fn reach_among(
    ts: &TransitionSystem,
    budget: Budget,
    orders: &[Order],
    memory: Option<&'static MemoryPool>,
    seen: &mut u128,
) -> Result<Reached, GaveUp> {
    reach_within(ts, budget, orders, memory, seen, None)
}

/// An order in the running: its pass once begun.
type Run<'a> = (Order, Option<Box<Live<'a>>>);

/// What the caller takes of a set: at most `most` distinct rows of it on `cells`.
#[derive(Clone, Copy)]
pub(super) struct Rows<'c> {
    pub(super) cells: &'c [usize],
    pub(super) most: usize,
    /// Set once the engine compares the set with `most`: until then what it gives does not
    /// depend on the caller's `cells`.
    pub(super) read: &'c std::cell::Cell<bool>,
}

/// `reach_among`, or `GaveUp::Rows` where the search for an order (`by_search`) already met more
/// rows than the caller takes. A set it let through may hold more too.
pub(super) fn reach_within(
    ts: &TransitionSystem,
    budget: Budget,
    orders: &[Order],
    memory: Option<&'static MemoryPool>,
    seen: &mut u128,
    rows: Option<Rows>,
) -> Result<Reached, GaveUp> {
    let got = turns(ts, budget, orders, memory, seen, rows);
    #[cfg(feature = "shadow")]
    {
        let first = orders.iter().find(|&&o| o != Order::Searched);
        let lay = match &got {
            Ok(r) => Some(Lay {
                order: r.order,
                cells: Some(&r.top_first),
            }),
            Err(_) => first.map(|&o| o.into()),
        };
        if let Some(lay) = lay {
            reference::twins(ts, budget, refinement(), lay, &got);
        }
    }
    got
}

/// `reach_within`, not held to its twins: `by_search` first where `orders` allow it, then the
/// other orders in turns.
fn turns(
    ts: &TransitionSystem,
    budget: Budget,
    orders: &[Order],
    memory: Option<&'static MemoryPool>,
    seen: &mut u128,
    rows: Option<Rows>,
) -> Result<Reached, GaveUp> {
    let given: Vec<Order> = (orders.iter().copied())
        .filter(|&o| o != Order::Searched)
        .collect();
    let (mut spent, mut why, mut first) = (0, GaveUp::Nodes, None);
    if given.len() < orders.len() {
        match by_search(ts, budget, &given, memory, (seen, &mut spent), rows) {
            Ok(r) => return Ok(r),
            Err(Unsearched { why: e, rounds }) => match e {
                GaveUp::Budget | GaveUp::Nodes | GaveUp::Ids | GaveUp::Memory => {
                    // The pool may have room for the same rounds later.
                    first = Some(e).filter(|&e| rounds && e != GaveUp::Memory);
                    why = e;
                }
                e => return Err(e),
            },
        }
    }
    if given.is_empty() {
        return Err(why);
    }
    let left = Budget {
        work: budget.work.saturating_sub(spent),
        ..budget
    };
    #[cfg(feature = "shadow")]
    if let Some(why) = first {
        reference::first_rounds(ts, left, &given, memory, why);
    }
    in_turns(ts, left, &given, first, memory, seen).map(|mut r| {
        r.work += spent;
        r
    })
}

/// Why `by_search` has no set.
struct Unsearched {
    why: GaveUp,
    /// The first of the orders given gave up in its rounds, before any other work: under the
    /// same budget it gives up there again.
    rounds: bool,
}

impl From<GaveUp> for Unsearched {
    fn from(why: GaveUp) -> Self {
        Unsearched { why, rounds: false }
    }
}

/// The work the first order may do before the search: a set that closes within it takes well
/// under a second in any order.
const BEFORE_SEARCH: u128 = 200_000;

/// The work of the first search, about a second on one core; each later one may do twice as much
/// as the one before.
const SEARCHING: u128 = 8_000_000;

/// The most the first search does, in orders of the best one's weight, as more found little;
/// each later one may weigh four times as many.
const TRIES: u128 = 100;

/// How many times the engine searches before the pass has the rest.
const SEARCHES: u32 = 3;

/// The set closed in an order searched for on a small part of the system (`search.rs`), or in
/// the first of `given` where that takes little; `spent` is raised by the work done. The search
/// and the pass take turns, each longer than the last, so a set pays for a search in proportion
/// to what it takes to close. A pass goes on where it stopped unless the search found an order a
/// tenth lighter: what the turns before did is a fraction of the next one.
///
/// It leaves a quarter of the budget to the other orders, and gives up at `GaveUp::Nodes` where
/// the system is not one to search on.
fn by_search(
    ts: &TransitionSystem,
    budget: Budget,
    given: &[Order],
    memory: Option<&'static MemoryPool>,
    (seen, spent): (&mut u128, &mut u128),
    takes: Option<Rows>,
) -> Result<Reached, Unsearched> {
    let most = budget.work - budget.work / 4;
    let (mut unguarded, mut counted) = (budget, 0);
    if let Some(&first) = given.first() {
        let rivals = Order::rivals(given, first);
        let begun = rounds_among(
            ts,
            budget,
            refinement(),
            first,
            &rivals,
            memory,
            &mut counted,
        );
        *seen = counted.max(*seen);
        match begun.map_err(|why| Unsearched { why, rounds: true })? {
            Begun::Closed(r) => return Ok(*r),
            Begun::Live(mut live) => {
                let got = live.go(BEFORE_SEARCH.min(most));
                *spent += live.work();
                match got {
                    Ok(()) => return Ok(live.finish()?),
                    Err(why) if !why.at_work() => return Err(why.into()),
                    Err(_) => *seen = live.seen().max(*seen),
                }
            }
        }
        // The rounds ask the same projections in any order, so the guard, which let this order
        // through, lets the others through.
        unguarded.cost = false;
    }
    if Split::applies_to(ts) {
        return Err(GaveUp::Nodes.into());
    }
    if let Some(takes) = takes {
        takes.read.set(true);
    }
    let (laid, rows) = Order::laid(ts);
    let Some((mut search, took)) = Search::new(ts, laid, rows, memory, takes) else {
        return Err(GaveUp::Nodes.into());
    };
    *spent += took;
    if search.over {
        return Err(GaveUp::Rows.into());
    }
    let mut pass: Option<(Box<Live>, Vec<usize>)> = None;
    for i in 0..=SEARCHES {
        let left = |spent: u128, pass: &Option<(Box<Live>, Vec<usize>)>| {
            most.saturating_sub(spent + pass.as_ref().map_or(0, |(live, _)| live.work()))
        };
        let searching = (SEARCHING << i).min((TRIES << (2 * i)) * search.lightest());
        if i == 1 {
            *spent += search.deepen(memory);
        }
        if i < SEARCHES {
            *spent += search.go(searching.min(left(*spent, &pass)));
        }
        let cells = search.best();
        if pass.as_ref().is_some_and(|(_, was)| search.beats(was)) {
            *spent += search.lightest();
            *spent += pass.take().map_or(0, |(live, _)| live.work());
        }
        let (live, _) = match &mut pass {
            Some(pass) => pass,
            none => {
                let own = Budget {
                    work: most.saturating_sub(*spent),
                    ..unguarded
                };
                let lay = Lay {
                    order: Order::Searched,
                    cells: Some(&cells),
                };
                match rounds(ts, own, refinement(), lay, memory, &mut counted)? {
                    Begun::Closed(mut r) => {
                        r.work += *spent;
                        return Ok(*r);
                    }
                    Begun::Live(live) => none.insert((live, cells)),
                }
            }
        };
        let turn = match i < SEARCHES {
            true => live.work() + (TURN << (2 * i)),
            false => u128::MAX,
        };
        let got = live.go(turn.min(most.saturating_sub(*spent)));
        match got {
            Ok(()) => {
                let (live, _) = pass.expect("a pass begun");
                let mut r = live.finish()?;
                r.work += *spent;
                return Ok(r);
            }
            Err(why) if why.at_work() && left(*spent, &pass) > 0 => {}
            Err(why) => {
                let (live, _) = pass.expect("a pass begun");
                *seen = live.seen().max(*seen);
                *spent += live.work();
                return Err(why.into());
            }
        }
    }
    unreachable!("the last pass has the rest of the budget")
}

/// The set closed in the first of `orders` that closes it, the orders taking turns. `first` is
/// why the first of them gave up in its rounds under this budget, when it already did: it is
/// not run again.
fn in_turns(
    ts: &TransitionSystem,
    mut budget: Budget,
    orders: &[Order],
    first: Option<GaveUp>,
    memory: Option<&'static MemoryPool>,
    seen: &mut u128,
) -> Result<Reached, GaveUp> {
    let work_of = |run: &Run| run.1.as_ref().map_or(0, |live| live.work());
    let mut runs: Vec<Run> = orders.iter().map(|&o| (o, None)).collect();
    // The work of the passes that are gone, and why the last order left the running.
    let (mut spent, mut why) = (0u128, GaveUp::Memory);
    match first {
        None => {}
        Some(e @ (GaveUp::Nodes | GaveUp::Ids)) => {
            why = e;
            runs.remove(0);
        }
        Some(e) => return Err(e),
    }
    let (mut turn, mut i) = (TURN, 0);
    while !runs.is_empty() {
        if i == runs.len() {
            if turn == TURN {
                // The order that reached the most states in its first turn goes first.
                let reached = |run: &Run| run.1.as_ref().map_or(0, |live| live.seen());
                runs.sort_by_cached_key(|run| std::cmp::Reverse(reached(run)));
            }
            (turn, i) = (turn.saturating_mul(4), 0);
            // After its second turn it has what is left of the budget to itself: at 4 times the
            // turn no two fit in it.
            if turn > 4 * TURN {
                turn = u128::MAX;
                spent += drop_waiting(&mut runs, 0);
            }
        }
        // A pass may hold four times as much by the end of its turn. Where the pool has no room
        // for that, the waiting passes give theirs back and start over at their next turn, but
        // after the first turns the order that reached the most states goes on alone.
        let grown = runs[i].1.as_ref().map_or(0, |live| 3 * live.held());
        if memory.is_some_and(|pool| pool.left() < grown) {
            if i > 0 && turn > TURN {
                (turn, i) = (u128::MAX, 0);
            }
            spent += drop_waiting(&mut runs, i);
        }
        let others = spent + runs.iter().map(work_of).sum::<u128>() - work_of(&runs[i]);
        let left = budget.work.saturating_sub(others);
        let last = runs.len() == 1 || left <= turn;
        let order = runs[i].0;
        let got = match &mut runs[i].1 {
            Some(live) => live.go(if last { left } else { turn }),
            none => {
                let own = Budget {
                    work: left,
                    ..budget
                };
                let mut counted = 0;
                let rivals = Order::rivals(orders, order);
                let begun =
                    rounds_among(ts, own, refinement(), order, &rivals, memory, &mut counted);
                *seen = counted.max(*seen);
                match begun {
                    Ok(Begun::Closed(mut r)) => {
                        r.work += others;
                        return Ok(*r);
                    }
                    Ok(Begun::Live(live)) => {
                        *none = Some(live);
                        // The rounds ask the same projections in any order, so the guard, which
                        // let this order through, lets the others through.
                        budget.cost = false;
                        let (own, rest) = (runs[i].1.as_ref(), &runs[..i]);
                        let same = |run: &Run| {
                            (run.1.as_ref().zip(own)).is_some_and(|(a, b)| a.lies_as(b))
                        };
                        if rest.iter().any(same) {
                            runs.remove(i);
                        }
                        // The order's turn is the pass's.
                        continue;
                    }
                    Err(e) => Err(e),
                }
            }
        };
        match got {
            Ok(()) => {
                let (_, live) = runs.swap_remove(i);
                // The other orders give back what they hold before the set is read.
                drop(runs);
                let mut r = live.expect("a pass begun").finish()?;
                r.work += others;
                return Ok(r);
            }
            Err(e) if e.at_work() && runs[i].1.is_some() => {
                if last {
                    let live = runs[i].1.as_ref().expect("a pass begun");
                    *seen = live.seen().max(*seen);
                    return Err(e);
                }
                i += 1;
            }
            Err(e @ (GaveUp::Nodes | GaveUp::Ids | GaveUp::Memory)) => {
                spent += work_of(&runs[i]);
                runs[i].1 = None;
                // An order the pool refused beside another may fit alone.
                if e == GaveUp::Memory && runs.iter().any(|run| run.1.is_some()) {
                    spent += drop_waiting(&mut runs, i);
                    continue;
                }
                why = e;
                runs.remove(i);
            }
            Err(e) => return Err(e),
        }
    }
    Err(why)
}

/// Drops the passes of `runs` but that of run `i`; the work they had done.
fn drop_waiting(runs: &mut [Run], i: usize) -> u128 {
    let waiting = runs.iter_mut().enumerate().filter(|&(j, _)| j != i);
    waiting
        .filter_map(|(_, run)| run.1.take())
        .map(|live| live.work())
        .sum()
}

/// The refinement `reach_seen` learns groups by.
pub(super) fn refinement() -> Refine {
    if forced_split() {
        Refine::Always
    } else {
        Refine::Asked(SPLIT_AT)
    }
}

/// Whether a `shadow` build splits every action into its groups per binding from the start,
/// so that the readers and the certificate of the cones at small bounds read the groups per
/// binding beside their twins: `RDRA_ISH_FORCE_SPLIT`. A release build never does.
fn forced_split() -> bool {
    cfg!(feature = "shadow") && std::env::var_os("RDRA_ISH_FORCE_SPLIT").is_some()
}

/// Whether a `shadow` build closes every set in one pass from the initial states
/// (`live.rs`), the cost guard's cones among them, so that the pass is held to its twins at
/// small bounds: `RDRA_ISH_FORCE_LIVE`. A release build never does.
fn forced_live() -> bool {
    cfg!(feature = "shadow") && std::env::var_os("RDRA_ISH_FORCE_LIVE").is_some()
}

/// `reach`, with `Group::of`'s groups split into groups per binding as `refine` says, the
/// cells in `order`, and no pool. The cells' order does not depend on `refine`.
#[cfg(test)]
pub(super) fn reach_with(
    ts: &TransitionSystem,
    budget: Budget,
    refine: Refine,
    order: Order,
) -> Result<Reached, GaveUp> {
    reach_refined(ts, budget, refine, order, None, &mut 0)
}

/// `reach_with`, charged to `memory`, with `seen` as `reach_seen` sets it.
#[cfg(test)]
pub(super) fn reach_refined(
    ts: &TransitionSystem,
    budget: Budget,
    refine: Refine,
    order: Order,
    memory: Option<&'static MemoryPool>,
    seen: &mut u128,
) -> Result<Reached, GaveUp> {
    reach_laid(ts, budget, refine, order.into(), memory, seen)
}

/// `reach_refined`, with the cells laid out as `lay` says.
#[cfg(any(test, feature = "shadow"))]
fn reach_laid(
    ts: &TransitionSystem,
    budget: Budget,
    refine: Refine,
    lay: Lay,
    memory: Option<&'static MemoryPool>,
    seen: &mut u128,
) -> Result<Reached, GaveUp> {
    match rounds(ts, budget, refine, lay, memory, seen)? {
        Begun::Closed(r) => Ok(*r),
        Begun::Live(mut live) => {
            live.go(budget.work)?;
            live.finish()
        }
    }
}

/// How the rounds of `rounds` ended.
enum Begun<'a> {
    /// A round found no new projection.
    Closed(Box<Reached>),
    /// The cost guard no longer applies: the pass that closes the set, not begun yet.
    Live(Box<Live<'a>>),
}

/// The set of `ts` round by round: each round projects the set onto every group's reads, asks
/// the projections it did not ask before and saturates the set under the relations built
/// again from every move learned. With `budget.live` the rounds end once the cost guard no
/// longer applies, and `Live` closes the set from theirs.
fn rounds<'a>(
    ts: &'a TransitionSystem,
    budget: Budget,
    refine: Refine,
    lay: Lay,
    memory: Option<&'static MemoryPool>,
    seen: &mut u128,
) -> Result<Begun<'a>, GaveUp> {
    rounds_racing(ts, budget, refine, lay, &[], None, memory, seen)
}

/// `rounds` in `order`, or in one of `rivals`: once the run's nodes pass `TRY_AT` it runs each
/// of them from the initial states, and the first that gets to the run's round within
/// 1/`TRY_SHARE` of its work goes on in its place. The rounds hold the same sets in any order,
/// so what the guard and the caller read of them does not change, and the choice is made on
/// counts alone, so it does not depend on the machine.
fn rounds_among<'a>(
    ts: &'a TransitionSystem,
    budget: Budget,
    refine: Refine,
    order: Order,
    rivals: &[Order],
    memory: Option<&'static MemoryPool>,
    seen: &mut u128,
) -> Result<Begun<'a>, GaveUp> {
    rounds_racing(ts, budget, refine, order.into(), rivals, None, memory, seen)
}

/// `rounds_among`, itself a try of an order where there is a `race`.
#[allow(clippy::too_many_arguments)]
fn rounds_racing<'a>(
    ts: &'a TransitionSystem,
    mut budget: Budget,
    refine: Refine,
    lay: Lay,
    rivals: &[Order],
    mut race: Option<Race>,
    memory: Option<&'static MemoryPool>,
    seen: &mut u128,
) -> Result<Begun<'a>, GaveUp> {
    // The work done in other orders, and the budget once a try has won its race.
    let mut lost = race.as_ref().map_or(0, |r| r.lost);
    let whole = budget.work;
    if let Some(race) = &race {
        budget.work = race.share.min(whole);
    }
    let mut try_at = TRY_AT;
    let meter = Meter::new(memory);
    let refused = |fits: bool| if fits { Ok(()) } else { Err(GaveUp::Memory) };
    // Why a diagram is `full`: the pool refused it, or the set's diagram made the nodes the
    // work budget leaves it (`Mdd::make_at_most`), or a diagram passed what its numbers name.
    let stopped = |past_made: bool| match (meter.over(), past_made) {
        (true, _) => GaveUp::Memory,
        (false, true) => GaveUp::Nodes,
        (false, false) => GaveUp::Ids,
    };
    let mut asked_slot = meter.slot(Part::Asked);
    let mut learned_slot = meter.slot(Part::Learned);
    let mut scratch = meter.slot(Part::Scratch);
    let w = ts.width;
    let (mut groups, supports): (Vec<Group>, Vec<Vec<usize>>) = Group::of(ts).into_iter().unzip();
    let order = lay.order;
    let layout = match order {
        Order::Searched => {
            let cells = lay.cells.expect("the cells a search laid out");
            Layout::ordered(ts, cells.to_vec())
        }
        Order::Actions => Layout::of(ts, &supports),
        Order::Rows => {
            let flat = Layout::of(ts, &supports);
            Layout::ordered(ts, by_rows(ts, &flat))
        }
        Order::Ways => {
            let flat = Layout::of(ts, &supports);
            let ways = way_reads(ts, &groups, &supports, &flat);
            let bytes = (ways.iter()).map(|s| vec::<usize>(s.capacity()) + vec::<Vec<usize>>(1));
            refused(scratch.set(bytes.sum()))?;
            Layout::ordered(ts, super::order::sift(flat.top_first, &ways))
        }
        Order::Bindings => {
            let fine = binding_supports(ts, &groups, &supports);
            let bytes = (fine.iter()).map(|s| vec::<usize>(s.capacity()) + vec::<Vec<usize>>(1));
            refused(scratch.set(bytes.sum()))?;
            Layout::of(ts, &fine)
        }
    };
    for g in &mut groups {
        layout.top_down(&mut g.reads);
    }
    // The split: each non-steady T action's group reads its own reads and asks the raw move
    // generator, as a `Step` group, which may split by binding (`split.rs`).
    let splits = (budget.split)
        .then(|| Split::of(ts, &layout.level_of))
        .flatten();
    if let Some(sp) = &splits {
        for g in &mut groups {
            if let Kind::Recanon(act) = g.kind {
                debug_assert!(sp.applies(act), "a recanon group's action is split");
                g.kind = Kind::Step(act);
                g.reads = own_reads(ts, act);
                layout.top_down(&mut g.reads);
            }
        }
    }
    let (mut refined, mut lifted) = (0, 0);
    if refine == Refine::Always {
        (groups, refined, lifted) = split_all(ts, groups, &layout);
    }
    // Per group, the projections past which `Refine::Asked` weighs splitting it.
    let mut weigh_at: Vec<u128> = (groups.iter())
        .map(|g| match (refine, &g.kind) {
            (Refine::Asked(from), Kind::Step(_)) => from,
            _ => u128::MAX,
        })
        .collect();
    let mut m = Mdd::new(layout.levels()).metered(Some(&meter), Part::Diagram);
    let inits = ts.initial_states();
    let in_domain = |s: &[u8]| s.iter().zip(&layout.dom).all(|(&v, &d)| usize::from(v) < d);
    if !inits.iter().all(|s| in_domain(&s.0)) {
        return Err(GaveUp::OutOfDomain);
    }
    let mut cur = initial_set(ts, &layout, &mut m);
    let mut learner = Learner::new(ts, &layout.dom, inits.first());
    let (mut rels, mut roots) = (Rels::new(), Vec::new());
    // The moves a split event's class part misses, of the last relations built (`split.rs`).
    let mut fails: Vec<u32> = Vec::new();
    let (mut calls, mut rounds) = (0usize, 0usize);
    let (mut recanon_calls, mut class_calls) = (0usize, 0usize);
    let mut relwork = 0u128;
    let mut fanout = Fanout::default();
    loop {
        // A diagram past its cap or its share of the work budget, or refused memory, holds a
        // wrong set (`Mdd::full`).
        if m.full {
            return Err(stopped(m.past_made));
        }
        rounds += 1;
        refused(scratch.set(m.walk_bytes::<(u32, Option<u128>)>()))?;
        let count = m.count(cur).ok_or(GaveUp::Count)?;
        *seen = count;
        if let Some(race) = race.take_if(|r| r.round == rounds) {
            debug_assert_eq!(
                race.count, count,
                "a round's set does not depend on the order"
            );
            *race.won = true;
            budget.work = whole;
        }
        if budget.live && (forced_live() || !budget.guards(count)) {
            drop((asked_slot, learned_slot, scratch));
            // The pass learns anew, one binding or way at a time: what the rounds asked is at
            // most what the guard let through.
            let groups = (groups.into_iter())
                .map(|g| Group {
                    asked: HashSet::default(),
                    ..g
                })
                .collect();
            let (groups, split, ways) = match refine {
                Refine::Never => (groups, 0, 0),
                _ => split_all(ts, groups, &layout),
            };
            let learner = Learner::new(ts, &layout.dom, inits.first());
            let before = Before {
                calls,
                recanon_calls,
                class_calls,
                rounds,
                relwork,
                refined: refined + split,
                lifted: lifted + ways,
                lost,
            };
            return Ok(Begun::Live(Box::new(Live::new(
                ts, layout, order, m, cur, learner, groups, splits, before,
            ))));
        }
        if m.made() >= try_at && !rivals.is_empty() {
            try_at = m.made().saturating_mul(TRY_AGAIN);
            let so_far = work(calls as u128, relwork, m.made(), 0);
            let share = so_far / TRY_SHARE;
            // A try asks every projection again, and holds less than the run does.
            let worth = share > work(calls as u128, relwork, 0, 0)
                && memory.is_none_or(|pool| pool.left() > meter.held());
            for &rival in rivals.iter().filter(|_| worth) {
                let mut won = false;
                let race = Race {
                    round: rounds,
                    count,
                    share,
                    lost: lost + so_far,
                    won: &mut won,
                };
                let own = Budget {
                    work: budget.work.saturating_sub(so_far),
                    ..budget
                };
                let mut counted = 0;
                let lay = rival.into();
                let got =
                    rounds_racing(ts, own, refine, lay, &[], Some(race), memory, &mut counted);
                if won {
                    *seen = counted.max(*seen);
                    return got;
                }
                lost += share;
                budget.work = budget.work.saturating_sub(share);
            }
        }
        let mut fresh = 0usize;
        let mut gi = 0;
        while gi < groups.len() {
            // What the projections asked of the other groups hold; this group's own table is
            // added as it grows. Recomputed per group: a split adds groups and drops one.
            let others = asked_bytes(&groups) - asked_bytes(std::slice::from_ref(&groups[gi]));
            refused(scratch.set(m.walk_bytes::<(u32, u32)>()))?;
            let (p, root) = projection(&m, cur, &groups[gi].reads, &layout.level_of);
            if p.full {
                return Err(stopped(false));
            }
            refused(scratch.set(p.walk_bytes::<(u32, Option<u128>)>()))?;
            let rows = p.count(root).ok_or(GaveUp::Count)?;
            if rows >= weigh_at[gi] {
                weigh_at[gi] = rows.saturating_mul(2);
                let Kind::Step(act) = groups[gi].kind else {
                    unreachable!("only a Step group is weighed")
                };
                if let Some((parts, ways)) = parts_of(ts, act, &layout) {
                    let level_of = &layout.level_of;
                    // The parts' projections are metered as the group's are; one the pool
                    // refused, or past what its numbers name, stops the engine.
                    let split = split(&m, cur, rows, &parts, level_of, &mut scratch);
                    if split.ok_or_else(|| stopped(false))? {
                        // The group's moves are learned again, one binding or way at a time.
                        learner.forget(gi);
                        let mut parts = parts.into_iter();
                        groups[gi] = parts.next().expect("an action has a binding");
                        weigh_at[gi] = u128::MAX;
                        for part in parts {
                            groups.push(part);
                            weigh_at.push(u128::MAX);
                        }
                        refined += 1;
                        lifted += ways;
                        // What the group learned and asked is gone: the slots shrink.
                        refused(learned_slot.set(learner.bytes()))?;
                        refused(asked_slot.set(asked_bytes(&groups)))?;
                        continue;
                    }
                }
            }
            let g = &mut groups[gi];
            // The set only grows, so every projection asked before is one of these.
            let new = rows - g.asked.len() as u128;
            let asking = (calls + fresh) as u128 + new;
            if count > budget.states {
                return Err(GaveUp::States);
            }
            budget.within(asking, relwork, m.made())?;
            if budget.guards(count) {
                let set = (&m, cur, count);
                let cells = (&layout.top_first[..], &learner.fills[0][..]);
                if fanout.stops(ts, set, cells, (asking, relwork), &mut scratch) {
                    return Err(GaveUp::Cost);
                }
            }
            refused(scratch.set(rows_bytes(rows, g.reads.len())))?;
            // A row the group asks moves into `asked`, which counts it from then on; one it
            // asked before is dropped.
            let mut taken = 0u128;
            for key in p.rows_of(root, rows) {
                taken += 1;
                if g.asked.contains(&key[..]) {
                    continue;
                }
                fresh += 1;
                match g.kind {
                    Kind::Step(_) | Kind::Bound(..) | Kind::Lifted(..) => {}
                    Kind::Recanon(_) => recanon_calls += 1,
                    Kind::Class => class_calls += 1,
                }
                learner.learn(gi, g, &key)?;
                g.asked.insert(key.into_boxed_slice());
                if fresh.is_multiple_of(CHECK_EVERY) {
                    scratch.set(rows_left(rows, taken, g.reads.len()));
                    refused(learned_slot.set(learner.bytes()))?;
                    refused(asked_slot.set(others + asked_bytes(std::slice::from_ref(g))))?;
                }
            }
            learner.grown.clear();
            scratch.set(0);
            drop(p);
            refused(learned_slot.set(learner.bytes()))?;
            refused(asked_slot.set(others + asked_bytes(std::slice::from_ref(g))))?;
            gi += 1;
        }
        calls += fresh;
        if fresh == 0 {
            break;
        }
        relwork += (learner.events.iter())
            .map(|e| (e.tuples.len() * (groups[e.group].reads.len() + e.written.len())) as u128)
            .sum::<u128>();
        budget.within(calls as u128, relwork, m.made())?;
        if budget.guards(count) {
            let set = (&m, cur, count);
            let cells = (&layout.top_first[..], &learner.fills[0][..]);
            if fanout.stops(ts, set, cells, (calls as u128, relwork), &mut scratch) {
                return Err(GaveUp::Cost);
            }
        }
        (rels, roots, fails) = {
            let round = Round {
                ts,
                layout: &layout,
                set: (&m, cur),
                learner: &learner,
                groups: &groups,
                split: splits.as_ref(),
            };
            let built = round.relations(&meter, &mut scratch)?;
            relwork += built.work;
            (built.rels, built.roots, built.fails)
        };
        scratch.set(0);
        // Saturation makes at most the nodes the work budget has left, so a round never passes
        // it: past them the diagram is `full`, and the next round gives up.
        let spent = work(calls as u128, relwork, 0, 0);
        let left = budget.work.checked_sub(spent).ok_or(GaveUp::Budget)? / 2;
        m.make_at_most(usize::try_from(left).unwrap_or(usize::MAX));
        cur = Sat::new(&rels, &roots, w, m.meter()).saturate(&mut m, cur);
        m.make_at_most(usize::MAX);
        // The round's set is the only one kept: the sets saturation made on the way go, with
        // the memo of `union`, which names them.
        let mut kept = [cur];
        m.collect(&mut kept);
        cur = kept[0];
    }
    drop(scratch);
    let learned = Learned {
        layout,
        order,
        m,
        cur,
        learner,
        groups,
        split: splits.is_some(),
        held: [asked_slot, learned_slot],
        built: Built {
            rels,
            roots,
            fails,
            work: 0,
        },
        pass: None,
    };
    let spent = Before {
        calls,
        recanon_calls,
        class_calls,
        rounds,
        relwork,
        refined,
        lifted,
        lost,
    };
    learned.reached(spent).map(|r| Begun::Closed(Box::new(r)))
}

/// The initial states of `ts` in `m`, a diagram laid out as `layout`.
fn initial_set(ts: &TransitionSystem, layout: &Layout, m: &mut Mdd) -> u32 {
    let mut rows: Vec<Vec<u8>> = (ts.initial_states().iter())
        .map(|s| layout.top_first.iter().map(|&c| s.0[c]).collect())
        .collect();
    rows.sort_unstable();
    m.of_rows(&rows.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

/// What the engine asked and built so far on the way to a set.
#[derive(Clone, Copy, Default)]
struct Before {
    calls: usize,
    recanon_calls: usize,
    class_calls: usize,
    rounds: usize,
    relwork: u128,
    refined: usize,
    lifted: usize,
    /// The work done in other orders (`rounds_among`).
    lost: u128,
}

/// A closed set, every projection of it asked, with the relations of what was learned.
struct Learned<'a> {
    layout: Layout,
    order: Order,
    m: Mdd,
    cur: u32,
    learner: Learner<'a>,
    groups: Vec<Group>,
    split: bool,
    held: [Slot; 2],
    built: Built,
    /// The steps of the pass that closed the set, and the projections it asked; `None` when
    /// the rounds did, whose groups hold them.
    pass: Option<(u128, Asks)>,
}

impl Learned<'_> {
    /// The set as the readers read it, unless a state of it takes a move the class part misses:
    /// its class is not in the reduction's tables, as the unsplit learner's `recanon` would
    /// find.
    fn reached(self, spent: Before) -> Result<Reached, GaveUp> {
        let Learned {
            layout,
            order,
            m,
            cur,
            learner,
            mut groups,
            split,
            held,
            built,
            pass,
        } = self;
        let live = pass.is_some();
        let (steps, asked) = pass.unwrap_or_else(|| {
            let rows = (groups.iter_mut()).map(|g| std::mem::take(&mut g.asked));
            (0, Asks::Rows(rows.collect()))
        });
        let Built {
            rels, roots, fails, ..
        } = built;
        if (fails.iter()).any(|&f| !super::certify::image_empty(&m, &rels, cur, f)) {
            return Err(GaveUp::Class);
        }
        let mut scratch = held[0].meter().slot(Part::Scratch);
        if !scratch.set(m.walk_bytes::<(u32, Option<u128>)>()) {
            return Err(GaveUp::Memory);
        }
        let count = m.count(cur).ok_or(GaveUp::Count)?;
        drop(scratch);
        let [fill, _] = learner.fills;
        Ok(Reached {
            count,
            work: work(spent.calls as u128, spent.relwork, m.made(), steps) + spent.lost,
            nodes: m.made(),
            peak: m.peak(),
            mdd: m,
            root: cur,
            top_first: layout.top_first,
            level_of: layout.level_of,
            asked,
            groups: (groups.into_iter())
                .map(|g| (g.kind.act(), g.reads))
                .collect(),
            events: learner.events,
            rels,
            roots,
            loops: learner.loops,
            fill,
            calls: spent.calls,
            recanon_calls: spent.recanon_calls,
            class_calls: spent.class_calls,
            rounds: spent.rounds,
            relwork: spent.relwork,
            held,
            refined: spent.refined,
            lifted: spent.lifted,
            order,
            split,
            live,
        })
    }
}

/// What the relations of a set are built from.
struct Round<'c, 'a> {
    ts: &'a TransitionSystem,
    layout: &'c Layout,
    /// The diagram and the set.
    set: (&'c Mdd, u32),
    learner: &'c Learner<'a>,
    groups: &'c [Group],
    split: Option<&'c Split>,
}

/// The relations of every event learned.
struct Built {
    rels: Rels,
    /// Per event, its relation.
    roots: Vec<u32>,
    /// The moves a split event's class part misses (`split.rs`).
    fails: Vec<u32>,
    /// The cells of the class relations built.
    work: u128,
}

impl Round<'_, '_> {
    /// The relations, each built whole from what its event holds. `scratch` is the slot of the
    /// tuples on the way.
    fn relations(&self, meter: &Arc<Meter>, scratch: &mut Slot) -> Result<Built, GaveUp> {
        let refused = |fits: bool| if fits { Ok(()) } else { Err(GaveUp::Memory) };
        let (events, groups, level_of) = (&self.learner.events, self.groups, &self.layout.level_of);
        let mut rels = Rels::metered(Some(meter));
        let mut roots = Vec::with_capacity(events.len());
        for e in events {
            let reads = &groups[e.group].reads;
            // The tuples `relation` sorts, one pair per support cell.
            let support = reads.len() + e.written.len();
            let tuple = size_of::<Vec<(Option<u8>, u8)>>() as u64 + boxed(2 * support);
            refused(scratch.set(e.tuples.len() as u64 * tuple))?;
            roots.push(relation(&mut rels, e, reads, level_of));
            refused(rels.report())?;
        }
        let (mut fails, mut work) = (Vec::new(), 0);
        if let Some(sp) = self.split {
            let split_event =
                |e: &Event| (groups[e.group].kind.act()).is_some_and(|a| sp.applies(a));
            let [a, b] = &self.learner.fills;
            let composed = compose(
                self.ts,
                sp,
                self.set.0,
                self.set.1,
                level_of,
                &mut rels,
                events,
                &split_event,
                &roots,
                [a, b],
                scratch,
            )?;
            refused(rels.report())?;
            (roots, fails, work) = (composed.roots, composed.fails, composed.work);
        }
        Ok(Built {
            rels,
            roots,
            fails,
            work,
        })
    }
}

/// The cells of `act`'s `Plan::reads`, ascending.
fn own_reads(ts: &TransitionSystem, act: ActId) -> Vec<usize> {
    let plan = &ts.plans()[act.index()];
    let mut reads: Vec<usize> = (plan.reads.iter())
        .flat_map(|&(at, len)| at..at + len)
        .collect();
    reads.sort_unstable();
    reads.dedup();
    reads
}

/// The set `root` of `m` projected onto `cells` (by descending level), in a diagram of its own;
/// `level_of` gives each cell's level.
pub(super) fn projection(m: &Mdd, root: u32, cells: &[usize], level_of: &[usize]) -> (Mdd, u32) {
    let mut at = vec![None; m.levels()];
    for (i, &c) in cells.iter().enumerate() {
        at[level_of[c]] = Some(cells.len() - 1 - i);
    }
    let dom = (0..cells.len())
        .map(|l| m.dom(level_of[cells[cells.len() - 1 - l]]))
        .collect();
    let mut p = Mdd::new(dom).metered(m.meter(), Part::Projection);
    let r = m.project(root, &mut p, &at);
    (p, r)
}

/// The relation of event `e`, over the cells its group reads and the cells it writes;
/// `level_of` gives each cell's level.
pub(super) fn relation(rels: &mut Rels, e: &Event, reads: &[usize], level_of: &[usize]) -> u32 {
    relation_of(rels, e, 0, reads, level_of)
}

/// `relation` of the tuples of `e` from the `from`th on.
fn relation_of(
    rels: &mut Rels,
    e: &Event,
    from: usize,
    reads: &[usize],
    level_of: &[usize],
) -> u32 {
    let mut support: Vec<usize> = reads.to_vec();
    support.extend(e.written.iter().filter(|c| !reads.contains(c)));
    support.sort_by_key(|&c| std::cmp::Reverse(level_of[c]));
    let levels: Vec<usize> = support.iter().map(|&c| level_of[c]).collect();
    let mut tuples: Vec<Vec<(Option<u8>, u8)>> = (e.tuples[from..].iter())
        .map(|(key, values)| {
            (support.iter())
                .map(|c| {
                    let y = e.written.iter().position(|x| x == c).map(|i| values[i]);
                    match reads.iter().position(|x| x == c) {
                        Some(i) => (Some(key[i]), y.unwrap_or(key[i])),
                        None => (None, y.expect("a support cell is read or written")),
                    }
                })
                .collect()
        })
        .collect();
    tuples.sort_unstable();
    tuples.dedup();
    rels.build(&tuples, &levels)
}

/// What the engine learned of the move generator.
struct Learner<'a> {
    ts: &'a TransitionSystem,
    /// The two fills of the cells outside a projection.
    fills: [Vec<u8>; 2],
    scratch: State,
    dom: Vec<usize>,
    events: Vec<Event>,
    /// Per (group, binding, written cells), its index in `events`, which keeps the order the
    /// events were first learned in.
    event_of: FastMap<EventKey, usize>,
    /// The moves that write nothing: per group, binding and projection.
    loops: Vec<(usize, Bytes, Bytes)>,
    /// The bytes held by what `events`, `event_of` and `loops` point to, added as each is
    /// pushed and counted again when a group is forgotten (`forget`), so the sum stays exact.
    heap: u64,
    /// The events that gained a tuple, each once a tuple, since `live.rs` last emptied it.
    grown: Vec<usize>,
}

impl<'a> Learner<'a> {
    /// A learner of `ts`, whose cells have `dom` values, that learned nothing; `first` is an
    /// initial state.
    fn new(ts: &'a TransitionSystem, dom: &[usize], first: Option<&State>) -> Learner<'a> {
        let w = ts.width;
        let fills = match first {
            Some(first) => {
                let a = first.0.to_vec();
                let b = (0..w)
                    .map(|c| id8((usize::from(a[c]) + 1) % dom[c]))
                    .collect();
                [a, b]
            }
            None => [vec![0; w], vec![0; w]],
        };
        Learner {
            ts,
            fills,
            scratch: State(vec![0u8; w].into_boxed_slice()),
            dom: dom.to_vec(),
            events: Vec::new(),
            event_of: HashMap::default(),
            loops: Vec::new(),
            heap: 0,
            grown: Vec::new(),
        }
    }

    /// The bytes what the engine learned holds.
    fn bytes(&self) -> u64 {
        self.heap
            + vec::<Event>(self.events.capacity())
            + table::<(EventKey, usize)>(self.event_of.capacity())
            + vec::<(usize, Bytes, Bytes)>(self.loops.capacity())
    }

    /// Drops what was learned of group `gi`, whose group per binding takes its place.
    fn forget(&mut self, gi: usize) {
        self.retain(|g, _| g != gi);
    }

    /// The group and the projection of every move.
    #[cfg(any(test, feature = "shadow"))]
    fn keys(&self) -> Vec<(usize, Bytes)> {
        let moves = (self.events.iter())
            .flat_map(|e| e.tuples.iter().map(|(key, _)| (e.group, key.clone())));
        let loops = self.loops.iter().map(|(g, _, key)| (*g, key.clone()));
        moves.chain(loops).collect()
    }

    /// Drops every move but those `keep` holds for, by the group and the projection it is of.
    fn retain(&mut self, keep: impl Fn(usize, &[u8]) -> bool) {
        for e in &mut self.events {
            e.tuples.retain(|(key, _)| keep(e.group, key));
        }
        self.events.retain(|e| !e.tuples.is_empty());
        self.loops.retain(|(g, _, key)| keep(*g, key));
        self.event_of = (self.events.iter().enumerate())
            .map(|(i, e)| ((e.group, e.params.clone(), e.written.clone()), i))
            .collect();
        // What is left holds what `learn` added for it, counted again from the parts.
        let events: u64 = (self.events.iter())
            .map(|e| {
                2 * (boxed(e.params.len()) + vec::<usize>(e.written.len()))
                    + vec::<(Bytes, Bytes)>(e.tuples.capacity())
                    + (e.tuples.iter())
                        .map(|(k, v)| boxed(k.len()) + boxed(v.len()))
                        .sum::<u64>()
            })
            .sum();
        let loops: u64 = (self.loops.iter())
            .map(|(_, params, key)| boxed(params.len()) + boxed(key.len()))
            .sum();
        self.heap = events + loops;
    }

    /// Asks the move generator for the moves of group `g` (the `gi`th) from projection `key`.
    fn learn(&mut self, gi: usize, g: &Group, key: &[u8]) -> Result<(), GaveUp> {
        let mut outs: [Vec<Move>; 2] = [Vec::new(), Vec::new()];
        for (fill, out) in self.fills.iter().zip(&mut outs) {
            let mut bytes = fill.clone();
            for (&c, &v) in g.reads.iter().zip(key) {
                bytes[c] = v;
            }
            let s = StateSlice::new(&bytes);
            moves(self.ts, &g.kind, s, &mut self.scratch, out)?;
        }
        let [a, b] = &outs;
        if a.len() != b.len() || a.iter().zip(b).any(|(x, y)| x.0 != y.0) {
            return Err(GaveUp::Inexact);
        }
        let [fill_a, fill_b] = &self.fills;
        let mut read_at = vec![None; fill_a.len()];
        for (i, &c) in g.reads.iter().enumerate() {
            read_at[c] = Some(i);
        }
        for ((params, next_a), (_, next_b)) in a.iter().zip(b) {
            let (mut written, mut values) = (Vec::new(), Vec::new());
            for c in 0..next_a.len() {
                let (x, y) = (next_a[c], next_b[c]);
                let writes = match read_at[c] {
                    Some(i) if x == y => x != key[i],
                    Some(_) => return Err(GaveUp::Inexact),
                    // Left as it was: each fill's value. A cell of one value has one fill.
                    None if x == fill_a[c] && y == fill_b[c] => false,
                    None if x == y => true,
                    None => return Err(GaveUp::Inexact),
                };
                if writes {
                    if usize::from(x) >= self.dom[c] {
                        return Err(GaveUp::OutOfDomain);
                    }
                    written.push(c);
                    values.push(x);
                }
            }
            if written.is_empty() {
                self.heap += boxed(params.len()) + boxed(key.len());
                self.loops.push((gi, params.clone(), key.into()));
                continue;
            }
            let heap = &mut self.heap;
            let at = *(self.event_of)
                .entry((gi, params.clone(), written.clone()))
                .or_insert_with(|| {
                    // The binding and the cells written, in the event and in its key.
                    *heap += 2 * (boxed(params.len()) + vec::<usize>(written.len()));
                    self.events.push(Event {
                        group: gi,
                        params: params.clone(),
                        written,
                        tuples: Vec::new(),
                    });
                    self.events.len() - 1
                });
            self.grown.push(at);
            let tuples = &mut self.events[at].tuples;
            let cap = tuples.capacity();
            tuples.push((key.into(), values.into()));
            self.heap += vec::<(Bytes, Bytes)>(tuples.capacity() - cap)
                + boxed(key.len())
                + boxed(tuples[tuples.len() - 1].1.len());
        }
        Ok(())
    }
}

/// The moves of a group of kind `kind` from `s`, as the reduced move function makes them
/// (`moves_of_into`), into `out`: each with its binding (for a class move, its action's index
/// and then its params) and its successor. A `Bound` group's are its action's at its binding
/// alone (`each_bound_move`).
fn moves(
    ts: &TransitionSystem,
    kind: &Kind,
    s: &StateSlice,
    scratch: &mut State,
    out: &mut Vec<Move>,
) -> Result<(), GaveUp> {
    let reduction = || ts.reduction().expect("a reduced system's group");
    match kind {
        Kind::Step(act) => ts.each_raw_move(
            s,
            |a| a != *act,
            scratch,
            None,
            |_, params, next| out.push((params.into(), next.0.clone())),
        ),
        Kind::Lifted(act, binding, way) => ts.each_lifted_move(
            *act,
            binding,
            &|g, s, next| way.holds(ts, binding, g, s, next),
            s,
            scratch,
            |params, next| out.push((params.into(), next.0.clone())),
        ),
        Kind::Bound(act, binding) => {
            ts.each_bound_move(*act, binding, s, scratch, |params, next| {
                out.push((params.into(), next.0.clone()))
            })
        }
        Kind::Recanon(act) => {
            let r = reduction();
            let before = r.input_bytes(ts, s);
            let class = r.class(ts, s);
            let mut lost = false;
            ts.each_raw_move(
                s,
                |a| a != *act,
                scratch,
                None,
                |_, params, next| {
                    let after = r.input_bytes(ts, next);
                    if after != before {
                        match class.and_then(|c| r.recanon(c, &before, &after)) {
                            Some(to) => r.write(next, r.rep(to)),
                            None => lost = true,
                        }
                    }
                    out.push((params.into(), next.0.clone()));
                },
            );
            if lost {
                return Err(GaveUp::Class);
            }
        }
        Kind::Class => {
            let r = reduction();
            let class = r.class(ts, s).ok_or(GaveUp::Class)?;
            for (act, params, to) in &r.class_moves()[class as usize] {
                let mut next = s.to_owned();
                r.write(&mut next, r.rep(*to));
                let mut tag = u32::try_from(act.index())
                    .expect("an action index fits u32")
                    .to_le_bytes()
                    .to_vec();
                tag.extend_from_slice(params);
                out.push((tag.into(), next.0));
            }
        }
    }
    Ok(())
}
