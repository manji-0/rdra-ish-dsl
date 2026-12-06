//! The symbolic route of `Classes::of` (docs/design/symbolic-engine.md, "Stage 3: the
//! partition"): the classes of an S past `s_symbolic_states()` states read off the engine's
//! set, and the `shadow` twin that holds them to the explicit classes.

use super::*;

impl Classes {
    /// The classes of S read off the engine's set (`of_symbolic`), when the engine finishes S,
    /// counts more than `above` states, and the refinement finishes; `None` otherwise, and S
    /// runs explicitly. The rule reads counts alone, so it takes the same route on every
    /// machine.
    pub(super) fn symbolic(
        ext: &Extended,
        sub: &TransitionSystem,
        above: u128,
    ) -> Option<Classified> {
        use crate::lifecycle::symbolic;
        let cells = key_cells(ext, sub);
        let started = std::time::Instant::now();
        let got = symbolic::s_partition(sub, &cells, &ext.rise, above);
        let refined = started.elapsed();
        let stats = std::env::var_os("RDRA_ISH_SYMBOLIC_STATS").is_some();
        let mut sym = match got {
            Ok(sym) => sym,
            Err(why) => {
                if stats {
                    let states = match why {
                        symbolic::NoPartition::Small(n) => format!(" states={n}"),
                        _ => String::new(),
                    };
                    eprintln!(
                        "symbolic-partition: explicit why={}{states} ms={:.1}",
                        why.name(),
                        refined.as_secs_f64() * 1e3
                    );
                }
                return None;
            }
        };
        let _label = crate::perf::label("S symbolic");
        let classified = Self::of_symbolic(ext, sub, &mut sym);
        if stats {
            let classes = match &classified {
                Classified::Classes(c) => c.reps.len().to_string(),
                Classified::Nothing => "nothing".into(),
                Classified::TooLarge => "too_large".into(),
                Classified::Untrusted => "untrusted".into(),
            };
            eprintln!(
                "symbolic-partition: states={} classes={classes} refine_ms={:.0} read_ms={:.0}",
                sym.count,
                refined.as_secs_f64() * 1e3,
                (started.elapsed() - refined).as_secs_f64() * 1e3
            );
        }
        Some(classified)
    }

    /// The classes read off `sym`, the symbolic partition of `sub`'s states: numbered in the
    /// order of each block's least row in the engine's level order, which is its
    /// representative. The same classes as the explicit run's, with other numbers and
    /// representatives. A rise of a representative that enters two classes under the same
    /// inputs makes it `Untrusted`, as in `draft`.
    pub(super) fn of_symbolic(
        ext: &Extended,
        sub: &TransitionSystem,
        sym: &mut crate::lifecycle::symbolic::partition::SymPartition,
    ) -> Classified {
        let raw = &ext.system;
        let n = usize::try_from(sym.count).expect("a count of S states fits usize");
        if !sub.reduction().is_some_and(|r| r.shrinks()) && sym.blocks == n {
            return Classified::Nothing;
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
            return Classified::TooLarge;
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
        for (act, params, pairs) in sym.moves() {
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
            for next in sym.rise_successors(rep) {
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
            return Classified::Untrusted;
        }
        let mut loops = vec![false; reps.len()];
        if s_cycles(ext) {
            for b in sym.cycle_blocks() {
                loops[class_of_block[&b] as usize] = true;
            }
            // A class can loop when one of its rows sits in an inner class that can (as
            // `divergence` reads it): the inner key reads the inner S cells and the bits, which
            // read the inner inputs.
            if let Some(inner) = (sub.reduction()).filter(|inner| inner.loops.iter().any(|l| *l)) {
                let mut cells: Vec<usize> = (inner.runs.key.iter())
                    .flat_map(|&(at, w)| at..at + w)
                    .chain(inner.inputs.iter().flat_map(|v| {
                        let at = sub.offset(*v);
                        at..at + sub.slots_of(&sub.var(*v).kind)
                    }))
                    .collect();
                cells.sort_unstable();
                cells.dedup();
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
        let classes = reps.len();
        let divergence = Divergence {
            classes,
            looping: loops.iter().filter(|l| **l).count(),
            ..Divergence::default()
        };
        Classified::Classes(Arc::new(Classes {
            reps,
            class_of,
            init,
            moves,
            rises,
            inner: sub.reduction.clone(),
            states: n,
            loops,
            divergence,
            up_to_h: false,
        }))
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
        let mut sym = match crate::lifecycle::symbolic::s_partition(sub, &cells, &ext.rise, 0) {
            Ok(sym) => sym,
            Err(NoPartition::Limit | NoPartition::Small(_)) => {
                return skipped(Twin::SymbolicPartition, Skip::Stopped)
            }
            Err(NoPartition::Bug(why)) => panic!(
                "shadow: symbolic::partition: the engine gave up on S, which explicit BFS completed ({}): {why}",
                at()
            ),
        };
        assert!(
            sym.count == n as u128,
            "shadow: symbolic::partition: the engine counts {} S states, the run {}",
            sym.count,
            at()
        );
        let Classified::Classes(got) = Self::of_symbolic(ext, sub, &mut sym) else {
            panic!(
                "shadow: symbolic::partition: no classes from the set ({})",
                at()
            );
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
pub(super) fn key_cells(ext: &Extended, sub: &TransitionSystem) -> Vec<usize> {
    let key_vars: VarSet = ext.obs_local.union(&ext.inputs_local).copied().collect();
    (key_vars.iter())
        .flat_map(|v| {
            let at = sub.offset(*v);
            at..at + sub.slots_of(&sub.var(*v).kind)
        })
        .collect()
}
