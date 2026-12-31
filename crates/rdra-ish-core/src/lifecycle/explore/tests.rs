//! The move generator against its definition.

use crate::lifecycle::expr::Env;
use crate::lifecycle::tests::model_from;
use std::num::NonZeroU8;

use crate::lifecycle::{Bounds, Caps, Scope, TransitionSystem};

use super::{Checks, ComponentRun, Edge, Threads};

/// Each state's parent: the move that first reached it, `None` for an initial state.
fn parents(run: &ComponentRun) -> Vec<Option<Edge>> {
    (0..run.states.len() as u32)
        .map(|at| run.parent(at))
        .collect()
}

pub(super) const SHOP: &str = r#"
entity Customer "Customer" {
  id: Int @pk
  status: Enum(active, closed) @default(active)
}
entity Order "Order" {
  id: Int @pk
  status: Enum(open, paid, shipped) @default(open)
  qty: Int @default(1)
}
entity Line "Line" { id: Int @pk }
relate(Order, Customer, N:1)
relate(Line, Order, N:1)
usecase Join "Join"
usecase Place "Place"
usecase AddLine "Add line"
usecase Pay "Pay"
usecase Ship "Ship"
usecase Close "Close"
usecase Drop "Drop"
condition Active "active"
holds(Active, Customer.status == active)
creates(Join, Customer)
creates(Place, Order)
applies_to(Active, Place)
creates(AddLine, Line)
updates(AddLine, Order)
sets(AddLine, Order.qty == 2)
transitions(Pay, Order.status, open -> paid)
transitions(Ship, Order.status, paid -> shipped)
transitions(Close, Customer.status, active -> closed)
deletes(Drop, Line)
"#;

/// The pattern cap stops only a run that gathers views (#251, #296): at a cap of one pattern
/// the run with views stops at `PatternCapReached`, and the run without views explores the
/// same graph as an uncapped run, gathers no pattern, and says so (`gathered_views`).
#[test]
fn the_pattern_cap_stops_only_a_run_that_gathers_views() {
    let ts = TransitionSystem::build(&model_from(SHOP), Bounds::VERIFY, &Scope::ALL).ts;
    let capped = Caps::new(1, usize::MAX);
    let with = ts.clone().run(capped);
    assert!(!with.complete);
    assert!(with.gathered_views());
    assert!(with.diags.iter().any(|d| matches!(
        d.diag,
        crate::lifecycle::StateDiag::PatternCapReached { cap: 1, .. }
    )));
    let without = ts.clone().run(capped.without_views());
    let whole = ts.clone().run(Caps::VERIFY);
    assert!(without.complete && whole.complete);
    assert!(!without.gathered_views());
    assert!(without.views.iter().all(|v| v.patterns.is_empty()));
    assert_eq!(without.states, whole.states);
    assert_eq!(without.edges(), whole.edges());
    assert_eq!(without.diags, whole.diags);
}

/// Tickets that move between desks alike, and a flag set again where it is set: a run has
/// self-loops (`Mark` on a marked ticket).
pub(super) const DESKS: &str = r#"
entity Desk "Desk" { id: Int @pk  open: Bool @default(true) }
entity Ticket "Ticket" {
  id: Int @pk
  status: Enum(open, closed) @default(open)
  flag: Bool @default(false)
}
relate(Ticket, Desk, N:1)
usecase Staff "Staff"
usecase Raise "Raise"
usecase Reassign "Reassign"
usecase Close "Close"
usecase Mark "Mark"
creates(Staff, Desk)
creates(Raise, Ticket)
relinks(Reassign, Ticket, Desk)
transitions(Close, Ticket.status, open -> closed)
sets(Mark, Ticket.flag == true)
"#;

/// Runs `f` with its runs' workers probing the run's table (`bfs::Probing::On`), which a
/// release build leaves off, when `on`.
fn probing<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let was = super::bfs::PROBING_IN_TEST.replace(on);
    let out = f();
    super::bfs::PROBING_IN_TEST.set(was);
    out
}

/// Whether a run on `threads` workers in the tests below probes: at 4 and 17, which probe,
/// and not at 7, so the build's own path runs with many workers too.
fn probes_at(threads: usize) -> bool {
    threads == 4 || threads == 17
}

/// A run with worker threads is the run on one thread: the same states, edges, and bindings in the
/// same order, the same parents, findings, and views. A run a cap stops is cut at the same
/// state.
#[test]
fn a_run_is_the_same_on_any_number_of_threads() {
    let bounds = Bounds::uniform(NonZeroU8::new(3).expect("3 instances"), 5);
    let ts = TransitionSystem::build(&model_from(SHOP), bounds, &Scope::ALL).ts;
    for (caps, complete) in [(Caps::VERIFY, true), (Caps::new(256, 5_000), false)] {
        let one = ts.clone().run_on(caps, Checks::All, Threads::Fixed(0));
        assert_eq!(one.complete, complete);
        // Enough states that the workers take most of them.
        assert!(one.states.len() >= 5_000, "{} states", one.states.len());
        // One worker, the counts that probe (4 and 17), and many workers on the build's
        // own path (7, which does not probe).
        for threads in [1usize, 2, 3, 4, 7, 17] {
            let many = probing(probes_at(threads), || {
                ts.clone()
                    .run_on(caps, Checks::All, Threads::Fixed(threads))
            });
            assert_eq!(many.states, one.states, "{threads} threads");
            assert_eq!(many.edges(), one.edges(), "{threads} threads");
            assert_eq!(many.bindings, one.bindings, "{threads} threads");
            assert_eq!(parents(&many), parents(&one), "{threads} threads");
            assert_eq!(many.complete, one.complete, "{threads} threads");
            assert_eq!(many.diags, one.diags, "{threads} threads");
            assert_eq!(many.kept, one.kept, "{threads} threads");
            assert_eq!(many.peak, one.peak, "{threads} threads");
            assert_eq!(many.layers, one.layers, "{threads} threads");
            for (a, b) in many.views.iter().zip(&one.views) {
                assert_eq!(a.patterns, b.patterns, "{threads} threads");
                assert_eq!(a.initial, b.initial, "{threads} threads");
                assert_eq!(a.changes, b.changes, "{threads} threads");
                assert_eq!(a.deletable, b.deletable, "{threads} threads");
                assert_eq!(a.touch, b.touch, "{threads} threads");
                assert_eq!(a.moves, b.moves, "{threads} threads");
                assert_eq!(a.truncated, b.truncated, "{threads} threads");
            }
        }
    }
}

/// A run charged to a pool stops at the memory limit at the same state on any number of
/// threads, short of the states the limit leaves room for, and names the limit.
#[test]
fn a_run_stops_at_the_memory_limit_at_the_same_state_on_any_number_of_threads() {
    use crate::lifecycle::StateDiag;
    use crate::memory::{MemoryPool, MemorySize};

    let bounds = Bounds::uniform(NonZeroU8::new(3).expect("3 instances"), 5);
    let ts = TransitionSystem::build(&model_from(SHOP), bounds, &Scope::ALL).ts;
    let limit = MemorySize::from_bytes(512 << 10).expect("not zero");
    let charged = || Caps::VERIFY.charged_to(MemoryPool::for_command(limit, "--memory"));
    let whole = ts
        .clone()
        .run_on(Caps::VERIFY, Checks::All, Threads::Fixed(0));
    let one = ts.clone().run_on(charged(), Checks::All, Threads::Fixed(0));
    assert!(!one.complete);
    assert!(
        one.states.len() > 100 && one.states.len() < whole.states.len(),
        "{} of {} states",
        one.states.len(),
        whole.states.len()
    );
    assert!(one.diags.iter().any(|d| matches!(
        d.diag,
        StateDiag::MemoryCapReached { limit: l, states, .. }
            if l == limit && states == one.states.len()
    )));
    for threads in [1, 3, 17] {
        let many = probing(probes_at(threads), || {
            ts.clone()
                .run_on(charged(), Checks::All, Threads::Fixed(threads))
        });
        assert_eq!(many.states, one.states, "{threads} threads");
        assert_eq!(many.diags, one.diags, "{threads} threads");
        assert_eq!(many.peak, one.peak, "{threads} threads");
    }
}

/// A run past its deadline stops before it holds a state and says so: `verify` bounds a
/// whole-model run by `--temporal-budget` this way, and a budget of 0 s stops it at once.
#[test]
fn a_run_past_its_deadline_stops_and_names_the_budget() {
    use crate::lifecycle::StateDiag;
    use std::time::{Duration, Instant};

    let ts = TransitionSystem::build(&model_from(SHOP), Bounds::VERIFY, &Scope::ALL).ts;
    let run = ts.clone().run(Caps::VERIFY.until(Instant::now()));
    assert!(!run.complete);
    assert!(run.states.is_empty(), "{} states", run.states.len());
    assert!(run
        .diags
        .iter()
        .any(|d| matches!(d.diag, StateDiag::TimeBudgetReached { states: 0 })));
    let whole = ts.run(Caps::VERIFY.until(Instant::now() + Duration::from_secs(3600)));
    assert!(whole.complete);
}

#[test]
fn default_pattern_cap_scales_with_the_instance_count_and_there_is_no_state_cap() {
    let at = |n| {
        let caps = Caps::for_instances(n);
        (caps.patterns, caps.states)
    };
    assert_eq!(at(1), (1 << 10, usize::MAX));
    assert_eq!(at(2), (1 << 18, usize::MAX));
    assert_eq!(at(3), (1 << 26, usize::MAX));
    assert_eq!(at(0), at(1), "no instances counts as one");
}

#[test]
fn default_caps_saturate_where_the_shift_leaves_usize() {
    let last_exact = (usize::BITS - 1 - 10) / 8 + 1;
    let caps = Caps::for_instances(last_exact);
    assert_eq!(caps.patterns, 1 << (10 + 8 * (last_exact - 1)));
    for n in [last_exact + 1, 100, 255, u32::MAX] {
        let caps = Caps::for_instances(n);
        assert_eq!(
            (caps.patterns, caps.states),
            (usize::MAX, usize::MAX),
            "n = {n}"
        );
    }
}

/// `store_bytes` is the store `Bfs::bytes_with_one_more` counts, modelled: on complete runs
/// of a thousand states and more it is never under `peak` and at most 12% over, and at the
/// state a run stops at it is the same within the same bounds. Most of the margin is the 4
/// bytes per state the model counts for the bindings and the layers, which these runs hold
/// far less of; since targets are packed (#719) that is 10.2% and 10.4% of the store here.
#[test]
fn store_bytes_models_the_store_a_run_counts() {
    use super::store::store_bytes;
    use crate::lifecycle::StateDiag;
    use crate::memory::{MemoryPool, MemorySize};

    let within = |model: u64, counted: u64, what: &str| {
        assert!(
            model >= counted && model * 100 <= counted * 112,
            "{what}: model {model} B against {counted} B counted"
        );
    };
    for instances in [2u8, 3] {
        let bounds = Bounds::uniform(NonZeroU8::new(instances).expect("instances"), 5);
        let ts = TransitionSystem::build(&model_from(SHOP), bounds, &Scope::ALL).ts;
        let whole = ts
            .clone()
            .run_on(Caps::VERIFY, Checks::All, Threads::Fixed(0));
        assert!(whole.complete && whole.states.len() >= 1000);
        let n = whole.states.len() as u64;
        within(
            store_bytes(n, whole.state_width(), whole.moves(), whole.shape()),
            whole.peak,
            &format!("{instances} instances, {n} states"),
        );

        let limit = MemorySize::from_bytes(whole.peak / 3).expect("not zero");
        let caps = Caps::VERIFY.charged_to(MemoryPool::for_command(limit, "--memory"));
        let stopped = ts.run_on(caps, Checks::All, Threads::Fixed(0));
        let held = stopped
            .diags
            .iter()
            .find_map(|d| match &d.diag {
                StateDiag::MemoryCapReached { held, .. } => Some(held.clone()),
                _ => None,
            })
            .expect("a run at a third of its peak stops at the limit");
        let states = stopped.states.len() as u64;
        assert!(states >= 1000, "{states} states");
        // The model counts a first-edge index for every state, as a complete run holds; a
        // stopped run holds one for the states it read only, so the model is over by at most
        // those of the states it did not read.
        let model = store_bytes(states + 1, held.width, held.edges, held.shape);
        let unread = 4 * (states + 1).next_power_of_two();
        assert!(
            model >= held.bytes,
            "model {model} B under {} B",
            held.bytes
        );
        within(
            model - unread.min(model - held.bytes),
            held.bytes,
            &format!("{instances} instances, stopped at {states} states"),
        );
        let need = held.bytes_for(held.bound.expect("a bound"));
        assert!(
            need >= held.bytes,
            "{need} B to finish, {} B held",
            held.bytes
        );
    }
}

#[test]
fn store_bytes_saturates_and_scales_the_edges_by_the_states_expanded() {
    use super::store::{store_bytes, Held, Shape};

    let graph = Shape {
        binding: 1,
        graph: true,
        block_bits: 64 * 20,
    };
    let checks = Shape {
        binding: 2,
        graph: false,
        block_bits: 0,
    };
    assert_eq!(store_bytes(u64::MAX, 16, u64::MAX, graph), u64::MAX);
    // A state's parent and first edge are 4 bytes each, 8 with `u64` edge numbers.
    let state = if cfg!(feature = "wide-edges") { 20 } else { 12 };
    // No edge: a binding id's room, and no packed target.
    assert_eq!(store_bytes(0, 0, 0, graph), state * 4 + 5 * 4 + 4);
    // Past `u32::MAX` edges they are 8 bytes each.
    assert_eq!(
        store_bytes(0, 0, 1 << 32, graph) - store_bytes(0, 0, (1 << 32) - 1, graph),
        match cfg!(feature = "wide-edges") {
            true => 0,
            false => 8 * 4,
        }
    );
    // 640 edges: ten blocks of 20-bit targets, 200 words, the ten blocks' ends, and the
    // block being filled as 64 4-byte targets.
    assert_eq!(
        store_bytes(0, 0, 640, graph),
        state * 4 + 5 * 4 + 1024 + 4 * 64 + 8 * 256 + 8 * 16
    );
    // Without an edge list a state is a source and a 2-byte id more, and an edge nothing.
    assert_eq!(store_bytes(0, 0, 1 << 30, checks), 10 * 4 + 5 * 4);
    // 10 states reached, 5 of them expanded: 4 edges per expanded state.
    let held = Held {
        bytes: 1000,
        width: 10,
        shape: graph,
        edges: 20,
        bound: None,
        layers: layers(&[1, 4, 5], 4),
    };
    assert_eq!(held.layers.expanded_states(), 5);
    assert_eq!(held.bytes_for(1024), store_bytes(1024, 10, 4096, graph));
    assert_eq!(held.bytes_per_state(9), 100);
}

/// States near `usize::MAX` bytes wide pass `u128` before the total passes `u64`, in the
/// product and in the sum after it; the total still saturates.
#[test]
fn store_bytes_saturates_at_the_widest_states() {
    use super::store::{store_bytes, Shape};

    let shape = Shape {
        binding: 4,
        graph: true,
        block_bits: 64 * 33,
    };
    // (2^64 + 11) * 2^64 passes u128.
    assert_eq!(store_bytes(u64::MAX, usize::MAX, 0, shape), u64::MAX);
    // (2^64 - 1) * 2^64 fits; adding 5 * 2^65 for `seen` does not.
    assert_eq!(
        store_bytes(u64::MAX, usize::MAX - 12, u64::MAX, shape),
        u64::MAX
    );
}

/// The layers of a run stopped while it expands the next-to-last layer of `new`, after
/// `expanded` of its states: every layer but the last is whole, and the last holds what that
/// layer has found so far.
fn layers(new: &[u64], expanded: u64) -> super::Layers {
    let mut layers = super::Layers::default();
    for _ in 0..new[0] {
        layers.admit(true);
    }
    let mut at = 0;
    for d in 0..new.len() - 1 {
        for i in 0..new[d] {
            layers.read(at);
            if i == 0 {
                for _ in 0..new[d + 1] {
                    layers.admit(false);
                }
            }
            at += 1;
        }
    }
    layers.expanded = expanded;
    layers
}

#[test]
fn a_run_counts_the_new_states_of_each_depth() {
    let ts = TransitionSystem::build(&model_from(SHOP), Bounds::VERIFY, &Scope::ALL).ts;
    let run = ts.run_on(Caps::VERIFY, Checks::All, Threads::Fixed(0));
    assert!(run.complete);
    let layers = &run.layers;
    assert_eq!(layers.states(), run.states.len() as u64);
    assert_eq!(
        layers.whole().len(),
        layers.new.len(),
        "a finished run has no layer filling"
    );
    // A state's depth is one past its parent's.
    let mut depth = vec![0usize; run.states.len()];
    for (i, parent) in parents(&run).iter().enumerate() {
        if let Some(edge) = parent {
            depth[i] = depth[edge.from as usize] + 1;
        }
    }
    let mut counted = vec![0u64; layers.new.len()];
    for d in depth {
        counted[d] += 1;
    }
    assert_eq!(counted, layers.new);
}

#[test]
fn the_estimate_mirrors_the_rising_layers_once_two_have_fallen() {
    use super::Estimate;

    // Still rising: no estimate.
    assert_eq!(
        layers(&[1, 3, 9, 4], 2).estimate(),
        Estimate::Rising {
            depth: 2,
            last: 9,
            before: 3
        }
    );
    // One layer past the peak is not enough.
    assert_eq!(
        layers(&[1, 3, 9, 6, 2], 2).estimate(),
        Estimate::Unsettled { peak: 2, depth: 3 }
    );
    // Two past it: the falling side holds what the rising side did, 1 + 4 on each side of 9,
    // one more than the 18 states reached.
    let falling = layers(&[1, 4, 9, 2, 1, 1], 1).estimate();
    assert_eq!(
        falling,
        Estimate::Falling {
            states: 19,
            peak: 2,
            depth: 4
        }
    );
    assert_eq!(falling.states_to_cover(), Some(23));
    // A fall that already holds more than the mirror says settles nothing.
    assert_eq!(
        layers(&[1, 9, 8, 7, 1], 1).estimate(),
        Estimate::Overrun { peak: 1, depth: 3 }
    );
    // A tie keeps the first of the largest layers as the peak: the mirror of 1 + 4 + 1 is
    // under the 13 states reached.
    assert_eq!(
        layers(&[1, 4, 4, 2, 1, 1], 0).estimate(),
        Estimate::Overrun { peak: 1, depth: 4 }
    );
}

/// A cone of `samples/patent-ops` at `Bounds::VERIFY` (the `PriorityClaim` view, reduced) as
/// `examples/lifecycle_measure.rs` printed it, stopped at nine tenths of its 22233 states:
/// the estimate comes out within a third of the count, and its states to cover over it.
#[test]
fn the_estimate_on_a_sample_cone_comes_within_a_third_of_its_states() {
    use super::Estimate;

    const PRIORITY_CLAIM: [u64; 31] = [
        1, 1, 3, 5, 7, 9, 12, 18, 19, 30, 50, 68, 109, 192, 327, 512, 748, 992, 1260, 1601, 1997,
        2347, 2505, 2552, 2372, 1913, 1368, 758, 336, 106, 15,
    ];
    let total: u64 = PRIORITY_CLAIM.iter().sum();
    assert_eq!(total, 22233);
    // Nine tenths in: depth 25 is whole and depth 26 has 359 of its 1368 states.
    let mut stopped = PRIORITY_CLAIM[..26].to_vec();
    stopped.push(359);
    let estimate = layers(&stopped, 502).estimate();
    let Estimate::Falling {
        states,
        peak,
        depth,
    } = estimate
    else {
        panic!("{estimate:?}");
    };
    assert_eq!((peak, depth), (23, 25));
    assert!(
        states * 3 <= total * 4 && states * 4 >= total * 3,
        "{states} of {total}"
    );
    assert!(estimate.states_to_cover().expect("an estimate") >= total);
    // Eight tenths in, one layer past the peak: no estimate yet.
    let mut stopped = PRIORITY_CLAIM[..25].to_vec();
    stopped.push(49);
    assert_eq!(
        layers(&stopped, 60).estimate(),
        Estimate::Unsettled {
            peak: 23,
            depth: 24
        }
    );
}

/// Rules SHOP breaks: a closed customer within two steps, and a shipped order with a line
/// beside a closed customer within six (Join, Place, AddLine, Pay, Ship, Close).
const BROKEN: &str = "forbidden(Customer, status == closed)\n\
    forbidden(Order, Customer, Order.status == shipped, Order.qty == 2, Customer.status == closed)\n";

/// A run told to stop once every check has failed stops right after the step that breaks
/// the last one: a prefix of the run to the end, with the same violations and traces, the
/// same on any number of threads.
#[test]
fn a_run_stops_once_every_check_has_failed() {
    use super::RunEnd;

    let bounds = Bounds::uniform(NonZeroU8::new(3).expect("3 instances"), 5);
    let src = format!("{SHOP}{BROKEN}");
    let ts = TransitionSystem::build(&model_from(&src), bounds, &Scope::ALL).ts;
    let whole = ts
        .clone()
        .run_on(Caps::VERIFY, Checks::All, Threads::Fixed(0));
    assert_eq!(whole.end(), RunEnd::Complete);
    let caps = Caps::VERIFY.until_all_violated();
    let stopped = ts.clone().run_on(caps, Checks::All, Threads::Fixed(0));
    assert_eq!(stopped.end(), RunEnd::ChecksFailed);
    assert!(!stopped.complete);
    let n = stopped.states.len();
    // Past two chunks of 128 states, so the runs on threads below hand chunks to workers.
    assert!(
        n >= 256 && n * 10 < whole.states.len(),
        "{n} of {} states",
        whole.states.len()
    );
    assert!(stopped.states.iter().eq(whole.states.iter().take(n)));
    // It keeps no edge list; its parents are the whole run's, as the source and binding of
    // the move that reached each state.
    assert!(!stopped.has_edges() && whole.has_edges());
    assert_eq!(parents(&stopped)[..], parents(&whole)[..n]);
    assert_eq!(stopped.diags.len(), 2);
    assert_eq!(stopped.diags, whole.diags);
    for threads in [1, 3, 17] {
        let many = ts
            .clone()
            .run_on(caps, Checks::All, Threads::Fixed(threads));
        assert_eq!(many.states, stopped.states, "{threads} threads");
        assert_eq!(parents(&many), parents(&stopped), "{threads} threads");
        assert_eq!(many.moves(), stopped.moves(), "{threads} threads");
        assert_eq!(many.diags, stopped.diags, "{threads} threads");
        assert_eq!(many.end(), RunEnd::ChecksFailed, "{threads} threads");
    }
}

/// A check that never fails keeps the run going to the end, and so does a system with no
/// check at all: neither stops early.
#[test]
fn a_run_with_a_check_that_holds_runs_to_the_end() {
    use super::RunEnd;

    // No order ever has no item: `qty` starts at 1 and is only ever set to 2.
    for rules in [
        "forbidden(Customer, status == closed)\nforbidden(Order, qty == 0)\n",
        "",
    ] {
        let src = format!("{SHOP}{rules}");
        let ts = TransitionSystem::build(&model_from(&src), Bounds::VERIFY, &Scope::ALL).ts;
        let whole = ts
            .clone()
            .run_on(Caps::VERIFY, Checks::All, Threads::Fixed(0));
        let run = ts.run_on(
            Caps::VERIFY.until_all_violated(),
            Checks::All,
            Threads::Fixed(0),
        );
        assert_eq!(run.end(), RunEnd::Complete, "{rules}");
        assert_eq!(run.states, whole.states, "{rules}");
        assert_eq!(run.diags, whole.diags, "{rules}");
    }
}

/// A run that evaluates some checks is the run that evaluates all of them, with the
/// violations of the others left out: the same states, edges, views, store, and end, and for
/// each check it evaluates the same violation and trace. A run that evaluates none reports
/// none.
#[test]
fn a_run_reports_the_checks_it_evaluates_and_nothing_else() {
    use std::collections::BTreeSet;

    use crate::lifecycle::StateDiag;

    let after = "after(Pay).assert(Order.qty == 2)\n";
    let src = format!("{SHOP}{BROKEN}{after}");
    let ts = TransitionSystem::build(&model_from(&src), Bounds::VERIFY, &Scope::ALL).ts;
    let all = ts
        .clone()
        .run_on(Caps::VERIFY, Checks::All, Threads::Fixed(0));
    let names: BTreeSet<String> = ts
        .invariants()
        .iter()
        .map(|i| i.name.clone())
        .chain(ts.after_asserts().iter().map(|a| a.name.clone()))
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
    let violation = |d: &StateDiag| match d {
        StateDiag::ConstraintViolated { name, .. }
        | StateDiag::AfterAssertViolated { name, .. } => Some(name.clone()),
        _ => None,
    };
    let reported: BTreeSet<String> = all
        .diags
        .iter()
        .filter_map(|d| violation(&d.diag))
        .collect();
    assert_eq!(reported, names, "every check fails on the whole run");
    let subsets = names
        .iter()
        .map(|n| BTreeSet::from([n.clone()]))
        .chain([BTreeSet::new(), names.clone()]);
    for named in subsets {
        let checks = Checks::Named(named.clone());
        for threads in [0, 2, 7] {
            let run = ts
                .clone()
                .run_on(Caps::VERIFY, checks.clone(), Threads::Fixed(threads));
            assert_eq!(run.checks(), &checks);
            assert_eq!(run.states, all.states, "{named:?}");
            assert_eq!(run.edges(), all.edges(), "{named:?}");
            assert_eq!(parents(&run), parents(&all), "{named:?}");
            assert_eq!(run.end(), all.end(), "{named:?}");
            assert_eq!(run.kept, all.kept, "{named:?}");
            let kept: Vec<_> = all
                .diags
                .iter()
                .filter(|d| violation(&d.diag).is_none_or(|n| named.contains(&n)))
                .cloned()
                .collect();
            assert_eq!(run.diags, kept, "{named:?}");
            assert_eq!(run.views.len(), all.views.len());
            for (v, w) in run.views.iter().zip(&all.views) {
                assert_eq!(v.patterns, w.patterns, "{named:?}");
                assert_eq!(v.initial, w.initial, "{named:?}");
                assert_eq!(v.changes, w.changes, "{named:?}");
                assert_eq!(v.deletable, w.deletable, "{named:?}");
                assert_eq!(v.moves, w.moves, "{named:?}");
                assert_eq!(v.via(), w.via(), "{named:?}");
            }
        }
    }
}

/// The early stop reads every check the system holds, so a run that stops early evaluates
/// them all: with fewer it would stop at another state.
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "evaluates every check")]
fn a_run_that_stops_once_every_check_fails_evaluates_every_check() {
    let src = format!("{SHOP}{BROKEN}");
    let ts = TransitionSystem::build(&model_from(&src), Bounds::STATES, &Scope::ALL).ts;
    ts.run_checking(Caps::VERIFY.until_all_violated(), Checks::none());
}

/// A reduced run's violation whose lifted last state does not violate its check becomes a
/// `LiftFault` of that check, an error, and never keeps the reduced message as a violation
/// (claim N16 of docs/theory/claims.md); one whose lifted state does violate is reported as
/// that state's violation.
#[test]
fn a_violation_that_does_not_lift_is_a_lift_fault() {
    use crate::lifecycle::{Severity, StateDiag};

    let after = "after(Pay).assert(Order.qty == 2)\n";
    let src = format!("{SHOP}{BROKEN}{after}");
    let ts = TransitionSystem::build(&model_from(&src), Bounds::VERIFY, &Scope::ALL).ts;
    let run = ts.run_on(Caps::VERIFY, Checks::All, Threads::Fixed(0));
    let violations: Vec<&StateDiag> = (run.diags.iter())
        .map(|d| &d.diag)
        .filter(|d| {
            matches!(
                d,
                StateDiag::ConstraintViolated { .. } | StateDiag::AfterAssertViolated { .. }
            )
        })
        .collect();
    assert!(
        violations
            .iter()
            .any(|d| matches!(d, StateDiag::AfterAssertViolated { .. })),
        "an assert fails"
    );
    for reduced in violations {
        assert_eq!(&super::lifted(Some(reduced.clone()), reduced), reduced);
        let fault = super::lifted(None, reduced);
        assert_eq!(
            fault.name(&[]),
            format!("LiftFault_{}", reduced.name(&[])),
            "{fault}"
        );
        assert_eq!(fault.sites(), reduced.sites());
        assert_eq!(fault.severity(), Severity::Error);
        assert!(
            fault.trace().is_none(),
            "a fault prints no trace as a counterexample"
        );
        assert!(fault.to_string().starts_with("tool error:"), "{fault}");
    }
}

/// A path that does not replay through the step relation is a fault, never a panic and never
/// a counterexample (claim N16): a step to a state its action does not reach fails at that state,
/// and a violation whose stored path fails to replay becomes the `LiftFault` of its check.
#[test]
fn a_path_that_does_not_replay_is_a_fault() {
    use crate::lifecycle::{LassoFault, ReplayError, StateDiag};

    let ts = TransitionSystem::build(&model_from(SHOP), Bounds::VERIFY, &Scope::ALL).ts;
    let start = ts
        .initial_states()
        .into_iter()
        .next()
        .expect("an initial state");
    let m = ts.moves(&start).next().expect("a first move");
    // The move's action and rows, landing on the state it left.
    let wrong = vec![(m.act, m.params.clone(), start.clone())];
    assert!(matches!(
        super::graph::replays(&ts, &start, &wrong),
        Err(ReplayError::NoMove { state: 2, .. })
    ));
    let right = vec![(m.act, m.params.clone(), m.next.clone())];
    assert_eq!(super::graph::replays(&ts, &start, &right), Ok(()));

    let run = ts.run_on(Caps::VERIFY, Checks::All, Threads::Fixed(0));
    let found = (run.diags.iter())
        .map(|d| &d.diag)
        .find(|d| matches!(d, StateDiag::ConstraintViolated { .. }));
    if let Some(found) = found {
        let fault = super::faulted(found, LassoFault::Replay(ReplayError::NotInitial));
        assert_eq!(fault.name(&[]), format!("LiftFault_{}", found.name(&[])));
        assert!(fault.trace().is_none());
    }
}

/// The panic message of `f`, which must panic.
fn panic_of(f: impl FnOnce()) -> String {
    let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).expect_err("a panic");
    (e.downcast_ref::<String>().cloned())
        .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default()
}

/// The state table is held to the rows it indexes (claim N2): every growth, in every build,
/// must hold as many indices as before, with the same sum (`table::check_grown`), and a debug or `shadow` build finds
/// each stored state at its own index once a run ends (`Seen::check_rows`). With nothing
/// planted a run passes. A growth that loses a row stops the run at that growth, as a tool
/// error in a release build (a debug or `shadow` build panics with `shadow:` first), and a
/// look-up that once misses a row the table holds, so that the run stores that state twice,
/// panics in `check_rows` (a `shadow` build's `Twin::Seen` sees it at the look-up). Both on hashbrown's table, a release build's, and on the shared
/// one a run whose workers probe keeps.
#[test]
fn a_lost_or_missed_row_of_the_state_table_stops_the_run() {
    use super::arena::planted::missing_once;
    use crate::lifecycle::planted::dropping;
    let ts = TransitionSystem::build(&model_from(SHOP), Bounds::VERIFY, &Scope::ALL).ts;
    for probes in [false, true] {
        let threads = Threads::Fixed(if probes { 4 } else { 0 });
        let run = || {
            probing(probes, || {
                ts.clone().run_on(Caps::VERIFY, Checks::All, threads)
            })
        };
        let n = run().states.len();
        assert!(n > 100, "{n} states, enough to grow the table");
        let lost = panic_of(|| drop(dropping("table_growth", run)));
        assert!(
            lost.contains("grown to room for 7 states holds 2 of the 3 it held before"),
            "probes {probes}: {lost}"
        );
        let checked = cfg!(debug_assertions) || crate::SHADOW;
        let first = if checked { "shadow: " } else { "tool error: " };
        assert!(lost.starts_with(first), "{lost}");
        if !checked {
            continue;
        }
        // A `shadow` build's twin of the table sees the miss at the look-up itself.
        let missed = panic_of(|| drop(missing_once(run)));
        let caught = match crate::SHADOW {
            true => missed.starts_with("shadow: Seen::find(") && missed.contains("table None"),
            false => {
                missed.starts_with("shadow: Seen::check_rows: ")
                    && (missed.contains("the run stored it twice")
                        || (probes && missed.contains("state 0 of")))
            }
        };
        assert!(caught, "probes {probes}: {missed}");
    }
}

/// Columns that a sum, a copy and a range pin to the ones the caller picks.
const PINNED: &str = r#"
entity Shelf "S" { id: Int @pk  room: Int @default(3)  used: Int @default(0) }
entity Box "B" {
  id: Int @pk
  net: Int
  tare: Int
  gross: Int
  shown: Int
  left: Int
}
relate(Box, Shelf, N:1)
usecase Fit "fit"
usecase Fill "fill"
creates(Fit, Shelf)
creates(Fill, Box)
updates(Fill, Shelf)
chooses(Fill, Box.net)
chooses(Fill, Box.tare)
sets(Fill, Box.gross == Box.net + Box.tare)
sets(Fill, Box.shown == Box.gross)
sets(Fill, Box.left == Shelf.room - Box.gross)
sets(Fill, Shelf.used == Shelf.used + Box.net)
forbidden(Box, Box.shown < Box.net)
forbidden(Box, Box.left > Box.tare)
forbidden(Shelf, used > 4)
"#;

/// `Successor::fork` reads a guard as soon as the columns it reads are written. The steps are
/// those of the definition, in its order: every combination of the values the effects choose
/// from, less those of which a post-state guard does not hold.
#[test]
fn a_step_is_every_combination_its_guards_admit() {
    let build = |src: &str| {
        TransitionSystem::build(
            &model_from(src),
            Bounds::uniform(NonZeroU8::new(2).unwrap(), 4),
            &Scope::ALL,
        )
        .ts
    };
    let corpus = [
        "classes_copied_column",
        "classes_guarded_choice",
        "safety_column_sums",
    ];
    // Without the copied column, which `classes_copied_column` has: every combination of the five
    // columns is a million, and of the other four 65,536.
    let few = PINNED
        .replace("  shown: Int\n", "")
        .replace("sets(Fill, Box.shown == Box.gross)\n", "")
        .replace("forbidden(Box, Box.shown < Box.net)\n", "");
    assert!(!few.contains("shown"));
    let mut systems = vec![build(&few)];
    systems.extend(corpus.map(crate::lifecycle::tests::corpus_case));
    let mut dropped = 0;
    for ts in &systems {
        let mut states = ts.initial_states();
        states.truncate(4);
        for _ in 0..2 {
            let more: Vec<_> = (states.iter())
                .flat_map(|s| ts.moves(s).map(|m| m.next).step_by(7).take(6))
                .collect();
            states.extend(more);
        }
        for s in &states {
            let mut want = Vec::new();
            for (act, action) in ts.action_ids().zip(ts.actions()) {
                for params in ts.bindings(action, s) {
                    if !ts.pre_guards_hold(action, s, &params) {
                        continue;
                    }
                    for next in ts.successors(act, &params, s) {
                        let admitted =
                            (action.guards.iter())
                                .filter(|g| g.reads_successor())
                                .all(|g| {
                                    let mut env = Env {
                                        next: Some(&next),
                                        ..Env::new(&params)
                                    };
                                    ts.eval(&g.pred, s, &mut env)
                                });
                        match admitted {
                            true => want.push((act, next)),
                            false => dropped += 1,
                        }
                    }
                }
            }
            let got: Vec<_> = ts.moves(s).map(|m| (m.act, m.next)).collect();
            assert_eq!(got, want);
        }
    }
    assert!(dropped > 1_000, "{dropped} combinations dropped");
}

/// A step costs its free columns' values, not the product with the columns pinned to them: at
/// 255 the step below has 256 values of `net` and 256^5 combinations.
#[test]
fn a_pinned_column_does_not_multiply_a_step() {
    let src = PINNED.replace("chooses(Fill, Box.tare)", "sets(Fill, Box.tare == 1)");
    let src = src.replace("@default(3)", "@default(200)");
    let ts = TransitionSystem::build(
        &model_from(&src),
        Bounds::uniform(NonZeroU8::MIN, 255),
        &Scope::ALL,
    )
    .ts;
    let s = ts.initial_states().remove(0);
    let fitted = ts.moves(&s).next().expect("Fit runs").next;
    let fills = ts.moves(&fitted).count();
    assert_eq!(fills, 200, "net + 1 is at most the room of 200");
}

/// What keeps a step from running is found without the product of its columns: at 255 the step
/// below has 256^4 combinations, and its one sum never fits.
#[test]
fn a_step_that_never_runs_does_not_list_its_combinations() {
    let src = r#"
entity Big "Big" {
  id: Int @pk
  a: Int
  b: Int
  c: Int
  high: Int @default(200)
  total: Int
}
usecase Fill "Fill"
creates(Fill, Big)
chooses(Fill, Big.a)
chooses(Fill, Big.b)
chooses(Fill, Big.c)
sets(Fill, Big.total == Big.high + Big.high)
"#;
    let ts = TransitionSystem::build(
        &model_from(src),
        Bounds::uniform(NonZeroU8::MIN, 255),
        &Scope::ALL,
    )
    .ts;
    let s = ts.initial_states().remove(0);
    let super::Scan::NeverHeld(never) = ts.scan_guards(crate::lifecycle::ActId(0), [s], None)
    else {
        panic!("a sum of 400 never fits");
    };
    assert_eq!(never.len(), 1);
}

/// The build at 255, which the proof makes, does not list the 256^3 successors of a step whose
/// caller picks three columns. The same system at the run's bounds is held to the reference.
#[test]
fn the_probe_leaves_out_a_step_of_too_many_successors() {
    let picked = crate::lifecycle::tests::corpus_case("z3_three_free_columns");
    assert_eq!(picked.actions()[0].choices(), Some(216));
    let path = crate::lifecycle::tests::repo_root()
        .join("crates/rdra-ish-cli/tests/engine_corpus/z3_three_free_columns.rdra");
    let model = crate::load_project(&[path], None).unwrap().model;
    let ts = TransitionSystem::build(&model, Bounds::uniform(NonZeroU8::MIN, 255), &Scope::ALL).ts;
    assert_eq!(ts.actions()[0].choices(), Some(1 << 24));
    assert!(ts.reference().is_some());
    assert!(ts.probe_faults().is_empty());
}
