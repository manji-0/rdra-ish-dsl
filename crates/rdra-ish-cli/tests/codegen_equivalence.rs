//! The generated transition functions do what the transition system does, on every
//! `samples.txt` root that `check` passes. BFS explores the system at `Bounds::STATES`, and
//! for each move of a use case the generator printed:
//!
//! - **Forward.** A function exists for the source states of the bound rows; its conditions
//!   hold on the pre-state; none of its argument checks fails; and every column it writes
//!   that the system tracks holds, in the successor, what the function writes (the tag, a
//!   literal, null, an unchanged value, or a value for an input).
//! - **Converse.** A function over one existing row allows no move BFS does not make: in
//!   every reached state, on every present row in the function's source state whose
//!   conditions and checks hold, the system has a move of that action on that row.
//!
//! - **Events.** A raise marks, in the successor, the row whose id the event carries.
//! - **Keys and run marks.** A key the function sets from a parent or a run mark names, in
//!   the successor, the slot BFS bound; a mark the step leaves holds the step in the run var.
//! - **Related rows.** A `.has` / `.none` condition ranges over every present row of the
//!   entity, and a key between two rows holds when the child's owner var names the parent.
//! - **Rule checks.** No row of a reached state breaks a rule of its type's validator.
//!
//! The printers print this IR, and `codegen_builds.rs` compiles what they print. The
//! evaluator it reads the functions' conditions with (`codegen::conformance::eval`) is the one
//! the conformance traces pick each move's function with.

mod codegen_cases;

use std::collections::HashSet;

use codegen_cases::{
    check_passes, clocked, column_var, enum_name, explore, matching, past_the_clock, pick,
    row_slots, samples, type_name, Explored, Rows,
};
use rdra_ish_core::lifecycle::{
    ActId, ActionOrigin, Domain, GuardWhy, ParamRole, StateSlice, Value, VarKind,
};
use rdra_ish_emit::codegen::ir::{Adapt, Amount, Assigned, Lit, OutKind};

/// Whether two vars hold the same value, read through their domains: a copy writes a column
/// of another var, which may hold null where the source does not.
fn same_value(
    ts: &rdra_ish_core::lifecycle::TransitionSystem,
    a: rdra_ish_core::lifecycle::VarId,
    x: Value,
    b: rdra_ish_core::lifecycle::VarId,
    y: Value,
) -> bool {
    let (da, db) = (&ts.var(a).domain, &ts.var(b).domain);
    if da == db {
        return x == y;
    }
    match (da.name(x), db.name(y)) {
        (Some(m), Some(n)) => return m == n,
        (None, None) => {}
        _ => return false,
    }
    match (da.truth(x), db.truth(y)) {
        (Some(m), Some(n)) => return m == n,
        (None, None) => {}
        _ => return false,
    }
    da.number(x) == db.number(y)
}

#[test]
fn functions_agree_with_the_transition_system() {
    let mut checked_moves = 0usize;
    let mut checked_rows = 0usize;
    let mut checked_rules = 0usize;
    let mut checked_keys = 0usize;
    let mut checked_events = 0usize;
    let mut failures: Vec<String> = Vec::new();
    // The dates of `sets` lines, which no sample moves by every kind of line.
    let dates = ["moved_times", "moved_days", "derived_times", "derived_days"]
        .map(|name| format!("crates/rdra-ish-cli/tests/fixtures/codegen/{name}.rdra"));
    for sample in samples().into_iter().chain(dates) {
        if !check_passes(&sample) {
            continue;
        }
        let Explored {
            model, domain, run, ..
        } = explore(&sample);
        let ts = &run.system;
        for edge in run.edges() {
            let (act, params) = run.step(edge);
            let action = &ts.actions()[act.index()];
            let ActionOrigin::UseCase { .. } = action.origin else {
                continue;
            };
            if domain.skipped.iter().any(|s| s.action == action.name) {
                continue;
            }
            let pre = &run.states.at(edge.from as usize);
            let post = &run.states.at(edge.to as usize);
            let f = match pick(&domain, &model, ts, action, params, pre, post) {
                Ok(f) => f,
                Err(why) => {
                    failures.push(format!("{sample}: {why}"));
                    continue;
                }
            };
            checked_moves += 1;
            let slots = row_slots(ts, action, params, f);
            // The function's own rows, with the rows its quantifiers bind.
            let before = Rows::new(
                ts,
                &model,
                pre,
                slots.clone(),
                f.elems.iter().map(|e| e.entity.clone()).collect(),
            );
            let before = clocked(ts, f, before, pre);
            for c in &f.conditions {
                if before.eval(&c.expr) == Some(false) {
                    failures.push(format!(
                        "{sample}: BFS runs {} where its function rejects it by {}",
                        f.name, c.id
                    ));
                }
            }
            if !before.checks_pass(f) {
                failures.push(format!(
                    "{sample}: BFS runs {} where its function's argument checks fail",
                    f.name
                ));
            }
            // The rows an event is raised on: the raised var of each holds true.
            for event in &f.raises {
                for (field, _) in &event.ids {
                    let Some(e) = ts.entity_ids().find(|e| ts.entity(*e).id == field.entity) else {
                        continue;
                    };
                    let raised = ts.var_ids().find(|v| {
                        matches!(&ts.var(*v).kind, VarKind::Raised { entity, event: ev, handler: None }
                            if *entity == e && type_name(ev) == event.ty)
                    });
                    let Some(p) = action.params.iter().position(|q| q.entity == e) else {
                        continue;
                    };
                    checked_events += 1;
                    let slot = usize::from(params[p]);
                    if raised.map(|v| post.get(ts, v, slot)) != Some(Value::TRUE) {
                        failures.push(format!(
                            "{sample}: {} raises {} on {} but BFS marks no row",
                            f.name, event.ty, field.entity
                        ));
                    }
                }
            }
            // The marks the step leaves: the run var of each row holds the step.
            for mark in &f.marks_out {
                let e = action.params[mark.param].entity;
                let slot = usize::from(params[mark.param]);
                let run = ts.var_ids().find(|v| {
                    matches!(&ts.var(*v).kind, VarKind::Run { entity, usecase }
                        if *entity == e && *usecase == f.usecase)
                });
                let got = run.map(|v| post.get(ts, v, slot));
                if got != Some(Value(mark.step)) {
                    failures.push(format!(
                        "{sample}: {} leaves the mark of {} at {:?}, the function at step {}",
                        f.name,
                        ts.entity(e).id,
                        got,
                        mark.step
                    ));
                }
            }
            for out in &f.outputs {
                let e = action.params[out.param].entity;
                let entity = ts.entity(e).id.clone();
                let slot = usize::from(params[out.param]);
                let at = |column: &str, state: &StateSlice| {
                    column_var(ts, &entity, column).map(|v| (v, state.get(ts, v, slot)))
                };
                match &out.kind {
                    OutKind::Deleted { .. } => {
                        if post.get(ts, ts.entity(e).exists, slot) != Value::DELETED {
                            failures.push(format!("{sample}: {} deletes no row", f.name));
                        }
                    }
                    OutKind::Row {
                        tag,
                        fields,
                        always_null,
                        ..
                    } => {
                        if let Some((column, value)) = tag {
                            let got = at(column, post).and_then(|(v, x)| enum_name(ts, v, x));
                            if got.as_deref() != Some(value.wire.as_str()) {
                                failures.push(format!(
                                    "{sample}: {} leaves {entity}.{column} at {got:?}, the function at {}",
                                    f.name, value.wire
                                ));
                            }
                        }
                        for (target, assigned) in fields {
                            let owner_var = |column: &str| {
                                ts.var_ids().find(|v| match &ts.var(*v).kind {
                                    VarKind::Owner { child, fk, .. } => {
                                        *child == e
                                            && model
                                                .foreign_key(*fk)
                                                .columns
                                                .iter()
                                                .any(|(c, _)| c == column)
                                    }
                                    _ => false,
                                })
                            };
                            let owner_is = |q: usize| match owner_var(target.wire.as_str()) {
                                None => true,
                                Some(v) => {
                                    ts.var(v).domain.slot(post.get(ts, v, slot)) == Some(params[q])
                                }
                            };
                            let key_parent = match assigned {
                                Assigned::ParentId { row: r, .. } => f.rows[*r].param,
                                Assigned::MarkId { mark, .. } => Some(f.marks_in[*mark].param),
                                Assigned::EventId { param, .. } => Some(*param),
                                _ => None,
                            };
                            if let Some(q) = key_parent {
                                checked_keys += 1;
                                if !owner_is(q) {
                                    failures.push(format!(
                                        "{sample}: {} links {entity}.{} to another row than BFS",
                                        f.name, target.wire
                                    ));
                                }
                                continue;
                            }
                            // A key the function leaves or makes null: the owner var is unlinked.
                            if matches!(assigned, Assigned::Null) {
                                if let Some(key) = owner_var(target.wire.as_str()) {
                                    checked_keys += 1;
                                    if post.get(ts, key, slot) != Value::NULL {
                                        failures.push(format!(
                                            "{sample}: {} leaves {entity}.{} null, BFS links it",
                                            f.name, target.wire
                                        ));
                                    }
                                    continue;
                                }
                            }
                            let Some((var, got)) = at(&target.wire, post) else {
                                continue;
                            };
                            // No var holds a calculated number: `codegen_differential` runs it.
                            let calculated = |a: &Amount| match a {
                                Amount::Local(_) => true,
                                Amount::Field { field, .. } => field.derived.is_some(),
                                _ => false,
                            };
                            let ok = match assigned {
                                Assigned::From { field, .. } if field.derived.is_some() => true,
                                Assigned::SumOf { base, amount, .. }
                                    if calculated(base) || calculated(amount) =>
                                {
                                    true
                                }
                                Assigned::Lit { lit, .. } => match lit {
                                    Lit::Enum { value, .. } => {
                                        enum_name(ts, var, got).as_deref()
                                            == Some(value.wire.as_str())
                                    }
                                    Lit::Bool(b) => ts.var(var).domain.truth(got) == Some(*b),
                                    Lit::Int(n) => ts.var(var).domain.number(got) == Some(*n),
                                },
                                Assigned::Null => got == Value::NULL,
                                Assigned::Switch { arms, .. } => {
                                    let from = at(&target.wire, pre)
                                        .and_then(|(v, x)| enum_name(ts, v, x));
                                    let to = arms
                                        .iter()
                                        .find(|(f, _)| Some(&f.wire) == from.as_ref())
                                        .map(|(_, t)| t.wire.clone());
                                    to.is_some() && to == enum_name(ts, var, got)
                                }
                                Assigned::From {
                                    row: r,
                                    field,
                                    adapt,
                                } => match adapt {
                                    Adapt::AbsentNull => got == Value::NULL,
                                    // The source row's column as the pre-state holds it: the
                                    // row's own, or another row's for a copy.
                                    _ => {
                                        let (source, source_slot) = &slots[*r];
                                        column_var(ts, source, &field.wire).is_some_and(|v| {
                                            same_value(
                                                ts,
                                                v,
                                                pre.get(ts, v, *source_slot),
                                                var,
                                                got,
                                            )
                                        })
                                    }
                                },
                                // The source row's number in the pre-state, plus `k`.
                                Assigned::Sum { row: r, field, k } => {
                                    let (source, source_slot) = &slots[*r];
                                    let d = &ts.var(var).domain;
                                    column_var(ts, source, &field.wire).is_some_and(|v| {
                                        let before =
                                            ts.var(v).domain.number(pre.get(ts, v, *source_slot));
                                        before.map(|n| n + k) == d.number(got)
                                    })
                                }
                                // Two numbers added or subtracted: a row's in the pre-state, or the
                                // value the step gives a new row.
                                Assigned::SumOf {
                                    base,
                                    amount,
                                    minus,
                                } => {
                                    let read = |entity: &str, column: &str, s, state| {
                                        let v = column_var(ts, entity, column)?;
                                        let state: &StateSlice = state;
                                        ts.var(v).domain.number(state.get(ts, v, s))
                                    };
                                    let value = |of: &Amount| {
                                        match of {
                                        Amount::Number(n) => Some(*n),
                                        Amount::Field { row, field } => {
                                            let (source, source_slot) = &slots[*row];
                                            read(source, &field.wire, *source_slot, pre)
                                        }
                                        Amount::Input(i) => f.outputs.iter().find_map(|o| {
                                            let OutKind::Row { fields, .. } = &o.kind else {
                                                return None;
                                            };
                                            let (to, _) = fields.iter().find(|(_, a)| {
                                                matches!(a, Assigned::Input { input, .. } if input == i)
                                            })?;
                                            let e = action.params[o.param].entity;
                                            let s = usize::from(params[o.param]);
                                            read(&ts.entity(e).id, &to.wire, s, post)
                                        }),
                                        Amount::Local(_) | Amount::Written { .. } => None,
                                    }
                                    };
                                    let (before, by) = (value(base), value(amount));
                                    let after = ts.var(var).domain.number(got);
                                    before.zip(by).zip(after).is_some_and(|((n, by), after)| {
                                        after == if *minus { n - by } else { n + by }
                                    })
                                }
                                Assigned::Input { input, .. } => match ts.var(var).domain {
                                    Domain::Nullable if !f.inputs[*input].nullable => {
                                        got == Value::PRESENT
                                    }
                                    _ => true,
                                },
                                Assigned::ParentId { .. }
                                | Assigned::MarkId { .. }
                                | Assigned::EventId { .. }
                                | Assigned::Derived { .. } => true,
                                // The mark of a date; `codegen_differential` runs a number.
                                Assigned::Local { name, .. } => {
                                    let date = f.dates.iter().find(|d| d.name == *name);
                                    let left = ts.var(var).domain.number(got);
                                    date.and_then(|d| before.date(d))
                                        .is_none_or(|(line, from)| {
                                            from.map(|n| n + line.marks) == left
                                                || ts.var(var).domain == Domain::Nullable
                                        })
                                }
                                Assigned::Written { .. } => false,
                            };
                            if !ok {
                                failures.push(format!(
                                    "{sample}: {} writes {entity}.{} as {assigned:?}, BFS leaves {got:?}",
                                    f.name, target.wire
                                ));
                            }
                        }
                        for column in always_null {
                            if let Some((_, got)) = at(column, post) {
                                if got != Value::NULL {
                                    failures.push(format!(
                                        "{sample}: {} leaves {entity}.{column} non-null where the type keeps it null",
                                        f.name
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }

        // Rule checks: no row of a reached state breaks a rule of its type's validator,
        // since `check` passed and so no reachable state breaks a rule.
        for v in &domain.validators {
            let Some(e) = ts.entity_ids().find(|e| ts.entity(*e).id == v.entity) else {
                continue;
            };
            for state in &run.states {
                for slot in 0..ts.slots(e) {
                    if !state.is_present(ts, e, slot) {
                        continue;
                    }
                    let rows = Rows::new(
                        ts,
                        &model,
                        &state,
                        vec![(v.entity.clone(), slot)],
                        Vec::new(),
                    );
                    if let Some((tag, value)) = &v.row.state {
                        let holds = rows
                            .get(0, tag)
                            .and_then(|(var, x)| enum_name(ts, var, x))
                            .is_some_and(|name| name == *value);
                        if !holds {
                            continue;
                        }
                    }
                    checked_rules += v.rules.len();
                    for rule in &v.rules {
                        if rows.eval(&rule.expr) == Some(false) {
                            failures.push(format!(
                                "{sample}: {} reports {} on a row of a reached state",
                                v.ty, rule.name
                            ));
                        }
                    }
                }
            }
        }

        // Converse: a function over one existing row allows no move BFS lacks.
        // A complete run can hold far more edges than states, so the lookup is a set
        // built once, not a walk of every edge for every candidate row.
        if !run.complete {
            continue;
        }
        let mut taken: HashSet<(u32, ActId, u8)> = HashSet::new();
        for edge in run.edges() {
            let (a, p) = run.step(edge);
            if p.len() == 1 {
                taken.insert((edge.from, a, p[0]));
            }
        }
        for f in &domain.fns {
            let Some((act, action)) = ts
                .action_ids()
                .map(|a| (a, &ts.actions()[a.index()]))
                .find(|(_, a)| a.name == f.action)
            else {
                continue;
            };
            // A step with a run guard is excluded: "no mark yet" is an obligation of
            // the code that stores the marks, not something the function checks.
            if action.params.len() != 1
                || action.params[0].role != ParamRole::Existing
                || f.rows.len() != 1
                || action
                    .guards
                    .iter()
                    .any(|g| matches!(g.why, GuardWhy::Run { .. }))
            {
                continue;
            }
            let e = action.params[0].entity;
            let entity = ts.entity(e).id.clone();
            for (at, state) in run.states.iter().enumerate() {
                for slot in 0..ts.slots(e) {
                    if !state.is_present(ts, e, slot) {
                        continue;
                    }
                    let rows = Rows::new(
                        ts,
                        &model,
                        &state,
                        vec![(entity.clone(), slot)],
                        f.elems.iter().map(|e| e.entity.clone()).collect(),
                    );
                    if matching(std::slice::from_ref(f), &f.action, &rows).is_empty() {
                        continue;
                    }
                    let allowed = f
                        .conditions
                        .iter()
                        .all(|c| rows.eval(&c.expr) != Some(false))
                        && rows.checks_pass(f);
                    if !allowed {
                        continue;
                    }
                    if past_the_clock(ts, f, &clocked(ts, f, rows, &state)) {
                        continue;
                    }
                    checked_rows += 1;
                    let moved = taken.contains(&(at as u32, act, slot as u8));
                    if !moved {
                        failures.push(format!(
                            "{sample}: {} allows a run on {entity}#{slot} in a state where BFS makes none",
                            f.name
                        ));
                    }
                }
            }
        }
    }
    failures.sort();
    failures.dedup();
    assert!(
        failures.is_empty(),
        "{} disagreement(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(checked_moves > 1000, "checked only {checked_moves} moves");
    assert!(
        checked_rules > 1000,
        "checked only {checked_rules} rule checks"
    );
    assert!(checked_keys > 100, "checked only {checked_keys} keys");
    assert!(
        checked_events > 100,
        "checked only {checked_events} raised events"
    );
    eprintln!(
        "checked {checked_moves} moves, {checked_rows} rows, {checked_rules} rule checks, {checked_keys} keys, and {checked_events} raised events"
    );
}
