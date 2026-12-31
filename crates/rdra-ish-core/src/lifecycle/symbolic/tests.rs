use std::collections::{BTreeSet, VecDeque};

use super::certify::{certify, Failed};
use super::learn::{every_binding, reach, reach_with, Budget, GaveUp, Order, Refine, SPLIT_AT};
use super::mdd::{Mdd, EMPTY, ONE};
use super::read::View;
use super::saturate::{Rels, Sat};
use crate::lifecycle::tests::{assert_keys_partition, in_shard, shards};
use crate::lifecycle::{Bounds, Caps, Scope, TransitionSystem};

/// A pseudo-random number below `n`, from `seed`, which it moves on.
fn below(seed: &mut u64, n: usize) -> usize {
    *seed = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    ((*seed >> 33) % n as u64) as usize
}

/// Every row of `doms` (one value per level, from the top down).
fn every_row(doms: &[usize]) -> Vec<Vec<u8>> {
    doms.iter().fold(vec![vec![]], |rows, &d| {
        rows.into_iter()
            .flat_map(|r| {
                (0..d).map(move |v| {
                    let mut r = r.clone();
                    r.push(v as u8);
                    r
                })
            })
            .collect()
    })
}

/// A relation over a support of levels: from each row of tuples, the read values to the
/// written ones. `None` reads any value.
type Rel = (Vec<usize>, Vec<Vec<(Option<u8>, u8)>>);

/// Each row `rel` steps `row` to, rows given from the top down over `k` levels.
fn steps(rel: &Rel, row: &[u8], k: usize) -> Vec<Vec<u8>> {
    let (levels, tuples) = rel;
    (tuples.iter())
        .filter(|t| {
            (levels.iter().zip(t.iter())).all(|(&l, &(x, _))| x.is_none_or(|x| row[k - 1 - l] == x))
        })
        .map(|t| {
            let mut next = row.to_vec();
            for (&l, &(_, y)) in levels.iter().zip(t.iter()) {
                next[k - 1 - l] = y;
            }
            next
        })
        .collect()
}

/// The rows the explicit closure of `inits` under `rels` reaches.
fn closure(inits: &[Vec<u8>], rels: &[Rel], k: usize) -> BTreeSet<Vec<u8>> {
    let mut seen: BTreeSet<Vec<u8>> = inits.iter().cloned().collect();
    let mut queue: VecDeque<Vec<u8>> = inits.iter().cloned().collect();
    while let Some(row) = queue.pop_front() {
        for rel in rels {
            for next in steps(rel, &row, k) {
                if seen.insert(next.clone()) {
                    queue.push_back(next);
                }
            }
        }
    }
    seen
}

/// Saturation reaches what an explicit closure reaches, on random relations over random
/// domains: the same count, and the same rows.
#[test]
fn saturation_reaches_the_explicit_closure() {
    let mut seed = 7u64;
    for case in 0..300 {
        let k = 1 + below(&mut seed, 5);
        let doms: Vec<usize> = (0..k).map(|_| 1 + below(&mut seed, 3)).collect();
        let mut rels: Vec<Rel> = Vec::new();
        for _ in 0..1 + below(&mut seed, 4) {
            let mut levels: Vec<usize> = (0..k).filter(|_| below(&mut seed, 2) == 0).collect();
            if levels.is_empty() {
                levels.push(below(&mut seed, k));
            }
            levels.reverse();
            let mut tuples: Vec<Vec<(Option<u8>, u8)>> = (0..1 + below(&mut seed, 4))
                .map(|_| {
                    (levels.iter())
                        .map(|&l| {
                            let d = doms[l];
                            let x = (below(&mut seed, 4) > 0).then(|| below(&mut seed, d) as u8);
                            (x, below(&mut seed, d) as u8)
                        })
                        .collect()
                })
                .collect();
            tuples.sort_unstable();
            tuples.dedup();
            rels.push((levels, tuples));
        }
        // Rows hold the top level first; `doms` is per level, level 0 the bottom.
        let top_down: Vec<usize> = doms.iter().rev().copied().collect();
        let all = every_row(&top_down);
        let inits: Vec<Vec<u8>> = (0..1 + below(&mut seed, 2))
            .map(|_| all[below(&mut seed, all.len())].clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let want = closure(&inits, &rels, k);

        let mut m = Mdd::new(doms.clone());
        let start = m.of_rows(&inits.iter().map(Vec::as_slice).collect::<Vec<_>>());
        let mut r = Rels::new();
        let roots: Vec<u32> = rels.iter().map(|(levels, t)| r.build(t, levels)).collect();
        let got = Sat::new(&r, &roots, k, None).saturate(&mut m, start);
        assert_eq!(
            m.count(got),
            Some(want.len() as u128),
            "case {case}: {rels:?} from {inits:?}"
        );
        let rows: BTreeSet<Vec<u8>> = m.rows(got).into_iter().collect();
        assert_eq!(rows, want, "case {case}");
        for row in &all {
            assert_eq!(
                m.contains(got, row),
                want.contains(row),
                "case {case}: {row:?}"
            );
        }
    }
}

/// A random relation over a random support of `doms`' levels, from the top down.
fn random_rel(seed: &mut u64, doms: &[usize]) -> Rel {
    let k = doms.len();
    let mut levels: Vec<usize> = (0..k).filter(|_| below(seed, 2) == 0).collect();
    if levels.is_empty() {
        levels.push(below(seed, k));
    }
    levels.reverse();
    let mut tuples: Vec<Vec<(Option<u8>, u8)>> = (0..1 + below(seed, 6))
        .map(|_| {
            (levels.iter())
                .map(|&l| {
                    let d = doms[l];
                    let x = (below(seed, 4) > 0).then(|| below(seed, d) as u8);
                    (x, below(seed, d) as u8)
                })
                .collect()
        })
        .collect();
    tuples.sort_unstable();
    tuples.dedup();
    (levels, tuples)
}

/// The merge of relations (`Rels::merge`) steps as each of them does, whatever their supports,
/// and so does the union of relations over one support (`Rels::unite`): saturation under it
/// reaches the explicit closure, on random relations over random domains.
#[test]
fn a_merge_makes_the_moves_of_each_relation() {
    let mut seed = 13u64;
    for case in 0..500 {
        let k = 1 + below(&mut seed, 5);
        let doms: Vec<usize> = (0..k).map(|_| 1 + below(&mut seed, 3)).collect();
        let rels: Vec<Rel> = (0..1 + below(&mut seed, 4))
            .map(|_| random_rel(&mut seed, &doms))
            .collect();
        let top_down: Vec<usize> = doms.iter().rev().copied().collect();
        let all = every_row(&top_down);
        let init = all[below(&mut seed, all.len())].clone();
        let mut r = Rels::new();
        let (mut unite, mut merge) = Default::default();
        // The first relation's tuples in two halves, united.
        let (levels, tuples) = rels[0].clone();
        let (a, b) = tuples.split_at(tuples.len() / 2);
        let first = match a {
            [] => r.build(b, &levels),
            _ => {
                let (a, b) = (r.build(a, &levels), r.build(b, &levels));
                r.unite(a, b, &mut unite)
            }
        };
        let merged = rels[1..].iter().fold(first, |acc, (levels, t)| {
            let next = r.build(t, levels);
            r.merge(acc, next, &doms, &mut merge)
        });
        let want = closure(std::slice::from_ref(&init), &rels, k);
        let mut m = Mdd::new(doms.clone());
        let start = m.of_rows(&[&init]);
        let got = Sat::new(&r, &[merged], k, None).saturate(&mut m, start);
        let rows: BTreeSet<Vec<u8>> = m.rows(got).into_iter().collect();
        assert_eq!(rows, want, "case {case}: {rels:?} from {init:?}");
    }
}

/// The join of two relations (`Rels::conjoin`) makes the moves of the explicit join of their
/// tuples, each level stepped by the relations whose support holds it: saturation under it
/// reaches the explicit closure, on random relations over random domains.
#[test]
fn a_conjunction_makes_the_moves_both_relations_make() {
    let mut seed = 11u64;
    for case in 0..500 {
        let k = 1 + below(&mut seed, 5);
        let doms: Vec<usize> = (0..k).map(|_| 1 + below(&mut seed, 3)).collect();
        let pairs: Vec<(Rel, Rel)> = (0..1 + below(&mut seed, 3))
            .map(|_| (random_rel(&mut seed, &doms), random_rel(&mut seed, &doms)))
            .collect();
        let top_down: Vec<usize> = doms.iter().rev().copied().collect();
        let all = every_row(&top_down);
        let inits: Vec<Vec<u8>> = (0..1 + below(&mut seed, 2))
            .map(|_| all[below(&mut seed, all.len())].clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        // Each pair joined explicitly: one tuple per pair of tuples that agree on the levels
        // both read or write, over the union of their supports.
        let joined: Vec<Rel> = (pairs.iter())
            .map(|((la, ta), (lb, tb))| {
                let mut levels: Vec<usize> = la.iter().chain(lb).copied().collect();
                levels.sort_unstable_by(|x, y| y.cmp(x));
                levels.dedup();
                let mut tuples = Vec::new();
                for x in ta {
                    for y in tb {
                        let at = |ls: &[usize], t: &[(Option<u8>, u8)], l| {
                            ls.iter().position(|&m| m == l).map(|i| t[i])
                        };
                        let t: Option<Vec<(Option<u8>, u8)>> = (levels.iter())
                            .map(|&l| match (at(la, x, l), at(lb, y, l)) {
                                (Some(p), None) | (None, Some(p)) => Some(p),
                                (Some((rx, wx)), Some((ry, wy))) if wx == wy => match (rx, ry) {
                                    (None, r) | (r, None) => Some((r, wx)),
                                    (Some(p), Some(q)) => (p == q).then_some((Some(p), wx)),
                                },
                                _ => None,
                            })
                            .collect();
                        tuples.extend(t);
                    }
                }
                (levels, tuples)
            })
            .collect();
        let want = closure(&inits, &joined, k);
        let mut m = Mdd::new(doms.clone());
        let start = m.of_rows(&inits.iter().map(Vec::as_slice).collect::<Vec<_>>());
        let mut r = Rels::new();
        let mut memo = Default::default();
        let roots: Vec<u32> = (pairs.iter())
            .filter_map(|((la, ta), (lb, tb))| {
                let (a, b) = (r.build(ta, la), r.build(tb, lb));
                r.conjoin(a, b, &mut memo)
            })
            .collect();
        let got = Sat::new(&r, &roots, k, None).saturate(&mut m, start);
        let rows: BTreeSet<Vec<u8>> = m.rows(got).into_iter().collect();
        assert_eq!(rows, want, "case {case}: {pairs:?} from {inits:?}");
    }
}

/// The diagram's set operations on the rows they are given: union, difference, projection, count.
#[test]
fn a_diagram_holds_the_rows_it_is_given() {
    let mut m = Mdd::new(vec![3, 2, 4]);
    let a = m.of_rows(&[&[0, 1, 2], &[3, 0, 1]]);
    let b = m.of_rows(&[&[0, 1, 2], &[1, 1, 0]]);
    let u = m.union(a, b);
    assert_eq!(m.count(u), Some(3));
    assert_eq!(m.rows(u), vec![vec![0, 1, 2], vec![1, 1, 0], vec![3, 0, 1]]);
    assert_eq!(m.count(EMPTY), Some(0));
    assert_eq!(m.union(a, EMPTY), a);
    // Onto the top level and the bottom one, the middle projected away.
    let mut p = Mdd::new(vec![3, 4]);
    let r = m.project(u, &mut p, &[Some(0), None, Some(1)]);
    assert_eq!(p.rows(r), vec![vec![0, 2], vec![1, 0], vec![3, 1]]);
    let less = m.minus(u, b, &mut Default::default());
    assert_eq!(m.rows(less), vec![vec![3, 0, 1]]);
    let mut none = Mdd::new(vec![]);
    assert_eq!(m.project(u, &mut none, &[None, None, None]), ONE);
}

/// A diagram past its cap of nodes says so, rather than holding a wrong set unnoticed.
#[test]
fn a_diagram_past_its_cap_is_full() {
    let mut m = Mdd::with_cap(vec![4, 4], 3);
    let rows: Vec<Vec<u8>> = every_row(&[4, 4]);
    m.of_rows(&rows.iter().map(Vec::as_slice).collect::<Vec<_>>());
    assert!(m.full && !m.past_made);
}

/// Saturation stops once the diagram passes its cap. The set is every row of 60 levels above
/// a bottom level whose one relation adds a value: each level's node has two children, the
/// same node, and the first node saturation makes passes the cap. The memos store nothing
/// once the diagram is full, so a saturation that went on would walk each of the 2^60 paths
/// down to the bottom node; one that stops ends at once. The walk runs on a thread of its own,
/// so a saturation that goes on fails the test rather than hanging it.
#[test]
fn saturation_stops_when_the_diagram_is_full() {
    const LEVELS: usize = 60;
    let mut dom = vec![3];
    dom.extend([2; LEVELS]);
    // The two terminals and one node per level: the next node passes the cap.
    let mut m = Mdd::with_cap(dom, LEVELS + 3);
    let mut node = m.mk(0, &[ONE, EMPTY, EMPTY]);
    for l in 1..=LEVELS {
        node = m.mk(l, &[node, node]);
    }
    assert!(!m.full);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut r = Rels::new();
        let roots = [r.build(&[vec![(Some(0), 1)]], &[0])];
        Sat::new(&r, &roots, LEVELS + 1, None).saturate(&mut m, node);
        let _ = tx.send(m.full);
    });
    let full = rx.recv_timeout(std::time::Duration::from_secs(20));
    assert_eq!(full, Ok(true), "saturation went on past the diagram's cap");
}

/// `collect` keeps the sets of its roots and drops every other node: the rows and the count
/// stay, a node made again is the kept one under its new number, the nodes made and the most
/// held count what was dropped, and the cap counts the nodes held, not those made.
#[test]
fn collecting_a_diagram_keeps_the_sets_of_its_roots() {
    let kept_rows: [&[u8]; 3] = [&[0, 1, 2], &[1, 1, 0], &[3, 0, 1]];
    let gone_rows: [&[u8]; 2] = [&[2, 0, 0], &[2, 1, 1]];
    // A cap one node above what the two sets and their union make.
    let mut m = Mdd::new(vec![3, 2, 4]);
    let (a, b) = (m.of_rows(&kept_rows), m.of_rows(&gone_rows));
    m.union(a, b);
    let mut m = Mdd::with_cap(vec![3, 2, 4], m.made() + 1);
    let kept = m.of_rows(&kept_rows);
    let gone = m.of_rows(&gone_rows);
    let both = m.union(kept, gone);
    assert_eq!(m.count(both), Some(5));
    let made = m.made();
    let mut roots = [kept, EMPTY, ONE];
    m.collect(&mut roots);
    let [kept, empty, one] = roots;
    assert_eq!((empty, one), (EMPTY, ONE));
    assert_eq!(m.rows(kept), kept_rows.map(<[u8]>::to_vec).to_vec());
    assert_eq!(m.count(kept), Some(3));
    assert_eq!((m.made(), m.peak()), (made, made));
    // The unique table finds the kept nodes under their new numbers: nothing is made.
    assert_eq!(m.of_rows(&kept_rows), kept);
    assert_eq!(m.made(), made);
    // A dropped set is made anew, within the cap the dropped nodes freed.
    let again = m.of_rows(&gone_rows);
    let both = m.union(kept, again);
    assert!(!m.full);
    assert_eq!(m.count(both), Some(5));
    assert!(m.made() > made);
    assert_eq!(m.peak(), made);
}

fn system(rel: &str) -> TransitionSystem {
    let root = crate::lifecycle::tests::repo_root();
    let model = crate::load_project(&[root.join(rel)], None)
        .unwrap_or_else(|e| panic!("{rel}: {e}"))
        .model;
    TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts
}

/// The engine's set is explicit BFS's on whole systems of the samples: the same count, and
/// every state BFS stores.
#[test]
fn the_engine_reaches_what_explicit_bfs_reaches() {
    let (mut finished, mut split, mut refined, mut lifted) = (0, 0, 0, 0);
    for rel in [
        "samples/formal-verification/order.rdra",
        "samples/formal-verification/quantifier_guard.rdra",
        "samples/formal-verification/int_stock.rdra",
        "samples/formal-verification/now_coupon.rdra",
        "samples/formal-verification/deadlock.rdra",
        "samples/formal-verification/one_to_one_shared.rdra",
        "samples/formal-verification/counting_rules.rdra",
        // Guards with an `Exists` the engine lifts (`lift.rs`).
        "crates/rdra-ish-cli/tests/engine_corpus/z3_needs_exists.rdra",
        "crates/rdra-ish-cli/tests/engine_corpus/cone_fold_key_dropped.rdra",
    ] {
        let ts = system(rel);
        let run = ts.clone().run(Caps::new(usize::MAX, 200_000));
        assert!(run.complete, "{rel}");
        // One group per action; `reach`'s own groups; groups split on the way, after some of
        // their moves were learned; and every action split into groups per binding and ways
        // from the start; each in every order of the cells (`Order`).
        let refines = [
            Refine::Never,
            Refine::Asked(SPLIT_AT),
            Refine::Asked(2),
            Refine::Always,
        ];
        let orders = [Order::Actions, Order::Bindings, Order::Ways];
        for (refine, order) in refines.into_iter().flat_map(|r| orders.map(|o| (r, o))) {
            let budget = Budget::work(super::WORK);
            let reached = match reach_with(&ts, budget, refine, order) {
                Ok(r) => r,
                Err(why) => panic!("{rel} {refine:?}: the engine gave up: {why:?}"),
            };
            assert_eq!(reached.count, run.states.len() as u128, "{rel} {refine:?}");
            for i in 0..run.states.len() {
                let s = run.states.get(i).expect("a stored state");
                assert!(reached.contains(&s.0), "{rel} {refine:?}: state {i}");
            }
            assert_eq!(certify(&ts, &reached), Ok(()), "{rel} {refine:?}");
            match (refine, order) {
                (_, Order::Bindings | Order::Ways) => {}
                (Refine::Asked(2), _) => split += reached.refined,
                (Refine::Always, _) => {
                    refined += reached.refined;
                    lifted += reached.lifted;
                }
                _ => {}
            }
        }
        finished += 1;
    }
    assert_eq!(finished, 9);
    assert!(
        split > 0 && refined > 0 && lifted > 0,
        "{split} {refined} {lifted}"
    );
}

/// The engine's work counts two units a projection, one per 40 relation cells and two per node
/// its set's diagram made. At the work it took it finishes the same set; past its budget it
/// gives up, for its nodes (`GaveUp::Nodes`, which `reach_seen` runs again in the other order)
/// once the projections and relations alone fit, and for the budget (`GaveUp::Budget`) once
/// they do not.
#[test]
fn the_engine_gives_up_past_its_work_budget() {
    let ts = system("samples/formal-verification/order.rdra");
    let run = |b| {
        reach_with(
            &ts,
            Budget::work(b),
            Refine::Asked(SPLIT_AT),
            Order::Actions,
        )
    };
    let whole = run(super::WORK).expect("within the budget");
    let work = whole.work;
    let asked = 2 * whole.calls as u128 + whole.relwork / 40;
    assert_eq!(work, asked + 2 * whole.nodes as u128);
    let at = run(work).expect("at the budget");
    assert_eq!((at.count, at.work), (whole.count, work));
    let nodes = (1..=32).chain((1..=8).map(|k| (work - asked) * k / 9));
    for b in nodes.map(|k| work - k).filter(|&b| b >= asked) {
        assert_eq!(run(b).err(), Some(GaveUp::Nodes), "{b} of {work} units");
    }
    for b in [0, 1, asked / 2, asked - 1] {
        let got = run(b).err();
        assert!(
            matches!(got, Some(GaveUp::Budget | GaveUp::Nodes)),
            "{b} of {work} units: {got:?}"
        );
    }
    assert_eq!(run(1).err(), Some(GaveUp::Budget));
}

/// A diagram stops making nodes at the limit `make_at_most` sets, counting the nodes made, the
/// ones `collect` dropped included, not those held; a lifted limit leaves it `full`.
#[test]
fn a_diagram_stops_at_the_nodes_it_may_make() {
    let rows: Vec<Vec<u8>> = every_row(&[4, 4]);
    let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
    let mut m = Mdd::new(vec![4, 4]);
    m.of_rows(&rows);
    let made = m.made();
    let mut m = Mdd::new(vec![4, 4]);
    m.make_at_most(made);
    let r = m.of_rows(&rows);
    assert_eq!(m.count(r), Some(16));
    m.of_rows(&rows);
    assert!(!m.full, "a node found again is not made");
    let mut kept = [EMPTY];
    m.collect(&mut kept);
    m.of_rows(&rows);
    assert!(m.full, "past the nodes it may make");
    assert!(m.past_made, "for want of work");
    m.make_at_most(usize::MAX);
    assert!(m.full);
}

/// With no cap of its own, a diagram charged to a pool stops where the pool refuses its
/// growth: the pool bounds the nodes it holds. Each row's last value is a hash of the others,
/// so the set takes thousands of nodes.
#[test]
fn a_diagram_is_bounded_by_its_pool() {
    use super::meter::{Meter, Part};
    use crate::memory::{MemoryPool, MemorySize};
    let dom = vec![8; 6];
    let rows: Vec<Vec<u8>> = (every_row(&dom[..5]).into_iter())
        .map(|mut r| {
            let mix = |h: u32| {
                let h = (h ^ (h >> 15)).wrapping_mul(0x85eb_ca6b);
                h ^ (h >> 13)
            };
            let h = (r.iter()).fold(7u32, |h, &v| {
                mix(h ^ u32::from(v)).wrapping_mul(0x9e37_79b1)
            });
            r.push((mix(h) >> 29) as u8);
            r
        })
        .collect();
    let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
    let mut free = Mdd::new(dom.clone());
    let r = free.of_rows(&rows);
    assert_eq!(free.count(r), Some(8u128.pow(5)));
    assert!(free.held() > 1000, "{}", free.held());
    let pool = MemoryPool::for_command(MemorySize::from_bytes(64 << 10).unwrap(), "--memory");
    let meter = Meter::new(Some(pool));
    let mut m = Mdd::new(dom).metered(Some(&meter), Part::Diagram);
    m.of_rows(&rows);
    assert!(m.full && meter.over());
    assert!(m.held() < free.held(), "{} of {}", m.held(), free.held());
    assert!(meter.most() <= 64 << 10, "{}", meter.most());
}

/// With no pool to bound it, a diagram the engine meters holds at most `NO_POOL_NODES` nodes,
/// as the readers hold at most `ROW_CAP` rows; a meter that charges a pool lifts the cap to
/// what the diagram's numbers name.
#[test]
fn a_diagram_with_no_pool_holds_at_most_no_pool_nodes() {
    use super::mdd::{id_room, NO_POOL_NODES};
    use super::meter::{Meter, Part};
    use crate::memory::{MemoryPool, MemorySize};
    let dom = vec![4; 3];
    assert!(NO_POOL_NODES < id_room(&dom));
    let alone = Meter::new(None);
    for meter in [None, Some(&alone)] {
        let m = Mdd::new(dom.clone()).metered(meter, Part::Diagram);
        assert_eq!(m.cap(), NO_POOL_NODES);
    }
    let pool = MemoryPool::for_command(MemorySize::from_bytes(1 << 30).unwrap(), "--memory");
    let pooled = Meter::new(Some(pool));
    let m = Mdd::new(dom.clone()).metered(Some(&pooled), Part::Diagram);
    assert_eq!(m.cap(), id_room(&dom));
}

/// The engine charges what its structures hold to the run's memory pool: in a pool of the most
/// it held it finishes, in one a byte smaller it gives up for memory and gives every byte
/// back, and each structure it grows is counted.
#[test]
fn the_engine_gives_up_when_its_pool_refuses_what_it_holds() {
    use super::learn::reach_refined;
    use super::meter::Part;
    use crate::memory::{MemoryPool, MemorySize};
    let budget = Budget::work(super::WORK);
    let pool = |bytes| MemoryPool::for_command(MemorySize::from_bytes(bytes).unwrap(), "--memory");
    let (mut refined, mut lifted) = (0, 0);
    for rel in [
        "samples/formal-verification/order.rdra",
        "samples/formal-verification/quantifier_guard.rdra",
        "samples/formal-verification/int_stock.rdra",
        "samples/formal-verification/now_coupon.rdra",
        // Guards with an `Exists` the engine lifts (`lift.rs`).
        "crates/rdra-ish-cli/tests/engine_corpus/z3_needs_exists.rdra",
        "crates/rdra-ish-cli/tests/engine_corpus/cone_fold_key_dropped.rdra",
    ] {
        let ts = system(rel);
        // `reach`'s own groups; groups split on the way, whose learned moves are forgotten;
        // and groups per binding and way from the start: each is charged alike.
        for refine in [Refine::Asked(SPLIT_AT), Refine::Asked(2), Refine::Always] {
            let order = Order::of(&ts);
            let reach = |memory| reach_refined(&ts, budget, refine, order, memory, &mut 0);
            let alone = reach(None).expect("within the budget");
            if refine != Refine::Asked(SPLIT_AT) {
                refined += alone.refined;
                lifted += alone.lifted;
            }
            let most = alone.meter().most();
            for part in Part::ALL.into_iter().filter(|p| {
                !matches!(
                    p,
                    Part::Partition | Part::Labels | Part::Marks | Part::Refinement | Part::Classes
                )
            }) {
                assert!(
                    alone.meter().peak_of(part) > 0,
                    "{rel} {refine:?}: {part:?} counted nothing"
                );
            }
            drop(alone);
            let room = pool(most);
            let fits = reach(Some(room)).expect("in a pool of the most it held");
            assert_eq!(fits.meter().most(), most, "{rel} {refine:?}");
            assert!(room.held() >= most);
            drop(fits);
            assert_eq!(room.held(), 0, "{rel} {refine:?}");
            let short = pool(most - 1);
            assert_eq!(
                reach(Some(short)).err(),
                Some(GaveUp::Memory),
                "{rel} {refine:?}"
            );
            assert_eq!(
                short.held(),
                0,
                "{rel} {refine:?}: the engine gives its charge back when it gives up"
            );
        }
    }
    assert!(refined > 0 && lifted > 0, "{refined} {lifted}");
}

/// The most the meter held is what the pool covered: a growth the pool refused was never
/// allocated, so the stats line tells it apart (`refused_mib`), and `held_mib` stays within
/// the pool.
#[test]
fn the_meter_counts_a_refused_growth_apart() {
    use super::meter::{Meter, Part};
    use crate::memory::{MemoryPool, MemorySize};
    let size = MemorySize::from_bytes(64 << 20).unwrap();
    let meter = Meter::new(Some(MemoryPool::for_command(size, "--memory")));
    let mut set = meter.slot(Part::Diagram);
    assert!(set.set(40 << 20));
    let mut rows = meter.slot(Part::Projection);
    assert!(!rows.set(30 << 20), "70 MiB pass a pool of 64 MiB");
    assert_eq!(meter.most(), 40 << 20);
    assert_eq!(meter.peak_of(Part::Projection), 0);
    let line = meter.summary();
    assert!(
        line.starts_with("held_mib=40.0 refused_mib=70.0 diagram_mib=40.0 "),
        "{line}"
    );
}

/// The certificate's and the partition's stores are charged to the pool with the set they
/// read: in a pool of the most they held the partition finishes, in one a byte smaller it stops for memory.
#[test]
fn the_partition_stops_when_its_pool_refuses_what_it_holds() {
    use super::meter::Part;
    use super::NoPartition;
    use crate::memory::{MemoryPool, MemorySize};
    let ts = system("samples/formal-verification/order.rdra");
    let rises = vec![false; ts.action_ids().count()];
    let partition = |pool| super::s_partition(&ts, &[0], &rises, 0, u128::MAX, usize::MAX, pool);
    let Ok(mut alone) = partition(None) else {
        panic!("the partition finishes");
    };
    let most = alone.meter().most();
    for part in [Part::Partition, Part::Labels, Part::Refinement] {
        assert!(alone.meter().peak_of(part) > 0, "{part:?} counted nothing");
    }
    // The walks that read the class moves are charged too.
    alone.moves();
    assert!(alone.meter().peak_of(Part::Classes) > 0);
    drop(alone);
    let pool = |bytes| MemoryPool::for_command(MemorySize::from_bytes(bytes).unwrap(), "--memory");
    assert!(partition(Some(pool(most))).is_ok());
    let short = pool(most - 1);
    assert!(matches!(
        partition(Some(short)),
        Err(NoPartition::Memory(_))
    ));
    assert_eq!(short.held(), 0);
}

/// What `each_reduced_run` saw: the distinct reduced runs held to the engine, and the
/// projections the engine asked of the recanon groups and of the class moves.
#[derive(Default)]
struct ReducedSeen {
    runs: usize,
    recanon: usize,
    class: usize,
    /// The runs the engine learned again with the recanon split (`learn/split.rs`).
    split: usize,
    /// Of those, the runs whose split set the certificate fails without its class part.
    needs_class: usize,
}

/// Holds the engine to each distinct complete reduced run of `ts`'s targets: the same count,
/// and every state the run stores. `what` names `ts` in a failure.
fn each_reduced_run(ts: &TransitionSystem, what: &str, seen: &mut ReducedSeen) {
    let targets = ts.targets();
    let caps = Caps::new(usize::MAX, 200_000);
    let explored = ts.explore_targets_reduced(&targets, caps);
    let mut done: Vec<*const crate::lifecycle::ComponentRun> = Vec::new();
    for t in &targets {
        let run = &explored.cone_of(*t).run;
        // Cones with one plan share a run; a run that stopped once its checks failed holds
        // part of the set.
        let at = std::sync::Arc::as_ptr(run);
        if run.system.reduction().is_none() || !run.complete || done.contains(&at) {
            continue;
        }
        done.push(at);
        // A cone the engine decided keeps no state: its explicit run is the one to hold the
        // engine to.
        let rerun;
        let run = match run.decided_from_set() {
            true => {
                rerun = run.system.clone().run(caps);
                &rerun
            }
            false => &**run,
        };
        let reached = reach(&run.system, Budget::work(super::WORK), None)
            .unwrap_or_else(|why| panic!("{what}: the engine gave up: {why:?}"));
        assert_eq!(reached.count, run.states.len() as u128, "{what}");
        for i in 0..run.states.len() {
            let s = run.states.get(i).expect("a stored state");
            assert!(reached.contains(&s.0), "{what}: state {i}");
        }
        assert_eq!(certify(&run.system, &reached), Ok(()), "{what}");
        seen.runs += 1;
        seen.recanon += reached.recanon_calls;
        seen.class += reached.class_calls;
        // Learned split, the set is the same set over the same cells, and certified.
        let split = |live| {
            let budget = Budget {
                split: true,
                live,
                ..Budget::work(super::WORK)
            };
            let got = reach(&run.system, budget, None)
                .unwrap_or_else(|why| panic!("{what}: the engine gave up split: {why:?}"));
            assert_eq!(got.live, live, "{what}");
            assert_eq!(got.count, run.states.len() as u128, "{what}: split");
            for i in 0..run.states.len() {
                let s = run.states.get(i).expect("a stored state");
                assert!(got.contains(&s.0), "{what}: split, state {i}");
            }
            assert_eq!(certify(&run.system, &got), Ok(()), "{what}: split");
            got
        };
        // In one pass, and in rounds.
        split(true);
        let got = split(false);
        if got.split {
            assert_eq!(
                got.recanon_calls, 0,
                "{what}: a split cone asks no recanon group"
            );
            seen.split += 1;
            // Read as raw moves alone, a rise that changes the S bytes leaves the set.
            let mut raw = got;
            raw.split = false;
            if certify(&run.system, &raw).is_err() {
                seen.needs_class += 1;
            }
        }
    }
}

/// The engine's set of a reduced cone is explicit BFS's reduced run: the same count, and
/// every state the run stores. The cases' reductions move the class on a T step (`recanon`)
/// and by class moves, and the engine learns both.
#[test]
fn the_engine_reaches_what_a_reduced_run_reaches() {
    let mut seen = ReducedSeen::default();
    for case in [
        "cone_fold_key_dropped",
        "cone_reduced_class_loops",
        "cone_rise_names_a_dropped_new_row",
        "cone_rise_param_on_a_stub",
        "cone_triggered_param_on_a_stub",
    ] {
        let ts = system(&format!(
            "crates/rdra-ish-cli/tests/engine_corpus/{case}.rdra"
        ));
        each_reduced_run(&ts, case, &mut seen);
    }
    assert!(seen.runs >= 5, "{} reduced runs", seen.runs);
    assert!(seen.recanon > 0 && seen.class > 0 && seen.split > 0);
}

/// On food-permit-ops' cones of Inspection a T step moves the class to one whose
/// representative holds other S bytes, which the engine must write into the successor
/// (`recanon`). In the corpus cases above the representatives the rises reach hold the same S
/// bytes, so a recanon that wrote nothing passes there. Without the write the engine gives up
/// on these cones (`GaveUp::Class`).
#[test]
fn the_engine_moves_the_s_part_a_rise_changes() {
    let root = crate::lifecycle::tests::repo_root();
    let model = crate::load_project(&[root.join("samples/food-permit-ops")], None)
        .expect("food-permit-ops loads")
        .model;
    let scope = Scope::parse(&model, &[], &["Inspection".to_string()]).expect("a scope");
    let ts = TransitionSystem::build(&model, Bounds::VERIFY, &scope).ts;
    let mut seen = ReducedSeen::default();
    each_reduced_run(&ts, "food-permit-ops, Inspection", &mut seen);
    assert!(
        seen.runs >= 1 && seen.recanon > 0 && seen.needs_class > 0,
        "{} reduced runs",
        seen.runs
    );
}

/// The certificate fails a set that saturation built without one learned move: the set is
/// closed under every other move, holds the initial states and every projection it has was
/// asked, but the dropped move leads out of it.
#[test]
fn the_certificate_fails_a_set_missing_a_learned_move() {
    let ts = system("samples/formal-verification/order.rdra");
    let mut reached = reach(&ts, Budget::work(super::WORK), None).expect("within the budget");
    assert_eq!(certify(&ts, &reached), Ok(()));
    let mut rows: Vec<Vec<u8>> = (ts.initial_states().iter())
        .map(|s| reached.top_first.iter().map(|&c| s.0[c]).collect())
        .collect();
    rows.sort_unstable();
    let inits = (reached.mdd).of_rows(&rows.iter().map(Vec::as_slice).collect::<Vec<_>>());
    let full = reached.root;
    let mut planted = 0;
    for drop in 0..reached.roots.len() {
        let others: Vec<u32> = (reached.roots.iter().enumerate())
            .filter(|(i, _)| *i != drop)
            .map(|(_, &r)| r)
            .collect();
        let w = reached.level_of.len();
        let smaller = Sat::new(&reached.rels, &others, w, None).saturate(&mut reached.mdd, inits);
        if reached.mdd.count(smaller) == reached.mdd.count(full) {
            continue;
        }
        reached.root = smaller;
        assert_eq!(
            certify(&ts, &reached),
            Err(Failed::Image(drop)),
            "move {drop}"
        );
        reached.root = full;
        planted += 1;
    }
    assert!(planted > 0, "no move whose drop shrinks the set");
}

/// No partition is read off a set of S that fails its certificate, while the set as the engine
/// finished it passes. A `shadow` build panics on such a set instead (`certified`).
#[cfg(not(feature = "shadow"))]
#[test]
fn a_set_that_fails_its_certificate_gives_no_partition() {
    use super::{certified_for_partition, NoPartition};
    let ts = system("samples/formal-verification/order.rdra");
    let mut reached = reach(&ts, Budget::work(super::WORK), None).expect("within the budget");
    assert!(matches!(certified_for_partition(&ts, &reached), Ok(Ok(()))));
    // Only the initial states: the first move out of them leaves the set.
    let mut rows: Vec<Vec<u8>> = (ts.initial_states().iter())
        .map(|s| reached.top_first.iter().map(|&c| s.0[c]).collect())
        .collect();
    rows.sort_unstable();
    reached.root = (reached.mdd).of_rows(&rows.iter().map(Vec::as_slice).collect::<Vec<_>>());
    assert!(matches!(
        certified_for_partition(&ts, &reached),
        Err(NoPartition::Uncertified(Failed::Image(_)))
    ));
}

/// The certificate fails a set without an initial state, and a set one of whose projections
/// was not asked of the move generator.
#[test]
fn the_certificate_fails_a_set_without_an_initial_state_or_an_asked_projection() {
    let ts = system("samples/formal-verification/order.rdra");
    let mut reached = reach(&ts, Budget::work(super::WORK), None).expect("within the budget");
    let init: Vec<u8> = {
        let s = &ts.initial_states()[0];
        reached.top_first.iter().map(|&c| s.0[c]).collect()
    };
    let rest: Vec<Vec<u8>> = (reached.mdd.rows(reached.root).into_iter())
        .filter(|r| *r != init)
        .collect();
    let full = reached.root;
    reached.root = (reached.mdd).of_rows(&rest.iter().map(Vec::as_slice).collect::<Vec<_>>());
    assert_eq!(certify(&ts, &reached), Err(Failed::Initial));
    reached.root = full;

    let super::learn::Asks::Rows(asked) = &mut reached.asked else {
        panic!("the rounds closed the set");
    };
    let asked = (asked.iter_mut().find(|a| !a.is_empty())).expect("a group asked something");
    let key = asked.iter().next().expect("a key").clone();
    asked.remove(&key);
    assert_eq!(certify(&ts, &reached), Err(Failed::Asked));
}

/// On reduced cones the readers read what explicit BFS's reduced run reads: each entity
/// target's findings the engine decides are the run's (but for a witness's index), and a cone
/// it does not decide for a finding has one in the run. The cases' reductions move the class
/// by class moves, labelled with S actions, and on T steps (`recanon`).
#[test]
fn the_readers_read_a_reduced_cone_as_explicit_bfs_does() {
    use crate::lifecycle::cone::Target;
    use crate::lifecycle::findings::Witness;

    let mut decided = 0;
    for case in [
        "cone_fold_key_dropped",
        "cone_reduced_class_loops",
        "cone_rise_names_a_dropped_new_row",
        "cone_rise_param_on_a_stub",
        "cone_triggered_param_on_a_stub",
    ] {
        let ts = system(&format!(
            "crates/rdra-ish-cli/tests/engine_corpus/{case}.rdra"
        ));
        let targets = ts.targets();
        let caps = Caps::new(usize::MAX, 200_000);
        let explored = ts.explore_targets_reduced(&targets, caps);
        for t in &targets {
            let Target::Entity(e) = t else { continue };
            let run = &explored.cone_of(*t).run;
            if run.system.reduction().is_none() || !run.complete {
                continue;
            }
            let local = run.system.local_entity(ts.entity(*e).key);
            let explicit = run.system.state_model_findings(local, &run.graph());
            let caps = caps.without_views();
            match super::decide(&ts, &run.system, caps, run.checks(), &[*t], true) {
                Ok(d) => {
                    let (_, f, _) = &d.entities[0];
                    let at = |f: &crate::lifecycle::findings::StateModelFindings| {
                        (f.witnesses.iter())
                            .map(|w| (w.var, w.value, matches!(w.witness, Witness::At(_))))
                            .collect::<Vec<_>>()
                    };
                    assert_eq!(at(f), at(&explicit), "{case}");
                    assert_eq!(f.runs, explicit.runs, "{case}");
                    assert_eq!(f.arms, explicit.arms, "{case}");
                    // A deadlock the engine traced: the trace and the state it names are the
                    // engine's own (`witness.rs`).
                    let untraced = |f: &crate::lifecycle::findings::StateModelFindings| {
                        use crate::lifecycle::findings::Progress;
                        let mut d = f.deadlocks.clone();
                        for x in &mut d {
                            if let Progress::Stuck { at, diag } = &mut x.progress {
                                *at = 0;
                                if let Some(t) = diag.trace_mut() {
                                    *t = Default::default();
                                }
                            }
                        }
                        d
                    };
                    assert_eq!(untraced(f), untraced(&explicit), "{case}");
                    assert_eq!(d.count, run.states.len() as u128, "{case}");
                    decided += 1;
                }
                Err(super::Left {
                    why: super::decide::Fallback::Found(reader),
                    ..
                }) => {
                    use super::read::Reader;
                    use crate::lifecycle::findings::{Progress, Runs, Taken};
                    let found = match reader {
                        Reader::Witness => (explicit.witnesses.iter())
                            .any(|w| matches!(w.witness, Witness::Missing(_))),
                        Reader::Runs => {
                            (explicit.runs.iter()).any(|a| matches!(a.runs, Runs::Never(_)))
                        }
                        Reader::Arm => {
                            (explicit.arms.iter()).any(|a| matches!(a.taken, Taken::Never(_)))
                        }
                        Reader::Deadlock => (explicit.deadlocks.iter())
                            .any(|d| matches!(d.progress, Progress::Stuck { .. })),
                        // A check's finding the shadow twin holds to the run's diagnostics.
                        Reader::Invariant | Reader::After | Reader::Vacuity => true,
                        // No target of the run is a `can_reach` or a property.
                        Reader::Reach | Reader::Property => false,
                    };
                    assert!(
                        found,
                        "{case}: a {} finding the run does not have",
                        reader.name()
                    );
                }
                Err(why) => panic!("{case}: {why:?}"),
            }
        }
    }
    assert!(decided > 0, "no reduced cone decided");
}

/// The arms reader, which reads the moves of each action (`View::each_move`), finds the arms
/// explicit BFS finds taken and never taken, on one group per action and on groups per binding
/// and way, whose moves each write one binding's cells. The models have `.when` arms, one of
/// them never taken (`sym_arm_reorders`).
#[test]
fn the_arms_reader_reads_the_moves_explicit_bfs_reads() {
    use super::read::arms;
    use crate::lifecycle::findings::Taken;

    let (mut read, mut never) = (0, 0);
    for case in [
        "sym_arm_reorders",
        "classes_guarded_choice",
        "fair_split_use_case",
        "safety_at_least_guard",
        "z3_needs_exists",
    ] {
        let ts = system(&format!(
            "crates/rdra-ish-cli/tests/engine_corpus/{case}.rdra"
        ));
        let run = ts.clone().run(Caps::new(usize::MAX, 200_000));
        assert!(run.complete, "{case}");
        for refine in [Refine::Never, Refine::Always] {
            let reached = reach_with(&ts, Budget::work(super::WORK), refine, Order::Actions)
                .unwrap_or_else(|why| panic!("{case} {refine:?}: the engine gave up: {why:?}"));
            let v = View::new(&ts, &reached);
            for e in ts.entity_ids() {
                let explicit = ts.state_model_findings(e, &run.graph()).arms;
                let got = arms(&v, e).unwrap_or_else(|why| panic!("{case} {refine:?}: {why:?}"));
                assert_eq!(got, explicit, "{case} {refine:?}");
                if got.iter().any(|a| matches!(a.taken, Taken::Never(_))) {
                    never += 1;
                }
                read += got.len();
            }
        }
    }
    assert!(
        read > 0 && never > 0,
        "{read} arms read, {never} never taken"
    );
}

/// A cone's run stops at its state cap: a set past it falls back whatever the engine finds, so
/// the engine gives up there rather than finish it.
#[test]
fn the_engine_gives_up_past_the_state_cap() {
    let ts = system("samples/formal-verification/order.rdra");
    let whole = reach(
        &ts,
        Budget::run(super::WORK, u128::MAX, super::bfs_states()),
        None,
    )
    .expect("within the budget");
    let count = whole.count;
    assert_eq!(
        reach(
            &ts,
            Budget::run(super::WORK, count - 1, super::bfs_states()),
            None
        )
        .err(),
        Some(GaveUp::States)
    );
    assert_eq!(
        reach(
            &ts,
            Budget::run(super::WORK, count, super::bfs_states()),
            None
        )
        .expect("at the cap")
        .count,
        whole.count
    );
}

/// A Panel of thirteen switches, each set by `ways` use cases that do the same, that Finish
/// closes once all are set: the engine asks Finish one projection per state, while a state has
/// `13 * ways` moves or one more, on the same states whatever `ways` is.
fn switches(ways: usize) -> TransitionSystem {
    let mut src = String::from(
        "entity Panel \"P\" {\n  id: Int @pk\n  status: Enum(open, done) @default(open)\n",
    );
    for i in 0..13 {
        src += &format!("  b{i}: Bool @default(false)\n");
    }
    src += "}\nbuc B \"B\"\nusecase Finish \"F\"\ncontains(B, Finish)\nupdates(Finish, Panel)\n";
    src += "transitions(Finish, Panel.status, open -> done)\n";
    for i in 0..13 {
        src += &format!("condition Ready{i} \"R\"\nholds(Ready{i}, Panel.b{i} == true)\n");
        src += &format!("applies_to(Ready{i}, Finish)\n");
        for w in 0..ways {
            let uc = format!("Set{i}_{w}");
            src += &format!("usecase {uc} \"S\"\ncontains(B, {uc})\nupdates({uc}, Panel)\n");
            src += &format!("sets({uc}, Panel.b{i} == true)\n");
        }
    }
    let one = Bounds {
        instances: std::num::NonZeroU8::MIN,
        ..Bounds::VERIFY
    };
    crate::lifecycle::tests::system_from(&src, one)
}

/// The cost guard weighs a state of explicit BFS by its moves: of two cones of the same states,
/// each asking the engine a projection a state, it stops the one of 13 moves a state and lets
/// the engine finish the one of 52, which costs explicit BFS more.
#[test]
fn the_cost_guard_weighs_a_state_by_its_moves() {
    let guarded = || Budget::run(super::WORK, u128::MAX, super::bfs_states());
    let (few, many) = (switches(1), switches(4));
    let count = |ts| (reach(ts, Budget::work(super::WORK), None).expect("no guard")).count;
    assert_eq!(count(&few), count(&many));
    assert_eq!(reach(&few, guarded(), None).err(), Some(GaveUp::Cost));
    let decided = reach(&many, guarded(), None).expect("within the guard");
    assert_eq!(decided.count, count(&many));
}

/// When the engine gives up, the count it last saw is that of a set of reachable states, at
/// most the whole count, and the whole count once it finishes.
#[test]
fn the_engine_sees_a_lower_bound_of_the_count_when_it_gives_up() {
    let ts = system("samples/formal-verification/order.rdra");
    let whole = reach(&ts, Budget::work(super::WORK), None).expect("within the budget");
    let initial = ts.initial_states().len() as u128;
    // Short of the projections and relations alone, which any order of the cells takes.
    let asked = 2 * whole.calls as u128 + whole.relwork / 40;
    for (work, most) in [(1, initial), (asked - 1, whole.count)] {
        let mut seen = 0;
        let got = super::learn::reach_seen(&ts, Budget::work(work), None, &mut seen);
        let gave_up = matches!(got.err(), Some(GaveUp::Budget | GaveUp::Nodes));
        assert!(gave_up, "{work} units");
        assert!(0 < seen && seen <= most, "{work} units: {seen} of {most}");
    }
    let mut seen = 0;
    super::learn::reach_seen(&ts, Budget::work(whole.work), None, &mut seen)
        .expect("at the budget");
    assert_eq!(seen, whole.count);
    assert!(initial < whole.count);
}

/// The walk that numbers the partition's first labels, one per row's projection onto the key,
/// stops at the first label past the block limit, before its map store grows past what the
/// set holds, and its tables are charged to the pool. Unbounded and uncharged, the walk held
/// 24 GiB under `--memory 16GiB` on oidc-auth's `AuthorizationRequest` at two instances.
#[test]
fn the_partition_stops_numbering_labels_at_its_block_limit() {
    use super::meter::{boxed, Part};
    use super::partition::{refine, Stop};
    use crate::memory::{watch, MemoryPool, MemorySize};
    use std::num::NonZeroU8;
    let budget = Budget::work(super::WORK);
    for (rel, n) in [
        ("samples/formal-verification/int_stock.rdra", 4),
        ("samples/formal-verification/counting_rules.rdra", 3),
    ] {
        let root = crate::lifecycle::tests::repo_root();
        let model = crate::load_project(&[root.join(rel)], None)
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
            .model;
        let bounds = Bounds::uniform(NonZeroU8::new(n).unwrap(), 5);
        let ts = TransitionSystem::build(&model, bounds, &Scope::ALL).ts;
        let rises = vec![false; ts.action_ids().count()];
        let pool = MemoryPool::for_command(MemorySize::from_bytes(1 << 30).unwrap(), "--memory");
        let (set, alone) = watch(|| reach(&ts, budget, Some(pool)).expect("within the budget"));
        let count = set.count;
        // Every cell is a key cell: each row is a label of its own.
        let key: Vec<usize> = (0..set.level_of.len()).collect();
        drop(set);
        let partition =
            |most| watch(|| refine(reach(&ts, budget, Some(pool)).unwrap(), &key, &rises, most));
        let (Ok(whole), _) = partition(usize::MAX) else {
            panic!("{rel}: the partition finishes");
        };
        assert_eq!(whole.blocks as u128, count, "{rel}");
        let labels = whole.meter().peak_of(Part::Labels);
        assert!(
            labels >= count as u64 * boxed(key.len()),
            "{rel}: {labels} bytes charged for {count} labels of {} cells",
            key.len()
        );
        drop(whole);
        let (got, seen) = partition(1);
        assert!(matches!(got, Err(Stop::Blocks)), "{rel}");
        assert_eq!(
            seen.peak, alone.peak,
            "{rel}: stopped at its second label, the partition holds no more than its set"
        );
    }
}

/// The refinement's cost guard stops it with `Stop::Cost` once its map stores, counted across
/// rounds and compactions, made more nodes than it allows, and lets it finish, with the same
/// blocks, under a guard past what it makes. What the work budget leaves stops it the same way,
/// with `Stop::Work`.
#[test]
fn the_partition_stops_at_its_cost_guard() {
    use super::partition::{refine, refine_within, Stop};
    use std::num::NonZeroU8;
    let budget = Budget::work(super::WORK);
    let rel = "samples/formal-verification/int_stock.rdra";
    let root = crate::lifecycle::tests::repo_root();
    let model = crate::load_project(&[root.join(rel)], None)
        .unwrap_or_else(|e| panic!("{rel}: {e}"))
        .model;
    let bounds = Bounds::uniform(NonZeroU8::new(4).unwrap(), 5);
    let ts = TransitionSystem::build(&model, bounds, &Scope::ALL).ts;
    let rises = vec![false; ts.action_ids().count()];
    let set = || reach(&ts, budget, None).expect("within the budget");
    let key: Vec<usize> = (0..set().level_of.len()).collect();
    let Ok(whole) = refine(set(), &key, &rises, usize::MAX) else {
        panic!("{rel}: the partition finishes");
    };
    let got = refine_within(set(), &key, &rises, usize::MAX, 2, usize::MAX);
    assert!(
        matches!(got, Err(Stop::Cost)),
        "{rel}: two nodes stop the refinement"
    );
    let Ok(guarded) = refine_within(set(), &key, &rises, usize::MAX, 1 << 30, usize::MAX) else {
        panic!("{rel}: a guard past what it makes lets the refinement finish");
    };
    assert_eq!(guarded.blocks, whole.blocks, "{rel}");
    let got = refine_within(set(), &key, &rises, usize::MAX, 1 << 30, 2);
    assert!(
        matches!(got, Err(Stop::Work)),
        "{rel}: two nodes past the work budget stop the refinement"
    );
}

/// A Panel of `k` Bool columns, each set and cleared on its own, whose status goes from open
/// to done once the last is set, and whose last column clears on an open Panel only; with
/// `rules`, written to `name` in a scratch directory.
fn panel(name: &str, k: usize, rules: &str) -> TransitionSystem {
    let mut out = String::from("entity Panel \"パネル\" {\n  id: Int @pk\n");
    out += "  status: Enum(open, done) @default(open)\n";
    for i in 0..k {
        out += &format!("  b{i}: Bool @default(false)\n");
    }
    out += "}\n\nusecase Place \"設置\"\nusecase Finish \"完了\"\nusecase Reopen \"再開\"\n";
    out += "buc BucPanel \"Panel\"\ncreates(Place, Panel)\n";
    for uc in ["Place", "Finish", "Reopen"] {
        out += &format!("contains(BucPanel, {uc})\n");
    }
    out += "updates(Finish, Panel)\nupdates(Reopen, Panel)\n";
    out += "transitions(Finish, Panel.status, open -> done)\n";
    out += "transitions(Reopen, Panel.status, done -> open)\n";
    for i in 0..k {
        out += &format!(
            "usecase On{i} \"入{i}\"\nusecase Off{i} \"切{i}\"\n\
             contains(BucPanel, On{i})\ncontains(BucPanel, Off{i})\n\
             updates(On{i}, Panel)\nupdates(Off{i}, Panel)\n\
             sets(On{i}, Panel.b{i} == true)\nsets(Off{i}, Panel.b{i} == false)\n"
        );
    }
    let last = k - 1;
    out += &format!(
        "condition Ready \"準備\"\nholds(Ready, Panel.b{last} == true)\n\
         applies_to(Ready, Finish)\ncondition Open \"開\"\n\
         holds(Open, Panel.status == open)\napplies_to(Open, Off{last})\n"
    );
    out += rules;
    let dir = std::env::temp_dir().join(format!("rdra-symbolic-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.rdra"));
    std::fs::write(&path, out).unwrap();
    let model = crate::load_project(&[path], None)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .model;
    TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts
}

/// The invariant reader reads each binding of a rule's binders on its own cells: a rule over
/// twelve columns of a Panel, whose projection onto every slot of them passes `ROW_CAP` rows
/// at two instances, is read under it, both where it holds and where a state breaks it; and
/// so is the same rule over six columns, whose whole projection the `shadow` twin reads.
#[test]
fn the_invariant_reader_reads_each_binding_under_the_row_cap() {
    use super::read::{invariants, pred_cells, vacuous, Reader, Stop};
    use crate::lifecycle::explore::Checks;

    for k in [6, 12] {
        let columns: String = (0..k - 1).map(|i| format!(", b{i} == true")).collect();
        let last = k - 1;
        for (name, rule, broken) in [
            // Done is reached with the last column set only.
            (
                format!("holds{k}"),
                format!("forbidden(Panel, status == done, b{last} == false{columns})\n"),
                false,
            ),
            (
                format!("broken{k}"),
                format!("forbidden(Panel, status == done{columns})\n"),
                true,
            ),
        ] {
            let ts = panel(&name, k, &rule);
            let budget = Budget::work(super::WORK);
            let reached = reach_with(&ts, budget, Refine::Never, Order::Actions)
                .unwrap_or_else(|why| panic!("{name}: the engine gave up: {why:?}"));
            let v = View::new(&ts, &reached);
            let inv = &ts.invariants[0];
            let whole = v.states(&pred_cells(&ts, &inv.binders, &[&inv.body]));
            assert_eq!(
                matches!(whole, Err(Stop::Wide)),
                k == 12,
                "{name}: the rule's whole projection passes ROW_CAP at twelve columns only"
            );
            let want = match broken {
                true => Err(Stop::Found(Reader::Invariant)),
                false => Ok(()),
            };
            assert_eq!(
                invariants(&v, &Checks::All, false).map(|_| ()),
                want,
                "{name}"
            );
            // Each premise is met alone, at some binding: the rule is not vacuous.
            let t = crate::lifecycle::cone::Target::Invariant(0);
            assert_eq!(
                vacuous(&v, &Checks::All, &ts, t, &inv.name).map(|d| d.is_some()),
                Ok(false),
                "{name}"
            );
        }
    }
}

/// The deadlock reader drops the sets of each open value and slot before the next: under a
/// node cap one below what R and every pair's sets make together, it reads what it reads
/// uncapped, on every entity with two pairs or more and no deadlock. Under a pool it reads the
/// same, and the pool alone bounds its diagram.
#[test]
fn the_deadlock_reader_holds_one_pair_at_a_time() {
    use super::deadlock::deadlocks;
    use super::read::Stop;
    use crate::memory::{MemoryPool, MemorySize};

    let pool = MemoryPool::for_command(MemorySize::from_bytes(1 << 30).unwrap(), "--memory");
    let budget = Budget::work(super::WORK);
    let mut read = 0;
    for rel in [
        "samples/formal-verification/order.rdra",
        "samples/formal-verification/quantifier_guard.rdra",
        "samples/formal-verification/int_stock.rdra",
        "samples/formal-verification/counting_rules.rdra",
    ] {
        let ts = system(rel);
        for e in ts.entity_ids() {
            let pairs = ts.open_states(e, &ts.state_model_values(e)).len() * ts.slots(e);
            if pairs < 2 {
                continue;
            }
            let mut r = reach_with(&ts, budget, Refine::Never, Order::Actions).expect(rel);
            let (held, made) = (r.mdd.held(), r.mdd.made());
            let Ok(uncapped) = deadlocks(&ts, &mut r, e, false) else {
                continue;
            };
            let sets = r.mdd.made() - made;
            let mut r = reach_with(&ts, budget, Refine::Never, Order::Actions).expect(rel);
            r.mdd.set_cap(held + sets - 1);
            assert_eq!(
                deadlocks(&ts, &mut r, e, false),
                Ok(uncapped.clone()),
                "{rel} {e:?}"
            );
            // The pool alone bounds the reader: under one it reads what it reads with none, and
            // a diagram held to R's own nodes goes wide rather than read a wrong verdict.
            let mut r = reach(&ts, budget, Some(pool)).expect(rel);
            let got = deadlocks(&ts, &mut r, e, false);
            assert_eq!(got, Ok(uncapped.clone()), "{rel} {e:?}");
            let mut r = reach(&ts, budget, Some(pool)).expect(rel);
            r.mdd.set_cap(r.mdd.held());
            let got = deadlocks(&ts, &mut r, e, false);
            assert_eq!(got, Err(Stop::Wide), "{rel} {e:?}");
            read += 1;
        }
    }
    assert!(read > 0, "no entity with two pairs and no deadlock");
}

/// The pool bounds the deadlock reader: in a pool of the most `reach` held, the reader's sets
/// and memos, which hold more, are refused, the reader stops (`Stop::Wide`) and the meter is
/// over, which voids the decision (`decide`'s `GaveUp::Memory`).
#[test]
fn the_pool_stops_the_deadlock_reader() {
    use super::deadlock::deadlocks;
    use super::read::Stop;
    use crate::memory::{MemoryPool, MemorySize};

    let budget = Budget::work(super::WORK);
    let pool = |bytes| MemoryPool::for_command(MemorySize::from_bytes(bytes).unwrap(), "--memory");
    let mut stopped = 0;
    for rel in [
        "samples/formal-verification/order.rdra",
        "samples/formal-verification/quantifier_guard.rdra",
        "samples/formal-verification/counting_rules.rdra",
    ] {
        let ts = system(rel);
        for e in ts.entity_ids() {
            let mut r = reach(&ts, budget, Some(pool(1 << 30))).expect(rel);
            let most = r.meter().most();
            assert!(deadlocks(&ts, &mut r, e, false).is_ok(), "{rel} {e:?}");
            // `reach` frees what it learned with, so a small reader can fit where it did.
            if r.meter().most() <= most {
                continue;
            }
            let mut r = reach(&ts, budget, Some(pool(most))).expect("in a pool of its most");
            assert_eq!(
                deadlocks(&ts, &mut r, e, false),
                Err(Stop::Wide),
                "{rel} {e:?}"
            );
            assert!(r.meter().over(), "{rel} {e:?}");
            stopped += 1;
        }
    }
    assert!(stopped > 0);
}

/// The class moves the walk reads off the partition are the reference's, each call held to it
/// in a test build (`partition/reference.rs`). The keys run from every cell, where each row is
/// a block of its own and a successor's map differs from its source's below the event's trie,
/// to a single cell and none.
#[test]
fn the_class_moves_are_the_preimages_pairs() {
    use super::partition::refine;
    let budget = Budget::work(super::WORK);
    let mut pairs = 0;
    for (rel, n) in [
        ("samples/formal-verification/int_stock.rdra", 3),
        ("samples/formal-verification/counting_rules.rdra", 3),
        ("samples/formal-verification/order.rdra", 2),
    ] {
        let root = crate::lifecycle::tests::repo_root();
        let model = crate::load_project(&[root.join(rel)], None)
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
            .model;
        let bounds = Bounds::uniform(std::num::NonZeroU8::new(n).unwrap(), 5);
        let ts = TransitionSystem::build(&model, bounds, &Scope::ALL).ts;
        let rises = vec![false; ts.action_ids().count()];
        let reached = || reach(&ts, budget, None).expect("within the budget");
        let cells = reached().level_of.len();
        let keys: [Vec<usize>; 4] = [
            (0..cells).collect(),
            (0..cells).step_by(2).collect(),
            vec![0],
            vec![],
        ];
        for key in keys {
            let Ok(mut p) = refine(reached(), &key, &rises, usize::MAX) else {
                panic!("{rel}: the partition finishes");
            };
            pairs += p.moves().iter().map(|m| m.2.len()).sum::<usize>();
        }
    }
    assert!(pairs > 0, "some event moves between blocks");
}

/// A ticket's flag, which can be set again once set: that moves a row to itself, no loop.
const FLAG: &str = r#"
entity Ticket "t" {
  id: Int @pk
  status: Enum(open, closed) @default(open)
  flagged: Bool
}
usecase Flag "f"
sets(Flag, Ticket.flagged == true)
"#;

/// With `FLAG`, a ticket's status, which can go back.
const REOPEN: &str = r#"
usecase Close "c"
usecase Reopen "r"
transitions(Close, Ticket.status, open -> closed)
transitions(Reopen, Ticket.status, closed -> open)
"#;

/// The loop marks are the reference's, each call held to it in a test build
/// (`partition/reference.rs`), on keys from every cell, where no block holds two rows and so
/// none loops, to none, where the one block loops when any silent cycle does. The flag alone
/// loops in no block.
#[test]
fn the_loop_marks_are_the_whole_rounds_marks() {
    use super::partition::refine;
    use crate::lifecycle::tests::model_from;
    let budget = Budget::work(super::WORK);
    let file = |rel: &str| {
        let root = crate::lifecycle::tests::repo_root();
        (crate::load_project(&[root.join(rel)], None))
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
            .model
    };
    let marks = |model: &crate::model::SemanticModel, n: u8| {
        let bounds = Bounds::uniform(std::num::NonZeroU8::new(n).unwrap(), 5);
        let ts = TransitionSystem::build(model, bounds, &Scope::ALL).ts;
        let rises = vec![false; ts.action_ids().count()];
        let reached = || reach(&ts, budget, None).expect("within the budget");
        let cells = reached().level_of.len();
        let keys: [Vec<usize>; 4] = [
            (0..cells).collect(),
            (0..cells).step_by(2).collect(),
            vec![0],
            vec![],
        ];
        keys.map(|key| {
            let Ok(mut p) = refine(reached(), &key, &rises, usize::MAX) else {
                panic!("the partition finishes");
            };
            (key.len() == cells, p.cycle_blocks().len(), p.blocks)
        })
    };
    let (mut looping, mut blocks) = (0, 0);
    for (name, model, n) in [
        ("flag and reopen", model_from(&format!("{FLAG}{REOPEN}")), 2),
        (
            "temporal_fair",
            file("samples/formal-verification/temporal_fair.rdra"),
            2,
        ),
        (
            "temporal_fair",
            file("samples/formal-verification/temporal_fair.rdra"),
            3,
        ),
        ("order", file("samples/formal-verification/order.rdra"), 2),
    ] {
        for (every_cell, looped, of) in marks(&model, n) {
            assert!(
                !every_cell || looped == 0,
                "{name}: a block of one row loops"
            );
            looping += looped;
            blocks += of;
        }
    }
    assert!(0 < looping && looping < blocks, "some blocks loop, not all");
    for (_, looped, _) in marks(&model_from(FLAG), 2) {
        assert_eq!(looped, 0, "flag alone: a block loops");
    }
}

/// The loop marks make maps in the partition's store after `refine` returned. In a pool of the
/// most the refinement held, the pool refuses some of them: the marks are the ones read
/// without a pool, or the partition says it stopped for memory. Unchecked, a Panel of nine
/// columns or more read no block that loops, where one does.
#[test]
fn the_loop_marks_stop_when_the_pool_refuses_their_maps() {
    use super::partition::{refine, Stop};
    use crate::memory::{MemoryPool, MemorySize};
    let budget = Budget::work(super::WORK);
    let pool = |bytes| MemoryPool::for_command(MemorySize::from_bytes(bytes).unwrap(), "--memory");
    let (mut lost, mut stopped) = (0, 0);
    for k in [3, 6, 9, 12] {
        let ts = panel(&format!("loop_marks_{k}"), k, "");
        let rises = vec![false; ts.action_ids().count()];
        for key in [vec![], vec![0]] {
            let partition = |pool| {
                let r = reach(&ts, budget, pool).expect("within the budget");
                let Ok(p) = refine(r, &key, &rises, usize::MAX) else {
                    panic!("Panel of {k}: the partition finishes");
                };
                p
            };
            let mut alone = partition(None);
            let most = alone.meter().most();
            let want = alone.cycle_blocks();
            assert!(!want.is_empty(), "Panel of {k}: a block loops");
            drop(alone);
            let mut p = partition(Some(pool(most)));
            let got = p.cycle_blocks();
            match p.stopped() {
                None => assert_eq!(got, want, "Panel of {k}, key {key:?}"),
                Some(Stop::Memory) => stopped += 1,
                Some(_) => panic!("Panel of {k}, key {key:?}: stopped for nodes"),
            }
            lost += usize::from(got != want);
        }
    }
    assert!(
        lost > 0 && stopped >= lost,
        "{lost} lost, {stopped} stopped"
    );
}

/// The loop marks' memos are charged to the pool as they grow (`Part::Marks`). Each run here
/// has the room a charge beside it leaves, swept from none past the maps the marks make and
/// their memos together, and its own charge holds nothing ahead, so maps and memos meet the
/// pool as they grow. A run that stops stops for memory; one that does not reads the marks
/// of a run with no pool; one with room for both does not stop; and one with room for the
/// maps but not the memos stops, where uncharged memos let it finish past the pool.
#[test]
fn the_loop_marks_stop_when_the_pool_refuses_their_memos() {
    use super::meter::Part;
    use super::partition::{refine, Stop};
    use crate::memory::{Charge, MemoryPool, MemorySize};
    let budget = Budget::work(super::WORK);
    let mut stopped_for_memos = 0;
    for k in [6, 9, 12] {
        let ts = panel(&format!("memo_room_{k}"), k, "");
        let rises = vec![false; ts.action_ids().count()];
        for key in [vec![], vec![0]] {
            let partition = |pool| {
                let r = reach(&ts, budget, pool).expect("within the budget");
                let Ok(p) = refine(r, &key, &rises, usize::MAX) else {
                    panic!("Panel of {k}: the partition finishes");
                };
                p
            };
            let mut alone = partition(None);
            let before = alone.meter().held();
            let want = alone.cycle_blocks();
            let maps = alone.meter().held() - before;
            let memos = alone.meter().peak_of(Part::Marks);
            assert!(
                memos > 0,
                "Panel of {k}, key {key:?}: the memos are charged"
            );
            drop(alone);
            let steps = 16;
            for i in 0..=steps + 2 {
                let room = (maps + memos) * i / steps;
                let size = MemorySize::from_bytes(1 << 40).unwrap();
                let pool = MemoryPool::for_command(size, "--memory");
                let mut p = partition(Some(pool));
                p.meter().trim();
                let _beside = Charge::hold(pool, pool.left() - room).expect("the pool has it");
                let got = p.loop_marks();
                let at = format!("Panel of {k}, key {key:?}, room {room} for {maps} + {memos}");
                match p.stopped() {
                    None => assert_eq!(got, want, "{at}"),
                    Some(Stop::Memory) => assert!(room < maps + memos, "{at}: stopped"),
                    Some(_) => panic!("{at}: stopped for nodes"),
                }
                stopped_for_memos += usize::from(room >= maps && p.stopped().is_some());
            }
        }
    }
    assert!(
        stopped_for_memos > 0,
        "no run with room for the maps stopped for the memos"
    );
}

/// The refinement's tries and memos are charged as they grow (`Part::Refinement`), and so are
/// the walks that read the class moves (`Part::Classes`). Each run has the room a charge
/// beside it leaves, swept from none past the most a run held. A run that stops stops for
/// memory, in a pool that alone had room for it, so it is crowded, though the walks charge
/// from helper threads (`memory::note`); one that does not stop reads the blocks and the class
/// moves of a run with the whole pool.
#[test]
fn the_refinement_and_its_walks_stop_when_the_pool_refuses_them() {
    use super::meter::Part;
    use super::partition::{refine, Stop};
    use crate::memory::{watch, Charge, MemoryPool, MemorySize};
    let budget = Budget::work(super::WORK);
    let pool = || MemoryPool::for_command(MemorySize::from_bytes(1 << 40).unwrap(), "--memory");
    let (mut refused_refinement, mut refused_walks) = (0, 0);
    for k in [6, 9] {
        let ts = panel(&format!("refine_room_{k}"), k, "");
        let rises = vec![false; ts.action_ids().count()];
        let key = vec![0];
        // The partition, or `None` when the set or the refinement stopped for memory.
        let partition = |pool| match reach(&ts, budget, Some(pool)) {
            Err(GaveUp::Memory) => None,
            Err(why) => panic!("Panel of {k}: {why:?}"),
            Ok(r) => match refine(r, &key, &rises, usize::MAX) {
                Ok(p) => Some(p),
                Err(Stop::Memory) => None,
                Err(_) => panic!("Panel of {k}: the refinement stops for memory alone"),
            },
        };
        let (whole, alone) = watch(|| partition(pool()));
        let mut whole = whole.expect("the partition finishes in the whole pool");
        let want = (whole.blocks, whole.moves());
        let walks = whole.meter().peak_of(Part::Classes);
        assert!(whole.meter().peak_of(Part::Refinement) > 0, "Panel of {k}");
        assert!(walks > 0, "Panel of {k}: the walks are charged");
        drop(whole);
        let steps = 16;
        for i in 0..=steps + 2 {
            let room = alone.peak * i / steps;
            let pool = pool();
            let _beside = Charge::hold(pool, pool.left() - room).expect("the pool has it");
            let (got, seen) = watch(|| partition(pool));
            let at = format!("Panel of {k}, room {room} of {}", alone.peak);
            match got {
                Some(mut p) => assert_eq!((p.blocks, p.moves()), want, "{at}"),
                None => {
                    assert!(seen.crowded, "{at}: a stop the pool alone had room for");
                    refused_refinement += 1;
                }
            }
        }
        // The walks alone: a partition made in the whole pool, then the room of the sweep.
        for i in 0..=steps + 2 {
            let room = walks * i / steps;
            let pool = pool();
            let mut p = partition(pool).expect("the partition finishes in the whole pool");
            p.meter().trim();
            let _beside = Charge::hold(pool, pool.left() - room).expect("the pool has it");
            let (moves, seen) = watch(|| p.moves());
            let at = format!("Panel of {k}, room {room} for walks of {walks}");
            match p.stopped() {
                None => assert_eq!((p.blocks, moves), want, "{at}"),
                Some(Stop::Memory) => {
                    assert!(seen.crowded, "{at}: a stop the pool alone had room for");
                    refused_walks += 1;
                }
                Some(_) => panic!("{at}: stopped for nodes"),
            }
        }
    }
    assert!(
        refused_refinement > 0 && refused_walks > 0,
        "{refused_refinement} runs stopped in the set or the refinement, {refused_walks} in the walks"
    );
}

/// The violations and deadlocks the engine decides a cone with carry a trace of their own
/// (`witness.rs`): each violation is one explicit BFS reports, not a fault, with a trace no
/// shorter than explicit BFS's shortest; each deadlock is at a value explicit BFS finds stuck,
/// with a trace no shorter than its own. Where the trace's last state is one explicit BFS
/// stores, it is the state the diagnostic names.
#[test]
fn the_engine_traces_what_explicit_bfs_reports() {
    use super::decide::decide;
    use crate::lifecycle::cone::Target;
    use crate::lifecycle::diag::StateDiag;
    use crate::lifecycle::explore::Checks;
    use crate::lifecycle::findings::Progress;

    let caps = Caps {
        views: false,
        ..Caps::new(usize::MAX, 200_000)
    };
    let steps = |d: &StateDiag| d.trace().map(|t| t.steps.len());
    let (mut violations, mut stuck) = (0, 0);
    for rel in [
        "samples/formal-verification/check_unmet.rdra",
        "samples/formal-verification/after_assert_unmet.rdra",
        "samples/formal-verification/min_card_unmet.rdra",
        "samples/formal-verification/quantifier_none.rdra",
        "samples/formal-verification/unique_double_booking.rdra",
        "samples/formal-verification/cross_order_payment_split.rdra",
        "crates/rdra-ish-cli/tests/engine_corpus/safety_null_columns_eq.rdra",
        "crates/rdra-ish-cli/tests/engine_corpus/safety_event_overflow.rdra",
    ] {
        let ts = system(rel);
        // Named checks: no later pass reads the run, so the engine traces what it finds.
        let names = (ts.invariants().iter().map(|i| i.name.clone()))
            .chain(ts.after_asserts().iter().map(|a| a.name.clone()))
            .collect();
        let checks = Checks::Named(names);
        let targets: Vec<Target> = (0..ts.invariants().len())
            .map(Target::Invariant)
            .chain((0..ts.after_asserts().len()).map(Target::AfterAssert))
            .collect();
        let explicit = ts.clone().run_checking(caps, checks.clone());
        assert!(explicit.complete, "{rel}");
        let reported: Vec<&StateDiag> = (explicit.diags.iter())
            .map(|d| &d.diag)
            .filter(|d| d.trace().is_some())
            .collect();
        let decided = match decide(&ts, &ts, caps, &checks, &targets, false) {
            Ok(d) => d,
            Err(why) => panic!("{rel}: the engine fell back: {why:?}"),
        };
        assert_eq!(decided.diags.len(), reported.len(), "{rel}");
        for d in &decided.diags {
            let name = d.diag.name(&[]);
            let want = (reported.iter())
                .find(|x| x.name(&[]) == name)
                .unwrap_or_else(|| panic!("{rel}: {name} is not explicit BFS's"));
            assert!(
                matches!(
                    d.diag,
                    StateDiag::ConstraintViolated { .. } | StateDiag::AfterAssertViolated { .. }
                ),
                "{rel}: {:?}",
                d.diag
            );
            assert!(steps(&d.diag) >= steps(want), "{rel}: {name}");
            violations += 1;
        }
    }
    for rel in [
        "crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_loop_unreached.rdra",
        "crates/rdra-ish-cli/tests/engine_corpus/z3_needs_run_mark.rdra",
    ] {
        let ts = system(rel);
        let checks = Checks::none();
        for e in ts.entity_ids() {
            let explicit = ts.clone().run_checking(caps, checks.clone());
            let want = ts.state_model_findings(e, &explicit.graph());
            let decided = match decide(&ts, &ts, caps, &checks, &[Target::Entity(e)], false) {
                Ok(d) => d,
                Err(why) => panic!("{rel} {e:?}: the engine fell back: {why:?}"),
            };
            let got = &decided.entities[0].1.deadlocks;
            assert_eq!(got.len(), want.deadlocks.len(), "{rel} {e:?}");
            for (g, w) in got.iter().zip(&want.deadlocks) {
                match (&g.progress, &w.progress) {
                    (Progress::Leaves, Progress::Leaves) => {}
                    (Progress::Stuck { diag, .. }, Progress::Stuck { at, .. }) => {
                        let shortest = explicit.trace_to(*at).expect("a trace").steps.len();
                        assert!(steps(diag) >= Some(shortest), "{rel} {e:?}");
                        assert!(matches!(**diag, StateDiag::Deadlock { .. }), "{rel}");
                        stuck += 1;
                    }
                    (g, w) => panic!("{rel} {e:?}: the engine read {g:?}, explicit BFS {w:?}"),
                }
            }
        }
    }
    assert!(
        violations >= 4 && stuck >= 2,
        "{violations} violations, {stuck} deadlocks"
    );
}

/// A run that stops once every check fails, with every check broken, still runs explicitly:
/// explicit BFS stops at its first violation of the last check and prints the count it reached
/// there, which the set does not tell (decision 1). The engine decides that before it searches
/// any trace.
#[test]
fn every_broken_check_on_a_stopping_run_falls_back() {
    use super::decide::{decide, Fallback};
    use crate::lifecycle::cone::Target;
    use crate::lifecycle::explore::Checks;

    let caps = Caps {
        views: false,
        ..Caps::new(usize::MAX, 200_000)
    };
    let ts = system("samples/formal-verification/check_unmet.rdra");
    let names = ts.invariants().iter().map(|i| i.name.clone()).collect();
    let checks = Checks::Named(names);
    let targets: Vec<Target> = (0..ts.invariants().len()).map(Target::Invariant).collect();
    // The run that reads on past its violations gets the engine's traces...
    let decided = decide(&ts, &ts, caps, &checks, &targets, false)
        .unwrap_or_else(|why| panic!("the engine fell back: {why:?}"));
    assert!(!decided.diags.is_empty());
    // ...and the same run stopping once all are broken falls back on the finding. A run that
    // stops once every check fails evaluates every check.
    match decide(
        &ts,
        &ts,
        caps.until_all_violated(),
        &Checks::All,
        &targets,
        false,
    ) {
        Err(left) if matches!(left.why, Fallback::Found(_)) => {}
        other => panic!(
            "expected a fallback on a finding, got {:?}",
            other.map(|d| d.diags.len())
        ),
    }
}

/// The moves the rule of `fit.rs` reads off a set are explicit BFS's: on a set of at most 1,024
/// states the engine reads every state's moves, self-loops and repeats included, and they are
/// the moves the complete explicit run counts; on a larger set the states spread over it
/// estimate them within a tenth. A store `store_bytes` models within the room fits, and one
/// state more than `most_states` does not, whatever its moves.
#[test]
fn the_rule_reads_explicit_bfs_moves_off_the_set() {
    use crate::memory::{MemoryPool, MemorySize};
    let mut large = 0;
    for (rel, instances) in [
        ("samples/formal-verification/order.rdra", 1),
        ("samples/formal-verification/order.rdra", 2),
        ("samples/formal-verification/order.rdra", 4),
        ("samples/formal-verification/quantifier_guard.rdra", 2),
        ("samples/formal-verification/quantifier_guard.rdra", 3),
        ("samples/formal-verification/counting_rules.rdra", 3),
    ] {
        let root = crate::lifecycle::tests::repo_root();
        let model = (crate::load_project(&[root.join(rel)], None))
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
            .model;
        let bounds = Bounds {
            instances: std::num::NonZeroU8::new(instances).expect("instances"),
            ..Bounds::VERIFY
        };
        let ts = TransitionSystem::build(&model, bounds, &Scope::ALL).ts;
        let rel = format!("{rel} at {instances}");
        let run = ts.clone().run(Caps::new(usize::MAX, usize::MAX));
        assert!(run.complete, "{rel}");
        let reached = reach(&ts, Budget::work(super::WORK), None)
            .unwrap_or_else(|why| panic!("{rel}: {why:?}"));
        assert_eq!(reached.count, run.states.len() as u128, "{rel}");
        let moves = super::fit::moves(&ts, &reached).expect("no pool");
        let want = u128::from(run.moves());
        if reached.count <= 1024 {
            assert_eq!(moves, want, "{rel}");
        } else {
            large += 1;
            assert!(
                moves * 10 >= want * 9 && moves * 10 <= want * 11,
                "{rel}: {moves} against {want}"
            );
        }
        for graph in [true, false] {
            let explicit = match graph {
                true => run.peak,
                false => {
                    let caps = Caps::new(usize::MAX, usize::MAX).until_all_violated();
                    let run = ts.clone().run(caps);
                    assert!(run.complete, "{rel}");
                    run.peak
                }
            };
            let store = super::Room::of(Caps::VERIFY)
                .explicit_store(&ts, &reached, graph)
                .expect("explicit BFS can finish it");
            assert!(
                store >= explicit && store <= 2 * explicit,
                "{rel}: {store} against {explicit}"
            );
        }
        let limit = MemorySize::from_bytes(64 << 20).expect("a size");
        let room =
            super::Room::of(Caps::VERIFY.charged_to(MemoryPool::for_command(limit, "--memory")));
        let most = room.most_states(&ts, true);
        assert!(most < super::bfs_states(), "{rel}");
        assert!(room.fits(&ts, most as u128, 0, true), "{rel}");
        assert!(!room.fits(&ts, most as u128 + 1, 0, true), "{rel}");
        assert!(
            !room.fits(&ts, most as u128, 100 * most as u128, true),
            "{rel}"
        );
        let unpooled = super::Room::of(Caps::VERIFY).most_states(&ts, true);
        assert_eq!(unpooled, super::bfs_states(), "{rel}");
    }
    assert!(large > 0, "a set past 1,024 states");
}

/// The small samples and the corpus cases, by path from the repository root.
fn small_models() -> Vec<String> {
    let root = crate::lifecycle::tests::repo_root();
    let corpus = "crates/rdra-ish-cli/tests/engine_corpus";
    let lines = |p: std::path::PathBuf| -> Vec<String> {
        (std::fs::read_to_string(p).expect("a list").lines())
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_string)
            .collect()
    };
    // A domain sample takes long to build in debug, for the same shapes.
    let samples = lines(root.join("samples.txt")).into_iter();
    let cases = lines(root.join(corpus).join("CASES")).into_iter();
    samples
        .filter(|l| l.starts_with("samples/formal-verification/"))
        .chain(cases.map(|c| format!("{corpus}/{c}.rdra")))
        .collect()
}

/// The cone of each entity with a state model of every model of `small_models` whose name
/// `keep` admits, the others left unread, at 2 instances, where it has at most 200 states: its
/// name, the cone, the entity in it, and the values of the state model.
#[allow(clippy::type_complexity)]
fn small_cones(
    keep: impl Fn(&str) -> bool,
) -> Vec<(
    String,
    TransitionSystem,
    crate::lifecycle::types::EntId,
    Vec<(crate::lifecycle::VarId, crate::lifecycle::types::Value)>,
)> {
    use crate::lifecycle::cone::Target;
    let root = crate::lifecycle::tests::repo_root();
    let mut out = Vec::new();
    for file in small_models().into_iter().filter(|f| keep(f)) {
        let Ok(p) = crate::load_project(&[root.join(&file)], None) else {
            continue;
        };
        let bounds = Bounds::uniform(std::num::NonZeroU8::new(2).unwrap(), 2);
        let ts = TransitionSystem::build(&p.model, bounds, &Scope::ALL).ts;
        for e in ts.entity_ids() {
            let cone = ts.target_cone(Target::Entity(e));
            let sys = ts.restrict_to(&cone.vars, &cone.keep);
            let local = sys.local_entity(ts.entity(e).key);
            let values = sys.state_model_values(local);
            let small = reach(&sys, Budget::work(100_000), None).is_ok_and(|r| r.count <= 200);
            if !values.is_empty() && small {
                let name = format!("{file} {}", ts.entity(e).id);
                out.push((name, sys, local, values));
            }
        }
    }
    out
}

fn is(
    (var, v): (crate::lifecycle::VarId, crate::lifecycle::types::Value),
) -> crate::lifecycle::Pred {
    use crate::lifecycle::types::{At, CmpOp, Pred, Term};
    let at = At::Bound(0);
    Pred::Cmp(Term::Slot { var, at }, CmpOp::Eq, Term::Lit(v))
}

/// The `can_reach` reader decides what explicit BFS does, and traces a violation as short as
/// its shortest that reads at its end what explicit BFS reads there: on `small_cones`, for
/// every pair of values of the state model, `can_reach(value).along(the other)`, so that a
/// trigger narrower than the rows' presence is read too. With no node to make it stops
/// rather than decide.
fn check_reach_reader(keep: impl Fn(&str) -> bool) -> (usize, usize, usize) {
    use super::reach::{differs, unreached};
    use super::read::{Reader, Stop};
    use crate::lifecycle::types::{ModelRef, Reach, Site};

    let budget = Budget::work(100_000);
    let (mut holds, mut violated, mut stopped) = (0, 0, 0);
    for (name, mut sys, e, values) in small_cones(keep) {
        sys.reach = (values.iter())
            .flat_map(|&from| values.iter().map(move |&to| (from, to)))
            .map(|(from, to)| Reach {
                name: format!("{from:?} to {to:?}"),
                binders: vec![e],
                link: is(from),
                goal: is(to),
                site: Site::new(ModelRef::Synthesized, &None),
            })
            .collect();
        let run = sys.clone().run(Caps::new(usize::MAX, usize::MAX));
        assert!(run.complete);
        let mut r = reach(&sys, budget, None).expect("within the budget");
        for i in 0..sys.reach.len() {
            let what = format!("{name} {}", sys.reach[i].name);
            let want = sys.reach_failure(i, &run.graph());
            let got = unreached(&sys, &mut r, i, true);
            match (&got, &want) {
                (Ok(None), None) => holds += 1,
                (Ok(Some(got)), Some(_)) => {
                    assert_eq!(differs(&sys, i, &run, got), None, "{what}");
                    violated += 1;
                    let again = unreached(&sys, &mut r, i, false).map(|x| x.is_some());
                    assert_eq!(again, Err(Stop::Found(Reader::Reach)), "{what}");
                }
                _ => panic!(
                    "{what}: {:?}, explicit BFS {want:?}",
                    got.map(|x| x.is_some())
                ),
            }
            if i == 0 {
                let mut r = reach(&sys, budget, None).expect("within the budget");
                r.mdd.make_at_most(r.mdd.made());
                match unreached(&sys, &mut r, i, true) {
                    Err(Stop::Wide) => stopped += 1,
                    // It needed no node the set did not hold.
                    other => {
                        assert_eq!(other.map(|x| x.is_some()), Ok(want.is_some()), "{what}")
                    }
                }
            }
        }
    }
    (holds, violated, stopped)
}

/// The shard count of the readers' tests below, for `every_small_model_is_in_one_shard`.
const READER_SHARDS: usize = 5;

/// The shards of the readers' tests partition the models: each is in exactly one shard.
#[test]
fn every_small_model_is_in_one_shard() {
    assert_keys_partition(small_models().iter().map(String::as_str), READER_SHARDS);
}

// [`check_reach_reader`] on the models in shards by path, so that each test stays in a pull
// request's 10 s a test; the floors over all of them on main (`the_reach_reader_decides_what_explicit_bfs_does_on_the_whole_corpus`).
shards!(the_reach_reader_agrees, of 5:
    the_reach_reader_decides_what_explicit_bfs_does_shard_0 = 0,
    the_reach_reader_decides_what_explicit_bfs_does_shard_1 = 1,
    the_reach_reader_decides_what_explicit_bfs_does_shard_2 = 2,
    the_reach_reader_decides_what_explicit_bfs_does_shard_3 = 3,
    the_reach_reader_decides_what_explicit_bfs_does_shard_4 = 4,
);

fn the_reach_reader_agrees(shard: usize, of: usize) {
    assert_eq!(of, READER_SHARDS);
    let (holds, violated, _) = check_reach_reader(|name| in_shard(name, shard, of));
    assert!(
        holds + violated > 0,
        "shard {shard} of {of} checked nothing"
    );
}

/// Every small cone, on main only (.config/nextest.toml): the floors over the whole corpus,
/// which no shard can hold without breaking when a case is added.
#[test]
fn the_reach_reader_decides_what_explicit_bfs_does_on_the_whole_corpus() {
    let (holds, violated, stopped) = check_reach_reader(|_| true);
    assert!(
        holds >= 100 && violated >= 100 && stopped >= 20,
        "{holds} hold, {violated} violated, {stopped} stopped"
    );
}

/// Holds `TransitionSystem::step_cells`, from which the learner takes the cells a group per
/// binding reads, to the move generator: in reachable states of `small_cones`, no value of a
/// cell outside them changes the moves at the binding. The learner's own check sees two values
/// of such a cell, this one all of them. A cell that every move leaves as it is, or that every
/// move sets to one value, is no cell read. Returns how many cells of three or more values it
/// tried at bindings with a move.
fn check_step_cells(keep: impl Fn(&str) -> bool) -> usize {
    use crate::lifecycle::State;
    const STATES: usize = 12;
    let mut wide = 0;
    for (name, sys, _, _) in small_cones(keep) {
        let run = sys.clone().run(Caps::new(usize::MAX, usize::MAX));
        assert!(run.complete, "{name}");
        let mut dom = vec![0; sys.width];
        for v in sys.var_ids() {
            let decl = sys.var(v);
            let at = sys.offset(v);
            dom[at..at + sys.slots_of(&decl.kind)].fill(decl.domain.size(&sys));
        }
        let mut s = State(vec![0; sys.width].into());
        let mut scratch = s.clone();
        for i in (0..run.states.len()).step_by(run.states.len().div_ceil(STATES)) {
            run.states.read_into(i, &mut s.0);
            for act in sys.action_ids() {
                let action = &sys.actions[act.index()];
                let sizes: Vec<_> = (action.params.iter())
                    .map(|p| sys.slots(p.entity))
                    .collect();
                for b in every_binding(&sizes) {
                    let reads = sys.step_cells(action, &b);
                    let mut moves = |s: &State| {
                        let mut out: Vec<Vec<u8>> = Vec::new();
                        sys.each_bound_move(act, &b, s, &mut scratch, |_, next| {
                            out.push(next.0.to_vec());
                        });
                        out
                    };
                    let base = moves(&s);
                    for c in (0..sys.width).filter(|c| !reads.contains(c)) {
                        let was = s.0[c];
                        let at = |v: u8| format!("{name}: {} {b:?}, cell {c} = {v}", action.name);
                        // Per move, whether it leaves the cell as it is at every value so far.
                        let mut keeps: Vec<bool> = base.iter().map(|n| n[c] == was).collect();
                        let mut sets = vec![true; base.len()];
                        for v in (0..dom[c]).map(|v| v as u8).filter(|&v| v != was) {
                            s.0[c] = v;
                            let got = moves(&s);
                            assert_eq!(got.len(), base.len(), "{}", at(v));
                            for (j, (got, base)) in got.iter().zip(&base).enumerate() {
                                keeps[j] &= got[c] == v;
                                sets[j] &= got[c] == base[c];
                                let same = |x: usize| x == c || got[x] == base[x];
                                assert!((0..sys.width).all(same), "{}", at(v));
                                assert!(keeps[j] || sets[j], "{}", at(v));
                            }
                        }
                        s.0[c] = was;
                        wide += usize::from(dom[c] > 2 && !base.is_empty());
                    }
                }
            }
        }
    }
    wide
}

shards!(the_step_cells_agree, of 5:
    a_step_reads_only_its_step_cells_shard_0 = 0,
    a_step_reads_only_its_step_cells_shard_1 = 1,
    a_step_reads_only_its_step_cells_shard_2 = 2,
    a_step_reads_only_its_step_cells_shard_3 = 3,
    a_step_reads_only_its_step_cells_shard_4 = 4,
);

fn the_step_cells_agree(shard: usize, of: usize) {
    assert_eq!(of, READER_SHARDS);
    let wide = check_step_cells(|name| in_shard(name, shard, of));
    assert!(wide > 0, "shard {shard} of {of} checked nothing");
}

/// The property reader decides what explicit BFS does, reads the premise explicit BFS reads as
/// unmet, and traces a violation as short as its shortest (`property::differs`): on
/// `small_cones`, for every pair of values `a` and `b` of the state model, `always` not `b`
/// where `a`, `stable(a)` where `b`'s column holds it or not, `unchanged` of `b`'s column where
/// `a`, and `precedes(a, b)`. With no node to make it stops rather than decide.
fn check_property_reader(
    keep: impl Fn(&str) -> bool,
) -> (std::collections::BTreeMap<(String, bool), usize>, usize) {
    use super::property::{breaks, differs, read_for_test};
    use super::read::{Reader, Stop};
    use crate::lifecycle::types::{At, Ltl, ModelRef, Pred, Property, Site, Term};
    use crate::lifecycle::PropertyVerdict;

    let budget = Budget::work(100_000);
    let mut seen = std::collections::BTreeMap::new();
    let mut stopped = 0;
    for (name, mut sys, e, values) in small_cones(keep) {
        let forms = |a: (_, _), b: (_, _)| {
            let column = Term::Slot {
                var: b.0,
                at: At::Bound(0),
            };
            [
                (is(a), Ltl::Always(Pred::Not(Box::new(is(b))))),
                (Pred::Not(Box::new(is(b))), Ltl::Stable(is(a))),
                (Pred::True, Ltl::Stable(Pred::Or(vec![is(a), is(b)]))),
                (
                    Pred::True,
                    Ltl::Unchanged {
                        when: is(a),
                        columns: vec![column],
                    },
                ),
                (Pred::True, Ltl::Precedes(is(a), is(b))),
            ]
        };
        sys.properties = (values.iter())
            .flat_map(|&a| values.iter().map(move |&b| (a, b)))
            .flat_map(|(a, b)| forms(a, b).map(|form| (a, b, form)))
            .map(|(a, b, (link, formula))| Property {
                name: format!("{:?} {a:?} {b:?}", formula.kind()),
                binders: vec![e],
                link,
                formula,
                fair: Default::default(),
                site: Site::new(ModelRef::Synthesized, &None),
            })
            .collect();
        let run = sys.clone().run(Caps::new(usize::MAX, usize::MAX));
        assert!(run.complete);
        let mut r = reach(&sys, budget, None).expect("within the budget");
        for i in 0..sys.properties.len() {
            let p = &sys.properties[i];
            let what = format!("{name} {}", p.name);
            let read = read_for_test(&sys, &mut r, i, true);
            let read = read.unwrap_or_else(|why| panic!("{what}: {why:?}"));
            assert_eq!(differs(&sys, i, &run, &read), None, "{what}");
            let holds = matches!(read.verdict, PropertyVerdict::Holds);
            *seen
                .entry((format!("{:?}", p.formula.kind()), holds))
                .or_insert(0) += 1;
            if !holds {
                let again = breaks(&sys, &mut r, p, false).map(|x| x.is_some());
                assert_eq!(again, Err(Stop::Found(Reader::Property)), "{what}");
            }
            if i < 5 {
                let mut r = reach(&sys, budget, None).expect("within the budget");
                r.mdd.make_at_most(r.mdd.made());
                match breaks(&sys, &mut r, p, true) {
                    Err(Stop::Wide) => stopped += 1,
                    other => assert_eq!(other.map(|x| x.is_none()), Ok(holds), "{what}"),
                }
            }
        }
    }
    (seen, stopped)
}

// [`check_property_reader`] on the models in shards by path, so that each test stays in a pull
// request's 10 s a test; the floors over all of them on main (`the_property_reader_decides_what_explicit_bfs_does_on_the_whole_corpus`).
shards!(the_property_reader_agrees, of 5:
    the_property_reader_decides_what_explicit_bfs_does_shard_0 = 0,
    the_property_reader_decides_what_explicit_bfs_does_shard_1 = 1,
    the_property_reader_decides_what_explicit_bfs_does_shard_2 = 2,
    the_property_reader_decides_what_explicit_bfs_does_shard_3 = 3,
    the_property_reader_decides_what_explicit_bfs_does_shard_4 = 4,
);

fn the_property_reader_agrees(shard: usize, of: usize) {
    assert_eq!(of, READER_SHARDS);
    let (seen, _) = check_property_reader(|name| in_shard(name, shard, of));
    assert!(!seen.is_empty(), "shard {shard} of {of} checked nothing");
}

/// Every small cone, on main only (.config/nextest.toml): the floors over the whole corpus,
/// which no shard can hold without breaking when a case is added.
#[test]
fn the_property_reader_decides_what_explicit_bfs_does_on_the_whole_corpus() {
    let (seen, stopped) = check_property_reader(|_| true);
    assert!(
        seen.len() == 8 && seen.values().all(|&n| n >= 40) && stopped >= 20,
        "{seen:?}, {stopped} stopped"
    );
}
