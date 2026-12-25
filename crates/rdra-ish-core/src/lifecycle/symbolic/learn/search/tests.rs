use std::collections::BTreeSet;
use std::num::NonZeroU8;

use super::super::super::certify::certify;
use super::super::{reach_laid, reach_with, refinement, Lay, Rows};
use super::super::{Budget, Order};
use super::Search;
use crate::lifecycle::{Bounds, Scope, TransitionSystem};

fn system(rel: &str, instances: u8) -> TransitionSystem {
    let root = crate::lifecycle::tests::repo_root();
    let model = crate::load_project(&[root.join(rel)], None)
        .unwrap_or_else(|e| panic!("{rel}: {e}"))
        .model;
    let bounds = Bounds::uniform(NonZeroU8::new(instances).expect("a slot"), 5);
    TransitionSystem::build(&model, bounds, &Scope::ALL).ts
}

fn search<'a>(ts: &'a TransitionSystem, takes: Option<Rows>) -> Option<Search<'a>> {
    let (given, rows) = Order::laid(ts);
    Search::new(ts, given, rows, None, takes).map(|(search, _)| search)
}

const SAMPLES: [&str; 3] = [
    "samples/formal-verification/order.rdra",
    "samples/formal-verification/deadlock.rdra",
    "samples/formal-verification/unique_double_booking.rdra",
];

/// The search ends in an order of all the cells that weighs no more than where it started, the
/// same one each time, and the engine closes the same set in it, certified.
#[test]
fn an_order_searched_for_closes_the_same_set() {
    for rel in SAMPLES {
        let ts = system(rel, 4);
        let found = || {
            let mut search = search(&ts, None).expect("four slots");
            let first = search.lightest();
            search.go(20_000);
            assert!(search.lightest() <= first, "{rel}");
            search.deepen(None);
            let deep = search.lightest();
            search.go(20_000);
            assert!(search.lightest() <= deep, "{rel}");
            let best = search.best();
            assert!(!search.beats(&best), "{rel}");
            best
        };
        let cells = found();
        assert_eq!(cells, found(), "{rel}");
        let every: BTreeSet<usize> = cells.iter().copied().collect();
        assert_eq!((cells.len(), every.len()), (ts.width, ts.width), "{rel}");

        let budget = Budget::work(100_000_000);
        let lay = Lay {
            order: Order::Searched,
            cells: Some(&cells),
        };
        let got = reach_laid(&ts, budget, refinement(), lay, None, &mut 0).expect(rel);
        let want = reach_with(&ts, budget, refinement(), Order::Actions).expect(rel);
        assert_eq!(got.count, want.count, "{rel}");
        assert_eq!(certify(&ts, &got), Ok(()), "{rel}");
    }
}

/// With no more slots than the tried moves bind there is nothing small to search on.
#[test]
fn two_slots_are_not_searched_on() {
    let ts = system(SAMPLES[0], 2);
    assert!(search(&ts, None).is_none());
}

/// The search tells when the few moves it tried reach more rows than the caller takes.
#[test]
fn the_search_tells_too_many_rows() {
    let ts = system(SAMPLES[0], 4);
    let cells: Vec<usize> = (0..ts.width).collect();
    let over = |most| {
        let takes = Rows {
            cells: &cells,
            most,
            read: &std::cell::Cell::new(false),
        };
        search(&ts, Some(takes)).expect("four slots").over
    };
    assert!(over(1));
    assert!(!over(usize::MAX));
}
