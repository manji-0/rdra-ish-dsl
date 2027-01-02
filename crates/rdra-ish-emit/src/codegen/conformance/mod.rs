//! The conformance harness (docs/design/algebraic-codegen.md, "The conformance harness"): the
//! port a finished service implements, and the traces the generated harness drives it along.
//!
//! [`port`] decides the port once, in the IR, so the Rust and Go harnesses agree. [`traces`]
//! explores, for each printed use case, the cone of the transition system `check` and `verify`
//! explore that the use case reads and writes, at `Bounds::STATES`, and writes walks of the
//! whole system from its initial states that run every pattern of a printed use case, with the
//! state the model reaches after each call and the calls it refuses on the way
//! (docs/design/conformance-patterns.md). The harness
//! abstracts the service's store to the same text and compares; it never asks the generated
//! core what to expect.

mod coverage;
pub mod eval;
mod mutants;
pub mod replay;

pub use mutants::{mutants, Mutant, MutantKind, Mutants};

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use rdra_ish_core::lifecycle::{
    ActId, ActionOrigin, Bounds, CallCone, CallCones, CallRules, Domain, EntId, Param, ParamRole,
    State, StateDiag, StateSlice, TransitionSystem, Value, VarId, VarKind, WalkFault, WalkStep,
};
use rdra_ish_core::model::{
    DerivedExpr, EffectValue, EntityKey, NodeRef, RelKind, UseCaseKey, ValueRange,
};
use rdra_ish_core::SemanticModel;
use rdra_ish_syntax::ast::ArithOp;

use super::actions::{date_marks, reads_a_mark};
use super::dates::moved;
use super::ir::{
    AddedRow, Addend, Amount, Arg, ArgCheck, Assigned, CallerDecl, CapabilityDecl, Ceiling,
    CondGuard, ContractDecl, DomainModel, EntryDecl, Expr, Field, FieldType, FnDecl, FnInput,
    InputType, Limit, Lit, Move, OutKind, PortArg, PortDecl, PortEntity, PortEvent, PortInput,
    PortMethod, PortRun, RowIds, Scalar, Spelling, Track, VariantDecl,
};
use super::limit::LARGEST_INT;
use super::service::computed;
use super::snake;
use super::{type_ident, CodegenError, Names};
use eval::{column_var, enum_name, matching, Given, Rows};

/// The format line every traces file starts with; the harness refuses another.
pub const TRACES_FORMAT: &str = "# rdra-ish conformance traces 5";

/// The environment variable a probe's conformance test reads its traces from when it is set
/// and not empty, in place of the traces file it names: `check --code=run` points it at the
/// mutant traces of its self-check (#439), and clears it for the run itself.
pub const TRACES_ENV: &str = "RDRA_ISH_TRACES";

/// The states each cone of the traces explores at most by default.
pub const DEFAULT_STATES: usize = 1 << 18;

/// The snapshot field `base` of run marks, with a `_` for each entity or event whose own field,
/// which `field` makes of its name, is `base`.
pub(super) fn snapshot_field(
    domain: &DomainModel,
    mut base: String,
    field: fn(&str) -> String,
) -> String {
    let taken = |base: &str| {
        (domain.ids.iter().map(|i| i.entity.as_str()))
            .chain(domain.events.iter().map(|e| e.name.as_str()))
            .any(|name| field(name) == base)
    };
    while taken(&base) {
        base.push('_');
    }
    base
}

/// Each [`Move`] of the rows of `entity`. A use case that creates the row says what it starts with,
/// and moves none.
fn moves(model: &SemanticModel, entity: EntityKey) -> Vec<Move> {
    let creates = |uc: UseCaseKey| {
        (model.relations.iter()).any(|r| {
            r.kind == RelKind::Creates
                && r.from == NodeRef::UseCase(uc)
                && r.to == NodeRef::Entity(entity)
        })
    };
    let to = |column: &str, to: Option<String>| Move {
        column: column.to_string(),
        from: None,
        to,
    };
    let arms = (model.state_transitions.iter())
        .filter(|t| t.entity == entity)
        .map(|t| Move {
            column: t.column.clone(),
            from: Some(t.from.clone()),
            to: Some(t.to.clone()),
        });
    let sets = (model.column_effects.iter())
        .filter(|e| e.entity == entity && !creates(e.origin))
        .map(|e| {
            let value = match e.value.literal() {
                Some(EffectValue::EnumVariant(v)) => Some(v.clone()),
                _ => None,
            };
            to(&e.column, value)
        });
    let chooses = (model.column_choices.iter())
        .filter(|c| c.entity == entity && !creates(c.origin))
        .map(|c| to(&c.column, None));
    arms.chain(sets).chain(chooses).collect()
}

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
        let (ty, columns) = domain.flat_row(entity);
        let (ty, columns) = (ty.clone(), columns.clone());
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
        let key_given_in = (model.column_choices.iter())
            .filter(|x| model.entities[x.entity].id == *entity)
            .filter(|x| model.entities[x.entity].primary_key.contains(&x.column))
            .map(|x| model.use_cases[x.origin].id.clone())
            .collect();
        let of = (model.entities.iter()).find(|(_, e)| e.id == *entity);
        let marker = (of.and_then(|(key, _)| model.delete_marker(key))).map(|c| c.name.clone());
        let moves = of.map_or(Vec::new(), |(key, _)| moves(model, key));
        let first = port.entities.len() * ID_BAND + 1;
        let (ids, part_ids) = match written_id(domain, entity, &key) {
            Ok(Some(n)) => (RowIds::Written(n), vec![RowIds::Written(n)]),
            _ => {
                let own = |f: &&Field| {
                    !model.foreign_keys().any(|(_, fk)| {
                        model.entities[fk.child].id == *entity
                            && fk.columns.iter().any(|(c, _)| *c == f.wire)
                    })
                };
                let parts: Vec<RowIds> = (key.parts.iter())
                    .map(|f| {
                        let limit = Some(f).filter(own).and_then(|f| f.limit.as_ref());
                        RowIds::within(first as i64, domain.scalar(&f.ty), &f.detail, limit)
                    })
                    .collect();
                // An absent id is past the values of every part.
                let ids = parts.iter().copied().max_by_key(|ids| ids.first());
                let ids = ids.unwrap_or(RowIds::From(first as i64, Spelling::NUMBER));
                match (ids, key.column()) {
                    // The time the state holds names the row.
                    (RowIds::From(n, spelling), Some(c))
                        if is_time(domain, &c.ty) && column_var(ts, entity, &c.wire).is_some() =>
                    {
                        (RowIds::Tracked(n, spelling), parts)
                    }
                    _ => (ids, parts),
                }
            }
        };
        port.entities.push(PortEntity {
            entity: entity.clone(),
            field: snake(entity),
            ty,
            key,
            columns,
            tracked,
            key_given_in,
            ids,
            part_ids,
            marker,
            moves,
        });
    }
    let mut counted = BTreeSet::new();
    for v in ts.var_ids() {
        match &ts.var(v).kind {
            VarKind::Run { entity, usecase } => {
                let entity = &ts.entity(*entity).id;
                // The steps the generator leaves out have no marks for a store to keep.
                if !(domain.marks.iter()).any(|m| m.entity == *entity && m.usecase == *usecase) {
                    continue;
                }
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
                    field: snapshot_field(
                        domain,
                        format!("{}_{}_runs", snake(usecase), snake(entity)),
                        snake,
                    ),
                    plural: snapshot_field(domain, format!("{name}s"), type_ident),
                    name,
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
                named_by: r.named_by.clone(),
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
                    named_by: None,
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
                        known.limit = both(known.limit.take(), input.limit.as_ref());
                    }
                    None => inputs.push(PortInput {
                        name: input.name.clone(),
                        ty: ty.clone(),
                        nullable: input.nullable,
                        wrapped: input.wrapped,
                        marks: input.marks.clone(),
                        clock,
                        limit: input.limit.clone(),
                        listed: input.listed.clone(),
                        seen: input.seen.map(|r| f.rows[r].entity.clone()),
                    }),
                }
            }
            for c in &f.chosen {
                let name = f.choice_name(c);
                if !choices.iter().any(|a| a.name == name) {
                    choices.push(Arg {
                        name,
                        ty: c.enum_ty.clone(),
                        named_by: None,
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
        let adds = (ts.actions().iter())
            .find(|a| a.name == action && a.adds_a_row())
            .map(|a| {
                let [child, parent] =
                    [0, 1].map(|p: usize| ts.entity(a.params[p].entity).id.clone());
                let at = (first.rows.iter())
                    .position(|r| r.param == Some(1))
                    .expect("the step takes the parent it adds the row to");
                AddedRow { child, parent, at }
            });
        port.methods.push(PortMethod {
            adds,
            write,
            action: action.to_string(),
            name: type_ident(action),
            usecase: first.usecase.clone(),
            rows,
            marks,
            event: first.event_in.as_ref().map(|e| Arg {
                name: e.name.clone(),
                ty: e.ty.clone(),
                named_by: None,
            }),
            inputs,
            choices,
        });
    }
    port.contracts = contracts(domain, &port.methods, names)?;
    narrow_limits(domain, &mut port);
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
    if port.contracts.is_empty() && !port.harness {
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

/// What the conformance test prints before the first fault of the declared reads.
pub(crate) const READS_REPORT: &str = "rdra-ish conformance: the read check fails, first at: ";

/// What it prints when it found none, with how many it called: `2 of 3`.
pub const READS_OK: &str = "rdra-ish reads: ok, ";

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
        let in_list = (f.each.iter().flat_map(|e| e.lists()))
            .filter(|list| f.row(list.elem).entity == entity)
            .flat_map(|list| &list.writes)
            .find(|(t, _)| key.parts.iter().any(|p| p.wire == t.wire));
        if let Some((part, _)) = in_list {
            return Some((f.usecase.as_str(), part.wire.as_str()));
        }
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

/// The number every use case that creates a row of `entity` writes to its one-column `key`, as in
/// `sets(Open, Ledger.id == 1)`; why the traces cannot name the rows when they do not all write
/// the same one.
fn written_id(
    domain: &DomainModel,
    entity: &str,
    key: &super::ir::RowKey,
) -> Result<Option<i64>, String> {
    let Some(column) = key.column() else {
        return Ok(None);
    };
    let mut given: BTreeMap<Option<i64>, &str> = BTreeMap::new();
    for f in &domain.fns {
        for o in &f.outputs {
            let OutKind::Row { fields, .. } = &o.kind else {
                continue;
            };
            let id = fields
                .iter()
                .find(|(t, _)| t.wire == column.wire && t.ty == column.ty);
            match id.map(|(_, a)| a) {
                Some(super::ir::Assigned::Lit {
                    lit: super::ir::Lit::Int(n),
                    ..
                }) => given.insert(Some(*n), &f.usecase),
                Some(super::ir::Assigned::Input { .. }) => given.insert(None, &f.usecase),
                _ => None,
            };
        }
    }
    let mut each = given.iter();
    match (each.next(), each.next()) {
        (Some((id, _)), None) => Ok(*id),
        (Some((_, a)), Some((_, b))) => Err(format!(
            "{a} and {b} give {entity}.{} differently: a use case that writes a number to a key needs every other one that creates the entity to write the same number",
            column.wire
        )),
        (None, _) => Ok(None),
    }
}

/// Refuses the harness for a model with an entity whose rows the traces cannot name
/// ([`written_id`]).
pub(super) fn names_every_row(domain: &DomainModel, port: &PortDecl) -> Result<(), CodegenError> {
    for e in &port.entities {
        written_id(domain, &e.entity, &e.key).map_err(CodegenError::Conformance)?;
    }
    Ok(())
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
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Traces {
    pub text: String,
    /// The distinct states the traces pass through.
    pub states: usize,
    /// The patterns of the printed use cases that run, and those the model refuses: a call, the
    /// values it reads and writes as the state before holds them, and what it leaves. The
    /// traces hold every one.
    pub patterns: usize,
    pub refused_patterns: usize,
    /// What the traces leave out: each use case with no function, and a tick no function reads.
    pub left_out: Vec<String>,
    /// The use cases with a move to a date that the code does not make: the marks of the clock
    /// stand for another there.
    pub unfit: Vec<String>,
    /// Whether every cone's BFS ended below the cap.
    pub complete: bool,
    /// The use cases whose cone's BFS stopped at the cap.
    pub capped: Vec<String>,
    pub traces: usize,
    /// The traces that take moves at random, after those that cover the patterns.
    pub varied: usize,
    pub calls: usize,
    pub refusals: usize,
    /// Calls whose write the traces try after another call changed a row it writes.
    pub interleavings: usize,
    /// The cones explored, and the states of the largest.
    pub cones: usize,
    pub explored: usize,
    /// The bound the BFS ran at: rows per entity, and the top of the Int range `0..=int_max`.
    pub instances: u8,
    /// The entities with another count, as ` (Task=2)`, or nothing.
    pub more_rows: String,
    pub int_max: u8,
    /// The top of the range the model was checked at, more than `int_max` where the BFS is
    /// complete only at fewer numbers.
    pub checked_int_max: u8,
    /// The state cap of each cone's BFS.
    pub cap: usize,
    /// The actions whose call takes one existing row, first: the calls an `X` row tries. Each
    /// with an id no row of the traces has.
    pub one_row: Vec<(String, String)>,
    /// The refused calls tried, by the kind of refusal they expect.
    pub kinds: std::collections::BTreeMap<String, usize>,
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guarded {
    /// The condition's id.
    pub condition: String,
    /// The state the call is refused in, as the traces number it.
    pub state: String,
    /// The `X` row, as the traces spell it.
    pub row: String,
}

/// The bounds the traces explore: those of the `check` run, and at least two rows of an entity with a key to
/// itself. With one row its parent is always the row itself, so a service that writes a row's
/// own id as its parent would pass. Two rows also of an entity a call creates several rows of
/// (`creates(..).many()`), and of its other parents, which the rows may
/// have to differ on. And two rows of an entity a call changes every matching row of
/// (`updates(..).each(..)`) and of its parents: a service that changes the first row alone, or
/// those of another parent too, passes with one.
pub fn trace_bounds(model: &SemanticModel, checked: &Bounds) -> Bounds {
    let mut bounds = checked.clone();
    let mut two = |id: &str| {
        let slots = checked.per_entity.get(id).unwrap_or(&checked.instances);
        let slots = Bounds::VERIFY.instances.max(*slots);
        bounds.per_entity.insert(id.to_string(), slots);
    };
    for (_, fk) in model.foreign_keys() {
        if fk.parent == fk.child {
            two(&model.entities[fk.child].id);
        }
        if model.each_updates.iter().any(|(_, c, _)| *c == fk.child) {
            two(&model.entities[fk.child].id);
            two(&model.entities[fk.parent].id);
        }
        for (from, _) in model.many_creates.iter().filter(|(_, c)| *c == fk.child) {
            // The parent the call creates may stay one row: it has the rows of the one call.
            let created = (model.relations.iter()).any(|r| {
                r.kind == RelKind::Creates && r.from == *from && r.to == NodeRef::Entity(fk.parent)
            });
            for entity in [Some(fk.child), (!created).then_some(fk.parent)] {
                let Some(entity) = entity else { continue };
                two(&model.entities[entity].id);
            }
        }
    }
    bounds
}

/// What `lock` guards. No code that can panic leaves it half written.
fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The calls the traces may make: the printed use cases, and a tick where a function reads
/// the clock.
struct Rules<'a, 'c> {
    cx: &'c Cx<'a>,
    covers: BTreeSet<ActId>,
    ticks: BTreeSet<ActId>,
    /// The refusals left out, by call and state, so that each counts once.
    untried: Mutex<Vec<HashSet<UntriedCall>>>,
    /// The actions with a move the generated code does not make ([`Cx::dates_fit`]).
    unfit: Mutex<BTreeSet<String>>,
}

/// A refusal left out: its action, its binding, and the state.
type UntriedCall = (ActId, Box<[u8]>, State);

impl CallRules for Rules<'_, '_> {
    fn takes(&self, act: ActId) -> bool {
        self.covers.contains(&act) || self.ticks.contains(&act)
    }

    fn covers(&self, act: ActId) -> bool {
        self.covers.contains(&act)
    }

    fn makes(&self, act: ActId, params: &[u8], pre: &StateSlice, post: &StateSlice) -> bool {
        if self.cx.takes_a_mark(act, pre) {
            return false;
        }
        let makes = self.cx.dates_fit(act, params, pre, post);
        if !makes {
            let mut out = locked(&self.unfit);
            out.insert(self.cx.ts.actions()[act.index()].name.clone());
        }
        makes
    }

    fn makes_by(&self, act: ActId) -> Vec<VarId> {
        let created = self.cx.creates_again(act);
        created.flat_map(|e| self.cx.run_marks(e)).collect()
    }

    fn also_reads(&self, act: ActId) -> Vec<(VarId, u8)> {
        let ts = self.cx.ts;
        let action = &ts.actions()[act.index()];
        let mut out = BTreeSet::new();
        for f in (self.cx.domain.fns.iter()).filter(|f| f.action == action.name) {
            for row in &f.rows {
                let (Some(p), Some((tag, _))) = (row.param, &row.state) else {
                    continue;
                };
                let entity = &ts.entity(action.params[p].entity).id;
                out.extend(column_var(ts, entity, tag).map(|v| (v, slot8(p))));
            }
        }
        out.into_iter().collect()
    }

    fn refused(
        &self,
        act: ActId,
        state: &StateSlice,
        moves: &dyn Fn(&[u8]) -> bool,
    ) -> Vec<Box<[u8]>> {
        (self.cx).refused_bindings(act, state, moves, &mut |why, params| {
            locked(&self.untried)[why as usize].insert((act, params.into(), state.to_owned()));
        })
    }
}

/// The body of the traces as it is written, and what it counts.
struct Writer<'a, 'c> {
    cx: &'c Cx<'a>,
    port: &'a PortDecl,
    body: String,
    /// The number of each state a line names, in the order the traces reach them, with the lines
    /// that spell it: they name a deleted row a run mark or a raise is on by the key it had,
    /// which the state does not hold.
    ids: HashMap<(State, Vec<String>), usize>,
    states: Vec<Vec<String>>,
    out: Traces,
}

impl Writer<'_, '_> {
    fn id(&mut self, state: &State) -> usize {
        let lines = self.cx.abstract_state(self.port, state);
        let next = self.states.len();
        let id = *(self.ids.entry((state.clone(), lines.clone()))).or_insert(next);
        if id == next {
            self.states.push(lines);
        }
        id
    }

    /// Keeps the key of each row a call from `pre` to `post` deletes ([`Cx::deleted`]).
    fn delete(&self, pre: &StateSlice, post: &StateSlice) {
        let ts = self.cx.ts;
        for e in ts.entity_ids() {
            for slot in 0..ts.slots(e) {
                if pre.is_present(ts, e, slot) && !post.is_present(ts, e, slot) {
                    let key = self.cx.key(e, slot, pre);
                    locked(&self.cx.deleted).insert((e, slot), key);
                }
            }
        }
    }

    /// Starts a trace: a fresh store that holds `state`.
    fn start(&mut self, state: &State) {
        locked(&self.cx.deleted).clear();
        let id = self.id(state);
        self.body.push_str(&format!("T {id}\n"));
        for line in self.cx.seed(self.port, state, self.out.traces) {
            self.body.push_str(&format!("R {line}\n"));
        }
        self.body.push_str("G\n");
        self.out.traces += 1;
    }

    /// The call that makes the move, as `<action> <args>`, and its function's name; `None` for
    /// a tick, which no line spells.
    fn spelled(
        &self,
        act: ActId,
        params: &[u8],
        pre: &StateSlice,
        post: &StateSlice,
    ) -> Result<Option<(String, String)>, CodegenError> {
        let action = &self.cx.ts.actions()[act.index()];
        if !matches!(action.origin, ActionOrigin::UseCase { .. }) {
            return Ok(None);
        }
        let method = (self.port.methods.iter().find(|m| m.action == action.name))
            .expect("the walk takes the port's actions");
        // The port runs the action, so one of its functions makes the move: a move the traces
        // cannot give a function would leave a use case the code has untested.
        let f = (self.cx.function(&action.name, params, pre, post)).ok_or_else(|| {
            CodegenError::Conformance(format!(
                "no one function makes some moves of {}: the traces would leave them out (a bug in rdra-ish)",
                action.name
            ))
        })?;
        let args = self.cx.args(method, f, params, pre, post);
        Ok(Some((
            format!("{}{}", action.name, joined(&args)),
            f.name.clone(),
        )))
    }

    /// A call that makes the move from `pre` to `post`; nothing for a tick.
    fn call(
        &mut self,
        act: ActId,
        params: &[u8],
        pre: &State,
        post: &State,
    ) -> Result<(), CodegenError> {
        let spelled = self.spelled(act, params, pre, post)?;
        self.delete(pre, post);
        if let Some((_, name)) = &spelled {
            let mut fns = self.cx.domain.fns.iter();
            let f = fns.find(|f| f.name == *name);
            let action = &self.cx.ts.actions()[act.index()];
            self.cx
                .advance(f.expect("the function spelled"), action, params, pre);
        }
        if let Some((call, _)) = spelled {
            let id = self.id(post);
            self.out.calls += 1;
            self.body.push_str(&format!("C {id} {call}\n"));
        }
        Ok(())
    }

    /// Whether a call of `act` at `params` names a row by a key that a deleted row had, while a run
    /// mark or a raise is on that one still. For the model they are the deleted row's, and a store
    /// that knows a row by its key takes them for the new one's: no service can refuse the call.
    fn names_two(&self, act: ActId, params: &[u8], state: &State) -> bool {
        let ts = self.cx.ts;
        let marked = |e: EntId, slot: usize| {
            ts.var_ids().any(|v| {
                let of = matches!(&ts.var(v).kind, VarKind::Run { entity, .. } | VarKind::Raised { entity, .. } if *entity == e);
                of && state.get(ts, v, slot).0 > 0
            })
        };
        let deleted = locked(&self.cx.deleted).clone();
        let mut bound = ts.actions()[act.index()].params.iter().zip(params);
        bound.any(|(p, slot)| {
            let (e, slot) = (p.entity, usize::from(*slot));
            state.is_present(ts, e, slot)
                && deleted.iter().any(|((of, was), key)| {
                    *of == e
                        && !state.is_present(ts, e, *was)
                        && marked(e, *was)
                        && self.cx.key(e, slot, state) == *key
                })
        })
    }

    fn refuse(&mut self, refused: Refused, state: &State) {
        self.out.refusals += 1;
        *self.out.kinds.entry(refused.kind.to_string()).or_default() += 1;
        let row = format!(
            "X {} {}{}",
            refused.kind,
            refused.action,
            joined(&refused.args)
        );
        self.body.push_str(&row);
        self.body.push('\n');
        if !refused.conditions.is_empty() {
            let id = self.id(state).to_string();
            for condition in refused.conditions {
                self.out.guards.push(Guarded {
                    condition,
                    state: id.clone(),
                    row: row.clone(),
                });
            }
        }
    }

    /// One trace per pair of a function A and a use case B, where a cone has B leave a row A
    /// writes in another state than A read it in, delete it, or create the row A creates, and
    /// the model has no move of A from there: B is called between the read and the write of A
    /// (B may be A again), and A's write must be refused and change nothing. `check` and
    /// `verify` ran A as one atomic action and never explored that write. What B changes of A's
    /// rows is in A's cone, so its cone has every such pair.
    fn interleavings(&mut self, cones: &CallCones<'_>) -> Result<(), CodegenError> {
        let ts = self.cx.ts;
        let mut tried: BTreeSet<(String, ActId)> = BTreeSet::new();
        for cone in cones.cones() {
            let own: BTreeSet<ActId> = cone.own().collect();
            for s in cone.reached() {
                let edges = cone.edges_from(s);
                for ea in edges.iter().filter(|e| own.contains(&cone.call(e).0)) {
                    let (a, a_params) = cone.call(ea);
                    let mut function: Option<String> = None;
                    for eb in edges {
                        let (b, b_params) = cone.call(eb);
                        if !matches!(ts.actions()[b.index()].origin, ActionOrigin::UseCase { .. })
                            || cone.moves(eb.to, a, a_params)
                        {
                            continue;
                        }
                        let name = match &function {
                            Some(name) => name,
                            None => {
                                let pre = cones.whole(cone, s);
                                let post = cones.whole(cone, ea.to);
                                let (_, name) = (self.spelled(a, a_params, &pre, &post)?)
                                    .expect("an owned action is a use case");
                                function.insert(name)
                            }
                        };
                        if tried.contains(&(name.clone(), b)) {
                            continue;
                        }
                        let after_b = cones.whole(cone, eb.to);
                        let taken = |e: EntId, slot: usize| {
                            let key = self.cx.key(e, slot, &cones.whole(cone, ea.to));
                            (0..ts.slots(e)).any(|other| {
                                after_b.is_present(ts, e, other)
                                    && self.cx.key(e, other, &after_b) == key
                            })
                        };
                        if !self.cx.breaks(
                            &ts.actions()[a.index()].name,
                            name,
                            a_params,
                            &after_b,
                            &taken,
                        ) {
                            continue;
                        }
                        tried.insert((name.clone(), b));
                        let path = cones.trace_to(cone, s).map_err(walk_fault)?;
                        let here = self.follow(&path)?;
                        let after_a = cones.step(cone, ea, &here).map_err(walk_fault)?;
                        let after_b = cones.step(cone, eb, &here).map_err(walk_fault)?;
                        let (Some((first, _)), Some((second, _))) = (
                            self.spelled(a, a_params, &here, &after_a)?,
                            self.spelled(b, b_params, &here, &after_b)?,
                        ) else {
                            unreachable!("both are use cases");
                        };
                        self.delete(&here, &after_b);
                        let id = self.id(&after_b);
                        self.out.interleavings += 1;
                        self.body.push_str(&format!("I {id} {first} | {second}\n"));
                    }
                }
            }
        }
        Ok(())
    }

    /// Writes a trace's start and calls, and gives the state it ends in.
    fn follow(&mut self, steps: &[WalkStep]) -> Result<State, CodegenError> {
        let mut here = None;
        for step in steps {
            match step {
                WalkStep::Start(state) => {
                    self.start(state);
                    here = Some(state.clone());
                }
                WalkStep::Call { act, params, to } => {
                    let pre = here.take().expect("a trace starts before its calls");
                    self.call(*act, params, &pre, to)?;
                    here = Some(to.clone());
                }
                WalkStep::Refused { act, params } => {
                    let state = here.as_ref().expect("a trace starts before its calls");
                    if !self.names_two(*act, params, state) {
                        let refused = self.cx.refused_call(self.port, *act, params, state);
                        self.refuse(refused, &state.clone());
                    }
                }
            }
        }
        Ok(here.expect("a trace has a start"))
    }
}

fn walk_fault(fault: WalkFault) -> CodegenError {
    CodegenError::Conformance(format!("{fault} (a bug in rdra-ish)"))
}

/// The traces of `domain`'s port at the [`trace_bounds`] of `checked`: the patterns of each printed use case,
/// from a BFS of its cone that stops at `cap` states, along a walk of the whole system.
/// `header` lines go after the format line.
pub fn traces(
    model: &SemanticModel,
    domain: &DomainModel,
    checked: &Bounds,
    cap: usize,
    header: &[String],
) -> Result<Traces, CodegenError> {
    let rows = trace_bounds(model, checked);
    let mut wide = BTreeSet::new();
    let complete = |runs: &BTreeSet<String>, complete: bool| {
        wide.clone_from(runs);
        complete
    };
    if let Some(out) = traces_at(
        model,
        domain,
        cap,
        header,
        (&rows, checked.int_max),
        complete,
    )? {
        return Ok(out);
    }
    // A complete run tries the refused calls, which one stopped at its cap cannot name, so it is
    // worth more than the larger numbers or the second row the stopped one has. The numbers go
    // first: the values of the columns multiply, and the second row tells one row from another.
    let mut fewer = vec![&rows];
    if rows != *checked {
        fewer.push(checked);
    }
    let least = least_range(model, &rows);
    for (i, rows) in fewer.into_iter().enumerate() {
        let mut best: Option<Traces> = None;
        for int_max in least..=checked.int_max {
            let bounds = Bounds {
                int_max,
                ..rows.clone()
            };
            if i == 0 && int_max == checked.int_max {
                break;
            }
            let mut capped = false;
            let keeps = |runs: &BTreeSet<String>, complete: bool| {
                capped = !complete;
                complete && runs.is_superset(&wide)
            };
            let out = traces_at(
                model,
                domain,
                cap,
                header,
                (&bounds, checked.int_max),
                keeps,
            )?;
            if capped {
                break;
            }
            // Another cause than a number of the model can keep a use case from running there.
            let Some(out) = out else { continue };
            let large = out.patterns + out.refused_patterns > ENOUGH_PATTERNS;
            if !large || best.is_none() {
                best = Some(out);
            }
            if large {
                break;
            }
        }
        if let Some(best) = best {
            return Ok(best);
        }
    }
    let any = traces_at(
        model,
        domain,
        cap,
        header,
        (&rows, checked.int_max),
        |_, _| true,
    )?;
    Ok(any.expect("the stopped run is taken too"))
}

/// The least top of the Int range that holds every number the model writes, in a condition, a
/// `sets` or a `@default`, and one more: `stock <= 3` fails first at 4. Below it the model would
/// leave a column at 0 where the code writes the number. It holds a number of each `@range` too.
/// What `rows`' own range leaves out counts no more than it did there.
fn least_range(model: &SemanticModel, rows: &Bounds) -> u8 {
    let written = TransitionSystem::written_integers(model);
    let ranges: HashMap<(&str, &str), &ValueRange> = (model.entities.values())
        .flat_map(|e| e.columns.iter().map(move |c| (e, c)))
        .filter_map(|(e, c)| Some(((e.id.as_str(), c.name.as_str()), c.range.as_ref()?)))
        .collect();
    // The numbers and the ranges that `0..=int_max` leaves out: a run holds constants past it, but
    // not the numbers between.
    let left_out = |int_max: u8| {
        let bounds = Bounds {
            int_max,
            ..rows.clone()
        };
        let built = TransitionSystem::build_for_code(model, bounds);
        let top = i64::from(int_max);
        let mut count = (written.iter().filter(|n| **n > top).count(), 0);
        for v in built.ts.vars() {
            let VarKind::Column { entity, column, .. } = &v.kind else {
                continue;
            };
            let range = ranges.get(&(built.ts.entity(*entity).id.as_str(), column.as_str()));
            if v.ints().is_some() && range.is_some_and(|r| r.explored(0..=top).is_none()) {
                count.1 += 1;
            }
        }
        for d in built.diags.iter().chain(&built.selection.deferred) {
            match d.diag {
                StateDiag::IntLiteralOutOfBounds { .. } | StateDiag::ClockTooShort { .. } => {
                    count.0 += 1;
                }
                _ => {}
            }
        }
        count
    };
    let (numbers, ranges) = left_out(rows.int_max);
    let least = |holds: &dyn Fn((usize, usize)) -> bool| {
        (0..rows.int_max).find(|top| holds(left_out(*top)))
    };
    let past_numbers = least(&|(n, _)| n <= numbers).map_or(rows.int_max, |top| top + 1);
    let in_ranges = least(&|(_, r)| r <= ranges).unwrap_or(rows.int_max);
    past_numbers.max(in_ranges)
}

/// The patterns after which a complete run at fewer numbers takes no more of them: each is a
/// call or two of the service, which over a database takes milliseconds.
const ENOUGH_PATTERNS: usize = 2_000;

/// The traces at `bounds`, of a model checked at `0..=checked_int_max`, unless `take` leaves them: it gets the use cases that run there and
/// whether every BFS ended below the cap.
fn traces_at(
    model: &SemanticModel,
    domain: &DomainModel,
    cap: usize,
    header: &[String],
    (bounds, checked_int_max): (&Bounds, u8),
    take: impl FnOnce(&BTreeSet<String>, bool) -> bool,
) -> Result<Option<Traces>, CodegenError> {
    let port = domain
        .port
        .as_ref()
        .expect("traces are written for a model with a port");
    let ts = &TransitionSystem::build_for_code(model, bounds.clone()).ts;
    let cx = &Cx::new(model, ts, domain);
    let mut rules = Rules {
        cx,
        covers: BTreeSet::new(),
        ticks: BTreeSet::new(),
        untried: Mutex::new(vec![HashSet::new(); 3]),
        unfit: Mutex::default(),
    };
    let mut left_out = BTreeSet::new();
    for (act, action) in ts.action_ids().zip(ts.actions()) {
        if !matches!(action.origin, ActionOrigin::UseCase { .. }) {
            // Time passes between two calls: the next one takes the later time.
            if domain.reads_clock() {
                rules.ticks.insert(act);
            } else {
                left_out.insert("a tick".to_string());
            }
        } else if port.methods.iter().any(|m| m.action == action.name) {
            rules.covers.insert(act);
        } else {
            left_out.insert(action.name.clone());
        }
    }
    let cones = ts.call_cones(&rules, cap);
    let runs = (cones.cones().iter().flat_map(CallCone::runs))
        .map(|a| ts.actions()[a.index()].name.clone())
        .collect();
    if !take(&runs, cones.cones().iter().all(|c| c.complete)) {
        return Ok(None);
    }
    let walk = cones.walk(&rules).map_err(walk_fault)?;
    let capped: BTreeSet<&str> = (cones.cones().iter())
        .filter(|c| !c.complete)
        .flat_map(|c| c.own().map(|a| ts.actions()[a.index()].name.as_str()))
        .collect();
    let mut out = Traces {
        patterns: walk.ran,
        refused_patterns: walk.refused,
        left_out: left_out.into_iter().collect(),
        unfit: locked(&rules.unfit).iter().cloned().collect(),
        complete: capped.is_empty(),
        capped: capped.into_iter().map(str::to_string).collect(),
        cones: cones.cones().len(),
        explored: cones.cones().iter().map(|c| c.len()).max().unwrap_or(0),
        instances: bounds.instances.get(),
        more_rows: bounds.per_entity_note(),
        int_max: bounds.int_max,
        checked_int_max,
        cap,
        ..Traces::default()
    };
    out.untried = {
        let untried = locked(&rules.untried);
        Untried {
            capped: untried[LeftOut::Capped as usize].len(),
            past_ceiling: untried[LeftOut::PastCeiling as usize].len(),
            past_clock: untried[LeftOut::PastClock as usize].len(),
        }
    };
    let absent_id = absent_number(port);
    let takes_one = |m: &PortMethod| {
        let action = ts.actions().iter().find(|a| a.name == m.action)?;
        match action.params.as_slice() {
            [p] if p.role == ParamRole::Existing => {
                Some((m.action.clone(), cx.absent_key(p.entity, absent_id)))
            }
            _ => None,
        }
    };
    out.one_row = port.methods.iter().filter_map(takes_one).collect();
    let one_row: Vec<String> = out.one_row.iter().map(|(a, _)| a.clone()).collect();

    let mut writer = Writer {
        cx,
        port,
        body: String::new(),
        ids: HashMap::new(),
        states: Vec::new(),
        out,
    };
    // Every initial state starts a trace, so its seeding is checked even with no move.
    let mut unseeded: Vec<State> = ts.starts();
    // A call on a row that does not exist is refused in any state, complete run or not: the
    // first trace names one, once per action over one existing row.
    let mut absent = cx.absent_refusals(port, &one_row, absent_id);
    // Nor is a row found by a part of its key: once per action, in the first state that has one.
    let mut unmissed = one_row;
    // Nor does a create take a key its caller gives and a row has: once per action, in the first
    // state it runs from but for that row.
    let mut untaken: Vec<&PortMethod> = port.methods.iter().collect();
    // Nor does a function take from its caller a value outside a column's limit, or an amount that
    // brings a sum past its range (`value_misses`): once per action, in the first state it runs
    // from.
    let mut unheld = untaken.clone();
    let mut looked: HashSet<State> = HashSet::new();
    // The first states a call reached and another left, for the traces seeded there.
    let mut seedable: Vec<Seeded> = Vec::new();
    let mut seen: HashSet<State> = HashSet::new();
    // A use case that no trace starts with gets one that does, for its test (`value_tests`): the
    // call whose rows have the most numbers over 0, since any quantity of a price of 0 costs the
    // same, and among those the fewest other rows.
    let mut starts: BTreeSet<ActId> = BTreeSet::new();
    let mut own: BTreeMap<ActId, ((usize, Reverse<usize>), Seeded)> = BTreeMap::new();
    let telling = |act: ActId, params: &[u8], state: &State| {
        let bound = (ts.actions()[act.index()].params.iter().zip(params))
            .filter(|(p, _)| p.role == ParamRole::Existing);
        let numbers = bound.flat_map(|(p, slot)| {
            (ts.var_ids())
                .filter(|v| ts.var(*v).kind.entity() == Some(p.entity))
                .filter_map(|v| {
                    let var = ts.var(v);
                    (var.domain).number(state.get(ts, v, usize::from(*slot)))
                })
        });
        let rows = ts
            .entity_ids()
            .flat_map(|e| (0..ts.slots(e)).filter(move |slot| state.is_present(ts, e, *slot)));
        (numbers.filter(|n| *n > 0).count(), Reverse(rows.count()))
    };
    let unmarked = |state: &State| {
        (cx.abstract_state(port, state).iter())
            .all(|l| !l.starts_with("mark ") && !l.starts_with("raised "))
    };
    let mut here: Option<State> = None;
    let mut called = false;
    for (i, step) in walk.steps.iter().enumerate() {
        if i == walk.varied {
            writer.out.varied = writer.out.traces;
        }
        match step {
            WalkStep::Start(state) => {
                writer.start(state);
                unseeded.retain(|s| s != state);
                here = Some(state.clone());
                called = false;
                for refused in absent.drain(..) {
                    writer.refuse(refused, state);
                }
            }
            WalkStep::Call { act, params, to } => {
                let pre = here.take().expect("a trace starts before its calls");
                writer.call(*act, params, &pre, to)?;
                let use_case = rules.covers.contains(act);
                if use_case && !called {
                    starts.insert(*act);
                }
                if called && use_case {
                    let seeded = || (pre.clone(), *act, params.clone(), to.clone());
                    let score = telling(*act, params, &pre);
                    if own.get(act).is_none_or(|(best, _)| *best < score) && unmarked(&pre) {
                        own.insert(*act, (score, seeded()));
                    }
                    if seedable.len() < SEEDED
                        && seen.len() < SEEDED * 16
                        && seen.insert(pre.clone())
                        && unmarked(&pre)
                    {
                        seedable.push(seeded());
                    }
                }
                called |= use_case;
                here = Some(to.clone());
            }
            WalkStep::Refused { act, params } => {
                let state = here.clone().expect("a trace starts before its calls");
                if !writer.names_two(*act, params, &state) {
                    let refused = cx.refused_call(port, *act, params, &state);
                    writer.refuse(refused, &state);
                }
            }
        }
        let looking = !(unmissed.is_empty() && untaken.is_empty() && unheld.is_empty());
        if let Some(state) = here.as_ref().filter(|_| looking) {
            if looked.insert(state.clone()) {
                let missed = cx.near_misses(port, &mut unmissed, state, absent_id);
                let taken = cx.taken_keys(&mut untaken, state);
                let held = cx.value_misses(&mut unheld, state);
                for refused in missed.into_iter().chain(taken).chain(held) {
                    writer.refuse(refused, state);
                }
            }
        }
    }
    writer.out.varied = if walk.varied < walk.steps.len() {
        writer.out.traces - writer.out.varied
    } else {
        0
    };
    for state in &unseeded {
        writer.start(state);
        for refused in absent.drain(..) {
            writer.refuse(refused, state);
        }
    }
    writer.interleavings(&cones)?;
    // Seed and path (H1): a few reached states seeded directly, each followed by one call out
    // of it, which the traces above make from the same state reached by calls. A state with a
    // run mark or a raise is left out: the rows of a seed do not hold those.
    own.retain(|act, _| !starts.contains(act));
    let own: Vec<Seeded> = own.into_values().map(|(_, seeded)| seeded).collect();
    seedable.retain(|s| !own.contains(s));
    for (state, act, params, to) in own.iter().chain(&seedable) {
        writer.start(state);
        writer.call(*act, params, state, to)?;
        writer.out.seeded += 1;
    }

    let Writer {
        body,
        states,
        mut out,
        ..
    } = writer;
    out.states = states.len();
    let mut text = String::new();
    text.push_str(TRACES_FORMAT);
    text.push('\n');
    for line in header {
        text.push_str(&format!("# {line}\n"));
    }
    if bounds.int_max < checked_int_max {
        let top = bounds.int_max;
        text.push_str(&format!("# traces: Int 0..{top}, below those bounds\n"));
    }
    // The states first, so the harness knows each before a trace names it.
    for (id, lines) in states.iter().enumerate() {
        text.push_str(&format!("S {id}\n"));
        for line in lines {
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
    Ok(Some(out))
}

fn joined(args: &[String]) -> String {
    args.iter().map(|a| format!(" {a}")).collect()
}

/// The ids of one entity's rows: entity `k` of the port numbers its rows from
/// `k * ID_BAND + 1`, so a service that reads one entity's id where it should read another's
/// names a row that does not exist.
pub(super) const ID_BAND: usize = 100;

/// Whether the traces number `field`, a column of a key over several that the system does not track.
pub(super) fn is_numbered(field: &Field) -> bool {
    matches!(field.ty, FieldType::Scalar(ty) if ty != Scalar::Bool)
}

/// The number of an id no row of the traces has: past every entity's band.
pub(super) fn absent_number(port: &PortDecl) -> i64 {
    let band = ID_BAND as i64;
    let past = |e: &PortEntity| e.ids.first().saturating_add(band);
    let last = port.entities.iter().map(past).max().unwrap_or(0);
    last.max(port.entities.len() as i64 * band + 1)
}

/// The ids the traces give the rows of `entity`, in every id type the harness parses.
fn row_ids(domain: &DomainModel, entity: &str) -> RowIds {
    (domain.port.iter().flat_map(|p| &p.entities))
        .find(|x| x.entity == entity)
        .map_or(RowIds::From(1, Spelling::NUMBER), |x| x.ids)
}

/// The text of the id of the first row of the entity whose id type is `ty`.
fn first_id(domain: &DomainModel, ty: &str) -> String {
    let entity = domain
        .port
        .as_ref()
        .and_then(|p| p.entities.iter().find(|x| x.key.ty == ty))
        .map(|x| x.entity.clone())
        .unwrap_or_default();
    row_ids(domain, &entity).at(0)
}

struct Cx<'a> {
    model: &'a SemanticModel,
    ts: &'a TransitionSystem,
    domain: &'a DomainModel,
    /// Per entity of the system, the ids of its rows.
    ids: Vec<RowIds>,
    /// Per column of a port entity, `(entity, column)`: whether the system tracks its value,
    /// and whether it tracks whether it is null.
    tracked: std::collections::HashMap<(String, String), (bool, bool)>,
    /// Per entity of the system, the text of each slot's id, for a case whose ids are not
    /// the slots' ([`replay`]); empty for the traces, whose ids are [`Cx::ids`]'.
    rename: Vec<Vec<Option<String>>>,
    /// The key each deleted row of the trace being written had: a state keeps no column of a
    /// deleted row, and a run mark or a raise may name it still.
    deleted: Mutex<HashMap<(EntId, usize), String>>,
    /// The version each row of the trace being written holds: a state holds one only where a
    /// rule reads it, and a call may have to give the one its caller saw.
    versions: Mutex<HashMap<(EntId, usize), i64>>,
}

impl<'a> Cx<'a> {
    fn new(model: &'a SemanticModel, ts: &'a TransitionSystem, domain: &'a DomainModel) -> Self {
        let ids = (ts.entity_ids().map(|e| row_ids(domain, &ts.entity(e).id))).collect();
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
            ids,
            tracked,
            rename: Vec::new(),
            deleted: Mutex::default(),
            versions: Mutex::default(),
        }
    }
}

impl<'a> Cx<'a> {
    /// Whether `port` has a one-column primary key owned by a parent entity (a 1:1 shared PK).
    /// Its rows take the parent's key rather than an id from the entity's own band.
    fn key_is_value(&self, e: EntId, port: &PortEntity) -> bool {
        if matches!(port.ids, RowIds::Tracked(..)) {
            return true;
        }
        port.key
            .column()
            .is_some_and(|field| owner_var(self.model, self.ts, e, &field.wire).is_some())
    }

    /// Whether `port`'s key is derived from its columns' values (composite key, 1:1 shared PK or a
    /// time the state holds)
    /// rather than numbered by slot from the entity's own band.
    fn key_resolves_parts(&self, e: EntId, port: &PortEntity) -> bool {
        port.key.column().is_none() || self.key_is_value(e, port)
    }

    /// The text of the id of entity `e`'s row at `slot` in `state`: [`Cx::id`], or for a
    /// composite or 1:1 shared key the text of its column(s), joined by `,`.
    fn key(&self, e: EntId, slot: usize, state: &StateSlice) -> String {
        let mut seen = Vec::new();
        self.key_rec(e, slot, state, &mut seen)
    }

    fn key_rec(
        &self,
        e: EntId,
        slot: usize,
        state: &StateSlice,
        seen: &mut Vec<(EntId, usize)>,
    ) -> String {
        let port = self.port_entity(&self.ts.entity(e).id);
        let named = self.rename.get(e.index()).and_then(|names| names.get(slot));
        if let Some(Some(name)) = named {
            return name.clone();
        }
        if !state.is_present(self.ts, e, slot) {
            if let Some(key) = locked(&self.deleted).get(&(e, slot)) {
                return key.clone();
            }
        }
        if seen.contains(&(e, slot)) {
            return self.id(e, slot);
        }
        seen.push((e, slot));
        let resolved = match port {
            Some(port) if self.key_resolves_parts(e, port) => port
                .key
                .parts
                .iter()
                .map(|f| self.key_part_rec(e, slot, f, state, seen))
                .collect::<Vec<_>>()
                .join(","),
            _ => self.id(e, slot),
        };
        seen.pop();
        resolved
    }

    /// The value of `field`, a column of a composite or 1:1 shared key, in entity `e`'s row at
    /// `slot`: what the state holds of a column the system tracks, else a value of the slot's own.
    fn key_part(&self, e: EntId, slot: usize, field: &Field, state: &StateSlice) -> String {
        let mut seen = Vec::new();
        self.key_part_rec(e, slot, field, state, &mut seen)
    }

    fn key_part_rec(
        &self,
        e: EntId,
        slot: usize,
        field: &Field,
        state: &StateSlice,
        seen: &mut Vec<(EntId, usize)>,
    ) -> String {
        let owner = owner_var(self.model, self.ts, e, &field.wire);
        // A deleted row's mark or raise names it still: the traces have one parent to name.
        if let (Some(var), false) = (owner, state.is_present(self.ts, e, slot)) {
            if let VarKind::Owner { parent, .. } = &self.ts.var(var).kind {
                return self.key_rec(*parent, 0, state, seen);
            }
        }
        let tracked =
            owner.is_some() || column_var(self.ts, &self.ts.entity(e).id, &field.wire).is_some();
        match field.ty {
            _ if !tracked && is_numbered(field) => self.ids_in(e, field).at(slot),
            _ => self.concrete_rec(e, slot, field, false, state, seen),
        }
    }

    /// A value of `field`, a column of a key over several, that no row has, `absent` being a
    /// number none has; `None` for a type whose every value a row may have.
    fn absent_part(&self, e: EntId, field: &Field, absent: i64) -> Option<String> {
        if let FieldType::Id(ty) = &field.ty {
            let entity = &(self.domain.ids.iter()).find(|i| i.name == *ty)?.entity;
            return Some(row_ids(self.domain, entity).spelling().absent(absent));
        }
        is_numbered(field).then(|| self.ids_in(e, field).spelling().absent(absent))
    }

    /// The values the traces give `field`, a column of the key of entity `e`.
    fn ids_in(&self, e: EntId, field: &Field) -> RowIds {
        let port = self.port_entity(&self.ts.entity(e).id);
        port.map_or(self.ids[e.index()], |p| p.ids_in(&field.wire))
    }

    /// The text of an id no row of entity `e` has, `absent` being a number none has.
    fn absent_key(&self, e: EntId, absent: i64) -> String {
        let port = self.port_entity(&self.ts.entity(e).id);
        match port.map(|p| &p.key) {
            Some(key) if key.column().is_none() => key
                .parts
                .iter()
                .map(|f| {
                    self.absent_part(e, f, absent)
                        .unwrap_or_else(|| default_value(self.domain, &f.ty))
                })
                .collect::<Vec<_>>()
                .join(","),
            _ => self.ids[e.index()].spelling().absent(absent),
        }
    }

    /// The text of the id of entity `e`'s row at `slot`.
    fn id(&self, e: EntId, slot: usize) -> String {
        match self.rename.get(e.index()) {
            None => self.ids[e.index()].at(slot),
            Some(names) => names
                .get(slot)
                .cloned()
                .flatten()
                .unwrap_or_else(|| format!("?{slot}")),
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
    ) -> Option<&'a FnDecl> {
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
                .and_then(|i| match f.inputs[i].seen {
                    Some(r) => Some(self.version(f, r, act, params).to_string()),
                    None => self.input_value(f, i, act, params, post),
                });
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
                        || row_ids(self.domain, &field.entity).at(0),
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
        Some(mark_text(self.domain, ty, eval::now(self.ts, state)?))
    }

    /// Whether the dates the function writes in this move are those of the marks it leaves
    /// ([`Calendar`]). Marks that keep only the order of the lengths of time say of two dates that
    /// they are the same, or how far apart they are, where they need not be: `days(1)` twice is
    /// the mark of `days(30)` once. Of two `.when` lines that hold together the function takes
    /// the first.
    ///
    /// [`Calendar`]: super::ir::Calendar
    fn dates_fit(&self, act: ActId, params: &[u8], pre: &StateSlice, post: &StateSlice) -> bool {
        if !self.derived_dates_fit(pre) || !self.derived_dates_fit(post) {
            return false;
        }
        let action = &self.ts.actions()[act.index()];
        if !(self.domain.fns.iter()).any(|f| f.action == action.name && !f.dates.is_empty()) {
            return true;
        }
        let Some(f) = self.function(&action.name, params, pre, post) else {
            return true;
        };
        let mut rows = self.rows(f, action, params, pre);
        for (i, input) in f.inputs.iter().enumerate() {
            if input.clock {
                rows.give(i, eval::now(self.ts, pre).map(Given::Number));
            } else if let Some(given) = self.left_in(f, i, action, params, post) {
                rows.give(i, Some(given));
            }
        }
        f.outputs.iter().all(|o| {
            let OutKind::Row { fields, .. } = &o.kind else {
                return true;
            };
            fields.iter().all(|(target, assigned)| {
                let Assigned::Local { name, .. } = assigned else {
                    return true;
                };
                let Some(d) = f.dates.iter().find(|d| d.name == *name) else {
                    return true;
                };
                let e = action.params[o.param].entity;
                let Some(var) = column_var(self.ts, &self.ts.entity(e).id, &target.wire) else {
                    return true;
                };
                let left = post.get(self.ts, var, usize::from(params[o.param]));
                let left = match self.ts.var(var).domain.number(left) {
                    Some(n) => Some(n),
                    None if left == Value::NULL => None,
                    // Of a column that no rule reads as a date the system holds no mark.
                    None => return true,
                };
                let Some((line, from)) = rows.date(d) else {
                    return true;
                };
                let calendar = &self.domain.calendar;
                match (from, left) {
                    (Some(from), Some(left)) => {
                        calendar.minutes(from) + line.minutes == calendar.minutes(left)
                    }
                    (from, left) => from.is_none() == left.is_none(),
                }
            })
        })
    }

    /// Whether each `@derived` date of `state` that something reads is that of its mark
    /// ([`Self::dates_fit`]).
    fn derived_dates_fit(&self, state: &StateSlice) -> bool {
        let Some(clock) = self.ts.clock_marks() else {
            return true;
        };
        let calendar = &self.domain.calendar;
        self.model.entities.values().all(|entity| {
            let Some(e) = self.entity(&entity.id) else {
                return true;
            };
            // The mark and the minutes `column` holds in `slot`: `None` for null, and for a
            // column the system does not track.
            let held = |of: &str, slot: usize| {
                let (mut marks, mut minutes, mut column) = (0, 0, of.to_string());
                loop {
                    if let Some(var) = column_var(self.ts, &entity.id, &column) {
                        let base =
                            (self.ts.var(var).domain).number(state.get(self.ts, var, slot))?;
                        return Some((base + marks, calendar.minutes(base) + minutes));
                    }
                    let of = entity.columns.iter().find(|c| c.name == column)?;
                    let Some(DerivedExpr::Moved(date)) = &of.derived_expr else {
                        return None;
                    };
                    // The clock has no mark for a length that moves no date something reads.
                    let length = date.shift.minutes();
                    clock.table().find(|(known, _)| *known == length)?;
                    marks += clock.of_duration(&date.shift);
                    minutes += date.shift.signed_minutes();
                    column.clone_from(&date.column);
                }
            };
            let moved = (entity.columns.iter())
                .filter(|c| matches!(c.derived_expr, Some(DerivedExpr::Moved(_))));
            moved.into_iter().all(|c| {
                (0..self.ts.slots(e))
                    .filter(|slot| state.is_present(self.ts, e, *slot))
                    .filter_map(|slot| held(&c.name, slot))
                    .all(|(mark, minutes)| calendar.minutes(mark) == minutes)
            })
        })
    }

    /// The number or the value the move leaves in the column that input `i` of `f` gives.
    fn left_in(
        &self,
        f: &FnDecl,
        i: usize,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        post: &StateSlice,
    ) -> Option<Given> {
        f.outputs.iter().find_map(|o| {
            let OutKind::Row { fields, .. } = &o.kind else {
                return None;
            };
            let (target, _) = fields
                .iter()
                .find(|(_, a)| matches!(a, Assigned::Input { input, .. } if *input == i))?;
            let entity = &self.ts.entity(action.params[o.param].entity).id;
            let var = column_var(self.ts, entity, &target.wire)?;
            let value = post.get(self.ts, var, usize::from(params[o.param]));
            let domain = &self.ts.var(var).domain;
            if value == Value::NULL && domain.has_null() {
                return Some(Given::Null);
            }
            if let Some(n) = domain.number(value) {
                return Some(Given::Number(n));
            }
            match domain {
                Domain::Bool | Domain::NullableBool => domain.truth(value).map(Given::Bool),
                _ => domain.name(value).map(|n| Given::Text(n.to_string())),
            }
        })
    }

    /// Whether a date `action` writes at `params` may be one the clock of the model has no mark
    /// for, before the first or past the last: the model refuses the call, and the code runs it.
    fn past_the_clock(
        &self,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        state: &StateSlice,
    ) -> bool {
        use rdra_ish_core::lifecycle::{At, Term};
        fn mark(
            cx: &Cx<'_>,
            dates: &[(VarId, Vec<&Term>)],
            (params, state): (&[u8], &StateSlice),
            term: &Term,
        ) -> Option<i64> {
            number(term, &|leaf| match leaf {
                Term::Int(n) => Some(*n),
                Term::Now => eval::now(cx.ts, state),
                Term::Slot {
                    var,
                    at: At::Param(p),
                } => {
                    let held = state.get(cx.ts, *var, usize::from(params[usize::from(*p)]));
                    cx.ts.var(*var).domain.number(held)
                }
                // A date of a row the step creates.
                Term::Slot { var, .. } => match dates.iter().find(|(v, _)| v == var)?.1[..] {
                    [one] if one != term => mark(cx, dates, (params, state), one),
                    _ => None,
                },
                _ => None,
            })
        }
        let dates: Vec<_> = (action.guards.iter())
            .filter_map(|g| date_marks(self.model, self.ts, g))
            .collect();
        let marks = 0..=i64::from(self.ts.bounds.int_max);
        (dates.iter().flat_map(|(_, lines)| lines))
            .any(|t| mark(self, &dates, (params, state), t).is_some_and(|n| !marks.contains(&n)))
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
                    return Some(if self.key_resolves_parts(e, port) {
                        self.key_part(e, slot, target, post)
                    } else {
                        self.id(e, slot)
                    });
                }
                let value = self.concrete(e, slot, target, input.nullable, post);
                // The state holds no value of a column no rule reads: any the caller may pass.
                return Some(match input.listed.first() {
                    Some(listed) if !input.listed.contains(&value) => listed.clone(),
                    _ => value,
                });
            }
        }
        None
    }

    /// Whether, in `state`, a row the function `function` of `action` writes (at `params`) is
    /// no longer what the function read: gone, in another state, or created by someone else.
    /// `taken` says that of a row it creates under a key over several columns: the slot is the
    /// model's, and another call may have created a row with another key in it.
    fn breaks(
        &self,
        action: &str,
        function: &str,
        params: &[u8],
        state: &StateSlice,
        taken: &dyn Fn(EntId, usize) -> bool,
    ) -> bool {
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
                ParamRole::New => match self.port_entity(&ts.entity(param.entity).id) {
                    Some(port) if self.key_resolves_parts(param.entity, port) => {
                        taken(param.entity, slot)
                    }
                    _ => present,
                },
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

    fn port_entity(&self, entity: &str) -> Option<&'a PortEntity> {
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
        let mut seen = Vec::new();
        self.concrete_rec(e, slot, field, nullable, state, &mut seen)
    }

    fn concrete_rec(
        &self,
        e: EntId,
        slot: usize,
        field: &Field,
        nullable: bool,
        state: &StateSlice,
        seen: &mut Vec<(EntId, usize)>,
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
                Domain::NullableInt(_) if v == Value::NULL => "~".to_string(),
                d @ (Domain::Int(_) | Domain::NullableInt(_))
                    if is_time(self.domain, &field.ty) =>
                {
                    mark_text(self.domain, &field.ty, d.number(v).expect("a number"))
                }
                d @ (Domain::Int(_) | Domain::NullableInt(_)) => {
                    d.number(v).expect("a number").to_string()
                }
                Domain::Nullable if v == Value::NULL => "~".to_string(),
                _ => self.default_of(entity, field),
            };
        }
        if let Some(var) = owner_var(self.model, ts, e, &field.wire) {
            let VarKind::Owner { parent, .. } = ts.var(var).kind else {
                unreachable!("an owner var")
            };
            return match ts.var(var).domain.slot(state.get(ts, var, slot)) {
                Some(p) => self.key_rec(parent, usize::from(p), state, seen),
                None => "~".to_string(),
            };
        }
        if nullable {
            "~".to_string()
        } else {
            self.default_of(entity, field)
        }
    }

    /// [`default_value`] of the column `field` of `entity`, in what the column takes.
    fn default_of(&self, entity: &str, field: &Field) -> String {
        let port = self.port_entity(entity);
        let column = port.and_then(|p| p.columns.iter().find(|c| c.wire == field.wire));
        let text = default_value(self.domain, &field.ty);
        fit(&column.unwrap_or(field).limit, &field.ty, text, 0)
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
                let row = |fuzz: usize| -> Vec<String> {
                    let text =
                        |field: &Field| self.seed_value(p, (e, slot), field, variant, state, fuzz);
                    p.columns.iter().map(text).collect()
                };
                // A `@derived` column no state tracks holds what its expression gives, as in a
                // database, which computes it and takes no other value. Where the varied values
                // give one the column does not hold, the row keeps the unvaried ones.
                let computed = |given: Vec<String>| {
                    let values = computed::compute(self.domain, &p.columns, given.clone())?;
                    let kept = p.columns.iter().zip(given).zip(values);
                    Some(
                        kept.map(|((field, given), value)| {
                            if self.is_tracked(&p.entity, field).0 {
                                given
                            } else {
                                value
                            }
                        })
                        .collect::<Vec<_>>(),
                    )
                };
                let texts = computed(row(fuzz))
                    .or_else(|| computed(row(0)))
                    .unwrap_or_else(|| row(fuzz));
                let version = self.version_column(&p.entity);
                let at = version.and_then(|v| p.columns.iter().position(|c| c.wire == v));
                if let Some(Ok(n)) = at.map(|i| texts[i].parse()) {
                    locked(&self.versions).insert((e, slot), n);
                }
                let line = format!("{} {}", p.entity, texts.join(" "));
                lines.push(line);
            }
        }
        lines
    }

    /// Whether the states track the value of `field` of `entity`, and whether they track that it
    /// is null.
    fn is_tracked(&self, entity: &str, field: &Field) -> (bool, bool) {
        let key = (entity.to_string(), field.wire.clone());
        self.tracked.get(&key).copied().unwrap_or((false, false))
    }

    /// The text of the column `field` in the row [`Self::seed`] writes for a slot of `p`.
    fn seed_value(
        &self,
        p: &PortEntity,
        (e, slot): (EntId, usize),
        field: &Field,
        variant: Option<&VariantDecl>,
        state: &StateSlice,
        fuzz: usize,
    ) -> String {
        if p.key.has(&field.wire) {
            return if self.key_resolves_parts(e, p) {
                self.key_part(e, slot, field, state)
            } else {
                self.id(e, slot)
            };
        }
        let required =
            variant.is_some_and(|v| (v.fields.iter()).any(|f| f.wire == field.wire && !f.nullable));
        let v = match self.concrete(e, slot, field, field.nullable && !required, state) {
            v if v == "~" && required => self.default_of(&p.entity, field),
            v => v,
        };
        // Null stays null where the system tracks whether it is.
        let (value_tracked, null_tracked) = self.is_tracked(&p.entity, field);
        if fuzz == 0 || value_tracked {
            v
        } else if v != "~" || (fuzz % 2 == 1 && !null_tracked) {
            fuzzed(self.domain, &field.ty, &field.limit, fuzz)
        } else {
            v
        }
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

    /// The columns, as `Entity.column`, that the code lets go below 0, and past the top of the
    /// Int range the traces explore: by a `@range`, or a ceiling, which is the top of the range the
    /// model was checked at where `[code.ceilings]` raises none.
    fn past_checked(&self) -> (Vec<String>, Vec<String>) {
        let top = i64::from(self.ts.bounds.int_max);
        let raised = (self.domain.ceilings().into_iter())
            .filter(|c| c.value() > top)
            .map(|c| c.key())
            .chain(self.domain.ranges_where(|(_, max)| max > top))
            .collect();
        (self.domain.ranges_where(|(min, _)| min < 0), raised)
    }

    /// Whether no run holds `n`, past `0..=int_max`, in the column `key`: it is none of the
    /// constants of the model there.
    fn unexplored(&self, key: &str, n: i64) -> bool {
        let of = |v: &&rdra_ish_core::lifecycle::VarDecl| match &v.kind {
            VarKind::Column { entity, column, .. } => {
                format!("{}.{column}", self.ts.entity(*entity).id) == key
            }
            _ => false,
        };
        let ints = self.ts.vars().iter().find(of).and_then(|v| v.ints());
        n > i64::from(self.ts.bounds.int_max)
            && ints.is_none_or(|ints| ints.iter().all(|held| held != n))
    }

    /// The column a store in the state `lines` holds a number in that the model was not checked
    /// at, and that the code lets it hold: `Entity.column at -1`.
    fn number_past_checked(&self, port: &PortDecl, lines: &[String]) -> Option<String> {
        let (lowered, raised) = self.past_checked();
        lines.iter().find_map(|line| {
            let mut words = line.split(' ');
            let entity = words.next()?;
            let p = port.entities.iter().find(|p| p.entity == entity)?;
            words.find_map(|word| {
                let (name, value) = word.split_once('=')?;
                let n: i64 = value.parse().ok()?;
                let (field, _) = p.tracked.iter().find(|(f, _)| f.wire == name)?;
                let key = format!("{entity}.{}", field.wire);
                let past = (n < 0 && lowered.contains(&key))
                    || (self.unexplored(&key, n) && raised.contains(&key));
                past.then(|| format!("{key} at {n}"))
            })
        })
    }

    /// Whether a guard of `action` that keeps a sum in the checked range `0..=int_max` fails on
    /// the rows `params` binds in `state`, on a column that goes further there: its ceiling by
    /// `[code.ceilings]`, or its own `@range`, past the top or below 0.
    fn past_raised_ceiling(
        &self,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        state: &StateSlice,
    ) -> bool {
        use rdra_ish_core::lifecycle::{At, CmpOp, Effect, GuardWhy, Pred, Rhs, Term};
        let ts = self.ts;
        let (lowered, raised) = self.past_checked();
        if raised.is_empty() && lowered.is_empty() {
            return false;
        }
        // A sum over the matching rows, which no guard of the model states.
        let of_lists = (self.domain.fns.iter())
            .filter(|f| f.each.is_some() && f.action == action.name)
            .flat_map(|f| self.rows(f, action, params, state).summed(f));
        for (key, n) in of_lists {
            if (n < 0 && lowered.contains(&key))
                || (self.unexplored(&key, n) && raised.contains(&key))
            {
                return true;
            }
        }
        (action.guards.iter())
            .filter(|g| {
                matches!(
                    g.why,
                    GuardWhy::Room | GuardWhy::Floor | GuardWhy::Sum { .. } | GuardWhy::Copy
                )
            })
            .any(|g| match &g.pred {
                _ if g.sum().is_some() || g.calculated_copy().is_some() => {
                    let read = |t: &Term| match t {
                        Term::Slot {
                            var,
                            at: At::Param(p),
                        } => {
                            let slot = usize::from(params[usize::from(*p)]);
                            ts.var(*var).domain.number(state.get(ts, *var, slot))
                        }
                        // What the step leaves a row it creates: the number it gives, else the
                        // default. A value the call gives is none: some value of it, 0, passes.
                        Term::Slot {
                            var,
                            at: At::Next(p),
                        } => {
                            let given = action.effects.iter().find(|eff| match eff {
                                Effect::Assign { var: v, param, .. }
                                | Effect::Transition { var: v, param, .. }
                                | Effect::Choose { var: v, param, .. } => (v, param) == (var, p),
                                _ => false,
                            });
                            let value = match given {
                                None => ts.var(*var).base,
                                Some(Effect::Assign {
                                    rhs: Rhs::Lit(value),
                                    ..
                                }) => *value,
                                Some(_) => return None,
                            };
                            ts.var(*var).domain.number(value)
                        }
                        Term::Int(n) => Some(*n),
                        _ => None,
                    };
                    let (after, wrote) = match (g.sum(), g.calculated_copy()) {
                        (Some(sum), _) => {
                            let op = if sum.minus {
                                ArithOp::Sub
                            } else {
                                ArithOp::Add
                            };
                            let sides = number(&sum.before, &read).zip(number(&sum.amount, &read));
                            (sum.after, sides.map(|(a, b)| eval::calculate(op, a, b)))
                        }
                        (None, Some((to, from))) => (to.clone(), number(from, &read)),
                        (None, None) => unreachable!("one of the two"),
                    };
                    let Term::Slot { var, .. } = after else {
                        return false;
                    };
                    let VarKind::Column { entity, column, .. } = &ts.var(var).kind else {
                        return false;
                    };
                    let key = format!("{}.{column}", ts.entity(*entity).id);
                    let further = match wrote {
                        Some(n) if n < 0 => &lowered,
                        Some(n) if self.unexplored(&key, n) => &raised,
                        _ => return false,
                    };
                    further.contains(&key)
                }
                Pred::Cmp(
                    Term::Slot {
                        var,
                        at: At::Param(p),
                    },
                    op @ (CmpOp::Le | CmpOp::Ge),
                    Term::Int(end),
                ) => {
                    let VarKind::Column { entity, column, .. } = &ts.var(*var).kind else {
                        return false;
                    };
                    let key = format!("{}.{column}", ts.entity(*entity).id);
                    let slot = usize::from(params[usize::from(*p)]);
                    let Some(n) = ts.var(*var).domain.number(state.get(ts, *var, slot)) else {
                        return false;
                    };
                    match op {
                        CmpOp::Ge => n < *end && lowered.contains(&key),
                        _ => n > *end && raised.contains(&key),
                    }
                }
                // An addition to a column with constants past the range.
                Pred::Or(_) if g.why == GuardWhy::Room => action.effects.iter().any(|eff| {
                    let Effect::Transition {
                        var,
                        param,
                        offset: Some(k),
                        ..
                    } = eff
                    else {
                        return false;
                    };
                    let VarKind::Column { entity, column, .. } = &ts.var(*var).kind else {
                        return false;
                    };
                    let key = format!("{}.{column}", ts.entity(*entity).id);
                    let slot = usize::from(params[usize::from(*param)]);
                    let held = ts.var(*var).domain.number(state.get(ts, *var, slot));
                    held.is_some_and(|n| self.unexplored(&key, n + k)) && raised.contains(&key)
                }),
                _ => false,
            })
    }

    /// Whether `act` adds a row to a call of `creates(..).many()` that only a mark on the parent
    /// shows to be over: another use case raised an event on it, or runs on it. The functions
    /// read no mark, and `execute` adds the rows before any other call can see the parent.
    fn past_its_call(&self, act: ActId, params: &[u8], state: &StateSlice) -> bool {
        use rdra_ish_core::lifecycle::{At, CmpOp, GuardWhy, Pred, Term};
        let ts = self.ts;
        let action = &ts.actions()[act.index()];
        let over = action.guards.iter().any(|g| match &g.pred {
            Pred::Cmp(
                Term::Slot {
                    var,
                    at: At::Param(p),
                },
                CmpOp::Eq,
                Term::Lit(v),
            ) if g.why == GuardWhy::AsCreated && reads_a_mark(ts, &g.pred) => {
                state.get(ts, *var, usize::from(params[usize::from(*p)])) != *v
            }
            _ => false,
        });
        let methods = self.domain.port.iter().flat_map(|p| &p.methods);
        let Some(m) = methods
            .into_iter()
            .find(|m| over && m.action == action.name)
        else {
            return false;
        };
        let fns: Vec<&FnDecl> = (self.domain.fns.iter())
            .filter(|f| f.action == action.name)
            .collect();
        let choice = |name: &str| self.refused_choice(m, fns[0], name);
        self.refusal_kind(m, &fns, action, params, state, &choice)
            .is_none()
    }

    /// The entities `act` creates a row of under a key over several columns, which may be that of a
    /// deleted row.
    fn creates_again(&self, act: ActId) -> impl Iterator<Item = EntId> + '_ {
        let params = self.ts.actions()[act.index()].params.iter();
        params
            .filter(|p| p.role == ParamRole::New)
            .map(|p| p.entity)
            .filter(|e| {
                let port = self.port_entity(&self.ts.entity(*e).id);
                port.is_some_and(|p| p.key.column().is_none())
            })
    }

    /// The run marks on the rows of entity `e`.
    fn run_marks(&self, e: EntId) -> impl Iterator<Item = VarId> + '_ {
        self.ts.var_ids().filter(
            move |v| matches!(&self.ts.var(*v).kind, VarKind::Run { entity, .. } if *entity == e),
        )
    }

    /// Whether `act` creates a row under a key over several columns while a run mark is on a deleted
    /// row of its entity. The key may be the same, and a service that finds the mark by it takes the
    /// use case for begun on the new row, where the model begins it anew.
    fn takes_a_mark(&self, act: ActId, state: &StateSlice) -> bool {
        let ts = self.ts;
        self.creates_again(act).any(|e| {
            (0..ts.slots(e)).any(|slot| {
                !state.is_present(ts, e, slot)
                    && self.run_marks(e).any(|v| state.get(ts, v, slot).0 > 0)
            })
        })
    }

    /// The bindings of `act` the model refuses in `state`: each binding of its params to rows
    /// (a created row on the lowest free slot, as BFS binds it, and never when there is none)
    /// that no move runs (`moves`). Those the traces do not try go to `untried` instead: every
    /// one of an action whose bindings pass `BINDINGS`, and those only a ceiling or the end of the
    /// clock refuses. A
    /// further row of a call that is over is left out: no service gets that call.
    fn refused_bindings(
        &self,
        act: ActId,
        state: &StateSlice,
        moves: &dyn Fn(&[u8]) -> bool,
        untried: &mut dyn FnMut(LeftOut, &[u8]),
    ) -> Vec<Box<[u8]>> {
        let ts = self.ts;
        let action = &ts.actions()[act.index()];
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
                            .is_none_or(|x| !self.key_resolves_parts(p.entity, x))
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
        let capped = bindings.len() > BINDINGS;
        bindings.retain(|params| {
            if moves(params) {
                return false;
            }
            // Past the top the model was checked at, a raised ceiling runs the addition: the
            // model's refusal is no refusal of the code.
            let why = if capped {
                LeftOut::Capped
            } else if self.past_raised_ceiling(action, params, state) {
                LeftOut::PastCeiling
            } else if self.past_the_clock(action, params, state) {
                LeftOut::PastClock
            } else {
                return self.names_its_rows(action, params, state)
                    && !self.past_its_call(act, params, state);
            };
            untried(why, params);
            false
        });
        bindings.into_iter().map(Vec::into).collect()
    }

    /// Whether each row written by its role is the one that the key names. No call gives another:
    /// the service reads the id from the row that holds it ([`PortMethod::passed`]).
    fn names_its_rows(
        &self,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        state: &StateSlice,
    ) -> bool {
        action.guards.iter().all(|g| {
            let rdra_ish_core::lifecycle::Pred::Cmp(
                rdra_ish_core::lifecycle::Term::Slot {
                    var,
                    at: rdra_ish_core::lifecycle::At::Param(c),
                },
                _,
                rdra_ish_core::lifecycle::Term::Index(rdra_ish_core::lifecycle::At::Param(q)),
            ) = &g.pred
            else {
                return true;
            };
            let [c, q] = [c, q].map(|p| usize::from(*p));
            let key = || state.get(self.ts, *var, usize::from(params[c]));
            g.why != rdra_ish_core::lifecycle::GuardWhy::Owner
                || !action.writes_by_role(q)
                || self.ts.var(*var).domain.slot(key()) == Some(params[q])
        })
    }

    /// The refused call of `act` at `params` in `state`, with the kind the functions refuse it
    /// with, or `-` when they would run it (the model refuses it for a mark, a raise, or a rule
    /// the service keeps outside them).
    fn refused_call(
        &self,
        port: &PortDecl,
        act: ActId,
        params: &[u8],
        state: &StateSlice,
    ) -> Refused {
        let action = &self.ts.actions()[act.index()];
        let m = (port.methods.iter().find(|m| m.action == action.name))
            .expect("a refused call is of an action of the port");
        let fns: Vec<&FnDecl> = (self.domain.fns.iter())
            .filter(|f| f.action == m.action)
            .collect();
        let first = fns[0];
        let (kind, conditions) = self
            .refusal_kind(m, &fns, action, params, state, &|name| {
                self.refused_choice(m, first, name)
            })
            .unwrap_or(("-", Vec::new()));
        Refused {
            kind,
            conditions,
            action: m.action.clone(),
            args: self.refused_args(
                m,
                first,
                action,
                params,
                &|e, slot| self.key(e, slot, state),
                Some(state),
            ),
        }
    }

    /// The calls that name a row that does not exist: one per action of `one_row` whose call
    /// names no run mark and no event, with `absent` for the id of its row, refused with
    /// `NotFound`.
    fn absent_refusals(&self, port: &PortDecl, one_row: &[String], absent: i64) -> Vec<Refused> {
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
        absent: i64,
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
                let Some(other) = self.absent_part(e, field, absent) else {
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

    /// The calls that create a row under the key of a row of `state`, where the caller gives the
    /// key (`chooses(UC, E.key)`): the functions run them, and the commit is refused, since a row
    /// has the id. The call gives values that pass the function's conditions, or `Rejected` would
    /// come before the commit. One per action still in `methods`; an action tried here leaves it,
    /// and so does one whose caller gives no key.
    fn taken_keys(&self, methods: &mut Vec<&PortMethod>, state: &StateSlice) -> Vec<Refused> {
        let ts = self.ts;
        let mut out = Vec::new();
        methods.retain(|m| {
            let Some(action) = ts.actions().iter().find(|a| a.name == m.action) else {
                return false;
            };
            let fns: Vec<&FnDecl> = (self.domain.fns.iter())
                .filter(|f| f.action == m.action)
                .collect();
            let Some(first) = fns.first() else {
                return false;
            };
            // A key over a foreign key names the parent the call binds, which may be another row.
            let gives = |e: EntId| {
                let ek = ts.entity(e).key;
                let key = &self.model.entities[ek].primary_key;
                key.iter().all(|c| self.model.column_fk(ek, c).is_none())
                    && (self.port_entity(&ts.entity(e).id))
                        .is_some_and(|p| p.key_given_in.contains(&first.usecase))
            };
            let given = |p: &Param| p.role == ParamRole::New && gives(p.entity);
            if !action.params.iter().any(given) {
                return false;
            }
            // Each param on a present row, and a new row beside the given one on a free slot.
            let mut params = Vec::new();
            for p in &action.params {
                let present = p.role != ParamRole::New || given(p);
                let slot =
                    (0..ts.slots(p.entity)).find(|s| state.is_present(ts, p.entity, *s) == present);
                let Some(slot) = slot else {
                    return true;
                };
                params.push(slot8(slot));
            }
            let Some(f) = self.runs(m, &fns, action, &params, state) else {
                return true;
            };
            let Some(given) = self.passing_inputs(f, action, &params, state) else {
                return true;
            };
            let key = |e: EntId, slot: usize| self.key(e, slot, state);
            let mut args = self.refused_args(m, first, action, &params, &key, Some(state));
            let inputs = args.len() - m.choices.len() - m.inputs.len();
            for (i, value) in given {
                let input = &f.inputs[i];
                let at = (m.inputs.iter().position(|x| x.name == input.name))
                    .expect("the method takes the inputs of its functions");
                args[inputs + at] = given_text(self.domain, &m.inputs[at].ty, &value);
            }
            out.push(Refused {
                kind: "NotEnabled",
                conditions: Vec::new(),
                action: m.action.clone(),
                args,
            });
            false
        });
        out
    }

    /// The calls that give a value the function refuses with `Rejected`: one just outside each
    /// end of a column's limit, one that the use case's `chooses` lines leave out, and, where the
    /// caller gives the amount of a sum (`sets(UC, E.col == E.col - New.amount)`), one more than
    /// the row holds, or than its ceiling leaves; and a version other than the row's. The model picks them all, so it counts the call
    /// as one that runs. Some per action still in `methods`; an action
    /// tried here leaves it, and so does one that has none to try in any state.
    fn value_misses(&self, methods: &mut Vec<&PortMethod>, state: &StateSlice) -> Vec<Refused> {
        let ts = self.ts;
        let mut out = Vec::new();
        methods.retain(|m| {
            let Some(action) = ts.actions().iter().find(|a| a.name == m.action) else {
                return false;
            };
            let fns: Vec<&FnDecl> = (self.domain.fns.iter())
                .filter(|f| f.action == m.action)
                .collect();
            let given = |f: &FnDecl| {
                (f.conditions.iter()).any(|c| {
                    given_amount(&c.expr).is_some()
                        || given_value(&c.expr).is_some()
                        || listed_input(&c.expr).is_some()
                }) || f.inputs.iter().any(|i| i.seen.is_some())
            };
            if !fns.iter().any(|f| given(f))
                || (fns.iter()).any(|f| !f.marks_in.is_empty() || f.event_in.is_some())
            {
                return false;
            }
            let slots: Option<Vec<Vec<u8>>> = (action.params.iter())
                .map(|p| {
                    let new = p.role == ParamRole::New;
                    let fit = (0..ts.slots(p.entity))
                        .filter(|s| state.is_present(ts, p.entity, *s) != new)
                        .map(slot8);
                    let fit: Vec<u8> = fit.take(if new { 1 } else { usize::MAX }).collect();
                    (!fit.is_empty()).then_some(fit)
                })
                .collect();
            let Some(slots) = slots else {
                return true;
            };
            let bindings: usize = slots.iter().map(Vec::len).product();
            for k in 0..bindings.min(BINDINGS) {
                let mut rest = k;
                let params: Vec<u8> = (slots.iter())
                    .map(|fit| {
                        let slot = fit[rest % fit.len()];
                        rest /= fit.len();
                        slot
                    })
                    .collect();
                let refused = self.value_misses_at(m, &fns, action, &params, state);
                if !refused.is_empty() {
                    out.extend(refused);
                    return false;
                }
            }
            true
        });
        out
    }

    /// [`Self::value_misses`] of `m` at `params`: none where the call is refused whatever the
    /// amount, or where the rows leave more than one function.
    fn value_misses_at(
        &self,
        m: &PortMethod,
        fns: &[&FnDecl],
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        state: &StateSlice,
    ) -> Vec<Refused> {
        let ts = self.ts;
        let first = fns[0];
        let Some(f) = self.runs(m, fns, action, params, state) else {
            return Vec::new();
        };
        let key = |e: EntId, slot: usize| self.key(e, slot, state);
        let args = self.refused_args(m, first, action, params, &key, Some(state));
        let mut out = self.limit_misses(m, f, action, params, state, &args);
        // A call whose caller saw another version of the row.
        out.extend(f.inputs.iter().enumerate().filter_map(|(i, input)| {
            let held = self.version(f, input.seen?, action, params);
            let at = m.inputs.iter().position(|x| x.name == input.name)?;
            let mut args = args.clone();
            let at = args.len() - m.choices.len() - m.inputs.len() + at;
            args[at] = (held + 1).to_string();
            let reads = |c: &&CondGuard| replay::reads_input(&c.expr, i);
            Some(Refused {
                kind: "Rejected",
                conditions: (f.conditions.iter().filter(reads))
                    .map(|c| c.id.clone())
                    .collect(),
                action: m.action.clone(),
                args,
            })
        }));
        out.extend((f.conditions.iter()).filter_map(|c| {
            let sum = given_amount(&c.expr)?;
            let p = f.rows[sum.row].param?;
            let var = column_var(ts, &ts.entity(action.params[p].entity).id, &sum.field.wire)?;
            let own = state.get(ts, var, usize::from(params[p]));
            let own = ts.var(var).domain.number(own)?;
            let over = sum.past(own)?;
            let name = &f.inputs[sum.input].name;
            let at = m.inputs.iter().position(|i| i.name == *name)?;
            let mut args = args.clone();
            args[f.rows.len() + at] = over.to_string();
            Some(Refused {
                kind: "Rejected",
                conditions: vec![c.id.clone()],
                action: m.action.clone(),
                args,
            })
        }));
        out
    }

    /// The calls of `f` at `params` that give one input a value just outside the limit of a
    /// column it is written to, or one the use case's `chooses` lines do not list, and every other
    /// one a value no condition refuses. `args` are [`Self::refused_args`].
    fn limit_misses(
        &self,
        m: &PortMethod,
        f: &FnDecl,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        state: &StateSlice,
        args: &[String],
    ) -> Vec<Refused> {
        let limited = |i: usize| {
            (f.conditions.iter()).filter_map(move |c| {
                let (input, ty, column) = given_value(&c.expr)?;
                (input == i).then_some((ty, &column.limit, &c.id))
            })
        };
        let listed = f.inputs.iter().any(|i| !i.listed.is_empty());
        if !listed && (0..f.inputs.len()).all(|i| limited(i).next().is_none()) {
            return Vec::new();
        }
        let Some(passing) = self.passing_inputs(f, action, params, state) else {
            return Vec::new();
        };
        let at = |i: usize| {
            let k = m.inputs.iter().position(|x| x.name == f.inputs[i].name)?;
            Some(args.len() - m.choices.len() - m.inputs.len() + k)
        };
        let mut args = args.to_vec();
        for (i, value) in passing {
            if let (Some(at), InputType::Value(ty)) = (at(i), &f.inputs[i].ty) {
                args[at] = given_text(self.domain, ty, &value);
            }
        }
        let mut out = Vec::new();
        for (i, input) in f.inputs.iter().enumerate() {
            let Some(at) = at(i) else {
                continue;
            };
            let mut tried = BTreeSet::new();
            for (ty, limit, _) in limited(i) {
                let all = input.limit.as_ref();
                let limit = all.map_or_else(|| limit.clone(), |all| limit.within(all));
                tried.extend(limit.misses(&FieldType::Scalar(ty)));
            }
            if let (false, InputType::Value(FieldType::Enum(name))) =
                (input.listed.is_empty(), &input.ty)
            {
                let declared = self.domain.enums.iter().find(|e| e.name == *name);
                let values = declared.into_iter().flat_map(|e| &e.values);
                let other = values.map(|v| &v.wire).find(|v| !input.listed.contains(v));
                out.extend(other.map(|other| {
                    let mut args = args.clone();
                    args[at] = other.clone();
                    Refused {
                        kind: "Rejected",
                        conditions: (f.conditions.iter())
                            .filter(|c| listed_input(&c.expr) == Some(i))
                            .map(|c| c.id.clone())
                            .collect(),
                        action: m.action.clone(),
                        args,
                    }
                }));
            }
            for value in tried {
                let conditions = limited(i)
                    .filter(|(_, limit, _)| !limit.takes(&value))
                    .map(|(.., id)| id.clone())
                    .collect();
                let mut args = args.clone();
                args[at] = value;
                out.push(Refused {
                    kind: "Rejected",
                    conditions,
                    action: m.action.clone(),
                    args,
                });
            }
        }
        out
    }

    /// The function a call of `m` at `params` with the choices of [`Self::refused_choice`] runs,
    /// unless a condition refuses a value the call gives; `None` where the call is refused
    /// whatever it gives, or where the rows leave more than one function.
    fn runs<'f>(
        &self,
        m: &PortMethod,
        fns: &[&'f FnDecl],
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        state: &StateSlice,
    ) -> Option<&'f FnDecl> {
        let choice = |name: &str| self.refused_choice(m, fns[0], name);
        let mut runs = (fns.iter()).filter(|f| {
            let kind = self.refusal_kind(m, &[**f], action, params, state, &choice);
            (f.chosen.iter()).all(|c| choice(&f.choice_name(c)) == c.value.wire) && kind.is_none()
        });
        match (runs.next(), runs.next()) {
            (Some(f), None) => Some(f),
            _ => None,
        }
    }

    /// The values a call of `f` at `params` in `state` gives the inputs its conditions read,
    /// each by its number in `f`, so that no condition refuses the call: the values the traces
    /// give by default where those pass. `None` when [`GIVEN`] tries find none.
    fn passing_inputs(
        &self,
        f: &FnDecl,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        state: &StateSlice,
    ) -> Option<Vec<(usize, Given)>> {
        let mut read = Vec::new();
        for (i, input) in f.inputs.iter().enumerate() {
            // The time and a created row's id are the state's, not the caller's to pick.
            if f.clock() == Some(i)
                || input.seen.is_some()
                || self.created_by(f, i, action, params).is_some()
                || !(f.conditions.iter()).any(|c| replay::reads_input(&c.expr, i))
            {
                continue;
            }
            read.push((i, self.given_values(input)?));
        }
        let mut rows = self.rows(f, action, params, state);
        let mut picked = Vec::new();
        let mut tries = GIVEN;
        pick_passing(f, &mut rows, &read, &mut picked, &mut tries).then_some(picked)
    }

    /// The values the traces may give `input`, that of [`default_input`] first; `None` for an
    /// input that is no value.
    fn given_values(&self, input: &FnInput) -> Option<Vec<Given>> {
        let InputType::Value(ty) = &input.ty else {
            return None;
        };
        let null = input.nullable.then_some(Given::Null);
        let values: Vec<Given> = match ty {
            _ if !input.marks.is_empty() => {
                let marks = input.marks.iter().copied().map(Given::Number);
                return Some(marks.chain(null).collect());
            }
            FieldType::Scalar(
                Scalar::Int | Scalar::Money | Scalar::Decimal | Scalar::Date | Scalar::DateTime,
            ) => {
                let taken = |n: &i64| {
                    (input.limit.as_ref()).is_none_or(|limit| limit.takes(&n.to_string()))
                };
                let numbers: Vec<Given> = (self.ts.ints().iter())
                    .filter(taken)
                    .map(Given::Number)
                    .collect();
                if numbers.is_empty() {
                    let text = default_value(self.domain, ty);
                    vec![Given::Text(fit(&input.limit, ty, text, 0))]
                } else {
                    numbers
                }
            }
            FieldType::Scalar(Scalar::Bool) => [false, true].map(Given::Bool).to_vec(),
            FieldType::Enum(name) => (self.domain.enums.iter())
                .find(|e| e.name == *name)?
                .values
                .iter()
                .map(|v| Given::Text(v.wire.clone()))
                .collect(),
            FieldType::Scalar(Scalar::String) | FieldType::Id(_) => {
                let text = default_value(self.domain, ty);
                vec![Given::Text(fit(&input.limit, ty, text, 0))]
            }
        };
        Some(null.into_iter().chain(values).collect())
    }

    /// The rows `f` takes at `params` in `state`, as its conditions read them.
    fn rows<'s>(
        &'s self,
        f: &FnDecl,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        state: &'s StateSlice,
    ) -> Rows<'s> {
        let bound = (f.rows.iter()).map(|r| {
            let p = r.param.expect("a function row binds a param");
            let entity = self.ts.entity(action.params[p].entity).id.clone();
            (entity, usize::from(params[p]))
        });
        let elems = f.elems.iter().map(|x| x.entity.clone()).collect();
        let mut rows = Rows::new(self.ts, self.model, state, bound.collect(), elems)
            .calculating(&f.locals)
            .dating(&f.dates)
            .changing(&f.each);
        for (i, input) in f.inputs.iter().enumerate() {
            if let Some(r) = input.seen {
                rows.see(r, i, self.version(f, r, action, params));
            }
        }
        rows
    }

    /// The version that row `r` of `f` holds at `params` in the trace being written.
    fn version(
        &self,
        f: &FnDecl,
        r: usize,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
    ) -> i64 {
        let p = f.rows[r].param.expect("a function row binds a param");
        let row = (action.params[p].entity, usize::from(params[p]));
        locked(&self.versions).get(&row).copied().unwrap_or(1)
    }

    /// Starts a trace at `state` with the versions that `rows`, its seed's `R` lines, hold.
    fn see_versions(&self, rows: &[String], state: &StateSlice) {
        let mut versions = locked(&self.versions);
        versions.clear();
        for row in rows {
            let mut words = row.split(' ');
            let port = words.next().and_then(|entity| self.port_entity(entity));
            let Some(port) = port else { continue };
            let texts: Vec<&str> = words.collect();
            let text = |wire: &str| {
                let at = port.columns.iter().position(|c| c.wire == wire)?;
                texts.get(at).copied()
            };
            let version = self.version_column(&port.entity).and_then(text);
            let Some(version) = version.and_then(|v| v.parse().ok()) else {
                continue;
            };
            let key: Option<Vec<&str>> = port.key.parts.iter().map(|k| text(&k.wire)).collect();
            let (Some(key), Some(e)) = (key, self.entity(&port.entity)) else {
                continue;
            };
            let key = key.join(",");
            let mut slots = 0..self.ts.slots(e);
            if let Some(slot) =
                slots.find(|s| state.is_present(self.ts, e, *s) && self.key(e, *s, state) == key)
            {
                versions.insert((e, slot), version);
            }
        }
    }

    /// Keeps the version each row holds after `f` ran at `params` in `pre`.
    fn advance(
        &self,
        f: &FnDecl,
        action: &rdra_ish_core::lifecycle::Action,
        params: &[u8],
        pre: &StateSlice,
    ) {
        let own = f.outputs.iter().filter_map(|o| match &o.kind {
            OutKind::Row { fields, .. } => Some((
                action.params[o.param].entity,
                usize::from(params[o.param]),
                fields,
            )),
            OutKind::Deleted { .. } => None,
        });
        let rows = self.rows(f, action, params, pre);
        let of_lists = f
            .each
            .iter()
            .flat_map(|each| each.lists())
            .flat_map(|list| {
                let entity = &f.row(list.elem).entity;
                let e = self
                    .entity(entity)
                    .expect("the system has the rows of a list");
                let slots = rows.changed(list).unwrap_or_default().into_iter();
                slots.map(move |slot| (e, slot, &list.writes))
            });
        for (e, slot, fields) in own.chain(of_lists) {
            let Some(version) = self.version_column(&self.ts.entity(e).id) else {
                continue;
            };
            let Some((_, assigned)) = fields.iter().find(|(f, _)| f.wire == version) else {
                continue;
            };
            let mut versions = locked(&self.versions);
            let held = versions.entry((e, slot)).or_insert(1);
            match assigned {
                super::ir::Assigned::Lit {
                    lit: Lit::Int(n), ..
                } => *held = *n,
                super::ir::Assigned::Sum { k, .. } => *held += k,
                _ => {}
            }
        }
    }

    /// The `@version` column of `entity`.
    fn version_column(&self, entity: &str) -> Option<&'a str> {
        let (_, entity) = self.model.entities.iter().find(|(_, e)| e.id == entity)?;
        let version = entity.columns.iter().find(|c| c.is_version)?;
        Some(&version.name)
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
                args.push(mark_text(self.domain, &input.ty, now));
                continue;
            }
            let given = first.inputs.iter().position(|i| i.name == input.name);
            if let Some(r) = given.and_then(|i| first.inputs[i].seen) {
                args.push(self.version(first, r, action, params).to_string());
                continue;
            }
            let created = given.and_then(|i| self.created_by(first, i, action, params));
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
            let e = action.params[o.param].entity;
            let port = self.port_entity(&self.ts.entity(e).id)?;
            let slot = usize::from(params[o.param]);
            fields
                .iter()
                .find(|(target, assigned)| {
                    port.key.has(&target.wire)
                        && !self.key_is_value(e, port)
                        && (port.key.column().is_some()
                            || matches!(target.ty, FieldType::Scalar(Scalar::Int | Scalar::String)))
                        && matches!(assigned, super::ir::Assigned::Input { input: k, .. } if *k == i)
                })
                .map(|(target, _)| match port.key.column() {
                    Some(_) => self.id(e, slot),
                    None => port.ids_in(&target.wire).at(slot),
                })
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
        let rows = self.rows(fns[0], action, params, state);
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
                let rows = self.rows(f, action, params, state);
                if !self.links_hold(f, action, params, state) || !rows.checks_pass(f) {
                    Some(("InvalidArgument", Vec::new()))
                } else if !rows.distinct(f) {
                    Some(("NotEnabled", Vec::new()))
                } else if !rows.allows(f) {
                    let failed = rows.failed(f).into_iter().map(|c| c.id.clone()).collect();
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

/// Gives the inputs of `read` past `picked` the first values no condition of `f` refuses on
/// `rows`, trying at most `tries` values: whether there are some.
fn pick_passing(
    f: &FnDecl,
    rows: &mut Rows<'_>,
    read: &[(usize, Vec<Given>)],
    picked: &mut Vec<(usize, Given)>,
    tries: &mut usize,
) -> bool {
    let Some((i, values)) = read.get(picked.len()) else {
        return true;
    };
    for value in values {
        if *tries == 0 {
            break;
        }
        *tries -= 1;
        rows.give(*i, Some(value.clone()));
        // A condition that also reads an input not given yet refuses nothing so far.
        if rows.allows(f) {
            picked.push((*i, value.clone()));
            if pick_passing(f, rows, read, picked, tries) {
                return true;
            }
            picked.pop();
        }
    }
    rows.give(*i, None);
    false
}

/// `value` of a type `ty`, as the traces spell it.
fn given_text(domain: &DomainModel, ty: &FieldType, value: &Given) -> String {
    match value {
        Given::Null => "~".to_string(),
        Given::Number(n) if is_time(domain, ty) => mark_text(domain, ty, *n),
        Given::Number(n) => n.to_string(),
        Given::Bool(b) => b.to_string(),
        Given::Text(text) => text.clone(),
    }
}

/// A sum whose amount the caller gives.
struct GivenAmount<'e> {
    row: usize,
    field: &'e Field,
    input: usize,
    /// Whether the step takes the amount from the field.
    minus: bool,
    /// The end of the column's range the sum goes toward.
    end: i64,
}

/// The number `term` is worth, arithmetic calculated over what `read` says its leaves hold.
fn number(
    term: &rdra_ish_core::lifecycle::Term,
    read: &dyn Fn(&rdra_ish_core::lifecycle::Term) -> Option<i64>,
) -> Option<i64> {
    match term {
        rdra_ish_core::lifecycle::Term::Arith(a) => Some(eval::calculate(
            a.op,
            number(&a.lhs, read)?,
            number(&a.rhs, read)?,
        )),
        leaf => read(leaf),
    }
}

impl GivenAmount<'_> {
    /// The least amount that takes a field that holds `own` past the end; `None` for one that
    /// not every language holds.
    fn past(&self, own: i64) -> Option<i64> {
        let left = if self.minus {
            own.checked_sub(self.end)?
        } else {
            self.end.checked_sub(own)?
        };
        Some(left.checked_add(1)?).filter(|n| *n <= LARGEST_INT)
    }
}

/// The input the condition `expr` holds to a column's limit, with its type and the column.
fn given_value(expr: &Expr) -> Option<(usize, Scalar, &super::limit::ColumnLimit)> {
    match expr {
        Expr::Takes {
            value: super::ir::Operand::Input { input, .. },
            ty,
            column,
            ..
        } => Some((*input, *ty, column)),
        _ => None,
    }
}

/// The input the condition `expr` holds to the values its use case lists
/// (`ActionCx::choice_conditions`).
fn listed_input(expr: &Expr) -> Option<usize> {
    let Expr::Or(values) = expr else { return None };
    let of = |e: &Expr| match e {
        Expr::InputEnumEq { input, .. } => Some(*input),
        _ => None,
    };
    let input = of(values.first()?)?;
    (values.iter().all(|e| of(e) == Some(input))).then_some(input)
}

/// The sum of the condition `expr` whose amount the caller gives.
fn given_amount(expr: &Expr) -> Option<GivenAmount<'_>> {
    match expr {
        Expr::Amount {
            base: Amount::Field { row, field },
            amount: Amount::Input(input),
            ceiling,
            ..
        } => Some(GivenAmount {
            row: *row,
            field,
            input: *input,
            minus: ceiling.is_none(),
            end: ceiling.as_ref().map_or(0, Ceiling::value),
        }),
        Expr::SumTaken {
            base: Amount::Field { row, field },
            add:
                Addend::Amount {
                    amount: Amount::Input(input),
                    minus,
                    ..
                },
            column,
        } => {
            let (min, max) = column.limit.ints();
            Some(GivenAmount {
                row: *row,
                field,
                input: *input,
                minus: *minus,
                end: if *minus { min } else { max },
            })
        }
        _ => None,
    }
}

/// The most traces seeded at a reached state.
const SEEDED: usize = 16;

/// A call to make from a state seeded as it is: the state, the call, and what it leaves.
type Seeded = (State, ActId, Box<[u8]>, State);

/// The most bindings of one method a state's refusals try.
const BINDINGS: usize = 64;

/// The most values tried for the inputs of one call ([`Cx::passing_inputs`]).
const GIVEN: usize = 4096;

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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Untried {
    /// A method with more bindings in a state than the traces try.
    pub capped: usize,
    /// A call the model refuses only past the top of its Int range, on a column whose ceiling
    /// `[code.ceilings]` raises, or whose `@range` goes on: the code runs it, so it is no refusal to try, and `total`
    /// leaves it out.
    pub past_ceiling: usize,
    /// A call the model refuses since a date it writes is before the first mark of the clock or
    /// past the last: no refusal of the code either.
    pub past_clock: usize,
}

/// Why the traces do not try a refusal of the model ([`Untried`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LeftOut {
    PastCeiling,
    Capped,
    PastClock,
}

impl Untried {
    /// Every untried refusal of the code.
    pub fn total(&self) -> usize {
        self.capped
    }
}

fn default_input(domain: &DomainModel, input: &PortInput) -> String {
    if let Some(mark) = input.marks.first() {
        return mark_text(domain, &input.ty, *mark);
    }
    if input.nullable {
        "~".to_string()
    } else if let Some(listed) = input.listed.first() {
        listed.clone()
    } else {
        fit(&input.limit, &input.ty, default_value(domain, &input.ty), 0)
    }
}

/// `text`, the `k`-th sample of a value of type `ty`, or another where `limit` leaves it out.
fn fit(limit: &Option<Limit>, ty: &FieldType, text: String, k: usize) -> String {
    match limit {
        Some(limit) => limit.fit(ty, text, k),
        None => text,
    }
}

/// What meets both limits; `None` where neither column has one.
fn both(a: Option<Limit>, b: Option<&Limit>) -> Option<Limit> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.and(b)),
        (a, b) => a.or_else(|| b.cloned()),
    }
}

/// Narrows the limit of each column of the port to what every column a use case copies it to
/// takes, and every column written with the same input: the rows and the inputs of the tests
/// then hold values each call may write.
fn narrow_limits(domain: &DomainModel, port: &mut PortDecl) {
    let entity_of = |port: &PortDecl, ty: &str| {
        (port.entities.iter()).position(|e| super::ts_pbt::is_type_of(domain, e, ty))
    };
    // A copy of a copy takes a pass each.
    for _ in 0..port.entities.len() {
        let mut narrowed = false;
        for f in &domain.fns {
            for o in &f.outputs {
                let OutKind::Row { ty, fields, .. } = &o.kind else {
                    continue;
                };
                let Some(to) = entity_of(port, ty) else {
                    continue;
                };
                for (target, assigned) in fields {
                    let (e, wire, limit) = match assigned {
                        Assigned::Input { input, .. } => {
                            (Some(to), &target.wire, f.inputs[*input].limit.clone())
                        }
                        Assigned::From { row, field, .. } => {
                            let from =
                                (port.entities.iter()).position(|e| e.entity == f.row(*row).entity);
                            let limit = (port.entities[to].columns.iter())
                                .find(|c| c.wire == target.wire)
                                .and_then(|c| c.limit.clone());
                            (from, &field.wire, limit)
                        }
                        _ => continue,
                    };
                    let (Some(e), Some(limit)) = (e, limit) else {
                        continue;
                    };
                    let column = port.entities[e]
                        .columns
                        .iter_mut()
                        .find(|c| c.wire == *wire);
                    if let Some(column) = column {
                        let next = both(column.limit.clone(), Some(&limit));
                        narrowed |= next != column.limit;
                        column.limit = next;
                    }
                }
            }
        }
        if !narrowed {
            break;
        }
    }
}

/// The `k`-th value of a type the model leaves open: for `k > 0` another than
/// [`default_value`]'s, where the type has another.
/// A slot of an entity as a `u8`: an entity has at most 255 slots (`Bounds::instances` is a
/// `NonZeroU8`).
/// Whether a column of type `ty` holds a mark of the model's clock.
fn is_time(domain: &DomainModel, ty: &FieldType) -> bool {
    matches!(domain.scalar(ty), Some(Scalar::Date | Scalar::DateTime))
}

/// The date that stands for mark `n` of the model's clock in the traces ([`Calendar`]): day `n`
/// after 2026-01-01 in a model that writes no length of time.
///
/// [`Calendar`]: super::ir::Calendar
pub(super) fn mark_text(domain: &DomainModel, ty: &FieldType, n: i64) -> String {
    let start = match domain.scalar(ty) {
        Some(Scalar::DateTime) => "2026-01-01T00:00:00Z",
        _ => "2026-01-01",
    };
    moved(start, domain.calendar.minutes(n)).unwrap_or_else(|| start.to_string())
}

fn slot8(s: usize) -> u8 {
    u8::try_from(s).expect("an entity has at most 255 slots")
}

pub(super) fn fuzzed(
    domain: &DomainModel,
    ty: &FieldType,
    limit: &Option<Limit>,
    k: usize,
) -> String {
    let day = 1 + k % 28;
    let text = match ty {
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
    };
    fit(limit, ty, text, k)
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
