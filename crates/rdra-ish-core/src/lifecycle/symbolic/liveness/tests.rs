use std::num::NonZeroU8;

use super::*;
use crate::lifecycle::symbolic::learn::{reach_refined, Order, Refine, SPLIT_AT};
use crate::lifecycle::{Bounds, PropertyVerdict, Scope};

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
/// under the plain one, and a violation's lasso certifies itself.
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
    for rel in &files {
        for instances in [1, 2] {
            let ts = built(rel, instances);
            for i in 0..ts.properties().len() {
                if !ts.properties()[i].formula.kind().is_liveness() {
                    continue;
                }
                for (sys, at) in cones(&ts, i, Caps::VERIFY) {
                    let run = sys.clone().run(Caps::new(usize::MAX, 200_000));
                    if !run.complete {
                        continue;
                    }
                    let mut r = set_of(&sys);
                    assert_eq!(r.count, run.states.len() as u128, "{rel}");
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
                        let got = lasso(&sys, &mut r, at, fairness)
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
                        let verdict =
                            sys.certified_lasso(at, (l.states, &l.actions, l.tail), fairness);
                        assert!(verdict.is_ok(), "{case}: {verdict:?}");
                    }
                }
            }
        }
    }
    eprintln!(
        "{} files: held={held} stops={stops} cycles={cycles} reduced={reduced}",
        files.len()
    );
    assert!(held > 0 && stops > 0 && cycles > 0 && reduced > 0);
}
