use std::num::NonZeroU8;

use super::*;
use crate::lifecycle::symbolic::learn::{reach_refined, Order, Refine, SPLIT_AT};
use crate::lifecycle::{Bounds, PropertyVerdict, ReducedVerdict, Scope};

fn built(rel: &str, instances: u8) -> TransitionSystem {
    let root = crate::lifecycle::tests::repo_root();
    let model = crate::load_project(&[root.join(rel)], None)
        .unwrap_or_else(|e| panic!("{rel}: {e}"))
        .model;
    let bounds = Bounds::uniform(NonZeroU8::new(instances).expect("an instance"), 5);
    TransitionSystem::build(&model, bounds, &Scope::ALL).ts
}

/// The cone of property `i` of `ts`, plain and reduced, each with the property's index in it.
fn cones(ts: &TransitionSystem, i: usize, caps: Caps) -> Vec<(TransitionSystem, usize)> {
    let cone = ts.property_cone(i);
    let plain = ts.restrict_to(&cone.vars, &cone.keep);
    let reduced = ts.reduced_cone(&cone, [ts.property_seed(i)], caps);
    let name = &ts.properties()[i].name;
    let mut out = vec![plain];
    if reduced.reduction().is_some() {
        out.push(reduced);
    }
    (out.into_iter())
        .map(|s| {
            let at = s.properties().iter().position(|p| p.name == *name);
            (s, at.expect("the cone keeps its property"))
        })
        .collect()
}

fn set_of(ts: &TransitionSystem) -> Reached {
    let refine = Refine::Asked(SPLIT_AT);
    let budget = Budget {
        split: true,
        ..Budget::work(u128::MAX)
    };
    reach_refined(ts, budget, refine, Order::of(ts), None, &mut 0).expect("the engine ends")
}

/// Every liveness property of the corpus and the small samples has one verdict on the set and
/// on explicit BFS's graph, on its plain cone under both fairnesses and on its reduced cone
/// under the plain one, and a violation's lasso certifies itself. On a reduced cone the two
/// agree under `WF_vars(Next)` with the looping classes as stops too, and no lasso there is a
/// fault once lifted.
#[test]
fn the_set_and_the_graph_give_a_property_one_verdict() {
    let root = crate::lifecycle::tests::repo_root();
    let mut files: Vec<String> = Vec::new();
    for dir in [
        "crates/rdra-ish-cli/tests/engine_corpus",
        "skills/rdra-ish-verify/samples",
        "crates/rdra-ish-cli/tests/fixtures/havoc",
    ] {
        for f in std::fs::read_dir(root.join(dir)).expect("a directory") {
            let path = f.expect("an entry").path();
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if text.contains("leads_to(") || text.contains("eventually(") {
                let name = path
                    .file_name()
                    .expect("a name")
                    .to_string_lossy()
                    .into_owned();
                files.push(format!("{dir}/{name}"));
            }
        }
    }
    files.sort();
    let (mut held, mut stops, mut cycles, mut reduced) = (0, 0, 0, 0);
    let (mut loop_held, mut loop_real, mut loop_spurious) = (0, 0, 0);
    for rel in &files {
        for instances in [1, 2] {
            let ts = built(rel, instances);
            for i in 0..ts.properties().len() {
                if !ts.properties()[i].formula.kind().is_liveness() {
                    continue;
                }
                let cones = cones(&ts, i, Caps::VERIFY);
                for (sys, at) in &cones {
                    let at = *at;
                    let run = sys.clone().run(Caps::new(usize::MAX, 200_000));
                    if !run.complete {
                        continue;
                    }
                    let mut r = set_of(sys);
                    assert_eq!(r.count, run.states.len() as u128, "{rel}");
                    if sys.reduction().is_some() {
                        let (cone, cone_i) = &cones[0];
                        let case = format!("{rel} property {i} at {instances}, looping");
                        let want = run.decide_liveness_reduced(at, cone, *cone_i);
                        let got = lasso(sys, &mut r, at, Stops::Looping)
                            .unwrap_or_else(|e| panic!("{case}: {e:?}"));
                        let holds = matches!(want, ReducedVerdict::Holds);
                        assert_eq!(got.is_none(), holds, "{case}: {want:?}");
                        let lifted = got.map(|l| {
                            sys.lifted_verdict((&l.first, &l.steps, l.tail), cone, *cone_i)
                        });
                        match lifted {
                            None => loop_held += 1,
                            Some(ReducedVerdict::Violated(_)) => loop_real += 1,
                            Some(ReducedVerdict::Spurious(_)) => loop_spurious += 1,
                            Some(other) => panic!("{case}: {other:?}"),
                        }
                    }
                    for fairness in [Fairness::Plain, Fairness::WfNext] {
                        let is_reduced = sys.reduction().is_some();
                        if is_reduced && fairness == Fairness::WfNext {
                            continue;
                        }
                        let want = match run.decide_liveness(at, fairness) {
                            Ok(PropertyVerdict::Holds) => false,
                            Ok(PropertyVerdict::Violated(_)) => true,
                            other => panic!("{rel}: {other:?}"),
                        };
                        let name = &sys.properties()[at].name;
                        let case = format!(
                            "{rel} {name} at {instances}, {fairness:?}, reduced={is_reduced}"
                        );
                        let got = lasso(sys, &mut r, at, Stops::Fair(fairness))
                            .unwrap_or_else(|e| panic!("{case}: {e:?}"));
                        assert_eq!(got.is_some(), want, "{case}");
                        reduced += usize::from(is_reduced);
                        let Some(l) = got else {
                            held += 1;
                            continue;
                        };
                        match l.tail {
                            Loop::Stutter => stops += 1,
                            Loop::Back { .. } => cycles += 1,
                        }
                        let (states, actions) = l.path();
                        let verdict = sys.certified_lasso(at, (states, &actions, l.tail), fairness);
                        assert!(verdict.is_ok(), "{case}: {verdict:?}");
                    }
                }
            }
        }
    }
    eprintln!(
        "{} files: held={held} stops={stops} cycles={cycles} reduced={reduced} \
         loop_held={loop_held} loop_real={loop_real} loop_spurious={loop_spurious}",
        files.len()
    );
    assert!(held > 0 && stops > 0 && cycles > 0 && reduced > 0);
    assert!(loop_held > 0 && loop_real > 0);
}
