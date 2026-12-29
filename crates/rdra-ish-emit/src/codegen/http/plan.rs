//! Where the values of a call go in the request of its API.

use std::collections::BTreeSet;

use rdra_ish_core::SemanticModel;

use super::super::api_ir::{ApiBoundaryModel, ApiDecl, DtoDecl};
use super::super::ir::{
    ArgCheck, Assigned, DomainModel, FnDecl, OutKind, PortDecl, PortMethod, RowParam,
};
use super::answer::{self, Said};
use super::is_row_type;

/// What the check does with an argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Goes {
    /// Into the request.
    Sent,
    /// To the service beside the request: the key of a row that the caller does not name.
    Left,
    /// Nowhere: the row is the parent of another row of the call.
    Follows,
    /// Nowhere: every function writes the one value.
    Fixed,
    /// The current time.
    Clock,
    /// Nowhere: the service picks the value.
    Own,
}

/// A place in the request, by its position in the DTO or among the parameters of the path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Field(usize),
    Param(usize),
}

/// The part of an argument that a place takes: a key over several columns has one per column.
pub(super) type Part = (usize, usize);

/// How an API carries the calls of its use case.
#[derive(Debug)]
pub(super) struct Plan<'a> {
    pub api: &'a ApiDecl,
    pub method: &'a PortMethod,
    pub request: Option<&'a DtoDecl>,
    /// Per argument of the method: its name, and what the check does with it.
    pub args: Vec<(String, Goes)>,
    /// Per field of the request; `None` for one that is left out.
    pub fields: Vec<Option<Part>>,
    /// Per parameter of the path.
    pub params: Vec<Part>,
    /// The first actor that performs the use case.
    pub caller: Option<String>,
    /// What the body of the response says of the rows.
    pub said: Vec<Said>,
    /// The fields of the response that the check does not compare.
    pub unsaid: Vec<String>,
}

/// The first of what keeps an API from being called, and the fields of its request that the check
/// leaves out.
pub(super) type Planned<'a> = (Result<Plan<'a>, String>, Vec<String>);

/// A column an argument is stored in, or the key column it names a row by, and the part.
struct Column {
    entity: String,
    name: String,
    part: usize,
}

pub(super) fn plan<'a>(
    model: &SemanticModel,
    domain: &'a DomainModel,
    port: &'a PortDecl,
    boundary: &'a ApiBoundaryModel,
    api: &'a ApiDecl,
) -> Planned<'a> {
    let mut omitted = Vec::new();
    let planned = plan_api(model, domain, port, boundary, api, &mut omitted);
    (planned, omitted)
}

fn plan_api<'a>(
    model: &SemanticModel,
    domain: &'a DomainModel,
    port: &'a PortDecl,
    boundary: &'a ApiBoundaryModel,
    api: &'a ApiDecl,
    omitted: &mut Vec<String>,
) -> Result<Plan<'a>, String> {
    let usecase = match api.usecases.as_slice() {
        [one] => one,
        [] => return Err("no use case invokes it".to_string()),
        several => {
            return Err(format!(
                "several use cases invoke it: {}",
                several.join(", ")
            ))
        }
    };
    let same: Vec<&str> = (boundary.apis.iter())
        .filter(|other| other.id != api.id && other.usecases.contains(usecase))
        .map(|other| other.id.as_str())
        .collect();
    if !same.is_empty() {
        return Err(format!("{usecase} invokes {} too", same.join(", ")));
    }
    let methods: Vec<&PortMethod> = (port.methods.iter())
        .filter(|m| m.usecase == *usecase)
        .collect();
    let method = match methods.as_slice() {
        [] => {
            return Err(format!(
                "the port has no function for {usecase}: it changes no row, or codegen left it out"
            ))
        }
        [one] => *one,
        steps if steps.iter().any(|m| m.adds.is_some()) => {
            return Err(format!("{usecase} creates several rows in one call"))
        }
        _ => return Err(format!("{usecase} runs in several steps")),
    };
    if !method.marks.is_empty() || method.event.is_some() {
        return Err(format!(
            "{usecase} goes on from an event or an earlier step"
        ));
    }
    let request = match api.request.as_slice() {
        [] => None,
        [one] => boundary.dtos.iter().find(|d| d.name == *one),
        several => return Err(format!("it takes one of {}", several.join(", "))),
    };
    if let Some(list) = (request.iter().flat_map(|d| &d.lists)).find(|l| !l.nullable) {
        return Err(format!(
            "the check sends no list yet, and its request has {}",
            list.wire
        ));
    }

    let fns: Vec<&FnDecl> = (domain.fns.iter())
        .filter(|f| f.action == method.action)
        .collect();
    let columns = columns_of(domain, port, method, &fns);
    let mut places: Vec<(Place, String, String)> = Vec::new();
    if let Some(dto) = request {
        for m in &model.dto_mappings {
            let field = (model.dtos[m.dto].id == dto.id)
                .then(|| dto.fields.iter().position(|f| f.field.wire == m.field))
                .flatten();
            if let Some(i) = field {
                let entity = model.entities[m.entity].id.clone();
                places.push((Place::Field(i), entity, m.column.clone()));
            }
        }
    }
    for m in &model.path_mappings {
        let param = (model.apis[m.api].id == api.id)
            .then(|| api.path_params.iter().position(|p| p.name == m.param))
            .flatten();
        if let Some(i) = param {
            let entity = model.entities[m.entity].id.clone();
            places.push((Place::Param(i), entity, m.column.clone()));
        }
    }

    let names: Vec<String> = method.args().map(|a| a.name().to_string()).collect();
    let takers = |entity: &str, column: &str| -> Vec<Part> {
        let mut parts = Vec::new();
        for (i, of) in columns.iter().enumerate() {
            let at = of.iter().find(|c| c.entity == entity && c.name == column);
            parts.extend(at.map(|c| (i, c.part)));
        }
        parts
    };
    let mut given: Vec<(Place, Vec<Part>)> = (places.iter())
        .map(|(place, entity, column)| (*place, takers(entity, column)))
        .collect();
    // Of two rows of one entity, the one that a foreign key places elsewhere is not the one here.
    let placed: BTreeSet<Part> = (given.iter())
        .filter_map(|(_, parts)| match parts.as_slice() {
            [one] => Some(*one),
            _ => None,
        })
        .collect();
    for (_, parts) in &mut given {
        if parts.len() > 1 {
            parts.retain(|p| !placed.contains(p));
        }
    }
    let part_of = |place: Place| -> Result<Option<Part>, String> {
        match given
            .iter()
            .find(|(p, _)| *p == place)
            .map(|(_, p)| p.as_slice())
        {
            None | Some([]) => Ok(None),
            Some([one]) => Ok(Some(*one)),
            Some(several) => {
                let names: Vec<&str> = several.iter().map(|(i, _)| names[*i].as_str()).collect();
                Err(names.join(" or "))
            }
        }
    };
    let mapped = |place: Place| {
        (places.iter().find(|(p, ..)| *p == place)).map(|(_, e, c)| format!("{e}.{c}"))
    };
    let missing = |owner: &str, name: &str, place: Place| match mapped(place) {
        Some(column) => {
            format!("{usecase} takes no value for {column}, which {owner}.{name} maps to")
        }
        None => format!(
            "add maps_field({owner}.{name}, {})",
            suggested(port, &columns, name)
        ),
    };
    let ambiguous = |owner: &str, name: &str, which: String| {
        format!("{owner}.{name} may be {which}: map it to the foreign key that holds it")
    };

    let mut params = Vec::new();
    for (i, param) in api.path_params.iter().enumerate() {
        let place = Place::Param(i);
        match part_of(place) {
            Ok(Some(part)) => params.push(part),
            Ok(None) => return Err(missing(&api.id, &param.name, place)),
            Err(which) => return Err(ambiguous(&api.id, &param.name, which)),
        }
    }
    let mut fields = Vec::new();
    if let Some(dto) = request {
        for (i, field) in dto.fields.iter().enumerate() {
            let (name, place) = (&field.field.wire, Place::Field(i));
            match part_of(place) {
                Ok(Some(part)) => fields.push(Some(part)),
                Ok(None) if field.field.nullable => {
                    omitted.push(format!("{}.{name}", dto.id));
                    fields.push(None);
                }
                Ok(None) => return Err(missing(&dto.id, name, place)),
                Err(which) => return Err(ambiguous(&dto.id, name, which)),
            }
        }
        omitted.extend(dto.lists.iter().map(|l| format!("{}.{}", dto.id, l.wire)));
    }

    let sent = |i: usize| {
        let parts = columns[i].iter().map(|c| c.part).max().unwrap_or(0);
        let has = |part| params.contains(&(i, part)) || fields.contains(&Some((i, part)));
        (0..=parts).all(has)
    };
    let mut args = Vec::new();
    for (i, name) in names.into_iter().enumerate() {
        let input = i.checked_sub(method.rows.len());
        let choice = input.and_then(|k| k.checked_sub(method.inputs.len()));
        let goes = if sent(i) {
            Goes::Sent
        } else if let Some(k) = choice {
            let of = |f: &FnDecl| {
                let chosen = f
                    .chosen
                    .iter()
                    .find(|c| f.choice_name(c) == method.choices[k].name);
                chosen.map(|c| c.value.wire.clone())
            };
            let targets: BTreeSet<_> = fns.iter().map(|f| of(f)).collect();
            if targets.len() > 1 {
                return Err(format!(
                    "nothing in its request says which {} to take: map a field to it",
                    method.choices[k].name
                ));
            }
            Goes::Fixed
        } else if let Some(k) = input {
            match method.inputs[k].clock {
                true => Goes::Clock,
                false => Goes::Own,
            }
        } else if follows(&fns, i) {
            Goes::Follows
        } else {
            Goes::Left
        };
        args.push((name, goes));
    }
    let caller = (port.contracts.iter())
        .find(|c| c.usecase == *usecase)
        .and_then(|c| c.caller.as_ref())
        .and_then(|c| c.actors.first())
        .map(|i| domain.capabilities[*i].actor.clone());
    let (said, unsaid) = answer::said(model, domain, port, boundary, api, &fns);
    Ok(Plan {
        api,
        method,
        request,
        args,
        fields,
        params,
        caller,
        said,
        unsaid,
    })
}

/// Whether every function finds the row `r` as the parent of another row it loads.
fn follows(fns: &[&FnDecl], r: usize) -> bool {
    fns.iter().all(|f| {
        (f.checks.iter()).any(
            |c| matches!(c, ArgCheck::Link { child, parent, .. } if *parent == r && *child != r),
        )
    })
}

/// Per argument of `method`, the columns that say what it is.
fn columns_of(
    domain: &DomainModel,
    port: &PortDecl,
    method: &PortMethod,
    fns: &[&FnDecl],
) -> Vec<Vec<Column>> {
    let mut out: Vec<Vec<Column>> = Vec::new();
    let key_of = |row: &RowParam| {
        (port.entities.iter())
            .find(|e| e.entity == row.entity)
            .map(|e| &e.key.parts)
    };
    let written = |assigned: &dyn Fn(&FnDecl, &Assigned) -> Option<usize>| -> Vec<Column> {
        let mut columns: Vec<Column> = Vec::new();
        for f in fns {
            for o in &f.outputs {
                let OutKind::Row { ty, fields, .. } = &o.kind else {
                    continue;
                };
                let Some(e) = port.entities.iter().find(|e| is_row_type(domain, e, ty)) else {
                    continue;
                };
                for (target, a) in fields {
                    let Some(part) = assigned(f, a) else { continue };
                    let known = |c: &Column| c.entity == e.entity && c.name == target.wire;
                    if !columns.iter().any(known) {
                        columns.push(Column {
                            entity: e.entity.clone(),
                            name: target.wire.clone(),
                            part,
                        });
                    }
                }
            }
        }
        columns
    };
    for (r, row) in fns[0].rows.iter().enumerate() {
        let parts = key_of(row);
        let of_parent = |_: &FnDecl, a: &Assigned| match a {
            Assigned::ParentId { row, field, .. } if *row == r => {
                parts?.iter().position(|p| p.wire == field.wire)
            }
            _ => None,
        };
        // The foreign key first: it tells two rows of one entity apart.
        let mut columns = written(&of_parent);
        columns.extend(
            (parts.into_iter().flatten().enumerate()).map(|(part, p)| Column {
                entity: row.entity.clone(),
                name: p.wire.clone(),
                part,
            }),
        );
        out.push(columns);
    }
    for input in &method.inputs {
        out.push(written(&|f, a| match a {
            Assigned::Input { input: i, .. } if f.inputs[*i].name == input.name => Some(0),
            _ => None,
        }));
    }
    for choice in &method.choices {
        let mut columns = Vec::new();
        for f in fns {
            for c in f.chosen.iter().filter(|c| f.choice_name(c) == choice.name) {
                let row = f.row(c.row);
                let tag = row.state.as_ref().map(|(tag, _)| tag.clone());
                columns.extend((c.column.clone().or(tag)).map(|name| Column {
                    entity: row.entity.clone(),
                    name,
                    part: 0,
                }));
            }
        }
        out.push(columns);
    }
    out
}

/// The column that a field or a parameter `name` may map to: one of the call that has its name.
fn suggested(port: &PortDecl, columns: &[Vec<Column>], name: &str) -> String {
    let named = |c: &&Column| {
        let entity = super::super::snake(&c.entity);
        c.name == name || format!("{entity}_{}", c.name) == name
    };
    let mut all = columns.iter().flatten();
    match all.find(named) {
        Some(c) => format!("{}.{}", c.entity, c.name),
        None => {
            let entity = columns.iter().flatten().next().map(|c| c.entity.as_str());
            let first = port.entities.first().map(|e| e.entity.as_str());
            format!("{}.<column>", entity.or(first).unwrap_or("<Entity>"))
        }
    }
}
