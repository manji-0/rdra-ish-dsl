//! The patterns the conformance traces cover (`lifecycle/patterns.rs`,
//! docs/design/conformance-patterns.md): the cones hold the patterns a search of the whole
//! system meets, and the walk runs into each of them.

use super::reduce::walked_models_in;
use super::*;
use crate::lifecycle::expr::StateSlice;
use crate::lifecycle::planted::dropping;
use crate::lifecycle::types::{ActId, ActionOrigin, ParamRole, Value, VarId};
use crate::lifecycle::{CallRules, WalkFault, WalkStep};

/// Every use case's action is taken and covered, and each of its bindings to present rows
/// that has no move is refused.
struct UseCases<'a>(&'a TransitionSystem);

impl CallRules for UseCases<'_> {
    fn takes(&self, act: ActId) -> bool {
        matches!(
            self.0.actions()[act.index()].origin,
            ActionOrigin::UseCase { .. }
        )
    }

    fn covers(&self, act: ActId) -> bool {
        self.takes(act)
    }

    fn also_reads(&self, _: ActId) -> Vec<(VarId, u8)> {
        Vec::new()
    }

    fn refused(
        &self,
        act: ActId,
        state: &StateSlice,
        moves: &dyn Fn(&[u8]) -> bool,
    ) -> Vec<Box<[u8]>> {
        let ts = self.0;
        let mut bindings: Vec<Vec<u8>> = vec![Vec::new()];
        for p in &ts.actions()[act.index()].params {
            let exists = ts.entity(p.entity).exists;
            let slots: Vec<u8> = (0u8..)
                .take(ts.slots(p.entity))
                .filter(|s| match p.role {
                    ParamRole::New => state.get(ts, exists, usize::from(*s)) == Value::ABSENT,
                    _ => state.is_present(ts, p.entity, usize::from(*s)),
                })
                .take(if p.role == ParamRole::New {
                    1
                } else {
                    usize::MAX
                })
                .collect();
            bindings = (bindings.iter())
                .flat_map(|b| slots.iter().map(move |s| [b.as_slice(), &[*s]].concat()))
                .collect();
        }
        bindings.retain(|b| !moves(b));
        bindings.into_iter().map(Vec::into).collect()
    }
}

/// The most states of a whole system this file compares with; a larger one only walks.
const WHOLE: usize = 20_000;

/// Whether the whole system of `ts` was small enough to compare with.
fn agree(name: &str, ts: &TransitionSystem) -> bool {
    let rules = UseCases(ts);
    let cones = ts.call_cones(&rules, WHOLE);
    let walk = cones.walk(&rules).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(
        walk.steps.is_empty(),
        walk.ran + walk.refused == 0,
        "{name}"
    );
    let whole = ts.whole_call_cone(&rules, WHOLE);
    if !whole.cones()[0].complete {
        return false;
    }
    assert!(cones.cones().iter().all(|c| c.complete), "{name}");
    let (by_cones, by_whole) = (cones.patterns(&rules), whole.patterns(&rules));
    let extra = by_cones.difference(&by_whole).count();
    let missing = by_whole.difference(&by_cones).count();
    assert_eq!(
        (missing, extra),
        (0, 0),
        "{name}: patterns the cones miss, and those no whole state has"
    );
    true
}

/// The domain samples whose whole system has more than [`WHOLE`] states, which nothing here can
/// compare; rdra-ish-cli's codegen tests walk them.
const TOO_LARGE: [&str; 4] = [
    "samples/clinic-ops",
    "samples/food-permit-ops",
    "samples/insurance-claim-ops",
    "samples/patent-ops",
];

shards!(cones_hold_the_patterns, of 3:
    the_cones_hold_the_patterns_of_the_whole_system_shard_0 = 0,
    the_cones_hold_the_patterns_of_the_whole_system_shard_1 = 1,
    the_cones_hold_the_patterns_of_the_whole_system_shard_2 = 2,
);

fn cones_hold_the_patterns(shard: usize, of: usize) {
    let mut compared = 0;
    let keep = |name: &str| !TOO_LARGE.contains(&name) && in_shard(name, shard, of);
    for (name, model) in walked_models_in(keep) {
        let ts = TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL).ts;
        compared += usize::from(agree(&name, &ts));
    }
    assert!(compared > 0, "shard {shard} of {of} compared no system");
}

fn order() -> TransitionSystem {
    let model = super::cone::load("samples/formal-verification/order.rdra");
    TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL).ts
}

/// A cone that reads a mark loosely, since it does not keep the actions that set it, holds
/// moves the whole system lacks: the comparison finds it, and so does the walk.
#[test]
fn a_cone_without_its_writers_is_found() {
    let (name, model) = walked_models_in(|n| n == "cone_entity_mark_left_out").remove(0);
    let ts = TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL).ts;
    assert!(agree(&name, &ts));
    let rules = UseCases(&ts);
    let whole = ts.whole_call_cone(&rules, WHOLE).patterns(&rules);
    let cones = dropping("call_cone_writers", || ts.call_cones(&rules, WHOLE));
    assert_ne!(whole, cones.patterns(&rules));
    let fault = cones.walk(&rules);
    assert!(
        matches!(fault, Err(WalkFault::NoSuchMove { .. })),
        "{fault:?}"
    );
}

/// The walk counts again what it met, so one that skips the refused calls is a fault.
#[test]
fn a_walk_that_skips_a_pattern_is_a_fault() {
    let ts = order();
    let rules = UseCases(&ts);
    let cones = ts.call_cones(&rules, WHOLE);
    let refused = cones.walk(&rules).expect("walks").refused;
    assert!(refused > 0);
    let fault = dropping("walk_refusals", || cones.walk(&rules));
    assert_eq!(fault, Err(WalkFault::Missed { patterns: refused }));
}

/// Cones cut at their cap still give a walk, of the patterns they hold, and no refusal.
#[test]
fn a_capped_cone_walks_what_it_holds() {
    let ts = order();
    let rules = UseCases(&ts);
    for cap in 1..12 {
        let cones = ts.call_cones(&rules, cap);
        let walk = cones.walk(&rules).expect("walks");
        if cones.cones().iter().all(|c| !c.complete) {
            assert_eq!(walk.refused, 0);
            let refusal = |s: &WalkStep| matches!(s, WalkStep::Refused { .. });
            assert!(!walk.steps.iter().any(refusal), "cap {cap}");
        }
    }
}
