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
//! in each form. Lean explores both models by `Model.succ` and must decide the same; it takes
//! the high-level model's liveness verdicts as given, the deep embedding having no temporal
//! properties.
//!
//! The pairs are the hand-written ones of `crates/rdra-ish-cli/tests/fixtures/refines` and the
//! sample `samples/formal-verification/refines_order*.rdra`, and pairs drawn from the random
//! models of `gen.rs`: the low-level model is the drawn one with a column `rf` added to entity
//! `A` and a use case `RfStep` that moves it, a stutter, and maps everything else to itself,
//! with the variant `A.rf == r0`, which `RfStep` lowers. Three faults are planted in copies of
//! it: a mapped `transitions` arm that writes another value, `RfStep` moving a mapped column as
//! well, and the variant `A.rf == r1`, which `RfStep` raises.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;

use serde_json::{json, Value};

use super::{bounds, gen, repo_root, try_model, Bounds, MOST_STATES};
use crate::lifecycle::refines::{FailureKind, HighVerdict, LiveForm, Pair};
use crate::lifecycle::types::VarKind;
use crate::lifecycle::Caps;
use crate::model::{CmpOpModel, EffectValue, RefinesLow, SemanticModel, TemporalExpr, TemporalRhs};
use crate::semref::{Col, RefModel, Ty};

/// A value of a comparison in the deep model's JSON, read against the column's type.
fn deep_val(c: &Col, v: &EffectValue) -> Result<Value, String> {
    Ok(match (&c.ty, v) {
        (_, EffectValue::Null) => json!("null"),
        (_, EffectValue::Present) => json!("present"),
        (_, EffectValue::Bool(b)) => json!({ "bool": { "b": b } }),
        (_, EffectValue::Int(n)) => json!({ "int": { "n": n } }),
        (Ty::Enum(vs) | Ty::Variation(vs), EffectValue::EnumVariant(name)) => {
            let found = (vs.iter().find(|v| *v == name))
                .or_else(|| vs.iter().find(|v| v.eq_ignore_ascii_case(name)))
                .ok_or("a variant value outside its column")?;
            json!({ "enum": { "name": found } })
        }
        _ => return Err("a variant value of another type".into()),
    })
}

/// A condition of `.variant(...)` on rows with the columns `cols` as the deep model's `Expr`: written
/// apart from the build, from the condition as the model reads it.
fn deep_cond(cols: &[Col], x: &TemporalExpr) -> Result<Value, String> {
    Ok(match x {
        TemporalExpr::Not(e) => json!({ "not": { "e": deep_cond(cols, e)? } }),
        TemporalExpr::And(a, b) => {
            json!({ "and": { "a": deep_cond(cols, a)?, "b": deep_cond(cols, b)? } })
        }
        TemporalExpr::Or(a, b) => {
            json!({ "or": { "a": deep_cond(cols, a)?, "b": deep_cond(cols, b)? } })
        }
        TemporalExpr::Atom(a) => {
            let index = |name: &str| {
                (cols.iter())
                    .position(|c| c.name == name && c.ty != Ty::Unread)
                    .ok_or_else(|| "a variant column with no variable".to_string())
            };
            let col = index(&a.column)?;
            let op = match a.op {
                CmpOpModel::Eq | CmpOpModel::In => "eq",
                CmpOpModel::Ne | CmpOpModel::NotIn => "ne",
                CmpOpModel::Lt => "lt",
                CmpOpModel::Le => "le",
                CmpOpModel::Gt => "gt",
                CmpOpModel::Ge => "ge",
            };
            let rhs = match &a.rhs {
                TemporalRhs::Value(v) => json!({ "lit": { "v": deep_val(&cols[col], v)? } }),
                TemporalRhs::IntLit(n) => json!({ "lit": { "v": { "int": { "n": n } } } }),
                TemporalRhs::Values(vs) => {
                    let vs: Vec<Value> = (vs.iter())
                        .map(|v| deep_val(&cols[col], v))
                        .collect::<Result<_, _>>()?;
                    json!({ "set": { "isIn": a.op == CmpOpModel::In, "vs": vs } })
                }
                TemporalRhs::Column { column, .. } => json!({ "col": { "i": index(column)? } }),
            };
            json!({ "atom": { "a": { "col": col, "op": op, "rhs": rhs } } })
        }
    })
}

/// The most states of a pair's low-level model: Lean's search and check hold states in lists,
/// whose lookups make them quadratic in the states, and a few drawn models of 2000 states
/// took most of the comparison's time.
const MOST_PAIR_STATES: usize = 400;

/// The line of the pair `low` (whose block names `high`) at `b`, or why it has none.
fn line(
    name: &str,
    low: &SemanticModel,
    high: &SemanticModel,
    b: &Bounds,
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
    let (dl, dh) = (rl.to_deep_json(low)?, rh.to_deep_json(high)?);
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
    let t = pair.transfer(&out, Caps::new(usize::MAX, MOST_STATES));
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
    let side = out.live.as_ref();
    let live_holds: Vec<&str> = (t.live.iter())
        .filter(|c| c.verdict == HighVerdict::Holds)
        .map(|c| c.name.as_str())
        .collect();
    let live_in = |form: LiveForm| -> Vec<&str> {
        (t.live_transferred())
            .filter(|(_, f)| *f == form)
            .map(|(c, _)| c.name.as_str())
            .collect()
    };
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
            "deadlockFree": side.map(|s| s.stuck.is_none()),
            "liveHolds": live_holds,
            "live": live_in(LiveForm::WfNext),
            "liveChanging": live_in(LiveForm::Changing),
        },
        "variant": variant,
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
        Plant::None | Plant::Variant => {}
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
    Some(low)
}

#[derive(Clone, Copy)]
enum Plant {
    None,
    Step,
    Stutter,
    Variant,
}

/// Writes the lines to the file `RDRA_LEAN_REFINES` names.
#[test]
#[ignore = "writes the input of scripts/check-lean-refines.sh"]
fn dump_refinement_pairs() {
    let path = std::env::var("RDRA_LEAN_REFINES").expect("RDRA_LEAN_REFINES names the output");
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).expect("the output"));
    let mut skipped = std::collections::BTreeMap::<String, usize>::new();
    let (mut written_lines, mut refining, mut failing, mut planted_failing) = (0, 0, 0, 0);
    let mut take =
        |name: &str, low: &SemanticModel, high: &SemanticModel, b: &Bounds, planted: bool| {
            match line(name, low, high, b) {
                Ok(v) => {
                    writeln!(out, "{v}").expect("a line");
                    written_lines += 1;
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
            let at = format!("{name} at {} instances, int max {}", b.instances, b.int_max);
            take(&at, &low, &high, &b, false);
        }
    }
    let mut unbuilt = 0;
    let seeds =
        std::env::var("RDRA_LEAN_REFINES_SEEDS").map_or(120, |n| n.parse().expect("a count"));
    for (what, gen) in [
        ("random", gen::model as fn(u64) -> _),
        ("keyed", gen::keyed_model),
        ("variant", gen::variant_model),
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
            ] {
                // A third of the clean pairs: the drawn models refine, and the plants are rarer.
                // A sixth for the variant's plant, whose pairs refine as the clean ones do.
                if matches!(plant, Plant::None) && seed % 3 != 0
                    || matches!(plant, Plant::Variant) && seed % 6 != 1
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
                take(
                    &format!("{what} {seed}{label}"),
                    &low,
                    &high,
                    &b,
                    !matches!(plant, Plant::None),
                );
            }
        }
    }
    eprintln!("{written_lines} pairs written, {refining} refine, {failing} fail ({planted_failing} planted); {unbuilt} derived models do not build");
    for (why, n) in &skipped {
        eprintln!("  skipped {n}: {why}");
    }
    assert!(written_lines >= 60, "only {written_lines} pairs written");
    assert!(
        refining >= 20 && planted_failing >= 20,
        "{refining} refine, {planted_failing} planted fail"
    );
}
