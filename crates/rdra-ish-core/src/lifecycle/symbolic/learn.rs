//! The reachable set of a plain system, its relations learned on the fly from the move
//! generator (Blom, van de Pol and Weber, CAV 2010), as LTSmin's symbolic back-end learns them
//! through PINS.
//!
//! Each action is a group that reads the cells of `Plan::reads`, the step cache's key. In each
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
//! mean the step read a cell outside `Plan::reads`, and the engine gives up.

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasherDefault;

use crate::fasthash::{FastHasher, FastMap};
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::narrow::id8;
use crate::lifecycle::types::ActId;
use crate::lifecycle::TransitionSystem;

use super::mdd::Mdd;
use super::order::force;
use super::saturate::{Rels, Sat};

/// Why the engine gave up on a system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GaveUp {
    /// The projections to ask passed the call budget.
    Budget,
    /// A step's moves depended on a cell outside its action's `Plan::reads`.
    Inexact,
    /// A state held a value outside its cell's domain.
    OutOfDomain,
    /// The diagram passed `NODE_CAP` nodes.
    Nodes,
    /// The count passed `u128::MAX`.
    Count,
}

/// The reachable set of a system, as an MDD, and what the engine learned of its moves, which
/// the readers read (`read.rs`, `deadlock.rs`).
pub(super) struct Reached {
    pub(super) mdd: Mdd,
    pub(super) root: u32,
    /// The cells, top level first.
    #[cfg_attr(not(any(test, feature = "shadow")), allow(dead_code))]
    pub(super) top_first: Vec<usize>,
    /// Per cell, its level.
    pub(super) level_of: Vec<usize>,
    /// Per action, the cells it reads, by descending level.
    pub(super) groups: Vec<(ActId, Vec<usize>)>,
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
    pub(super) rounds: usize,
    /// The nodes the diagram made.
    pub(super) nodes: usize,
}

impl Reached {
    /// Whether the set holds `state`.
    #[cfg(any(test, feature = "shadow"))]
    pub(super) fn contains(&self, state: &[u8]) -> bool {
        let row: Vec<u8> = self.top_first.iter().map(|&c| state[c]).collect();
        self.mdd.contains(self.root, &row)
    }
}

type FastSet<T> = HashSet<T, BuildHasherDefault<FastHasher>>;

pub(super) type Bytes = Box<[u8]>;
/// A move from a filled projection: its binding and its successor.
type Move = (Bytes, Bytes);
/// An event's key: its group, its binding, and the cells it writes.
type EventKey = (usize, Bytes, Vec<usize>);

/// One action's group: the cells it reads, by descending level, and the projections asked.
struct Group {
    act: ActId,
    reads: Vec<usize>,
    asked: FastSet<Box<[u8]>>,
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

impl Layout {
    fn of(ts: &TransitionSystem, groups: &[Group]) -> Layout {
        let w = ts.width;
        let mut dom = vec![1usize; w];
        for v in ts.var_ids() {
            let decl = ts.var(v);
            let size = decl.domain.size(ts).max(1);
            let at = ts.offset(v);
            dom[at..at + ts.slots_of(&decl.kind)].fill(size);
        }
        let plans = ts.plans();
        let supports: Vec<Vec<usize>> = (groups.iter())
            .map(|g| {
                let writes = plans[g.act.index()].writes.iter().enumerate();
                let mut s = g.reads.clone();
                s.extend(writes.filter(|(_, w)| **w).map(|(c, _)| c));
                s.sort_unstable();
                s.dedup();
                s
            })
            .collect();
        let top_first = force(w, &supports);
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

/// The reachable set of `ts`, a plain system, or why the engine gave up: past `budget`
/// projections asked of the move generator, among others.
pub(super) fn reach(ts: &TransitionSystem, budget: usize) -> Result<Reached, GaveUp> {
    debug_assert!(ts.reduction().is_none(), "the engine learns plain systems");
    let w = ts.width;
    let mut groups: Vec<Group> = (ts.action_ids())
        .zip(ts.plans())
        .map(|(act, plan)| Group {
            act,
            reads: plan
                .reads
                .iter()
                .flat_map(|&(at, len)| at..at + len)
                .collect(),
            asked: HashSet::default(),
        })
        .collect();
    let layout = Layout::of(ts, &groups);
    for g in &mut groups {
        layout.top_down(&mut g.reads);
    }
    let mut m = Mdd::new(layout.levels());
    let inits = ts.initial_states();
    let in_domain = |s: &[u8]| s.iter().zip(&layout.dom).all(|(&v, &d)| usize::from(v) < d);
    if !inits.iter().all(|s| in_domain(&s.0)) {
        return Err(GaveUp::OutOfDomain);
    }
    let mut rows: Vec<Vec<u8>> = (inits.iter())
        .map(|s| layout.top_first.iter().map(|&c| s.0[c]).collect())
        .collect();
    rows.sort_unstable();
    let mut cur = m.of_rows(&rows.iter().map(Vec::as_slice).collect::<Vec<_>>());
    let mut learner = Learner {
        ts,
        fills: match inits.first() {
            Some(first) => {
                let a = first.0.to_vec();
                let b = (0..w)
                    .map(|c| id8((usize::from(a[c]) + 1) % layout.dom[c]))
                    .collect();
                [a, b]
            }
            None => [vec![0; w], vec![0; w]],
        },
        scratch: State(vec![0u8; w].into_boxed_slice()),
        dom: &layout.dom,
        events: Vec::new(),
        event_of: HashMap::default(),
        loops: Vec::new(),
    };
    let (mut rels, mut roots) = (Rels::new(), Vec::new());
    let (mut calls, mut rounds) = (0usize, 0usize);
    loop {
        // A diagram past its cap holds a wrong set (`Mdd::full`).
        if m.full {
            return Err(GaveUp::Nodes);
        }
        rounds += 1;
        let mut fresh = 0usize;
        for (gi, g) in groups.iter_mut().enumerate() {
            let (p, root) = projection(&m, cur, &g.reads, &layout);
            if p.full {
                return Err(GaveUp::Nodes);
            }
            // The set only grows, so every projection asked before is one of these.
            let new = p.count(root).ok_or(GaveUp::Count)? - g.asked.len() as u128;
            if (calls + fresh) as u128 + new > budget as u128 {
                return Err(GaveUp::Budget);
            }
            for key in p.rows(root) {
                if g.asked.contains(&key[..]) {
                    continue;
                }
                fresh += 1;
                learner.learn(gi, g, &key)?;
                g.asked.insert(key.into_boxed_slice());
            }
        }
        calls += fresh;
        if fresh == 0 {
            break;
        }
        rels = Rels::new();
        roots = (learner.events.iter())
            .map(|e| relation(&mut rels, e, &groups[e.group].reads, &layout))
            .collect();
        m.forget();
        cur = Sat::new(&rels, &roots, w).saturate(&mut m, cur);
    }
    let fill = learner.fills[0].clone();
    Ok(Reached {
        count: m.count(cur).ok_or(GaveUp::Count)?,
        nodes: m.made(),
        mdd: m,
        root: cur,
        top_first: layout.top_first,
        level_of: layout.level_of,
        groups: groups.into_iter().map(|g| (g.act, g.reads)).collect(),
        events: learner.events,
        rels,
        roots,
        loops: learner.loops,
        fill,
        calls,
        rounds,
    })
}

/// The set `root` of `m` projected onto `cells` (by descending level), in a diagram of its own.
fn projection(m: &Mdd, root: u32, cells: &[usize], layout: &Layout) -> (Mdd, u32) {
    let mut at = vec![None; m.levels()];
    for (i, &c) in cells.iter().enumerate() {
        at[layout.level_of[c]] = Some(cells.len() - 1 - i);
    }
    let dom = (0..cells.len())
        .map(|l| layout.dom[cells[cells.len() - 1 - l]])
        .collect();
    let mut p = Mdd::new(dom);
    let r = m.project(root, &mut p, &at);
    (p, r)
}

/// The relation of event `e`, over the cells its group reads and the cells it writes.
fn relation(rels: &mut Rels, e: &Event, reads: &[usize], layout: &Layout) -> u32 {
    let mut support: Vec<usize> = reads.to_vec();
    support.extend(e.written.iter().filter(|c| !reads.contains(c)));
    layout.top_down(&mut support);
    let levels: Vec<usize> = support.iter().map(|&c| layout.level_of[c]).collect();
    let mut tuples: Vec<Vec<(Option<u8>, u8)>> = (e.tuples.iter())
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
    dom: &'a [usize],
    events: Vec<Event>,
    /// Per (group, binding, written cells), its index in `events`, which keeps the order the
    /// events were first learned in.
    event_of: FastMap<EventKey, usize>,
    /// The moves that write nothing: per group, binding and projection.
    loops: Vec<(usize, Bytes, Bytes)>,
}

impl Learner<'_> {
    /// Asks the move generator for the moves of group `g` (the `gi`th) from projection `key`.
    fn learn(&mut self, gi: usize, g: &Group, key: &[u8]) -> Result<(), GaveUp> {
        let mut outs: [Vec<Move>; 2] = [Vec::new(), Vec::new()];
        for (fill, out) in self.fills.iter().zip(&mut outs) {
            let mut bytes = fill.clone();
            for (&c, &v) in g.reads.iter().zip(key) {
                bytes[c] = v;
            }
            let act = g.act;
            (self.ts).each_raw_move(
                StateSlice::new(&bytes),
                |a| a != act,
                &mut self.scratch,
                None,
                |_, params, next| out.push((params.into(), next.0.clone())),
            );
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
                self.loops.push((gi, params.clone(), key.into()));
                continue;
            }
            let at = *(self.event_of)
                .entry((gi, params.clone(), written.clone()))
                .or_insert_with(|| {
                    self.events.push(Event {
                        group: gi,
                        params: params.clone(),
                        written,
                        tuples: Vec::new(),
                    });
                    self.events.len() - 1
                });
            self.events[at].tuples.push((key.into(), values.into()));
        }
        Ok(())
    }
}
