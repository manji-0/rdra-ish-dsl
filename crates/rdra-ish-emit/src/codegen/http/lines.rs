//! Requests with several rows. A use case with `creates(..).many()` takes a list, and the traces
//! add its rows one call at a time: here the further items follow the call in one request, and the
//! answer is the one after the last of them. A refused item refuses the whole request.

use std::collections::BTreeSet;

use rdra_ish_core::SemanticModel;

use super::super::ir::ArgCheck;
use super::machine::{Arg, Machine, Refusal, Row, Verdict, ANY, NULL, SOME};
use super::plan::{From, Goes, Lines, Plan, Take};
use super::walk::{clashes, Step};
use super::{opened, part_text, vary};

/// Stands before a key that the service picks, while the rows of its call name it.
const PICKED: char = '\u{1}';

/// The most combinations of values to try for one more item.
const TRIES: usize = 40;

/// The key `text` that the service picks for the row that the items go under.
pub(super) fn picked(text: &str) -> String {
    format!("{PICKED}{text}")
}

/// Opens the keys that [`picked`] marks.
pub(super) fn open_keys(rows: &mut [Row]) {
    for text in rows.iter_mut().flat_map(|row| &mut row.texts) {
        if text.starts_with(PICKED) {
            *text = SOME.to_string();
        }
    }
}

/// What the request does: the verdict of its last item, the refusals it may get instead, and the
/// rows that its further items name.
pub(super) struct Did {
    pub verdict: Verdict,
    pub maybe: Vec<Refusal>,
    pub named: Vec<(String, String)>,
}

/// Runs the call `step` with `args`, and then its further items.
pub(super) fn follow(
    machine: &Machine<'_>,
    plan: &Plan<'_>,
    step: &Step<'_>,
    args: &[Arg],
    late: bool,
) -> Did {
    let (verdict, maybe) = machine.run_open(plan.method, &step.rows, args, late);
    let mut did = Did {
        verdict,
        maybe,
        named: Vec::new(),
    };
    let Some(lines) = &plan.lines else { return did };
    for item in &step.more {
        let Verdict::Runs(rows) = &did.verdict else {
            break;
        };
        let Some(args) = args_of(machine, plan, lines, step, rows, item) else {
            did.verdict = Verdict::Unknown;
            break;
        };
        let (next, maybe) = machine.run_open(lines.step, rows, &args, late);
        // The call has just created the row, so it is as the call created it.
        let real = |r: &Refusal| !r.code.starts_with("AsCreated_");
        did.maybe.extend(maybe.into_iter().filter(real));
        let named = machine.fns(lines.step)[0].rows.iter().zip(&args);
        did.named.extend(
            named.map(|(row, key)| (row.entity.clone(), key.read.clone().unwrap_or_default())),
        );
        did.verdict = next;
    }
    did
}

/// The arguments of the step that adds the row of `item` to `rows`.
fn args_of(
    machine: &Machine<'_>,
    plan: &Plan<'_>,
    lines: &Lines<'_>,
    step: &Step<'_>,
    rows: &[Row],
    item: &[String],
) -> Option<Vec<Arg>> {
    let first = machine.fns(lines.step)[0];
    let parent = machine.entity(&lines.adds.parent)?;
    let before: BTreeSet<String> = (step.rows.iter().filter(|r| r.entity == parent))
        .map(|r| machine.key(r))
        .collect();
    let created = (rows.iter().filter(|r| r.entity == parent))
        .map(|r| machine.key(r))
        .find(|key| !before.contains(key))?;
    let clock = plan.args.iter().position(|(_, goes)| *goes == Goes::Clock);
    let clock = clock.map_or("2026-01-01T00:00:00Z", |i| step.args[i].as_str());
    let mut args: Vec<Option<Arg>> = (lines.takes.iter().enumerate())
        .map(|(i, take)| {
            Some(match take {
                Take::Created => Arg::known(&created),
                Take::Sent(from) => {
                    let part = |from: &From| match from {
                        From::Item(j) => item[*j].clone(),
                        From::Call(part) => part_text(machine, plan, &step.args, *part),
                    };
                    Arg::known(&from.iter().map(part).collect::<Vec<_>>().join(","))
                }
                Take::Fixed(value) => Arg::known(value),
                Take::Clock => Arg {
                    read: Some(clock.to_string()),
                    stored: SOME.to_string(),
                },
                Take::Own => Arg {
                    read: None,
                    stored: match lines.step.inputs[i - lines.step.rows.len()].nullable {
                        true => ANY,
                        false => SOME,
                    }
                    .to_string(),
                },
                Take::Follows => return None,
            })
        })
        .collect();
    // Each row names its parent, which may name another one.
    for _ in 0..args.len() {
        for check in &first.checks {
            let ArgCheck::Link {
                child,
                child_field,
                parent,
                ..
            } = check
            else {
                continue;
            };
            let key = args[*child].as_ref().and_then(|a| a.read.clone());
            if let (Some(key), None) = (key, &args[*parent]) {
                let at = machine.find(rows, &first.rows[*child].entity, &key)?;
                args[*parent] = machine
                    .column(&rows[at], &child_field.wire)
                    .map(|key| Arg::known(key));
            }
        }
    }
    args.into_iter().collect()
}

/// What the first item of the request holds.
pub(super) fn first(
    machine: &Machine<'_>,
    plan: &Plan<'_>,
    lines: &Lines<'_>,
    args: &[String],
) -> Vec<String> {
    let text =
        |part: &Option<_>| part.map_or(NULL.to_string(), |p| part_text(machine, plan, args, p));
    lines.first.iter().map(text).collect()
}

/// `step`, a call that runs, with further items: one like the first, up to two unlike it and each
/// other, and for each reason that a further item is refused for, one last such item.
pub(super) fn joined<'a>(
    model: &SemanticModel,
    machine: &Machine<'a>,
    plan: &Plan<'_>,
    step: &Step<'a>,
) -> Vec<Step<'a>> {
    let Some(lines) = &plan.lines else {
        return Vec::new();
    };
    let Ok((args, ..)) = opened(machine, plan, step) else {
        return Vec::new();
    };
    let of = Search {
        model,
        machine,
        plan,
        lines,
        args,
        first: first(machine, plan, lines, &step.args),
    };
    let most = lines.list.max.map_or(usize::MAX, |n| n as usize);
    let least = lines.list.min.map_or(0, |n| n as usize);
    let sized = |s: &Step<'_>| (least..=most).contains(&(s.more.len() + 1));
    let mut out = Vec::new();
    let mut like = step.clone();
    like.more.push(of.first.clone());
    if of.runs(&like) {
        out.push(like);
    }
    let mut unlike = step.clone();
    while unlike.more.len() + 1 < most.min(least.max(3)) {
        let Some(item) = of.next(&unlike) else { break };
        unlike.more.push(item);
        out.push(unlike.clone());
    }
    let mut base = step.clone();
    base.more.extend(unlike.more.first().cloned());
    out.extend(of.refused(&base));
    out.retain(sized);
    out
}

struct Search<'s, 'a> {
    model: &'s SemanticModel,
    machine: &'s Machine<'a>,
    plan: &'s Plan<'s>,
    lines: &'s Lines<'s>,
    args: Vec<Arg>,
    first: Vec<String>,
}

/// Fields of an item, and the texts of one argument for them.
type Texts = Vec<(usize, String)>;

impl Search<'_, '_> {
    fn verdict(&self, step: &Step<'_>) -> Did {
        follow(self.machine, self.plan, step, &self.args, false)
    }

    fn reads(&self, step: &Step<'_>) -> bool {
        super::reads_items(self.machine, self.plan, &step.args, &step.more)
    }

    fn runs(&self, step: &Step<'_>) -> bool {
        self.reads(step)
            && match self.verdict(step).verdict {
                Verdict::Runs(after) => {
                    clashes(self.model, self.machine, &after).is_none()
                        && vary::in_order(self.model, self.machine, &after)
                }
                _ => false,
            }
    }

    /// Per argument that an item fills, the texts to try for it.
    fn choices(&self, step: &Step<'_>) -> Vec<Vec<Texts>> {
        let method = self.lines.step;
        let named = &self.machine.fns(method)[0].rows;
        let mut out = Vec::new();
        for (i, take) in self.lines.takes.iter().enumerate() {
            let Take::Sent(from) = take else { continue };
            let texts = |key: &str| -> Option<Texts> {
                let parts: Vec<&str> = match from.len() {
                    1 => vec![key],
                    _ => key.split(',').collect(),
                };
                let mut texts = Vec::new();
                for (part, from) in parts.iter().zip(from) {
                    match from {
                        From::Item(j) => texts.push((*j, (*part).to_string())),
                        From::Call(p)
                            if part_text(self.machine, self.plan, &step.args, *p) == *part => {}
                        From::Call(_) => return None,
                    }
                }
                (!texts.is_empty()).then_some(texts)
            };
            let tries: Vec<Texts> = match named.get(i) {
                Some(row) => {
                    let of = self.machine.entity(&row.entity);
                    let rows = step.rows.iter().filter(|r| Some(r.entity) == of);
                    rows.filter_map(|r| texts(&self.machine.key(r))).collect()
                }
                None => {
                    let k = i - named.len();
                    match k < method.inputs.len() {
                        true => {
                            // Small numbers first, so that what the items add up to leaves room.
                            let mut values = vary::values(self.machine, method, k);
                            let number = |v: &String| v.parse::<f64>().unwrap_or(0.0);
                            values.sort_by(|a, b| number(a).total_cmp(&number(b)));
                            values.iter().filter_map(|text| texts(text)).collect()
                        }
                        false => Vec::new(),
                    }
                }
            };
            if !tries.is_empty() {
                out.push(tries);
            }
        }
        out
    }

    /// One more item that `step` still runs with, as unlike its others as there is one.
    fn next(&self, step: &Step<'_>) -> Option<Vec<String>> {
        let mut items = vec![self.first.clone()];
        items.extend(step.more.iter().cloned());
        let choices = self.choices(step);
        let unlike = |texts: &&Texts| {
            (texts.iter()).any(|(j, text)| items.iter().all(|item| item[*j] != *text))
        };
        let unlike: Vec<Vec<&Texts>> = (choices.iter())
            .map(|tries| tries.iter().filter(unlike).collect())
            .collect();
        let runs = |item: &Vec<String>| {
            let mut with = step.clone();
            with.more.push(item.clone());
            self.runs(&with)
        };
        let every = (0..TRIES).map(|t| {
            let mut item = self.first.clone();
            for texts in unlike
                .iter()
                .filter_map(|tries| tries.get(t % tries.len().max(1)))
            {
                set(&mut item, texts);
            }
            item
        });
        let mut item = { every }.chain([self.first.clone()]).find(runs)?;
        // Where not all of it could be unlike, what can be is.
        for tries in &unlike {
            let is = |texts: &&&Texts| texts.iter().all(|(j, text)| item[*j] == *text);
            if tries.iter().any(|texts| is(&texts)) {
                continue;
            }
            let with = |texts: &&Texts| {
                let mut item = item.clone();
                set(&mut item, texts);
                item
            };
            if let Some(better) = tries.iter().map(with).find(runs) {
                item = better;
            }
        }
        (item != self.first).then_some(item)
    }

    /// `base` with one more item that is refused, for each reason there is one.
    fn refused<'a>(&self, base: &Step<'a>) -> Vec<Step<'a>> {
        let mut out = Vec::new();
        let mut codes = BTreeSet::new();
        let like = base.more.first().unwrap_or(&self.first);
        for texts in self.choices(base).iter().flatten() {
            let mut item = like.clone();
            set(&mut item, texts);
            let mut step = base.clone();
            step.more.push(item);
            if !self.reads(&step) {
                continue;
            }
            if let Verdict::Refused(refusal) = self.verdict(&step).verdict {
                if codes.insert(refusal.code) {
                    step.refused = Some(refusal.kind.to_string());
                    out.push(step);
                }
            }
        }
        out
    }
}

fn set(item: &mut [String], texts: &Texts) {
    for (j, text) in texts {
        item[*j].clone_from(text);
    }
}
