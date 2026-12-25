//! The conformance harness (docs/design/algebraic-codegen.md, "The conformance harness"): the
//! port a finished service implements, and the traces the generated harness drives it along.
//!
//! [`port`] decides the port once, in the IR, so the Rust and Go harnesses agree. [`traces`]
//! explores the transition system `check` and `verify` explore, at `Bounds::STATES`, and
//! writes walks from its initial states that take every move of a printed use case, with the
//! state the model reaches after each move and the calls it refuses on the way. The harness
//! abstracts the service's store to the same text and compares; it never asks the generated
//! core what to expect.

mod coverage;
pub mod eval;
mod mutants;
pub mod replay;

pub use mutants::{mutants, Mutant, MutantKind, Mutants};

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use rdra_ish_core::lifecycle::{
    ActionOrigin, Bounds, Caps, Domain, EntId, ParamRole, Scope, StateSlice, TransitionSystem,
    Value, VarId, VarKind,
};
use rdra_ish_core::SemanticModel;

use super::ir::{
    Arg, ArgCheck, CallerDecl, CapabilityDecl, ContractDecl, DomainModel, EntryDecl, Field,
    FieldType, FnDecl, InputType, OutKind, PortArg, PortDecl, PortEntity, PortEvent, PortInput,
    PortMethod, PortRun, Scalar, Track,
};
use super::snake;
use super::{type_ident, CodegenError, Names};
use eval::{column_var, enum_name, matching, Rows};

/// The format line every traces file starts with; the harness refuses another.
pub const TRACES_FORMAT: &str = "# rdra-ish conformance traces 5";

/// The environment variable a probe's conformance test reads its traces from when it is set
/// and not empty, in place of the traces file it names: `check --code=run` points it at the
/// mutant traces of its self-check (#439), and clears it for the run itself.
pub const TRACES_ENV: &str = "RDRA_ISH_TRACES";

/// The states the traces explore at most by default.
pub const DEFAULT_STATES: usize = 1 << 16;

/// The port of `domain`'s functions over the system `ts`, or why the harness cannot name a
/// row of it.
pub(super) fn port(
    model: &SemanticModel,
    ts: &TransitionSystem,
    domain: &DomainModel,
    names: &mut Names,
) -> Result<PortDecl, CodegenError> {
    let unsupported = |why: String| CodegenError::Conformance(why);
    for name in [
        "StoreSnapshot",
        "ConformancePort",
        "ConformanceReport",
        "Conform",
        "ConfWrite",
    ] {
        names.claim(name.to_string(), "the conformance harness".to_string())?;
    }
    let mut port = PortDecl::default();
    for e in ts.entity_ids() {
        let entity = &ts.entity(e).id;
        let Some(id) = domain.ids.iter().find(|i| i.entity == *entity) else {
            let several = model
                .entities
                .iter()
                .any(|(_, x)| x.id == *entity && x.primary_key.len() > 1);
            return Err(unsupported(if several {
                format!("entity {entity} has its state column in its primary key")
            } else {
                format!("entity {entity} has no primary key to name its rows by (mark its key columns @pk)")
            }));
        };
        if id.repr == Scalar::Bool {
            return Err(unsupported(format!(
                "entity {entity} has a Bool primary key"
            )));
        }
        let (ty, columns) = match domain.sums.iter().find(|s| s.entity == *entity) {
            Some(sum) => (sum.row.clone(), sum.row_fields.clone()),
            None => {
                let record = domain
                    .records
                    .iter()
                    .find(|r| r.id == *entity && r.kind == super::ir::RecordKind::Entity)
                    .expect("every entity is a record or a state type");
                let (ty, fields) = record.stored();
                (ty.clone(), fields.clone())
            }
        };
        let key = domain
            .row_key(entity, &columns)
            .expect("the primary key is of columns");
        if let Some((usecase, column)) = moves_key(domain, entity, &key) {
            return Err(unsupported(format!(
                "{usecase} writes {entity}.{column}, a column of its primary key"
            )));
        }
        let mut tracked = Vec::new();
        for field in &columns {
            if let Some(var) = column_var(ts, entity, &field.wire) {
                let how = if ts.var(var).domain == Domain::Nullable {
                    Track::Presence
                } else {
                    Track::Exact
                };
                tracked.push((field.clone(), how));
            } else if owner_var(model, ts, e, &field.wire).is_some() {
                tracked.push((field.clone(), Track::Exact));
            }
        }
        port.entities.push(PortEntity {
            entity: entity.clone(),
            field: snake(entity),
            ty,
            key,
            columns,
            tracked,
        });
    }
    let mut counted = BTreeSet::new();
    for v in ts.var_ids() {
        match &ts.var(v).kind {
            VarKind::Run { entity, usecase } => {
                let entity = &ts.entity(*entity).id;
                let name = names.claim(
                    format!("{}{}Run", type_ident(usecase), type_ident(entity)),
                    format!("the run marks of {usecase} on {entity}"),
                )?;
                let id_ty = port
                    .entities
                    .iter()
                    .find(|p| p.entity == *entity)
                    .map(|p| p.key.ty.clone())
                    .expect("every entity of the system is in the port");
                port.runs.push(PortRun {
                    name,
                    field: format!("{}_{}_runs", snake(usecase), snake(entity)),
                    usecase: usecase.clone(),
                    entity: entity.clone(),
                    id_ty,
                });
            }
            VarKind::Raised {
                event,
                handler: Some(handler),
                ..
            } => {
                counted.insert(format!(
                    "the count of {event} events {handler} has yet to handle (a counted trigger)"
                ));
            }
            VarKind::Prop { entity, key } => {
                counted.insert(format!(
                    "the proposition {key} of {}",
                    ts.entity(*entity).id
                ));
            }
            VarKind::Now if !domain.reads_clock() => {
                counted.insert("the clock (`now`): the traces take no tick".to_string());
            }
            _ => {}
        }
    }
    port.unchecked = counted.into_iter().collect();
    for event in &domain.events {
        let ids: Vec<_> = event
            .fields
            .iter()
            .map(|f| {
                let tracked = raised_var(ts, &f.entity, &event.name).is_some();
                (f.clone(), tracked)
            })
            .collect();
        if ids.iter().any(|(_, t)| *t) {
            port.events.push(PortEvent {
                ty: event.name.clone(),
                field: snake(&event.name),
                ids,
            });
        }
    }
    let mut actions: Vec<&str> = Vec::new();
    for f in &domain.fns {
        if !actions.contains(&f.action.as_str()) {
            actions.push(&f.action);
        }
    }
    for action in actions {
        let group: Vec<&FnDecl> = domain.fns.iter().filter(|f| f.action == action).collect();
        let first = group[0];
        let id_of = |entity: &str| -> Result<String, CodegenError> {
            domain
                .ids
                .iter()
                .find(|i| i.entity == entity)
                .map(|i| i.name.clone())
                .ok_or_else(|| {
                    unsupported(format!(
                        "{action} takes a {entity} row, which has no id to load it by"
                    ))
                })
        };
        let mut rows = Vec::new();
        for r in &first.rows {
            rows.push(Arg {
                name: r.name.clone(),
                ty: id_of(&r.entity)?,
            });
        }
        let marks = first
            .marks_in
            .iter()
            .map(|m| {
                let decl = domain
                    .marks
                    .iter()
                    .find(|d| d.name == m.ty)
                    .expect("a mark argument has a mark type");
                Arg {
                    name: m.name.clone(),
                    ty: decl.id_ty.clone(),
                }
            })
            .collect();
        let mut inputs: Vec<PortInput> = Vec::new();
        let mut choices: Vec<Arg> = Vec::new();
        for f in &group {
            for input in &f.inputs {
                let InputType::Value(ty) = &input.ty else {
                    continue;
                };
                let clock = f.clock().is_some_and(|i| f.inputs[i].name == input.name);
                match inputs.iter_mut().find(|x| x.name == input.name) {
                    Some(known) => {
                        known.marks.extend(&input.marks);
                        known.marks.sort_unstable();
                        known.marks.dedup();
                    }
                    None => inputs.push(PortInput {
                        name: input.name.clone(),
                        ty: ty.clone(),
                        nullable: input.nullable,
                        wrapped: input.wrapped,
                        marks: input.marks.clone(),
                        clock,
                    }),
                }
            }
            for c in &f.chosen {
                let name = f.choice_name(c);
                if !choices.iter().any(|a| a.name == name) {
                    choices.push(Arg {
                        name,
                        ty: c.enum_ty.clone(),
                    });
                }
            }
        }
        let pascal = type_ident(action);
        let write = domain
            .dispatchers
            .iter()
            .find(|d| d.name == format!("Run{pascal}"))
            .map_or_else(|| first.result.clone(), |d| d.outcome.clone());
        port.methods.push(PortMethod {
            write,
            action: action.to_string(),
            name: type_ident(action),
            usecase: first.usecase.clone(),
            rows,
            marks,
            event: first.event_in.as_ref().map(|e| Arg {
                name: e.name.clone(),
                ty: e.ty.clone(),
            }),
            inputs,
            choices,
        });
    }
    port.contracts = contracts(domain, &port.methods, names)?;
    Ok(port)
}

/// One contract per use case of `methods`, in the order of its first method.
fn contracts(
    domain: &DomainModel,
    methods: &[PortMethod],
    names: &mut Names,
) -> Result<Vec<ContractDecl>, CodegenError> {
    let mut out: Vec<ContractDecl> = Vec::new();
    for (i, m) in methods.iter().enumerate() {
        if let Some(c) = out.iter_mut().find(|c| c.usecase == m.usecase) {
            c.methods.push(i);
            continue;
        }
        let decl = domain.usecases.iter().find(|u| u.id == m.usecase);
        let pascal = type_ident(&m.usecase);
        out.push(ContractDecl {
            name: super::claim_first(
                names,
                [format!("{pascal}UseCase"), format!("{pascal}Contract")],
                format!("the contract of {}", m.usecase),
            )?,
            usecase: m.usecase.clone(),
            label: decl.map_or_else(String::new, |d| d.label.clone()),
            site: decl.and_then(|d| d.site.clone()),
            intent: decl.map_or_else(Vec::new, |d| d.intent.clone()),
            error: domain
                .error_of(&m.usecase)
                .map_or_else(String::new, |e| e.name.clone()),
            methods: vec![i],
            entries: Vec::new(),
            caller: None,
        });
    }
    Ok(out)
}

/// The callers of every contract (#337): the actors that perform its use case, each by a
/// capability type of its own, claimed once.
pub(super) fn add_callers(
    model: &SemanticModel,
    domain: &mut DomainModel,
    names: &mut Names,
) -> Result<(), CodegenError> {
    let Some(mut port) = domain.port.take() else {
        return Ok(());
    };
    for c in &mut port.contracts {
        let Some((uc, _)) = model.use_cases.iter().find(|(_, u)| u.id == c.usecase) else {
            continue;
        };
        let mut actors = Vec::new();
        for a in rdra_ish_core::actors_for_usecase(model, uc) {
            let actor = &model.actors[a];
            let i = match domain.capabilities.iter().position(|x| x.actor == actor.id) {
                Some(i) => i,
                None => {
                    let pascal = type_ident(&actor.id);
                    domain.capabilities.push(CapabilityDecl {
                        actor: actor.id.clone(),
                        label: actor.label.clone(),
                        name: super::claim_first(
                            names,
                            [format!("{pascal}Capability"), format!("{pascal}Cap")],
                            format!("the capability of {}", actor.id),
                        )?,
                    });
                    domain.capabilities.len() - 1
                }
            };
            actors.push(i);
        }
        if actors.is_empty() {
            continue;
        }
        let pascal = type_ident(&c.usecase);
        c.caller = Some(CallerDecl {
            name: super::claim_first(
                names,
                [format!("{pascal}Caller"), format!("{pascal}UseCaseCaller")],
                format!("the callers of {}", c.usecase),
            )?,
            actors,
        });
    }
    domain.port = Some(port);
    Ok(())
}

/// The entry points of the actions with no printed function (#335), added to their use
/// cases' contracts: a contract of its own for a use case with none printed. An action whose
/// rows have no id type gets none.
pub(super) fn add_entries(
    ts: &TransitionSystem,
    domain: &mut DomainModel,
    names: &mut Names,
) -> Result<(), CodegenError> {
    let Some(mut port) = domain.port.take() else {
        return Ok(());
    };
    for skipped in &domain.skipped {
        let Some(action) = ts.actions().iter().find(|a| a.name == skipped.action) else {
            continue;
        };
        let mut rows = Vec::new();
        for p in &action.params {
            let entity = &ts.entity(p.entity).id;
            let Some(id) = domain.ids.iter().find(|i| i.entity == *entity) else {
                rows.clear();
                break;
            };
            let base = snake(entity);
            let mut name = base.clone();
            let mut k = 2;
            while rows.iter().any(|(n, _): &(String, String)| *n == name) {
                name = format!("{base}_{k}");
                k += 1;
            }
            rows.push((name, id.name.clone()));
        }
        if rows.is_empty() && !action.params.is_empty() {
            continue;
        }
        let entry = EntryDecl {
            action: action.name.clone(),
            name: type_ident(&action.name),
            rows,
        };
        if let Some(c) = port
            .contracts
            .iter_mut()
            .find(|c| c.usecase == skipped.usecase)
        {
            c.entries.push(entry);
            continue;
        }
        let decl = domain.usecases.iter().find(|u| u.id == skipped.usecase);
        let pascal = type_ident(&skipped.usecase);
        port.contracts.push(ContractDecl {
            name: super::claim_first(
                names,
                [format!("{pascal}UseCase"), format!("{pascal}Contract")],
                format!("the contract of {}", skipped.usecase),
            )?,
            usecase: skipped.usecase.clone(),
            label: decl.map_or_else(String::new, |d| d.label.clone()),
            site: decl.and_then(|d| d.site.clone()),
            intent: decl.map_or_else(Vec::new, |d| d.intent.clone()),
            error: domain
                .error_of(&skipped.usecase)
                .map_or_else(String::new, |e| e.name.clone()),
            methods: Vec::new(),
            entries: vec![entry],
            caller: None,
        });
    }
    domain.port = Some(port);
    Ok(())
}

/// The unimplemented port's names (docs/design/algebraic-codegen.md, "The unimplemented
/// port"): Go's `UnimplementedConformancePort` and `ErrUnimplemented`, TypeScript's
/// `UnimplementedConformancePort` and `Unimplemented`, and Rust's `Unimplemented<Contract>`
/// per contract. Claimed for every language, so a model type takes none of them in any.
pub(super) fn claim_unimplemented(
    domain: &DomainModel,
    names: &mut Names,
) -> Result<(), CodegenError> {
    let Some(port) = &domain.port else {
        return Ok(());
    };
    if port.contracts.is_empty() {
        return Ok(());
    }
    for name in [UNIMPLEMENTED_PORT, "ErrUnimplemented", "Unimplemented"] {
        names.claim(name.to_string(), "the unimplemented port".to_string())?;
    }
    for c in &port.contracts {
        names.claim(
            unimplemented_contract(&c.name),
            format!("the unimplemented {}", c.name),
        )?;
    }
    Ok(())
}

/// The type a service embeds or extends to build before it implements every contract.
pub(crate) const UNIMPLEMENTED_PORT: &str = "UnimplementedConformancePort";

/// What the conformance test prints before the first fault of the stores.
pub(crate) const STORES_REPORT: &str = "rdra-ish conformance: the store check fails, first at: ";

/// What it prints when it found none (`check --code=run` reads the line).
pub const STORES_OK: &str = "rdra-ish stores: ok";

/// What a store check's line holds where a store is not written yet: such a check is not one
/// of a finished store, so it fails nothing.
pub(crate) const STORES_UNWRITTEN: &str = "not implemented";

/// What the harness prints, then the calls it stopped at, when a service returned the
/// unimplemented port's error (`check --code=run` reads the line).
pub const UNIMPLEMENTED_REPORT: &str = "rdra-ish conformance: unimplemented:";

/// The prefix of what a property test run by `check --code=run --pbt` prints
/// (docs/design/pbt-conformance.md). Every language's runner prints, on stdout, `<prefix> ok
/// <runs> cases (seed <seed>)` when every generated case passed; and, for a case that failed,
/// `<prefix> a generated case fails (seed <seed>): <why>`, then a line ending `<<'RDRA_CASE'`,
/// the case as a traces file, and a line `RDRA_CASE` ([`PBT_CASE_END`]), on either stream.
pub const PBT_REPORT: &str = "rdra-ish pbt:";

/// The line that ends a failing case in a property test's output, after the heredoc that
/// starts it (`... --replay - <<'RDRA_CASE'`).
pub const PBT_CASE_END: &str = "RDRA_CASE";

/// The environment variables a property test reads the number of its cases and its seed
/// from; `check --code=run --pbt` sets both.
pub const PBT_RUNS_ENV: &str = "RDRA_PBT_RUNS";
pub const PBT_SEED_ENV: &str = "RDRA_PBT_SEED";

/// Rust's marker trait of a contract a service has not implemented yet.
pub(crate) fn unimplemented_contract(contract: &str) -> String {
    format!("Unimplemented{contract}")
}

/// The first use case that changes a column of `entity`'s key over several columns, and the
/// column: a write names the row by the id it ends with, so it would not find the row.
fn moves_key<'d>(
    domain: &'d DomainModel,
    entity: &str,
    key: &'d super::ir::RowKey,
) -> Option<(&'d str, &'d str)> {
    if key.column().is_some() {
        return None;
    }
    domain.fns.iter().find_map(|f| {
        f.outputs.iter().find_map(|o| {
            let OutKind::Row { fields, .. } = &o.kind else {
                return None;
            };
            let source = f
                .rows
                .iter()
                .position(|r| r.param == Some(o.param) && r.entity == entity)?;
            let part = key.parts.iter().find(|p| {
                !fields.iter().any(|(t, a)| {
                    t.wire == p.wire
                        && matches!(a, super::ir::Assigned::From { row, field, .. }
                            if *row == source && field.wire == p.wire)
                })
            })?;
            Some((f.usecase.as_str(), part.wire.as_str()))
        })
    })
}

/// The id types a call's argument `a` holds: its own, or an event's.
pub(super) fn id_types<'d>(domain: &'d DomainModel, a: &PortArg<'d>) -> Vec<&'d str> {
    match a {
        PortArg::Id(a) => vec![a.ty.as_str()],
        PortArg::Event(a) => domain
            .events
            .iter()
            .filter(|e| e.name == a.ty)
            .flat_map(|e| &e.fields)
            .map(|f| f.id_ty.as_str())
            .collect(),
        PortArg::Input(_) | PortArg::Choice(_) => Vec::new(),
    }
}

/// The owner var of `entity`'s one-column key `column`.
fn owner_var(
    model: &SemanticModel,
    ts: &TransitionSystem,
    e: EntId,
    column: &str,
) -> Option<VarId> {
    ts.var_ids().find(|v| match &ts.var(*v).kind {
        VarKind::Owner { child, fk, .. } => {
            let fk = model.foreign_key(*fk);
            *child == e && matches!(fk.columns.as_slice(), [(c, _)] if c == column)
        }
        _ => false,
    })
}

/// The latch that remembers `event` (by its type name) was raised on a row of `entity`.
fn raised_var(ts: &TransitionSystem, entity: &str, event: &str) -> Option<VarId> {
    ts.var_ids().find(|v| {
        matches!(&ts.var(*v).kind, VarKind::Raised { entity: e, event: ev, handler: None }
            if ts.entity(*e).id == entity && type_ident(ev) == event)
    })
}

/// What [`traces`] wrote and how much of the system it covers.
#[derive(Clone, Debug, Default)]
pub struct Traces {
    pub text: String,
    /// States the printed use cases reach from the initial states.
    pub states: usize,
    /// Distinct moves of the printed use cases from those states, and how many a trace takes.
    pub moves: usize,
    pub covered: usize,
    /// Moves of use cases with no function, or of no use case (a tick), which the traces leave out.
    pub left_out: usize,
    /// The left-out moves by what makes them: a use case, or a tick.
    pub left_out_by: std::collections::BTreeMap<String, usize>,
    /// Whether BFS reached every state below the cap.
    pub complete: bool,
    pub traces: usize,
    pub calls: usize,
    pub refusals: usize,
    /// Calls whose write the traces try after another call changed a row it writes.
    pub interleavings: usize,
    /// States the BFS explored, reached by any move (a tick, a use case with no function too).
    pub explored: usize,
    /// The bound the BFS ran at: rows per entity, and the top of the Int range `0..=int_max`.
    pub instances: u8,
    /// The entities with another count, as ` (Task=2)`, or nothing.
    pub more_rows: String,
    pub int_max: u8,
    /// The state cap the BFS stopped at, or would have.
    pub cap: usize,
    /// The actions whose call takes one existing row, first: the calls an `X` row tries.
    pub one_row: Vec<String>,
    /// The text of an id no row of the traces has: one past the most slots of any entity.
    pub absent_id: String,
    /// The refused calls tried, by the kind of refusal they expect.
    pub kinds: std::collections::BTreeMap<&'static str, usize>,
    /// The refusals of the model the traces do not try.
    pub untried: Untried,
    /// The refused calls a condition rejects, by condition: what a model without that guard
    /// would run.
    pub guards: Vec<Guarded>,
    /// The port's actions no row of the traces runs.
    pub never_run: Vec<String>,
    /// Traces seeded at a state the calls reach, each then one call (seed and path, H1).
    pub seeded: usize,
    /// The port's actions no row of the traces tries as refused.
    pub never_refused: Vec<String>,
}

/// A refused call of the traces that a condition rejects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guarded {
    /// The condition's id.
    pub condition: String,
    /// The state the call is refused in, as the traces number it.
    pub state: String,
    /// The `X` row, as the traces spell it.
    pub row: String,
}

/// One move of a printed use case: the call that makes it.
struct Call {
    from: u32,
    to: u32,
    /// Empty for a tick of the model's clock, which no line of the traces spells.
    action: String,
    act: usize,
    /// The function the move takes, and the slot of each param.
    function: String,
    params: Vec<u8>,
    args: Vec<String>,
}

/// The bounds the traces explore: `Bounds::STATES`, and two rows of an entity with a key to
/// itself. With one row its parent is always the row itself, so a service that writes a row's
/// own id as its parent would pass.
pub fn trace_bounds(model: &SemanticModel) -> Bounds {
    let mut bounds = Bounds::STATES;
    for (_, fk) in model.foreign_keys() {
        if fk.parent == fk.child {
            let id = model.entities[fk.child].id.clone();
            bounds.per_entity.insert(id, Bounds::VERIFY.instances);
        }
    }
    bounds
}

/// The traces of `domain`'s port, from a BFS of `model` at [`trace_bounds`] that stops at
/// `cap` states. `header` lines go after the format line.
pub fn traces(
    model: &SemanticModel,
    domain: &DomainModel,
    cap: usize,
    header: &[String],
) -> Result<Traces, CodegenError> {
    let port = domain
        .port
        .as_ref()
        .expect("traces are written for a model with a port");
    let explore = |bounds: &Bounds| {
        let ts = TransitionSystem::build(model, bounds.clone(), &Scope::ALL).ts;
        ts.run(Caps::new(Caps::for_instances(1).patterns, cap))
    };
    let mut bounds = trace_bounds(model);
    let mut run = explore(&bounds);
    if !run.complete && bounds != Bounds::STATES {
        // A second row of those entities is worth less than the refused calls, which only a
        // complete run can name.
        let one = explore(&Bounds::STATES);
        if one.complete {
            (bounds, run) = (Bounds::STATES, one);
        }
    }
    let ts = &run.system;
    let cx = Cx::new(model, ts, domain);

    // Every move, and the calls that make the moves of a printed use case.
    let mut seen: HashSet<(u32, u32, usize, Vec<u8>)> = HashSet::new();
    let mut moved: HashSet<(u32, usize, Vec<u8>)> = HashSet::new();
    let mut calls: Vec<Call> = Vec::new();
    let mut dropped: BTreeSet<String> = BTreeSet::new();
    let mut out = Traces {
        complete: run.complete,
        explored: run.states.len(),
        instances: bounds.instances.get(),
        more_rows: bounds.per_entity_note(),
        int_max: bounds.int_max,
        cap,
        ..Traces::default()
    };
    out.absent_id = (port.entities.len() * ID_BAND + 1).to_string();
    out.one_row = port
        .methods
        .iter()
        .filter(|m| {
            ts.actions().iter().any(|a| {
                a.name == m.action
                    && matches!(a.params.as_slice(), [p] if p.role == ParamRole::Existing)
            })
        })
        .map(|m| m.action.clone())
        .collect();

    for edge in run.edges() {
        let (act, params) = run.step(edge);
        moved.insert((edge.from, act.index(), params.to_vec()));
        if !seen.insert((edge.from, edge.to, act.index(), params.to_vec())) {
            continue;
        }
        let action = &ts.actions()[act.index()];
        let ActionOrigin::UseCase { .. } = action.origin else {
            // Time passes between two calls: the next one takes the later time.
            if domain.reads_clock() {
                calls.push(Call {
                    from: edge.from,
                    to: edge.to,
                    action: String::new(),
                    act: act.index(),
                    function: String::new(),
                    params: Vec::new(),
                    args: Vec::new(),
                });
                continue;
            }
            out.left_out += 1;
            *out.left_out_by.entry("a tick".to_string()).or_default() += 1;
            continue;
        };
        let Some(method) = port.methods.iter().find(|m| m.action == action.name) else {
            out.left_out += 1;
            *out.left_out_by.entry(action.name.clone()).or_default() += 1;
            continue;
        };
        let pre = &run.states.at(edge.from as usize);
        let post = &run.states.at(edge.to as usize);
        let Some(f) = cx.function(&action.name, params, pre, post) else {
            // The port runs the action, so one of its functions makes the move: a move the
            // traces cannot give a function would leave a use case the code has untested.
            dropped.insert(action.name.clone());
            continue;
        };
        calls.push(Call {
            from: edge.from,
            to: edge.to,
            action: action.name.clone(),
            act: act.index(),
            function: f.name.clone(),
            params: params.to_vec(),
            args: cx.args(method, f, params, pre, post),
        });
    }

    if !dropped.is_empty() {
        return Err(CodegenError::Conformance(format!(
            "no one function makes some moves of {}: the traces would leave them out (a bug in rdra-ish)",
            dropped.into_iter().collect::<Vec<_>>().join(", ")
        )));
    }

    // The states the calls reach from the initial states, and a shortest call path to each.
    let n = run.states.len();
    let mut out_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, c) in calls.iter().enumerate() {
        out_of[c.from as usize].push(i);
    }
    let mut parent: Vec<Option<usize>> = vec![None; n];
    let mut root: Vec<Option<u32>> = vec![None; n];
    let mut queue = VecDeque::new();
    let states = u32::try_from(n).expect("a run numbers its states with a `u32`");
    for at in 0..states {
        if run.parent(at).is_none() {
            root[at as usize] = Some(at);
            queue.push_back(at);
        }
    }
    while let Some(u) = queue.pop_front() {
        for &c in &out_of[u as usize] {
            let to = calls[c].to;
            let v = to as usize;
            if root[v].is_none() {
                root[v] = root[u as usize];
                parent[v] = Some(c);
                queue.push_back(to);
            }
        }
    }
    let reached: Vec<u32> = (0..states)
        .filter(|s| root[*s as usize].is_some())
        .collect();
    out.states = reached.len();
    out.moves = (reached.iter().flat_map(|s| &out_of[*s as usize]))
        .filter(|c| !calls[**c].is_tick())
        .count();

    // The calls the model refuses from each reached state: a use case over one row it runs
    // from no state of that row, where BFS makes no move and the functions allow none. Only
    // a complete run says no move exists.
    let refusals = |s: u32, untried: &mut Untried| -> Vec<Refused> {
        if !run.complete {
            return Vec::new();
        }
        cx.refusals(
            port,
            &run.states.at(s as usize),
            |act, params| moved.contains(&(s, act, params.to_vec())),
            untried,
        )
    };
    // A call on a row that does not exist is refused in any state, complete run or not.
    let mut absent = cx.absent_refusals(port, &out.one_row, &out.absent_id);
    // Nor is a row found by a part of its key: once per action, in the first state that has one.
    let mut near: BTreeMap<u32, Vec<Refused>> = BTreeMap::new();
    let mut unmissed = out.one_row.clone();
    for &s in &reached {
        if unmissed.is_empty() {
            break;
        }
        let misses = cx.near_misses(
            port,
            &mut unmissed,
            &run.states.at(s as usize),
            &out.absent_id,
        );
        if !misses.is_empty() {
            near.insert(s, misses);
        }
    }

    // The walk: take a move not taken yet from where the trace is; when there is none, start
    // a new trace and follow the shortest path to a state that has one.
    let mut text = String::new();
    text.push_str(TRACES_FORMAT);
    text.push('\n');
    for line in header {
        text.push_str(&format!("# {line}\n"));
    }
    let mut body = String::new();
    let mut used_states: BTreeSet<u32> = BTreeSet::new();
    let mut visited: HashSet<u32> = HashSet::new();
    let mut left: Vec<Vec<usize>> = out_of.clone();
    let mut pending: BTreeSet<u32> = reached
        .iter()
        .copied()
        .filter(|s| !left[*s as usize].is_empty())
        .collect();
    let arrive = |s: u32,
                  body: &mut String,
                  visited: &mut HashSet<u32>,
                  out: &mut Traces,
                  used: &mut BTreeSet<u32>| {
        used.insert(s);
        if visited.insert(s) {
            let misses = near.get(&s).into_iter().flatten().cloned();
            for r in refusals(s, &mut out.untried).into_iter().chain(misses) {
                out.refusals += 1;
                *out.kinds.entry(r.kind).or_default() += 1;
                let row = format!("X {} {}{}", r.kind, r.action, joined(&r.args));
                for c in r.conditions {
                    out.guards.push(Guarded {
                        condition: c,
                        state: s.to_string(),
                        row: row.clone(),
                    });
                }
                body.push_str(&row);
                body.push('\n');
            }
        }
    };
    // Every initial state starts a trace, so its seeding is checked even with no move.
    let mut starts: Vec<u32> = reached
        .iter()
        .copied()
        .filter(|s| root[*s as usize] == Some(*s))
        .collect();
    starts.reverse();
    loop {
        let target = match starts.pop() {
            Some(s) => s,
            None => match pending.iter().next() {
                Some(s) => *s,
                None => break,
            },
        };
        // A new trace: seed the initial state, then follow the path to `target`.
        let init = root[target as usize].expect("a reached state has an initial state");
        out.traces += 1;
        used_states.insert(init);
        body.push_str(&format!("T {init}\n"));
        for line in cx.seed(port, &run.states.at(init as usize), out.traces - 1) {
            body.push_str(&format!("R {line}\n"));
        }
        body.push_str("G\n");
        arrive(init, &mut body, &mut visited, &mut out, &mut used_states);
        // The first trace also names, once per action over one existing row, a row that does
        // not exist: the service's load must answer `NotFound`.
        for r in absent.drain(..) {
            out.refusals += 1;
            *out.kinds.entry(r.kind).or_default() += 1;
            body.push_str(&format!("X {} {}{}\n", r.kind, r.action, joined(&r.args)));
        }
        let mut path = Vec::new();
        let mut at = target;
        while let Some(c) = parent[at as usize] {
            path.push(c);
            at = calls[c].from;
        }
        path.reverse();
        let mut here = init;
        for c in path {
            let call = &calls[c];
            if !call.is_tick() {
                out.calls += 1;
                body.push_str(&call.line());
            }
            here = call.to;
            arrive(here, &mut body, &mut visited, &mut out, &mut used_states);
        }
        // Take moves not taken yet while there are some here, preferring one into a state
        // that has more.
        loop {
            if left[here as usize].is_empty() {
                pending.remove(&here);
                break;
            }
            let pick = left[here as usize]
                .iter()
                .position(|c| {
                    let to = calls[*c].to;
                    to != here && !left[to as usize].is_empty()
                })
                .unwrap_or(0);
            let c = left[here as usize].remove(pick);
            if left[here as usize].is_empty() {
                pending.remove(&here);
            }
            let call = &calls[c];
            if !call.is_tick() {
                out.calls += 1;
                out.covered += 1;
                body.push_str(&call.line());
            }
            here = call.to;
            arrive(here, &mut body, &mut visited, &mut out, &mut used_states);
        }
    }
    // Interleavings: in a reached state, call B between the read and the write of A (B may be
    // A again). When B leaves a row A writes in another state than A read it in, deletes it,
    // or creates the row A creates, and the model has no move of A from there, A's write must
    // be refused and change nothing: `check` and `verify` ran A as one atomic action and never
    // explored that write. One trace per pair of A's function and B's use case.
    let mut tried: BTreeSet<(String, String)> = BTreeSet::new();
    for &s in &reached {
        for &a in &out_of[s as usize] {
            for &b in &out_of[s as usize] {
                let (ca, cb) = (&calls[a], &calls[b]);
                if tried.contains(&(ca.function.clone(), cb.action.clone()))
                    || moved.contains(&(cb.to, ca.act, ca.params.clone()))
                    || !cx.breaks(
                        &ca.action,
                        &ca.function,
                        &ca.params,
                        &run.states.at(cb.to as usize),
                    )
                {
                    continue;
                }
                tried.insert((ca.function.clone(), cb.action.clone()));
                let init = root[s as usize].expect("a reached state has an initial state");
                out.traces += 1;
                out.interleavings += 1;
                used_states.insert(init);
                used_states.insert(cb.to);
                body.push_str(&format!("T {init}\n"));
                for line in cx.seed(port, &run.states.at(init as usize), out.traces - 1) {
                    body.push_str(&format!("R {line}\n"));
                }
                body.push_str("G\n");
                let mut path = Vec::new();
                let mut at = s;
                while let Some(c) = parent[at as usize] {
                    path.push(c);
                    at = calls[c].from;
                }
                path.reverse();
                for c in path {
                    let call = &calls[c];
                    if call.is_tick() {
                        continue;
                    }
                    out.calls += 1;
                    used_states.insert(call.to);
                    body.push_str(&call.line());
                }
                body.push_str(&format!(
                    "I {} {}{} | {}{}\n",
                    cb.to,
                    ca.action,
                    joined(&ca.args),
                    cb.action,
                    joined(&cb.args)
                ));
            }
        }
    }
    // Seed and path (H1): a few reached states seeded directly, each followed by one call
    // out of it, which the paths above make from the same state reached by calls. A state
    // with a run mark or a raise is left out: the rows of a seed do not hold those.
    // The first such states in BFS order, of at most `SEEDED * 16` looked at.
    let first_call = |s: u32| {
        (out_of[s as usize].iter())
            .map(|c| &calls[*c])
            .find(|c| !c.is_tick())
    };
    let seedable: Vec<u32> = reached
        .iter()
        .copied()
        .filter(|s| root[*s as usize] != Some(*s) && first_call(*s).is_some())
        .take(SEEDED * 16)
        .filter(|s| {
            cx.abstract_state(port, &run.states.at(*s as usize))
                .iter()
                .all(|l| !l.starts_with("mark ") && !l.starts_with("raised "))
        })
        .take(SEEDED)
        .collect();
    for &s in &seedable {
        let call = first_call(s).expect("a seeded state has a call");
        out.traces += 1;
        out.seeded += 1;
        out.calls += 1;
        used_states.insert(s);
        used_states.insert(call.to);
        body.push_str(&format!("T {s}\n"));
        for line in cx.seed(port, &run.states.at(s as usize), out.traces - 1) {
            body.push_str(&format!("R {line}\n"));
        }
        body.push_str("G\n");
        body.push_str(&call.line());
    }
    // The states first, so the harness knows each before a trace names it.
    for s in &used_states {
        text.push_str(&format!("S {s}\n"));
        for line in cx.abstract_state(port, &run.states.at(*s as usize)) {
            text.push_str(&format!("A {line}\n"));
        }
    }
    // The port's actions no row runs, and those no row tries as refused.
    let mut ran: BTreeSet<&str> = BTreeSet::new();
    let mut refused: BTreeSet<&str> = BTreeSet::new();
    for line in body.lines() {
        let mut toks = line.split_whitespace();
        match (toks.next(), toks.next(), toks.next()) {
            (Some("C"), _, Some(action)) => {
                ran.insert(action);
            }
            (Some("I"), _, Some(first)) => {
                ran.insert(first);
                if let Some(second) = line
                    .split(" | ")
                    .nth(1)
                    .and_then(|r| r.split_whitespace().next())
                {
                    ran.insert(second);
                }
            }
            // A call on a row that does not exist is no refusal of the model's states.
            (Some("X"), Some(kind), Some(action)) if kind != "NotFound" => {
                refused.insert(action);
            }
            _ => {}
        }
    }
    for m in &port.methods {
        if !ran.contains(m.action.as_str()) {
            out.never_run.push(m.action.clone());
        }
        if !refused.contains(m.action.as_str()) {
            out.never_refused.push(m.action.clone());
        }
    }
    text.push_str(&body);
    out.text = text;
    Ok(out)
}

impl Call {
    fn is_tick(&self) -> bool {
        self.action.is_empty()
    }

    /// Its line in the traces.
    fn line(&self) -> String {
        format!("C {} {}{}\n", self.to, self.action, joined(&self.args))
    }
}

fn joined(args: &[String]) -> String {
    args.iter().map(|a| format!(" {a}")).collect()
}

/// The ids of one entity's rows: entity `k` of the port numbers its rows from
/// `k * ID_BAND + 1`, so a service that reads one entity's id where it should read another's
/// names a row that does not exist.
pub(super) const ID_BAND: usize = 100;

/// The text of the id of `entity`'s row at `slot`: `k * ID_BAND + slot + 1` for the port's
/// entity `k`, in every id type the harness parses.
fn row_id(domain: &DomainModel, entity: &str, slot: usize) -> String {
    let k = domain
        .port
        .as_ref()
        .and_then(|p| p.entities.iter().position(|x| x.entity == entity))
        .unwrap_or(0);
    (k * ID_BAND + slot + 1).to_string()
}

/// The text of the id of the first row of the entity whose id type is `ty`.
fn first_id(domain: &DomainModel, ty: &str) -> String {
    let entity = domain
        .port
        .as_ref()
        .and_then(|p| p.entities.iter().find(|x| x.key.ty == ty))
        .map(|x| x.entity.clone())
        .unwrap_or_default();
    row_id(domain, &entity, 0)
}

struct Cx<'a> {
    model: &'a SemanticModel,
    ts: &'a TransitionSystem,
    domain: &'a DomainModel,
    /// Per entity of the system, the id of its first row ([`row_id`]).
    bands: Vec<usize>,
    /// Per column of a port entity, `(entity, column)`: whether the system tracks its value,
    /// and whether it tracks whether it is null.
    tracked: std::collections::HashMap<(String, String), (bool, bool)>,
    /// Per entity of the system, the id number of each slot, for a case whose ids are not
    /// the slots' ([`replay`]); empty for the traces, whose ids are [`row_id`]'s.
    rename: Vec<Vec<Option<usize>>>,
}

impl<'a> Cx<'a> {
    fn new(model: &'a SemanticModel, ts: &'a TransitionSystem, domain: &'a DomainModel) -> Self {
        let bands = ts
            .entity_ids()
            .map(|e| {
                row_id(domain, &ts.entity(e).id, 0)
                    .parse::<usize>()
                    .expect("an id is a number")
            })
            .collect();
        let mut tracked = std::collections::HashMap::new();
        for p in domain.port.iter().flat_map(|p| &p.entities) {
            let Some(e) = ts.entity_ids().find(|e| ts.entity(*e).id == p.entity) else {
                continue;
            };
            for field in &p.columns {
                let column = column_var(ts, &p.entity, &field.wire);
                let value = owner_var(model, ts, e, &field.wire).is_some()
                    || column.is_some_and(|v| !matches!(ts.var(v).domain, Domain::Nullable));
                tracked.insert(
                    (p.entity.clone(), field.wire.clone()),
                    (value, column.is_some()),
                );
            }
        }
        Cx {
            model,
            ts,
            domain,
            bands,
            tracked,
            rename: Vec::new(),
        }
    }
}

impl Cx<'_> {
    /// The text of the id of entity `e`'s row at `slot` in `state`: [`Cx::id`], or for a key
    /// over several columns the text of each, joined by `,`.
    fn key(&self, e: EntId, slot: usize, state: &StateSlice) -> String {
        let port = self.port_entity(&self.ts.entity(e).id);
        match port.map(|p| &p.key) {
            Some(key) if key.column().is_none() => key
                .parts
                .iter()
                .map(|f| self.key_part(e, slot, f, state))
                .collect::<Vec<_>>()
                .join(","),
            _ => self.id(e, slot),
        }
    }

    /// The value of `field`, a column of a key over several, in entity `e`'s row at `slot`:
    /// what the state holds of a column the system tracks, else a value of the slot's own.
    fn key_part(&self, e: EntId, slot: usize, field: &Field, state: &StateSlice) -> String {
        let owner = owner_var(self.model, self.ts, e, &field.wire);
        // A deleted row's mark or raise names it still: the traces have one parent to name.
        if let (Some(var), false) = (owner, state.is_present(self.ts, e, slot)) {
            if let VarKind::Owner { parent, .. } = &self.ts.var(var).kind {
                return self.id(*parent, 0);
            }
        }
        let tracked =
            owner.is_some() || column_var(self.ts, &self.ts.entity(e).id, &field.wire).is_some();
        match field.ty {
            FieldType::Scalar(Scalar::Int | Scalar::String | Scalar::Money | Scalar::Decimal)
                if !tracked =>
            {
                self.id(e, slot)
            }
            _ => self.concrete(e, slot, field, false, state),
        }
    }

    /// A value of `field`, a column of a key over several, that no row has, `absent` being a
    /// number none has; `None` for a type whose every value a row may have.
    fn absent_part(field: &Field, absent: &str) -> Option<String> {
        match field.ty {
            FieldType::Scalar(Scalar::Int | Scalar::String | Scalar::Money | Scalar::Decimal)
            | FieldType::Id(_) => Some(absent.to_string()),
            _ => None,
        }
    }

    /// The text of an id no row of entity `e` has, `absent` being a number none has.
    fn absent_key(&self, e: EntId, absent: &str) -> String {
        let port = self.port_entity(&self.ts.entity(e).id);
        match port.map(|p| &p.key) {
            Some(key) if key.column().is_none() => key
                .parts
                .iter()
                .map(|f| {
                    Self::absent_part(f, absent)
                        .unwrap_or_else(|| default_value(self.domain, &f.ty))
                })
                .collect::<Vec<_>>()
                .join(","),
            _ => absent.to_string(),
        }
    }

    /// The text of the id of entity `e`'s row at `slot` ([`row_id`]).
    fn id(&self, e: EntId, slot: usize) -> String {
        match self.rename.get(e.index()) {
            None => (self.bands[e.index()] + slot).to_string(),
            Some(names) => names
                .get(slot)
                .copied()
                .flatten()
                .map_or_else(|| format!("?{slot}"), |n| n.to_string()),
        }
    }

    fn entity(&self, id: &str) -> Option<EntId> {
        self.ts.entity_ids().find(|e| self.ts.entity(*e).id == id)
    }

    /// The one function of `action` that makes the move from `pre` to `post`.
    fn function(
        &self,
        action: &str,
        params: &[u8],
        pre: &StateSlice,
        post: &StateSlice,
    ) -> Option<&FnDecl> {
        let ts = self.ts;
        let act = ts.actions().iter().find(|a| a.name == action)?;
        let first = self.domain.fns.iter().find(|f| f.action == action)?;
        let slots = |f: &FnDecl| -> Vec<(String, usize)> {
            f.rows
                .iter()
                .map(|r| {
                    let p = r.param.expect("a function row binds a param");
                    (
                        ts.entity(act.params[p].entity).id.clone(),
                        usize::from(params[p]),
                    )
                })
                .collect()
        };
        let before = Rows::new(ts, self.model, pre, slots(first), Vec::new());
        let mut fns = matching(&self.domain.fns, action, &before);
        // Arms of a second lifecycle column: the one whose target the move left there.
        if fns.len() > 1 {
            fns.retain(|f| {
                f.chosen.iter().all(|c| {
                    let Some(column) = &c.column else {
                        return true;
                    };
                    let Some(p) = f.rows[c.row].param else {
                        return true;
                    };
                    let e = act.params[p].entity;
                    column_var(ts, &ts.entity(e).id, column)
                        .and_then(|v| enum_name(ts, v, post.get(ts, v, usize::from(params[p]))))
                        .is_some_and(|n| n == c.value.wire)
                })
            });
        }
        if fns.len() > 1 {
            fns.retain(|f| {
                f.outputs.iter().all(|o| match &o.kind {
                    OutKind::Row {
                        tag: Some((column, value)),
                        ..
                    } => {
                        let e = act.params[o.param].entity;
                        let slot = usize::from(params[o.param]);
                        column_var(ts, &ts.entity(e).id, column)
                            .and_then(|v| enum_name(ts, v, post.get(ts, v, slot)))
                            .is_some_and(|n| n == value.wire)
                    }
                    _ => true,
                })
            });
        }
        match fns.as_slice() {
            [f] => Some(f),
            _ => None,
        }
    }

    /// The call's arguments, in the port method's order: what makes the function write what
    /// the move wrote.
    fn args(
        &self,
        m: &PortMethod,
        f: &FnDecl,
        params: &[u8],
        pre: &StateSlice,
        post: &StateSlice,
    ) -> Vec<String> {
        let ts = self.ts;
        let act = ts
            .actions()
            .iter()
            .find(|a| a.name == f.action)
            .expect("the function's action");
        let mut args = Vec::new();
        for r in &f.rows {
            let p = r.param.expect("a function row binds a param");
            args.push(self.key(act.params[p].entity, usize::from(params[p]), pre));
        }
        for mk in &f.marks_in {
            args.push(self.key(
                act.params[mk.param].entity,
                usize::from(params[mk.param]),
                pre,
            ));
        }
        if let Some(ev) = &f.event_in {
            args.extend(self.event_ids(&ev.ty, act, params, &|e, s| self.key(e, s, pre)));
        }
        for input in &m.inputs {
            let value = f
                .inputs
                .iter()
                .position(|i| i.name == input.name)
                .and_then(|i| self.input_value(f, i, act, params, post));
            args.push(value.unwrap_or_else(|| default_input(self.domain, input)));
        }
        for choice in &m.choices {
            let chosen = f
                .chosen
                .iter()
                .find(|c| f.choice_name(c) == choice.name)
                .map(|c| c.value.wire.clone());
            args.push(chosen.unwrap_or_else(|| first_value(self.domain, &choice.ty)));
        }
        args
    }

    /// The ids of an event value, by `key`: each field names the action's row of its entity.
    fn event_ids(
        &self,
        ty: &str,
        act: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        key: &dyn Fn(EntId, usize) -> String,
    ) -> Vec<String> {
        let event = self
            .domain
            .events
            .iter()
            .find(|e| e.name == ty)
            .expect("an event argument has an event type");
        event
            .fields
            .iter()
            .map(|field| {
                act.params
                    .iter()
                    .position(|p| self.ts.entity(p.entity).id == field.entity)
                    .map_or_else(
                        || row_id(self.domain, &field.entity, 0),
                        |p| key(act.params[p].entity, usize::from(params[p])),
                    )
            })
            .collect()
    }

    /// The current time a call in `state` passes for an input of type `ty`.
    fn clock_text(&self, ty: &InputType, state: &StateSlice) -> Option<String> {
        let InputType::Value(ty) = ty else {
            return None;
        };
        Some(mark_text(ty, eval::now(self.ts, state)?))
    }

    /// The value of input `i`: the current time, the id of the row it creates, or what the move left in the
    /// column it writes.
    fn input_value(
        &self,
        f: &FnDecl,
        i: usize,
        act: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        post: &StateSlice,
    ) -> Option<String> {
        let input = &f.inputs[i];
        if f.clock() == Some(i) {
            return self.clock_text(&input.ty, post);
        }
        for o in &f.outputs {
            let OutKind::Row { fields, .. } = &o.kind else {
                continue;
            };
            let e = act.params[o.param].entity;
            let slot = usize::from(params[o.param]);
            let port = self.port_entity(&self.ts.entity(e).id)?;
            for (target, assigned) in fields {
                if !matches!(assigned, super::ir::Assigned::Input { input: k, .. } if *k == i) {
                    continue;
                }
                if port.key.has(&target.wire) {
                    return Some(match port.key.column() {
                        Some(_) => self.id(e, slot),
                        None => self.key_part(e, slot, target, post),
                    });
                }
                return Some(self.concrete(e, slot, target, input.nullable, post));
            }
        }
        None
    }

    /// Whether, in `state`, a row the function `function` of `action` writes (at `params`) is
    /// no longer what the function read: gone, in another state, or created by someone else.
    fn breaks(&self, action: &str, function: &str, params: &[u8], state: &StateSlice) -> bool {
        let ts = self.ts;
        let (Some(act), Some(f)) = (
            ts.actions().iter().find(|a| a.name == action),
            self.domain.fns.iter().find(|f| f.name == function),
        ) else {
            return false;
        };
        act.params.iter().enumerate().any(|(p, param)| {
            let slot = usize::from(params[p]);
            let present = state.is_present(ts, param.entity, slot);
            match param.role {
                ParamRole::New => present,
                ParamRole::Existing => {
                    if !present {
                        return true;
                    }
                    let Some((tag, value)) = f
                        .rows
                        .iter()
                        .find(|r| r.param == Some(p))
                        .and_then(|r| r.state.as_ref())
                    else {
                        return false;
                    };
                    column_var(ts, &ts.entity(param.entity).id, tag)
                        .and_then(|v| enum_name(ts, v, state.get(ts, v, slot)))
                        .is_some_and(|now| now != *value)
                }
                _ => false,
            }
        })
    }

    fn port_entity(&self, entity: &str) -> Option<&PortEntity> {
        self.domain
            .port
            .as_ref()?
            .entities
            .iter()
            .find(|p| p.entity == entity)
    }

    /// A concrete value of `field` of row `slot` that abstracts to what the state holds;
    /// a default when the system does not track it.
    fn concrete(
        &self,
        e: EntId,
        slot: usize,
        field: &Field,
        nullable: bool,
        state: &StateSlice,
    ) -> String {
        let ts = self.ts;
        let entity = &ts.entity(e).id;
        if let Some(var) = column_var(ts, entity, &field.wire) {
            let v = state.get(ts, var, slot);
            return match &ts.var(var).domain {
                Domain::NullableEnum(_) | Domain::NullableBool if v == Value::NULL => {
                    "~".to_string()
                }
                d @ (Domain::Enum(_) | Domain::NullableEnum(_)) => {
                    d.name(v).expect("a declared value").to_string()
                }
                d @ (Domain::Bool | Domain::NullableBool) => {
                    d.truth(v).expect("a truth value").to_string()
                }
                Domain::NullableInt if v == Value::NULL => "~".to_string(),
                d @ (Domain::Int | Domain::NullableInt) if is_time(&field.ty) => {
                    mark_text(&field.ty, d.number(v).expect("a number"))
                }
                Domain::Int => v.0.to_string(),
                Domain::NullableInt => (v.0 - 1).to_string(),
                Domain::Nullable if v == Value::NULL => "~".to_string(),
                _ => default_value(self.domain, &field.ty),
            };
        }
        if let Some(var) = owner_var(self.model, ts, e, &field.wire) {
            let VarKind::Owner { parent, .. } = ts.var(var).kind else {
                unreachable!("an owner var")
            };
            return match ts.var(var).domain.slot(state.get(ts, var, slot)) {
                Some(p) => self.id(parent, usize::from(p)),
                None => "~".to_string(),
            };
        }
        if nullable {
            "~".to_string()
        } else {
            default_value(self.domain, &field.ty)
        }
    }

    /// The rows of a state, every column of each row type in order. A value the model does
    /// not track varies with `fuzz` (H1): trace `fuzz` seeds other values than trace 0, so a
    /// service that reads one answers differently somewhere.
    fn seed(&self, port: &PortDecl, state: &StateSlice, fuzz: usize) -> Vec<String> {
        let mut lines = Vec::new();
        for p in &port.entities {
            let Some(e) = self.entity(&p.entity) else {
                continue;
            };
            let sum = self.domain.sums.iter().find(|s| s.entity == p.entity);
            for slot in 0..self.ts.slots(e) {
                if !state.is_present(self.ts, e, slot) {
                    continue;
                }
                // The state's type: a column it keeps present needs a value.
                let variant = sum.and_then(|s| {
                    let var = column_var(self.ts, &p.entity, &s.tag.wire)?;
                    let name = enum_name(self.ts, var, state.get(self.ts, var, slot))?;
                    s.variants.iter().find(|v| v.value.wire == name)
                });
                let mut line = p.entity.clone();
                for field in &p.columns {
                    let required = variant.is_some_and(|v| {
                        v.fields.iter().any(|f| f.wire == field.wire && !f.nullable)
                    });
                    let value = if p.key.has(&field.wire) {
                        match p.key.column() {
                            Some(_) => self.id(e, slot),
                            None => self.key_part(e, slot, field, state),
                        }
                    } else {
                        let v = self.concrete(e, slot, field, field.nullable && !required, state);
                        let v = if v == "~" && required {
                            default_value(self.domain, &field.ty)
                        } else {
                            v
                        };
                        // Null stays null where the system tracks whether it is.
                        let (value_tracked, null_tracked) = self
                            .tracked
                            .get(&(p.entity.clone(), field.wire.clone()))
                            .copied()
                            .unwrap_or((false, false));
                        if fuzz == 0 || value_tracked {
                            v
                        } else if v != "~" || (fuzz % 2 == 1 && !null_tracked) {
                            fuzzed(self.domain, &field.ty, fuzz)
                        } else {
                            v
                        }
                    };
                    line.push(' ');
                    line.push_str(&value);
                }
                lines.push(line);
            }
        }
        lines
    }

    /// The state as the harness abstracts a store: one line per present row with its tracked
    /// columns, per run mark, and per remembered raise, sorted.
    fn abstract_state(&self, port: &PortDecl, state: &StateSlice) -> Vec<String> {
        let ts = self.ts;
        let mut lines = Vec::new();
        for p in &port.entities {
            let Some(e) = self.entity(&p.entity) else {
                continue;
            };
            for slot in 0..ts.slots(e) {
                if !state.is_present(ts, e, slot) {
                    continue;
                }
                let mut line = format!("{} {}", p.entity, self.key(e, slot, state));
                for (field, how) in &p.tracked {
                    let value = match how {
                        Track::Presence => {
                            let var = column_var(ts, &p.entity, &field.wire)
                                .expect("a presence column has a var");
                            if state.get(ts, var, slot) == Value::NULL {
                                "~".to_string()
                            } else {
                                "+".to_string()
                            }
                        }
                        Track::Exact => self.concrete(e, slot, field, true, state),
                    };
                    line.push_str(&format!(" {}={value}", field.wire));
                }
                lines.push(line);
            }
        }
        for r in &port.runs {
            let Some(e) = self.entity(&r.entity) else {
                continue;
            };
            let Some(var) = ts.var_ids().find(|v| {
                matches!(&ts.var(*v).kind, VarKind::Run { entity, usecase }
                    if *entity == e && *usecase == r.usecase)
            }) else {
                continue;
            };
            for slot in 0..ts.slots(e) {
                let v = state.get(ts, var, slot);
                if v.0 > 0 {
                    lines.push(format!(
                        "mark {} {} {} {}",
                        r.usecase,
                        r.entity,
                        self.key(e, slot, state),
                        v.0
                    ));
                }
            }
        }
        for ev in &port.events {
            for (field, tracked) in &ev.ids {
                if !tracked {
                    continue;
                }
                let (Some(e), Some(var)) = (
                    self.entity(&field.entity),
                    raised_var(ts, &field.entity, &ev.ty),
                ) else {
                    continue;
                };
                for slot in 0..ts.slots(e) {
                    if state.get(ts, var, slot) == Value::TRUE {
                        lines.push(format!(
                            "raised {} {} {}",
                            ev.ty,
                            field.entity,
                            self.key(e, slot, state)
                        ));
                    }
                }
            }
        }
        lines.sort();
        lines.dedup();
        lines
    }

    /// The calls the model refuses in `state`: each binding of a method's params to rows (a
    /// created row on the lowest free slot, as BFS binds it, and never when there is none) that
    /// no move runs (`moves`), with the kind the functions refuse it with, or `-` when they
    /// would run it (the model refuses it for a mark, a raise, or a rule the service keeps
    /// outside them). A method whose bindings pass `BINDINGS` is counted in `untried`.
    /// Whether a `Room` guard of `action` fails on the rows `params` binds in `state`, on a
    /// column whose ceiling `[code.ceilings]` raises past the checked top.
    fn past_raised_ceiling(
        &self,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        state: &StateSlice,
    ) -> bool {
        use rdra_ish_core::lifecycle::{At, CmpOp, GuardWhy, Pred, Term};
        let ts = self.ts;
        let raised: Vec<String> = (self.domain.ceilings().into_iter())
            .filter(|c| c.value() > c.top)
            .map(|c| c.key())
            .collect();
        if raised.is_empty() {
            return false;
        }
        (action.guards.iter())
            .filter(|g| g.why == GuardWhy::Room)
            .any(|g| match &g.pred {
                Pred::Cmp(
                    Term::Slot {
                        var,
                        at: At::Param(p),
                    },
                    CmpOp::Le,
                    Term::Int(top),
                ) => {
                    let VarKind::Column { entity, column, .. } = &ts.var(*var).kind else {
                        return false;
                    };
                    let key = format!("{}.{column}", ts.entity(*entity).id);
                    let slot = usize::from(params[usize::from(*p)]);
                    raised.contains(&key)
                        && (ts.var(*var).domain.number(state.get(ts, *var, slot)))
                            .is_some_and(|n| n > *top)
                }
                _ => false,
            })
    }

    fn refusals(
        &self,
        port: &PortDecl,
        state: &StateSlice,
        moves: impl Fn(usize, &[u8]) -> bool,
        untried: &mut Untried,
    ) -> Vec<Refused> {
        let ts = self.ts;
        let mut out = Vec::new();
        for m in &port.methods {
            let Some((act, action)) = ts
                .actions()
                .iter()
                .enumerate()
                .find(|(_, a)| a.name == m.action)
            else {
                continue;
            };
            let fns: Vec<&FnDecl> = self
                .domain
                .fns
                .iter()
                .filter(|f| f.action == m.action)
                .collect();
            let Some(first) = fns.first() else {
                continue;
            };
            // The slots each param may bind before any guard reads them.
            let mut bindings: Vec<Vec<u8>> = vec![Vec::new()];
            for p in &action.params {
                let present = (0..ts.slots(p.entity))
                    .filter(|s| state.is_present(ts, p.entity, *s))
                    .map(slot8);
                let slots: Vec<u8> = match p.role {
                    ParamRole::New => (0..ts.slots(p.entity))
                        .find(|s| !state.is_present(ts, p.entity, *s))
                        // A deleted row's slot is not taken again, so the model has no move here.
                        // An id over several columns names a fact (this student, this course)
                        // that may hold again, so that a service takes it is no fault.
                        .filter(|s| {
                            self.port_entity(&ts.entity(p.entity).id)
                                .is_none_or(|x| x.key.column().is_some())
                                || state.get(ts, ts.entity(p.entity).exists, *s) == Value::ABSENT
                        })
                        .map(slot8)
                        .into_iter()
                        .collect(),
                    ParamRole::Existing
                    | ParamRole::Parent { .. }
                    | ParamRole::Earlier { .. }
                    | ParamRole::Triggered => present.collect(),
                };
                bindings = bindings
                    .into_iter()
                    .flat_map(|b| {
                        slots.iter().map(move |s| {
                            let mut b = b.clone();
                            b.push(*s);
                            b
                        })
                    })
                    .collect();
            }
            if bindings.len() > BINDINGS {
                untried.capped += bindings.iter().filter(|b| !moves(act, b)).count();
                continue;
            }
            for params in bindings {
                if moves(act, &params) {
                    continue;
                }
                // Past the top the model was checked at, a raised ceiling runs the addition:
                // the model's refusal is no refusal of the code.
                if self.past_raised_ceiling(action, &params, state) {
                    untried.past_ceiling += 1;
                    continue;
                }
                // A refusal the functions do not give (a mark, a raise, a rule the service keeps
                // outside them) is tried too, with no kind to expect.
                let (kind, conditions) = self
                    .refusal_kind(m, &fns, action, &params, state, &|name| {
                        self.refused_choice(m, first, name)
                    })
                    .unwrap_or(("-", Vec::new()));
                out.push(Refused {
                    kind,
                    conditions,
                    action: m.action.clone(),
                    args: self.refused_args(
                        m,
                        first,
                        action,
                        &params,
                        &|e, slot| self.key(e, slot, state),
                        Some(state),
                    ),
                });
            }
        }
        out
    }

    /// The calls that name a row that does not exist: one per action of `one_row` whose call
    /// names no run mark and no event, with `absent` for the id of its row, refused with
    /// `NotFound`.
    fn absent_refusals(&self, port: &PortDecl, one_row: &[String], absent: &str) -> Vec<Refused> {
        let ts = self.ts;
        let mut out = Vec::new();
        for m in port.methods.iter().filter(|m| one_row.contains(&m.action)) {
            let Some(action) = ts.actions().iter().find(|a| a.name == m.action) else {
                continue;
            };
            // A call that also names a run mark or an event is left out: the rows load before
            // the mark and the raise are checked, and generated `--pbt` cases try such a call.
            let Some(first) =
                self.domain.fns.iter().find(|f| {
                    f.action == m.action && f.marks_in.is_empty() && f.event_in.is_none()
                })
            else {
                continue;
            };
            let args = self.refused_args(
                m,
                first,
                action,
                &[0],
                &|e, _| self.absent_key(e, absent),
                None,
            );
            out.push(Refused {
                kind: "NotFound",
                conditions: Vec::new(),
                action: m.action.clone(),
                args,
            });
        }
        out
    }

    /// The calls that name a row of `state` by all but one column of its key over several, one
    /// per action still in `actions` and per such column, refused with `NotFound`. An action
    /// tried here leaves `actions`, and so does one that has none to try in any state.
    fn near_misses(
        &self,
        port: &PortDecl,
        actions: &mut Vec<String>,
        state: &StateSlice,
        absent: &str,
    ) -> Vec<Refused> {
        let mut out = Vec::new();
        actions.retain(|name| {
            let action = self.ts.actions().iter().find(|a| a.name == *name);
            let method = port.methods.iter().find(|m| m.action == *name);
            let first = self
                .domain
                .fns
                .iter()
                .find(|f| f.action == *name && f.marks_in.is_empty() && f.event_in.is_none());
            let (Some(action), Some(method), Some(first)) = (action, method, first) else {
                return false;
            };
            let e = action.params[0].entity;
            let key = match self.port_entity(&self.ts.entity(e).id) {
                Some(p) if p.key.column().is_none() => &p.key,
                _ => return false,
            };
            let Some(slot) = (0..self.ts.slots(e)).find(|s| state.is_present(self.ts, e, *s))
            else {
                return true;
            };
            for (missed, field) in key.parts.iter().enumerate() {
                let Some(other) = Self::absent_part(field, absent) else {
                    continue;
                };
                let id = key
                    .parts
                    .iter()
                    .enumerate()
                    .map(|(i, f)| {
                        if i == missed {
                            other.clone()
                        } else {
                            self.key_part(e, slot, f, state)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                out.push(Refused {
                    kind: "NotFound",
                    conditions: Vec::new(),
                    action: name.clone(),
                    args: self.refused_args(
                        method,
                        first,
                        action,
                        &[slot8(slot)],
                        &|_, _| id.clone(),
                        Some(state),
                    ),
                });
            }
            false
        });
        out
    }

    /// The arguments of a refused call of `m` at `params`, laid out as `first` takes them:
    /// the rows' ids (`key`), the event's, the id of the row it creates, and the first value of
    /// every other input and choice.
    fn refused_args(
        &self,
        m: &PortMethod,
        first: &FnDecl,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        key: &dyn Fn(EntId, usize) -> String,
        state: Option<&StateSlice>,
    ) -> Vec<String> {
        let mut args = Vec::new();
        for r in &first.rows {
            let p = r.param.expect("a function row binds a param");
            args.push(key(action.params[p].entity, usize::from(params[p])));
        }
        for mk in &first.marks_in {
            args.push(key(
                action.params[mk.param].entity,
                usize::from(params[mk.param]),
            ));
        }
        if let Some(ev) = &first.event_in {
            args.extend(self.event_ids(&ev.ty, action, params, key));
        }
        for input in &m.inputs {
            if let Some(now) = (state.filter(|_| input.clock)).and_then(|s| eval::now(self.ts, s)) {
                args.push(mark_text(&input.ty, now));
                continue;
            }
            let created = first
                .inputs
                .iter()
                .position(|i| i.name == input.name)
                .and_then(|i| self.created_by(first, i, action, params));
            args.push(created.unwrap_or_else(|| default_input(self.domain, input)));
        }
        for choice in &m.choices {
            args.push(self.refused_choice(m, first, &choice.name));
        }
        args
    }

    /// The value a refused call of `m` names for its choice `name`: the target an arm of
    /// `first` takes, so that the call names a target the use case has.
    fn refused_choice(&self, m: &PortMethod, first: &FnDecl, name: &str) -> String {
        first
            .chosen
            .iter()
            .find(|c| first.choice_name(c) == name)
            .map(|c| c.value.wire.clone())
            .or_else(|| {
                m.choices
                    .iter()
                    .find(|x| x.name == name)
                    .map(|x| first_value(self.domain, &x.ty))
            })
            .unwrap_or_default()
    }

    /// The id of the row `f` creates from its input `i`, at `params`; `None` when the input
    /// is not a created row's id.
    fn created_by(
        &self,
        f: &FnDecl,
        i: usize,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
    ) -> Option<String> {
        f.outputs.iter().find_map(|o| {
            let OutKind::Row { fields, .. } = &o.kind else {
                return None;
            };
            let port = self.port_entity(&self.ts.entity(action.params[o.param].entity).id)?;
            fields
                .iter()
                .any(|(target, assigned)| {
                    port.key.has(&target.wire)
                        && (port.key.column().is_some()
                            || matches!(target.ty, FieldType::Scalar(Scalar::Int | Scalar::String)))
                        && matches!(assigned, super::ir::Assigned::Input { input: k, .. } if *k == i)
                })
                .then(|| self.id(action.params[o.param].entity, usize::from(params[o.param])))
        })
    }

    /// The kind the functions refuse `m` at `params` with, checked in the order the
    /// dispatcher and the function check: no function from the rows' states (`NotEnabled`),
    /// a failed argument check (`InvalidArgument`), a condition that does not hold
    /// (`Rejected`, with the ids of the conditions that do not). `None` when the function the
    /// call picks runs it, or the functions it may pick disagree. `choice` is the target the
    /// call names for each choice of `m`, by name.
    fn refusal_kind(
        &self,
        m: &PortMethod,
        fns: &[&FnDecl],
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        state: &StateSlice,
        choice: &dyn Fn(&str) -> String,
    ) -> Option<(&'static str, Vec<String>)> {
        let ts = self.ts;
        let rows_of = |f: &FnDecl| -> Vec<(String, usize)> {
            f.rows
                .iter()
                .map(|r| {
                    let p = r.param.expect("a function row binds a param");
                    (
                        ts.entity(action.params[p].entity).id.clone(),
                        usize::from(params[p]),
                    )
                })
                .collect()
        };
        let rows = Rows::new(ts, self.model, state, rows_of(fns[0]), Vec::new());
        let from_states: Vec<&FnDecl> = fns
            .iter()
            .copied()
            .filter(|f| !matching(std::slice::from_ref(*f), &m.action, &rows).is_empty())
            .collect();
        if from_states.is_empty() {
            return Some(("NotEnabled", Vec::new()));
        }
        // The functions of the targets the call names.
        let picked = from_states.into_iter().filter(|f| {
            f.chosen
                .iter()
                .all(|c| choice(&f.choice_name(c)) == c.value.wire)
        });
        let kinds: BTreeSet<Option<(&'static str, Vec<String>)>> = picked
            .map(|f| {
                let rows = Rows::new(
                    ts,
                    self.model,
                    state,
                    rows_of(f),
                    f.elems.iter().map(|x| x.entity.clone()).collect(),
                );
                if !self.links_hold(f, action, params, state) || !rows.checks_pass(f) {
                    Some(("InvalidArgument", Vec::new()))
                } else if !rows.allows(f) {
                    let failed = f
                        .conditions
                        .iter()
                        .filter(|c| rows.eval(&c.expr) == Some(false))
                        .map(|c| c.id.clone())
                        .collect();
                    Some(("Rejected", failed))
                } else {
                    None
                }
            })
            .collect();
        let mut kinds = kinds.into_iter();
        match (kinds.next(), kinds.next()) {
            (Some(kind), None) => kind,
            _ => None,
        }
    }

    /// Whether every `Link` check of `f` holds at `params`: the child row's key names the
    /// parent row.
    fn links_hold(
        &self,
        f: &FnDecl,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        state: &StateSlice,
    ) -> bool {
        let ts = self.ts;
        f.checks.iter().all(|c| {
            let ArgCheck::Link {
                child,
                child_field,
                parent,
                ..
            } = c
            else {
                return true;
            };
            let (Some(cp), Some(pp)) = (f.row(*child).param, f.row(*parent).param) else {
                return true;
            };
            let e = action.params[cp].entity;
            let Some(var) = owner_var(self.model, ts, e, &child_field.wire) else {
                return true;
            };
            ts.var(var)
                .domain
                .slot(state.get(ts, var, usize::from(params[cp])))
                == Some(params[pp])
        })
    }
}

/// The most traces seeded at a reached state.
const SEEDED: usize = 16;

/// The most bindings of one method a state's refusals try.
const BINDINGS: usize = 64;

/// A call the model refuses, and the kind of refusal the functions give.
#[derive(Clone)]
struct Refused {
    kind: &'static str,
    /// For `Rejected`: the conditions that do not hold.
    conditions: Vec<String>,
    action: String,
    args: Vec<String>,
}

/// The refusals of the model the traces do not try, by why.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Untried {
    /// A method with more bindings in a state than the traces try.
    pub capped: usize,
    /// A call the model refuses only past the top of its Int range, on a column whose ceiling
    /// `[code.ceilings]` raises: the code runs it, so it is no refusal to try, and `total`
    /// leaves it out.
    pub past_ceiling: usize,
}

impl Untried {
    /// Every untried refusal of the code.
    pub fn total(&self) -> usize {
        self.capped
    }
}

fn default_input(domain: &DomainModel, input: &PortInput) -> String {
    if let Some(mark) = input.marks.first() {
        return mark_text(&input.ty, *mark);
    }
    if input.nullable {
        "~".to_string()
    } else {
        default_value(domain, &input.ty)
    }
}

/// The `k`-th value of a type the model leaves open: for `k > 0` another than
/// [`default_value`]'s, where the type has another.
/// A slot of an entity as a `u8`: an entity has at most 255 slots (`Bounds::instances` is a
/// `NonZeroU8`).
/// Whether a column of type `ty` holds a mark of the model's clock.
fn is_time(ty: &FieldType) -> bool {
    matches!(ty, FieldType::Scalar(Scalar::Date | Scalar::DateTime))
}

/// The date that stands for mark `n` of the model's clock in the traces: day `n` after
/// 2026-01-01, so that the dates are in the order of the marks.
pub(super) fn mark_text(ty: &FieldType, n: i64) -> String {
    let (mut month, mut day) = (1, n + 1);
    for days in [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30] {
        if day <= days {
            break;
        }
        day -= days;
        month += 1;
    }
    let date = format!("2026-{month:02}-{day:02}");
    match ty {
        FieldType::Scalar(Scalar::DateTime) => format!("{date}T00:00:00Z"),
        _ => date,
    }
}

fn slot8(s: usize) -> u8 {
    u8::try_from(s).expect("an entity has at most 255 slots")
}

pub(super) fn fuzzed(domain: &DomainModel, ty: &FieldType, k: usize) -> String {
    let day = 1 + k % 28;
    match ty {
        FieldType::Scalar(Scalar::Int | Scalar::Money | Scalar::Decimal) => k.to_string(),
        FieldType::Scalar(Scalar::Bool) => (k % 2 == 1).to_string(),
        FieldType::Scalar(Scalar::String) => format!("s{k}"),
        FieldType::Scalar(Scalar::Date) => format!("2026-01-{day:02}"),
        FieldType::Scalar(Scalar::DateTime) => format!("2026-01-{day:02}T00:00:00Z"),
        FieldType::Enum(name) => domain
            .enums
            .iter()
            .find(|e| e.name == *name)
            .filter(|e| !e.values.is_empty())
            .map(|e| e.values[k % e.values.len()].wire.clone())
            .unwrap_or_default(),
        FieldType::Id(ty) => first_id(domain, ty),
    }
}

/// A value of a type the model leaves open, as the traces spell it.
fn default_value(domain: &DomainModel, ty: &FieldType) -> String {
    match ty {
        FieldType::Scalar(Scalar::Int) => "0".to_string(),
        FieldType::Scalar(Scalar::Bool) => "false".to_string(),
        FieldType::Scalar(Scalar::String) => "s".to_string(),
        FieldType::Scalar(Scalar::Money | Scalar::Decimal) => "0".to_string(),
        FieldType::Scalar(Scalar::Date) => "2026-01-01".to_string(),
        FieldType::Scalar(Scalar::DateTime) => "2026-01-01T00:00:00Z".to_string(),
        FieldType::Enum(name) => first_value(domain, name),
        FieldType::Id(ty) => first_id(domain, ty),
    }
}

fn first_value(domain: &DomainModel, enum_ty: &str) -> String {
    domain
        .enums
        .iter()
        .find(|e| e.name == enum_ty)
        .and_then(|e| e.values.first())
        .map(|v| v.wire.clone())
        .unwrap_or_default()
}
