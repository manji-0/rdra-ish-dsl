//! The HTTP check (docs/design/http-check.md): the calls of the conformance traces as requests to
//! the handlers of the service, with what the model says each answers and leaves in the store.
//!
//! [`walk`] follows the traces with whole rows, [`plan`] finds the place of each value in the
//! request of the API, and [`cases`] writes both down for the runner that [`rust`] or [`ts`] prints
//! into the harness. A call that the generator cannot decide is not sent, and the coverage says so.

mod answer;
pub mod go;
mod lines;
mod machine;
mod plan;
mod reads;
pub mod rust;
#[cfg(test)]
mod tests;
pub mod ts;
mod vary;
mod walk;

use std::collections::{BTreeMap, BTreeSet};

use rdra_ish_core::model::{CmpOpModel, DtoOrder, Number};
use rdra_ish_core::SemanticModel;

use super::api_ir::{self, DtoDecl, DtoField, Operand, Test};
use super::ir::{
    ArgCheck, DomainModel, Field, FieldType, FnDecl, PortDecl, PortEntity, PortMethod, Scalar,
};
use super::service::computed;
use super::{CodegenError, Lang};
use crate::sql::{declared_reads, Dialect, Wire};
use answer::Of;
use machine::{open, Arg, Machine, Refusal, Row, Verdict, ANY, NULL, SOME};
use plan::{Goes, Plan};
use walk::{Step, Steps};

/// The format line every cases file starts with; the runner refuses another.
pub const CASES_FORMAT: &str = "# rdra-ish http cases 1";

/// What the conformance test prints before the faults of the handlers, each on a line that starts
/// with [`HTTP_FAULT`].
pub const HTTP_REPORT: &str = "rdra-ish conformance: the HTTP check fails, first of each API:";

/// The start of a line that names a fault.
pub const HTTP_FAULT: &str = "http: ";

/// What it prints when it found none, with what it called.
pub const HTTP_OK: &str = "rdra-ish http: ok, ";

/// In that line: the APIs of which the service refused each call that the model runs, for a value
/// of its own. Names with `, ` between them, up to a `;` or the end of the line.
pub const HTTP_NEVER_RAN: &str = ", and no call ran of ";

/// What it prints where the service does not send yet.
pub const HTTP_UNWRITTEN: &str = "rdra-ish http: not run: ";

/// What the file that `http_test` names is about.
pub const SENDER: &str = "the HTTP check";

/// The most calls the check sends to one API.
const MOST: usize = 200;

/// The most calls of the traces that get further items.
const JOINED: usize = 12;

/// The cases, and what they cover.
#[derive(Clone, Debug, Default)]
pub struct Cases {
    pub text: String,
    /// The calls the model runs and refuses.
    pub runs: usize,
    pub refused: usize,
    /// The calls again without a caller.
    pub callerless: usize,
    /// The requests for a list.
    pub lists: usize,
    /// The APIs that have a call, and all of them.
    pub called: usize,
    pub apis: usize,
    /// The lines of the coverage statement, but for the counts of a run.
    pub coverage: Vec<String>,
    /// What each API without a call lacks.
    pub uncalled: Vec<(String, String)>,
    /// The lines of the traces that no function explains: none, or a bug in rdra-ish.
    pub lost: Vec<String>,
}

/// Refuses a declaration of `code` that has one of `names`: `items` are the words that declare one,
/// after `public`.
fn refuse_taken(
    code: &str,
    names: &[&str],
    items: &[&str],
    public: &str,
) -> Result<(), CodegenError> {
    let taken = |name: &&&str| {
        items.iter().any(|item| {
            let head = format!("{public}{item} {name}");
            (code.lines().filter_map(|l| l.strip_prefix(&head)))
                .any(|rest| rest.starts_with([' ', '<', '(', ';', ':']))
        })
    };
    // Go declares the values of an enum in a block.
    let in_block = |name: &&&str| {
        (code
            .lines()
            .filter_map(|l| l.strip_prefix('\t')?.strip_prefix(**name)))
        .any(|rest| rest.starts_with(' ') && rest.contains(" = "))
    };
    match names.iter().find(|name| taken(name) || in_block(name)) {
        None => Ok(()),
        Some(name) => Err(CodegenError::Http(format!(
            "a declaration of the model generates the name `{name}`, which the HTTP check takes"
        ))),
    }
}

impl Cases {
    /// What the file holds, for the line that says it is written.
    pub fn summary(&self) -> String {
        let lists = match self.lists {
            0 => String::new(),
            n => format!(", {n} for a list"),
        };
        format!(
            "{} requests that run{lists}, {} refused and {} without a caller, through {} of {} APIs",
            self.runs, self.refused, self.callerless, self.called, self.apis
        )
    }
}

/// Whether `ty` is the type of a row of `e`, or of one of its states.
fn is_row_type(domain: &DomainModel, e: &PortEntity, ty: &str) -> bool {
    super::ts_pbt::is_type_of(domain, e, ty)
}

/// What a request has to be answered with.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Answer {
    Runs(Vec<Row>),
    Refused {
        kind: &'static str,
        status: u16,
        code: String,
        detail: String,
    },
    /// A unique rule refuses the call, which no function checks.
    AnyRefusal,
    /// The DTO, or a parameter of the path, refuses a value.
    NotRead,
    /// Nobody says who calls, and the API has an `auth`.
    NoCaller,
}

/// A request, with its values as the file spells them.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Case {
    path: String,
    caller: Option<String>,
    left: Vec<(String, String)>,
    body: Option<String>,
    answer: Answer,
    /// What the service may refuse it with instead, for a value of its own.
    maybe: Vec<Refusal>,
    /// It holds only where the service's clock is at the time of the request.
    clock: bool,
}

/// Why a call is not sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Unsent {
    OwnValue,
    NoRow,
    OtherRows,
    NoSuchCaller,
    OtherChoice,
}

impl Unsent {
    fn why(self) -> &'static str {
        match self {
            Unsent::OwnValue => "that hang on a value the service picks itself",
            Unsent::NoRow => "refused for what no row shows, such as the id of a deleted one",
            Unsent::OtherRows => "naming a row that the request leads to another of",
            Unsent::NoSuchCaller => {
                "naming no existing row where the request has no place for the key"
            }
            Unsent::OtherChoice => "choosing what the API does not offer",
        }
    }
}

/// The cases of `traces`, whose calls are of the port of `domain`. `header` lines go after the
/// format line.
pub fn cases(
    model: &SemanticModel,
    domain: &DomainModel,
    traces: &str,
    header: &[String],
    lang: Lang,
) -> Cases {
    let mut out = Cases {
        text: format!("{CASES_FORMAT}\n"),
        ..Cases::default()
    };
    for line in header {
        out.text.push_str(&format!("# {line}\n"));
    }
    let Some(port) = domain.port.as_ref() else {
        return out;
    };
    let boundary = api_ir::build(model, domain);
    let machine = Machine { domain, port };
    let Steps {
        calls: steps,
        repeated,
        lost,
    } = walk::steps(model, &machine, traces);
    out.lost = lost;
    out.apis = boundary.apis.len();
    let mut unsent: BTreeMap<Unsent, usize> = BTreeMap::new();
    let mut omitted = Vec::new();
    let mut constant = Vec::new();
    let mut never_run = Vec::new();
    let mut alone = Vec::new();
    let mut swapped = Vec::new();
    let (mut one_item, mut one_row, mut unlike_first) = (Vec::new(), Vec::new(), Vec::new());
    let (mut swapped_further, mut none_refused, mut none_equal) =
        (Vec::new(), Vec::new(), Vec::new());
    let mut shared = Vec::new();
    let (mut unsaid, mut no_auth, mut silent) = (Vec::new(), Vec::new(), Vec::new());
    let (mut at_clock, mut capped) = (0, 0);
    let mut untold = Vec::new();
    // Only which rows a read is of is taken from here, which is the same for every database.
    let declared = match lang {
        Lang::Rust | Lang::TypeScript => declared_reads(model, Dialect::Postgres, Wire::Sqlx),
        Lang::Go => Vec::new(),
    };
    for api in &boundary.apis {
        if lang != Lang::Go && reads::only_reads(port, api) {
            match reads::lists(model, &machine, &boundary, api, &declared) {
                Ok(lists) => {
                    out.text.push_str(&lists.text);
                    out.called += 1;
                    out.lists += lists.requests;
                    match lists.callerless {
                        true => out.callerless += 1,
                        false => no_auth.push(api.id.clone()),
                    }
                    unsaid.extend(lists.unsaid);
                    if !lists.untold.is_empty() {
                        untold.push(format!("{} ({})", api.id, lists.untold.join(", ")));
                    }
                }
                Err(why) => out.uncalled.push((api.id.clone(), why)),
            }
            continue;
        }
        let (planned, left_out) = plan::plan(model, domain, port, &boundary, api);
        let plan = match planned {
            Ok(plan) => plan,
            Err(why) => {
                out.uncalled.push((api.id.clone(), why));
                continue;
            }
        };
        omitted.extend(left_out);
        let mut seen = BTreeSet::new();
        let mut found: Vec<(Step<'_>, Case, String)> = Vec::new();
        let mut why_not = BTreeSet::new();
        let of_api = |s: &&Step<'_>| s.method.action == plan.method.action;
        let calls: Vec<&Step<'_>> = steps.iter().filter(of_api).collect();
        // First, so that it is one of those kept.
        let varied = vary::varied(model, &machine, &plan, &calls);
        let traced = (calls.iter().enumerate())
            .map(|(n, step)| walk::beside(model, &machine, step, n % 2 == 0));
        let steps: Vec<Step<'_>> = varied.into_iter().chain(traced).collect();
        let mut shares = false;
        let joined: Vec<Step<'_>> = (steps.iter().filter(|s| s.refused.is_none()))
            .take(JOINED)
            .flat_map(|step| {
                let (steps, clash) = lines::joined(model, &machine, &plan, step);
                shares |= clash;
                steps
            })
            .collect();
        if shares {
            shared.push(api.id.clone());
        }
        for step in joined.into_iter().chain(steps) {
            match case(model, &machine, &plan, &step) {
                Ok(case) => {
                    let mut text = String::new();
                    write_case(&mut text, &machine, &plan, &step, &case);
                    if seen.insert(text.clone()) {
                        found.push((step, case, text));
                    }
                }
                Err(why) => {
                    why_not.insert((step.state, step.args.clone(), why));
                }
            }
        }
        let reasons: BTreeSet<Unsent> = why_not.iter().map(|(_, _, why)| *why).collect();
        for (_, _, why) in why_not {
            *unsent.entry(why).or_default() += 1;
        }
        unsaid.extend(plan.unsaid.iter().cloned());
        if api.response.is_empty() {
            silent.push(api.id.clone());
        }
        let kept = spread(
            found
                .iter()
                .map(|(step, case, _)| signature(step, case))
                .collect(),
        );
        capped += found.len() - kept.len();
        if kept.is_empty() {
            let reasons: Vec<&str> = reasons.into_iter().map(Unsent::why).collect();
            let why = match reasons.is_empty() {
                true => format!("the traces never call {}", plan.method.action),
                false => format!("the traces have only calls {}", reasons.join(", and ")),
            };
            out.uncalled.push((api.id.clone(), why));
            continue;
        }
        out.called += 1;
        match (plan.api.auth.as_deref(), &plan.caller) {
            (Some("none"), _) => {}
            (Some(_), Some(_)) => {
                let steady = || kept.iter().map(|i| &found[*i]).filter(|(_, c, _)| !c.clock);
                let runs = steady().find(|(_, c, _)| matches!(c.answer, Answer::Runs(_)));
                if let Some((step, case, _)) = runs.or_else(|| steady().next()) {
                    // What the service finds by the session goes with it.
                    let case = Case {
                        caller: None,
                        left: Vec::new(),
                        answer: Answer::NoCaller,
                        maybe: Vec::new(),
                        ..case.clone()
                    };
                    write_case(&mut out.text, &machine, &plan, step, &case);
                    out.callerless += 1;
                } else {
                    no_auth.push(api.id.clone());
                }
            }
            _ => no_auth.push(api.id.clone()),
        }
        let named = &machine.fns(plan.method)[0].rows;
        let mut beside = vec![false; named.len()];
        let before = out.runs;
        let places = places(&machine, &plan);
        let mut values: Vec<BTreeSet<String>> = vec![BTreeSet::new(); places.len()];
        // Whether a request has several items, and per field of an item whether two of one request
        // have other values.
        let mut several = false;
        let items = plan.lines.as_ref();
        let mut apart = vec![false; items.map_or(0, |l| l.first.len())];
        // The fields that hold one value in each further item, and whether one such item is
        // refused, or like another one.
        let mut alike_further = items.map_or(Vec::new(), |l| alike_fields(&machine, &plan, l));
        let (mut refused_further, mut equal_items) = (false, false);
        let mut alike: BTreeSet<(usize, usize)> = (0..places.len())
            .flat_map(|b| (0..b).map(move |a| (a, b)))
            // One value of the call may go to two places.
            .filter(|(a, b)| places[*a].2 == places[*b].2 && places[*a].1 != places[*b].1)
            .collect();
        for i in kept {
            let (step, case, text) = &found[i];
            at_clock += usize::from(case.clock);
            if let (Some(lines), false) = (items, case.answer == Answer::NotRead) {
                let first = lines::first(&machine, &plan, lines, &step.args);
                let all: Vec<&Vec<String>> = [&first].into_iter().chain(&step.more).collect();
                equal_items |= (1..all.len()).any(|i| all[..i].contains(&all[i]));
                refused_further |=
                    all.len() > 1 && !matches!(case.answer, Answer::Runs(_) | Answer::NoCaller);
            }
            if matches!(case.answer, Answer::Runs(_)) {
                out.runs += 1;
                let text = |i: usize| part_text(&machine, &plan, &step.args, places[i].1);
                alike.retain(|(a, b)| text(*a) == text(*b));
                for r in &step.beside {
                    beside[*r] = true;
                }
                for (i, values) in values.iter_mut().enumerate() {
                    values.insert(text(i));
                }
                if let Some(lines) = items {
                    several |= !step.more.is_empty();
                    // The fields of an item are the last places.
                    let sent = (0..lines.first.len()).filter(|j| lines.first[*j].is_some());
                    let own = places.len() - sent.clone().count();
                    for (values, j) in values[own..].iter_mut().zip(sent) {
                        values.extend(step.more.iter().map(|item| item[j].clone()));
                    }
                    alike_further.retain(|(a, b)| step.more.iter().all(|i| i[*a] == i[*b]));
                    let first = lines::first(&machine, &plan, lines, &step.args);
                    for (j, apart) in apart.iter_mut().enumerate() {
                        *apart |= step.more.iter().any(|item| item[j] != first[j]);
                    }
                }
            } else {
                out.refused += 1;
            }
            out.text.push_str(text);
        }
        if out.runs == before {
            never_run.push(api.id.clone());
            continue;
        }
        let only = (named.iter().zip(&beside)).filter(|(_, beside)| !**beside);
        let only: BTreeSet<String> = only
            .map(|(row, _)| format!("{} ({})", api.id, row.entity))
            .collect();
        alone.extend(only);
        // The key of a row that has another beside it is read, or the wrong one changes.
        let told = |(i, _): plan::Part| beside.get(i).copied().unwrap_or(false);
        let fields = (places.iter().zip(&values)).skip(plan.params.len());
        let same = fields.filter(|((_, at, _), values)| values.len() == 1 && !told(*at));
        constant.extend(same.map(|((name, ..), _)| name.clone()));
        match items {
            Some(lines) if several => {
                let fields = (lines.item.fields.iter().zip(&lines.first).zip(&apart))
                    .filter(|((_, part), apart)| part.is_some() && !**apart)
                    .map(|((f, _), _)| format!("{}.{}", lines.item.id, f.field.wire));
                unlike_first.extend(fields.filter(|name| !constant.contains(name)));
                let name =
                    |j: usize| format!("{}.{}", lines.item.id, lines.item.fields[j].field.wire);
                let pairs = alike_further.iter().map(|(a, b)| (name(*a), name(*b)));
                let new = pairs.filter(|(a, b)| !(constant.contains(a) && constant.contains(b)));
                swapped_further.extend(new.map(|(a, b)| format!("{a} and {b}")));
                let step = machine.fns(lines.step);
                let refuses = |f: &&FnDecl| f.rows.len() > 1 || !f.conditions.is_empty();
                if !refused_further && step.iter().any(refuses) {
                    none_refused.push(api.id.clone());
                }
                if !equal_items && lines.list.max != Some(1) {
                    none_equal.push(api.id.clone());
                }
            }
            Some(_) => one_item.push(api.id.clone()),
            None if creates_more(port, plan.method) => one_row.push(api.id.clone()),
            None => {}
        }
        let pairs = (0..places.len()).flat_map(|b| (0..b).map(move |a| (a, b)));
        for (a, b) in pairs.filter(|pair| alike.contains(pair)) {
            // A field with one value is named above already.
            if ![a, b].iter().all(|i| constant.contains(&places[*i].0)) {
                swapped.push(format!("{} and {}", places[a].0, places[b].0));
            }
        }
    }
    let uncalled = (out.uncalled.iter()).map(|(api, why)| format!("no call of {api}: {why}"));
    let mut lines: Vec<String> = uncalled.collect();
    if !omitted.is_empty() {
        lines.push(format!(
            "never sent, since no maps_field ties it to a column the use case takes: {}",
            omitted.join(", ")
        ));
    }
    if !never_run.is_empty() {
        lines.push(format!(
            "only refused calls, so a handler that refuses each passes: {}",
            never_run.join(", ")
        ));
    }
    if !alone.is_empty() {
        lines.push(format!(
            "one row in every call that runs, so a handler that takes any passes: {}",
            alone.join(", ")
        ));
    }
    if !constant.is_empty() {
        lines.push(format!(
            "one value in every call that runs, so a handler that ignores it passes: {}",
            constant.join(", ")
        ));
    }
    if !untold.is_empty() {
        lines.push(format!(
            "not told by the rows of a list, so a handler that leaves it out passes: {}",
            untold.join(", ")
        ));
    }
    if !swapped.is_empty() {
        lines.push(format!(
            "the same value in both in every call that runs, so a handler that swaps them passes: {}",
            swapped.join(", ")
        ));
    }
    if !one_item.is_empty() {
        lines.push(format!(
            "one item in the list of every call that runs, so a handler that takes the first alone passes: {}",
            one_item.join(", ")
        ));
    }
    if !one_row.is_empty() {
        lines.push(format!(
            "one row of the several that the use case can create, since the request has no list for them: {}",
            one_row.join(", ")
        ));
    }
    if !swapped_further.is_empty() {
        lines.push(format!(
            "the same value in both in every item of a list after its first, so a handler that swaps them there passes: {}",
            swapped_further.join(", ")
        ));
    }
    if !none_refused.is_empty() {
        lines.push(format!(
            "no item of a list after its first is refused, so a handler that leaves such an item out passes: {}",
            none_refused.join(", ")
        ));
    }
    if !shared.is_empty() {
        lines.push(format!(
            "no two items of a list share a value that has to be unique, since the database alone refuses them, so a handler that leaves one out passes: {}",
            shared.join(", ")
        ));
    }
    if !none_equal.is_empty() {
        lines.push(format!(
            "no two items of a list are equal, so a handler that keeps one of them passes: {}",
            none_equal.join(", ")
        ));
    }
    if !unlike_first.is_empty() {
        lines.push(format!(
            "the same value in each item of a list, so a handler that takes the first one's for all passes: {}",
            unlike_first.join(", ")
        ));
    }
    if !unsaid.is_empty() {
        unsaid.sort();
        unsaid.dedup();
        lines.push(format!(
            "not compared in the body, since no maps_field ties it to a column of its type in the one row of its entity in the call: {}",
            unsaid.join(", ")
        ));
    }
    if !silent.is_empty() {
        lines.push(format!(
            "no body compared, since the model has no response for it: {}",
            silent.join(", ")
        ));
    }
    if !no_auth.is_empty() {
        lines.push(format!(
            "not tried without a caller, since the model has no `auth` or no actor for it, or each call needs the clock: {}",
            no_auth.join(", ")
        ));
    }
    for (why, n) in unsent {
        lines.push(format!("not sent: {n} calls {}", why.why()));
    }
    if at_clock > 0 {
        lines.push(format!(
            "sent only where {} is true: {at_clock} at the very time a condition compares with",
            match lang {
                Lang::TypeScript => "setsClock",
                Lang::Rust => "SETS_CLOCK",
                Lang::Go => "httpSetsClock",
            }
        ));
    }
    if capped > 0 {
        lines.push(format!("not sent: {capped} past {MOST} of one API"));
    }
    if repeated > 0 {
        lines.push(format!(
            "not sent: the calls of {repeated} traces from where two rows share the value of a unique rule"
        ));
    }
    if !out.lost.is_empty() {
        lines.push(format!(
            "not sent: {} lines of the traces that the generated functions do not explain, a bug in rdra-ish: {}",
            out.lost.len(),
            out.lost[0]
        ));
    }
    out.coverage = lines;
    out
}

/// Whether the use case of `method` has a step that adds rows to a call.
fn creates_more(port: &PortDecl, method: &PortMethod) -> bool {
    (port.methods.iter()).any(|m| m.usecase == method.usecase && m.adds.is_some())
}

/// What tells a case from the others of its API.
fn signature(step: &Step<'_>, case: &Case) -> String {
    let answer = match &case.answer {
        Answer::Runs(_) => "runs".to_string(),
        Answer::Refused { code, .. } => code.clone(),
        Answer::AnyRefusal => "refused".to_string(),
        Answer::NotRead => "not read".to_string(),
        Answer::NoCaller => "no caller".to_string(),
    };
    match step.more.len() {
        0 => answer,
        n => format!("{answer}, {n} more"),
    }
}

/// The places of at most [`MOST`] of these, as many of each signature as there is room for.
fn spread(signatures: Vec<String>) -> Vec<usize> {
    let mut groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, signature) in signatures.iter().enumerate() {
        groups.entry(signature).or_default().push(i);
    }
    let longest = groups.values().map(Vec::len).max().unwrap_or(0);
    let by_turns = (0..longest).flat_map(|k| groups.values().filter_map(move |g| g.get(k)));
    let mut kept: Vec<usize> = by_turns.copied().take(MOST).collect();
    kept.sort_unstable();
    kept
}

/// The arguments of a call as the service has them, the ones that the request has no place for by
/// their places, and whether there is one that the service picks itself.
type Opened = (Vec<Arg>, Vec<(String, usize)>, bool);

fn opened(machine: &Machine<'_>, plan: &Plan<'_>, step: &Step<'_>) -> Result<Opened, Unsent> {
    let fns = machine.fns(plan.method);
    let first = fns[0];
    let mut args = Vec::new();
    let mut left = Vec::new();
    let mut own = false;
    let inputs = plan.method.rows.len();
    for (i, ((name, goes), text)) in plan.args.iter().zip(&step.args).enumerate() {
        let mut arg = Arg::known(text);
        match goes {
            Goes::Sent => {}
            Goes::Left => {
                let entity = &first.rows[i].entity;
                if machine.find(&step.rows, entity, text).is_none() {
                    return Err(Unsent::NoSuchCaller);
                }
                left.push((name.clone(), i));
            }
            Goes::Follows => {
                if !leads_to(machine, step, i) {
                    return Err(Unsent::OtherRows);
                }
            }
            Goes::Fixed => {
                let choice = &plan.method.choices[i - inputs - plan.method.inputs.len()];
                let offered = fns.iter().any(|f| {
                    let mut chosen = f.chosen.iter().filter(|c| f.choice_name(c) == choice.name);
                    chosen.any(|c| c.value.wire == *text)
                });
                if !offered {
                    return Err(Unsent::OtherChoice);
                }
            }
            Goes::Clock => arg.stored = SOME.to_string(),
            Goes::Own => {
                own = true;
                let nullable = plan.method.inputs[i - inputs].nullable;
                let of_lines = plan.lines.as_ref().is_some_and(|l| l.keys.contains(&i));
                arg = Arg {
                    read: None,
                    stored: match nullable {
                        _ if of_lines => lines::picked(text),
                        true => ANY.to_string(),
                        false => SOME.to_string(),
                    },
                };
            }
        }
        args.push(arg);
    }
    Ok((args, left, own))
}

/// The request of the call `step`, and its answer.
fn case(
    model: &SemanticModel,
    machine: &Machine<'_>,
    plan: &Plan<'_>,
    step: &Step<'_>,
) -> Result<Case, Unsent> {
    let (args, left, own) = opened(machine, plan, step)?;
    let now = lines::follow(machine, plan, step, &args, false);
    let later = lines::follow(machine, plan, step, &args, true);
    let clock = (&now.verdict, &now.maybe) != (&later.verdict, &later.maybe);
    let (verdict, maybe) = (now.verdict, now.maybe);
    let answer = if !is_read(machine, plan, &step.args, &step.more) {
        Answer::NotRead
    } else {
        match (verdict, &step.refused) {
            // With another value of its own the service runs a call that the traces refuse for it.
            (Verdict::Runs(mut rows), refused) if refused.is_none() || !maybe.is_empty() => {
                let of_call = machine.fns(step.method)[0].rows.iter().zip(&step.args);
                let mut named: Vec<(String, String)> = of_call
                    .map(|(row, key)| (row.entity.clone(), key.clone()))
                    .collect();
                named.extend(now.named);
                renewed(model, machine, &named, &mut rows);
                lines::open_keys(&mut rows);
                Answer::Runs(rows)
            }
            (
                Verdict::Refused(Refusal {
                    kind,
                    status,
                    code,
                    detail,
                }),
                Some(_),
            ) => Answer::Refused {
                kind,
                status,
                code,
                detail,
            },
            (Verdict::Runs(_), Some(_)) if step.taken && !own => Answer::AnyRefusal,
            (Verdict::Runs(_), Some(_)) if !own => return Err(Unsent::NoRow),
            _ => return Err(Unsent::OwnValue),
        }
    };
    let clock = clock && answer != Answer::NotRead;
    let now = Now::of(plan, step);
    let part = |p| part_text(machine, plan, &step.args, p);
    let mut path = String::new();
    let mut rest = plan.api.path.as_str();
    while let Some((before, after)) = rest.split_once('{') {
        let (name, after) = after.split_once('}').unwrap_or((after, ""));
        path.push_str(before);
        let i = plan.api.path_params.iter().position(|p| p.name == name);
        if let Some(i) = i {
            let ty = id_free(machine, part_type(machine, plan, plan.params[i]));
            path.push_str(&encoded(&now.placed(ty, &part(plan.params[i]))));
        }
        rest = after;
    }
    path.push_str(rest);
    let left = (left.into_iter())
        .map(|(name, i)| (name, now.key(machine, plan, i, &step.args[i])))
        .collect();
    let body = plan.request.map(|dto| {
        let object = |fields: &[DtoField], parts: &[Option<plan::Part>], texts: &[String]| {
            let of = fields.iter().zip(parts).zip(texts);
            let members = of.filter_map(|((field, at), text)| {
                let ty = id_free(machine, part_type(machine, plan, (*at)?));
                let text = now.placed(ty, text);
                let value = match field.wire {
                    _ if text == NULL => "null".to_string(),
                    Scalar::Int | Scalar::Bool => text,
                    _ => json(&text),
                };
                Some(format!("{}: {value}", json(&field.field.wire)))
            });
            members.collect::<Vec<_>>()
        };
        let texts: Vec<String> = (plan.fields.iter())
            .map(|at| at.map_or(NULL.to_string(), part))
            .collect();
        let mut members = object(&dto.fields, &plan.fields, &texts);
        if let Some(lines) = &plan.lines {
            let first = lines::first(machine, plan, lines, &step.args);
            let items = std::iter::once(&first).chain(&step.more).map(|item| {
                let members = object(&lines.item.fields, &lines.first, item);
                format!("{{{}}}", members.join(", "))
            });
            let items: Vec<String> = items.collect();
            members.push(format!(
                "{}: [{}]",
                json(&lines.list.wire),
                items.join(", ")
            ));
        }
        format!("{{{}}}", members.join(", "))
    });
    Ok(Case {
        path,
        caller: plan.caller.clone(),
        left,
        body,
        maybe: match answer {
            Answer::Runs(_) | Answer::Refused { .. } => maybe,
            _ => Vec::new(),
        },
        answer,
        clock,
    })
}

/// Opens the columns that the update of a row changes by itself, `@on_update(..)` and `@version`,
/// in the rows the call names: the functions leave them to the service or its database.
fn renewed(
    model: &SemanticModel,
    machine: &Machine<'_>,
    named: &[(String, String)],
    rows: &mut [Row],
) {
    for (named, key) in named {
        let Some(at) = machine.find(rows, named, key) else {
            continue;
        };
        let columns = &machine.port.entities[rows[at].entity].columns;
        let entity = model.entities.iter().find(|(_, e)| e.id == *named);
        let renews = |wire: &str| {
            let of = entity.and_then(|(_, e)| e.columns.iter().find(|c| c.name == wire));
            of.is_some_and(|c| c.on_update.is_some() || c.is_version)
        };
        for (i, text) in rows[at].texts.iter_mut().enumerate() {
            let from = computed::sources(columns, i);
            if from.iter().any(|s| renews(&columns[*s].wire)) {
                *text = ANY.to_string();
            }
        }
    }
}

/// Whether the call names as row `r` the parent of the row that leads to it.
fn leads_to(machine: &Machine<'_>, step: &Step<'_>, r: usize) -> bool {
    let fns = machine.fns(step.method);
    let first = fns[0];
    first.checks.iter().all(|c| {
        let ArgCheck::Link {
            child,
            child_field,
            parent,
            ..
        } = c
        else {
            return true;
        };
        if *parent != r {
            return true;
        }
        let entity = &first.rows[*child].entity;
        let Some(at) = machine.find(&step.rows, entity, &step.args[*child]) else {
            return true;
        };
        machine.column(&step.rows[at], &child_field.wire) == Some(&step.args[r])
    })
}

/// The column that the part of an argument is, or the type of an input.
fn part_type<'d>(machine: &Machine<'d>, plan: &Plan<'d>, (i, part): plan::Part) -> &'d FieldType {
    let rows = plan.method.rows.len();
    if let Some(input) = i.checked_sub(rows).and_then(|k| plan.method.inputs.get(k)) {
        return &input.ty;
    }
    if i < rows {
        let entity = &machine.fns(plan.method)[0].rows[i].entity;
        let of = machine.port.entities.iter().find(|e| e.entity == *entity);
        if let Some(column) = of.and_then(|e| e.key.parts.get(part)) {
            return &column.ty;
        }
    }
    &FieldType::Scalar(Scalar::String)
}

/// The text of the part of an argument: a key over several columns is its columns, with commas.
fn part_text(
    machine: &Machine<'_>,
    plan: &Plan<'_>,
    args: &[String],
    (i, part): plan::Part,
) -> String {
    let several = i < plan.method.rows.len() && {
        let entity = &machine.fns(plan.method)[0].rows[i].entity;
        let of = machine.port.entities.iter().find(|e| e.entity == *entity);
        of.is_some_and(|e| e.key.parts.len() > 1)
    };
    match several {
        true => args[i].split(',').nth(part).unwrap_or_default().to_string(),
        false => args[i].clone(),
    }
}

/// What a request carries: per field and parameter its name, the part of an argument it is, and
/// its type as the wire has it.
fn places<'d>(machine: &Machine<'d>, plan: &Plan<'d>) -> Vec<(String, plan::Part, FieldType)> {
    let params = (plan.api.path_params.iter().zip(&plan.params)).map(|(param, at)| {
        let ty = machine.domain.scalar(part_type(machine, plan, *at));
        (
            format!("{}.{}", plan.api.id, param.name),
            *at,
            wire(ty.unwrap_or(Scalar::String)),
        )
    });
    let of_call = plan.request.map(|dto| (dto, &plan.fields));
    let of_item = plan.lines.as_ref().map(|lines| (lines.item, &lines.first));
    let fields = of_call.into_iter().chain(of_item).flat_map(|(dto, parts)| {
        (dto.fields.iter().zip(parts)).filter_map(|(field, at)| {
            let at = (*at)?;
            let ty = field_type(machine, plan, field, at);
            Some((format!("{}.{}", dto.id, field.field.wire), at, ty))
        })
    });
    params.chain(fields).collect()
}

fn wire(scalar: Scalar) -> FieldType {
    match scalar {
        Scalar::Money | Scalar::Decimal => FieldType::Scalar(Scalar::Decimal),
        other => FieldType::Scalar(other),
    }
}

/// The type of a field, the same for two that take each other's value: an enum refuses the value
/// of another.
fn field_type(
    machine: &Machine<'_>,
    plan: &Plan<'_>,
    field: &DtoField,
    at: plan::Part,
) -> FieldType {
    match part_type(machine, plan, at) {
        FieldType::Enum(name) => FieldType::Enum(name.clone()),
        _ => wire(field.wire),
    }
}

/// The pairs of fields of an item that take each other's value.
fn alike_fields(
    machine: &Machine<'_>,
    plan: &Plan<'_>,
    lines: &plan::Lines<'_>,
) -> Vec<(usize, usize)> {
    let types: Vec<Option<FieldType>> = (lines.item.fields.iter().zip(&lines.first))
        .map(|(field, at)| at.map(|at| field_type(machine, plan, field, at)))
        .collect();
    (0..types.len())
        .flat_map(|b| (0..b).map(move |a| (a, b)))
        .filter(|(a, b)| types[*a].is_some() && types[*a] == types[*b])
        .collect()
}

/// Whether the DTO and the path take every value of the request, whose list has the items `more`
/// after its first.
fn is_read(machine: &Machine<'_>, plan: &Plan<'_>, args: &[String], more: &[Vec<String>]) -> bool {
    let sized = plan.lines.as_ref().is_none_or(|lines| {
        let items = u32::try_from(more.len() + 1).unwrap_or(u32::MAX);
        lines.list.min.is_none_or(|min| items >= min)
            && lines.list.max.is_none_or(|max| items <= max)
    });
    sized && reads_items(machine, plan, args, more)
}

/// [`is_read`], for a list of any size.
fn reads_items(
    machine: &Machine<'_>,
    plan: &Plan<'_>,
    args: &[String],
    more: &[Vec<String>],
) -> bool {
    let part = |p| part_text(machine, plan, args, p);
    let path = (plan.api.path_params.iter().zip(&plan.params)).all(|(param, at)| {
        (param.typed.as_ref()).is_none_or(|f| takes(machine.domain, f, &part(*at)))
    });
    let body = plan.request.is_none_or(|dto| {
        let texts: Vec<String> = (plan.fields.iter())
            .map(|at| at.map_or(NULL.to_string(), part))
            .collect();
        reads(machine.domain, dto, &texts)
    });
    let items = plan.lines.as_ref().is_none_or(|lines| {
        let first = lines::first(machine, plan, lines, args);
        ([first].iter().chain(more)).all(|item| reads(machine.domain, lines.item, item))
    });
    path && body && items
}

/// Whether `dto` takes a value with these texts, one per field.
fn reads(domain: &DomainModel, dto: &DtoDecl, texts: &[String]) -> bool {
    (dto.fields.iter().zip(texts)).all(|(f, text)| takes(domain, f, text))
        && dto.checks.iter().all(|c| holds(&c.holds, texts))
}

/// Whether the field holds `text`, as its reader decides it.
fn takes(domain: &DomainModel, field: &DtoField, text: &str) -> bool {
    if text == NULL {
        return field.field.nullable;
    }
    let of_type = match (&field.field.ty, field.wire) {
        (FieldType::Enum(name), _) => (domain.enums.iter().filter(|e| e.name == *name))
            .any(|e| e.values.iter().any(|v| v.wire == text)),
        (_, Scalar::Int) => text.parse::<i64>().is_ok(),
        (_, Scalar::Bool) => ["true", "false"].contains(&text),
        (_, Scalar::Money | Scalar::Decimal) => {
            let unsigned = text.trim_start_matches('-');
            let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
            let count = |digits: &str| u32::try_from(digits.len()).unwrap_or(u32::MAX);
            field.digits().is_none_or(|(before, after)| {
                count(whole.trim_start_matches('0')) <= before
                    && count(fraction.trim_end_matches('0')) <= after
            })
        }
        _ => true,
    };
    let length = text.chars().count();
    let long = (field.detail.min_length).is_none_or(|min| length >= min as usize)
        && (field.detail.length).is_none_or(|max| length <= max as usize);
    let in_range = (field.range.as_ref())
        .is_none_or(|range| Number::parse(text).is_some_and(|n| range.contains(&n)));
    of_type && long && in_range && field.format.is_none_or(|f| f.takes(text))
}

/// Whether the values of a DTO meet a `@check` of it: a null operand meets `!=` and nothing else.
fn holds(test: &Test, texts: &[String]) -> bool {
    match test {
        Test::Not(inner) => !holds(inner, texts),
        Test::And(all) => all.iter().all(|t| holds(t, texts)),
        Test::Or(any) => any.iter().any(|t| holds(t, texts)),
        Test::Null(i) => texts[*i] == NULL,
        Test::Compare {
            order,
            left,
            op,
            right,
        } => {
            let right = match right {
                Operand::Field(i) => &texts[*i],
                Operand::Literal(text) => text,
            };
            let left = &texts[*left];
            if left == NULL || right == NULL {
                return *op == CmpOpModel::Ne;
            }
            let order = match order {
                DtoOrder::Int | DtoOrder::Decimal => {
                    let numbers = Number::parse(left).zip(Number::parse(right));
                    numbers.and_then(|(l, r)| l.partial_cmp(&r))
                }
                DtoOrder::Text | DtoOrder::Time | DtoOrder::Bool => Some(left.cmp(right)),
            };
            order.is_some_and(|o| match op {
                CmpOpModel::Eq | CmpOpModel::In => o.is_eq(),
                CmpOpModel::Ne | CmpOpModel::NotIn => o.is_ne(),
                CmpOpModel::Lt => o.is_lt(),
                CmpOpModel::Le => o.is_le(),
                CmpOpModel::Gt => o.is_gt(),
                CmpOpModel::Ge => o.is_ge(),
            })
        }
    }
}

/// The minute of the model's clock at a call: the runner sends the times of the traces as far from
/// the time of the request as they are from it.
struct Now(i64);

impl Now {
    fn of(plan: &Plan<'_>, step: &Step<'_>) -> Self {
        let clock = plan.args.iter().position(|(_, goes)| *goes == Goes::Clock);
        Now(clock.and_then(|i| minute(&step.args[i])).unwrap_or(0))
    }

    /// `text` of a column of type `ty` as the file spells it: a time by its distance.
    fn placed(&self, ty: &FieldType, text: &str) -> String {
        const DAY: i64 = 24 * 60;
        match (ty, minute(text)) {
            (FieldType::Scalar(Scalar::Date), Some(at)) if text.len() == 10 => {
                format!("{{{{d:{}}}}}", (at - self.0).div_euclid(DAY))
            }
            (FieldType::Scalar(Scalar::DateTime), Some(at)) if text.len() > 10 => {
                match at - self.0 {
                    apart if apart % DAY == 0 => format!("{{{{dt:{}}}}}", apart / DAY),
                    apart => format!("{{{{m:{apart}}}}}"),
                }
            }
            _ => text.to_string(),
        }
    }

    fn key(&self, machine: &Machine<'_>, plan: &Plan<'_>, i: usize, text: &str) -> String {
        let parts = text.split(',').enumerate();
        let placed = parts
            .map(|(part, t)| self.placed(id_free(machine, part_type(machine, plan, (i, part))), t));
        placed.collect::<Vec<_>>().join(",")
    }

    fn row(&self, machine: &Machine<'_>, row: &Row) -> String {
        let e = &machine.port.entities[row.entity];
        let texts = (e.columns.iter().zip(&row.texts))
            .map(|(c, t)| self.column(machine, c, t))
            .collect::<Vec<_>>();
        format!("{} {}", e.entity, texts.join(" "))
    }

    fn column(&self, machine: &Machine<'_>, column: &Field, text: &str) -> String {
        match open(text) {
            true => text.to_string(),
            false => self.placed(id_free(machine, &column.ty), text),
        }
    }
}

/// The scalar an id of one column holds, for one of a time; `ty` for any other.
fn id_free<'t>(machine: &Machine<'_>, ty: &'t FieldType) -> &'t FieldType {
    match (ty, machine.domain.scalar(ty)) {
        (FieldType::Id(_), Some(Scalar::Date)) => &FieldType::Scalar(Scalar::Date),
        (FieldType::Id(_), Some(Scalar::DateTime)) => &FieldType::Scalar(Scalar::DateTime),
        _ => ty,
    }
}

/// The minutes from the start of 2026, the first of the model's clock, to the date `text`, or to
/// the time where it is a whole minute in UTC, as the traces spell one.
fn minute(text: &str) -> Option<i64> {
    let of_day = match text.len() {
        10 => 0,
        _ => {
            let time = text.get(10..)?.strip_prefix('T')?.strip_suffix(":00Z")?;
            let (hours, minutes) = time.split_once(':')?;
            hours.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?
        }
    };
    Some(day(text)? * 24 * 60 + of_day)
}

/// The days from 2026-01-01, the first of the model's clock, to the date `text` starts with.
fn day(text: &str) -> Option<i64> {
    let date = text.get(..10)?;
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let of = |y: i64, m: i64, d: i64| {
        // The year from March, so that a leap day is its last.
        let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
        365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + d
    };
    Some(of(y, m, d) - of(2026, 1, 1))
}

/// `text` as a segment of a path, but for the marks of a time, which the runner replaces.
fn encoded(text: &str) -> String {
    if text.starts_with("{{") {
        return text.to_string();
    }
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn json(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// A case as lines: `H` the request, `L` a key it has no place for, `B` its body, `N` how many items its list has where it has several, `R` the rows
/// before it, `M` a refusal it may get instead, then the rows after it (`E`), what the body says of one (`A`) and `C`, or `X` with the
/// refusal. A list ([`reads`]) has an `A` for each item, and ends with `G`: whether they have an order, whether
/// the read has pages, and the member of the body that holds them, `*` for its one array.
fn write_case(
    out: &mut String,
    machine: &Machine<'_>,
    plan: &Plan<'_>,
    step: &Step<'_>,
    case: &Case,
) {
    let now = Now::of(plan, step);
    out.push_str(&format!(
        "H {} {} {} {}{}\n",
        plan.api.id,
        plan.api.method,
        case.path,
        case.caller.as_deref().unwrap_or("~"),
        if case.clock { " clock" } else { "" }
    ));
    for (name, text) in &case.left {
        out.push_str(&format!("L {name} {text}\n"));
    }
    if let Some(body) = &case.body {
        out.push_str(&format!("B {body}\n"));
    }
    if !step.more.is_empty() {
        out.push_str(&format!("N {}\n", step.more.len() + 1));
    }
    for row in &step.rows {
        out.push_str(&format!("R {}\n", now.row(machine, row)));
    }
    for r in &case.maybe {
        out.push_str(&format!("M {} {} {}\n", r.status, r.code, r.detail));
    }
    match &case.answer {
        Answer::Runs(rows) => {
            for row in rows {
                out.push_str(&format!("E {}\n", now.row(machine, row)));
            }
            for said in &plan.said {
                let row = match said.of {
                    Of::New => "+".to_string(),
                    Of::Named(i) => now.key(machine, plan, i, &step.args[i]),
                };
                let fields = said.fields.join(" ");
                out.push_str(&format!("A {} {row} {fields}\n", said.entity));
            }
            out.push_str("C\n");
        }
        Answer::Refused {
            kind,
            status,
            code,
            detail,
        } => out.push_str(&format!("X {kind} {status} {code} {detail}\n")),
        Answer::AnyRefusal => out.push_str("X -\n"),
        Answer::NotRead => out.push_str("X request\n"),
        Answer::NoCaller => out.push_str("X caller\n"),
    }
}
