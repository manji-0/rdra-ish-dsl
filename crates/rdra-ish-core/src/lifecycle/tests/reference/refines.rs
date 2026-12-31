//! The model pairs the Lean refinement checker is held to (`lake exe refines-check`,
//! `scripts/check-lean-refines.sh`; docs/theory/refinement.md, "The implementation").
//!
//! One JSON line per pair and bound: both models as Lean's `Deep.Model`, their slots, the
//! projection and the label map of the pair's `refines(...)` block in the deep model's
//! indices, and what `lifecycle::refines` decided: the verdict, whether (R-init) held, and the
//! use cases with a failing step; and the transfer (`Pair::transfer`): the state rules and
//! `after` assertions of the high-level model its own search finds holding and broken, and
//! those reported as holding of the low-level model; and with a `.variant(...)`, the variant in
//! the deep model's indices, the side conditions of the liveness transfer that the search of
//! the low-level model found (`LiveSide`), the `eventually` and `leads_to` properties of the
//! high-level model that hold there under `WF_vars(Next)` alone, and those `refines` transfers
//! in each form; and the high-level model's `always`, `stable`, `unchanged` and `precedes`
//! properties that hold, those broken, and those transferred. Lean explores both models by
//! `Model.succ` and must decide the same, the high-level model's property verdicts included,
//! which it decides itself (`Deep/Temporal.lean`); a pair whose high-level model has a property
//! outside the deep fragment is left out.
//!
//! The pairs are the hand-written ones of `crates/rdra-ish-cli/tests/fixtures/refines` and the
//! sample `samples/formal-verification/refines_order*.rdra`, and pairs drawn from the random
//! models of `gen.rs` (`gen::prop_model` among them, for properties of every form): the low-level model is the drawn one with a column `rf` added to entity
//! `A` and a use case `RfStep` that moves it, a stutter, and maps everything else to itself,
//! with the variant `A.rf == r0`, which `RfStep` lowers. Three faults are planted in copies of
//! it: a mapped `transitions` arm that writes another value, `RfStep` moving a mapped column as
//! well, and the variant `A.rf == r1`, which `RfStep` raises.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;

use serde_json::{json, Value};

use super::{bounds, gen, holding_constants, repo_root, try_model, Bounds, MOST_STATES};
use crate::lifecycle::prove;
use crate::lifecycle::refined::{decided, Form, Same};
use crate::lifecycle::refines::{FailureKind, HighVerdict, LiveForm, LocalKind, Pair, Transfer};
use crate::lifecycle::types::VarKind;
use crate::lifecycle::{
    Caps, Checks, Fairness, PropertyVerdict, Scope, StateDiag, TransitionSystem,
};
use crate::model::{RefinesLow, SemanticModel};
use crate::semref::deep_cond;
use crate::semref::RefModel;

/// The most states the bounded check by an invariant reads (`Pair::check_bounded`).
const BOUNDED_CAP: usize = 200_000;

/// The z3 on PATH, or `RDRA_Z3`'s, for the check by an invariant for any number of rows.
fn z3() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("RDRA_Z3").filter(|p| !p.is_empty()) {
        return Some(p.into());
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join("z3"))
        .find(|p| p.is_file())
}

/// The most states of a pair's low-level model: Lean's search and check hold states in lists,
/// whose lookups make them quadratic in the states, and a few drawn models of 2000 states
/// took most of the comparison's time.
const MOST_PAIR_STATES: usize = 400;

/// What `verify` on `L` leaves to the pair's refinement (`lifecycle/refined.rs`): the checks of
/// `L`, as `verify` builds it, that are `H`'s read through the mapping (`same`), those of them
/// the transfer `t` decides (`decided`), and per decided check whether `L`'s own search finds
/// it holding, as `verify --no-refines-skip` decides it (`direct`).
struct Skipped {
    same: Vec<Same>,
    decided: Vec<Same>,
    direct: Vec<(String, bool)>,
}

fn skipped(low: &SemanticModel, pair: &Pair, t: &Transfer, b: &Bounds) -> Result<Skipped, String> {
    let ts = TransitionSystem::build(low, b.clone(), &Scope::ALL).ts;
    let same = (pair.same_checks(&ts, |_| true)).map_err(|e| format!("not compared: {e:?}"))?;
    let decided: Vec<Same> = decided(&same, t).into_iter().cloned().collect();
    let run = ts
        .clone()
        .run_checking(Caps::new(usize::MAX, MOST_STATES), Checks::All);
    if !run.complete {
        return Err("the search of L for its own checks stopped".into());
    }
    let broken: BTreeSet<&str> = (run.diags.iter())
        .filter_map(|d| match &d.diag {
            StateDiag::ConstraintViolated { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let direct = (decided.iter())
        .map(|s| {
            let ok = match s.form {
                Form::Rule => !broken.contains(s.low.as_str()),
                form => {
                    let i = (ts.properties().iter())
                        .position(|p| p.name == s.low)
                        .expect("a property of L");
                    // `L`'s property has no `.fair(...)`: `verify` decides it under
                    // `WF_vars(Next)`.
                    let v = match form {
                        Form::Live => run.decide_liveness(i, Fairness::WfNext).ok(),
                        _ => run.decide_property(i),
                    };
                    matches!(v, Some(PropertyVerdict::Holds))
                }
            };
            (s.low.clone(), ok)
        })
        .collect();
    Ok(Skipped {
        same,
        decided,
        direct,
    })
}

fn form_name(f: Form) -> &'static str {
    match f {
        Form::Rule => "rule",
        Form::Always => "always",
        Form::Step => "step",
        Form::Precedes => "precedes",
        Form::Live => "live",
    }
}

/// The line of the pair `low` (whose block names `high`) at `b`, or why it has none.
fn line(
    name: &str,
    low: &SemanticModel,
    high: &SemanticModel,
    b: &Bounds,
    prove: bool,
) -> Result<Value, String> {
    let decl = low.refines.as_ref().ok_or("no refines block")?;
    let pair = Pair::build(low, decl, high, b.clone())
        .map_err(|ps| format!("the mapping is refused: {}", ps[0].name))?;
    let slots_of = |ts: &crate::lifecycle::TransitionSystem, id: &str| {
        (ts.entities().iter())
            .find(|d| d.id == id)
            .map_or(1, |d| usize::from(d.slots.get()))
    };
    let int_max = i64::from(b.int_max);
    let rl = RefModel::read(low, |id| slots_of(&pair.low, id), int_max)?;
    let rh = RefModel::read(high, |id| slots_of(&pair.high, id), int_max)?;
    let (dl, dh) = (
        rl.to_deep_json(low, int_max)?,
        rh.to_deep_json(high, int_max)?,
    );
    // Lean decides `H`'s properties itself, so every one must be in its fragment.
    if let Some((name, why)) = rh.props_left_out(high).into_iter().next() {
        return Err(format!(
            "a property outside the deep fragment ({name}): {why}"
        ));
    }
    let out = pair.check(Caps::new(usize::MAX, MOST_STATES));
    if !out.complete || out.states > MOST_PAIR_STATES {
        return Err(format!("more than {MOST_PAIR_STATES} states"));
    }

    // The projection in the deep models' indices.
    let l_ent = |id: &str| rl.ents.iter().position(|e| e.name == id);
    let mut ents = Vec::new();
    let mut cols = Vec::new();
    let mut keys = Vec::new();
    for e in &rh.ents {
        let he = (pair.high.entity_ids())
            .find(|x| pair.high.entity(*x).id == e.name)
            .ok_or("an entity of H outside its system")?;
        let le = pair.entity_of[he.index()];
        let lid = pair.low.entity(le).id.clone();
        let li = l_ent(&lid).ok_or("an entity of L outside the deep model")?;
        ents.push(li);
        let mut cs = Vec::new();
        for c in &e.cols {
            let has_var = (pair.high.vars().iter()).any(|v| {
                matches!(&v.kind, VarKind::Column { entity, column, .. } if *entity == he && *column == c.name)
            });
            let mapped = decl.maps.iter().find_map(|m| match (&m.low, &m.high) {
                (RefinesLow::Column(_, lc), Some(h))
                    if h.parts == [e.name.clone(), c.name.clone()] =>
                {
                    Some(lc.clone())
                }
                _ => None,
            });
            cs.push(match (has_var, mapped) {
                (true, Some(lc)) => {
                    let lcols = &rl.ents[li].cols;
                    Value::from(
                        lcols
                            .iter()
                            .position(|x| x.name == lc)
                            .ok_or("a column of L")?,
                    )
                }
                _ => Value::Null,
            });
        }
        cols.push(cs);
        let mut ks = Vec::new();
        for k in &e.keys {
            let (_, lv) = (pair.owner_of.iter())
                .find(|(hv, _)| matches!(&pair.high.var(*hv).kind, VarKind::Owner { fk, .. } if fk.index() == k.fk))
                .ok_or("a key of H with no owner of L")?;
            let VarKind::Owner { fk: lfk, .. } = &pair.low.var(*lv).kind else {
                return Err("an owner of L that is not one".into());
            };
            ks.push(
                (rl.ents[li].keys.iter())
                    .position(|x| x.fk == lfk.index())
                    .ok_or("a key of L outside the deep model")?,
            );
        }
        keys.push(ks);
    }
    let acts: Vec<Value> = (decl.maps.iter())
        .filter_map(|m| match &m.low {
            RefinesLow::UseCase(u) => Some(json!([
                low.use_cases[*u].id,
                m.high.as_ref().map(|h| h.text())
            ])),
            _ => None,
        })
        .collect();
    // The transfer: the checks of `H` its own search finds holding and broken, and those
    // `refines` reports as holding of `L`.
    let t = pair.transfer(&out, out.refines(), Caps::new(usize::MAX, MOST_STATES));
    if !t.complete {
        return Err("the search of H stopped".into());
    }
    let by = |want: &dyn Fn(&HighVerdict) -> bool| -> Vec<&str> {
        (t.checks.iter())
            .filter(|c| want(&c.verdict))
            .map(|c| c.name.as_str())
            .collect()
    };
    let holds = by(&|v| *v == HighVerdict::Holds);
    let broken = by(&|v| matches!(v, HighVerdict::Broken(_)));
    let transferred: Vec<&str> = t.transferred().map(|c| c.name.as_str()).collect();
    // `H`'s `always`, `stable`, `unchanged` and `precedes`, and those transferred.
    let props_by = |want: &dyn Fn(&HighVerdict) -> bool| -> Vec<&str> {
        (t.props.iter())
            .filter(|c| want(&c.verdict))
            .map(|c| c.name.as_str())
            .collect()
    };
    let prop_holds = props_by(&|v| *v == HighVerdict::Holds);
    let prop_broken = props_by(&|v| matches!(v, HighVerdict::Broken(_)));
    let prop_transferred: Vec<&str> = t.props_transferred().map(|c| c.name.as_str()).collect();
    let failing: BTreeSet<&str> = (out.failures.iter())
        .filter(|f| f.kind != FailureKind::Init)
        .map(|f| f.action.as_str())
        .collect();
    // The variant in the deep model's indices, and the liveness transfer.
    let variant = match decl.variant.is_empty() {
        true => Value::Null,
        false => {
            let mut terms = Vec::new();
            for term in &decl.variant {
                let id = &low.entities[term.entity].id;
                let li = l_ent(id).ok_or("a variant entity outside the deep model")?;
                terms.push(json!([li, deep_cond(&rl.ents[li].cols, &term.cond)?]));
            }
            Value::from(terms)
        }
    };
    // The invariant in the deep model's indices, and the checks by it: at these bounds on its
    // states (`check_bounded`), and with z3 for any number of rows (`prove_local`).
    let (invariant, inv) = match decl.invariant.is_empty() {
        true => (Value::Null, Value::Null),
        false => {
            let mut terms = Vec::new();
            for term in &decl.invariant {
                let id = &low.entities[term.entity].id;
                let li = l_ent(id).ok_or("an invariant entity outside the deep model")?;
                terms.push(json!([li, deep_cond(&rl.ents[li].cols, &term.cond)?]));
            }
            let bounded = pair.check_bounded(BOUNDED_CAP);
            let names = |want: &dyn Fn(&LocalKind) -> bool| -> BTreeSet<String> {
                (bounded.failures.iter())
                    .filter(|f| want(&f.kind))
                    .map(|f| f.action.clone())
                    .collect()
            };
            let bounded_json = match bounded.complete {
                false => Value::Null,
                true => json!({
                    "refines": bounded.refines(),
                    "init": bounded.init,
                    "initOutside": !names(&|k| *k == LocalKind::InitOutside).is_empty(),
                    "leaves": names(&|k| *k == LocalKind::Leaves),
                    "failing": names(&|k| matches!(k, LocalKind::Step { .. } | LocalKind::Stutter)),
                }),
            };
            let z3_json = match (prove, z3()) {
                (true, Some(binary)) => {
                    let mut solvers = [prove::Z3::start(&binary).map_err(|e| e.0)?];
                    let r = pair
                        .prove_local(&mut solvers, prove::ProveOptions::default())
                        .map_err(|e| format!("z3: {}", e.0))?;
                    json!({
                        "refines": r.refines(&pair.targets()),
                        "proved": r.inductive(),
                    })
                }
                _ => Value::Null,
            };
            (
                Value::from(terms),
                json!({ "bounded": bounded_json, "z3": z3_json }),
            )
        }
    };
    let side = out.live.as_ref();
    let live_holds: Vec<&str> = (t.live.iter())
        .filter(|c| c.verdict == HighVerdict::Holds)
        .map(|c| c.name.as_str())
        .collect();
    let live_broken: Vec<&str> = (t.live.iter())
        .filter(|c| matches!(c.verdict, HighVerdict::Broken(_)))
        .map(|c| c.name.as_str())
        .collect();
    let live_in = |form: LiveForm| -> Vec<&str> {
        (t.live_transferred())
            .filter(|(_, f)| *f == form)
            .map(|(c, _)| c.name.as_str())
            .collect()
    };
    // What `verify` on `L` leaves to the refinement.
    let skip = skipped(low, &pair, &t, b)?;
    let same: Vec<Value> = (skip.same.iter())
        .map(|s| json!({ "low": s.low, "high": s.high, "form": form_name(s.form) }))
        .collect();
    let skip_decided: Vec<&str> = skip.decided.iter().map(|s| s.low.as_str()).collect();
    Ok(json!({
        "name": name,
        "low": dl,
        "high": dh,
        "lowSlots": rl.ents.iter().map(|e| e.slots).collect::<Vec<_>>(),
        "highSlots": rh.ents.iter().map(|e| e.slots).collect::<Vec<_>>(),
        "intMax": b.int_max,
        "proj": { "ents": ents, "cols": cols, "keys": keys },
        "acts": acts,
        "rust": {
            "refines": out.refines(),
            "init": !out.failures.iter().any(|f| f.kind == FailureKind::Init),
            "failing": failing,
            "holds": holds,
            "broken": broken,
            "transferred": transferred,
            "variantOk": side.map(|s| s.variant_ok()),
            "imageMoves": side.map(|s| s.still.is_none()),
            "deadlockFree": side.map(|_| out.stuck.is_none()),
            "liveHolds": live_holds,
            "liveBroken": live_broken,
            "propHolds": prop_holds,
            "propBroken": prop_broken,
            "propTransferred": prop_transferred,
            "live": live_in(LiveForm::WfNext),
            "liveChanging": live_in(LiveForm::Changing),
            "inv": inv,
            "same": same,
            "decided": skip_decided,
        },
        "variant": variant,
        "invariant": invariant,
    }))
}

/// The hand-written pairs: each low-level file of the fixtures and the sample, with the file
/// its block names.
fn written() -> Vec<(String, SemanticModel, SemanticModel)> {
    let load = |p: &Path| {
        let project = crate::load_project(&[p.to_path_buf()], None).expect("a model");
        assert!(
            project.diags.iter().all(|d| d.is_warning),
            "{}",
            p.display()
        );
        project.model
    };
    let mut out = Vec::new();
    let fixtures = repo_root().join("crates/rdra-ish-cli/tests/fixtures/refines");
    let mut lows: Vec<_> = std::fs::read_dir(&fixtures)
        .expect("the fixtures")
        .map(|e| e.expect("an entry").path())
        .collect();
    lows.sort();
    lows.push(repo_root().join("samples/formal-verification/refines_order_protocol.rdra"));
    for path in lows {
        let src = std::fs::read_to_string(&path).expect("a model");
        // The pairs whose low-level model does not load are the CLI test's.
        if !src.contains("refines(")
            || path.ends_with("names.rdra")
            || path.ends_with("variant_forms.rdra")
        {
            continue;
        }
        let low = load(&path);
        let decl = low.refines.as_ref().expect("a block");
        let high = load(&path.parent().expect("a directory").join(&decl.path));
        let name = path
            .file_name()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        out.push((name, low, high));
    }
    out
}

/// The low-level source drawn from `src`: a column `rf` on `A` that `RfStep`, a stutter, moves,
/// and the block that maps every other name to itself; with `plant`, a fault planted in it.
fn derived(src: &str, high: &SemanticModel, plant: Plant) -> Option<String> {
    let head = "entity A \"A\" {\n  id: Int @pk\n";
    if !src.contains(head) {
        return None;
    }
    let mut low = src.replace(head, &format!("{head}  rf: Enum(r0, r1) @default(r0)\n"));
    low.push_str(
        "usecase RfStep \"rf\"\nupdates(RfStep, A)\ntransitions(RfStep, A.rf, r0 -> r1)\n",
    );
    // The number of values of the Enum column `A.<col>`, when it is one.
    let enum_size = |col: &str| {
        let a = high.entities.values().find(|e| e.id == "A")?;
        let c = a.columns.iter().find(|c| format!("A.{}", c.name) == col)?;
        match &c.col_type {
            crate::model::ColumnType::Enum(vs) => Some(vs.len()),
            _ => None,
        }
    };
    // Another value `vJ` of an Enum column of `n` values, other than those of `taken`.
    let other = |n: usize, taken: &[&str]| {
        (0..n)
            .map(|v| format!("v{v}"))
            .find(|v| !taken.contains(&v.as_str()))
    };
    let arms = src
        .lines()
        .filter(|l| l.starts_with("transitions(") && l.contains(", A."));
    let sets = src
        .lines()
        .filter(|l| l.starts_with("sets(") && l.contains(", A.") && l.contains(" == v"));
    match plant {
        Plant::None | Plant::Variant | Plant::Invariant => {}
        // A mapped use case writes another value of the column: an arm's target, or the value
        // of a `sets` of an Enum column.
        Plant::Step => {
            let planted = arms
                .filter_map(|arm| {
                    let (head, to) = arm.split_once(" -> ")?;
                    let (to, when) = to.split_at(to.find(')')?);
                    let from = head.rsplit(", ").next()?;
                    let n = enum_size(head.split(", ").nth(1)?)?;
                    Some((arm, format!("{head} -> {}{when}", other(n, &[to, from])?)))
                })
                .chain(sets.clone().filter_map(|line| {
                    let (head, rest) = line.split_once(" == ")?;
                    let (v, when) = rest.split_at(rest.find(')')?);
                    let n = enum_size(head.split(", ").nth(1)?)?;
                    Some((line, format!("{head} == {}{when}", other(n, &[v])?)))
                }))
                .next()?;
            low = low.replacen(planted.0, &planted.1, 1);
        }
        // The stutter writes a mapped column as a mapped use case does.
        Plant::Stutter => {
            let line = sets.chain(arms).next()?;
            let (kind, rest) = line.split_once('(')?;
            let rest = rest.split_once(", ")?.1;
            let rest = rest
                .split_once(").when(")
                .map_or(rest.to_string(), |(r, _)| format!("{r})"));
            low.push_str(&format!("{kind}(RfStep, {rest}\n"));
        }
    }
    low.push_str("refines(\"high\")\n");
    for (k, e) in high.entities.iter() {
        let _ = writeln!(low, "  .maps({0}, {0})", e.id);
        // A key column has no variable: the owner stands for it, and is mapped by its key.
        for c in e
            .columns
            .iter()
            .filter(|c| high.column_fk(k, &c.name).is_none())
        {
            let _ = writeln!(low, "  .maps({0}.{1}, {0}.{1})", e.id, c.name);
        }
    }
    for u in high.use_cases.values() {
        let _ = writeln!(low, "  .maps({0}, {0})", u.id);
    }
    low.push_str("  .stutter(RfStep)\n");
    low.push_str(match plant {
        // A variant `RfStep` raises.
        Plant::Variant => "  .variant(A.rf == r1)\n",
        _ => "  .variant(A.rf == r0)\n",
    });
    low.push_str(match plant {
        // An invariant `RfStep` breaks.
        Plant::Invariant => "  .invariant(A.rf == r0)\n",
        // One that holds of every state: R6 then holds where Definition P needs nothing of the
        // reachable states, and fails where it does, with the search passing.
        _ => "  .invariant(A.rf != r1)\n  .when(A.rf == r0)\n",
    });
    Some(low)
}

#[derive(Clone, Copy)]
enum Plant {
    None,
    Step,
    Stutter,
    Variant,
    Invariant,
}

/// The checks of `L` the pair `low`, `high` decides at `b`, with `L`'s own verdict on each; `None`
/// when the pair is not one `verify` would read.
fn skips_of(low: &SemanticModel, high: &SemanticModel, b: &Bounds) -> Option<Skipped> {
    let decl = low.refines.as_ref()?;
    let pair = Pair::build(low, decl, high, b.clone()).ok()?;
    let caps = Caps::new(usize::MAX, MOST_STATES);
    let out = pair.check(caps);
    if !out.complete {
        return None;
    }
    let t = pair.transfer(&out, out.refines(), caps);
    skipped(low, &pair, &t, b).ok()
}

/// The differential of `verify` with and without `--no-refines-skip` (claim N19 of
/// docs/theory/claims.md): on every pair of the dump's kinds, every check of the low-level model
/// that `verify` leaves to the refinement holds when `L`'s own search decides it, so the two
/// runs give every check the same verdict (a check not left to the refinement is decided the
/// same way in both).
fn differential(seeds: u64) -> (usize, Vec<String>, [usize; 5]) {
    let (mut pairs, mut wrong, mut forms) = (0, Vec::new(), [0usize; 5]);
    let mut take = |name: &str, low: &SemanticModel, high: &SemanticModel, b: &Bounds| {
        let Some(skip) = skips_of(low, high, b) else {
            return;
        };
        pairs += 1;
        for s in &skip.decided {
            forms[s.form as usize] += 1;
        }
        for (check, ok) in &skip.direct {
            if !ok {
                wrong.push(format!(
                    "{name}: {check} is left to the refinement, and L breaks it"
                ));
            }
        }
    };
    for (name, low, high) in written() {
        for b in [bounds(1, 5), bounds(2, 3)] {
            take(&name, &low, &high, &b);
        }
    }
    for (what, gen) in [
        ("random", gen::model as fn(u64) -> _),
        ("keyed", gen::keyed_model),
        ("variant", gen::variant_model),
        ("prop", gen::prop_model),
    ] {
        for seed in 0..seeds {
            let (src, b) = gen(seed);
            let Some(high) = try_model(&src) else {
                continue;
            };
            let Some(low) = derived(&src, &high, Plant::None).and_then(|s| try_model(&s)) else {
                continue;
            };
            take(&format!("{what} {seed}"), &low, &high, &b);
        }
    }
    (pairs, wrong, forms)
}

#[test]
fn checks_verify_leaves_to_the_refinement_hold_of_the_model() {
    let (pairs, wrong, forms) = differential(24);
    assert!(wrong.is_empty(), "{wrong:#?}");
    let [rules, always, step, precedes, live] = forms;
    eprintln!("{pairs} pairs: left to the refinement {rules} rules, {always} always, {step} stable or unchanged, {precedes} precedes, {live} eventually or leads_to; each holds of L");
    assert!(pairs >= 40, "only {pairs} pairs");
    assert!(
        rules >= 10 && always + step + precedes >= 10 && live >= 3,
        "{forms:?}"
    );
}

/// The plant: a comparison by column name, not by the var the mapping reads. On swap.rdra,
/// whose columns are mapped crosswise, it leaves to the refinement a rule this model breaks, and
/// the differential finds it.
#[test]
fn a_comparison_by_column_name_is_caught() {
    let (_, wrong, _) = differential(0);
    assert!(wrong.is_empty(), "{wrong:#?}");
    let (_, wrong, _) =
        crate::lifecycle::planted::dropping("refines_same_by_name", || differential(0));
    assert!(
        wrong
            .iter()
            .any(|w| w.starts_with("swap.rdra: Forbidden_Order_0")),
        "{wrong:#?}"
    );
}

/// Writes the lines to the file `RDRA_LEAN_REFINES` names.
#[test]
#[ignore = "writes the input of scripts/check-lean-refines.sh"]
fn dump_refinement_pairs() {
    let path = std::env::var("RDRA_LEAN_REFINES").expect("RDRA_LEAN_REFINES names the output");
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).expect("the output"));
    let mut skipped = std::collections::BTreeMap::<String, usize>::new();
    let (mut written_lines, mut refining, mut failing, mut planted_failing) = (0, 0, 0, 0);
    // `H`'s safety properties transferred, and its liveness properties transferred.
    let (mut props_moved, mut live_moved) = (0, 0);
    // Pairs with an invariant, those z3 ran on, and those it establishes for any number of rows.
    let (mut invariants, mut proved, mut by_z3) = (0, 0, 0);
    // A planted fault of the Rust code for the comparison to find (`RDRA_LEAN_REFINES_PLANT`,
    // as `planted::dropped` names it), applied to every pair.
    let plant = std::env::var("RDRA_LEAN_REFINES_PLANT").ok();
    let mut take = |name: &str,
                    low: &SemanticModel,
                    high: &SemanticModel,
                    b: &Bounds,
                    planted: bool,
                    prove: bool| {
        let got = match &plant {
            Some(p) => crate::lifecycle::planted::dropping(p, || line(name, low, high, b, prove)),
            None => line(name, low, high, b, prove),
        };
        match got {
            Ok(v) => {
                writeln!(out, "{v}").expect("a line");
                written_lines += 1;
                let n = |k: &str| v["rust"][k].as_array().map_or(0, Vec::len);
                props_moved += n("propTransferred");
                if !v["invariant"].is_null() {
                    invariants += 1;
                }
                if !v["rust"]["inv"]["z3"].is_null() {
                    proved += 1;
                    by_z3 += usize::from(v["rust"]["inv"]["z3"]["refines"] == true);
                }
                live_moved += n("live") + n("liveChanging");
                match v["rust"]["refines"].as_bool() == Some(true) {
                    true => refining += 1,
                    false => {
                        failing += 1;
                        planted_failing += usize::from(planted);
                    }
                }
            }
            Err(why) => *skipped.entry(why).or_default() += 1,
        }
    };
    for (name, low, high) in written() {
        for b in [bounds(1, 5), bounds(2, 3)] {
            let b = holding_constants(&b, &[&low, &high]);
            let at = format!("{name} at {} instances, int max {}", b.instances, b.int_max);
            take(&at, &low, &high, &b, false, true);
        }
    }
    let mut unbuilt = 0;
    let seeds =
        std::env::var("RDRA_LEAN_REFINES_SEEDS").map_or(120, |n| n.parse().expect("a count"));
    for (what, gen) in [
        ("random", gen::model as fn(u64) -> _),
        ("keyed", gen::keyed_model),
        ("variant", gen::variant_model),
        ("prop", gen::prop_model),
    ] {
        for seed in 0..seeds {
            let (src, b) = gen(seed);
            let Some(high) = try_model(&src) else {
                continue;
            };
            for (plant, label) in [
                (Plant::None, ""),
                (Plant::Step, " step plant"),
                (Plant::Stutter, " stutter plant"),
                (Plant::Variant, " variant plant"),
                (Plant::Invariant, " invariant plant"),
            ] {
                // A third of the clean pairs: the drawn models refine, and the plants are rarer.
                // A sixth for the variant's plant, whose pairs refine as the clean ones do.
                if matches!(plant, Plant::None) && seed % 3 != 0
                    || matches!(plant, Plant::Variant) && seed % 6 != 1
                    || matches!(plant, Plant::Invariant) && seed % 6 != 2
                {
                    continue;
                }
                let Some(low_src) = derived(&src, &high, plant) else {
                    continue;
                };
                let Some(low) = try_model(&low_src) else {
                    unbuilt += 1;
                    continue;
                };
                let b = holding_constants(&b, &[&low, &high]);
                take(
                    &format!("{what} {seed}{label}"),
                    &low,
                    &high,
                    &b,
                    !matches!(plant, Plant::None),
                    // z3 on the clean pairs of every other kept seed, and on every pair whose
                    // invariant is planted.
                    matches!(plant, Plant::Invariant)
                        || matches!(plant, Plant::None) && seed % 2 == 0,
                );
            }
        }
    }
    eprintln!("{written_lines} pairs written, {refining} refine, {failing} fail ({planted_failing} planted); {unbuilt} derived models do not build; {props_moved} always, stable, unchanged or precedes transferred, {live_moved} eventually or leads_to; {invariants} with an invariant, z3 on {proved}, which establishes {by_z3} for any number of rows");
    for (why, n) in &skipped {
        eprintln!("  skipped {n}: {why}");
    }
    assert!(written_lines >= 60, "only {written_lines} pairs written");
    assert!(
        refining >= 20 && planted_failing >= 20,
        "{refining} refine, {planted_failing} planted fail"
    );
    assert!(
        props_moved >= 20 && live_moved >= 20,
        "{props_moved} safety properties transferred, {live_moved} liveness properties"
    );
}
