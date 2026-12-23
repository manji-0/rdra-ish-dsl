use std::collections::BTreeSet;

use super::{Cache, Mdd, EMPTY, ONE};

type Rows = BTreeSet<Vec<u8>>;

/// `n` rows over levels of `dom` values, from the top down.
fn draw(dom: &[usize], n: usize, seed: &mut u64) -> Rows {
    let mut below = |n: usize| {
        *seed = (*seed)
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        u8::try_from((*seed >> 33) % n as u64).unwrap()
    };
    (0..n)
        .map(|_| dom.iter().rev().map(|&d| below(d)).collect())
        .collect()
}

fn set(m: &mut Mdd, rows: &Rows) -> u32 {
    m.of_rows(&rows.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

fn rows(m: &Mdd, n: u32) -> Rows {
    m.rows(n).into_iter().collect()
}

/// `union`, `minus` and `collect` against sets of rows, on levels of few values and of more
/// than a node's children on the stack.
#[test]
fn the_operations_match_sets_of_rows() {
    let dom = vec![3, 12, 2, 5];
    let mut seed = 7;
    let mut m = Mdd::new(dom.clone());
    let mut kept: Vec<(u32, Rows)> = Vec::new();
    for round in 0..60 {
        let (a, b) = (draw(&dom, 40, &mut seed), draw(&dom, 25, &mut seed));
        let (x, y) = (set(&mut m, &a), set(&mut m, &b));
        let u = m.union(x, y);
        let d = m.minus(x, y, &mut Default::default());
        assert_eq!(rows(&m, u), &a | &b);
        assert_eq!(rows(&m, d), &a - &b);
        // One set is one node, however it was made.
        assert_eq!(set(&mut m, &(&a | &b)), u);
        assert_eq!(m.union(d, y), u);
        kept.push((u, &a | &b));
        kept.push((d, &a - &b));
        if round % 7 == 6 {
            let mut roots: Vec<u32> = kept.iter().map(|k| k.0).collect();
            m.collect(&mut roots);
            for (k, root) in kept.iter_mut().zip(roots) {
                k.0 = root;
            }
            for (n, held) in &kept {
                assert_eq!(rows(&m, *n), *held, "round {round}");
                assert_eq!(set(&mut m, held), *n, "round {round}");
            }
            kept.drain(..kept.len() / 2);
        }
    }
    assert!(!m.full);
}

/// `collect` gives back what no root reaches, keeps the count of the nodes made, clears the
/// marks, and leaves children numbered below their node.
#[test]
fn collect_drops_what_no_root_reaches() {
    let dom = vec![4, 4, 4];
    let mut seed = 3;
    let mut m = Mdd::new(dom.clone());
    let all: Vec<u32> = (0..20)
        .map(|_| set(&mut m, &draw(&dom, 9, &mut seed)))
        .collect();
    let (made, held) = (m.made(), m.held());
    m.set_mark(all[4], 99);
    let mut roots = [all[4], EMPTY, all[4], ONE];
    m.collect(&mut roots);
    assert_eq!((roots[1], roots[3]), (EMPTY, ONE));
    assert_eq!(roots[0], roots[2]);
    assert_eq!(m.made(), made);
    assert_eq!(m.peak(), held);
    assert!(m.held() < held / 4);
    assert_eq!(m.each_node().count() + 2, m.held());
    for n in m.each_node() {
        assert_eq!(m.mark(n), 0);
        assert!(m.kids(n).iter().all(|&k| k < n));
    }
}

/// A node past the cap makes the diagram full; one it holds is found still.
#[test]
fn a_full_diagram_still_finds_its_nodes() {
    let mut m = Mdd::with_cap(vec![2, 2], 4);
    let low = m.mk(0, &[ONE, EMPTY]);
    let top = m.mk(1, &[low, low]);
    assert_eq!(m.held(), 4);
    assert_eq!(m.mk(1, &[low, low]), top);
    assert!(!m.full);
    assert_eq!(m.mk(1, &[EMPTY, low]), EMPTY);
    assert!(m.full);
    assert_eq!(m.mk(0, &[ONE, EMPTY]), low);
}

/// The cache may forget a result, but never gives one of another pair.
#[test]
fn the_cache_gives_no_wrong_result() {
    let mut cache = Cache::new(512);
    let pairs = || (2..60u32).flat_map(|a| (a..60).map(move |b| (a, b)));
    for (a, b) in pairs() {
        cache.put((a, b), 100 * a + b);
        assert_eq!(cache.get((a, b)), Some(100 * a + b));
    }
    let held = pairs()
        .filter(|&(a, b)| match cache.get((a, b)) {
            Some(r) => {
                assert_eq!(r, 100 * a + b);
                true
            }
            None => false,
        })
        .count();
    assert!((200..=512).contains(&held), "{held}");
}
