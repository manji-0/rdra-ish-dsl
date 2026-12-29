//! Requests with several rows. A use case with `creates(..).many()` takes a list, and the traces
//! add its rows one call at a time: here the further items follow the call in one request, and the
//! answer is the one after the last of them. A refused item refuses the whole request.

use std::collections::BTreeSet;

use rdra_ish_core::SemanticModel;

use super::super::ir::{ArgCheck, FnDecl, RowIds};
use super::machine::{Arg, Machine, Refusal, Row, Verdict, ANY, NULL, SOME};
use super::plan::{From, Goes, Lines, Plan, Take};
use super::walk::{clashes, Step};
use super::{opened, part_text, vary};

/// Stands before a key that the service picks, while the rows of its call name it.
const PICKED: char = '\u{1}';

/// The most combinations of values to try for one more item.
const TRIES: usize = 24;

/// The same, with some of the values left as they are.
const FEWER: usize = 6;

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
    parents(machine, first, rows, &mut args);
    args.into_iter().collect()
}

/// Fills in the rows of `f` that are the parent of another one: each row names its parent, which
/// may name another.
fn parents(machine: &Machine<'_>, f: &FnDecl, rows: &[Row], args: &mut [Option<Arg>]) {
    for _ in 0..args.len() {
        for check in &f.checks {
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
                let at = machine.find(rows, &f.rows[*child].entity, &key);
                let of = at.and_then(|at| machine.column(&rows[at], &child_field.wire));
                args[*parent] = of.map(|key| Arg::known(key));
            }
        }
    }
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

/// `step`, a call that runs, with further items: unlike each other, two equal ones, and for each
/// reason that an item is refused for, one last such item.
///
/// A service may write the items in an order of its own, so none is made whose answer hangs on the
/// order. Whether two items can also share the value of a unique rule that no function checks:
/// the database refuses them, and a store in memory does not, so no such request is made.
pub(super) fn joined<'a>(
    model: &SemanticModel,
    machine: &Machine<'a>,
    plan: &Plan<'_>,
    step: &Step<'a>,
) -> (Vec<Step<'a>>, bool) {
    let Some(lines) = &plan.lines else {
        return (Vec::new(), false);
    };
    let of = Search {
        model,
        machine,
        plan,
        lines,
        first: first(machine, plan, lines, &step.args),
        alike: super::alike_fields(machine, plan, lines),
    };
    let most = lines.list.max.map_or(usize::MAX, |n| n as usize);
    let least = lines.list.min.map_or(0, |n| n as usize);
    let sized = |s: &Step<'_>| (least..=most).contains(&(s.more.len() + 1));
    let aim = least.max(3).min(most);
    let mut out = Vec::new();
    let mut clash = false;
    let mut unlike = step.clone();
    while unlike.more.len() + 1 < aim {
        let Some(item) = of.next(&unlike) else { break };
        unlike.more.push(item);
        out.push(unlike.clone());
    }
    if most >= 2 {
        let mut like = step.clone();
        let items = least.max(2) - 2;
        like.more.extend(unlike.more.iter().take(items).cloned());
        like.more
            .push(like.more.last().unwrap_or(&of.first).clone());
        if of.runs(&like) {
            out.push(like);
        }
        let mut base = step.clone();
        base.more = unlike.more;
        base.more.truncate(aim.max(2) - 2);
        let (refused, clashes) = of.refused(&base);
        out.extend(refused);
        clash = clashes;
    }
    out.retain(sized);
    (out, clash)
}

/// What the functions do with the items in one order.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Outcome {
    /// The rows, sorted.
    Runs(Vec<Row>),
    Refused(Refusal),
    /// Two rows with the value of a unique rule, which the database refuses.
    Clash,
}

struct Search<'s, 'a> {
    model: &'s SemanticModel,
    machine: &'s Machine<'a>,
    plan: &'s Plan<'s>,
    lines: &'s Lines<'s>,
    first: Vec<String>,
    /// The fields of an item that could hold each other's value.
    alike: Vec<(usize, usize)>,
}

/// Fields of an item, and the texts of one argument for them.
type Texts = Vec<(usize, String)>;

impl Search<'_, '_> {
    fn reads(&self, step: &Step<'_>) -> bool {
        super::reads_items(self.machine, self.plan, &step.args, &step.more)
    }

    /// `None` where the model does not say.
    fn outcome(&self, step: &Step<'_>) -> Option<Outcome> {
        let (args, ..) = opened(self.machine, self.plan, step).ok()?;
        match follow(self.machine, self.plan, step, &args, false).verdict {
            Verdict::Runs(mut after) => {
                match clashes(self.model, self.machine, &after) {
                    // Ranges that may overlap, or not.
                    Some((_, columns)) if columns.is_empty() => return None,
                    Some(_) => return Some(Outcome::Clash),
                    None => {}
                }
                after.sort();
                vary::in_order(self.model, self.machine, &after).then_some(Outcome::Runs(after))
            }
            Verdict::Refused(refusal) => Some(Outcome::Refused(refusal)),
            Verdict::Unknown => None,
        }
    }

    /// The outcome that is the same in every order of the items; of a longer list, with the last
    /// one at each place, and backwards.
    fn steady(&self, step: &Step<'_>) -> Option<Outcome> {
        let is = self.outcome(step)?;
        let n = step.more.len() + 1;
        let orders: Vec<Vec<usize>> = match n {
            1 => Vec::new(),
            2 => vec![vec![1, 0]],
            3 => vec![
                vec![0, 2, 1],
                vec![1, 0, 2],
                vec![1, 2, 0],
                vec![2, 0, 1],
                vec![2, 1, 0],
            ],
            _ => {
                let mut orders = vec![(0..n).rev().collect()];
                orders.extend((0..n - 1).map(|at| {
                    let mut order: Vec<usize> = (0..n - 1).collect();
                    order.insert(at, n - 1);
                    order
                }));
                orders
            }
        };
        let same =
            |order: &Vec<usize>| self.outcome(&self.ordered(step, order)).as_ref() == Some(&is);
        orders.iter().all(same).then_some(is)
    }

    /// `step` with its items in another order: the first of them goes into the call itself.
    fn ordered<'b>(&self, step: &Step<'b>, order: &[usize]) -> Step<'b> {
        let items: Vec<&Vec<String>> = [&self.first].into_iter().chain(&step.more).collect();
        let mut out = step.clone();
        out.more = order[1..].iter().map(|i| items[*i].clone()).collect();
        for (text, part) in items[order[0]].iter().zip(&self.lines.first) {
            let Some((i, part)) = *part else { continue };
            let several = out.args[i].contains(',') && i < step.method.rows.len();
            out.args[i] = match several {
                true => {
                    let mut parts: Vec<&str> = out.args[i].split(',').collect();
                    if let Some(at) = parts.get_mut(part) {
                        *at = text;
                    }
                    parts.join(",")
                }
                false => text.clone(),
            };
        }
        let f = self.machine.fns(step.method)[0];
        let mut args: Vec<Option<Arg>> = (out.args.iter().zip(&self.plan.args))
            .map(|(text, (_, goes))| (*goes != Goes::Follows).then(|| Arg::known(text)))
            .collect();
        parents(self.machine, f, &step.rows, &mut args);
        for (text, arg) in out.args.iter_mut().zip(args) {
            if let Some(arg) = arg {
                *text = arg.stored;
            }
        }
        out
    }

    fn runs(&self, step: &Step<'_>) -> bool {
        self.reads(step) && matches!(self.steady(step), Some(Outcome::Runs(_)))
    }

    /// Per argument that an item fills, the texts to try for it; with `absent`, the key of a row
    /// that the store does not hold too.
    fn choices(&self, step: &Step<'_>, absent: bool) -> Vec<Vec<Texts>> {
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
                    let rows: Vec<&Row> =
                        (step.rows.iter().filter(|r| Some(r.entity) == of)).collect();
                    let mut keys: Vec<String> = rows.iter().map(|r| self.machine.key(r)).collect();
                    if absent {
                        keys.extend(self.absent(&rows));
                    }
                    keys.iter().filter_map(|key| texts(key)).collect()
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

    /// The key of a row that is none of `rows`, all of one entity: one of them with another number
    /// in a part.
    fn absent(&self, rows: &[&Row]) -> Option<String> {
        let row = rows.first()?;
        let entity = &self.machine.port.entities[row.entity];
        let key = self.machine.key(row);
        let parts: Vec<&str> = key.split(',').collect();
        let held: BTreeSet<String> = rows.iter().map(|r| self.machine.key(r)).collect();
        (0..entity.key.parts.len()).find_map(|part| {
            let ids = match entity.key.parts.len() {
                1 => &entity.ids,
                _ => entity.part_ids.get(part)?,
            };
            if !matches!(ids, RowIds::From(..)) {
                return None;
            }
            let other = (5..10).map(|slot| {
                let id = ids.at(slot);
                let mut parts = parts.clone();
                *parts.get_mut(part)? = &id;
                Some(parts.join(","))
            });
            { other }.flatten().find(|key| !held.contains(key))
        })
    }

    /// One more item that `step` still runs with, as unlike its others as there is one, and with
    /// values unlike each other.
    fn next(&self, step: &Step<'_>) -> Option<Vec<String>> {
        let mut items = vec![self.first.clone()];
        items.extend(step.more.iter().cloned());
        let is_new = |j: usize, text: &String| items.iter().all(|item| item[j] != *text);
        let choices = self.choices(step, false);
        let tries: Vec<Vec<&Texts>> = (choices.iter())
            .map(|tries| {
                let unlike = |texts: &&Texts| texts.iter().any(|(j, text)| is_new(*j, text));
                let new: Vec<&Texts> = tries.iter().filter(unlike).collect();
                match new.is_empty() {
                    true => tries.iter().collect(),
                    false => new,
                }
            })
            .collect();
        let score = |item: &[String]| {
            let new = (item.iter().enumerate()).filter(|(j, text)| is_new(*j, text));
            let apart = (self.alike.iter()).filter(|(a, b)| item[*a] != item[*b]);
            new.count() + apart.count()
        };
        // Every argument changed; then all but one, and one alone, where a rule leaves no other.
        let every = (0..tries.len()).collect::<Vec<_>>();
        let mut sets = vec![(every.clone(), TRIES)];
        if tries.len() > 1 {
            let but = |i: &usize| every.iter().copied().filter(|a| a != i).collect::<Vec<_>>();
            sets.extend(every.iter().map(|i| (but(i), FEWER)));
            sets.extend(every.iter().map(|i| (vec![*i], FEWER)));
        }
        let mut best: Option<(usize, Vec<String>)> = None;
        for (changed, times) in sets {
            for t in 0..times {
                let mut item = self.first.clone();
                for a in &changed {
                    let of = &tries[*a];
                    // Two arguments of a type take values unlike each other.
                    set(&mut item, of[(t * (a + 1) + a) % of.len()]);
                }
                let score = score(&item);
                if item == self.first || best.as_ref().is_some_and(|(most, _)| score <= *most) {
                    continue;
                }
                let mut with = step.clone();
                with.more.push(item.clone());
                if self.runs(&with) {
                    best = Some((score, item));
                }
            }
        }
        best.map(|(_, item)| item)
    }

    /// `base` with one more item that is refused, for each reason there is one.
    /// Whether there is one that repeats the value of a unique rule too.
    fn refused<'b>(&self, base: &Step<'b>) -> (Vec<Step<'b>>, bool) {
        let mut out = Vec::new();
        let mut clash = false;
        let mut codes = BTreeSet::new();
        let like = base.more.last().unwrap_or(&self.first);
        let mut tries: Vec<Vec<(usize, String)>> =
            self.choices(base, true).into_iter().flatten().collect();
        // A value of another item, which a rule may let one row have.
        for item in [&self.first].into_iter().chain(&base.more) {
            tries.extend((0..item.len()).map(|j| vec![(j, item[j].clone())]));
        }
        for texts in &tries {
            let mut item = like.clone();
            set(&mut item, texts);
            let mut step = base.clone();
            step.more.push(item);
            if !self.reads(&step) {
                continue;
            }
            let (kind, code) = match self.outcome(&step) {
                Some(Outcome::Refused(refusal)) => (refusal.kind, refusal.code),
                outcome => {
                    clash |= outcome == Some(Outcome::Clash);
                    continue;
                }
            };
            if codes.contains(&code) || self.steady(&step).is_none() {
                continue;
            }
            codes.insert(code);
            step.refused = Some(kind.to_string());
            out.push(step);
        }
        (out, clash)
    }
}

fn set(item: &mut [String], texts: &Texts) {
    for (j, text) in texts {
        item[*j].clone_from(text);
    }
}
