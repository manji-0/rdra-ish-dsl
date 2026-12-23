//! The quotient of the extended sub-lifecycle: stuttering partition refinement.
use crate::lifecycle::narrow::id32;
use crate::lifecycle::offsets::Offsets;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use super::basis::Basis;
use super::cache::QuotientCache;
use super::extended::Extended;
use super::*;
use crate::fasthash::{FastMap, FastSet};
use crate::lifecycle::cone::VarSet;
use crate::lifecycle::explore::{Adjacency, Caps, Checks, ComponentRun, OrbitRun};
use crate::lifecycle::types::{ActId, Domain, EntId, VarId};
use crate::lifecycle::{StateDiag, TransitionSystem};
use crate::memory::Watched;

mod certificate;
#[cfg(test)]
pub(crate) mod dump;
pub(super) mod reference;
mod symbolic;
pub(super) use symbolic::key_cells;
#[cfg(any(test, feature = "shadow"))]
mod up_to_h;

/// What the quotient of an observed S comes to (`Classes::of`).
#[derive(Clone, PartialEq)]
pub(super) enum Classified {
    /// A run stopped at a cap or a limit, or the quotient is the identity on an S that no
    /// inner reduction shrank (#101): it reduces nothing.
    Nothing,
    /// As `Nothing`, for want of work: the symbolic engine stopped at its work budget on S, and
    /// no explicit run of S ended.
    OverWork,
    /// More classes than the tables of any cone it would reduce may print for TLC
    /// (`TLA_CELL_BUDGET`): a cone prints at least one cell per class and observed var.
    TooLarge,
    /// The run's classes, or the reduction the run of S was made with, failed a check of
    /// `hypotheses.rs`: a tool bug, and no cone takes the quotient.
    Untrusted,
    Classes(Arc<Classes>),
}

/// How the runs of one `Classes::of` ended, for `QuotientCache`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ended {
    /// No cap and no limit stopped a run.
    Clean,
    /// The run of S stopped at the memory limit, refused a request past the room of the pool
    /// it charged, after a nested reduction that no cap or limit stopped. In a pool of no
    /// more room, with room for every request the runs were granted, the runs go the same way
    /// and stop at the same request (`QuotientCache`).
    Declined,
    /// Another stop: a state or pattern cap, a deadline, a crowded pool, or a nested run that
    /// stopped.
    Stopped,
}

impl Ended {
    /// What `Classes::of` reports as its flag: whether no cap and no limit stopped a run.
    pub(super) fn is_clean(self) -> bool {
        self == Ended::Clean
    }

    /// How a computation ended whose run of S did not complete. `nested` says whether the
    /// nested reduction was clean, `seen` is what the run met, and `run` the run.
    fn stopped(nested: bool, seen: Watched, run: &ComponentRun) -> Ended {
        let memory = run
            .diags
            .iter()
            .any(|d| matches!(d.diag, StateDiag::MemoryCapReached { .. }));
        // A refusal within the pool's room is a crowded one: what others held decided it.
        match nested && memory && !seen.crowded {
            true => Ended::Declined,
            false => Ended::Stopped,
        }
    }
}

/// Why `Quotient::of` gives no quotient.
pub(super) enum NoQuotient {
    Nothing,
    /// `Classified::OverWork`.
    OverWork,
    /// `Classified::TooLarge`.
    TooLarge,
    /// `Classified::Untrusted`.
    Untrusted,
}

/// The classes of S, with the initial states' and the moves' classes, in the cone's ids.
pub(super) struct Quotient {
    pub(super) classes: Arc<Classes>,
    /// Per class, its moves with the cone's action and params.
    pub(super) moves: Vec<Vec<ClassMove>>,
}

/// What a quotient holds that does not depend on the cone it reduces: the classes, and each
/// class move with the extended sub-lifecycle's action and params. It is a function of the
/// extended sub-lifecycle, its `obs`, inputs and rises, and the caps, so cones whose
/// extended sub-lifecycles are equal share it (`QuotientCache`).
pub(super) struct Classes {
    pub(super) reps: Vec<Box<[u8]>>,
    pub(super) class_of: FastMap<Box<[u8]>, u32>,
    pub(super) init: HashMap<Box<[u8]>, u32>,
    /// Per class, its moves in the extended sub-lifecycle's ids, each `(class, action,
    /// params, class)` once, in the order the run's edges first show it.
    pub(super) moves: Vec<Vec<ClassMove>>,
    pub(super) rises: BTreeMap<(u32, Box<[u8]>), u32>,
    pub(super) inner: Option<Arc<Reduction>>,
    pub(super) states: usize,
    /// Per class, whether it can loop inside itself (`can_loop`).
    pub(super) loops: Vec<bool>,
    pub(super) divergence: Divergence,
    /// The run of S was up to `H` (#212 phase 2): the representatives are stored forms, and
    /// a lift runs S up to `H` again to find its path.
    pub(super) up_to_h: bool,
    /// What a lift reads the class of a state from, when that is cheaper than a new run.
    pub(super) basis: Option<Arc<Basis>>,
}

impl PartialEq for Classes {
    /// `basis` is left out: it is the same classes in another form.
    fn eq(&self, other: &Self) -> bool {
        let Classes {
            reps,
            class_of,
            init,
            moves,
            rises,
            inner,
            states,
            loops,
            divergence,
            up_to_h,
            basis: _,
        } = self;
        *reps == other.reps
            && *class_of == other.class_of
            && *init == other.init
            && *moves == other.moves
            && *rises == other.rises
            && *inner == other.inner
            && *states == other.states
            && *loops == other.loops
            && *divergence == other.divergence
            && *up_to_h == other.up_to_h
    }
}

/// What the divergence marks of one reduction say, for measurement: how many classes can
/// loop inside themselves and, when a `perf` build has `RDRA_ISH_DIVERGENCE_STATS` set
/// (`crate::perf::stats`), how many hold states that can and states that cannot, and the
/// classes a partition that tells the two apart would have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Divergence {
    pub classes: usize,
    pub looping: usize,
    pub mixed: usize,
    pub sensitive: Option<usize>,
}

/// The partition of a run of the extended sub-lifecycle: the coarsest one that refines
/// `initial` (the states' `obs` and inputs), is divergence-blind stuttering stable under the
/// silent edges, and is strongly stable under the rise edges: two states of a block reach the
/// same blocks by a rise. The blocks refine the inputs, so the block a rise enters names the
/// inputs it set, and the second condition says that two equivalent states stay equivalent
/// under every rise. Returns each state's block.
pub(super) fn quotient_blocks(
    n: usize,
    silent: &[(u32, u32)],
    rises: &[(u32, u32)],
    initial: &[u32],
) -> Vec<u32> {
    let graph = Stutter::new(n, silent, rises);
    let mut labels: Vec<u32> = initial.to_vec();
    loop {
        // With no silent cycle inside a block, the rises split blocks in the same passes as
        // the silent edges.
        let Some(inert) = Inert::of(&graph, &labels) else {
            #[cfg(test)]
            took(0);
            let mut refiner = Refiner::new(&graph, labels);
            refiner.run();
            return refiner.block;
        };
        // The contracted graph's rises are not each node's states': the silent edges refine
        // first, and the rises then split blocks of the stable partition, by the set of
        // blocks each state enters by one, until they split none.
        let by_source = Adj::new(n, rises);
        let mut refiner = Refiner::new(&inert.graph, inert.labels(&labels));
        refiner.run();
        loop {
            let block = inert.expand(&refiner.block);
            let Some(refined) = split_by_rises(n, &by_source, &block) else {
                return block;
            };
            // Unless a split cuts a contracted cycle, whose states then are no longer one
            // node, the refinement goes on from the stable partition, the parts splitters.
            match inert.node_labels(&refined) {
                Some(finer) => {
                    #[cfg(test)]
                    took(1);
                    refiner.split_by(&finer)
                }
                None => {
                    #[cfg(test)]
                    took(2);
                    labels = refined;
                    break;
                }
            }
            refiner.run();
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How often `quotient_blocks` took each of its routes on this thread, for the tests: no
    /// silent cycle inside a block, a rise split that left every contracted cycle whole, and
    /// one that cut one.
    static ROUTES: std::cell::Cell<[usize; 3]> = const { std::cell::Cell::new([0; 3]) };
}

#[cfg(test)]
fn took(route: usize) {
    ROUTES.with(|r| {
        let mut routes = r.get();
        routes[route] += 1;
        r.set(routes);
    });
}

/// `block` split by the set of blocks each state enters by one of `rises` (by source), or
/// `None` when that splits no block. Each state's new block is numbered as it first shows.
fn split_by_rises(n: usize, rises: &Adj, block: &[u32]) -> Option<Vec<u32>> {
    // Each state's signature: the blocks its rises enter, ascending, end to end.
    let mut signatures: Vec<u32> = Vec::with_capacity(rises.list.len());
    let mut ends: Vec<usize> = Vec::with_capacity(n);
    for x in 0..id32(n) {
        let start = signatures.len();
        signatures.extend(rises.of(x).iter().map(|y| block[*y as usize]));
        signatures[start..].sort_unstable();
        let mut kept = start;
        for k in start..signatures.len() {
            if k == start || signatures[k] != signatures[kept - 1] {
                signatures[kept] = signatures[k];
                kept += 1;
            }
        }
        signatures.truncate(kept);
        ends.push(kept);
    }
    let mut index: FastMap<(u32, &[u32]), u32> = FastMap::default();
    let refined: Vec<u32> = (0..n)
        .map(|i| {
            let from = i.checked_sub(1).map_or(0, |i| ends[i]);
            let len = id32(index.len());
            *index
                .entry((block[i], &signatures[from..ends[i]]))
                .or_insert(len)
        })
        .collect();
    (index.len() != distinct(block)).then_some(refined)
}

/// How many distinct values `block` holds.
fn distinct(block: &[u32]) -> usize {
    let mut seen = vec![false; block.iter().max().map_or(0, |b| *b as usize + 1)];
    block.iter().for_each(|b| seen[*b as usize] = true);
    seen.iter().filter(|s| **s).count()
}

impl Quotient {
    /// The quotient of the extended sub-lifecycle `ext` by stuttering equivalence with
    /// respect to `obs` and the inputs; `NoQuotient::Nothing` when it does not fit under
    /// `caps`, or when the quotient is the identity on an S that no inner reduction shrank,
    /// which would reduce nothing (#101), and `NoQuotient::TooLarge` when it has more classes
    /// than the cone's TLA+ tables may print. An unobserved S is one class, held at an initial S state, with no
    /// moves: nothing on T reads it, so no path through it is told from staying put, whatever
    /// its inputs do. The flag says whether no cap and no limit stopped a run on the way, so
    /// that the result is what the same call computes under any memory room it fits in.
    /// `over_cells` is set as `Classes::of` sets it.
    pub(super) fn of(
        ext: &Extended,
        cone: &TransitionSystem,
        caps: Caps,
        cache: &QuotientCache,
        over_cells: &mut bool,
    ) -> (Result<Self, NoQuotient>, bool) {
        if ext.obs_local.is_empty() {
            #[cfg(test)]
            dump::left_out("unobserved");
            let classes = Arc::new(Classes::unobserved(ext));
            #[cfg(test)]
            unobserved_loops(ext, classes.loops[0]);
            let moves = vec![Vec::new()];
            return (Ok(Quotient { classes, moves }), true);
        }
        let (classified, clean) = cache.classes(ext, caps, over_cells, |cache, over_cells| {
            Classes::of(ext, caps, cache, over_cells)
        });
        let clean = clean.is_clean();
        let classes = match classified {
            Classified::Nothing => return (Err(NoQuotient::Nothing), clean),
            Classified::OverWork => return (Err(NoQuotient::OverWork), clean),
            Classified::TooLarge => return (Err(NoQuotient::TooLarge), clean),
            Classified::Untrusted => return (Err(NoQuotient::Untrusted), clean),
            Classified::Classes(classes) => classes,
        };
        {
            // A class move in the cone's ids. Two of the extended sub-lifecycle's can be one
            // of the cone's, which is kept once, where it first shows.
            let mut seen: BTreeSet<(u32, ActId, Box<[u8]>, u32)> = BTreeSet::new();
            let moves = classes
                .moves
                .iter()
                .enumerate()
                .map(|(x, from)| {
                    from.iter()
                        .filter_map(|(act, params, y)| {
                            let act = ext.acts[act.index()]
                                .expect("a silent step is an S action of the cone");
                            // The BFS of the cone reads a class move's params by the cone
                            // action's params.
                            let params = ext.cone_params(cone, act, params);
                            seen.insert((id32(x), act, params.clone(), *y))
                                .then_some((act, params, *y))
                        })
                        .collect()
                })
                .collect();
            (Ok(Quotient { classes, moves }), clean)
        }
    }
}

impl Classes {
    /// The one class of an unobserved S (`Quotient::of`).
    fn unobserved(ext: &Extended) -> Self {
        let initial = ext.system.initial_states();
        let rep = initial.first().expect("an initial state").0.clone();
        Classes {
            class_of: FastMap::from_iter([(rep.clone(), 0)]),
            reps: vec![rep],
            init: initial.iter().map(|st| (st.0.clone(), 0)).collect(),
            moves: vec![Vec::new()],
            rises: BTreeMap::new(),
            inner: None,
            states: initial.len(),
            loops: vec![s_cycles(ext)],
            divergence: Divergence {
                classes: 1,
                looping: usize::from(s_cycles(ext)),
                ..Divergence::default()
            },
            up_to_h: false,
            basis: None,
        }
    }

    /// The classes of an observed S (`Quotient::of`), and how the runs on the way ended.
    /// `over_cells` is set when a nested reduction has more cells than `TLA_CELL_BUDGET`: the
    /// classes may then be others under another `Caps::cell_budget`, and else are not
    /// (`QuotientCache`).
    pub(super) fn of(
        ext: &Extended,
        caps: Caps,
        cache: &QuotientCache,
        over_cells: &mut bool,
    ) -> (Classified, Ended) {
        let raw = &ext.system;
        // The rises are kept and `obs` anchors; the inputs are meant to stay on the nested T
        // side. A test may plant a fault: a seed that reads and keeps nothing (`dropped`).
        let planted = dropped("inner_seed_empty");
        let seed = match planted {
            true => (VarSet::new(), BTreeSet::new()),
            false => (ext.obs_local.clone(), ext.rise_actions()),
        };
        let (mut sub, mut clean) =
            raw.reduced_noting(std::slice::from_ref(&seed), caps, cache, over_cells);
        let faulty = |sub: &TransitionSystem| {
            (sub.reduction()).is_some_and(|inner| !hypotheses::inner_faults(ext, inner).is_empty())
        };
        // A nested reduction kept past `TLA_CELL_BUDGET` (`Caps::cell_budget` off) keeps the
        // inputs of its own S, and may hold one of `ext`'s in its S outside its `obs`
        // (microblog-oidc). Under the budget it is the reduction without those inputs: try
        // that one first. With no reduction past the budget the two are the same.
        if !caps.cell_budget && *over_cells && faulty(&sub) {
            (sub, clean) =
                raw.reduced_noting(&[seed], caps.with_cell_budget(true), cache, over_cells);
        }
        // Under the budget too an input of `ext` can land in the inner S outside its `obs`
        // (microblog-oidc's Like cone at one instance: `MemberAccount._exists`). Then S runs
        // unreduced: its classes are the plain run's, which asks nothing of an inner split.
        // Anchoring the inputs instead reduces a system that is not smaller than this one,
        // against the cache's lock order (`QuotientCache::classes`).
        if !planted && faulty(&sub) {
            (sub, clean) = (raw.clone(), true);
        }
        // The nested case: (B1) of the inner partition fixes the representative's `obs` and
        // input bytes, and the rises' guards and effects, on its inner class only when the
        // inner split keeps them on its T side or in its own `obs`.
        if let Some(inner) = sub.reduction() {
            #[cfg(test)]
            hypotheses::tests::count(|c| c.inner += 1);
            if let Some(fault) = hypotheses::inner_faults(ext, inner).first() {
                crate::shadow_assert!(dropped("inner_seed_empty"), "shadow: Classes::of: {fault}");
                eprintln!(
                    "warning: the nested reduction of a sub-lifecycle failed its check ({fault}); deciding the cone unreduced (a tool bug)"
                );
                #[cfg(test)]
                hypotheses::tests::count(|c| c.faults[fault.hypothesis as usize] += 1);
                let ended = match clean {
                    true => Ended::Clean,
                    false => Ended::Stopped,
                };
                return (Classified::Untrusted, ended);
            }
        }
        // A test or `shadow` build may force S up to `H` at once (`Caps::force_s_up_to_h`). A
        // run up to `H` never goes through `QuotientCache::run_of_s`, which holds plain runs
        // alone: neither this path nor the retry below reads a held run as one up to `H`, and
        // a run up to `H` is never held for a plain request.
        if forced(caps) && sub.reduction().is_none() {
            let ended = match clean {
                true => Ended::Clean,
                false => Ended::Stopped,
            };
            return Self::up_to_h(ext, caps, &sub, None, ended);
        }
        // The quotient reads the graph alone, so the run evaluates no check. Another key over
        // the same sub-lifecycle may have run it already (`QuotientCache::run_of_s`).
        let run_of = |caps: Caps| {
            cache.run_of_s(&sub, caps, || {
                let _label = crate::perf::label("S");
                sub.clone()
                    .run_checking(caps.without_views(), Checks::none())
            })
        };
        // With the engine on, the explicit run stops past `s_symbolic_states()` states, and
        // the partition of a larger S comes from the engine's set under its cost guard. When
        // the guard stops it, S runs explicitly under `guard_capped`, which stops it where
        // explicit BFS cannot finish it (`symbolic::Room`), and past that the engine runs again
        // unguarded. When the engine gives up, S runs again without a cap
        // (docs/design/symbolic-engine.md, "Stage 3: the partition"). An S within the first
        // cap, or any S with the engine off, takes the explicit run alone.
        let mut ran = None;
        // The nested reduction, or the route, stopped at the engine's work budget.
        let mut over_work = sub.s_over_work().is_some();
        let above = crate::lifecycle::symbolic::s_symbolic_states();
        'route: {
            if !crate::lifecycle::symbolic::enabled() || (caps.states as u128) <= above {
                break 'route;
            }
            let capped = Caps {
                states: usize::try_from(above).unwrap_or(usize::MAX),
                ..caps
            };
            let (run, seen) = run_of(capped);
            let past_cap = !run.complete
                && (run.diags.iter()).any(|d| matches!(d.diag, StateDiag::StateCapReached { .. }));
            if !past_cap {
                ran = Some((run, seen));
                break 'route;
            }
            drop(run);
            let mut above = above;
            for guard in [true, false] {
                match Self::symbolic(ext, &sub, above, caps, guard) {
                    Ok((classified, capped)) => {
                        let ended = match clean && !capped {
                            true => Ended::Clean,
                            false => Ended::Stopped,
                        };
                        return (classified, ended);
                    }
                    // The cost guard stopped the route: S runs explicitly where it can finish.
                    Err(symbolic::Fallback::Cost) if guard => {}
                    // A refusal others' charges decided: the cone runs again alone, and what it
                    // gives now is not cached (`Ended::Stopped`). Without the guard the route
                    // has no cost stop.
                    Err(symbolic::Fallback::Explicit { crowded, work }) => {
                        clean &= !crowded;
                        over_work |= work;
                        break 'route;
                    }
                    Err(symbolic::Fallback::Cost) => break 'route,
                }
                let mut seen = Watched::default();
                let crate::lifecycle::Capped { run, past, .. } = sub.run_capped(caps, |caps| {
                    let (run, of_run) = run_of(caps);
                    seen = of_run;
                    run
                });
                if !past {
                    ran = Some((run, seen));
                    break 'route;
                }
                // S holds more states than the run reached before it stopped.
                above = run.states.len() as u128;
                drop(run);
            }
        }
        let (run, seen) = match ran {
            Some(ran) => ran,
            None => run_of(caps),
        };
        if !run.complete {
            #[cfg(test)]
            dump::left_out("stopped");
            let ended = Ended::stopped(clean, seen, &run);
            let memory = run
                .diags
                .iter()
                .any(|d| matches!(d.diag, StateDiag::MemoryCapReached { .. }));
            // A run the pool refused because others held it is no reason: alone it may fit.
            let alone = memory && !seen.crowded;
            if !(caps.s_up_to_h && alone && sub.reduction().is_none()) {
                let nothing = match over_work {
                    true => Classified::OverWork,
                    false => Classified::Nothing,
                };
                return (nothing, ended);
            }
            let stopped_at = Some(run.states.len());
            drop(run);
            return Self::up_to_h(ext, caps, &sub, stopped_at, Ended::Stopped);
        }
        let ended = match clean {
            true => Ended::Clean,
            false => Ended::Stopped,
        };
        let (mut classified, ended, class) = Self::of_graph(ext, &sub, &run, ended, None);
        #[cfg(all(feature = "shadow", not(test)))]
        if let Classified::Classes(c) = &classified {
            Self::symbolic_twin(ext, &sub, &run, c, &class);
        }
        if let Classified::Classes(c) = &mut classified {
            let c = Arc::get_mut(c).expect("new classes");
            c.basis = Some(Arc::new(Basis::run(&run, class)));
        }
        (classified, ended)
    }

    /// The classes of S up to `H` (#212 phase 2, docs/design/instance-symmetry.md,
    /// "Composition with #74"), after its plain run stopped at the memory limit after
    /// `stopped_at` states under `--symmetry always`, or at once when a test forces
    /// it. `H` leaves
    /// `ext.fixed()` where they are, so every element keeps `obs` and the inputs: the run's
    /// orbits are a label-preserving bisimulation, finer than the stuttering partition, which
    /// therefore comes out of the stored graph class for class. The classes are the same sets
    /// of S states as a plain run's; their numbering and representatives are others. After a
    /// retry the result depends on the memory room, so `ended` is then `Stopped` and it is
    /// never cached.
    fn up_to_h(
        ext: &Extended,
        caps: Caps,
        sub: &TransitionSystem,
        stopped_at: Option<usize>,
        ended: Ended,
    ) -> (Classified, Ended) {
        let orbits = {
            let _label = crate::perf::label("S up to H");
            sub.clone()
                .run_orbits_fixing(caps, Checks::none(), &ext.fixed())
        };
        // `H` keeps every var the quotient reads where it is: the entity that holds it, and
        // for a key the entity it names, stay put.
        for v in ext.obs_local.iter().chain(&ext.inputs_local) {
            let d = sub.var(*v);
            let named = match d.domain {
                Domain::Instance { parent, .. } => Some(parent),
                _ => None,
            };
            for e in d.kind.entity().into_iter().chain(named) {
                assert!(
                    !orbits.moves(e),
                    "symmetry: H moves the rows of {}, which the quotient reads",
                    sub.entity(e).id
                );
            }
        }
        let stats = crate::perf::stats("RDRA_ISH_S_UP_TO_H_STATS");
        if stats {
            let plain = stopped_at.map_or(String::from("no plain run"), |n| {
                format!("plain stopped at {n} states")
            });
            let left: Vec<String> = (orbits.left_out().iter())
                .map(|l| format!("{} ({:?})", l.entity, l.rule))
                .collect();
            let moving: Vec<&str> = (0..sub.entities().len())
                .map(EntId::at)
                .filter(|e| orbits.moves(*e))
                .map(|e| sub.entity(e).id.as_str())
                .collect();
            eprintln!(
                "s-up-to-h: {plain}; {} orbits (about {} states){}; left out: {}; moving: {}",
                orbits.orbits(),
                orbits.estimate(),
                if orbits.complete() { "" } else { ", stopped" },
                left.join(", "),
                moving.join(", ")
            );
        }
        if !orbits.complete() {
            return (Classified::Nothing, Ended::Stopped);
        }
        let (classified, ended, _class) =
            Self::of_graph(ext, sub, orbits.quotient_graph(), ended, Some(&orbits));
        #[cfg(any(test, feature = "shadow"))]
        if let Classified::Classes(c) = &classified {
            up_to_h::check(ext, sub, caps, &orbits, c, &_class);
        }
        let out = (classified, ended);
        if stats {
            if let (Classified::Classes(c), _) = &out {
                eprintln!("s-up-to-h: {} classes", c.reps.len());
            }
        }
        out
    }

    /// The classes read off `run`, a complete run of `sub`, the extended sub-lifecycle under
    /// its own reduction, with each of its states' class when there are classes; `orbits` is
    /// the run up to `H` whose graph `run` is, when it is one.
    fn of_graph(
        ext: &Extended,
        sub: &TransitionSystem,
        run: &ComponentRun,
        ended: Ended,
        orbits: Option<&OrbitRun>,
    ) -> (Classified, Ended, Vec<u32>) {
        let n = run.states.len();
        let Partition {
            silent,
            rises: rise_edges,
            initial,
            blocks,
        } = partition(ext, sub, run);
        #[cfg(any(test, feature = "shadow"))]
        reference::check(n, &silent, &rise_edges, &initial, &blocks);
        // The worklist's partition is certified before the reduction uses it (claims A8, A9 of
        // docs/theory/claims.md): a partition that is not stable could merge states the cone
        // tells apart (`certificate::stable`). One that fails is a tool bug; the sweeps'
        // partition takes its place, and passes the certificate's twin (`reference::stable`)
        // and a marking of its own (`marking_splits_nothing`), or the cone is decided
        // unreduced.
        // A test may plant a fault (`dropped`): both partitions put every state in one block.
        let planted = dropped("sweeps_certified");
        let one = |blocks: Vec<u32>| match planted {
            true => vec![0; n],
            false => blocks,
        };
        let blocks = one(blocks);
        let draft_of = |blocks: &[u32]| {
            draft(
                ext,
                sub,
                run,
                &silent,
                &rise_edges,
                &initial,
                blocks,
                orbits,
            )
        };
        // The certificate reads the partition alone, and the draft only reads it: the two run
        // side by side when a helper is free (#720), and a draft of a partition that fails
        // the certificate is dropped unused. The draft runs on this thread, which holds a
        // test's planted faults.
        let (drafted, certified) = crate::parallel::join(
            || draft_of(&blocks),
            || certificate::stable(n, &silent, &rise_edges, &initial, &blocks),
        );
        let drafted = match certified {
            true => drafted,
            false => {
                drop(drafted);
                eprintln!(
                    "warning: the quotient of a sub-lifecycle ({n} states) failed its stability check; using the partition of repeated sweeps (a tool bug)"
                );
                let sweeps = one(reference::quotient_blocks(
                    n,
                    &silent,
                    &rise_edges,
                    &initial,
                ));
                if !reference::stable(n, &silent, &rise_edges, &initial, &sweeps)
                    || !reference::marking_splits_nothing(n, &silent, &sweeps)
                {
                    crate::shadow_assert!(
                        dropped("sweeps_certified"),
                        "shadow: Classes::of_graph: the sweeps' partition of {n} states failed its certificate"
                    );
                    eprintln!(
                        "warning: the partition of repeated sweeps ({n} states) failed its certificate too; deciding the cone unreduced (a tool bug)"
                    );
                    return (Classified::Untrusted, ended, Vec::new());
                }
                draft_of(&sweeps)
            }
        };
        drop((blocks, initial));
        let Drafted::Classes {
            class,
            rep_at: _rep_at,
            reps,
            class_of,
            rest,
        } = drafted
        else {
            #[cfg(test)]
            dump::left_out("identity");
            return (Classified::Nothing, ended, Vec::new());
        };
        #[cfg(test)]
        dump::record(
            ext,
            sub,
            run,
            orbits.is_some(),
            &silent,
            &rise_edges,
            &class,
            &_rep_at,
        );
        let Rest::Built {
            init,
            moves,
            rises,
            rise_function,
            rise_faults,
            loops,
        } = rest
        else {
            return (Classified::TooLarge, ended, Vec::new());
        };
        assert!(rise_function, "a rise is a function");
        #[cfg(test)]
        hypotheses::tests::count(|c| c.rises += rise_edges.len());
        if let Some(fault) = rise_faults.first() {
            crate::shadow_assert!(
                dropped("rise_table_by_source")
                    || dropped("stages_raw_always")
                    || monotone_planted(),
                "shadow: Classes::of_graph: {fault}"
            );
            eprintln!(
                "warning: the rises of a sub-lifecycle ({n} states) failed their check ({fault}); deciding the cone unreduced (a tool bug)"
            );
            #[cfg(test)]
            hypotheses::tests::count(|c| c.faults[fault.hypothesis as usize] += 1);
            return (Classified::Untrusted, ended, Vec::new());
        }
        let Some((loops, divergence, loop_faults)) = loops else {
            unreachable!("a draft without rise faults marks its loops")
        };
        #[cfg(test)]
        hypotheses::tests::count(|c| {
            c.loop_runs += 1;
            c.looping += usize::from(loops.iter().any(|l| *l));
        });
        if let Some(fault) = loop_faults.first() {
            crate::shadow_assert!(
                dropped("divergence_back_edges") || dropped("s_cycles") || monotone_planted(),
                "shadow: Classes::of_graph: {fault}"
            );
            eprintln!(
                "warning: the loop marks of a sub-lifecycle ({n} states) failed their check ({fault}); deciding the cone unreduced (a tool bug)"
            );
            #[cfg(test)]
            hypotheses::tests::count(|c| c.faults[fault.hypothesis as usize] += 1);
            return (Classified::Untrusted, ended, Vec::new());
        }
        let classes = Classes {
            reps,
            class_of,
            init,
            moves,
            rises,
            inner: sub.reduction.clone(),
            states: n,
            loops,
            divergence,
            up_to_h: orbits.is_some(),
            basis: None,
        };
        (Classified::Classes(Arc::new(classes)), ended, class)
    }
}

/// What `Classes::of_graph` reads off a partition before the partition is certified: what it
/// computes, with every check's faults kept to be reported once the partition is the one
/// used. Each part is what the code did in this order before #720, up to the first part that
/// ends the computation.
// One per call of `of_graph`, moved once.
#[allow(clippy::large_enum_variant)]
enum Drafted {
    /// The identity on an S no inner reduction shrank, which reduces nothing (#101).
    Identity,
    Classes {
        /// Each state's class.
        class: Vec<u32>,
        /// Each class's representative, by its index in the run.
        rep_at: Vec<u32>,
        reps: Vec<Box<[u8]>>,
        class_of: FastMap<Box<[u8]>, u32>,
        rest: Rest,
    },
}

/// The part of a `Drafted` past the classes.
#[allow(clippy::large_enum_variant)]
enum Rest {
    /// More classes than the TLA+ tables of a cone may print.
    TooLarge,
    Built {
        init: HashMap<Box<[u8]>, u32>,
        moves: Vec<Vec<ClassMove>>,
        rises: BTreeMap<(u32, Box<[u8]>), u32>,
        /// Whether every rise of a representative from one class and inputs enters one
        /// class, as the table needs.
        rise_function: bool,
        rise_faults: Vec<hypotheses::Fault>,
        /// The loop marks, the divergence and the faults of `hloop`; `None` after a rise
        /// fault, which ends the computation first.
        loops: Option<(Vec<bool>, Divergence, Vec<hypotheses::Fault>)>,
    },
}

/// The draft of `Classes::of_graph` for `blocks`, a partition of `run`'s states.
#[allow(clippy::too_many_arguments)]
fn draft(
    ext: &Extended,
    sub: &TransitionSystem,
    run: &ComponentRun,
    silent: &[(u32, u32)],
    rise_edges: &[(u32, u32)],
    initial: &[u32],
    blocks: &[u32],
    orbits: Option<&OrbitRun>,
) -> Drafted {
    let raw = &ext.system;
    let n = run.states.len();
    // The identity on an S no inner reduction shrank reduces nothing (#101). Up to `H` a
    // class is a union of orbits: it is the identity only when every orbit is one state.
    let trivial = orbits.is_none_or(|o| o.estimate() == n as u128);
    if trivial && !sub.reduction().is_some_and(|r| r.shrinks()) {
        let blocks_n = distinct(blocks);
        #[cfg(feature = "shadow")]
        reference::check_distinct(blocks, blocks_n);
        if blocks_n == n {
            return Drafted::Identity;
        }
    }
    // Each block's class, numbered as the blocks first show in discovery order, so a
    // class's representative is its block's first state.
    let mut class_of_block: Vec<u32> =
        vec![u32::MAX; blocks.iter().max().map_or(0, |b| *b as usize + 1)];
    let mut reps: Vec<Box<[u8]>> = Vec::new();
    let mut class_of: FastMap<Box<[u8]>, u32> = FastMap::default();
    let mut class: Vec<u32> = Vec::with_capacity(n);
    // Each class's representative, by its index in the run: a state is unpacked only when
    // it is one.
    let mut rep_at: Vec<u32> = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        let c = &mut class_of_block[*b as usize];
        if *c == u32::MAX {
            *c = id32(reps.len());
            let st = run.states.at(i);
            reps.push(st.0.into());
            class_of.insert(st.0.into(), *c);
            rep_at.push(id32(i));
        }
        class.push(*c);
    }
    drop(class_of_block);
    // Every cone this quotient would reduce prints a cell per class and observed var at
    // the least, so past the budget no cone TLC reads takes it: its moves and divergence
    // marks are not worth building. A `verify` that writes no module keeps the guard too
    // (`Caps::cell_budget` lifts only the tables' count): on oidc-auth at one instance the
    // quotient it stops would take 5.1 GB and 7.5 s against 0.44 GB and 1.6 s.
    if reps.len().saturating_mul(ext.obs_local.len()) > TLA_CELL_BUDGET {
        return Drafted::Classes {
            class,
            rep_at,
            reps,
            class_of,
            rest: Rest::TooLarge,
        };
    }
    // Initial S states, as the cone's initial states project them, to their classes. The
    // extended sub-lifecycle canonicalizes them for its own reduction first, as the run
    // did.
    let mut init: HashMap<Box<[u8]>, u32> = HashMap::new();
    for st in raw.initial_states() {
        let canonical = match (sub.reduction(), orbits) {
            (Some(inner), _) => inner
                .canonical_initial(sub, &st)
                .expect("an initial S state canonicalizes"),
            (None, Some(orbits)) => orbits.canonical(&st),
            (None, None) => st.clone(),
        };
        let at = run
            .states
            .iter()
            .position(|x| *x == canonical)
            .expect("an initial S state is reached");
        init.insert(st.0.clone(), class[at]);
    }
    // The loop marks read the partition alone: they are made beside the moves when a helper is
    // free, and go unused after a rise fault.
    let read_moves = || {
        let mut moves: Vec<Vec<ClassMove>> = vec![Vec::new(); reps.len()];
        let mut rises: BTreeMap<(u32, Box<[u8]>), u32> = BTreeMap::new();
        let keyed_by_source = dropped("rise_table_by_source");
        let mut rise_function = true;
        // Each class move once; the set is never iterated, so its order reaches no output.
        let mut seen: FastSet<(u32, ActId, &[u8], u32)> = FastSet::default();
        for e in run.edges() {
            let (x, y) = (e.from as usize, e.to as usize);
            let (act, params) = run.step(e);
            if ext.rise[act.index()] {
                // Every state of a block rises into the same blocks; the representative's
                // edges are enough.
                // The run's states are distinct: the representative is state `x` when its
                // index is.
                let is_rep = rep_at[class[x] as usize] == id32(x);
                #[cfg(feature = "shadow")]
                reference::check_rep(run, &reps[class[x] as usize], x, is_rep);
                if is_rep {
                    // A test may plant a fault: the rise keyed by the inputs it leaves.
                    let at = if keyed_by_source { x } else { y };
                    let inputs = sub.project(&run.states.at(at), &ext.inputs_local).0;
                    let was = rises.insert((class[x], inputs), class[y]);
                    rise_function &= keyed_by_source || was.is_none_or(|c| c == class[y]);
                }
                continue;
            }
            if class[x] == class[y] {
                continue;
            }
            if seen.insert((class[x], act, params, class[y])) {
                moves[class[x] as usize].push((act, params.into(), class[y]));
            }
        }
        drop(seen);
        #[cfg(feature = "shadow")]
        reference::check_moves(ext, run, &class, &moves);
        // `RiseTable` and `Lemma6Staged`: the table holds the rises of the run, each one stage.
        // A test may plant a fault: the raw inputs listed as a stage whether they move or not.
        let raw_always = dropped("stages_raw_always");
        let stage = |raw: usize, before: &[u8], after: &[u8]| {
            let mut out = hypotheses::stages(raw, before, after);
            if raw_always && before[..raw] == after[..raw] {
                out.insert(0, before.to_vec());
            }
            out
        };
        // `succ_covers` on every rise edge: a raw input byte moves along an edge of its write
        // graph in the cone.
        let rise_faults = hypotheses::rise_faults(
            hypotheses::raw_width(ext),
            hypotheses::input_bytes(ext, sub, run),
            rise_edges,
            &class,
            &rises,
            stage,
            &hypotheses::cell_graphs(ext),
        );
        (moves, rises, rise_function, rise_faults)
    };
    let mark_loops = || {
        loops(
            ext,
            sub,
            run,
            silent,
            rise_edges,
            initial,
            &class,
            reps.len(),
            orbits,
        )
    };
    let ((moves, rises, rise_function, rise_faults), marked) =
        crate::parallel::join(read_moves, mark_loops);
    let loops = rise_faults.is_empty().then_some(marked);
    Drafted::Classes {
        class,
        rep_at,
        reps,
        class_of,
        rest: Rest::Built {
            init,
            moves,
            rises,
            rise_function,
            rise_faults,
            loops,
        },
    }
}

/// The loop marks of the `classes` classes `class` gives each state, their divergence, and
/// the faults of `hloop`.
#[allow(clippy::too_many_arguments)]
fn loops(
    ext: &Extended,
    sub: &TransitionSystem,
    run: &ComponentRun,
    silent: &[(u32, u32)],
    rise_edges: &[(u32, u32)],
    initial: &[u32],
    class: &[u32],
    classes: usize,
    orbits: Option<&OrbitRun>,
) -> (Vec<bool>, Divergence, Vec<hypotheses::Fault>) {
    let n = run.states.len();
    // A silent orbit self-edge stands for a concrete cycle inside its class: a move into
    // another state of its own orbit, repeated, comes back.
    let orbit_loops: Vec<u32> = match orbits {
        Some(orbits) => (orbits.labelled_edges())
            .filter(|e| e.orbit_self && !ext.rise[e.act.index()])
            .map(|e| e.from)
            .collect(),
        None => Vec::new(),
    };
    let (loops, divergence) = match s_cycles(ext) {
        true => divergence(run, sub, silent, rise_edges, initial, class, &orbit_loops),
        false => {
            // Nothing loops, so a partition that tells divergence apart is this one.
            let d = Divergence {
                classes,
                sensitive: crate::perf::stats("RDRA_ISH_DIVERGENCE_STATS").then_some(classes),
                ..Divergence::default()
            };
            (vec![false; classes], d)
        }
    };
    // `hloop`: every class whose silent edges between different states hold a cycle is
    // marked, whether `divergence` marked it or `s_cycles` said nothing can loop.
    let faults = hypotheses::loop_faults(n, silent, class, &loops);
    (loops, divergence, faults)
}

/// Whether S runs up to `H` at once: a test-only switch (`Caps::force_s_up_to_h`, or
/// `RDRA_ISH_FORCE_S_UP_TO_H` in a `shadow` build) that lets the samples at small bounds,
/// whose S never stops at the memory limit, reach the path and its twin. A release build
/// never forces it.
fn forced(caps: Caps) -> bool {
    #[cfg(feature = "shadow")]
    if caps.s_up_to_h && std::env::var_os("RDRA_ISH_FORCE_S_UP_TO_H").is_some() {
        return true;
    }
    caps.force_s_up_to_h
}

/// Whether a test planted a fault in `monotone_vars` (`writes_from_base`, `acyclic_cycles`),
/// which `s_cycles` reads too: a var some action lowers may then read as monotone, so that
/// `hloop` fails as well as the check the plant is aimed at.
fn monotone_planted() -> bool {
    dropped("writes_from_base") || dropped("acyclic_cycles")
}

/// Whether some S var is not monotone. When every S var is monotone, each changes finitely
/// often, so no path of S steps is infinite and no class can loop; an unobserved S, one
/// class that is never explored, can loop only otherwise.
fn s_cycles(ext: &Extended) -> bool {
    // A test may plant a fault: nothing loops (`dropped`).
    if dropped("s_cycles") {
        return false;
    }
    let monotone = ext.system.monotone_vars();
    (0..monotone.len()).any(|v| !monotone[v] && !ext.inputs_local.contains(&VarId::at(v)))
}

/// `hloop` on an unobserved S, one class that is never explored, in a test build: when
/// `s_cycles` leaves the class unmarked (`marked`), the silent edges of a plain run of S hold
/// no cycle between two different states. A release build explores nothing here, so the
/// check runs only in tests. The run has caps of its own, not the caller's pool or deadline,
/// and one past them is not checked.
#[cfg(test)]
fn unobserved_loops(ext: &Extended, marked: bool) {
    if marked {
        return;
    }
    let caps = Caps::new(usize::MAX, 200_000);
    let run = ext
        .system
        .clone()
        .run_checking(caps.without_views(), Checks::none());
    if !run.complete {
        return;
    }
    let (silent, _) = split_edges(&run, &ext.rise);
    let n = run.states.len();
    let faults = super::hypotheses::loop_faults(n, &silent, &vec![0; n], &[false]);
    assert!(
        faults.is_empty() || dropped("s_cycles") || monotone_planted(),
        "shadow: Classes::unobserved: {}",
        faults[0]
    );
    super::hypotheses::tests::count(|c| c.unobserved += 1);
}

/// Which classes can loop inside themselves (docs/formal-verification.md, "WF_vars(Next) on
/// a reduced cone"): a class holds a cycle of silent edges between its states, or a state
/// whose inner class can loop. One depth-first pass over the silent edges, which keeps a
/// colour per state and the edges by source. Under `RDRA_ISH_DIVERGENCE_STATS` in a `perf`
/// build it also counts the classes that hold both states that can reach such a loop inside
/// the class and states that cannot, and estimates the classes of a partition that tells
/// them apart.
fn divergence(
    run: &crate::lifecycle::explore::ComponentRun,
    sub: &TransitionSystem,
    silent: &[(u32, u32)],
    rises: &[(u32, u32)],
    initial: &[u32],
    class: &[u32],
    orbit_loops: &[u32],
) -> (Vec<bool>, Divergence) {
    let n = run.states.len();
    let classes = class.iter().max().map_or(0, |c| *c as usize + 1);
    let mut loops = vec![false; classes];
    let inner = sub
        .reduction()
        .filter(|inner| inner.loops.iter().any(|l| *l));
    let inner_loops = |i: usize| {
        inner.is_some_and(|inner| {
            inner
                .class(sub, &run.states.at(i))
                .is_some_and(|c| inner.can_loop(c))
        })
    };
    for i in 0..n {
        if !loops[class[i] as usize] && inner_loops(i) {
            loops[class[i] as usize] = true;
        }
    }
    for &x in orbit_loops {
        loops[class[x as usize] as usize] = true;
    }
    let succ = Adj::new(n, silent);
    let inside = |x: u32, y: u32| x != y && class[x as usize] == class[y as usize];
    // White 0, on the stack 1, done 2: an edge to a state on the stack closes a cycle.
    let mut colour = vec![0u8; n];
    let mut stack: Vec<(u32, usize)> = Vec::new();
    // A test may plant a fault: a back edge marks nothing (`dropped`).
    let back_edges = !dropped("divergence_back_edges");
    for root in 0..id32(n) {
        if colour[root as usize] != 0 {
            continue;
        }
        colour[root as usize] = 1;
        stack.push((root, succ.start.get(root as usize)));
        while let Some(top) = stack.last_mut() {
            let (u, k) = *top;
            if k == succ.start.get(u as usize + 1) {
                colour[u as usize] = 2;
                stack.pop();
                continue;
            }
            top.1 += 1;
            let v = succ.list[k];
            if !inside(u, v) {
                continue;
            }
            match colour[v as usize] {
                0 => {
                    colour[v as usize] = 1;
                    stack.push((v, succ.start.get(v as usize)));
                }
                1 if back_edges => loops[class[v as usize] as usize] = true,
                _ => {}
            }
        }
    }
    let looping = loops.iter().filter(|l| **l).count();
    let mut divergence = Divergence {
        classes,
        looping,
        ..Divergence::default()
    };
    if crate::perf::stats("RDRA_ISH_DIVERGENCE_STATS") {
        divergence.mixed = mixed_classes(n, silent, class, &inner_loops);
        divergence.sensitive = Some(sensitive_classes(n, silent, rises, initial, &inner_loops));
    }
    (loops, divergence)
}

/// The states on a cycle of silent edges inside one block of `block`, or that hold an inner
/// class that can loop; and the in-block edges.
fn on_loop(
    n: usize,
    silent: &[(u32, u32)],
    block: &[u32],
    inner_loops: &dyn Fn(usize) -> bool,
) -> (Vec<bool>, Adjacency) {
    let inside = || {
        silent
            .iter()
            .copied()
            .filter(|&(x, y)| block[x as usize] == block[y as usize])
    };
    let adjacency = Adjacency::new(n, inside);
    let (comp, count) = adjacency.components();
    let mut size = vec![0u32; count];
    comp.iter().for_each(|c| size[*c as usize] += 1);
    let seeds = (0..n)
        .map(|i| size[comp[i] as usize] >= 2 || inner_loops(i))
        .collect();
    (seeds, adjacency)
}

/// The classes that can loop and hold a state no silent path inside the class takes to a
/// loop.
fn mixed_classes(
    n: usize,
    silent: &[(u32, u32)],
    class: &[u32],
    inner_loops: &dyn Fn(usize) -> bool,
) -> usize {
    let classes = class.iter().max().map_or(0, |c| *c as usize + 1);
    let (mut can, adjacency) = on_loop(n, silent, class, inner_loops);
    let mut loops = vec![false; classes];
    let mut queue: VecDeque<u32> = (0..id32(n)).filter(|&i| can[i as usize]).collect();
    while let Some(at) = queue.pop_front() {
        loops[class[at as usize] as usize] = true;
        for &p in adjacency.preds(at) {
            if !can[p as usize] {
                can[p as usize] = true;
                queue.push_back(p);
            }
        }
    }
    let mut some_cannot = vec![false; classes];
    for i in 0..n {
        some_cannot[class[i] as usize] |= !can[i];
    }
    (0..classes).filter(|&c| loops[c] && some_cannot[c]).count()
}

/// The classes of a partition that tells divergence apart, estimated: every state on a
/// silent cycle inside its `obs` and inputs block steps to a fresh sink, which no other state
/// is like, and the partition is computed again.
fn sensitive_classes(
    n: usize,
    silent: &[(u32, u32)],
    rises: &[(u32, u32)],
    initial: &[u32],
    inner_loops: &dyn Fn(usize) -> bool,
) -> usize {
    let (on, _) = on_loop(n, silent, initial, inner_loops);
    let sink = id32(n);
    let mut edges: Vec<(u32, u32)> = silent.to_vec();
    edges.extend((0..id32(n)).filter(|&i| on[i as usize]).map(|i| (i, sink)));
    let mut first: Vec<u32> = initial.to_vec();
    first.push(initial.iter().max().map_or(0, |b| b + 1));
    let blocks = quotient_blocks(n + 1, &edges, rises, &first);
    blocks[..n].iter().collect::<BTreeSet<_>>().len()
}

/// The moves of a run by source state, for shortest paths over the silent edges, with the
/// rise edges kept apart. A run's edge list holds the moves of each state together, in the
/// order BFS found them.
pub(super) struct Succ<'a> {
    pub(super) run: &'a crate::lifecycle::explore::ComponentRun,
    pub(super) is_rise: &'a [bool],
}

impl<'a> Succ<'a> {
    pub(super) fn new(
        run: &'a crate::lifecycle::explore::ComponentRun,
        is_rise: &'a [bool],
    ) -> Self {
        Succ { run, is_rise }
    }

    pub(super) fn all_from(
        &self,
        at: u32,
    ) -> impl Iterator<Item = crate::lifecycle::explore::Edge> + '_ {
        self.run.edges().from_state(at)
    }

    pub(super) fn is_rise(&self, e: &crate::lifecycle::explore::Edge) -> bool {
        self.is_rise[self.run.step(e).0.index()]
    }

    /// The silent edges from `at`.
    pub(super) fn edges_from(
        &self,
        at: u32,
    ) -> impl Iterator<Item = crate::lifecycle::explore::Edge> + '_ {
        self.all_from(at).filter(move |e| !self.is_rise(e))
    }

    /// The rise edges from `at`.
    pub(super) fn rises_from(
        &self,
        at: u32,
    ) -> impl Iterator<Item = crate::lifecycle::explore::Edge> + '_ {
        self.all_from(at).filter(move |e| self.is_rise(e))
    }

    /// The BFS path over silent edges from `from` to the first state `done` accepts, or
    /// `None` when no such path exists: a class move with no S path behind it, which the
    /// caller reports as a fault of the reduction, never a panic (claim A16).
    pub(super) fn shortest_path(
        &self,
        from: u32,
        done: impl Fn(u32) -> bool,
    ) -> Option<Vec<crate::lifecycle::explore::Edge>> {
        if done(from) {
            return Some(Vec::new());
        }
        let mut parent: HashMap<u32, crate::lifecycle::explore::Edge> = HashMap::new();
        let mut queue = VecDeque::from([from]);
        while let Some(x) = queue.pop_front() {
            for e in self.edges_from(x) {
                if e.to == from || parent.contains_key(&e.to) {
                    continue;
                }
                parent.insert(e.to, e);
                if done(e.to) {
                    let mut path = vec![e];
                    let mut at = e.from;
                    while at != from {
                        let p = parent[&at];
                        path.push(p);
                        at = p.from;
                    }
                    path.reverse();
                    return Some(path);
                }
                queue.push_back(e.to);
            }
        }
        None
    }
}

/// The graph `Refiner` refines a partition by: the silent edges between distinct states, by
/// target and by source, and the rises by target.
struct Stutter {
    n: usize,
    pred: Adj,
    succ: Adj,
    rise_pred: Adj,
}

impl Stutter {
    fn new(n: usize, silent: &[(u32, u32)], rises: &[(u32, u32)]) -> Self {
        let inter: Vec<(u32, u32)> = (silent.iter().copied()).filter(|(a, b)| a != b).collect();
        Stutter::of_pairs(n, &inter, rises)
    }

    /// The graph of `silent`, none a self-loop, and `rises`. The predecessors are built on a
    /// helper when one is free, beside the successors and the rises.
    fn of_pairs(n: usize, silent: &[(u32, u32)], rises: &[(u32, u32)]) -> Self {
        let ((succ, rise_pred), pred) = crate::parallel::join(
            || (Adj::new(n, silent), Adj::reversed(n, rises)),
            || Adj::reversed(n, silent),
        );
        Stutter {
            n,
            pred,
            succ,
            rise_pred,
        }
    }
}

/// The states of `n` whose `same` neighbours by `succ` reach one another: each state's
/// strongly connected component of the edges `x -> y` with `same(x, y)`, and how many there
/// are (Tarjan's algorithm, iterative).
fn components(n: usize, succ: &Adj, same: impl Fn(u32, u32) -> bool) -> (Vec<u32>, usize) {
    const NONE: u32 = u32::MAX;
    let mut index = vec![NONE; n];
    let mut low = vec![0u32; n];
    let mut comp = vec![NONE; n];
    let mut stack: Vec<u32> = Vec::new();
    let mut calls: Vec<(u32, usize)> = Vec::new();
    let (mut next, mut count) = (0u32, 0u32);
    for root in 0..id32(n) {
        if index[root as usize] != NONE {
            continue;
        }
        index[root as usize] = next;
        low[root as usize] = next;
        next += 1;
        stack.push(root);
        calls.push((root, succ.start.get(root as usize)));
        while let Some(&mut (v, ref mut k)) = calls.last_mut() {
            let vi = v as usize;
            if *k < succ.start.get(vi + 1) {
                let w = succ.list[*k];
                *k += 1;
                let wi = w as usize;
                if !same(v, w) {
                    continue;
                }
                if index[wi] == NONE {
                    index[wi] = next;
                    low[wi] = next;
                    next += 1;
                    stack.push(w);
                    calls.push((w, succ.start.get(wi)));
                } else if comp[wi] == NONE {
                    // On the stack: in no finished component yet.
                    low[vi] = low[vi].min(index[wi]);
                }
                continue;
            }
            calls.pop();
            if let Some(&(u, _)) = calls.last() {
                low[u as usize] = low[u as usize].min(low[vi]);
            }
            if low[vi] == index[vi] {
                loop {
                    let w = stack.pop().expect("v is on the stack");
                    comp[w as usize] = count;
                    if w == v {
                        break;
                    }
                }
                count += 1;
            }
        }
    }
    (comp, count as usize)
}

/// The silent cycles inside the blocks of a partition, each contracted to one node. The
/// states of one reach one another through their block, so every divergence-blind stuttering
/// partition that refines the blocks holds them in one block (Groote and Vaandrager 1990):
/// the stuttering partition of the contracted graph, read back through `node`, is the one of
/// the states. The rises are not contracted: the states of a node can enter different blocks
/// by one.
struct Inert {
    /// Each state's node.
    node: Vec<u32>,
    /// Each node's first state.
    first: Vec<u32>,
    /// The silent edges between distinct nodes, each once, and no rise.
    graph: Stutter,
}

impl Inert {
    /// The contraction of the silent cycles of `graph` inside the blocks of `labels`, or
    /// `None` when each is one state.
    fn of(graph: &Stutter, labels: &[u32]) -> Option<Inert> {
        let n = graph.n;
        let same = |x: u32, y: u32| labels[x as usize] == labels[y as usize];
        let (node, nodes) = components(n, &graph.succ, same);
        if nodes == n {
            return None;
        }
        // Each node's states, then its edges to other nodes, each once.
        let mut first = vec![u32::MAX; nodes];
        let mut start = vec![0u32; nodes + 1];
        for (i, &c) in node.iter().enumerate() {
            start[c as usize + 1] += 1;
            if first[c as usize] == u32::MAX {
                first[c as usize] = id32(i);
            }
        }
        for c in 0..nodes {
            start[c + 1] += start[c];
        }
        let mut fill = start.clone();
        let mut states = vec![0u32; n];
        for (i, &c) in node.iter().enumerate() {
            states[fill[c as usize] as usize] = id32(i);
            fill[c as usize] += 1;
        }
        let mut seen = vec![u32::MAX; nodes];
        let mut silent: Vec<(u32, u32)> = Vec::new();
        for c in 0..id32(nodes) {
            seen[c as usize] = c;
            for &x in &states[start[c as usize] as usize..start[c as usize + 1] as usize] {
                for &y in graph.succ.of(x) {
                    let d = node[y as usize];
                    if seen[d as usize] != c {
                        seen[d as usize] = c;
                        silent.push((c, d));
                    }
                }
            }
        }
        Some(Inert {
            graph: Stutter::of_pairs(nodes, &silent, &[]),
            node,
            first,
        })
    }

    /// Each node's label: the label of its states, which share one.
    fn labels(&self, labels: &[u32]) -> Vec<u32> {
        self.first.iter().map(|&i| labels[i as usize]).collect()
    }

    /// Each node's label in `labels`, or `None` when two states of a node differ in it.
    fn node_labels(&self, labels: &[u32]) -> Option<Vec<u32>> {
        let out = self.labels(labels);
        (self.node.iter().zip(labels))
            .all(|(c, l)| out[*c as usize] == *l)
            .then_some(out)
    }

    /// Each state's block, given each node's.
    fn expand(&self, block: &[u32]) -> Vec<u32> {
        self.node.iter().map(|c| block[*c as usize]).collect()
    }
}

/// Partition refinement under the edges of `graph` by a worklist of splitters (`run`).
///
/// A block C is stable under a splitter S when all or none of its states reach S through C,
/// and all or none of them enter S by a rise; that reads only C, S and the edges, so it
/// changes only when C or S splits. Every block is stable under every splitter not on the
/// list: a splitter's pass splits each block into the states that reach it and the rest,
/// then each block into the states that rise into it and the rest, every part stable under
/// it; the parts of a split block go on the list, as splitters of the others, and so does
/// every block a silent edge from them enters, the only splitters a part can have become
/// unstable under (a state reaches S only by an edge into S; the states of a part rise into
/// S all or none, as those of the block did). An empty list leaves a stable partition, and a
/// pass splits only states that are not equivalent, so it is the coarsest one, whatever
/// order the splitters come in.
struct Refiner<'a> {
    graph: &'a Stutter,
    block: Vec<u32>,
    members: Vec<Vec<u32>>,
    queued: Vec<bool>,
    work: VecDeque<u32>,
    marked: Vec<bool>,
    stack: Vec<u32>,
    touched: Vec<u32>,
    /// Per block, how many touched states it holds, during a pass.
    count: Vec<u32>,
    /// Per block, the block its touched states move to, during a pass.
    part: Vec<u32>,
    hit: Vec<u32>,
}

impl<'a> Refiner<'a> {
    /// `block`, each node's block, with every block on the list.
    fn new(graph: &'a Stutter, block: Vec<u32>) -> Self {
        let nblocks = block.iter().max().map_or(0, |b| *b as usize + 1);
        let mut members: Vec<Vec<u32>> = vec![Vec::new(); nblocks];
        for (i, &b) in block.iter().enumerate() {
            members[b as usize].push(id32(i));
        }
        Refiner {
            graph,
            block,
            members,
            queued: vec![true; nblocks],
            work: (0..id32(nblocks)).collect(),
            marked: vec![false; graph.n],
            stack: Vec::new(),
            touched: Vec::new(),
            count: vec![0; nblocks],
            part: vec![u32::MAX; nblocks],
            hit: Vec::new(),
        }
    }

    fn push(&mut self, c: u32) {
        if !self.queued[c as usize] {
            self.queued[c as usize] = true;
            self.work.push_back(c);
        }
    }

    /// Puts `b`, a block that changed, on the list, and every block a silent edge from it
    /// enters.
    fn changed(&mut self, b: u32) {
        let graph = self.graph;
        self.push(b);
        for k in 0..self.members[b as usize].len() {
            let x = self.members[b as usize][k];
            for &y in graph.succ.of(x) {
                self.push(self.block[y as usize]);
            }
        }
    }

    /// Splits every block by `finer`, a partition of the nodes that refines it: the nodes of
    /// a block whose label is the first one seen in it keep the block, and each further label
    /// takes a new one. The parts go on the list as a pass's do.
    fn split_by(&mut self, finer: &[u32]) {
        let labels = finer.iter().max().map_or(0, |l| *l as usize + 1);
        let mut to = vec![u32::MAX; labels];
        // Per block: 1 once a label kept it, 2 once another label left it too.
        let mut seen = vec![0u8; self.members.len()];
        let mut changed: Vec<u32> = Vec::new();
        for (x, &l) in finer.iter().enumerate() {
            let b = self.block[x];
            if to[l as usize] == u32::MAX {
                to[l as usize] = match seen[b as usize] {
                    0 => {
                        seen[b as usize] = 1;
                        b
                    }
                    s => {
                        if s == 1 {
                            seen[b as usize] = 2;
                            changed.push(b);
                        }
                        let nb = self.fresh();
                        changed.push(nb);
                        nb
                    }
                };
            }
            let nb = to[l as usize];
            if nb != b {
                self.block[x] = nb;
                self.members[nb as usize].push(id32(x));
            }
        }
        for &b in &changed {
            let block = &self.block;
            self.members[b as usize].retain(|m| block[*m as usize] == b);
        }
        for b in changed {
            self.changed(b);
        }
    }

    /// A new, empty block, off the list.
    fn fresh(&mut self) -> u32 {
        self.members.push(Vec::new());
        self.queued.push(false);
        self.count.push(0);
        self.part.push(u32::MAX);
        id32(self.members.len() - 1)
    }

    /// Splits each block some but not all of whose states `touched` holds, each once and
    /// unmarked: the touched ones move to a new block.
    fn split_touched(&mut self) {
        self.hit.clear();
        for &x in &self.touched {
            let b = self.block[x as usize] as usize;
            if self.count[b] == 0 {
                self.hit.push(id32(b));
            }
            self.count[b] += 1;
        }
        for k in 0..self.hit.len() {
            let b = self.hit[k] as usize;
            if (self.count[b] as usize) < self.members[b].len() {
                self.part[b] = self.fresh();
            }
            self.count[b] = 0;
        }
        for &x in &self.touched {
            let nb = self.part[self.block[x as usize] as usize];
            if nb != u32::MAX {
                self.block[x as usize] = nb;
                self.members[nb as usize].push(x);
            }
        }
        for k in 0..self.hit.len() {
            let b = self.hit[k];
            let nb = self.part[b as usize];
            if nb == u32::MAX {
                continue;
            }
            self.part[b as usize] = u32::MAX;
            let block = &self.block;
            self.members[b as usize].retain(|m| block[*m as usize] == b);
            self.changed(b);
            self.changed(nb);
        }
    }

    /// Refines until the list is empty.
    fn run(&mut self) {
        let graph = self.graph;
        while let Some(splitter) = self.work.pop_front() {
            self.queued[splitter as usize] = false;
            // The states outside the splitter that reach it through their block.
            let (block, marked) = (&self.block, &mut self.marked);
            let (stack, touched) = (&mut self.stack, &mut self.touched);
            touched.clear();
            for &t in &self.members[splitter as usize] {
                for &p in graph.pred.of(t) {
                    if block[p as usize] != splitter && !marked[p as usize] {
                        marked[p as usize] = true;
                        stack.push(p);
                        touched.push(p);
                    }
                }
            }
            while let Some(x) = stack.pop() {
                for &p in graph.pred.of(x) {
                    if block[p as usize] == block[x as usize] && !marked[p as usize] {
                        marked[p as usize] = true;
                        stack.push(p);
                        touched.push(p);
                    }
                }
            }
            for &x in touched.iter() {
                marked[x as usize] = false;
            }
            self.split_touched();
            // The states that rise into the splitter, which a silent pass never splits.
            let (marked, touched) = (&mut self.marked, &mut self.touched);
            touched.clear();
            for &t in &self.members[splitter as usize] {
                for &p in graph.rise_pred.of(t) {
                    if !marked[p as usize] {
                        marked[p as usize] = true;
                        touched.push(p);
                    }
                }
            }
            for &x in touched.iter() {
                marked[x as usize] = false;
            }
            self.split_touched();
        }
    }
}

/// Edges of a run by state index.
pub(super) type Edges = Vec<(u32, u32)>;

/// The edges of a run of the extended sub-lifecycle, the silent ones and the rises apart.
pub(super) fn split_edges(
    run: &crate::lifecycle::explore::ComponentRun,
    is_rise: &[bool],
) -> (Edges, Edges) {
    let mut silent = Vec::new();
    let mut rises = Vec::new();
    for (a, b, act) in run.graph().edges() {
        if is_rise[act.index()] {
            rises.push((a, b));
        } else {
            silent.push((a, b));
        }
    }
    (silent, rises)
}

/// What `quotient_blocks` reads off a run of the extended sub-lifecycle, and the blocks.
pub(super) struct Partition {
    pub(super) silent: Edges,
    pub(super) rises: Edges,
    /// Each state's block before refinement: its `obs` and inputs, numbered as they first
    /// show in discovery order.
    pub(super) initial: Vec<u32>,
    /// Each state's block.
    pub(super) blocks: Vec<u32>,
}

/// The partition of `run`, a run of `ext`'s extended sub-lifecycle, whose states `system`
/// projects onto their `obs` and inputs.
pub(super) fn partition(
    ext: &Extended,
    system: &TransitionSystem,
    run: &ComponentRun,
) -> Partition {
    let key_vars: VarSet = ext.obs_local.union(&ext.inputs_local).copied().collect();
    // The labels read the states and the split reads the edges: side by side when a helper
    // is free.
    let (initial, (silent, rises)) = crate::parallel::join(
        || initial_labels(system, run, &key_vars),
        || split_edges(run, &ext.rise),
    );
    #[cfg(any(test, feature = "shadow"))]
    reference::check_labels(system, run, &key_vars, &initial);
    let blocks = quotient_blocks(run.states.len(), &silent, &rises, &initial);
    Partition {
        silent,
        rises,
        initial,
        blocks,
    }
}

/// Each state's block before refinement: its bytes of `key_vars`, numbered as they first show
/// in discovery order. A key of at most 16 bytes is read cell by cell off the packed rows into
/// one word, which the map holds; a longer one is read off each state unpacked into one buffer
/// and looked up by reference, so a state allocates nothing unless its key is new.
fn initial_labels(system: &TransitionSystem, run: &ComponentRun, key_vars: &VarSet) -> Vec<u32> {
    let cells: Vec<usize> = (key_vars.iter())
        .flat_map(|v| {
            let at = system.offset(*v);
            at..at + system.slots_of(&system.var(*v).kind)
        })
        .collect();
    let states = &run.states;
    if cells.len() <= 16 {
        let mut index: FastMap<u128, u32> = FastMap::default();
        return (0..states.len())
            .map(|i| {
                let key =
                    (cells.iter()).fold(0u128, |k, c| k << 8 | u128::from(states.cell(i, *c)));
                let len = id32(index.len());
                *index.entry(key).or_insert(len)
            })
            .collect();
    }
    let mut state = vec![0u8; states.width()];
    let mut key: Vec<u8> = Vec::with_capacity(cells.len());
    let mut index: FastMap<Box<[u8]>, u32> = FastMap::default();
    (0..states.len())
        .map(|i| {
            states.read_into(i, &mut state);
            key.clear();
            key.extend(cells.iter().map(|c| state[*c]));
            match index.get(key.as_slice()) {
                Some(l) => *l,
                None => {
                    let l = id32(index.len());
                    index.insert(key.as_slice().into(), l);
                    l
                }
            }
        })
        .collect()
}

/// Compressed adjacency.
pub(super) struct Adj {
    pub(super) start: Offsets,
    pub(super) list: Vec<u32>,
}

impl Adj {
    /// The `b` of each `(a, b)` of `pairs` by `a`, in the order of `pairs`.
    pub(super) fn new(n: usize, pairs: &[(u32, u32)]) -> Self {
        Adj::by_source(n, pairs.len(), || pairs.iter().copied())
    }

    /// The `a` of each `(a, b)` of `pairs` by `b`, in the order of `pairs`: `new` of the
    /// pairs reversed, without a reversed copy of them.
    pub(super) fn reversed(n: usize, pairs: &[(u32, u32)]) -> Self {
        Adj::by_source(n, pairs.len(), || pairs.iter().map(|&(a, b)| (b, a)))
    }

    /// The `len` pairs `pairs()` yields, by source.
    fn by_source<I: Iterator<Item = (u32, u32)>>(
        n: usize,
        len: usize,
        pairs: impl Fn() -> I,
    ) -> Self {
        let mut counts = vec![0u32; n + 1];
        for (a, _) in pairs() {
            counts[a as usize + 1] += 1;
        }
        let start = Offsets::from_counts(counts);
        let mut fill = start.clone();
        let mut list = vec![0u32; len];
        for (a, b) in pairs() {
            list[fill.bump(a as usize)] = b;
        }
        Adj { start, list }
    }

    pub(super) fn of(&self, at: u32) -> &[u32] {
        &self.list[self.start.row(at as usize)]
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::lifecycle::tests::model_from;
    use crate::lifecycle::{Bounds, Scope};

    /// A job behind a gate behind a key, the key's status cycling or only rising.
    pub(in crate::lifecycle::reduce) fn model(key_cycles: bool) -> String {
        let back = match key_cycles {
            true => {
                "usecase Relock \"施錠\"\ntransitions(Relock, Key.status, unlocked -> locked)\n"
            }
            false => "",
        };
        format!(
            r#"
entity Key "鍵" {{ id: Int @pk  status: Enum(locked, unlocked) @default(locked) }}
entity Gate "門" {{ id: Int @pk  status: Enum(shut, open) @default(shut) }}
entity Job "作業" {{ id: Int @pk  status: Enum(waiting, running) @default(waiting) }}
relate(Gate, Key, N:1)
relate(Job, Gate, N:1)
usecase Unlock "解錠"
usecase Swing "開く"
usecase Submit "投入"
usecase Start "開始"
transitions(Unlock, Key.status, locked -> unlocked)
{back}transitions(Swing, Gate.status, shut -> open)
condition KeyOpen "鍵が開いている"
holds(KeyOpen, Key.status == unlocked)
applies_to(KeyOpen, Swing)
creates(Submit, Job)
transitions(Start, Job.status, waiting -> running)
condition GateOpen "門が開いている"
holds(GateOpen, Gate.status == open)
applies_to(GateOpen, Start)
property JobStarts eventually(Job.status == running).fair(Start)
"#
        )
    }

    /// The quotient of the job's sub-lifecycle with nothing observed: one class, never
    /// explored, that can loop exactly when some var of the sub-lifecycle does not only rise
    /// (docs/formal-verification.md, "WF_vars(Next) on a reduced cone", case 3). A property
    /// cone observes what its T side reads, so this clause runs only where a read is folded
    /// away, as in a cone of clinic-ops; the test clears `obs` to reach it directly.
    #[test]
    fn an_unobserved_sub_lifecycle_can_loop_unless_every_var_only_rises() {
        for key_cycles in [false, true] {
            let model = model_from(&model(key_cycles));
            let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
            let (sys, seeds) = ts.cone_system(&ts.property_cone(0), [ts.property_seed(0)]);
            let mut split = sys.split_with(&seeds, true);
            assert!(!split.s.is_empty(), "the job's cone has a sub-lifecycle");
            split.obs.clear();
            let ext = Extended::of(&sys, &split);
            assert!(ext.obs_local.is_empty());
            let cache = QuotientCache::new();
            let Ok(q) = Quotient::of(&ext, &sys, Caps::VERIFY, &cache, &mut false).0 else {
                panic!("one class");
            };
            assert_eq!(
                q.classes.reps.len(),
                1,
                "an unobserved sub-lifecycle is one class"
            );
            assert_eq!(
                q.classes.loops,
                vec![key_cycles],
                "the class can loop exactly when the key's status cycles"
            );
        }
    }

    /// A small deterministic generator, so a failing graph can be named by its seed.
    fn lcg(seed: &mut u64) -> u64 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *seed >> 33
    }

    /// The worklist partition is the one the sweeps of the reference compute, on random graphs
    /// with silent edges, self-loops, cycles, and rises.
    #[test]
    fn the_worklist_partition_is_the_partition_of_repeated_sweeps() {
        for seed0 in 0..400u64 {
            let mut seed = seed0;
            let n = 1 + (lcg(&mut seed) % 40) as usize;
            let silent: Vec<(u32, u32)> = (0..lcg(&mut seed) % (3 * n as u64 + 1))
                .map(|_| {
                    (
                        (lcg(&mut seed) % n as u64) as u32,
                        (lcg(&mut seed) % n as u64) as u32,
                    )
                })
                .collect();
            let rises: Vec<(u32, u32)> = (0..lcg(&mut seed) % (n as u64 + 1))
                .map(|_| {
                    (
                        (lcg(&mut seed) % n as u64) as u32,
                        (lcg(&mut seed) % n as u64) as u32,
                    )
                })
                .collect();
            let labels = 1 + lcg(&mut seed) % 4;
            let initial: Vec<u32> = {
                let raw: Vec<u64> = (0..n).map(|_| lcg(&mut seed) % labels).collect();
                let mut index: HashMap<u64, u32> = HashMap::new();
                raw.iter()
                    .map(|l| {
                        let len = index.len() as u32;
                        *index.entry(*l).or_insert(len)
                    })
                    .collect()
            };
            let new = quotient_blocks(n, &silent, &rises, &initial);
            let old = reference::quotient_blocks(n, &silent, &rises, &initial);
            assert!(
                reference::same_partition(&new, &old),
                "seed {seed0}: {new:?} vs {old:?}"
            );
            assert!(
                reference::stable(n, &silent, &rises, &initial, &new),
                "seed {seed0}: the worklist's partition is certified"
            );
        }
        let routes = ROUTES.with(std::cell::Cell::get);
        assert!(
            routes.iter().all(|r| *r > 0),
            "every route of quotient_blocks is taken: {routes:?}"
        );
    }

    /// Claims A8, A9: the certificate the reduction checks every partition against, and its
    /// twin, reject one that mixes labels, one where a state of a block reaches a block another
    /// cannot, and one where a state of a block rises into a block another does not.
    #[test]
    fn the_stability_certificate_rejects_a_partition_that_is_not_stable() {
        type Stable = fn(usize, &[(u32, u32)], &[(u32, u32)], &[u32], &[u32]) -> bool;
        let both: [Stable; 2] = [certificate::stable, reference::stable];
        for stable in both {
            // 0 -> 1 silently; 0 and 2 share a label, 1 has its own.
            let labels = [0, 1, 0];
            assert!(stable(3, &[(0, 1)], &[], &labels, &[0, 1, 2]));
            assert!(!stable(3, &[(0, 1)], &[], &labels, &[0, 1, 0]));
            assert!(!stable(3, &[], &[], &labels, &[0, 0, 0]));
            // A rise from 0 into 1 that 2 does not take.
            assert!(!stable(3, &[], &[(0, 1)], &labels, &[0, 1, 0]));
            assert!(stable(3, &[], &[(0, 1), (2, 1)], &labels, &[0, 1, 0]));
            // A silent cycle with no exit in a block whose other state leaves it.
            let labels = [0, 0, 0, 1];
            assert!(!stable(
                4,
                &[(0, 1), (1, 0), (2, 3)],
                &[],
                &labels,
                &[0, 0, 0, 1]
            ));
            // Block ids far past the states, and too few or too many of them.
            assert!(stable(3, &[(0, 1)], &[], &[0, 1, 0], &[9, 7_000_000, 5]));
            assert!(!stable(3, &[(0, 1)], &[], &[0, 1, 0], &[9, 7_000_000, 9]));
            assert!(!stable(3, &[], &[], &[0, 1, 0], &[0, 1]));
        }
    }

    /// Claim A8: the certificate's verdict is its twin's, `reference::stable`, on random
    /// graphs with silent edges, self-loops, cycles and rises, on the coarsest partition and on
    /// partitions near it and far from it, stable or not.
    #[test]
    fn the_certificate_gives_the_verdict_of_its_twin() {
        let mut verdicts = [0usize; 2];
        for seed0 in 0..600u64 {
            let mut seed = seed0;
            let n = 1 + (lcg(&mut seed) % 30) as usize;
            let pairs = |m: u64, seed: &mut u64| -> Vec<(u32, u32)> {
                (0..lcg(seed) % (m + 1))
                    .map(|_| ((lcg(seed) % n as u64) as u32, (lcg(seed) % n as u64) as u32))
                    .collect()
            };
            let silent = pairs(3 * n as u64, &mut seed);
            let rises = pairs(n as u64, &mut seed);
            let labels = 1 + lcg(&mut seed) % 3;
            let initial: Vec<u32> = (0..n).map(|_| (lcg(&mut seed) % labels) as u32).collect();
            let coarsest = quotient_blocks(n, &silent, &rises, &initial);
            let mut candidates = vec![coarsest.clone()];
            // Two blocks merged, a state moved to a block of its own, and one moved to
            // another block.
            let (a, b) = (lcg(&mut seed) % n as u64, lcg(&mut seed) % n as u64);
            let (ba, bb) = (coarsest[a as usize], coarsest[b as usize]);
            candidates.push(
                coarsest
                    .iter()
                    .map(|x| if *x == bb { ba } else { *x })
                    .collect(),
            );
            let mut alone = coarsest.clone();
            alone[a as usize] = n as u32 + 3;
            candidates.push(alone);
            let mut moved = coarsest.clone();
            moved[a as usize] = bb;
            candidates.push(moved);
            // The identity, the labels themselves, and a random partition.
            candidates.push((0..n as u32).collect());
            candidates.push(initial.clone());
            let k = 1 + lcg(&mut seed) % 4;
            candidates.push((0..n).map(|_| (lcg(&mut seed) % k) as u32).collect());
            for blocks in candidates {
                let want = reference::stable(n, &silent, &rises, &initial, &blocks);
                assert_eq!(
                    certificate::stable(n, &silent, &rises, &initial, &blocks),
                    want,
                    "seed {seed0}: {blocks:?}"
                );
                verdicts[usize::from(want)] += 1;
            }
        }
        assert!(
            verdicts.iter().all(|v| *v > 500),
            "both verdicts are tried often: {verdicts:?}"
        );
    }

    /// Claim A9: the second reading of (B2), the marking the sweeps' partition is certified
    /// with besides `stable`, accepts a partition no sweep splits and rejects one a sweep does:
    /// a state that reaches another block when its block-mate does not, also through a path
    /// inside the block, and a silent cycle with no exit beside a state that leaves.
    #[test]
    fn the_marking_rejects_a_partition_a_sweep_splits() {
        let splits_nothing = reference::marking_splits_nothing;
        assert!(splits_nothing(3, &[(0, 1)], &[0, 1, 2]));
        assert!(!splits_nothing(3, &[(0, 1)], &[0, 1, 0]));
        // 2 -> 0 -> 1: 2 reaches block 1 through 0, inside block 0.
        assert!(splits_nothing(3, &[(2, 0), (0, 1)], &[0, 1, 0]));
        assert!(!splits_nothing(4, &[(2, 0), (0, 1)], &[0, 1, 0, 0]));
        assert!(!splits_nothing(4, &[(0, 1), (1, 0), (2, 3)], &[0, 0, 0, 1]));
        // Self-loops are no edge out.
        assert!(splits_nothing(2, &[(0, 0), (1, 1)], &[0, 0]));
        // An edge past the run's states.
        assert!(!splits_nothing(2, &[(0, 2)], &[0, 0]));
    }

    /// Claims A8, A9, end to end: when the worklist's partition fails its certificate and the
    /// sweeps' fails it too (both planted to one block, `sweeps_certified`), the cone is decided
    /// unreduced.
    #[test]
    fn a_fallback_partition_that_fails_its_certificate_leaves_the_cone_unreduced() {
        use crate::lifecycle::explore::symmetry::witnesses::dropping;
        let caps = Caps::new(usize::MAX, 200_000);
        let mut fell_back = 0;
        for key_cycles in [false, true] {
            let ts = TransitionSystem::build(
                &model_from(&model(key_cycles)),
                Bounds::VERIFY,
                &Scope::ALL,
            )
            .ts;
            for t in ts.targets() {
                let (sys, seeds) = ts.cone_system(&ts.target_cone(t), [ts.target_seed(t)]);
                let reduced = sys.reduced(&seeds, caps);
                let planted = dropping("sweeps_certified", || sys.reduced(&seeds, caps));
                if reduced.reduction().is_some_and(|r| r.reps.len() > 1) {
                    fell_back += 1;
                    assert!(planted == sys, "{t:?}: the cone is decided unreduced");
                }
            }
        }
        assert!(fell_back > 0, "a reduced cone falls back");
    }
}
