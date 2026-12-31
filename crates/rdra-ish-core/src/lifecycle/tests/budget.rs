//! A time budget (`Caps::until`) on the runs `check` and `states` make: a cone that passes it
//! leaves what it reads undecided, as a cone stopped at a cap does. The language server runs
//! `check` in the background under such a budget (#214).

use std::time::{Duration, Instant};

use super::cone::load;
use super::*;
use crate::lifecycle::symbolic::COUNT_AFTER;
use crate::lifecycle::{derive_states_checked, CheckOutcome, Rows, UndecidedWhy};

const UNMET: &str = "samples/formal-verification/can_reach_unmet.rdra";

/// A budget already spent stops every cone at its first state: each state of a state model,
/// each use case, and each `can_reach` is undecided, and nothing is reported as decided.
#[test]
fn a_spent_budget_leaves_every_finding_undecided() {
    let model = load(UNMET);
    let caps = Caps::for_instances(1).until(Instant::now());
    let report = super::super::derive_states(&model, &Scope::ALL, caps);
    assert!(!report.undecided.is_empty());
    assert!(
        report
            .undecided
            .iter()
            .all(|u| u.why == UndecidedWhy::TimeBudget),
        "{:?}",
        report.undecided
    );
    assert!(
        !report.diags.iter().any(|d| matches!(
            d.diag,
            StateDiag::NeverRuns { .. } | StateDiag::NoWitness { .. } | StateDiag::Deadlock { .. }
        )),
        "{:?}",
        report.diags
    );

    let ts = TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL).ts;
    let run = ts.explore_targets(&ts.reach_targets(), caps);
    assert!(run.verdicts().is_empty(), "{:?}", run.verdicts());
    assert!(run
        .undecided()
        .iter()
        .all(|u| u.why == UndecidedWhy::TimeBudget));
}

/// Each invariant gets one outcome: `ok` on a complete cone, `violated` with a
/// counterexample, and `not decided` on a cone the budget stopped.
#[test]
fn each_rule_has_an_outcome() {
    let model = model_from(
        r#"
entity Order "注文" {
  id: Int @pk
  status: Enum(draft, paid) @default(draft)
  paid_at: Enum(none, set) @default(none)
}
usecase Pay "支払う"
transitions(Pay, Order.status, draft -> paid)
invariant(Order).when(status == paid).then(paid_at == set).label("支払済には支払日時")
invariant(Order).when(status == draft).then(paid_at == none).label("下書きに支払日時はない")
"#,
    );
    let outcomes = |caps: Caps| -> Vec<CheckOutcome> {
        derive_states_checked(&model, &Scope::ALL, Bounds::STATES, caps, Rows::Listed)
            .checks
            .iter()
            .map(|c| c.outcome)
            .collect()
    };
    let roomy = Caps::for_instances(1).until(Instant::now() + Duration::from_secs(3600));
    assert_eq!(
        outcomes(roomy),
        [CheckOutcome::Violated, CheckOutcome::Holds]
    );
    let spent = Caps::for_instances(1).until(Instant::now());
    assert_eq!(
        outcomes(spent),
        [CheckOutcome::Undecided, CheckOutcome::Undecided]
    );
}

/// Two rows of `k` Bool columns, each set and cleared alone: `1 + 2^k + 2^2k` states.
fn switches(k: usize) -> TransitionSystem {
    let mut src = String::from("entity Panel \"パネル\" {\n  id: Int @pk\n");
    for i in 0..k {
        src += &format!("  b{i}: Bool @default(false)\n");
    }
    src += "}\nusecase Place \"設置\"\ncreates(Place, Panel)\n";
    for i in 0..k {
        src += &format!(
            "usecase On{i} \"入{i}\"\nusecase Off{i} \"切{i}\"\n\
             updates(On{i}, Panel)\nupdates(Off{i}, Panel)\n\
             sets(On{i}, Panel.b{i} == true)\nsets(Off{i}, Panel.b{i} == false)\n"
        );
    }
    system_from(&src, Bounds::VERIFY)
}

/// A system the engine's cost guard stopped runs up to the states explicit BFS can finish, and
/// stops soon after `COUNT_AFTER` of them where the engine counts more.
#[test]
fn a_capped_run_stops_early_where_it_cannot_end() {
    let ran = |k| {
        let ts = switches(k);
        let run = |c| ts.clone().run(c);
        let got = ts.run_capped(Caps::new(usize::MAX, usize::MAX), run);
        assert_eq!(got.run.complete, !got.past, "{k}");
        (got.run.states.len(), got.caps.states, got.past)
    };
    let (states, _, past) = ran(6);
    assert_eq!((states, past), (1 + (1 << 6) + (1 << 12), false));
    let (states, cap, past) = ran(16);
    assert!(past);
    assert!((COUNT_AFTER..cap).contains(&states), "{states} {cap}");
}
