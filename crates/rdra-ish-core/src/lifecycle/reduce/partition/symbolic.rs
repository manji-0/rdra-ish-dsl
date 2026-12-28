//! The symbolic route of `Classes::of` (docs/design/symbolic-engine.md, "Stage 3: the
//! partition"): the classes of an S past `s_symbolic_states()` states read off the engine's
//! set, and the `shadow` twin that holds them to the explicit classes.

use super::*;
use crate::lifecycle::WorkBudget;

/// Why `Classes::symbolic` gave no classes, and so how S runs instead.
pub(super) enum Fallback {
    /// The cost guard stopped the engine or the refinement: S runs as the route's next stage
    /// says (`Classes::of`).
    Cost,
    /// S runs explicitly without a cap. `crowded`: the pool refused the engine within its
    /// room, which others held, so the classes of the explicit run are not to be cached.
    /// `work`: the engine stopped at its work budget, having counted this many states of S.
    Explicit { crowded: bool, work: Option<u128> },
}

/// What `Classes::within_costly` made of an S.
pub(super) enum Cheap {
    /// Its classes, or why it has none, and whether a cap stopped it, as `Classes::symbolic`
    /// gives them.
    Classified(Classified, bool),
    /// Its complete explicit run, whose graph gives the classes.
    Ran(Arc<ComponentRun>, Watched),
}

impl Classes {
    /// The first stages of the route of an S of more than `above` states (`Classes::of`), the
    /// engine under its cost guard and then explicit BFS, each held to `most`:
    /// `Classified::Costly` where neither ends within it. BFS runs also where the engine spent
    /// `most` on an S it has not counted past that: its classes then serve every cone that
    /// reduces by it. A stop at the memory limit is `Costly` too, and is not cached, since it
    /// may depend on what runs beside.
    pub(super) fn within_costly(
        ext: &Extended,
        sub: &TransitionSystem,
        above: u128,
        caps: Caps,
        most: WorkBudget,
        run_of: &impl Fn(Caps) -> (Arc<ComponentRun>, Watched),
        cache: &QuotientCache,
    ) -> Cheap {
        let held = Caps {
            work: Some(most),
            ..caps
        };
        match Self::symbolic(ext, sub, above, held, true, cache) {
            Ok((Classified::OverWork, _)) => return Cheap::Classified(Classified::Costly, false),
            Ok((classified, capped)) => return Cheap::Classified(classified, capped),
            Err(Fallback::Cost) => {}
            Err(Fallback::Explicit {
                work: Some(counted),
                ..
            }) if counted <= most.units() => {}
            Err(Fallback::Explicit { crowded, work }) => {
                return Cheap::Classified(Classified::Costly, crowded || work.is_none())
            }
        }
        let most = usize::try_from(most.units()).unwrap_or(usize::MAX);
        let (run, seen) = run_of(Caps {
            states: caps.states.min(most),
            ..caps
        });
        if run.complete {
            return Cheap::Ran(run, seen);
        }
        let at_cap =
            (run.diags.iter()).any(|d| matches!(d.diag, StateDiag::StateCapReached { .. }));
        Cheap::Classified(Classified::Costly, !at_cap)
    }

    /// The classes of S read off the engine's set (`of_symbolic`), when the engine finishes S,
    /// counts more than `above` states, and the refinement finishes; `Err` otherwise, and S
    /// runs explicitly. With the flag, whether a cap stopped it: past `caps.states` states S
    /// reduces nothing, as its explicit run would stop there. A partition past the classes
    /// `TLA_CELL_BUDGET` allows is `TooLarge` as soon as a round has that many blocks. The
    /// rule reads counts alone, so it takes the same route on every machine, in a pool of the
    /// same room: the engine's structures are charged to `caps.memory`. The `Err` flag says
    /// whether the pool refused the engine within its room, which others held: the classes
    /// of the explicit run then depend on what ran beside, so they are not to be cached, and
    /// the cone runs again alone (`memory::watch`). An S the engine gave up on for another key
    /// is not tried again (`QuotientCache::unlearned`).
    pub(super) fn symbolic(
        ext: &Extended,
        sub: &TransitionSystem,
        above: u128,
        caps: Caps,
        guard: bool,
        cache: &QuotientCache,
    ) -> Result<(Classified, bool), Fallback> {
        use crate::lifecycle::symbolic::{self, NoPartition};
        let cells = key_cells(ext, sub);
        let started = std::time::Instant::now();
        let most_blocks = TLA_CELL_BUDGET / ext.obs_local.len().max(1);
        let (got, seen) = cache.unlearned(sub, caps, guard, || {
            symbolic::s_partition_within(
                sub,
                &cells,
                &ext.rise,
                (above, caps.states as u128, most_blocks),
                caps,
                guard,
            )
        });
        let refined = started.elapsed();
        let stats = std::env::var_os("RDRA_ISH_SYMBOLIC_STATS").is_some();
        // The read makes maps too (`SymPartition::stopped`): a store that stops there stops
        // the route as the refinement's would, and the read is watched for the same reason.
        let (got, seen) = match got {
            Ok(mut sym) => {
                let _label = crate::perf::label("S symbolic");
                let (classified, read) =
                    crate::memory::watch(|| Self::of_symbolic(ext, sub, &mut sym));
                (classified.map(|c| (c, sym.count)), read)
            }
            Err(why) => (Err(why), seen),
        };
        let (classified, count) = match got {
            Ok(got) => got,
            Err(why) => {
                // A pool this cone filled alone stops S where the most nodes a store numbers
                // stopped it before `--memory` bounded the stores: past `MOST_STATES` states,
                // where an explicit run of S stops too.
                let why = match why {
                    NoPartition::Memory(n)
                        if n > crate::lifecycle::MOST_STATES as u128 && !seen.crowded =>
                    {
                        NoPartition::PastBfs(n)
                    }
                    why => why,
                };
                if stats {
                    let states = match why {
                        NoPartition::Work(_) | NoPartition::Unlearned(_)
                            if why.name() == "limit" =>
                        {
                            String::new()
                        }
                        NoPartition::Work(n)
                        | NoPartition::Unlearned(n)
                        | NoPartition::Small(n)
                        | NoPartition::OverCap(n)
                        | NoPartition::PastBfs(n) => {
                            format!(" states={n}")
                        }
                        _ => String::new(),
                    };
                    eprintln!(
                        "symbolic-partition: no route why={}{states} ms={:.1}{}",
                        why.name(),
                        refined.as_secs_f64() * 1e3,
                        symbolic::last_held()
                    );
                }
                let explicit = |crowded| {
                    Err(Fallback::Explicit {
                        crowded,
                        work: None,
                    })
                };
                return match why {
                    NoPartition::OverCap(_) => Ok((Classified::Nothing, true)),
                    // The explicit run of S stops at `MOST_STATES`, and the cone runs unreduced
                    // (`Classes::of`).
                    NoPartition::PastBfs(_) => Ok((Classified::Nothing, true)),
                    NoPartition::Work(n) | NoPartition::Unlearned(n)
                        if n > symbolic::Room::of(caps).most_states(sub, true) as u128 =>
                    {
                        Ok((Classified::OverWork, true))
                    }
                    NoPartition::Work(n) | NoPartition::Unlearned(n) => Err(Fallback::Explicit {
                        crowded: false,
                        work: Some(n),
                    }),
                    NoPartition::TooLarge => Ok((Classified::TooLarge, false)),
                    NoPartition::Memory(_) => explicit(seen.crowded),
                    NoPartition::Cost => Err(Fallback::Cost),
                    NoPartition::Limit
                    | NoPartition::Small(_)
                    | NoPartition::Uncertified(_)
                    | NoPartition::Bug(_) => explicit(false),
                };
            }
        };
        // The set and the partition's stores went with the read, before the stats line, which
        // tells what they held at most.
        if stats {
            let classes = match &classified {
                Classified::Classes(c) => c.reps.len().to_string(),
                Classified::Nothing | Classified::OverWork | Classified::Costly => "nothing".into(),
                Classified::TooLarge => "too_large".into(),
                Classified::Untrusted => "untrusted".into(),
            };
            eprintln!(
                "symbolic-partition: states={count} classes={classes} refine_ms={:.0} read_ms={:.0}{}",
                refined.as_secs_f64() * 1e3,
                (started.elapsed() - refined).as_secs_f64() * 1e3,
                symbolic::last_held()
            );
        }
        Ok((classified, false))
    }

    /// The classes read off `sym`, the symbolic partition of `sub`'s states: numbered in the
    /// order of each block's least row in the engine's level order, which is its
    /// representative. The same classes as the explicit run's, with other numbers and
    /// representatives. A rise of a representative that enters two classes under the same
    /// inputs makes it `Untrusted`, as in `draft`. `Err` when the partition's stores stopped
    /// while the loop marks were read (`SymPartition::stopped`).
    pub(super) fn of_symbolic(
        ext: &Extended,
        sub: &TransitionSystem,
        sym: &mut crate::lifecycle::symbolic::partition::SymPartition,
    ) -> Result<Classified, crate::lifecycle::symbolic::NoPartition> {
        let raw = &ext.system;
        let n = usize::try_from(sym.count).expect("a count of S states fits usize");
        if !sub.reduction().is_some_and(|r| r.shrinks()) && sym.blocks == n {
            return Ok(Classified::Nothing);
        }
        let reps_of = sym.reps(sub.width);
        let mut class_of_block: HashMap<u32, u32> = HashMap::new();
        let mut reps: Vec<Box<[u8]>> = Vec::new();
        let mut class_of: FastMap<Box<[u8]>, u32> = FastMap::default();
        for (b, st) in reps_of {
            let c = id32(reps.len());
            class_of_block.insert(b, c);
            class_of.insert(st.clone(), c);
            reps.push(st);
        }
        if reps.len().saturating_mul(ext.obs_local.len()) > TLA_CELL_BUDGET {
            return Ok(Classified::TooLarge);
        }
        let class = |sym: &crate::lifecycle::symbolic::partition::SymPartition, st: &[u8]| {
            class_of_block[&sym.block(st)]
        };
        let mut init: HashMap<Box<[u8]>, u32> = HashMap::new();
        for st in raw.initial_states() {
            let canonical = match sub.reduction() {
                Some(inner) => inner
                    .canonical_initial(sub, &st)
                    .expect("an initial S state canonicalizes"),
                None => st.clone(),
            };
            init.insert(st.0.clone(), class(sym, &canonical.0));
        }
        let mut moves: Vec<Vec<ClassMove>> = vec![Vec::new(); reps.len()];
        let mut seen: BTreeSet<(u32, ActId, Box<[u8]>, u32)> = BTreeSet::new();
        // Each pair may add a move and an entry of `seen`, each with its params boxed and each
        // at most twice its size, in a vector that doubles and in a B-tree's half-full nodes:
        // charged before they are added, to the meter the partition is charged to.
        let pair = size_of::<ClassMove>() + size_of::<(u32, ActId, Box<[u8]>, u32)>();
        let refused = |sym: &crate::lifecycle::symbolic::partition::SymPartition| {
            let stop = sym.stopped().expect("a refusal stops the partition");
            crate::lifecycle::symbolic::NoPartition::of(stop, sym.count)
        };
        for (act, params, pairs) in sym.moves() {
            if !sym.hold(2 * pairs.len(), pair, params.len()) {
                return Err(refused(sym));
            }
            for (p, q) in pairs {
                let (x, y) = (class_of_block[&p], class_of_block[&q]);
                if seen.insert((x, act, params.clone(), y)) {
                    moves[x as usize].push((act, params.clone(), y));
                }
            }
        }
        let mut rises: BTreeMap<(u32, Box<[u8]>), u32> = BTreeMap::new();
        let mut rise_function = true;
        for (c, rep) in reps.iter().enumerate() {
            // Each successor may add an entry of `rises`, as `seen`'s, its inputs at most a
            // state's width.
            let nexts = sym.rise_successors(rep);
            let entry = size_of::<((u32, Box<[u8]>), u32)>();
            if !sym.hold(nexts.len(), 2 * entry, sub.width) {
                return Err(refused(sym));
            }
            for next in nexts {
                let inputs = sub
                    .project(
                        crate::lifecycle::expr::StateSlice::new(&next),
                        &ext.inputs_local,
                    )
                    .0;
                let to = class(sym, &next);
                let was = rises.insert((id32(c), inputs), to);
                rise_function &= was.is_none_or(|w| w == to);
            }
        }
        if !rise_function {
            eprintln!(
                "warning: a rise of the symbolic partition is no function of its inputs; deciding the cone unreduced (a tool bug)"
            );
            return Ok(Classified::Untrusted);
        }
        let mut loops = vec![false; reps.len()];
        if s_cycles(ext) {
            for b in sym.cycle_blocks() {
                loops[class_of_block[&b] as usize] = true;
            }
            // A class can loop when one of its rows sits in an inner class that can (as
            // `divergence` reads it): the inner key reads its spans, and its bits read vars
            // that may lie outside them (`Reduction::class_cells`).
            if let Some(inner) = (sub.reduction()).filter(|inner| inner.loops.iter().any(|l| *l)) {
                let cells = inner.class_cells(sub);
                let keep = |vals: &[u8]| {
                    let mut row = vec![0u8; sub.width];
                    for (c, v) in cells.iter().zip(vals) {
                        row[*c] = *v;
                    }
                    (inner.class(sub, crate::lifecycle::expr::StateSlice::new(&row)))
                        .is_some_and(|c| inner.can_loop(c))
                };
                for b in sym.blocks_where(&cells, &keep) {
                    loops[class_of_block[&b] as usize] = true;
                }
            }
        }
        if let Some(stop) = sym.stopped() {
            return Err(crate::lifecycle::symbolic::NoPartition::of(stop, sym.count));
        }
        let classes = reps.len();
        let divergence = Divergence {
            classes,
            looping: loops.iter().filter(|l| **l).count(),
            ..Divergence::default()
        };
        Ok(Classified::Classes(Arc::new(Classes {
            reps,
            class_of,
            init,
            moves,
            rises,
            inner: sub.reduction.clone(),
            states: n,
            loops,
            divergence,
            basis: Some(Arc::new(Basis::set())),
        })))
    }

    /// The `shadow` twin of the symbolic route (docs/design/symbolic-engine.md, "Stage 3: the
    /// partition"): the classes the route reads off the engine's set of `sub` are `explicit`,
    /// the classes read off `run`, with `class` each run state's class, once each symbolic
    /// class is mapped to the explicit class of its block. Panics naming the call otherwise.
    /// A run past `reference::SHADOW_CAP` states is skipped; one the engine or the refinement
    /// gives up on has nothing to compare.
    #[cfg(all(feature = "shadow", not(test)))]
    pub(super) fn symbolic_twin(
        ext: &Extended,
        sub: &TransitionSystem,
        run: &ComponentRun,
        explicit: &Classes,
        class: &[u32],
    ) {
        use crate::shadow::{compared, skipped, Skip, Twin};
        let n = run.states.len();
        if n > reference::SHADOW_CAP {
            skipped(Twin::SymbolicPartition, Skip::OverCap);
            return;
        }
        let cells = key_cells(ext, sub);
        let at = || format!("{n} states, {} classes", explicit.reps.len());
        use crate::lifecycle::symbolic::NoPartition;
        let all = crate::lifecycle::symbolic::s_partition(
            sub,
            &cells,
            &ext.rise,
            0,
            u128::MAX,
            usize::MAX,
            None,
        );
        let mut sym = match all {
            Ok(sym) => sym,
            Err(
                NoPartition::Limit
                | NoPartition::Work(_)
                | NoPartition::Unlearned(_)
                | NoPartition::Cost
                | NoPartition::Small(_)
                | NoPartition::OverCap(_)
                | NoPartition::TooLarge
                | NoPartition::Memory(_),
            ) => {
                return skipped(Twin::SymbolicPartition, Skip::Stopped)
            }
            Err(NoPartition::Bug(why)) => panic!(
                "shadow: symbolic::partition: the engine gave up on S, which explicit BFS completed ({}): {why}",
                at()
            ),
            Err(NoPartition::Uncertified(why)) => panic!(
                "shadow: symbolic::partition: the engine's set of S fails its certificate ({}): {why:?}",
                at()
            ),
            Err(NoPartition::PastBfs(seen)) => panic!(
                "shadow: symbolic::partition: the engine saw {seen} S states, past what explicit BFS numbers, which completed ({})",
                at()
            ),
        };
        assert!(
            sym.count == n as u128,
            "shadow: symbolic::partition: the engine counts {} S states, the run {}",
            sym.count,
            at()
        );
        let got = match Self::of_symbolic(ext, sub, &mut sym) {
            Ok(Classified::Classes(got)) => got,
            Err(_) => return skipped(Twin::SymbolicPartition, Skip::Stopped),
            Ok(_) => panic!(
                "shadow: symbolic::partition: no classes from the set ({})",
                at()
            ),
        };
        // Each symbolic class's explicit class, through the blocks of the run's states.
        let mut to: Vec<Option<u32>> = vec![None; got.reps.len()];
        let mut back: Vec<Option<u32>> = vec![None; explicit.reps.len()];
        let block_class: HashMap<u32, u32> = (got.reps.iter().enumerate())
            .map(|(c, r)| (sym.block(r), id32(c)))
            .collect();
        let mut row = vec![0u8; run.states.width()];
        for (i, &c) in class.iter().enumerate() {
            run.states.read_into(i, &mut row);
            let s = *block_class.get(&sym.block(&row)).unwrap_or_else(|| {
                panic!(
                    "shadow: symbolic::partition: state {i} is in no block ({})",
                    at()
                )
            });
            let (a, b) = (
                *to[s as usize].get_or_insert(c),
                *back[c as usize].get_or_insert(s),
            );
            assert!(
                a == c && b == s,
                "shadow: symbolic::partition: state {i} is in explicit class {c} and symbolic class {s}, which other states map elsewhere ({})",
                at()
            );
        }
        assert!(
            got.reps.len() == explicit.reps.len() && to.iter().all(Option::is_some),
            "shadow: symbolic::partition: {} symbolic classes, {} explicit ({})",
            got.reps.len(),
            explicit.reps.len(),
            at()
        );
        let map = |c: u32| to[c as usize].expect("every class mapped");
        let init: HashMap<Box<[u8]>, u32> = (got.init.iter())
            .map(|(k, c)| (k.clone(), map(*c)))
            .collect();
        assert!(
            init == explicit.init,
            "shadow: symbolic::partition: init differs ({})",
            at()
        );
        let moves = |m: &[Vec<ClassMove>],
                     f: &dyn Fn(u32) -> u32|
         -> BTreeSet<(u32, ActId, Box<[u8]>, u32)> {
            (m.iter().enumerate())
                .flat_map(|(x, ms)| {
                    ms.iter()
                        .map(move |(a, p, y)| (f(id32(x)), *a, p.clone(), f(*y)))
                })
                .collect()
        };
        assert!(
            moves(&got.moves, &map) == moves(&explicit.moves, &|c| c),
            "shadow: symbolic::partition: the class moves differ ({})",
            at()
        );
        let rises: BTreeMap<(u32, Box<[u8]>), u32> = (got.rises.iter())
            .map(|((c, i), to)| ((map(*c), i.clone()), map(*to)))
            .collect();
        assert!(
            rises == explicit.rises,
            "shadow: symbolic::partition: the rises differ ({})",
            at()
        );
        let mut loops = vec![false; explicit.loops.len()];
        for (c, l) in got.loops.iter().enumerate() {
            loops[map(id32(c)) as usize] = *l;
        }
        assert!(
            loops == explicit.loops,
            "shadow: symbolic::partition: the loop marks differ ({})",
            at()
        );
        compared(Twin::SymbolicPartition);
    }
}

/// The cells of `sub` that hold `obs` and the inputs, which label S's states.
pub(in crate::lifecycle::reduce) fn key_cells(
    ext: &Extended,
    sub: &TransitionSystem,
) -> Vec<usize> {
    let key_vars: VarSet = ext.obs_local.union(&ext.inputs_local).copied().collect();
    (key_vars.iter())
        .flat_map(|v| {
            let at = sub.offset(*v);
            at..at + sub.slots_of(&sub.var(*v).kind)
        })
        .collect()
}
