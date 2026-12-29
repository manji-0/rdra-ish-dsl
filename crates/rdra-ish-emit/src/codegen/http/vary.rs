//! A call with values unlike each other. The traces take the smallest values that reach each
//! pattern, so two fields often hold the same one, and one that a handler ignores or swaps goes
//! unseen. [`Machine`] says what the functions do with any value.

use rdra_ish_core::SemanticModel;

use super::super::conformance::fuzzed;
use super::super::ir::{Assigned, Field, FieldType, FnDecl, OutKind, RowIds, Scalar};
use super::machine::{Machine, Verdict, NULL};
use super::plan::{Goes, Plan};
use super::walk::{self, clashes, Step};

/// The most calls to try as the start of one.
const STARTS: usize = 40;

/// The one of `steps`, calls that the model runs, that has the most of its values changed to ones
/// unlike the others of the request, with the values.
pub(super) fn varied<'a>(
    model: &SemanticModel,
    machine: &Machine<'a>,
    plan: &Plan<'_>,
    steps: &[&Step<'a>],
) -> Option<Step<'a>> {
    let wanted = (plan.args.iter()).filter(|(_, goes)| *goes == Goes::Sent);
    let wanted = wanted.count();
    let mut best: Option<(usize, Step<'a>)> = None;
    for step in (steps.iter()).filter(|s| s.refused.is_none()).take(STARTS) {
        let step = walk::beside(model, machine, step, true);
        let (n, step) = vary(model, machine, plan, step);
        if best.as_ref().is_none_or(|(most, _)| n > *most) {
            best = Some((n, step));
        }
        if n == wanted {
            break;
        }
    }
    best.filter(|(n, _)| *n > 0).map(|(_, step)| step)
}

/// `step` with each value that the request carries changed, where one is found that the call runs
/// with, and how many are.
fn vary<'a>(
    model: &SemanticModel,
    machine: &Machine<'a>,
    plan: &Plan<'_>,
    mut step: Step<'a>,
) -> (usize, Step<'a>) {
    let runs = |step: &Step<'_>, args: &[String]| {
        super::is_read(machine, plan, args)
            && match walk::run(machine, step.method, &step.rows, args) {
                Verdict::Runs(after) => clashes(model, machine, &after).is_none(),
                _ => false,
            }
    };
    let mut changed = 0;
    let rows = &machine.fns(plan.method)[0].rows;
    for (r, row) in rows.iter().enumerate() {
        if plan.args[r].1 != Goes::Sent {
            continue;
        }
        // Two rows of one entity: the call names one for both, and the row beside it is another.
        let same = (0..rows.len()).any(|other| {
            other != r && rows[other].entity == row.entity && step.args[other] == step.args[r]
        });
        let others = step.rows.iter().filter(|of| {
            same && machine.port.entities[of.entity].entity == row.entity
                && machine.key(of) != step.args[r]
        });
        let with = |of| {
            let mut args = step.args.clone();
            args[r] = machine.key(of);
            args
        };
        let found = others.map(with).find(|args| runs(&step, args));
        changed += usize::from(!same || found.is_some());
        step.args = found.unwrap_or(step.args);
    }
    for (k, input) in plan.method.inputs.iter().enumerate() {
        let i = rows.len() + k;
        if plan.args[i].1 != Goes::Sent {
            continue;
        }
        let ids = ids(machine, plan, &input.name);
        let fraction = fraction(machine, plan, &input.name);
        let with = |(k, fraction): (usize, &str)| {
            let mut args = step.args.clone();
            let whole = match ids {
                // The slots whose ids keep the limits of the column.
                Some(ids) => ids.at(k % 10),
                None => fuzzed(machine.domain, &input.ty, &input.limit, k),
            };
            args[i] = match format!("{whole}{fraction}") {
                text if (input.limit.as_ref()).is_none_or(|l| l.takes(&text)) => text,
                _ => whole,
            };
            args
        };
        let unlike = |args: &Vec<String>, any: bool| {
            let sent = (0..i).filter(|other| plan.args[*other].1 == Goes::Sent);
            args[i] != step.args[i]
                && args[i] != NULL
                && (any || sent.into_iter().all(|other| args[other] != args[i]))
        };
        // A Bool has no value unlike each other one.
        let found = [false, true].into_iter().find_map(|any| {
            let tries = (3..60)
                .map(|k| (k, fraction))
                .chain((3..60).map(|k| (k, "")));
            let tries = tries.map(with).filter(|args| unlike(args, any));
            { tries }.find(|args| runs(&step, args))
        });
        changed += usize::from(found.is_some());
        step.args = found.unwrap_or(step.args);
    }
    (changed, step)
}

/// The columns that an input is written to, with the type of their row.
fn written<'m>(
    machine: &'m Machine<'_>,
    plan: &'m Plan<'_>,
    input: &'m str,
) -> impl Iterator<Item = (&'m str, &'m Field)> {
    let of_fn = move |f: &'m FnDecl| {
        let rows = f.outputs.iter().filter_map(|o| match &o.kind {
            OutKind::Row { ty, fields, .. } => Some((ty.as_str(), fields)),
            OutKind::Deleted { .. } => None,
        });
        rows.flat_map(move |(ty, fields)| {
            let given = move |a: &Assigned| matches!(a, Assigned::Input { input: i, .. } if f.inputs[*i].name == input);
            (fields.iter().filter(move |(_, a)| given(a))).map(move |(column, _)| (ty, column))
        })
    };
    machine.fns(plan.method).into_iter().flat_map(of_fn)
}

/// The ids of the rows an input gives the key of; `None` for any other input.
fn ids(machine: &Machine<'_>, plan: &Plan<'_>, input: &str) -> Option<RowIds> {
    let (ty, column) = written(machine, plan, input).next()?;
    let e = (machine.port.entities.iter()).find(|e| super::is_row_type(machine.domain, e, ty))?;
    let part = e.key.parts.iter().position(|p| p.wire == column.wire)?;
    let ids = match e.key.parts.len() {
        1 => &e.ids,
        _ => e.part_ids.get(part)?,
    };
    matches!(ids, RowIds::From(..)).then_some(*ids)
}

/// The digits after the point that every column an input is written to keeps: none for one that is
/// no `Money` or `Decimal`, or whose columns do not say.
fn fraction(machine: &Machine<'_>, plan: &Plan<'_>, input: &str) -> &'static str {
    let scale = written(machine, plan, input).map(|(_, column)| {
        let decimal = matches!(
            column.ty,
            FieldType::Scalar(Scalar::Money | Scalar::Decimal)
        );
        column.detail.scale.filter(|_| decimal).unwrap_or(0)
    });
    match scale.min() {
        None | Some(0) => "",
        Some(1) => ".5",
        Some(_) => ".25",
    }
}
