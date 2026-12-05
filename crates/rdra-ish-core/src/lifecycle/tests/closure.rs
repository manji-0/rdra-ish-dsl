//! The closure check of a complete run (`ComponentRun::closure`, stage 1 of
//! docs/design/positive-verdicts.md): it passes on the runs BFS makes, and it finds a run
//! that lost a state, stores one twice, or passed a rule a stored state breaks.

use super::reduce::GATE;
use super::system_from;
use crate::lifecycle::{
    Bounds, Caps, Closure, ClosureClause, ClosureSkip, ComponentRun, Diag, StateDiag, States,
    Target, CLOSURE_MOVES, CLOSURE_STATES,
};

const ORDERS: &str = r#"
entity Order "注文" {
  id: Int @pk
  status: Enum(open, paid, shipped, void) @default(open)
  flagged: Bool @default(false)
}
usecase Place "注文"
usecase Pay "支払"
usecase Ship "出荷"
usecase Void "取消"
usecase Flag "印"
creates(Place, Order)
transitions(Pay, Order.status, open -> paid)
transitions(Ship, Order.status, paid -> shipped)
transitions(Void, Order.status, open -> void)
sets(Flag, Order.flagged == true)
"#;

/// A rule that holds, a rule that fails, and an `after` assertion that holds.
fn orders() -> String {
    format!(
        "{ORDERS}forbidden(Order, status == shipped, flagged == true)\n\
         forbidden(Order, status == void)\n\
         after(Ship).assert(Order.status == shipped)\n"
    )
}

/// The whole system of `src` at two instances, run to the end.
fn run_of(src: &str) -> ComponentRun {
    let run = system_from(src, Bounds::VERIFY).run(Caps::new(usize::MAX, 100_000));
    assert!(run.complete, "the run reaches every state");
    run
}

fn closure(run: &ComponentRun) -> Closure {
    run.closure(CLOSURE_STATES, CLOSURE_MOVES)
}

/// The clauses `closure` fails.
fn failed(run: &ComponentRun) -> Vec<ClosureClause> {
    match closure(run) {
        Closure::Faults(fs) => fs.iter().map(|f| f.clause).collect(),
        other => panic!("the closure check passed: {other:?}"),
    }
}

/// `run` with its stored states replaced by `keep` of them, in order.
fn restored(run: &mut ComponentRun, keep: impl IntoIterator<Item = usize>) {
    let mut states = States::new(run.states.width());
    for i in keep {
        states.push(&run.states.at(i));
    }
    run.states = states;
}

/// The closure of every complete run BFS makes passes, every move read once, the moves of a
/// rule's violation and of the steps that only stutter included; on a reduced cone it reads
/// the reduced step.
#[test]
fn the_closure_of_a_complete_run_holds() {
    let run = run_of(&orders());
    assert!(
        (run.diags.iter()).any(|d| matches!(&d.diag, StateDiag::ConstraintViolated { name, .. } if name == "Forbidden_Order_1")),
        "the run reports the rule it breaks"
    );
    assert_eq!(
        closure(&run),
        Closure::Checked {
            states: run.states.len(),
            moves: run.moves()
        }
    );
    for src in [
        include_str!("../../../../../samples/formal-verification/order.rdra"),
        include_str!("../../../../../samples/formal-verification/int_stock.rdra"),
        include_str!("../../../../../samples/formal-verification/event_order.rdra"),
        include_str!("../../../../../samples/formal-verification/after_assert_unmet.rdra"),
    ] {
        let run = run_of(src);
        assert_eq!(
            closure(&run),
            Closure::Checked {
                states: run.states.len(),
                moves: run.moves()
            }
        );
    }
    let ts = system_from(GATE, Bounds::VERIFY);
    let rule = Target::Invariant(0);
    let caps = Caps::new(usize::MAX, 200_000);
    let found = ts.explore_targets_reduced(&[rule], caps);
    let cone = &found.cone_of(rule).run.system;
    assert!(cone.reduction().is_some(), "the cone reduces the gate");
    let run = cone.clone().run(caps);
    assert_eq!(
        closure(&run),
        Closure::Checked {
            states: run.states.len(),
            moves: run.moves()
        }
    );
}

/// A run without one of its states fails the check: an initial one is not stored, and the
/// successor a dropped state was is not either.
#[test]
fn a_run_that_lost_a_state_fails_its_closure() {
    let mut run = run_of(&orders());
    let n = run.states.len();
    restored(&mut run, 1..n);
    assert_eq!(failed(&run), [ClosureClause::Initial]);
    let mut run = run_of(&orders());
    restored(&mut run, (0..n).filter(|&i| i != n / 2));
    assert_eq!(failed(&run), [ClosureClause::Successor]);
    let mut run = run_of(&orders());
    restored(&mut run, (0..n).chain([n / 2]));
    assert_eq!(failed(&run), [ClosureClause::Duplicate]);
}

/// A run that reports no violation of a rule a stored state breaks, or of an `after`
/// assertion a move from one breaks, fails the check.
#[test]
fn a_run_that_passed_a_broken_rule_fails_its_closure() {
    let unreported = |run: &mut ComponentRun, name: &str| {
        let before = run.diags.len();
        run.diags.retain(|d: &Diag| d.diag.name(&[]) != name);
        assert!(run.diags.len() < before, "the run reported {name}");
    };
    let mut run = run_of(&orders());
    unreported(&mut run, "Forbidden_Order_1");
    assert_eq!(failed(&run), [ClosureClause::Rule]);
    let mut run = run_of(include_str!(
        "../../../../../samples/formal-verification/after_assert_unmet.rdra"
    ));
    let name = run.system.after_asserts()[0].name.clone();
    unreported(&mut run, &name);
    assert_eq!(failed(&run), [ClosureClause::AfterAssert]);
}

/// The admission check skips a rule on a successor whose step changed no cell the rule reads
/// (#710); the closure check evaluates every rule on every stored state regardless. With the
/// planted read set that leaves out a rule's column (`rule_reads`), the step to `void` changes
/// only that column, so the run skips `Forbidden_Order_1` where it breaks and reports nothing,
/// and the closure check finds the broken rule. A `shadow` build panics at the skip first.
#[test]
fn a_rule_read_set_that_misses_a_cell_fails_the_closure() {
    use crate::lifecycle::explore::symmetry::witnesses::dropping;
    let reported = |run: &ComponentRun| {
        (run.diags.iter()).any(|d| matches!(&d.diag, StateDiag::ConstraintViolated { name, .. } if name == "Forbidden_Order_1"))
    };
    // At one instance: at two, a later Place re-reads the rule on a state that holds a void
    // order, and the run reports it there.
    let one = Bounds::uniform(std::num::NonZeroU8::MIN, 2);
    let run_one = || {
        let run = system_from(&orders(), one.clone()).run(Caps::new(usize::MAX, 100_000));
        assert!(run.complete, "the run reaches every state");
        run
    };
    assert!(reported(&run_one()));
    let planted = || dropping("rule_reads", run_one);
    if crate::SHADOW {
        let fault = std::panic::catch_unwind(|| drop(planted())).expect_err("the twin panics");
        let fault = (fault.downcast_ref::<String>()).expect("a formatted panic");
        assert!(
            fault.starts_with("shadow: Bfs::check_invariants(") && fault.contains("skipped rule"),
            "{fault}"
        );
        return;
    }
    let run = planted();
    assert!(
        !reported(&run),
        "the planted read set skips the rule where it breaks"
    );
    assert_eq!(failed(&run), [ClosureClause::Rule]);
}

/// A run a cap stopped is not checked, nor one past the check's own cap.
#[test]
fn a_stopped_or_large_run_is_not_checked() {
    let run = system_from(&orders(), Bounds::VERIFY).run(Caps::new(usize::MAX, 3));
    assert!(!run.complete);
    assert_eq!(closure(&run), Closure::Skipped(ClosureSkip::Incomplete));
    let run = run_of(&orders());
    let (states, moves) = (run.states.len(), run.moves());
    assert_eq!(
        run.closure(states - 1, CLOSURE_MOVES),
        Closure::Skipped(ClosureSkip::Cap { states, moves })
    );
    assert_eq!(
        run.closure(CLOSURE_STATES, moves - 1),
        Closure::Skipped(ClosureSkip::Cap { states, moves })
    );
}
