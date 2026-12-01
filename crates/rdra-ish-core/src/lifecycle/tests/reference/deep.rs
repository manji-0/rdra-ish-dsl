//! The models the Lean deep embedding is held to (`lake exe deep-check`,
//! `scripts/check-lean-deep.sh`; docs/design/lean-deep-embedding.md, "Comparing with the Rust
//! builder").
//!
//! For each corpus case and formal-verification sample in the subset, at the bounds the corpus
//! comparison uses, and for random models of `gen.rs`, one JSON line: the model as Lean's
//! `Deep.Model` (`RefModel::to_deep_json`), the bound, and the builder's whole run decoded to
//! Lean's states (`TransitionSystem::decoded_run`): the initial states, the reachable states,
//! the labelled edges and the violated rules. The Lean checker explores the model by
//! `Model.succ` and must find the same four.

use std::io::Write;

use serde_json::json;

use super::{bounds, corpus, gen, try_model, Bounds, Scope, TransitionSystem, MOST_STATES};
use crate::lifecycle::diag::Severity;
use crate::model::SemanticModel;
use crate::semref::RefModel;

/// The line of `model` at `b`, or why it has none.
fn line(name: &str, model: &SemanticModel, b: &Bounds) -> Result<serde_json::Value, String> {
    let slots = |id: &str| usize::from(b.of(id).get());
    let r = RefModel::read(model, slots, i64::from(b.int_max))?;
    let deep = r.to_deep_json(model)?;
    let built = TransitionSystem::build(model, b.clone(), &Scope::ALL);
    if let Some(d) = (built.diags.iter()).find(|d| d.diag.severity() == Severity::Error) {
        return Err(format!("the build refuses it: {}", d.diag.name(&[])));
    }
    if built.ts.now().is_some() {
        return Err("now".into());
    }
    let run = built.ts.decoded_run(MOST_STATES)?;
    let states = |ss: &[_]| ss.iter().map(RefModel::state_json).collect::<Vec<_>>();
    Ok(json!({
        "name": name,
        "slots": r.ents.iter().map(|e| e.slots).collect::<Vec<_>>(),
        "intMax": b.int_max,
        "model": deep,
        "initial": states(&run.initial),
        "states": states(&run.states),
        "edges": run.edges.iter().map(|(f, a, t)| json!([f, [a, t]])).collect::<Vec<_>>(),
        "violated": run.violated,
        "ts": built.ts.ts_dump(),
    }))
}

/// Writes the lines to the file `RDRA_LEAN_DEEP` names.
#[test]
#[ignore = "writes the input of scripts/check-lean-deep.sh"]
fn dump_deep_models() {
    let path = std::env::var("RDRA_LEAN_DEEP").expect("RDRA_LEAN_DEEP names the output");
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).expect("the output"));
    let (mut written, mut skipped) = (0, std::collections::BTreeMap::<String, usize>::new());
    let mut take = |name: &str, model: &SemanticModel, b: &Bounds| match line(name, model, b) {
        Ok(v) => {
            writeln!(out, "{v}").expect("a line");
            written += 1;
        }
        Err(why) => *skipped.entry(why).or_default() += 1,
    };
    for (name, src) in corpus() {
        let Some(model) = try_model(&src) else {
            continue;
        };
        for b in [bounds(1, 5), bounds(2, 5), bounds(2, 2)] {
            let at = format!("{name} at {} instances, int max {}", b.instances, b.int_max);
            take(&at, &model, &b);
        }
    }
    for (what, gen) in [
        ("random", gen::model as fn(u64) -> _),
        ("keyed", gen::keyed_model),
        ("variant", gen::variant_model),
        ("copy", gen::copy_model),
        ("split", gen::split_model),
        ("keyed split", gen::keyed_split_model),
        ("split3", gen::split3_model),
        ("guarded split", gen::guarded_split_model),
    ] {
        // `RDRA_LEAN_DEEP_SEEDS=<n>` draws more seeds of each generator, by hand.
        let seeds =
            std::env::var("RDRA_LEAN_DEEP_SEEDS").map_or(100, |n| n.parse().expect("a count"));
        for seed in 0..seeds {
            let (src, b) = gen(seed);
            if let Some(model) = try_model(&src) {
                take(&format!("{what} {seed}"), &model, &b);
            }
        }
    }
    eprintln!("{written} models written");
    for (why, n) in &skipped {
        eprintln!("  skipped {n}: {why}");
    }
    assert!(written >= 300, "only {written} models written");
}
