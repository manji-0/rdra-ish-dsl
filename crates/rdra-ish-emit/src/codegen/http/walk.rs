//! The calls of the traces with the whole rows each starts from: the traces give every column of
//! a trace's first rows alone, so [`Machine`] follows them through each call.

use std::rc::Rc;

use rdra_ish_core::model::{EffectValue, EntityCondition, EntityKey};
use rdra_ish_core::SemanticModel;

use super::super::conformance::fuzzed;
use super::super::ir::{
    Assigned, Field, FieldType, OutKind, PortEntity, PortMethod, RowIds, Scalar, Track,
};
use super::super::service::computed::{self, Number};
use super::machine::{open, Arg, Machine, Row, Verdict, NULL, SOME};
use super::vary;

/// How a trace comes to a call: the rows it starts from, and the calls it makes before.
#[derive(Clone, Debug, Default)]
pub(super) struct Before<'a> {
    pub rows: Vec<Row>,
    pub calls: Vec<(&'a PortMethod, Vec<String>)>,
}

impl Before<'_> {
    /// The rows that the calls leave; `None` where one does not run, or the database would refuse
    /// what it leaves.
    pub fn follow(&self, model: &SemanticModel, machine: &Machine<'_>) -> Option<Vec<Row>> {
        let mut rows = self.rows.clone();
        for (method, args) in &self.calls {
            let Verdict::Runs(after) = run(machine, method, &rows, args) else {
                return None;
            };
            if !stands(model, machine, &after) {
                return None;
            }
            rows = after;
        }
        Some(rows)
    }
}

/// A call of the traces.
#[derive(Clone, Debug)]
pub(super) struct Step<'a> {
    pub method: &'a PortMethod,
    /// The state before it, as the traces number it.
    pub state: usize,
    pub rows: Vec<Row>,
    pub before: Rc<Before<'a>>,
    /// The texts of its arguments, in the order of [`PortMethod::args`].
    pub args: Vec<String>,
    /// How the model refuses it: a kind, or `-` for any; `None` for a call it runs.
    pub refused: Option<String>,
    /// Whether the functions run a call that the model refuses, and leave two rows with the value
    /// of a unique rule: what the refusal is for. Without, it is for what no row shows, such as
    /// the id of a deleted one.
    pub taken: bool,
    /// The rows of the method that have another row of their entity beside them ([`beside`]).
    pub beside: Vec<usize>,
    /// The further lines of the request ([`super::lines`]): a text per field of the item.
    pub more: Vec<Vec<String>>,
}

/// What [`steps`] finds.
pub(super) struct Steps<'a> {
    pub calls: Vec<Step<'a>>,
    /// The traces left where a database would refuse the rows: they repeat the value of a unique
    /// rule, and there is no other to give one of them.
    pub repeated: usize,
    /// The lines that [`Machine`] does not explain, each with why: none, or a bug in rdra-ish.
    pub lost: Vec<String>,
}

/// The calls of `traces`.
pub(super) fn steps<'a>(model: &SemanticModel, machine: &Machine<'a>, traces: &str) -> Steps<'a> {
    let mut states: Vec<Vec<&str>> = Vec::new();
    let mut out = Vec::new();
    let mut lost = Vec::new();
    let mut repeated = 0;
    // The rows of the store of a service, which writes the time of its own clock; `None` from where
    // a trace is not followed.
    let mut rows: Option<Vec<Row>> = None;
    // The same rows with the time of the model's clock, as the traces give it.
    let mut timed: Vec<Row> = Vec::new();
    let mut before = Before::default();
    let mut state = 0;
    for (n, line) in traces.lines().enumerate() {
        let mut words = line.split_whitespace();
        let mut give_up = |rows: &mut Option<Vec<Row>>, why: String| {
            lost.push(format!("line {}: {why}: {line}", n + 1));
            *rows = None;
        };
        match words.next() {
            Some("S") => states.push(Vec::new()),
            Some("A") => {
                if let Some(state) = states.last_mut() {
                    state.push(&line[2..]);
                }
            }
            Some("T") => {
                state = number(words.next());
                rows = Some(Vec::new());
            }
            Some("R") => {
                let entity = words.next().and_then(|e| machine.entity(e));
                if let (Some(rows), Some(entity)) = (&mut rows, entity) {
                    rows.push(Row {
                        entity,
                        texts: words.map(str::to_string).collect(),
                    });
                }
            }
            // The varied values of a trace are the same in each row of an entity.
            Some("G") => {
                let Some(seeded) = &mut rows else { continue };
                if !distinct_rows(model, machine, seeded) {
                    repeated += 1;
                    rows = None;
                    continue;
                }
                timed.clone_from(seeded);
                before = Before {
                    rows: seeded.clone(),
                    calls: Vec::new(),
                };
            }
            Some(kind @ ("C" | "X")) => {
                let next = words.next();
                let Some(here) = &rows else { continue };
                let action = words.next().unwrap_or_default();
                let Some(method) = machine.port.methods.iter().find(|m| m.action == action) else {
                    continue;
                };
                let mut args: Vec<String> = words.map(str::to_string).collect();
                let refused = (kind == "X").then(|| next.unwrap_or_default().to_string());
                let mut after = run_timed(machine, method, &timed, &args);
                if let (None, Verdict::Runs(left)) = (&refused, &after) {
                    if clashes(model, machine, left).is_some() {
                        match distinct_args(model, machine, method, &timed, &args) {
                            Some((changed, verdict)) => (args, after) = (changed, verdict),
                            None => {
                                repeated += 1;
                                rows = None;
                                continue;
                            }
                        }
                    }
                }
                let agrees = match (&refused, &after) {
                    (None, Verdict::Runs(_)) | (Some(_), Verdict::Unknown) => true,
                    (Some(kind), Verdict::Refused(r)) => kind == "-" || *kind == r.kind,
                    // The model refuses it by a rule that is in no function.
                    (Some(kind), Verdict::Runs(_)) => kind == "-",
                    (None, _) => false,
                };
                if !agrees {
                    give_up(&mut rows, format!("the functions say {after:?}"));
                    continue;
                }
                let taken = match (&refused, &after) {
                    (Some(_), Verdict::Runs(left)) => clashes(model, machine, left).is_some(),
                    _ => false,
                };
                out.push(Step {
                    method,
                    state,
                    rows: here.clone(),
                    before: Rc::new(before.clone()),
                    args: args.clone(),
                    refused: refused.clone(),
                    taken,
                    beside: Vec::new(),
                    more: Vec::new(),
                });
                if refused.is_none() {
                    let left = match run(machine, method, here, &args) {
                        Verdict::Runs(left) => Some(left),
                        // It hangs on a time the service wrote.
                        _ => None,
                    };
                    before.calls.push((method, args));
                    state = number(next);
                    let Verdict::Runs(after) = after else {
                        continue;
                    };
                    let want: Vec<&str> = (states[state].iter().copied())
                        .filter(|l| !l.starts_with("mark ") && !l.starts_with("raised "))
                        .collect();
                    let is = abstracted(machine, &after);
                    if is != want {
                        give_up(&mut rows, format!("the functions leave {is:?}"));
                    } else {
                        timed = after;
                        rows = left;
                    }
                }
            }
            _ => {}
        }
    }
    Steps {
        calls: out,
        repeated,
        lost,
    }
}

fn number(word: Option<&str>) -> usize {
    word.and_then(|w| w.parse().ok()).unwrap_or_default()
}

/// The call at the time the traces give it.
fn run_timed(machine: &Machine<'_>, m: &PortMethod, rows: &[Row], args: &[String]) -> Verdict {
    let args: Vec<Arg> = args.iter().map(|a| Arg::known(a)).collect();
    machine.run(m, rows, &args, false)
}

/// The call of a service, whose clock is not at that time: a time it writes is open.
pub(super) fn run(machine: &Machine<'_>, m: &PortMethod, rows: &[Row], args: &[String]) -> Verdict {
    let first = args.len() - m.inputs.len() - m.choices.len();
    let clock = m.inputs.iter().position(|i| i.clock).map(|i| first + i);
    let args: Vec<Arg> = (args.iter().enumerate())
        .map(|(i, a)| match Some(i) == clock {
            true => Arg {
                stored: SOME.to_string(),
                ..Arg::known(a)
            },
            false => Arg::known(a),
        })
        .collect();
    machine.run(m, rows, &args, false)
}

/// The rows as the traces spell a state.
fn abstracted(machine: &Machine<'_>, rows: &[Row]) -> Vec<String> {
    let mut lines: Vec<String> = (rows.iter())
        .map(|row| {
            let e = &machine.port.entities[row.entity];
            let mut line = format!("{} {}", e.entity, machine.key(row));
            for (field, how) in &e.tracked {
                let text = machine
                    .column(row, &field.wire)
                    .map_or(NULL, String::as_str);
                let text = match how {
                    Track::Presence if text != NULL => "+".to_string(),
                    _ if machine.domain.is_decimal(&field.ty) => (Number::parse(text)
                        .and_then(|n| n.stored(None, None)))
                    .unwrap_or(text.to_string()),
                    _ => text.to_string(),
                };
                line.push_str(&format!(" {}={text}", field.wire));
            }
            line
        })
        .collect();
    lines.sort();
    lines
}

/// The columns that no two of the rows share which meet every condition.
struct UniqueSet<'m> {
    columns: Vec<String>,
    of: &'m [EntityCondition],
}

impl UniqueSet<'_> {
    /// Whether a rule over some rows alone leaves this one out: by a condition that names a value.
    /// Any other counts as met.
    fn leaves_out(&self, machine: &Machine<'_>, row: &Row) -> bool {
        self.of.iter().any(|condition| {
            let EntityCondition::Equals { column, value } = condition else {
                return false;
            };
            let Some(text) = machine.column(row, column).filter(|t| !open(t)) else {
                return false;
            };
            match value {
                EffectValue::Null => text != NULL,
                EffectValue::Present => text == NULL,
                value => *text != value.literal(),
            }
        })
    }
}

/// The columns of `entity` that no two rows share, but for its key.
fn unique_sets(model: &SemanticModel, entity: EntityKey) -> Vec<UniqueSet<'_>> {
    let mut sets: Vec<Vec<String>> = (model.entities[entity].columns.iter())
        .filter(|c| c.is_unique && !c.is_pk)
        .map(|c| vec![c.name.clone()])
        .collect();
    sets.extend(
        model
            .foreign_keys()
            .filter(|(_, fk)| fk.child == entity && fk.unique())
            .map(|(_, fk)| {
                fk.columns
                    .iter()
                    .map(|(c, _)| c.clone())
                    .collect::<Vec<_>>()
            }),
    );
    sets.extend(model.unique_keys(entity).into_iter().map(|k| k.columns));
    let whole = sets
        .into_iter()
        .map(|columns| UniqueSet { columns, of: &[] });
    let filtered = model
        .filtered_uniques(entity)
        .map(|(_, _, rule)| UniqueSet {
            columns: rule.columns.iter().map(|k| k.column.clone()).collect(),
            of: &rule.filter,
        });
    whole.chain(filtered).collect()
}

/// Two rows that the database would not hold beside each other: the entity and the columns they
/// share, none for two ranges that may overlap.
pub(super) fn clashes(
    model: &SemanticModel,
    machine: &Machine<'_>,
    rows: &[Row],
) -> Option<(usize, Vec<String>)> {
    for (e, entity) in machine.port.entities.iter().enumerate() {
        let of: Vec<&Row> = rows.iter().filter(|r| r.entity == e).collect();
        if of.len() < 2 {
            continue;
        }
        let Some((key, _)) = model.entities.iter().find(|(_, x)| x.id == entity.entity) else {
            continue;
        };
        for set in unique_sets(model, key) {
            let values = |row: &Row| -> Option<Vec<String>> {
                (set.columns.iter())
                    .map(|c| machine.column(row, c).filter(|t| *t != NULL && !open(t)))
                    .map(|t| t.cloned())
                    .collect()
            };
            let mut seen = Vec::new();
            for row in of.iter().filter(|row| !set.leaves_out(machine, row)) {
                let Some(values) = values(row) else { continue };
                if seen.contains(&values) {
                    return Some((e, set.columns));
                }
                seen.push(values);
            }
        }
        if model.no_overlaps.iter().any(|rule| rule.entity == key) {
            return Some((e, Vec::new()));
        }
    }
    None
}

/// Whether the database holds these rows beside each other.
pub(super) fn stands(model: &SemanticModel, machine: &Machine<'_>, rows: &[Row]) -> bool {
    clashes(model, machine, rows).is_none() && vary::in_order(model, machine, rows)
}

/// Gives the rows of a seed that repeat a unique value another one, in a column no rule reads.
/// Whether the database then holds them.
fn distinct_rows(model: &SemanticModel, machine: &Machine<'_>, rows: &mut [Row]) -> bool {
    for k in 1..=rows.len() * 8 {
        let Some((e, set)) = clashes(model, machine, rows) else {
            return true;
        };
        let row = rows.iter_mut().rfind(|r| r.entity == e);
        // Past what a trace varies its values with.
        if !row.is_some_and(|row| change(machine, row, &set, false, 1000 + k)) {
            return false;
        }
        // The next to change is another row.
        let last = rows.iter().rposition(|r| r.entity == e).unwrap_or_default();
        let first = rows.iter().position(|r| r.entity == e).unwrap_or_default();
        rows[first..=last].rotate_right(1);
    }
    clashes(model, machine, rows).is_none()
}

fn tracked(entity: &PortEntity, column: &str) -> bool {
    (entity.tracked.iter()).any(|(f, how)| f.wire == *column && *how == Track::Exact)
}

/// Gives the row another value, the `k`th, in the first of `columns` that is free to have one:
/// with `any`, one that a rule reads too.
fn change(machine: &Machine<'_>, row: &mut Row, columns: &[String], any: bool, k: usize) -> bool {
    let entity = &machine.port.entities[row.entity];
    let free = |f: &Field| {
        columns.contains(&f.wire)
            && (any || !tracked(entity, &f.wire))
            && !entity.key.has(&f.wire)
            && f.derived.is_none()
            && matches!(f.ty, FieldType::Scalar(s) if s != Scalar::Bool)
    };
    let Some(at) = entity.columns.iter().position(free) else {
        return false;
    };
    let field = &entity.columns[at];
    row.texts[at] = fuzzed(machine.domain, &field.ty, &field.limit, k);
    match computed::compute(machine.domain, &entity.columns, row.texts.clone()) {
        Some(texts) => {
            row.texts = texts;
            true
        }
        None => false,
    }
}

/// `step` with another row beside each one it names, alike but for its key and its unique values:
/// a handler that acts on any row, or on all, then leaves other rows than the model. The other
/// goes `before` the named one or after it. A row stays alone where a rule allows no second one,
/// or where the call would do something else then.
pub(super) fn beside<'a>(
    model: &SemanticModel,
    machine: &Machine<'a>,
    step: &Step<'a>,
    before: bool,
) -> Step<'a> {
    let mut out = step.clone();
    let alone = run(machine, step.method, &step.rows, &step.args);
    for (r, named) in machine.fns(step.method)[0].rows.iter().enumerate() {
        let Some(at) = machine.find(&out.rows, &named.entity, &step.args[r]) else {
            continue;
        };
        let same = |b: &usize| {
            step.args[*b] == step.args[r] && {
                machine.fns(step.method)[0].rows[*b].entity == named.entity
            }
        };
        if out.beside.iter().any(same) {
            out.beside.push(r);
            continue;
        }
        let Some(rows) = other(model, machine, &out.rows, at, before) else {
            continue;
        };
        let does = run(machine, step.method, &rows, &step.args);
        let alike = match (&alone, &does) {
            (Verdict::Runs(_), Verdict::Runs(after)) => {
                step.taken || clashes(model, machine, after).is_none()
            }
            (Verdict::Refused(a), Verdict::Refused(b)) => a == b,
            _ => false,
        };
        if alike {
            out.rows = rows;
            out.beside.push(r);
        }
    }
    out
}

/// `rows` with another one like the row `at`, before it or after it.
fn other(
    model: &SemanticModel,
    machine: &Machine<'_>,
    rows: &[Row],
    at: usize,
    before: bool,
) -> Option<Vec<Row>> {
    let entity = &machine.port.entities[rows[at].entity];
    let (key, _) = model.entities.iter().find(|(_, e)| e.id == entity.entity)?;
    let given = |column: &str| {
        (model.foreign_keys())
            .any(|(_, fk)| fk.child == key && fk.columns.iter().any(|(child, _)| child == column))
    };
    let numbered = |p: &Field| {
        !matches!(p.ty, FieldType::Enum(_) | FieldType::Scalar(Scalar::Bool)) && !given(&p.wire)
    };
    let part = entity.key.parts.iter().position(numbered)?;
    let ids = match entity.key.parts.len() {
        1 => &entity.ids,
        _ => entity.part_ids.get(part)?,
    };
    if !matches!(ids, RowIds::From(..)) {
        return None;
    }
    let column = (entity.columns.iter()).position(|c| c.wire == entity.key.parts[part].wire)?;
    let mut rows = rows.to_vec();
    let mut twin = rows[at].clone();
    // Past the rows a trace makes, and in the limits of the column.
    twin.texts[column] = (5..10)
        .map(|slot| ids.at(slot))
        .find(|id| !(rows.iter()).any(|r| r.entity == twin.entity && r.texts[column] == *id))?;
    let place = rows.len();
    rows.push(twin);
    for k in 0..8 {
        let Some((e, set)) = clashes(model, machine, &rows) else {
            let twin = rows.pop()?;
            rows.insert(if before { at } else { at + 1 }, twin);
            return Some(rows);
        };
        if e != rows[place].entity || !change(machine, &mut rows[place], &set, true, 3000 + k) {
            return None;
        }
    }
    None
}

/// `args` with other values for the inputs that repeat a unique value, and what the call does
/// then; `None` where no value helps.
fn distinct_args(
    model: &SemanticModel,
    machine: &Machine<'_>,
    m: &PortMethod,
    rows: &[Row],
    args: &[String],
) -> Option<(Vec<String>, Verdict)> {
    let first = args.len() - m.choices.len() - m.inputs.len();
    let mut args = args.to_vec();
    for k in 1..=16 {
        let Verdict::Runs(after) = run_timed(machine, m, rows, &args) else {
            return None;
        };
        let Some((entity, set)) = clashes(model, machine, &after) else {
            return Some((args, Verdict::Runs(after)));
        };
        let written = |name: &str| {
            machine.fns(m).iter().any(|f| {
                f.outputs.iter().any(|o| match &o.kind {
                    OutKind::Row { ty, fields, .. } => {
                        super::is_row_type(machine.domain, &machine.port.entities[entity], ty)
                            && fields.iter().any(|(target, a)| {
                                let given = matches!(a, Assigned::Input { input, .. }
                                    if f.inputs[*input].name == name);
                                // The next state of the traces names the value of a tracked one.
                                let entity = &machine.port.entities[entity];
                                given
                                    && set.contains(&target.wire)
                                    && !tracked(entity, &target.wire)
                            })
                    }
                    OutKind::Deleted { .. } => false,
                })
            })
        };
        let at = m.inputs.iter().position(|i| !i.clock && written(&i.name))?;
        let input = &m.inputs[at];
        args[first + at] = fuzzed(machine.domain, &input.ty, &input.limit, 2000 + k);
    }
    None
}
