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
use super::{mark_text, owner_var, Cx, ID_BAND, TRACES_FORMAT};
use crate::codegen::ir::{
    Assigned, DomainModel, Expr, FieldType, FnDecl, OutKind, PortArg, PortDecl, PortMethod, RowOut,
    TimeOperand,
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
    if let Some(entity) = domain.composite_key() {
        return Err(format!(
            "the primary key of entity {entity} is over several columns, which --replay does not cover yet"
        ));
    }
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
                    steps: Vec::new(),
                });
            }
            // The seed's rows: the state it names already says what the model sees of them.
            "R" | "G" => {}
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
    Reserved(EntId, usize),
    /// A value the model does not track.
    Free,
}

/// The binding of ids to slots: per entity of the system, the id number of each slot.
type Names = Vec<Vec<Option<usize>>>;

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

    /// The slot an id names among port entity `k`'s rows, by its band.
    fn slot_of(k: usize, id: &str) -> Option<usize> {
        let n: usize = id.parse().ok()?;
        let first = k * ID_BAND + 1;
        (n >= first && n < first + ID_BAND - 1).then(|| n - first)
    }

    /// The port entities of a call's arguments that name rows, by argument: `None` for an
    /// argument that names no row. `None` for an action the port does not have.
    fn id_args(&self, call: &[String]) -> Option<Vec<Option<usize>>> {
        let m = self.method(call)?;
        let mut out = Vec::new();
        for a in m.args() {
            match a {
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
            match Self::slot_of(k, &id) {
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
                    named[k].extend(Self::slot_of(k, &id));
                }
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
                    if let Some(k) = k {
                        named[*k].extend(Self::slot_of(*k, arg));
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
        let mut seed_bounds = Bounds::STATES;
        let mut case_bounds = Bounds::STATES;
        self.slots.clear();
        for (k, p) in self.port.entities.iter().enumerate() {
            let rows = seed[k].iter().max().map_or(0, |s| s + 1);
            let more = named[k].difference(&seed[k]).count();
            let at_seed = rows.max(1);
            let at_case = match birth(&p.entity) {
                Some(Birth::PreExisting) => at_seed,
                _ => (rows + more).max(1),
            };
            let (Ok(a), Ok(b)) = (u8::try_from(at_seed), u8::try_from(at_case)) else {
                return Outcome::Outside(format!(
                    "the case names {at_case} rows of {}, more than the model's 255",
                    p.entity
                ));
            };
            let nz = |x: u8| NonZeroU8::new(x).unwrap_or(NonZeroU8::MIN);
            seed_bounds.per_entity.insert(p.entity.clone(), nz(a));
            case_bounds.per_entity.insert(p.entity.clone(), nz(b));
            self.slots.push(at_case);
        }
        let ts = TransitionSystem::build_for_code(self.model, case_bounds.clone()).ts;
        let mut cx = Cx::new(self.model, &ts, self.domain);
        // The seed's ids name their own slots.
        let mut names: Names = ts.entity_ids().map(|e| vec![None; ts.slots(e)]).collect();
        for (k, slots) in seed.iter().enumerate() {
            let Some(e) = cx.entity(&self.port.entities[k].entity) else {
                continue;
            };
            for s in slots {
                names[e.index()][*s] = Some(k * ID_BAND + s + 1);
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
            let names = referenced(ts, names, &s, &cx.bands);
            cx.rename = names.clone();
            if cx.abstract_state(self.port, &s) == seed_lines {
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
        let small = TransitionSystem::build_for_code(self.model, seed_bounds.clone()).ts;
        let run = small
            .clone()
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
                    start.names = referenced(ts, names, last, &cx.bands);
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

    /// Follows the case's steps from `start`, then replays the path it took.
    fn follow(&self, ts: &TransitionSystem, cx: &mut Cx<'_>, start: Start) -> Result<(), Outcome> {
        let Start {
            mut states,
            mut actions,
            mut names,
        } = start;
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
                    let (_, read, _) = self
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
                    let here = states.last().expect("a path has a state").clone();
                    let target = sorted(&self.case.states[state]);
                    let (act, next, renamed) = self
                        .call(ts, cx, &names, &here, second, Some(&target))
                        .map_err(|e| e.into_outcome(&fault, &outside))?;
                    // The first call's write must find a row it read changed.
                    let m = self.method(first).expect("a call of the port");
                    let breaks = self.first_breaks(ts, cx, m, &here, &read, &next);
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
            let at = eval::now(ts, here).ok_or("the model has no clock")?;
            let text = mark_text(&m.inputs[k].ty, at);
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
    fn first_breaks(
        &self,
        ts: &TransitionSystem,
        cx: &Cx<'_>,
        m: &PortMethod,
        here: &StateSlice,
        read: &State,
        after: &StateSlice,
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
                    .is_some_and(|f| cx.breaks(&m.action, &f.name, params, after))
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
        for (params, next) in ts.moves_of(here, act) {
            cx.rename = names.clone();
            let Some(f) = cx.function(&m.action, &params, here, &next) else {
                unnamed = true;
                continue;
            };
            let pins = self.pins(cx, m, f, act, &params, &next, names);
            let Some(renamed) = bind(&pins, args, names, &cx.bands, ts, false) else {
                // The model creates a row in the lowest slot never used. When a row of the
                // seed refers to that slot, the row created there has the id it refers to,
                // and a case that creates another id first is no run of the model.
                if bind(&pins, args, names, &cx.bands, ts, true).is_some() {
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
                if bind(&any_date, args, names, &cx.bands, ts, false).is_some() {
                    date = pins.iter().zip(args).find_map(|(p, arg)| match p {
                        Pin::Mark(v) if v != arg => Some(format!("{v}, not {arg}")),
                        _ => None,
                    });
                }
                continue;
            };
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
                _ => return Ok((act, next, renamed)),
            }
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
        if unnamed && elsewhere.is_none() {
            return Err(CallFault::Outside(format!(
                "a move of {} has no one function that makes it, so its arguments cannot be read",
                m.action
            )));
        }
        Err(match elsewhere {
            Some(lines) => CallFault::Elsewhere(lines),
            None => CallFault::NoMove,
        })
    }

    /// The name of an input of `f` a condition reads whose argument the move leaves free.
    fn untracked_condition(&self, m: &PortMethod, f: &FnDecl, pins: &[Pin]) -> Option<String> {
        let first_input = pins.len() - m.inputs.len() - m.choices.len();
        f.conditions.iter().find_map(|c| {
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
        for (k, _) in m.rows.iter().enumerate() {
            out.push(match f.rows.get(k).and_then(|r| r.param) {
                Some(p) => {
                    let (e, s) = at(p);
                    Pin::Exact(cx.id(e, s))
                }
                None => Pin::Free,
            });
        }
        for (k, _) in m.marks.iter().enumerate() {
            out.push(match f.marks_in.get(k) {
                Some(mk) => {
                    let (e, s) = at(mk.param);
                    Pin::Exact(cx.id(e, s))
                }
                None => Pin::Free,
            });
        }
        if let Some(ev) = &m.event {
            match &f.event_in {
                Some(e) => out.extend(
                    cx.event_ids(&e.ty, action, params, &|e, s| cx.id(e, s))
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
        // The id of a row the call creates may also be written to a row under it, which may
        // come first: only the row itself binds the id, so it is looked at first.
        let id_wire = |o: &RowOut| {
            let e = action.params[o.param].entity;
            cx.port_entity(&ts.entity(e).id)
                .map(|port| port.key.only().wire.as_str())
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
                if target.wire == port.key.only().wire {
                    return match names[e.index()].get(slot).copied().flatten() {
                        Some(n) if action.params[o.param].role == ParamRole::New => {
                            Pin::Reserved(e, n)
                        }
                        Some(n) => Pin::Exact(n.to_string()),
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
            let n: usize = id.parse().ok()?;
            names[e.index()].iter().position(|x| *x == Some(n))
        };
        let mut params: Vec<Option<u8>> = vec![None; action.params.len()];
        let mut missing = false;
        for (r, row) in first.rows.iter().enumerate() {
            let p = row.param?;
            let e = action.params[p].entity;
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
            let id_wire = &cx.port_entity(&ts.entity(param.entity).id)?.key.only().wire;
            let created = m.inputs.iter().position(|input| {
                first
                    .inputs
                    .iter()
                    .position(|x| x.name == input.name)
                    .is_some_and(|i| creates(first, i, p, id_wire))
            })?;
            let id = &args[inputs_at + created];
            if id
                .parse::<usize>()
                .is_ok_and(|n| names[param.entity.index()].contains(&Some(n)))
            {
                return None;
            }
            let s = (0..ts.slots(param.entity))
                .find(|s| here.get(ts, ts.entity(param.entity).exists, *s) == Value::ABSENT)?;
            params[p] = u8::try_from(s).ok();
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

/// The ids `names` binds, with each `Pin::New` bound to the id the call gives it; `None`
/// when an argument is not what the move takes. With `relax`, a `Pin::Reserved` takes
/// another fresh id instead of its own.
fn bind(
    pins: &[Pin],
    args: &[String],
    names: &Names,
    bands: &[usize],
    ts: &TransitionSystem,
    relax: bool,
) -> Option<Names> {
    if pins.len() != args.len() {
        return None;
    }
    let mut out = names.clone();
    let fresh = |out: &Names, e: EntId, arg: &str| {
        let first = bands[e.index()];
        arg.parse::<usize>().is_ok_and(|n| {
            n >= first && n < first + ID_BAND - 1 && !out[e.index()].contains(&Some(n))
        })
    };
    for (pin, arg) in pins.iter().zip(args) {
        match pin {
            Pin::Exact(v) | Pin::Mark(v) if v != arg => return None,
            Pin::Reserved(_, id) if !relax && id.to_string() != *arg => return None,
            Pin::Reserved(e, id) if relax && (id.to_string() == *arg || !fresh(&out, *e, arg)) => {
                return None
            }
            Pin::Null(null) if *null != (arg == "~") => return None,
            Pin::New(e, slot) => {
                if !fresh(&out, *e, arg) || *slot >= ts.slots(*e) {
                    return None;
                }
                out[e.index()][*slot] = arg.parse().ok();
            }
            _ => {}
        }
    }
    Some(out)
}

/// `names` with every slot a present row of `s` refers to (an owner) named as the traces
/// number it, where no id names it yet.
fn referenced(ts: &TransitionSystem, names: &Names, s: &StateSlice, bands: &[usize]) -> Names {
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
            let id = bands[parent.index()] + usize::from(p);
            let at = &mut out[parent.index()];
            if at[usize::from(p)].is_none() && !at.contains(&Some(id)) {
                at[usize::from(p)] = Some(id);
            }
        }
    }
    out
}

/// Whether `e` reads input `i` of its function.
fn reads_input(e: &Expr, i: usize) -> bool {
    match e {
        Expr::InputIsNull { input } => *input == i,
        Expr::InputEnumEq { input, .. }
        | Expr::InputBoolEq { input, .. }
        | Expr::InputCeiling { input, .. }
        | Expr::TimeCmp {
            left: TimeOperand::Input { input, .. },
            ..
        } => *input == i,
        Expr::Not(x) => reads_input(x, i),
        Expr::And(xs) | Expr::Or(xs) => xs.iter().any(|x| reads_input(x, i)),
        Expr::Exists { body, .. } | Expr::Forall { body, .. } | Expr::Count { body, .. } => {
            reads_input(body, i)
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
