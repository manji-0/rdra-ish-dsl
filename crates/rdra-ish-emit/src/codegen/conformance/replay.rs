//! `codegen --replay <CASE>` (docs/design/pbt-conformance.md, "Attributing a failure"): a case
//! in the traces format, such as the counterexample of the `--pbt` property, followed through
//! the model's own step relation, one call at a time, to say who is wrong when a service fails
//! it. When the model agrees with every step, the case is a run of the model and the service
//! is wrong. When it disagrees, the model port (the generated core and its store) wrote an
//! answer the model does not give: a bug of the generator. A case the model cannot hold at
//! all is outside it.
//!
//! The system is built at as many rows per entity as the case names, so a case with two
//! orders runs against the model at two orders. Its ids are not its slots: the model creates
//! a row in the lowest slot never used, while a case may create its second id first. Each id
//! is bound to the slot the model creates it in, and the states are compared through that
//! binding. No state is decoded from the case's abstract lines but the seed, which is matched
//! against the model's initial states, or else found by a BFS at the seed's own bounds and
//! lifted. Each call takes one `moves_of` of the current state; the path the case takes is
//! then handed to `TransitionSystem::replay`.

use std::collections::{BTreeSet, HashMap};
use std::num::NonZeroU8;

use rdra_ish_core::lifecycle::{
    ActId, At, Birth, Bounds, Caps, Domain, Effect, EntId, GuardWhy, ParamRole, Pred, State,
    StateSlice, Term, TransitionSystem, Value, VarKind,
};
use rdra_ish_core::SemanticModel;

use super::eval::{self, column_var};
use super::{mark_text, owner_var, Cx, LeftOut, ID_BAND, TRACES_FORMAT};
use crate::codegen::ir::{
    Addend, Amount, Assigned, CondGuard, DomainModel, Expr, Field, FieldType, FnDecl, Lit, OutKind,
    PortArg, PortDecl, PortEntity, PortMethod, RowIds, RowOut, TimeOperand,
};

/// Who a failing service run of the case points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The model agrees with every step: a service that fails the case is wrong.
    Service,
    /// The model disagrees with a step: the case's answer is not the model's, so the
    /// generated core or the model port's store is wrong.
    Core,
    /// The case is outside what the model can hold: neither is shown wrong.
    Outside,
}

/// What `replay` found: one line per trace and per disagreement, and the verdict.
#[derive(Clone, Debug)]
pub struct Replayed {
    pub lines: Vec<String>,
    pub verdict: Verdict,
}

/// The most states the BFS that looks for a seed at a reached state explores.
pub const SEED_STATES: usize = 1 << 16;

/// Replays every trace of the case `text` against `model`, whose domain (with its port) is
/// `domain`. `Err` for a case that does not parse.
pub fn replay(model: &SemanticModel, domain: &DomainModel, text: &str) -> Result<Replayed, String> {
    let port = domain
        .harness()
        .ok_or("the model has no conformance port to replay a case against")?;
    let case = parse(text)?;
    let mut lines = Vec::new();
    let mut verdict = Verdict::Service;
    for (k, trace) in case.traces.iter().enumerate() {
        let mut ran = Trace::new(model, domain, port, &case, trace);
        let outcome = ran.run();
        let head = format!("trace {} (line {})", k + 1, trace.line);
        match outcome {
            Outcome::Agrees => {
                lines.push(format!(
                    "{head}: the model agrees with all {} steps, at {}; {}",
                    trace.steps.len(),
                    ran.bounds_text(),
                    ran.seed_note
                ));
            }
            Outcome::Outside(why) => {
                lines.push(format!("{head}: outside the model: {why}"));
                verdict = Verdict::Outside;
            }
            Outcome::Disagrees { line, step, why } => {
                lines.push(format!(
                    "{head}: the model disagrees at line {line}, at {}: {step}",
                    ran.bounds_text()
                ));
                lines.extend(why.lines().map(|l| format!("  {l}")));
                return Ok(Replayed {
                    lines,
                    verdict: Verdict::Core,
                });
            }
        }
    }
    Ok(Replayed { lines, verdict })
}

/// A case as the traces spell it.
struct Case {
    states: HashMap<String, Vec<String>>,
    traces: Vec<CaseTrace>,
}

struct CaseTrace {
    line: usize,
    state: String,
    /// The seed's rows, every column of each, where the case gives them.
    rows: Vec<String>,
    steps: Vec<Step>,
}

struct Step {
    line: usize,
    text: String,
    kind: StepKind,
}

enum StepKind {
    Call {
        state: String,
        call: Vec<String>,
    },
    Refused {
        kind: String,
        call: Vec<String>,
    },
    Interleaved {
        state: String,
        first: Vec<String>,
        second: Vec<String>,
    },
}

fn parse(text: &str) -> Result<Case, String> {
    let mut lines = text.lines().enumerate().map(|(i, l)| (i + 1, l.trim()));
    match lines.next() {
        Some((_, first)) if first == TRACES_FORMAT => {}
        _ => return Err(format!("the case does not start with `{TRACES_FORMAT}`")),
    }
    let mut case = Case {
        states: HashMap::new(),
        traces: Vec::new(),
    };
    let mut defining: Option<String> = None;
    for (n, line) in lines {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (tag, rest) = line.split_once(' ').unwrap_or((line, ""));
        let words = || {
            rest.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let bad = || format!("line {n}: cannot read `{line}`");
        match tag {
            "S" => {
                case.states.insert(rest.to_string(), Vec::new());
                defining = Some(rest.to_string());
            }
            "A" => {
                let s = defining.as_ref().ok_or_else(bad)?;
                case.states
                    .entry(s.clone())
                    .or_default()
                    .push(rest.to_string());
            }
            "T" => {
                case.traces.push(CaseTrace {
                    line: n,
                    state: rest.to_string(),
                    rows: Vec::new(),
                    steps: Vec::new(),
                });
            }
            // The seed's rows: the state it names already says what the model sees of them, but
            // for their versions.
            "R" => {
                let trace = case.traces.last_mut().ok_or_else(bad)?;
                trace.rows.push(rest.to_string());
            }
            "G" => {}
            "C" | "X" | "I" => {
                let trace = case.traces.last_mut().ok_or_else(bad)?;
                let kind = match tag {
                    "C" => {
                        let mut w = words();
                        if w.len() < 2 {
                            return Err(bad());
                        }
                        let state = w.remove(0);
                        StepKind::Call { state, call: w }
                    }
                    "X" => {
                        let mut w = words();
                        if w.len() < 2 {
                            return Err(bad());
                        }
                        let kind = w.remove(0);
                        StepKind::Refused { kind, call: w }
                    }
                    _ => {
                        let (state, calls) = rest.split_once(' ').ok_or_else(bad)?;
                        let (a, b) = calls.split_once(" | ").ok_or_else(bad)?;
                        let split = |s: &str| s.split_whitespace().map(str::to_string).collect();
                        StepKind::Interleaved {
                            state: state.to_string(),
                            first: split(a),
                            second: split(b),
                        }
                    }
                };
                trace.steps.push(Step {
                    line: n,
                    text: line.to_string(),
                    kind,
                });
            }
            _ => return Err(bad()),
        }
    }
    for t in &case.traces {
        if !case.states.contains_key(&t.state) {
            return Err(format!("line {}: no state {} is defined", t.line, t.state));
        }
    }
    Ok(case)
}

enum Outcome {
    Agrees,
    Outside(String),
    Disagrees {
        line: usize,
        step: String,
        why: String,
    },
}

/// One argument of a call as a move of the model determines it.
#[derive(Clone, Debug)]
enum Pin {
    /// The value the move takes: a row's id, a tracked column's value, an arm.
    Exact(String),
    /// The date the move writes to a column whose dates are marks of the clock. The core takes
    /// any date there.
    Mark(String),
    /// A column the model tracks only as set or null: whether it is null.
    Null(bool),
    /// The id of the row the move creates in this slot, which no id names yet.
    New(EntId, usize),
    /// The id of the row the move creates in a slot a row of the seed refers to: the id
    /// the traces gave that slot.
    Reserved(EntId, String),
    /// A value the model does not track.
    Free,
}

/// The binding of ids to slots: per entity of the system, the text of each slot's id. A row whose
/// key is over several columns keeps its slot's text after it is deleted: its run marks and
/// raises name it still.
type Names = Vec<Vec<Option<String>>>;

/// A start of the case: a state of the system at the case's bounds, and the path from an
/// initial state that reaches it.
struct Start {
    states: Vec<State>,
    actions: Vec<ActId>,
    /// The seed's ids, and the id of each slot a row of the start refers to: the traces
    /// number those slots, so a reference to a row that does not exist keeps its id.
    names: Names,
}

struct Trace<'a> {
    model: &'a SemanticModel,
    domain: &'a DomainModel,
    port: &'a PortDecl,
    case: &'a Case,
    trace: &'a CaseTrace,
    /// Per port entity: its slots at the case's bounds.
    slots: Vec<usize>,
    seed_note: String,
}

impl<'a> Trace<'a> {
    fn new(
        model: &'a SemanticModel,
        domain: &'a DomainModel,
        port: &'a PortDecl,
        case: &'a Case,
        trace: &'a CaseTrace,
    ) -> Self {
        Trace {
            model,
            domain,
            port,
            case,
            trace,
            slots: Vec::new(),
            seed_note: String::new(),
        }
    }

    fn bounds_text(&self) -> String {
        let rows: Vec<String> = self
            .port
            .entities
            .iter()
            .zip(&self.slots)
            .map(|(e, n)| format!("{}={n}", e.entity))
            .collect();
        format!("{} row(s) per entity", rows.join(" "))
    }

    /// The port entity of an id type.
    fn entity_of_id(&self, id_ty: &str) -> Option<usize> {
        let entity = &self.domain.ids.iter().find(|i| i.name == id_ty)?.entity;
        self.port.entities.iter().position(|e| e.entity == *entity)
    }

    /// The slot an id names among port entity `k`'s rows.
    fn slot_of(&self, k: usize, id: &str) -> Option<usize> {
        self.port.entities[k].ids.slot(id, ID_BAND - 1)
    }

    /// The port entities of a call's arguments that name rows, by argument: `None` for an
    /// argument that names no row. `None` for an action the port does not have.
    fn id_args(&self, call: &[String]) -> Option<Vec<Option<usize>>> {
        let m = self.method(call)?;
        let mut out = Vec::new();
        for a in m.args() {
            match a {
                // A generated case has no id there.
                PortArg::Id(a) if a.named_by.is_some() => out.push(None),
                PortArg::Id(a) => out.push(self.entity_of_id(&a.ty)),
                PortArg::Event(a) => {
                    let event = self.domain.events.iter().find(|e| e.name == a.ty)?;
                    out.extend(event.fields.iter().map(|f| self.entity_of_id(&f.id_ty)));
                }
                PortArg::Input(i) => out.push(match &i.ty {
                    FieldType::Id(ty) => self.entity_of_id(ty),
                    _ => None,
                }),
                PortArg::Choice(_) => out.push(None),
            }
        }
        Some(out)
    }

    fn method(&self, call: &[String]) -> Option<&'a PortMethod> {
        let action = call.first()?;
        self.port.methods.iter().find(|m| m.action == *action)
    }

    /// Whether the key of port entity `k` is derived from its columns' values (a composite key or
    /// a 1:1 shared primary key, or a time a condition reads): its rows are named by those values, not numbered from the
    /// entity's own id band.
    fn composite(&self, k: usize) -> bool {
        let entity = &self.port.entities[k];
        if matches!(entity.ids, RowIds::Tracked(..)) {
            return true;
        }
        match entity.key.column() {
            None => true,
            Some(col) => self.model.foreign_keys().any(|(_, fk)| {
                self.model.entities[fk.child].id == entity.entity
                    && matches!(fk.columns.as_slice(), [(c, _)] if c == &col.wire)
            }),
        }
    }

    /// The ids of rows with a key over several columns that a state's lines name, by port entity:
    /// its rows, and the deleted rows its run marks and raises are on.
    fn composite_ids(&self, lines: &[String]) -> Vec<(usize, String)> {
        lines
            .iter()
            .filter_map(|l| {
                let mut w = l.split_whitespace();
                let first = w.next()?;
                // `mark <use case> <entity> <id> <step>`, `raised <event> <entity> <id>`.
                let entity = match first {
                    "mark" | "raised" => w.nth(1)?,
                    entity => entity,
                };
                let k = self.port.entities.iter().position(|e| e.entity == entity)?;
                self.composite(k)
                    .then(|| Some((k, w.next()?.to_string())))?
            })
            .collect()
    }

    /// The rows of a state's lines: `(port entity, id)` per row line.
    fn rows_of(&self, lines: &[String]) -> Vec<(usize, String)> {
        lines
            .iter()
            .filter(|l| !l.starts_with("mark ") && !l.starts_with("raised "))
            .filter_map(|l| {
                let mut w = l.split_whitespace();
                let (entity, id) = (w.next()?, w.next()?);
                let k = self.port.entities.iter().position(|e| e.entity == entity)?;
                Some((k, id.to_string()))
            })
            .collect()
    }

    fn run(&mut self) -> Outcome {
        let seed_lines = sorted(&self.case.states[&self.trace.state]);
        let n = self.port.entities.len();
        // The seed's slots, and every other id the case names, per port entity.
        let mut seed: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
        for (k, id) in self.rows_of(&seed_lines) {
            if self.composite(k) {
                continue;
            }
            match self.slot_of(k, &id) {
                Some(s) => {
                    seed[k].insert(s);
                }
                None => {
                    return Outcome::Outside(format!(
                        "the seed's {} {id} is outside the ids the traces give it",
                        self.port.entities[k].entity
                    ))
                }
            }
        }
        // For a key over several columns, the rows its text names in the seed, and how often a
        // later state holds a row the state before did not: the key may hold again after its row
        // is deleted, and each time is another row of the model.
        let mut held: BTreeSet<(usize, String)> =
            self.composite_ids(&seed_lines).into_iter().collect();
        let mut seed_keys = vec![0; n];
        for (k, _) in &held {
            seed_keys[*k] += 1;
        }
        let mut created = vec![0; n];
        let mut named: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
        for step in &self.trace.steps {
            let (calls, states): (Vec<&Vec<String>>, Vec<&String>) = match &step.kind {
                StepKind::Call { state, call } => (vec![call], vec![state]),
                StepKind::Refused { call, .. } => (vec![call], vec![]),
                StepKind::Interleaved {
                    state,
                    first,
                    second,
                } => (vec![first, second], vec![state]),
            };
            for state in states {
                let Some(lines) = self.case.states.get(state) else {
                    return Outcome::Outside(format!(
                        "line {}: no state {state} is defined",
                        step.line
                    ));
                };
                for (k, id) in self.rows_of(lines) {
                    if !self.composite(k) {
                        named[k].extend(self.slot_of(k, &id));
                    }
                }
                let now: BTreeSet<(usize, String)> = (self.rows_of(lines).into_iter())
                    .filter(|(k, _)| self.composite(*k))
                    .collect();
                for (k, _) in now.difference(&held) {
                    created[*k] += 1;
                }
                held = now;
            }
            for call in calls {
                let Some(kinds) = self.id_args(call) else {
                    return Outcome::Outside(format!(
                        "line {}: the port has no action {}",
                        step.line,
                        call.first().map_or("", String::as_str)
                    ));
                };
                for (k, arg) in kinds.iter().zip(call.iter().skip(1)) {
                    if let Some(k) = k.as_ref().filter(|k| !self.composite(**k)) {
                        named[*k].extend(self.slot_of(*k, arg));
                    }
                }
            }
        }
        // The bounds: the seed's rows of an entity no use case creates (the model holds them
        // all from the start), else one slot more per other id the case names.
        let probe = TransitionSystem::build_for_code(self.model, Bounds::STATES).ts;
        let birth = |entity: &str| {
            probe
                .entity_ids()
                .find(|e| probe.entity(*e).id == entity)
                .map(|e| probe.entity(e).birth)
        };
        let rows: Vec<usize> = (0..n)
            .map(|k| match self.composite(k) {
                true => seed_keys[k],
                false => seed[k].iter().max().map_or(0, |s| s + 1),
            })
            .collect();
        let bounds = |slots: &[usize]| -> Result<Bounds, Outcome> {
            let mut out = Bounds::STATES;
            for (p, slots) in self.port.entities.iter().zip(slots) {
                let slots = (u8::try_from(*slots).ok())
                    .and_then(NonZeroU8::new)
                    .ok_or_else(|| {
                        Outcome::Outside(format!(
                            "the case names {slots} rows of {}, more than the model's 255",
                            p.entity
                        ))
                    })?;
                out.per_entity.insert(p.entity.clone(), slots);
            }
            Ok(out)
        };
        let at_seed: Vec<usize> = rows.iter().map(|r| (*r).max(1)).collect();
        let seed_bounds = match bounds(&at_seed) {
            Ok(b) => b,
            Err(outside) => return outside,
        };
        // Where the seed is no initial state, its path may have deleted the one row of an entity
        // it holds none of: that slot is used up.
        let small = TransitionSystem::build_for_code(self.model, seed_bounds.clone()).ts;
        let reached = {
            let cx = Cx::new(self.model, &small, self.domain);
            (small.starts().iter()).all(|s| cx.abstract_state(self.port, s) != seed_lines)
        };
        self.slots = (self.port.entities.iter().enumerate())
            .map(|(k, p)| {
                let more = match self.composite(k) {
                    true => created[k],
                    false => named[k].difference(&seed[k]).count(),
                };
                match birth(&p.entity) {
                    Some(Birth::PreExisting) => at_seed[k],
                    _ if reached && more > 0 => at_seed[k] + more,
                    _ => (rows[k] + more).max(1),
                }
            })
            .collect();
        let case_bounds = match bounds(&self.slots) {
            Ok(b) => b,
            Err(outside) => return outside,
        };
        let ts = TransitionSystem::build_for_code(self.model, case_bounds.clone()).ts;
        let mut cx = Cx::new(self.model, &ts, self.domain);
        // The seed's ids name their own slots.
        let mut names: Names = ts.entity_ids().map(|e| vec![None; ts.slots(e)]).collect();
        for (k, slots) in seed.iter().enumerate() {
            let Some(e) = cx.entity(&self.port.entities[k].entity) else {
                continue;
            };
            for s in slots {
                names[e.index()][*s] = Some(self.port.entities[k].ids.at(*s));
            }
        }
        let starts = match self.starts(&ts, &mut cx, &names, &seed_lines, seed_bounds) {
            Ok(s) => s,
            Err(why) => return Outcome::Outside(why),
        };
        // A seed the store's rows leave open (a value the model keeps and the rows do not
        // show) may be any of several states: the case is a run of the model when it is a run
        // from one of them.
        let mut first_fault = None;
        for start in starts {
            match self.follow(&ts, &mut cx, start) {
                Ok(()) => return Outcome::Agrees,
                Err(fault) => {
                    first_fault.get_or_insert(fault);
                }
            }
        }
        first_fault.unwrap_or_else(|| Outcome::Outside("no start".to_string()))
    }

    /// The states of `ts` the seed may be, each with a path from an initial state.
    fn starts(
        &mut self,
        ts: &TransitionSystem,
        cx: &mut Cx<'_>,
        names: &Names,
        seed_lines: &[String],
        seed_bounds: Bounds,
    ) -> Result<Vec<Start>, String> {
        let mut initial = Vec::new();
        for s in ts.starts() {
            let names = referenced(ts, names, &s, &cx.ids);
            cx.rename = names.clone();
            if cx.abstract_state(self.port, &s) == seed_lines {
                let names = self.name_keys(cx, names, &s, seed_lines);
                initial.push(Start {
                    states: vec![s],
                    actions: Vec::new(),
                    names,
                });
            }
        }
        if !initial.is_empty() {
            self.seed_note = "the seed is an initial state".to_string();
            return Ok(initial);
        }
        // A seed at a reached state: find it at its own bounds, then take the same path at
        // the case's. A row the case adds is absent along it, as in the traces.
        let run = TransitionSystem::build_for_code(self.model, seed_bounds)
            .ts
            .run(Caps::new(Caps::for_instances(1).patterns, SEED_STATES));
        let scx = Cx::new(self.model, &run.system, self.domain);
        let found: Vec<u32> = (0..run.states.len())
            .filter(|i| scx.abstract_state(self.port, &run.states.at(*i)) == seed_lines)
            .filter_map(|i| u32::try_from(i).ok())
            .take(8)
            .collect();
        if found.is_empty() {
            return Err(if run.complete {
                format!(
                    "the seed is no state the model reaches at the seed's bounds ({} states)",
                    run.states.len()
                )
            } else {
                format!(
                    "the seed is not an initial state, and the BFS at the seed's bounds stopped at {} states without reaching it",
                    run.states.len()
                )
            });
        }
        cx.rename = Vec::new();
        let mut out = Vec::new();
        for at in found {
            let path = run.path_to(at);
            let root = path.first().map_or(at, |e| e.from);
            let root_lines = scx.abstract_state(self.port, &run.states.at(root as usize));
            for init in ts.starts() {
                if cx.abstract_state(self.port, &init) != root_lines {
                    continue;
                }
                let mut start = Start {
                    states: vec![init],
                    actions: Vec::new(),
                    names: Vec::new(),
                };
                let lifted = path.iter().all(|edge| {
                    let (act, params) = run.step(edge);
                    let name = &run.system.actions()[act.index()].name;
                    let Some(act) = ts
                        .action_ids()
                        .find(|a| ts.actions()[a.index()].name == *name)
                    else {
                        return false;
                    };
                    let post = scx.abstract_state(self.port, &run.states.at(edge.to as usize));
                    let here = start.states.last().expect("a start has a state");
                    let next = ts
                        .moves_of(here, act)
                        .into_iter()
                        .find(|(p, s)| **p == *params && cx.abstract_state(self.port, s) == post);
                    match next {
                        Some((_, s)) => {
                            start.states.push(s);
                            start.actions.push(act);
                            true
                        }
                        None => false,
                    }
                });
                if lifted {
                    let last = start.states.last().expect("a start has a state");
                    let names = referenced(ts, names, last, &cx.ids);
                    start.names = self.name_keys(cx, names, last, seed_lines);
                    out.push(start);
                }
            }
        }
        if out.is_empty() {
            return Err(
                "the seed's path at its own bounds does not lift to the case's".to_string(),
            );
        }
        self.seed_note = format!(
            "the seed is reached from an initial state in {} call(s), found by a BFS of {} states at the seed's bounds",
            out[0].actions.len(),
            run.states.len()
        );
        Ok(out)
    }

    /// `names` with every row of the seed `s` whose key is over several columns, by the text the
    /// traces give it: the present rows, and the deleted ones a run mark or a raise of
    /// `seed_lines` names.
    fn name_keys(
        &self,
        cx: &mut Cx<'_>,
        mut names: Names,
        s: &StateSlice,
        seed_lines: &[String],
    ) -> Names {
        let ts = cx.ts;
        let kept = self.composite_ids(seed_lines);
        // The traces number the rows a key names by their slots.
        cx.rename = Vec::new();
        for (k, p) in self.port.entities.iter().enumerate() {
            let Some(e) = cx.entity(&p.entity).filter(|_| self.composite(k)) else {
                continue;
            };
            // The rows first: a key one has again names it, not the deleted row that had it.
            let held = |slot: &usize| s.is_present(ts, e, *slot);
            let deleted = |slot: &usize| {
                !held(slot) && s.get(ts, ts.entity(e).exists, *slot) != Value::ABSENT
            };
            let slots = 0..ts.slots(e);
            let order = (slots.clone().filter(held)).chain(slots.filter(deleted));
            for slot in order {
                let id = (k, cx.key(e, slot, s));
                let of = &mut names[e.index()];
                if kept.contains(&id) && !of.contains(&Some(id.1.clone())) {
                    of[slot] = Some(id.1);
                }
            }
        }
        names
    }

    /// The text of `field`, a key column of the row that `f` writes for action param `p`, in a
    /// call of `m` with `args` on the rows `params` binds in `here`; `None` when neither the call
    /// nor the model gives it.
    #[allow(clippy::too_many_arguments)]
    fn created_part(
        &self,
        cx: &Cx<'_>,
        m: &PortMethod,
        f: &FnDecl,
        (act, params, p): (ActId, &[u8], usize),
        args: &[String],
        here: &StateSlice,
        field: &Field,
    ) -> Option<String> {
        let ts = cx.ts;
        let assigned = f
            .outputs
            .iter()
            .filter(|o| o.param == p)
            .find_map(|o| match &o.kind {
                OutKind::Row { fields, .. } => fields.iter().find(|(t, _)| t.wire == field.wire),
                OutKind::Deleted { .. } => None,
            })?;
        match &assigned.1 {
            Assigned::Input { input, .. } => {
                let name = &f.inputs[*input].name;
                let i = m.inputs.iter().position(|x| x.name == *name)?;
                args.get(self.arity(m) - m.inputs.len() - m.choices.len() + i)
                    .cloned()
            }
            Assigned::Lit { lit, .. } => Some(match lit {
                Lit::Enum { value, .. } => value.wire.clone(),
                Lit::Bool(b) => b.to_string(),
                Lit::Int(n) => n.to_string(),
            }),
            Assigned::From { row, field, .. } | Assigned::ParentId { row, field, .. } => {
                let source = f.rows[*row].param?;
                let e = ts.actions()[act.index()].params[source].entity;
                let slot = usize::from(params[source]);
                let key = &cx.port_entity(&ts.entity(e).id)?.key;
                if let Some(i) = key.parts.iter().position(|x| x.wire == field.wire) {
                    let id = cx.key(e, slot, here);
                    return match key.column() {
                        Some(_) => Some(id),
                        None => id.split(',').nth(i).map(str::to_string),
                    };
                }
                let tracked = owner_var(self.model, ts, e, &field.wire).is_some()
                    || column_var(ts, &ts.entity(e).id, &field.wire).is_some();
                tracked.then(|| cx.concrete(e, slot, field, false, here))
            }
            _ => None,
        }
    }

    /// The key over several columns of the row a call creates for action param `p`
    /// ([`Self::created_part`] of each column); the column it cannot say as `Err`.
    #[allow(clippy::too_many_arguments)]
    fn created_key(
        &self,
        cx: &Cx<'_>,
        m: &PortMethod,
        f: &FnDecl,
        at: (ActId, &[u8], usize),
        args: &[String],
        here: &StateSlice,
        entity: &PortEntity,
    ) -> Result<String, String> {
        let parts: Vec<String> = (entity.key.parts.iter())
            .map(|field| {
                self.created_part(cx, m, f, at, args, here, field)
                    .ok_or_else(|| format!("{}.{}", entity.entity, field.wire))
            })
            .collect::<Result<_, _>>()?;
        Ok(parts.join(","))
    }

    /// Binds the key of each row the move of `f` at `params` creates to its slot in `names`: a
    /// key over several columns, or a number the model writes, which no argument gives. The model creates such a row in a free slot whatever its key is; the
    /// store refuses a key in use.
    #[allow(clippy::too_many_arguments)]
    fn bind_keys(
        &self,
        cx: &mut Cx<'_>,
        m: &PortMethod,
        f: &FnDecl,
        act: ActId,
        params: &[u8],
        args: &[String],
        here: &StateSlice,
        names: &mut Names,
    ) -> Result<(), KeyFault> {
        let ts = cx.ts;
        for (p, param) in ts.actions()[act.index()].params.iter().enumerate() {
            let Some(entity) = cx.port_entity(&ts.entity(param.entity).id) else {
                continue;
            };
            let slot = usize::from(params[p]);
            let given = !cx.key_resolves_parts(param.entity, entity)
                && (names[param.entity.index()][slot].is_some() || !writes_number(f, p, entity));
            if param.role != ParamRole::New || given {
                continue;
            }
            cx.rename = names.clone();
            let key = self
                .created_key(cx, m, f, (act, params, p), args, here, entity)
                .map_err(|column| {
                    KeyFault::Open(format!(
                        "the case does not say the key column {column} of the row {} creates",
                        m.action
                    ))
                })?;
            let of = &mut names[param.entity.index()];
            if let Some(slot) = of.iter().position(|n| n.as_ref() == Some(&key)) {
                let deleted = here.get(ts, ts.entity(param.entity).exists, slot) != Value::ABSENT
                    && !here.is_present(ts, param.entity, slot);
                if !deleted {
                    return Err(KeyFault::Taken);
                }
                // The key may hold again. For the model a run mark or a raise that still names it
                // is on the deleted row, and a store that knows a row by its key takes it for the
                // new one's.
                let named = self.composite_ids(&cx.abstract_state(self.port, here));
                if (named.iter())
                    .any(|(k, id)| *id == key && self.port.entities[*k].entity == entity.entity)
                {
                    return Err(KeyFault::Open(format!(
                        "the call creates the {} {key} again while a run mark or a raise names the deleted row",
                        entity.entity
                    )));
                }
                of[slot] = None;
            }
            of[slot] = Some(key);
        }
        Ok(())
    }

    /// Follows the case's steps from `start`, then replays the path it took.
    fn follow(&self, ts: &TransitionSystem, cx: &mut Cx<'_>, start: Start) -> Result<(), Outcome> {
        let Start {
            mut states,
            mut actions,
            mut names,
        } = start;
        cx.rename = names.clone();
        cx.see_versions(&self.trace.rows, states.last().expect("a path has a state"));
        for step in &self.trace.steps {
            let read = match &step.kind {
                StepKind::Call { call, .. } | StepKind::Refused { call, .. } => call,
                StepKind::Interleaved { first, .. } => first,
            };
            self.wait(ts, read, &mut states, &mut actions)
                .map_err(|why| Outcome::Outside(format!("line {}: {why}", step.line)))?;
            let here = states.last().expect("a path has a state").clone();
            let fault = |why: String| Outcome::Disagrees {
                line: step.line,
                step: step.text.clone(),
                why,
            };
            let outside = |why: String| Outcome::Outside(format!("line {}: {why}", step.line));
            match &step.kind {
                StepKind::Call { state, call } => {
                    let target = sorted(&self.case.states[state]);
                    let (act, next, renamed) = self
                        .call(ts, cx, &names, &here, call, Some(&target))
                        .map_err(|e| e.into_outcome(&fault, &outside))?;
                    names = renamed;
                    states.push(next);
                    actions.push(act);
                }
                StepKind::Refused { kind, call } => {
                    match self.call(ts, cx, &names, &here, call, None) {
                        Ok((_, next, renamed)) => {
                            cx.rename = renamed;
                            return Err(fault(format!(
                                "the model runs it, to:\n{}",
                                cx.abstract_state(self.port, &next).join("\n")
                            )));
                        }
                        Err(CallFault::Outside(why)) => return Err(outside(why)),
                        Err(
                            CallFault::NoMove | CallFault::Elsewhere(_) | CallFault::OtherDate(_),
                        ) => {}
                    }
                    if let Some(want) = self.refusal(ts, cx, &names, &here, call) {
                        if kind != "-" && !want.contains(&kind.as_str()) {
                            return Err(fault(format!(
                                "the model refuses it with {}, not {kind}",
                                want.join(" or ")
                            )));
                        }
                    }
                }
                StepKind::Interleaved {
                    state,
                    first,
                    second,
                } => {
                    // The first call reads in this state; it must be one the model runs.
                    let (_, read, prepared) = self
                        .call(ts, cx, &names, &here, first, None)
                        .map_err(|e| match e {
                            CallFault::OtherDate(why) | CallFault::Outside(why) => outside(why),
                            _ => fault(
                                "the model does not run the first call in this state, which the case prepares"
                                    .to_string(),
                            ),
                        })?;
                    self.wait(ts, second, &mut states, &mut actions)
                        .map_err(&outside)?;
                    // The clock may have moved on since the first call read.
                    let then = states.last().expect("a path has a state").clone();
                    let target = sorted(&self.case.states[state]);
                    let (act, next, renamed) = self
                        .call(ts, cx, &names, &then, second, Some(&target))
                        .map_err(|e| e.into_outcome(&fault, &outside))?;
                    // The first call's write must find a row it read changed.
                    let m = self.method(first).expect("a call of the port");
                    let breaks = {
                        let taken = |e: EntId, slot: usize| {
                            let key = &prepared[e.index()][slot];
                            (0..ts.slots(e)).any(|other| {
                                next.is_present(ts, e, other) && renamed[e.index()][other] == *key
                            })
                        };
                        self.first_breaks(ts, cx, m, &here, &read, &next, &taken)
                    };
                    if !breaks {
                        return Err(fault(
                            "the second call leaves every row the first call writes as it read it: the model commits the first call"
                                .to_string(),
                        ));
                    }
                    names = renamed;
                    states.push(next);
                    actions.push(act);
                }
            }
        }
        // The path the case took is one of the model's: the step relation BFS uses agrees.
        ts.replay(states, &actions).map(|_| ()).map_err(|e| {
            Outcome::Outside(format!(
                "the path does not replay: {e:?} (a bug in rdra-ish)"
            ))
        })
    }

    /// Lets the model's clock tick to the time `call` passes, when its action takes one.
    fn wait(
        &self,
        ts: &TransitionSystem,
        call: &[String],
        states: &mut Vec<State>,
        actions: &mut Vec<ActId>,
    ) -> Result<(), String> {
        let Some(m) = self.method(call) else {
            return Ok(());
        };
        let Some(k) = m.inputs.iter().position(|i| i.clock) else {
            return Ok(());
        };
        let first_input = self.arity(m) - m.inputs.len() - m.choices.len();
        let (Some(time), Some(tick)) = (
            call.get(1 + first_input + k),
            ts.action_ids().find(|a| {
                (ts.actions()[a.index()].effects.iter()).any(|e| matches!(e, Effect::Tick))
            }),
        ) else {
            return Ok(());
        };
        loop {
            let here = states.last().expect("a path has a state");
            // No rule reads the clock: any time is as good.
            let Some(at) = eval::now(ts, here) else {
                return Ok(());
            };
            let text = mark_text(self.domain, &m.inputs[k].ty, at);
            if text == *time {
                return Ok(());
            }
            let next = ts.moves_of(here, tick).into_iter().next();
            let Some((_, next)) = next.filter(|_| text < *time) else {
                return Err(format!(
                    "the model's clock, at {text}, does not reach {time}"
                ));
            };
            states.push(next);
            actions.push(tick);
        }
    }

    /// Whether, after the second call reached `after`, a row the first call's move from
    /// `here` (to `read`) writes is no longer what it read.
    #[allow(clippy::too_many_arguments)]
    fn first_breaks(
        &self,
        ts: &TransitionSystem,
        cx: &Cx<'_>,
        m: &PortMethod,
        here: &StateSlice,
        read: &State,
        after: &StateSlice,
        taken: &dyn Fn(EntId, usize) -> bool,
    ) -> bool {
        let Some(act) = ts
            .action_ids()
            .find(|a| ts.actions()[a.index()].name == m.action)
        else {
            return false;
        };
        ts.moves_of(here, act).iter().any(|(params, next)| {
            next == read
                && cx
                    .function(&m.action, params, here, next)
                    .is_some_and(|f| cx.breaks(&m.action, &f.name, params, after, taken))
        })
    }

    /// The move of `call` from `here` whose arguments are the call's, and that reaches
    /// `target` when one is given: its action, the state, and the ids bound with it.
    fn call(
        &self,
        ts: &TransitionSystem,
        cx: &mut Cx<'_>,
        names: &Names,
        here: &State,
        call: &[String],
        target: Option<&[String]>,
    ) -> Result<(ActId, State, Names), CallFault> {
        let m = self
            .method(call)
            .ok_or_else(|| CallFault::Outside(format!("the port has no action {}", call[0])))?;
        let args = &call[1..];
        if args.len() != self.arity(m) {
            return Err(CallFault::Outside(format!(
                "{} takes {} arguments, the case gives {}",
                m.action,
                self.arity(m),
                args.len()
            )));
        }
        let act = ts
            .action_ids()
            .find(|a| ts.actions()[a.index()].name == m.action)
            .ok_or_else(|| CallFault::Outside(format!("the model has no action {}", m.action)))?;
        let mut elsewhere: Option<Vec<String>> = None;
        let mut reserved: Option<String> = None;
        let mut date: Option<String> = None;
        let mut unnamed = false;
        let mut unmarked = false;
        let mut open: Option<String> = None;
        for (params, next) in ts.moves_of(here, act) {
            cx.rename = names.clone();
            let Some(f) = cx.function(&m.action, &params, here, &next) else {
                unnamed = true;
                continue;
            };
            let pins = self.pins(cx, m, f, act, &params, &next, names);
            let Some(mut renamed) = bind(&pins, args, names, &cx.ids, ts, false) else {
                // The model creates a row in the lowest slot never used. When a row of the
                // seed refers to that slot, the row created there has the id it refers to,
                // and a case that creates another id first is no run of the model.
                if bind(&pins, args, names, &cx.ids, ts, true).is_some() {
                    reserved = pins.iter().find_map(|p| match p {
                        Pin::Reserved(e, id) => Some(format!("{} {id}", ts.entity(*e).id)),
                        _ => None,
                    });
                }
                // The core takes any date in a column whose dates are marks of the clock;
                // the model writes one of them here.
                let other_date = |pin: &Pin| match pin {
                    Pin::Mark(_) => Pin::Free,
                    pin => pin.clone(),
                };
                let any_date: Vec<Pin> = pins.iter().map(other_date).collect();
                if bind(&any_date, args, names, &cx.ids, ts, false).is_some() {
                    date = pins.iter().zip(args).find_map(|(p, arg)| match p {
                        Pin::Mark(v) if v != arg => Some(format!("{v}, not {arg}")),
                        _ => None,
                    });
                }
                continue;
            };
            if !cx.dates_fit(act, &params, here, &next) {
                unmarked = true;
                continue;
            }
            match self.bind_keys(cx, m, f, act, &params, args, here, &mut renamed) {
                Ok(()) => {}
                Err(KeyFault::Taken) => continue,
                Err(KeyFault::Open(why)) => {
                    open = Some(why);
                    continue;
                }
            }
            if self.outside_limit(m, f, args) {
                continue;
            }
            // A refused call whose function reads an input the model does not track: the
            // core may refuse this value where the model moves on another.
            if target.is_none() {
                if let Some(input) = self.untracked_condition(m, f, &pins) {
                    return Err(CallFault::Outside(format!(
                        "a condition of {} reads the input {input}, which the model does not track, so it cannot say whether this value is refused",
                        f.name
                    )));
                }
            }
            cx.rename = renamed.clone();
            let reached = cx.abstract_state(self.port, &next);
            match target {
                Some(t) if reached != t => {
                    elsewhere.get_or_insert(reached);
                }
                Some(_) => {
                    cx.advance(f, &ts.actions()[act.index()], &params, here);
                    return Ok((act, next, renamed));
                }
                None => return Ok((act, next, renamed)),
            }
        }
        if let Some(why) = open.filter(|_| elsewhere.is_none()) {
            return Err(CallFault::Outside(why));
        }
        if let Some(row) = reserved {
            return Err(CallFault::Outside(format!(
                "a row of the seed refers to {row}, which does not exist; the model creates that row first, and the case creates another"
            )));
        }
        if let Some(date) = date.filter(|_| elsewhere.is_none()) {
            return Err(CallFault::OtherDate(format!(
                "the model's {} writes the date {date}",
                m.action
            )));
        }
        // The model holds a mark of the clock for some dates alone.
        let moves_dates =
            (cx.domain.fns.iter()).any(|f| f.action == m.action && !f.dates.is_empty());
        if moves_dates && elsewhere.is_none() {
            // A binding may run by one line of a date, and have no mark by another.
            cx.refused_bindings(act, here, &|_| false, &mut |why, _| {
                unmarked |= why == LeftOut::PastClock;
            });
            if unmarked {
                return Err(CallFault::Outside(format!(
                    "{} writes the date of no mark of the model's clock",
                    m.action
                )));
            }
        }
        if unnamed && elsewhere.is_none() {
            return Err(CallFault::Outside(format!(
                "a move of {} has no one function that makes it, so its arguments cannot be read",
                m.action
            )));
        }
        if let Some(at) = target.and_then(|t| cx.number_past_checked(self.port, t)) {
            return Err(CallFault::Outside(format!(
                "{} leaves {at}, and the model was checked at the numbers 0..{} alone",
                m.action, ts.bounds.int_max
            )));
        }
        Err(match elsewhere {
            Some(lines) => CallFault::Elsewhere(lines),
            None => CallFault::NoMove,
        })
    }

    /// Whether `args` give an input of `f` a value outside the limit of a column it is written
    /// to, or one the use case does not list, which `f` refuses, also where the model does not track
    /// the column.
    fn outside_limit(&self, m: &PortMethod, f: &FnDecl, args: &[String]) -> bool {
        let first_input = args.len() - m.inputs.len() - m.choices.len();
        let unlisted = m.inputs.iter().enumerate().any(|(k, input)| {
            !input.listed.is_empty() && !input.listed.contains(&args[first_input + k])
        });
        unlisted
            || f.conditions.iter().any(|c| {
                let limited = super::given_value(&c.expr);
                limited.is_some_and(|(i, _, column)| {
                    let k = m.inputs.iter().position(|x| x.name == f.inputs[i].name);
                    k.and_then(|k| args.get(first_input + k))
                        .is_some_and(|arg| arg != "~" && !column.limit.takes(arg))
                })
            })
    }

    /// The name of an input of `f` a condition reads whose argument the move leaves free, but
    /// for the conditions [`Self::outside_limit`] answers.
    fn untracked_condition(&self, m: &PortMethod, f: &FnDecl, pins: &[Pin]) -> Option<String> {
        let first_input = pins.len() - m.inputs.len() - m.choices.len();
        let open = |c: &&CondGuard| {
            super::given_value(&c.expr).is_none() && super::listed_input(&c.expr).is_none()
        };
        f.conditions.iter().filter(open).find_map(|c| {
            f.inputs.iter().enumerate().find_map(|(i, input)| {
                let k = m.inputs.iter().position(|x| x.name == input.name)?;
                (matches!(pins.get(first_input + k), Some(Pin::Free)) && reads_input(&c.expr, i))
                    .then(|| input.name.clone())
            })
        })
    }

    fn arity(&self, m: &PortMethod) -> usize {
        m.args()
            .map(|a| match a {
                PortArg::Event(a) => self
                    .domain
                    .events
                    .iter()
                    .find(|e| e.name == a.ty)
                    .map_or(0, |e| e.fields.len()),
                _ => 1,
            })
            .sum()
    }

    /// Per argument of `m`, what the move of `f` at `params` to `post` takes.
    #[allow(clippy::too_many_arguments)]
    fn pins(
        &self,
        cx: &Cx<'_>,
        m: &PortMethod,
        f: &FnDecl,
        act: ActId,
        params: &[u8],
        post: &StateSlice,
        names: &Names,
    ) -> Vec<Pin> {
        let ts = cx.ts;
        let action = &ts.actions()[act.index()];
        let at = |p: usize| (action.params[p].entity, usize::from(params[p]));
        let mut out = Vec::new();
        for (k, row) in m.rows.iter().enumerate() {
            if row.named_by.is_some() {
                out.push(Pin::Free);
                continue;
            }
            out.push(match f.rows.get(k).and_then(|r| r.param) {
                Some(p) => {
                    let (e, s) = at(p);
                    Pin::Exact(cx.key(e, s, post))
                }
                None => Pin::Free,
            });
        }
        for (k, _) in m.marks.iter().enumerate() {
            out.push(match f.marks_in.get(k) {
                Some(mk) => {
                    let (e, s) = at(mk.param);
                    Pin::Exact(cx.key(e, s, post))
                }
                None => Pin::Free,
            });
        }
        if let Some(ev) = &m.event {
            match &f.event_in {
                Some(e) => out.extend(
                    cx.event_ids(&e.ty, action, params, &|e, s| cx.key(e, s, post))
                        .into_iter()
                        .map(Pin::Exact),
                ),
                None => out.extend(
                    (0..self
                        .domain
                        .events
                        .iter()
                        .find(|e| e.name == ev.ty)
                        .map_or(0, |e| e.fields.len()))
                        .map(|_| Pin::Free),
                ),
            }
        }
        for input in &m.inputs {
            let pin = f
                .inputs
                .iter()
                .position(|i| i.name == input.name)
                .map_or(Pin::Free, |i| {
                    self.input_pin(cx, f, i, act, params, post, names)
                });
            out.push(pin);
        }
        for choice in &m.choices {
            out.push(
                f.chosen
                    .iter()
                    .find(|c| f.choice_name(c) == choice.name)
                    .map_or(Pin::Free, |c| Pin::Exact(c.value.wire.clone())),
            );
        }
        out
    }

    /// What input `i` of `f` is at the move: the id of the row it creates, or what the move
    /// left in the column it writes.
    #[allow(clippy::too_many_arguments)]
    fn input_pin(
        &self,
        cx: &Cx<'_>,
        f: &FnDecl,
        i: usize,
        act: ActId,
        params: &[u8],
        post: &StateSlice,
        names: &Names,
    ) -> Pin {
        let ts = cx.ts;
        let action = &ts.actions()[act.index()];
        let input = &f.inputs[i];
        if f.clock() == Some(i) {
            return cx.clock_text(&input.ty, post).map_or(Pin::Free, Pin::Exact);
        }
        if let Some(row) = input.seen {
            return Pin::Exact(cx.version(f, row, action, params).to_string());
        }
        // A column of a key over several is a value like any other: `bind_keys` reads the key off
        // the call. The id of a row the call creates may also be written to a row under it, which may
        // come first: only the row itself binds the id, so it is looked at first.
        let id_wire = |o: &RowOut| {
            let e = action.params[o.param].entity;
            cx.port_entity(&ts.entity(e).id)
                .filter(|port| !cx.key_is_value(e, port))
                .and_then(|port| port.key.column())
                .map(|id| id.wire.as_str())
        };
        let (created, rest): (Vec<&RowOut>, Vec<&RowOut>) = f
            .outputs
            .iter()
            .partition(|o| id_wire(o).is_some_and(|id| creates(f, i, o.param, id)));
        for o in created.into_iter().chain(rest) {
            let OutKind::Row { fields, .. } = &o.kind else {
                continue;
            };
            let e = action.params[o.param].entity;
            let slot = usize::from(params[o.param]);
            let Some(port) = cx.port_entity(&ts.entity(e).id) else {
                continue;
            };
            for (target, assigned) in fields {
                if !matches!(assigned, Assigned::Input { input: k, .. } if *k == i) {
                    continue;
                }
                if !cx.key_is_value(e, port)
                    && (port.key.column()).is_some_and(|id| target.wire == id.wire)
                {
                    return match names[e.index()].get(slot).cloned().flatten() {
                        Some(n) if action.params[o.param].role == ParamRole::New => {
                            Pin::Reserved(e, n)
                        }
                        Some(n) => Pin::Exact(n),
                        None if action.params[o.param].role == ParamRole::New => Pin::New(e, slot),
                        None => Pin::Exact(cx.id(e, slot)),
                    };
                }
                if let Some(var) = column_var(ts, &port.entity, &target.wire) {
                    return match ts.var(var).domain {
                        Domain::Nullable => Pin::Null(post.get(ts, var, slot) == Value::NULL),
                        _ => {
                            let value = cx.concrete(e, slot, target, input.nullable, post);
                            if input.marks.is_empty() {
                                Pin::Exact(value)
                            } else {
                                Pin::Mark(value)
                            }
                        }
                    };
                }
                if owner_var(self.model, ts, e, &target.wire).is_some() {
                    return Pin::Exact(cx.concrete(e, slot, target, input.nullable, post));
                }
                return Pin::Free;
            }
        }
        Pin::Free
    }

    /// The kinds the model refuses `call` with in `here`, when it says: `None` when any kind
    /// fits (a refusal of a mark, an event or a rule outside the functions; a row the case
    /// binds no slot to; an id in use, which the model never creates again).
    fn refusal(
        &self,
        ts: &TransitionSystem,
        cx: &mut Cx<'_>,
        names: &Names,
        here: &State,
        call: &[String],
    ) -> Option<Vec<&'static str>> {
        let m = self.method(call)?;
        let args = &call[1..];
        let fns: Vec<&FnDecl> = self
            .domain
            .fns
            .iter()
            .filter(|f| f.action == m.action)
            .collect();
        let first = *fns.first()?;
        let act = ts
            .action_ids()
            .find(|a| ts.actions()[a.index()].name == m.action)?;
        let action = &ts.actions()[act.index()];
        let slot_of = |e: EntId, id: &str| -> Option<usize> {
            (names[e.index()].iter()).position(|x| x.as_deref() == Some(id))
        };
        let mut params: Vec<Option<u8>> = vec![None; action.params.len()];
        let mut missing = false;
        for (r, row) in first.rows.iter().enumerate() {
            let p = row.param?;
            let e = action.params[p].entity;
            if let Some(by) = &row.named_by {
                // The load finds it by the key of a row before it, where that row is there.
                let of = first.rows[by.row].param?;
                let Some(at) = params[of] else { continue };
                let child = action.params[of].entity;
                let var = super::owner_var(self.model, ts, child, &by.field.wire)?;
                let parent = (ts.var(var).domain).slot(here.get(ts, var, usize::from(at)));
                let Some(slot) = parent else {
                    return Some(vec!["NotEnabled"]);
                };
                params[p] = Some(slot);
                continue;
            }
            match slot_of(e, &args[r]).filter(|s| here.is_present(ts, e, *s)) {
                Some(s) => params[p] = u8::try_from(s).ok(),
                None => missing = true,
            }
        }
        if missing {
            // The load answers first. The run marks and the raise are checked last, after the
            // core.
            return Some(vec!["NotFound"]);
        }
        // A created row: the lowest slot never used, when the id names none yet.
        let inputs_at = args.len() - m.inputs.len() - m.choices.len();
        for (p, param) in action.params.iter().enumerate() {
            if param.role != ParamRole::New {
                continue;
            }
            let entity = cx.port_entity(&ts.entity(param.entity).id)?;
            let named = |id: &String| names[param.entity.index()].contains(&Some(id.clone()));
            let free = || {
                (0..ts.slots(param.entity))
                    .find(|s| here.get(ts, ts.entity(param.entity).exists, *s) == Value::ABSENT)
                    .and_then(|s| u8::try_from(s).ok())
            };
            let Some(id) = entity
                .key
                .column()
                .filter(|_| !cx.key_is_value(param.entity, entity))
            else {
                let bound: Vec<u8> = params.iter().map(|x| x.unwrap_or(0)).collect();
                cx.rename = names.clone();
                let at = (act, bound.as_slice(), p);
                let key = self
                    .created_key(cx, m, first, at, args, here, entity)
                    .ok()?;
                // A key in use, by a row or by what a deleted one left.
                if named(&key) {
                    return None;
                }
                params[p] = Some(free()?);
                continue;
            };
            let id_wire = &id.wire;
            let created = m.inputs.iter().position(|input| {
                first
                    .inputs
                    .iter()
                    .position(|x| x.name == input.name)
                    .is_some_and(|i| creates(first, i, p, id_wire))
            })?;
            if named(&args[inputs_at + created]) {
                return None;
            }
            params[p] = Some(free()?);
        }
        let params: Vec<u8> = params.into_iter().collect::<Option<_>>()?;
        let choices_at = args.len() - m.choices.len();
        let choice = |name: &str| {
            m.choices
                .iter()
                .position(|c| c.name == name)
                .map(|k| args[choices_at + k].clone())
                .unwrap_or_default()
        };
        cx.rename = names.clone();
        let kind = cx
            .refusal_kind(m, &fns, action, &params, here, &choice)
            .map(|(kind, _)| kind);
        // The core checks that the event and the run's marks name the rows the call loads after
        // the rows' states and before the conditions, as an argument check.
        if kind != Some("NotEnabled")
            && !(self.event_names_its_rows(ts, m, first, action, args)
                && marks_name_their_rows(m, first, args))
        {
            return Some(vec!["InvalidArgument"]);
        }
        Some(vec![kind?])
    }

    /// Whether the event `args` (a call of `m`) names holds, in each field, the id of the row
    /// `first` loads for the param the event was raised on, as the core checks.
    fn event_names_its_rows(
        &self,
        ts: &TransitionSystem,
        m: &PortMethod,
        first: &FnDecl,
        action: &rdra_ish_core::lifecycle::Action,
        args: &[String],
    ) -> bool {
        let (Some(ev), Some(_)) = (&m.event, &first.event_in) else {
            return true;
        };
        let Some(event) = self.domain.events.iter().find(|e| e.name == ev.ty) else {
            return true;
        };
        let at = m.rows.len() + m.marks.len();
        action.guards.iter().all(|guard| {
            if !matches!(guard.why, GuardWhy::Raised { .. }) {
                return true;
            }
            let Pred::Cmp(
                Term::Slot {
                    at: At::Param(p), ..
                },
                ..,
            ) = &guard.pred
            else {
                return true;
            };
            let p = usize::from(*p);
            let Some(r) = first.rows.iter().position(|row| row.param == Some(p)) else {
                return true;
            };
            let entity = &ts.entity(action.params[p].entity).id;
            event
                .fields
                .iter()
                .position(|f| &f.entity == entity)
                .is_none_or(|k| args.get(at + k) == args.get(r))
        })
    }
}

/// Whether each run mark of `args` (a call of `m`) is of the row `first` loads for it.
fn marks_name_their_rows(m: &PortMethod, first: &FnDecl, args: &[String]) -> bool {
    first.marks_in.iter().enumerate().all(|(k, mark)| {
        first
            .rows
            .iter()
            .position(|row| row.param == Some(mark.param))
            .is_none_or(|r| args.get(m.rows.len() + k) == args.get(r))
    })
}

/// Whether input `i` of `f` is the id (the column `id_wire`) of the row it writes for action
/// param `p`.
fn creates(f: &FnDecl, i: usize, p: usize, id_wire: &str) -> bool {
    f.outputs.iter().any(|o| {
        o.param == p
            && matches!(&o.kind, OutKind::Row { fields, .. }
                if fields.iter().any(|(t, a)| t.wire == id_wire
                    && matches!(a, Assigned::Input { input: k, .. } if *k == i)))
    })
}

/// Why a move that creates a row under a key over several columns is not the call.
enum KeyFault {
    /// A row has the key: the store refuses the call, whatever the model does.
    Taken,
    /// The model does not say what the call does.
    Open(String),
}

/// Why no move of a call fits the case.
enum CallFault {
    /// No move takes the call's arguments: the model refuses it.
    NoMove,
    /// A move takes them, and reaches these lines, not the case's.
    Elsewhere(Vec<String>),
    /// A move takes them but for a date, where the model writes its own.
    OtherDate(String),
    Outside(String),
}

impl CallFault {
    fn into_outcome(
        self,
        fault: &dyn Fn(String) -> Outcome,
        outside: &dyn Fn(String) -> Outcome,
    ) -> Outcome {
        match self {
            CallFault::NoMove => {
                fault("the model refuses it: no move takes these arguments".to_string())
            }
            CallFault::Elsewhere(lines) => fault(format!(
                "the model's move with these arguments reaches:\n{}",
                lines.join("\n")
            )),
            CallFault::OtherDate(why) | CallFault::Outside(why) => outside(why),
        }
    }
}

/// Whether `f` writes a number of the model to the one-column key of the row of action param `p`.
fn writes_number(f: &FnDecl, p: usize, entity: &PortEntity) -> bool {
    let column = |t: &Field| entity.key.column().is_some_and(|c| c.wire == t.wire);
    f.outputs.iter().filter(|o| o.param == p).any(|o| {
        let OutKind::Row { fields, .. } = &o.kind else {
            return false;
        };
        let lit = |a: &Assigned| matches!(a, Assigned::Lit { .. });
        fields.iter().any(|(t, a)| column(t) && lit(a))
    })
}

/// The ids `names` binds, with each `Pin::New` bound to the id the call gives it; `None`
/// when an argument is not what the move takes. With `relax`, a `Pin::Reserved` takes
/// another fresh id instead of its own.
fn bind(
    pins: &[Pin],
    args: &[String],
    names: &Names,
    ids: &[RowIds],
    ts: &TransitionSystem,
    relax: bool,
) -> Option<Names> {
    if pins.len() != args.len() {
        return None;
    }
    let mut out = names.clone();
    let fresh = |out: &Names, e: EntId, arg: &str| {
        ids[e.index()].slot(arg, ID_BAND - 1).is_some()
            && !out[e.index()].iter().any(|x| x.as_deref() == Some(arg))
    };
    for (pin, arg) in pins.iter().zip(args) {
        match pin {
            Pin::Exact(v) | Pin::Mark(v) if v != arg => return None,
            Pin::Reserved(_, id) if !relax && id != arg => return None,
            Pin::Reserved(e, id) if relax && (id == arg || !fresh(&out, *e, arg)) => return None,
            Pin::Null(null) if *null != (arg == "~") => return None,
            Pin::New(e, slot) => {
                if !fresh(&out, *e, arg) || *slot >= ts.slots(*e) {
                    return None;
                }
                out[e.index()][*slot] = Some(arg.clone());
            }
            _ => {}
        }
    }
    Some(out)
}

/// `names` with every slot a present row of `s` refers to (an owner) named as the traces
/// number it, where no id names it yet.
fn referenced(ts: &TransitionSystem, names: &Names, s: &StateSlice, ids: &[RowIds]) -> Names {
    let mut out = names.clone();
    for v in ts.var_ids() {
        let VarKind::Owner { child, parent, .. } = ts.var(v).kind else {
            continue;
        };
        for slot in 0..ts.slots(child) {
            if !s.is_present(ts, child, slot) {
                continue;
            }
            let Some(p) = ts.var(v).domain.slot(s.get(ts, v, slot)) else {
                continue;
            };
            let id = ids[parent.index()].at(usize::from(p));
            let at = &mut out[parent.index()];
            if at[usize::from(p)].is_none() && !at.contains(&Some(id.clone())) {
                at[usize::from(p)] = Some(id);
            }
        }
    }
    out
}

/// Whether `e` reads input `i` of its function.
pub(super) fn reads_input(e: &Expr, i: usize) -> bool {
    match e {
        Expr::InputIsNull { input } => *input == i,
        Expr::InputEnumEq { input, .. }
        | Expr::InputBoolEq { input, .. }
        | Expr::TimeCmp {
            left: TimeOperand::Input { input, .. },
            ..
        } => *input == i,
        Expr::Compare { left, right, .. } => left.reads_input(i) || right.reads_input(i),
        Expr::Takes { value, .. } | Expr::ValueCeiling { value, .. } => value.reads_input(i),
        Expr::SumTaken { add, .. } => {
            matches!(add, Addend::Amount { amount: Amount::Input(input), .. } if *input == i)
        }
        Expr::Not(x) => reads_input(x, i),
        Expr::And(xs) | Expr::Or(xs) => xs.iter().any(|x| reads_input(x, i)),
        Expr::Exists { body, .. } | Expr::Forall { body, .. } | Expr::Count { body, .. } => {
            reads_input(body, i)
        }
        Expr::Total(t) => {
            t.tallies().any(|t| reads_input(&t.of, i))
                || t.value().is_some_and(|v| v.reads_input(i))
        }
        _ => false,
    }
}

fn sorted(lines: &[String]) -> Vec<String> {
    let mut out: Vec<String> = lines.to_vec();
    out.sort();
    out.dedup();
    out
}
