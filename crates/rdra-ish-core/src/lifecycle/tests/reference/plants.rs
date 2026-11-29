//! Builder faults planted for the semantic reference to catch (`refcheck.rs`), one per clause:
//! the probe of every build (C28 (c)) catches one within two steps of an initial state and
//! passes one past them; `verify --certify`'s comparison (C28 (b)) and the check of every
//! printed trace and lasso (C20) catch that one. Each plant is undone when its closure returns
//! (`dropping`).

use std::num::NonZeroU8;
use std::panic::{catch_unwind, AssertUnwindSafe};

use super::{try_model, Bounds, Scope, TransitionSystem};
use crate::lifecycle::explore::symmetry::witnesses::dropping;
use crate::lifecycle::{
    Caps, Certified, Fairness, LassoFault, PropertyVerdict, ReplayError, StateDiag, CERTIFY_STATES,
};

/// A ticket opens, is approved, and closes only when flagged, which no use case does: the
/// reference never closes it. `Close` first runs at depth 3, past the probe.
const DEEP: &str = "entity Ticket \"ticket\" {\n  id: Int @pk\n  status: Enum(open, approved, closed)\n  flag: Bool @default(false)\n}\n\
usecase Open \"open\"\ncreates(Open, Ticket)\n\
usecase Approve \"approve\"\nupdates(Approve, Ticket)\ntransitions(Approve, Ticket.status, open -> approved)\n\
usecase Close \"close\"\nupdates(Close, Ticket)\ntransitions(Close, Ticket.status, approved -> closed)\n\
usecase Reopen \"reopen\"\nupdates(Reopen, Ticket)\ntransitions(Reopen, Ticket.status, closed -> approved)\n\
condition Flagged \"flagged\"\nholds(Flagged, Ticket.flag == true)\napplies_to(Flagged, Close)\n\
forbidden(Ticket, status == closed)\n\
property Reopens leads_to(Ticket.status == approved, Ticket.status == open).fair(Close, Reopen)\n";

/// As `DEEP` without `Approve`: `Close` runs from depth 1, within the probe.
const SHALLOW: &str = "entity Ticket \"ticket\" {\n  id: Int @pk\n  status: Enum(open, closed)\n  flag: Bool @default(false)\n}\n\
usecase Open \"open\"\ncreates(Open, Ticket)\n\
usecase Close \"close\"\nupdates(Close, Ticket)\ntransitions(Close, Ticket.status, open -> closed)\n\
condition Flagged \"flagged\"\nholds(Flagged, Ticket.flag == true)\napplies_to(Flagged, Close)\n\
forbidden(Ticket, status == closed)\n";

/// A pre-existing desk, free until taken, which its rule forbids.
const DESK: &str = "entity Desk \"desk\" {\n  id: Int @pk\n  state: Enum(free, taken)\n}\n\
usecase Take \"take\"\nupdates(Take, Desk)\ntransitions(Take, Desk.state, free -> taken)\n\
forbidden(Desk, state == taken)\n";

/// As `DEEP`, but `Close` takes a closed ticket back to approved: a lasso through it can take
/// it on its back edge alone.
const LOOP: &str = "entity Ticket \"ticket\" {\n  id: Int @pk\n  status: Enum(open, approved, closed)\n  flag: Bool @default(false)\n}\n\
usecase Open \"open\"\ncreates(Open, Ticket)\n\
usecase Approve \"approve\"\nupdates(Approve, Ticket)\ntransitions(Approve, Ticket.status, open -> approved)\n\
usecase Finish \"finish\"\nupdates(Finish, Ticket)\ntransitions(Finish, Ticket.status, approved -> closed)\n\
usecase Close \"close\"\nupdates(Close, Ticket)\ntransitions(Close, Ticket.status, closed -> approved)\n\
condition Flagged \"flagged\"\nholds(Flagged, Ticket.flag == true)\napplies_to(Flagged, Close)\n\
property Settles leads_to(Ticket.status == approved, Ticket.status == open).fair(Finish, Close)\n";

fn one() -> Bounds {
    Bounds::uniform(NonZeroU8::new(1).unwrap(), 2)
}

fn build(src: &str) -> TransitionSystem {
    build_at(src, one())
}

fn build_at(src: &str, bounds: Bounds) -> TransitionSystem {
    let model = try_model(src).expect("the model builds");
    let built = TransitionSystem::build(&model, bounds, &Scope::ALL);
    assert!(built.ts.reference().is_some(), "the model is in the subset");
    built.ts
}

/// The probe's panic on building `src` with `plant`, as text.
fn probe_panic(src: &str, plant: &str) -> String {
    let model = try_model(src).expect("the model builds");
    let found = dropping(plant, || {
        catch_unwind(AssertUnwindSafe(|| {
            TransitionSystem::build(&model, one(), &Scope::ALL)
        }))
    });
    let payload = found
        .err()
        .unwrap_or_else(|| panic!("{plant}: the probe passed"));
    match payload.downcast::<String>() {
        Ok(s) => *s,
        Err(p) => p
            .downcast::<&str>()
            .map_or_else(|_| String::new(), |s| s.to_string()),
    }
}

/// The differences `certify_all` finds on each system it compares.
fn differences(ts: &TransitionSystem) -> Vec<(String, Vec<String>)> {
    (ts.certify_all(CERTIFY_STATES).into_iter())
        .filter_map(|(what, c)| match c {
            Certified::Differs(ws) => Some((what, ws)),
            _ => None,
        })
        .collect()
}

/// The C20 faults of the run's violations of the whole system.
fn trace_faults(ts: &TransitionSystem) -> Vec<String> {
    let run = ts.clone().run(Caps::new(usize::MAX, CERTIFY_STATES));
    reference_faults(&run.diags)
}

/// The C20 faults among `diags`.
fn reference_faults(diags: &[crate::lifecycle::Diag]) -> Vec<String> {
    (diags.iter())
        .filter_map(|d| match &d.diag {
            StateDiag::TraceFault {
                fault: LassoFault::Replay(ReplayError::Reference(why)),
                ..
            }
            | StateDiag::LiftFault {
                fault: LassoFault::Replay(ReplayError::Reference(why)),
                ..
            } => Some(why.clone()),
            _ => None,
        })
        .collect()
}

/// Unplanted, every model passes the probe, `certify` on every system, and C20.
#[test]
fn the_unplanted_models_agree_with_the_reference() {
    for src in [DEEP, SHALLOW, DESK] {
        let ts = build(src);
        assert_eq!(differences(&ts), Vec::new());
        let compared = (ts.certify_all(CERTIFY_STATES).iter())
            .filter(|(_, c)| matches!(c, Certified::Compared { .. }))
            .count();
        assert!(compared >= 2, "the whole system and a cone are compared");
        assert_eq!(trace_faults(&ts), Vec::<String>::new());
    }
    let ts = build(DEEP);
    let run = ts.clone().run(Caps::new(usize::MAX, CERTIFY_STATES));
    let verdict = run
        .decide_liveness(0, Fairness::Plain)
        .expect("no lasso fault");
    assert!(matches!(verdict, PropertyVerdict::Violated(_)));
}

/// The probe's initial-state clause: a pre-existing row's base value changed.
#[test]
fn the_probe_catches_a_planted_initial_value() {
    let why = probe_panic(DESK, "semref_initial");
    assert!(why.starts_with("shadow: refcheck::probe_faults"), "{why}");
    assert!(why.contains("initial states"), "{why}");
}

/// The probe's step clause: a guard dropped on a step from a successor of the initial state.
#[test]
fn the_probe_catches_a_guard_dropped_within_two_steps() {
    let why = probe_panic(SHALLOW, "semref_guard");
    assert!(
        why.contains("steps from Ticket#1{present, status=open"),
        "{why}"
    );
    assert!(why.contains("-Close->"), "{why}");
}

/// A guard dropped on a step at depth 3 passes the probe, which is no certificate. `certify`
/// finds it on the whole system and on the cone of the rule, and C20 on the violation's trace
/// and on the liveness lasso.
#[test]
fn a_guard_dropped_past_two_steps_passes_the_probe_and_fails_certify_and_c20() {
    dropping("semref_guard", || {
        let ts = build(DEEP);
        let found = differences(&ts);
        let names: Vec<&str> = found.iter().map(|(w, _)| w.as_str()).collect();
        assert!(names.contains(&"the whole system"), "{found:?}");
        assert!(
            names.contains(&"the cone of Forbidden_Ticket_0"),
            "{found:?}"
        );
        let whole = &found[0].1;
        assert!(whole.iter().any(|w| w.starts_with("states:")), "{whole:?}");
        assert!(whole.iter().any(|w| w.starts_with("edges:")), "{whole:?}");
        assert!(
            (whole.iter()).any(|w| w.starts_with("the trace of Forbidden_Ticket_0 fails")),
            "{whole:?}"
        );
        let traces = trace_faults(&ts);
        assert_eq!(traces.len(), 1, "{traces:?}");
        assert!(
            traces[0].contains("step 3: the reference takes no step Close"),
            "{traces:?}"
        );
        let run = ts.clone().run(Caps::new(usize::MAX, CERTIFY_STATES));
        match run.decide_liveness(0, Fairness::Plain) {
            Err(LassoFault::Replay(ReplayError::Reference(why))) => {
                assert!(why.contains("the reference takes no step Close"), "{why}");
            }
            other => panic!("the lasso through Close is not held to the reference: {other:?}"),
        }
    });
}

/// The rule clause: every invariant negated. The probe reads no rule and passes; C20 finds
/// the violation's last state one the reference's rule holds on, so `certify` finds the
/// trace a fault.
#[test]
fn a_negated_rule_passes_the_probe_and_fails_certify_and_c20() {
    dropping("semref_rule", || {
        let ts = build(DEEP);
        let found = differences(&ts);
        assert!(
            found.iter().any(|(w, ws)| w == "the whole system"
                && ws
                    .iter()
                    .any(|x| x.starts_with("the trace of Forbidden_Ticket_0"))),
            "{found:?}"
        );
        let traces = trace_faults(&ts);
        assert_eq!(traces.len(), 1, "{traces:?}");
        assert!(
            traces[0].contains("Forbidden_Ticket_0: the reference's rule holds"),
            "{traces:?}"
        );
    });
}

/// The violated-set clause: every invariant made `true`, so the system breaks no rule where
/// the reference breaks the desk's.
#[test]
fn a_rule_made_true_passes_the_probe_and_fails_certify_on_the_violated_set() {
    dropping("semref_rule_true", || {
        let ts = build(DESK);
        let found = differences(&ts);
        assert!(
            (found.iter()).any(|(w, ws)| w == "the whole system"
                && ws
                    .iter()
                    .any(|x| x.starts_with("violated: the system's {}"))),
            "{found:?}"
        );
    });
}

/// The rule-name clause: every invariant renamed. `certify` finds the names apart, and C20 a
/// violation of a rule the reference does not have.
#[test]
fn a_renamed_rule_passes_the_probe_and_fails_certify_on_the_rule_names() {
    dropping("semref_rule_name", || {
        let ts = build(DESK);
        let found = differences(&ts);
        assert!(
            (found.iter()).any(
                |(w, ws)| w == "the whole system" && ws.iter().any(|x| x.starts_with("rules:"))
            ),
            "{found:?}"
        );
        let traces = trace_faults(&ts);
        assert_eq!(
            traces,
            ["Forbidden_Desk_0_planted: the reference has no rule of that name"]
        );
    });
}

/// C20 on a lasso's back edge (`replay_lasso`): its prefix is a run of the reference, and
/// the step back is one only the planted system takes.
#[test]
fn a_lasso_whose_back_edge_the_reference_does_not_take_is_a_fault() {
    let ts = build(LOOP);
    let run = ts.clone().run(Caps::new(usize::MAX, CERTIFY_STATES));
    let verdict = run
        .decide_liveness(0, Fairness::Plain)
        .expect("no lasso fault");
    assert!(
        matches!(verdict, PropertyVerdict::Violated(_)),
        "{verdict:?}"
    );
    dropping("semref_guard", || {
        let ts = build(LOOP);
        let run = ts.clone().run(Caps::new(usize::MAX, CERTIFY_STATES));
        match run.decide_liveness(0, Fairness::Plain) {
            Err(LassoFault::Replay(ReplayError::Reference(why))) => {
                assert!(why.starts_with("the back edge to state "), "{why}");
                assert!(why.contains("the reference takes no step Close"), "{why}");
            }
            other => panic!("the lasso's back edge is not held to the reference: {other:?}"),
        }
    });
}

/// C20 up to instance symmetry (`run_orbits`): the lifted trace of the violation the planted
/// step reaches is a fault, and the unplanted run's is not.
#[test]
fn a_trace_up_to_symmetry_is_held_to_the_reference() {
    let two = Bounds::uniform(NonZeroU8::new(2).unwrap(), 2);
    let ts = build_at(DEEP, two.clone());
    let run = ts.clone().run_orbits(Caps::new(usize::MAX, CERTIFY_STATES));
    assert_eq!(reference_faults(run.diags()), Vec::<String>::new());
    dropping("semref_guard", || {
        let ts = build_at(DEEP, two);
        let run = ts.clone().run_orbits(Caps::new(usize::MAX, CERTIFY_STATES));
        let faults = reference_faults(run.diags());
        assert_eq!(faults.len(), 1, "{faults:?}");
        assert!(
            faults[0].contains("the reference takes no step Close"),
            "{faults:?}"
        );
    });
}

/// Two generated rule names that coincide (`Check_Cart_Line_qty_0` of `Cart.Line_qty` and of
/// `Cart_Line.qty`) are renamed apart by the build, which the reference does not restate: it
/// refuses the model, so no check of it reads a rule by a name the system does not have.
#[test]
fn rule_names_the_build_renames_apart_are_outside_the_subset() {
    let src = "entity Cart \"cart\" { id: Int @pk  Line_qty: Int @default(\"1\") @check(Line_qty >= 1) }\n\
entity Cart_Line \"line\" { id: Int @pk  qty: Int @default(\"1\") @check(qty >= 1) }\n\
usecase AddCart \"add\"\nusecase AddLine \"add\"\nusecase ClearQty \"clear\"\n\
creates(AddCart, Cart)\ncreates(AddLine, Cart_Line)\nsets(ClearQty, Cart_Line.qty == 0)\n";
    let model = try_model(src).expect("the model builds");
    let ts = TransitionSystem::build(&model, one(), &Scope::ALL).ts;
    assert!(ts.reference().is_none());
    assert_eq!(
        ts.unreferenced(&model, &Scope::ALL).as_deref(),
        Some("outside the subset: a rule name another rule or a property takes")
    );
    let run = ts.clone().run(Caps::new(usize::MAX, CERTIFY_STATES));
    let violated: Vec<&str> = (run.diags.iter())
        .filter_map(|d| match &d.diag {
            StateDiag::ConstraintViolated { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(violated, ["Check_Cart_Line_qty_0_2"]);
}
