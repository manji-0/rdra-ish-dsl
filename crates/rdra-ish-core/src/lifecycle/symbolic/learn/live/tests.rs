use super::super::super::certify::certify;
use super::super::super::deadlock::deadlocks;
use super::super::{
    reach_among, refinement, rounds, rounds_among, Begun, Budget, GaveUp, Order, Reached,
};
use crate::lifecycle::{Bounds, Caps, Scope, TransitionSystem};
use crate::memory::{MemoryPool, MemorySize};

/// Samples whose systems explicit BFS runs to the end.
const SAMPLES: [&str; 6] = [
    "samples/formal-verification/order.rdra",
    "samples/formal-verification/quantifier_guard.rdra",
    "samples/formal-verification/int_stock.rdra",
    "samples/formal-verification/deadlock.rdra",
    "samples/formal-verification/counting_rules.rdra",
    // A guard with an `Exists` the engine lifts (`lift.rs`).
    "crates/rdra-ish-cli/tests/engine_corpus/z3_needs_exists.rdra",
];

fn system(rel: &str) -> TransitionSystem {
    system_at(rel, Bounds::VERIFY)
}

fn system_at(rel: &str, bounds: Bounds) -> TransitionSystem {
    let root = crate::lifecycle::tests::repo_root();
    let model = crate::load_project(&[root.join(rel)], None)
        .unwrap_or_else(|e| panic!("{rel}: {e}"))
        .model;
    TransitionSystem::build(&model, bounds, &Scope::ALL).ts
}

fn budget(work: u128, live: bool) -> Budget {
    Budget {
        live,
        ..Budget::work(work)
    }
}

const WORK: u128 = 100_000_000;

/// The pass closes explicit BFS's set in every order, certified, whether it runs through or
/// stops every few units of work and goes on.
#[test]
fn the_pass_reaches_what_explicit_bfs_reaches() {
    for rel in SAMPLES {
        let ts = system(rel);
        let run = ts.clone().run(Caps::new(usize::MAX, 200_000));
        assert!(run.complete, "{rel}");
        for order in [Order::Actions, Order::Bindings, Order::Rows, Order::Ways] {
            for turn in [WORK, 500] {
                let begun = rounds(
                    &ts,
                    budget(WORK, true),
                    refinement(),
                    order.into(),
                    None,
                    &mut 0,
                );
                let Ok(Begun::Live(mut live)) = begun else {
                    panic!("{rel} {order:?}: no guard keeps the rounds");
                };
                let (mut most, mut stops) = (turn, 0);
                while let Err(why) = live.go(most) {
                    assert!(why.at_work(), "{rel} {order:?}: {why:?}");
                    assert!(live.seen() <= run.states.len() as u128, "{rel} {order:?}");
                    (most, stops) = (most + turn, stops + 1);
                }
                assert_eq!(stops > 0, turn < live.work(), "{rel} {order:?}: {stops}");
                let reached = live.finish().expect("a closed set");
                assert_eq!(reached.count, run.states.len() as u128, "{rel} {order:?}");
                for i in 0..run.states.len() {
                    let s = run.states.get(i).expect("a stored state");
                    assert!(reached.contains(&s.0), "{rel} {order:?}: state {i}");
                }
                assert_eq!(certify(&ts, &reached), Ok(()), "{rel} {order:?}");
            }
        }
    }
}

/// The readers read the relations of every move the pass learned: a relation built before the
/// pass ended would lack the moves out of a value, and report a deadlock there.
#[test]
fn the_readers_read_every_move_the_pass_learned() {
    for rel in SAMPLES {
        let ts = system(rel);
        let set = |live| {
            reach_among(&ts, budget(WORK, live), &[Order::Actions], None, &mut 0)
                .unwrap_or_else(|why| panic!("{rel}: {why:?}"))
        };
        for e in ts.entity_ids() {
            let read = |live| {
                deadlocks(&ts, &mut set(live), e, true).map(|found| {
                    let stuck = |p: &crate::lifecycle::findings::ValueProgress| {
                        let leaves = crate::lifecycle::findings::Progress::Leaves;
                        (p.var, p.value, p.progress == leaves)
                    };
                    found.iter().map(stuck).collect::<Vec<_>>()
                })
            };
            assert_eq!(read(true), read(false), "{rel} {e:?}");
        }
    }
}

/// The orders share one work budget, and one pool: a pool that holds one pass but not two
/// still closes the set, and one too small for any gives every byte back.
#[test]
fn the_orders_share_the_budget_and_the_pool() {
    let ts = system(SAMPLES[2]);
    let orders = [Order::Bindings, Order::Rows, Order::Ways, Order::Actions];
    let among = |work, memory| reach_among(&ts, budget(work, true), &orders, memory, &mut 0);
    let whole = among(WORK, None).expect("within the budget");
    let most = whole.meter().most();
    assert!(orders.contains(&whole.order));
    let mut seen = 0;
    let got = reach_among(&ts, budget(whole.work / 2, true), &orders, None, &mut seen);
    assert!(got.is_err_and(GaveUp::at_work));
    assert!(0 < seen && seen <= whole.count, "{seen}");
    let pool = |bytes| MemoryPool::for_command(MemorySize::from_bytes(bytes).unwrap(), "--memory");
    let room = pool(2 * most);
    assert_eq!(among(WORK, Some(room)).expect("room").count, whole.count);
    let short = pool(most / 4);
    assert_eq!(among(WORK, Some(short)).err(), Some(GaveUp::Memory));
    assert_eq!(short.held(), 0);
}

/// Over every row of a group's cells, reachable or not, the rows its guards rule out before
/// anything is asked have no move, and on these samples they are most of the rows with none.
#[test]
fn the_guards_rule_out_only_rows_with_no_move() {
    let (mut out, mut still) = (0, 0);
    for rel in SAMPLES {
        let ts = system(rel);
        let begun = rounds(
            &ts,
            budget(WORK, true),
            refinement(),
            Order::Rows.into(),
            None,
            &mut 0,
        );
        let Ok(Begun::Live(live)) = begun else {
            panic!("{rel}: no guard keeps the rounds");
        };
        for gi in 0..live.groups.len() {
            for (row, blocked) in live.every_row(gi, 4096) {
                let moves = live.moves_from(gi, &row);
                assert!(!blocked || moves == 0, "{rel}: group {gi} at {row:?}");
                out += usize::from(blocked);
                still += usize::from(!blocked && moves == 0);
            }
        }
    }
    assert!(out > 10 * still, "{out} ruled out, {still} left");
}

/// Rows alike in every action give the actions' order no span to choose by, and it holds every
/// combination of their values. The run in rounds then goes on in the rows' order, and closes
/// the same set for a fraction of the work; an order that makes as many nodes does not replace
/// it, and costs a small part of it.
#[test]
fn a_run_in_rounds_changes_to_a_far_lighter_order() {
    let six = std::num::NonZeroU8::new(6).expect("not zero");
    let bounds = Bounds::uniform(six, Bounds::VERIFY.int_max);
    let ts = system_at("samples/formal-verification/order.rdra", bounds);
    let guarded = Budget::run(WORK, u128::MAX, usize::MAX);
    let run = |order, rivals: &[Order]| -> Box<Reached> {
        match rounds_among(&ts, guarded, refinement(), order, rivals, None, &mut 0) {
            Ok(Begun::Closed(r)) => r,
            Ok(Begun::Live(_)) => panic!("the guard keeps the rounds"),
            Err(why) => panic!("{why:?}"),
        }
    };
    let alone = run(Order::Actions, &[]);
    let raced = run(Order::Actions, &[Order::Rows, Order::Ways]);
    assert_eq!((alone.order, raced.order), (Order::Actions, Order::Rows));
    assert_eq!((alone.count, raced.count), (19_531, 19_531));
    assert!(2 * raced.work < alone.work, "{} {}", raced.work, alone.work);
    assert_eq!(certify(&ts, &raced), Ok(()));

    let kept = run(Order::Actions, &[Order::Actions]);
    assert_eq!((kept.order, kept.count), (Order::Actions, 19_531));
    let lost = kept.work - alone.work;
    assert!(0 < lost && 16 * lost <= alone.work, "{lost} {}", alone.work);

    let among = reach_among(&ts, guarded, &Order::all(&ts), None, &mut 0).expect("closed");
    assert_eq!((among.order, among.work), (Order::Rows, raced.work));
}
