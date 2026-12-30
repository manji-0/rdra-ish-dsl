//! A call with values unlike each other. The traces take the smallest values that reach each
//! pattern, so two fields often hold the same one, and one that a handler ignores or swaps goes
//! unseen. [`Machine`] says what the functions do with any value.

use std::rc::Rc;

use rdra_ish_core::SemanticModel;

use super::super::conformance::fuzzed;
use super::super::ir::{
    Assigned, Field, FieldType, FnDecl, Limit, OutKind, PortMethod, RowIds, Scalar,
};
use super::machine::{open, Machine, Row, Verdict, NULL};
use super::plan::{Goes, Plan};
use super::walk::{self, Step};

/// The most calls to try as the start of one.
const STARTS: usize = 40;

/// Calls like the ones of `steps`, which the model runs, with values unlike the others of the
/// request and unlike the ones of the traces. The second one gives the last fields the first
/// choice: of two fields with two values, each has the other one in turn. Where a value stays, or
/// a list has further items, a third one starts from a store with [`room`].
pub(super) fn varied<'a>(
    model: &SemanticModel,
    machine: &Machine<'a>,
    plan: &Plan<'_>,
    steps: &[&Step<'a>],
) -> Vec<Step<'a>> {
    let wanted = (plan.args.iter()).filter(|(_, goes)| *goes == Goes::Sent);
    let wanted = wanted.count();
    let starts = || (steps.iter().copied().filter(|s| s.refused.is_none())).take(STARTS);
    let most_varied = |starts: &mut dyn Iterator<Item = Step<'a>>, last_first: bool| {
        let mut best: Option<(usize, Step<'a>)> = None;
        for step in starts {
            let step = walk::beside(model, machine, &step, !last_first);
            let (n, step) = vary(model, machine, plan, step, last_first);
            if best.as_ref().is_none_or(|(most, _)| n > *most) {
                best = Some((n, step));
            }
            if n == wanted {
                break;
            }
        }
        best.filter(|(n, _)| *n > 0)
    };
    let mut out: Vec<(usize, Step<'a>)> = Vec::new();
    for last_first in [false, true] {
        out.extend(most_varied(&mut starts().cloned(), last_first));
    }
    let changed = out.iter().map(|(n, _)| *n).max().unwrap_or(0);
    if changed < wanted || plan.lines.is_some() {
        let mut roomy = starts().filter_map(|step| room(model, machine, plan, step));
        let third = most_varied(&mut roomy, false);
        out.extend(third.filter(|(n, _)| *n > changed || plan.lines.is_some() && *n == changed));
    }
    out.into_iter().map(|(_, step)| step).collect()
}

/// `step` after the same calls as in its trace, with larger numbers in those that then leave more
/// values for the request: a stock of 50 has more quantities to order than one of 1. The rows are
/// what the functions make of the calls, so they keep each rule that the functions check.
/// `None` where no number does.
fn room<'a>(
    model: &SemanticModel,
    machine: &Machine<'a>,
    plan: &Plan<'_>,
    step: &Step<'a>,
) -> Option<Step<'a>> {
    let first = plan.method.rows.len();
    let sent: Vec<(usize, Vec<String>)> = (0..plan.method.inputs.len())
        .filter(|k| plan.args[first + k].1 == Goes::Sent)
        .map(|k| (first + k, values(machine, plan.method, k)))
        .collect();
    // How many values of its inputs the call runs with, one changed at a time.
    let choice = |step: &Step<'_>| {
        let runs_with = |(i, text): (usize, &String)| {
            let mut args = step.args.clone();
            args[i].clone_from(text);
            runs(model, machine, plan, step, &args)
        };
        let each = sent
            .iter()
            .flat_map(|(i, texts)| texts.iter().map(|t| (*i, t)));
        each.filter(|v| runs_with(*v)).count()
    };
    let mut best: Option<Step<'a>> = None;
    let mut most = choice(step);
    let mut used = Vec::new();
    for (c, (method, args)) in step.before.calls.iter().enumerate() {
        let first = args.len() - method.choices.len() - method.inputs.len();
        for (k, input) in method.inputs.iter().enumerate() {
            let number = |s: &Scalar| matches!(s, Scalar::Int | Scalar::Money | Scalar::Decimal);
            if !matches!(&input.ty, FieldType::Scalar(s) if number(s)) {
                continue;
            }
            // One of its own for each input, so that a handler that takes another column is seen.
            let texts = values(machine, method, k).into_iter();
            let mut large: Vec<u32> = texts
                .filter_map(|t| t.parse().ok())
                .filter(|n| !used.contains(n))
                .collect();
            large.sort_unstable_by(|a, b| b.cmp(a));
            // The largest that the calls take: a column has a ceiling in the functions.
            let from = best.as_ref().unwrap_or(step);
            let found = large.into_iter().find_map(|n| {
                let mut with = from.clone();
                Rc::make_mut(&mut with.before).calls[c].1[first + k] = n.to_string();
                with.rows = with.before.follow(model, machine)?;
                Some((n, with))
            });
            let Some((large, with)) = found else { continue };
            let more = choice(&with);
            if more > most {
                most = more;
                used.push(large);
                best = Some(with);
            }
        }
    }
    best
}

/// Whether the call of `step` runs with `args`, sent by its request.
fn runs(
    model: &SemanticModel,
    machine: &Machine<'_>,
    plan: &Plan<'_>,
    step: &Step<'_>,
    args: &[String],
) -> bool {
    super::is_read(machine, plan, args, &[])
        && match walk::run(machine, step.method, &step.rows, args) {
            Verdict::Runs(after) => walk::stands(model, machine, &after),
            _ => false,
        }
}

/// `step` with each value that the request carries changed, where one is found that the call runs
/// with, and how many are.
fn vary<'a>(
    model: &SemanticModel,
    machine: &Machine<'a>,
    plan: &Plan<'_>,
    mut step: Step<'a>,
    last_first: bool,
) -> (usize, Step<'a>) {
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
        let found = others
            .map(with)
            .find(|args| runs(model, machine, plan, &step, args));
        changed += usize::from(!same || found.is_some());
        step.args = found.unwrap_or(step.args);
    }
    let traced = step.args.clone();
    let mut inputs: Vec<usize> = (0..plan.method.inputs.len())
        .filter(|k| plan.args[rows.len() + k].1 == Goes::Sent)
        .collect();
    if last_first {
        inputs.reverse();
    }
    // The second round is for a value that another one keeps from changing, as the end of a time
    // does its start.
    let mut left = inputs.clone();
    for _ in 0..2 {
        left.retain(|k| {
            let i = rows.len() + k;
            let tries = values(machine, plan.method, *k);
            // The fields that have had their turn keep theirs.
            let unlike = |text: &String| {
                let mut others = inputs.iter().map(|k| rows.len() + k);
                others.all(|other| {
                    other == i || step.args[other] == traced[other] || step.args[other] != *text
                })
            };
            let is_new = |text: &&String| **text != traced[i] && **text != NULL;
            let with = |text: &String| {
                let mut args = step.args.clone();
                args[i].clone_from(text);
                args
            };
            let found = (tries.iter())
                .filter(|text| is_new(text) && unlike(text))
                .map(with)
                .find(|args| runs(model, machine, plan, &step, args));
            // A Bool has no value unlike each other one: the one it has may do.
            let found = found.or_else(|| {
                let alike = !unlike(&step.args[i]);
                let any = (tries.iter()).filter(|text| alike && is_new(text));
                any.map(with)
                    .find(|args| runs(model, machine, plan, &step, args))
            });
            match found {
                Some(args) => {
                    step.args = args;
                    changed += 1;
                    false
                }
                None => true,
            }
        });
    }
    (changed, step)
}

/// The values to try for the `k`th input of `method`, the ones unlike a default first.
pub(super) fn values(machine: &Machine<'_>, method: &PortMethod, k: usize) -> Vec<String> {
    let input = &method.inputs[k];
    // The slots whose ids keep the limits of the column.
    if let Some(ids) = ids(machine, method, &input.name) {
        return (3..10).map(|slot| ids.at(slot)).collect();
    }
    let fractions: &[&str] = match scale(machine, method, &input.name) {
        0 => &[""],
        1 => &[".5", ""],
        _ => &[".25", ".75", ""],
    };
    let mut out = Vec::new();
    for ks in [3..60, 0..3] {
        for fraction in fractions {
            for k in ks.clone() {
                let text = fuzzed(machine.domain, &input.ty, &input.limit, k);
                let text = format!("{text}{fraction}");
                let fits = |l: &Limit| fraction.is_empty() || l.takes(&text);
                if text.matches('.').count() < 2 && input.limit.as_ref().is_none_or(fits) {
                    out.push(text);
                }
            }
        }
    }
    out
}

/// Whether each range that `no_overlap` reads starts before it ends: a database refuses others.
pub(super) fn in_order(model: &SemanticModel, machine: &Machine<'_>, rows: &[Row]) -> bool {
    model.no_overlaps.iter().all(|rule| {
        let entity = machine.entity(&model.entities[rule.entity].id);
        (rows.iter().filter(|row| Some(row.entity) == entity)).all(|row| {
            let ends = [&rule.start, &rule.end].map(|c| machine.column(row, c));
            match ends {
                [Some(start), Some(end)] => {
                    [start, end].iter().any(|t| open(t) || *t == NULL) || start < end
                }
                _ => true,
            }
        })
    })
}

/// The columns that an input is written to, with the type of their row.
fn written<'m>(
    machine: &'m Machine<'_>,
    method: &'m PortMethod,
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
    machine.fns(method).into_iter().flat_map(of_fn)
}

/// The ids of the rows an input gives the key of; `None` for any other input.
fn ids(machine: &Machine<'_>, method: &PortMethod, input: &str) -> Option<RowIds> {
    let (ty, column) = written(machine, method, input).next()?;
    let e = (machine.port.entities.iter()).find(|e| super::is_row_type(machine.domain, e, ty))?;
    let part = e.key.parts.iter().position(|p| p.wire == column.wire)?;
    let ids = match e.key.parts.len() {
        1 => &e.ids,
        _ => e.part_ids.get(part)?,
    };
    matches!(ids, RowIds::From(..)).then_some(*ids)
}

/// How many digits after the point every column an input is written to keeps: 0 for one that is no
/// `Money` or `Decimal`, or whose columns do not say.
fn scale(machine: &Machine<'_>, method: &PortMethod, input: &str) -> u32 {
    let scales = written(machine, method, input).map(|(_, column)| {
        let decimal = matches!(
            column.ty,
            FieldType::Scalar(Scalar::Money | Scalar::Decimal)
        );
        column.detail.scale.filter(|_| decimal).unwrap_or(0)
    });
    scales.min().unwrap_or(0)
}
