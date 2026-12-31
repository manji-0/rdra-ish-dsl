//! The models the Lean deep embedding is held to (`lake exe deep-check`,
//! `scripts/check-lean-deep.sh`; docs/design/lean-deep-embedding.md, "Comparing with the Rust
//! builder").
//!
//! For each corpus case and formal-verification sample in the subset, at the bounds the corpus
//! comparison uses, and for random models of `gen.rs` (the `@per` models of `gen::per_model`
//! among them), one JSON line: the model as Lean's
//! `Deep.Model` (`RefModel::to_deep_json`), the bound, and the builder's whole run decoded to
//! Lean's states (`TransitionSystem::decoded_run`): the initial states, the reachable states,
//! the labelled edges, and the violated rules and `after` assertions. The Lean checker explores
//! the model by `Model.succ` and must find the same four. The model's temporal properties are
//! in it too (`Model.props`, from the properties as the model states them), with the engine's
//! verdicts on them (`prop_verdicts`), which Lean must find by deciding each on its own graph
//! (`Deep/Temporal.lean`); `gen::prop_model` draws models with properties of every form.

use std::io::Write;

use serde_json::json;

use super::{
    bounds, corpus, gen, holding_constants, try_model, Bounds, Scope, TransitionSystem, MOST_STATES,
};
use crate::lifecycle::diag::Severity;
use crate::lifecycle::{Caps, Fairness, PropertyVerdict};
use crate::model::SemanticModel;
use crate::semref::RefModel;

/// The line of `model` at `b`, or why it has none.
fn line(name: &str, model: &SemanticModel, b: &Bounds) -> Result<serde_json::Value, String> {
    let slots = |id: &str| usize::from(b.of(id).get());
    let r = RefModel::read(model, slots, i64::from(b.int_max))?;
    let deep = r.to_deep_json(model, i64::from(b.int_max))?;
    let built = TransitionSystem::build(model, b.clone(), &Scope::ALL);
    if let Some(d) = (built.diags.iter()).find(|d| d.diag.severity() == Severity::Error) {
        return Err(format!("the build refuses it: {}", d.diag.name(&[])));
    }
    if built.ts.now().is_some() {
        return Err("now".into());
    }
    let run = built.ts.decoded_run(MOST_STATES)?;
    let states = |ss: &[_]| ss.iter().map(RefModel::state_json).collect::<Vec<_>>();
    let names: Vec<&str> = (deep["props"].as_array().expect("props").iter())
        .map(|p| p["name"].as_str().expect("a name"))
        .collect();
    let (holds, broken) = prop_verdicts(&built.ts, &names)?;
    Ok(json!({
        "name": name,
        "slots": r.ents.iter().map(|e| e.slots).collect::<Vec<_>>(),
        "intMax": b.int_max,
        "model": deep,
        "initial": states(&run.initial),
        "states": states(&run.states),
        "edges": run.edges.iter().map(|(f, a, t)| json!([f, [a, t]])).collect::<Vec<_>>(),
        "violated": run.violated,
        "propHolds": holds,
        "propBroken": broken,
        "ts": built.ts.ts_dump(),
        "along": r.reads_along(),
    }))
}

/// The engine's verdicts on the properties named `names`, as `verify` decides them on the
/// whole system: `always`, `stable`, `unchanged` and `precedes` by `decide_property` on their
/// cones, `eventually` and `leads_to` by `decide_liveness` under `WF_vars(Next)` alone with
/// every `.fair(..)` dropped (as `refines` decides the high-level model's, and as Lean's
/// `Property.HoldsAt` reads them), and `can_reach` by `reach_failure` on the explored graph.
/// The names that hold, and those broken; `Err` when a verdict is undecided or a fault.
fn prop_verdicts(
    ts: &TransitionSystem,
    names: &[&str],
) -> Result<(Vec<String>, Vec<String>), String> {
    let caps = Caps::new(usize::MAX, MOST_STATES);
    let mut plain = ts.clone();
    for p in plain.properties.iter_mut() {
        p.fair.clear();
    }
    let run = plain.run(caps);
    if !run.complete {
        return Err("the run of the properties stopped".into());
    }
    let (mut holds, mut broken) = (Vec::new(), Vec::new());
    for name in names {
        let ok = if let Some(i) = ts.properties().iter().position(|p| p.name == *name) {
            let verdict = match ts.properties()[i].formula.kind().is_liveness() {
                true => run
                    .decide_liveness(i, Fairness::WfNext)
                    .map_err(|e| format!("a lasso fault: {e:?}"))?,
                false => ts.decide_property(i, caps, caps),
            };
            match verdict {
                PropertyVerdict::Holds => true,
                PropertyVerdict::Violated(_) => false,
                v => return Err(format!("property {name} not decided: {v:?}")),
            }
        } else if let Some(i) = ts.reach_properties().iter().position(|r| r.name == *name) {
            run.system.reach_failure(i, &run.graph()).is_none()
        } else {
            return Err(format!("a property {name} the build left out"));
        };
        match ok {
            true => holds.push(name.to_string()),
            false => broken.push(name.to_string()),
        }
    }
    Ok((holds, broken))
}

/// The floors of the properties the engine finds holding and broken, and of the properties of
/// each of the seven forms (`gen::prop_model` draws them, beside the corpus's).
const PROPS: usize = 100;
const PROPS_PER_FORM: usize = 20;

/// The floors of the lines whose guard reads a path of two hops or more, and one that branches
/// (`gen::path_model`), so that `deep-check` holds Lean's `Model.pathsOk` to the builder on them.
const MULTI: usize = 100;
const BRANCHING: usize = 40;
/// The floors of the lines with a path through the parent of the other row a step writes
/// (Lean's `Bound.otherParent`), and with a write's `.when` guard along a path (`At.along`,
/// `GuardPath.onWrite`), so that `deep-check` holds those readings to the builder too.
const OTHER_PARENT: usize = 30;
const ON_WRITE: usize = 50;
/// The floor of the lines where that parent is on an `.optional()` key of a created other row,
/// which the step binds only for the path (Lean's `Model.succBound`).
const OTHER_BINDS: usize = 15;

/// Writes the lines to the file `RDRA_LEAN_DEEP` names.
#[test]
#[ignore = "writes the input of scripts/check-lean-deep.sh"]
fn dump_deep_models() {
    let path = std::env::var("RDRA_LEAN_DEEP").expect("RDRA_LEAN_DEEP names the output");
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).expect("the output"));
    let (mut written, mut skipped) = (0, std::collections::BTreeMap::<String, usize>::new());
    // The lines with an `after` read along a guard's path, and those whose run breaks one.
    let (mut joined, mut broken) = (0, 0);
    // The lines with a guard path of two hops or more, and with one that branches; with a path
    // through the other row's parent, and with a write's guard along a path.
    let (mut multi, mut branching) = (0, 0);
    let (mut other_parent, mut on_write, mut other_binds) = (0, 0, 0);
    // Per property form, the properties written, and those the engine finds holding and broken.
    let mut forms = std::collections::BTreeMap::<String, usize>::new();
    let (mut prop_holds, mut prop_broken) = (0, 0);
    let mut take = |name: &str, model: &SemanticModel, b: &Bounds| match line(name, model, b) {
        Ok(v) => {
            writeln!(out, "{v}").expect("a line");
            written += 1;
            let paths = v["model"]["paths"].as_array().expect("paths");
            let links = |g: &serde_json::Value| -> Vec<u64> {
                (g["nodes"].as_array().expect("nodes").iter())
                    .filter_map(|n| n["link"][0].as_u64())
                    .collect()
            };
            if paths.iter().any(|g| links(g).len() >= 2) {
                multi += 1;
            }
            let branches = |g: &serde_json::Value| {
                let l = links(g);
                (0..l.len()).any(|i| l[i + 1..].contains(&l[i]))
            };
            if paths.iter().any(branches) {
                branching += 1;
            }
            let through_other = |g: &serde_json::Value| {
                (g["nodes"].as_array().expect("nodes").iter())
                    .any(|n| n["row"]["bound"]["b"].get("otherParent").is_some())
            };
            if paths.iter().any(through_other) {
                other_parent += 1;
            }
            let model = &v["model"];
            let binds = |g: &serde_json::Value| {
                let other = &model["acts"][g["act"].as_u64().unwrap_or(0) as usize]["other"];
                let keys = &model["ents"][other["ent"].as_u64().unwrap_or(0) as usize]["keys"];
                g["step"].is_null()
                    && other["kind"] == "create"
                    && (g["nodes"].as_array().expect("nodes").iter()).any(|n| {
                        let k = &n["row"]["bound"]["b"]["otherParent"]["key"];
                        k.as_u64()
                            .is_some_and(|k| keys[k as usize]["optional"] == true)
                    })
            };
            if paths.iter().any(binds) {
                other_binds += 1;
            }
            if paths.iter().any(|g| g["onWrite"] == true) {
                on_write += 1;
            }
            for p in v["model"]["props"].as_array().expect("props") {
                let kind = p["kind"].as_object().and_then(|k| k.keys().next());
                *forms.entry(kind.expect("a form").clone()).or_default() += 1;
            }
            prop_holds += v["propHolds"].as_array().expect("holds").len();
            prop_broken += v["propBroken"].as_array().expect("broken").len();
            let afters = v["model"]["afters"].as_array().expect("afters");
            let along = |a: &serde_json::Value| {
                (a["reads"].as_array().expect("reads").iter()).any(|r| r.get("along").is_some())
            };
            if afters.iter().any(along) {
                joined += 1;
                let names: Vec<&str> = afters.iter().filter_map(|a| a["name"].as_str()).collect();
                let violated = v["violated"].as_array().expect("violated");
                if violated
                    .iter()
                    .any(|n| names.contains(&n.as_str().unwrap_or("")))
                {
                    broken += 1;
                }
            }
        }
        Err(why) => *skipped.entry(why).or_default() += 1,
    };
    for (name, src) in corpus() {
        let Some(model) = try_model(&src) else {
            continue;
        };
        for b in [bounds(1, 5), bounds(2, 5), bounds(2, 2)] {
            let b = holding_constants(&b, &[&model]);
            let at = format!("{name} at {} instances, int max {}", b.instances, b.int_max);
            take(&at, &model, &b);
        }
    }
    // Per generator, how many times the seeds: an `after` model breaks its assertion only when
    // it asserts another atom, and a path model has a brace only at times.
    for (what, gen, times) in [
        ("random", gen::model as fn(u64) -> _, 1),
        ("keyed", gen::keyed_model, 1),
        ("variant", gen::variant_model, 1),
        ("copy", gen::copy_model, 1),
        ("split", gen::split_model, 1),
        ("keyed split", gen::keyed_split_model, 1),
        ("split3", gen::split3_model, 1),
        ("guarded split", gen::guarded_split_model, 1),
        ("after", gen::after_model, 3),
        ("path", gen::path_model, 2),
        ("per", gen::per_model, 1),
        ("prop", gen::prop_model, 1),
    ] {
        // `RDRA_LEAN_DEEP_SEEDS=<n>` draws more seeds of each generator, by hand.
        let seeds =
            std::env::var("RDRA_LEAN_DEEP_SEEDS").map_or(100, |n| n.parse().expect("a count"));
        for seed in 0..seeds * times {
            let (src, b) = gen(seed);
            if let Some(model) = try_model(&src) {
                let b = holding_constants(&b, &[&model]);
                take(&format!("{what} {seed}"), &model, &b);
            }
        }
    }
    eprintln!(
        "{written} models written, {joined} with an after read along a guard's path, {broken} of them broken; {multi} with a guard path of two hops or more, {branching} with a branching one; {other_parent} with a path through the other row's parent ({other_binds} on an optional key of a created row), {on_write} with a write's guard along a path"
    );
    for (why, n) in &skipped {
        eprintln!("  skipped {n}: {why}");
    }
    eprintln!("properties: {prop_holds} holding, {prop_broken} broken; per form {forms:?}");
    assert!(
        prop_holds >= PROPS && prop_broken >= PROPS && forms.len() == 7,
        "{prop_holds} properties holding, {prop_broken} broken, forms {forms:?}"
    );
    assert!(
        forms.values().all(|n| *n >= PROPS_PER_FORM),
        "too few properties of a form: {forms:?}"
    );
    assert!(written >= 300, "only {written} models written");
    assert!(
        joined >= 20 && broken >= 5 && joined - broken >= 5,
        "{joined} models read an after along a guard's path, {broken} of them broken"
    );
    assert!(
        multi >= MULTI && branching >= BRANCHING,
        "{multi} models with a guard path of two hops or more, {branching} with a branching one"
    );
    assert!(
        other_parent >= OTHER_PARENT && other_binds >= OTHER_BINDS && on_write >= ON_WRITE,
        "{other_parent} models with a path through the other row's parent, {other_binds} of them on an optional key of a created row, {on_write} with a write's guard along a path"
    );
}

/// A property that compares a column no variable holds (a non-null String) is outside both
/// readings alike: the build refuses it with `UnsupportedComparison`, and the reference leaves
/// it out of the deep model, naming the column. `unchanged` of such a column holds on both
/// sides: the build drops the column from the formula, and the reference from the deep
/// model's columns, which keeps the property, and the engine finds it holding.
#[test]
fn a_property_on_a_column_with_no_variable_reads_alike_on_both_sides() {
    let src = |formula: &str| {
        format!(
            "entity Item \"i\" {{\n  id: Int @pk\n  title: String\n  code: String\n  \
             st: Enum(a, b) @default(a)\n}}\n\
             usecase Add \"a\"\nusecase Go \"g\"\ncreates(Add, Item)\n\
             transitions(Go, Item.st, a -> b)\nproperty P {formula}\n"
        )
    };
    let b = bounds(1, 1);
    let slots = |id: &str| usize::from(b.of(id).get());
    let refused = "always(Item.title != code)";
    let model = try_model(&src(refused)).expect("the model builds");
    let built = TransitionSystem::build(&model, b.clone(), &Scope::ALL);
    assert!(
        (built.diags.iter()).any(|d| d.diag.severity() == Severity::Error
            && d.diag.name(&[]).starts_with("UnsupportedComparison")),
        "{:?}",
        built.diags
    );
    let r = RefModel::read(&model, slots, i64::from(b.int_max)).expect("in the subset");
    let out = r.props_left_out(&model);
    assert!(
        matches!(out.as_slice(), [(name, why)] if name == "P" && why.contains("title")),
        "{out:?}"
    );
    for formula in [
        "unchanged(Item.title)",
        "unchanged(Item.title, Item.st).when(Item.st == b)",
    ] {
        let model = try_model(&src(formula)).unwrap_or_else(|| panic!("{formula}: builds"));
        let r = RefModel::read(&model, slots, i64::from(b.int_max)).expect("in the subset");
        assert_eq!(r.props_left_out(&model), vec![], "{formula}");
        let line = line("unchanged", &model, &b).unwrap_or_else(|e| panic!("{formula}: {e}"));
        assert_eq!(line["propHolds"], json!(["P"]), "{formula}: {line}");
    }
}

/// `unchanged` of a key column: the build reads the relate's owner var, with no error, and the
/// reference leaves the property out, since Lean's `unchanged` names columns only. (The
/// reference refuses `relinks`, so the model moves no key; `check_cli` checks a move breaks it.)
#[test]
fn unchanged_of_a_key_column_is_left_out_of_the_deep_model() {
    let src = "entity Handler \"h\" {\n  id: Int @pk\n}\n\
               entity Case \"c\" {\n  id: Int @pk\n  handler_id: Int\n}\n\
               relate(Case, Handler, N:1).key(handler_id)\n\
               usecase MkH \"mh\"\nusecase Open \"o\"\n\
               creates(MkH, Handler)\ncreates(Open, Case)\n\
               property P unchanged(Case.handler_id)\n";
    let model = try_model(src).expect("the model builds");
    let b = bounds(2, 1);
    let built = TransitionSystem::build(&model, b.clone(), &Scope::ALL);
    assert!(
        !(built.diags.iter()).any(|d| d.diag.severity() == Severity::Error),
        "{:?}",
        built.diags
    );
    let slots = |id: &str| usize::from(b.of(id).get());
    let r = RefModel::read(&model, slots, i64::from(b.int_max)).expect("in the subset");
    let out = r.props_left_out(&model);
    assert!(
        matches!(out.as_slice(), [(name, why)] if name == "P" && why.contains("key column")),
        "{out:?}"
    );
}
