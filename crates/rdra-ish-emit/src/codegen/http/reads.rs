//! The lists (docs/design/http-check-reads.md): a `GET` for each API that a `reads` with a shape
//! belongs to, on rows made for it, with the items that the model says it holds.

use std::collections::BTreeSet;

use rdra_ish_core::model::{EntityKey, ForeignKey, ModelColumn, NodeRef, Query};
use rdra_ish_core::{actors_for_usecase, SemanticModel};

use super::super::api_ir::{ApiBoundaryModel, ApiDecl, DtoDecl};
use super::super::ir::PortDecl;
use super::super::service::reads_check::{listed, parent, Listed, Listing, RowRule};
use super::machine::{key_text, Machine, Row, NULL};
use super::{answer, encoded, takes, walk};
use crate::sql::{DeclaredRead, Unique};

/// The most rounds of parents of parents.
const GENERATIONS: usize = 8;

/// The requests of one API, as the file spells them, and what they cover.
#[derive(Debug, Default)]
pub(super) struct Lists {
    pub text: String,
    pub requests: usize,
    /// Whether one more has no caller: not where the API has no `auth`, or no actor calls it.
    pub callerless: bool,
    /// The fields of an item that are not compared.
    pub unsaid: Vec<String>,
    /// What a handler may leave out and still pass.
    pub untold: Vec<String>,
}

/// Whether `api` shows rows and changes none that the model names.
pub(super) fn only_reads(port: &PortDecl, api: &ApiDecl) -> bool {
    api.method == "GET" && !(port.methods.iter()).any(|m| api.usecases.contains(&m.usecase))
}

/// What an item of a list holds.
struct Items {
    /// The member of the body that is the list, where the model names it.
    member: Option<String>,
    /// As [`answer::Said::fields`].
    fields: Vec<String>,
    unsaid: Vec<String>,
}

/// The requests of `api`, or why it gets none. `reads` are the declared reads of the model, in the
/// order of `model.queries`.
pub(super) fn lists(
    model: &SemanticModel,
    machine: &Machine<'_>,
    boundary: &ApiBoundaryModel,
    api: &ApiDecl,
    reads: &[DeclaredRead],
) -> Result<Lists, String> {
    let (query, read) = read_of(model, boundary, api, reads)?;
    let entity = &read.entity;
    let asks = &read.asks;
    let by_unique =
        |columns: &[String]| !columns.is_empty() && columns.iter().all(|c| asks.equal.contains(c));
    let held = |u: &&Unique| u.filter.iter().all(|c| asks.fixed.contains(c));
    let alone = asks.uniques.iter().filter(held);
    if by_unique(&asks.key) || alone.into_iter().any(|u| by_unique(&u.columns)) {
        return Err(format!(
            "it reads one {entity} by its key, and the check asks for lists"
        ));
    }
    let of_entity = machine.entity(entity).ok_or_else(|| kept_by_none(entity))?;
    let items = items(model, machine, boundary, api, entity)?;
    let params = params(model, api, query, &asks.equal)?;

    let marker = machine.port.entities[of_entity].marker.as_deref();
    let rules = rules_of(model, query.entity);
    let own = keys_from(model, query.entity).filter(|fk| fk.parent == query.entity);
    let links: Vec<String> = own
        .flat_map(|fk| fk.columns.iter().map(|(c, _)| c.clone()))
        .collect();
    let listed = listed(machine.domain, entity, asks, &rules, marker, &links).ok_or_else(|| {
        format!("no row of {entity} was found that its conditions and the rules of the model allow")
    })?;

    let caller = (api.usecases.first())
        .and_then(|id| model.use_cases.iter().find(|(_, u)| u.id == *id))
        .and_then(|(key, _)| actors_for_usecase(model, key).first().copied())
        .map(|actor| model.actors[actor].id.clone());
    let place = Place {
        machine,
        api,
        params: &params,
        equal: &asks.equal,
    };
    let mut out = Lists {
        unsaid: items.unsaid.clone(),
        untold: listed.untold.clone(),
        ..Lists::default()
    };
    let rows: Vec<Row> = (listed.rows.iter())
        .map(|texts| Row {
            entity: of_entity,
            texts: texts.clone(),
        })
        .collect();
    let how = format!(
        "{} {} {}",
        if asks.order.is_empty() {
            "any"
        } else {
            "ordered"
        },
        if asks.page.is_some() { "page" } else { "all" },
        items.member.as_deref().unwrap_or("*")
    );
    // On no rows, but for the ones that the values asked by name.
    let first = listed.requests.first().ok_or("no request holds its rows")?;
    let none = Listing {
        equal: first.equal.clone(),
        found: Vec::new(),
    };
    let asked =
        std::iter::once((&none, &[][..])).chain(listed.requests.iter().map(|l| (l, &rows[..])));
    for (listing, rows) in asked {
        let mut named: Vec<(EntityKey, Vec<(String, String)>)> = Vec::new();
        for fk in keys_from(model, query.entity) {
            let value = |(child, parent): &(String, String)| {
                let i = asks.equal.iter().position(|c| c == child)?;
                Some((parent.clone(), listing.equal[i].clone()))
            };
            named.extend(
                (fk.columns.iter().map(value).collect::<Option<_>>()).map(|k| (fk.parent, k)),
            );
        }
        let mut stored = parents(model, machine, query.entity, named, rows)?;
        stored.extend(rows.iter().cloned());
        if !walk::stands(model, machine, &stored) {
            return Err(
                "the rules of the model allow no two of its rows beside each other".to_string(),
            );
        }
        out.requests += 1;
        out.text
            .push_str(&place.request(listing, caller.as_deref(), true)?);
        write_rows(&mut out.text, machine, &stored);
        for at in &listing.found {
            let e = &machine.port.entities[of_entity];
            let key = key_text(&e.key, &e.columns, &listed.rows[*at]);
            out.text
                .push_str(&format!("A {entity} {key} {}\n", items.fields.join(" ")));
        }
        out.text.push_str(&format!("G {how}\n"));
        let has_auth = api.auth.as_deref().is_some_and(|auth| auth != "none");
        if has_auth && caller.is_some() && !rows.is_empty() && !out.callerless {
            out.callerless = true;
            out.text.push_str(&place.request(listing, None, false)?);
            write_rows(&mut out.text, machine, &stored);
            out.text.push_str("X caller\n");
        }
    }
    out.untold
        .extend(alike(machine, of_entity, &listed, &items, asks));
    Ok(out)
}

fn kept_by_none(entity: &str) -> String {
    format!(
        "no use case of the model writes {entity}, so the check has no store to put its rows in"
    )
}

/// The one `reads` with a shape that says what `api` lists.
fn read_of<'r>(
    model: &'r SemanticModel,
    boundary: &ApiBoundaryModel,
    api: &ApiDecl,
    reads: &'r [DeclaredRead],
) -> Result<(&'r Query, &'r DeclaredRead), String> {
    let shaped = |q: &Query| {
        !(q.filter.is_empty() && q.fixed.is_empty() && q.order.is_empty())
            || q.range.is_some()
            || q.page.is_some()
            || q.aggregate.is_some()
    };
    let of = |id: &str, is_api: bool| -> Vec<(&'r Query, &'r DeclaredRead)> {
        (model.queries.iter().zip(reads))
            .filter(|(q, read)| {
                matches!(q.source, NodeRef::Api(_)) == is_api && read.source == id && shaped(q)
            })
            .collect()
    };
    let mut own = of(&api.id, true);
    if let ([], [usecase]) = (own.as_slice(), api.usecases.as_slice()) {
        own = of(usecase, false);
        let shares = |a: &&ApiDecl| a.id != api.id && a.usecases.contains(usecase);
        if let (false, Some(other)) = (own.is_empty(), boundary.apis.iter().find(shares)) {
            return Err(format!(
                "{usecase} invokes {} too: write the reads line for {} itself",
                other.id, api.id
            ));
        }
    }
    let (query, read) = match own.as_slice() {
        [] => {
            return Err(format!(
                "no reads line says which rows it shows: add reads({}, <Entity>) with .by, .where, .order or .page",
                api.id
            ))
        }
        [one] => *one,
        _ => return Err("several reads lines say which rows it shows".to_string()),
    };
    match (&query.range, &query.aggregate) {
        (Some(_), _) => Err("the check does not send a .range yet".to_string()),
        (_, Some(_)) => Err("the check does not send a .count() or a .sum(..) yet".to_string()),
        _ => Ok((query, read)),
    }
}

/// What the response of `api` says of a row of `entity`.
fn items(
    model: &SemanticModel,
    machine: &Machine<'_>,
    boundary: &ApiBoundaryModel,
    api: &ApiDecl,
    entity: &str,
) -> Result<Items, String> {
    let dto_of = |name: &str| boundary.dtos.iter().find(|d| d.name == name);
    let dto = match api.response.as_slice() {
        [] => return Err("the model has no response for it".to_string()),
        [one] => dto_of(one).ok_or("its response has no DTO")?,
        several => return Err(format!("it answers one of {}", several.join(", "))),
    };
    let e = &machine.port.entities[machine.entity(entity).ok_or_else(|| kept_by_none(entity))?];
    let fields_of = |dto: &DtoDecl| {
        let (mut fields, mut unsaid) = (Vec::new(), Vec::new());
        for field in &dto.fields {
            let tied: BTreeSet<&str> = (model.dto_mappings.iter())
                .filter(|m| model.dtos[m.dto].id == dto.id && m.field == field.field.wire)
                .filter(|m| model.entities[m.entity].id == entity)
                .map(|m| m.column.as_str())
                .collect();
            let at = match tied.into_iter().collect::<Vec<_>>().as_slice() {
                [one] => e.columns.iter().position(|c| c.wire == *one),
                _ => None,
            };
            match at.filter(|at| answer::alike(machine.domain, &field.field, &e.columns[*at])) {
                Some(at) => fields.push(answer::spelled(field, at)),
                None => unsaid.push(format!("{}.{}", dto.id, field.field.wire)),
            }
        }
        unsaid.extend(dto.lists.iter().map(|l| format!("{}.{}", dto.id, l.wire)));
        (fields, unsaid)
    };
    let mut found = Vec::new();
    for list in &dto.lists {
        let Some(item) = dto_of(&list.of) else {
            continue;
        };
        let (fields, unsaid) = fields_of(item);
        if !fields.is_empty() {
            found.push(Items {
                member: Some(list.wire.clone()),
                fields,
                unsaid,
            });
        }
    }
    if found.len() > 1 {
        return Err(format!("{} has several lists of {entity}", dto.id));
    }
    if let Some(items) = found.pop() {
        return Ok(items);
    }
    let (fields, unsaid) = fields_of(dto);
    let item = match dto.lists.as_slice() {
        [] => dto,
        [list, ..] => dto_of(&list.of).unwrap_or(dto),
    };
    if fields.is_empty() || !dto.lists.is_empty() {
        return Err(format!(
            "no field of {} is tied to a column of {entity}: add maps_field({}.<field>, {entity}.<column>)",
            item.id, item.id
        ));
    }
    Ok(Items {
        member: None,
        fields,
        unsaid,
    })
}

/// Per parameter of the path, the place in `equal` of the column whose value it is.
fn params(
    model: &SemanticModel,
    api: &ApiDecl,
    query: &Query,
    equal: &[String],
) -> Result<Vec<usize>, String> {
    let entity = &model.entities[query.entity].id;
    let mut out = Vec::new();
    for param in &api.path_params {
        let tied: Vec<(EntityKey, &str)> = (model.path_mappings.iter())
            .filter(|m| model.apis[m.api].id == api.id && m.param == param.name)
            .map(|m| (m.entity, m.column.as_str()))
            .collect();
        // The column itself, or the key of the row that it names.
        let is = |column: &String| {
            tied.iter().any(|(of, name)| {
                *of == query.entity && column == name
                    || keys_from(model, query.entity).any(|fk| {
                        fk.parent == *of && fk.columns.iter().any(|(c, p)| c == column && p == name)
                    })
            })
        };
        let named: Vec<usize> = (0..equal.len()).filter(|i| is(&equal[*i])).collect();
        match named.as_slice() {
            [one] if out.contains(one) => {
                return Err(format!(
                    "two parameters of its path are {entity}.{}",
                    equal[*one]
                ))
            }
            [one] => out.push(*one),
            [] if tied.is_empty() => {
                let like = equal.iter().find(|c| **c == param.name).or(equal.first());
                return Err(match like {
                    Some(column) => {
                        format!(
                            "add maps_field({}.{}, {entity}.{column})",
                            api.id, param.name
                        )
                    }
                    None => format!(
                        "its reads line has no .by that {{{}}} is a value of",
                        param.name
                    ),
                });
            }
            [] => {
                return Err(format!(
                    "its reads line has no .by of the column that maps_field ties {}.{} to",
                    api.id, param.name
                ))
            }
            several => {
                let names: Vec<&str> = several.iter().map(|i| equal[*i].as_str()).collect();
                return Err(format!(
                    "{}.{} may be {}: map it to the column of {entity} itself",
                    api.id,
                    param.name,
                    names.join(" or ")
                ));
            }
        }
    }
    Ok(out)
}

/// The foreign keys of `child`.
fn keys_from(model: &SemanticModel, child: EntityKey) -> impl Iterator<Item = &ForeignKey> {
    (model.foreign_keys())
        .map(|(_, fk)| fk)
        .filter(move |fk| fk.child == child && !fk.columns.is_empty())
}

/// What the model says of each row of the entity alone.
fn rules_of(model: &SemanticModel, of: EntityKey) -> Vec<RowRule<'_>> {
    let mut out = Vec::new();
    let required = model.required_constraints.iter().filter(|r| r.entity == of);
    out.extend(required.map(|r| RowRule::Required(&r.conditions)));
    let forbidden = model
        .forbidden_constraints
        .iter()
        .filter(|r| r.entity == of);
    out.extend(forbidden.map(|r| RowRule::Forbidden(&r.conditions)));
    let exclusive = model
        .exclusive_constraints
        .iter()
        .filter(|r| r.entity == of);
    out.extend(exclusive.map(|r| RowRule::Exclusive(&r.conditions)));
    let implied = model.entity_invariants.iter().filter(|r| r.entity == of);
    out.extend(implied.map(|r| RowRule::Implied(&r.guards, &r.requireds)));
    let columns = model.entities[of].columns.iter();
    out.extend(
        columns
            .flat_map(|c| &c.check_constraints)
            .map(|c| RowRule::Check(&c.expr)),
    );
    out.retain(RowRule::reads_no_clock);
    out
}

/// The rows that `rows` of the entity `of` belong to, and those that these belong to, with the
/// `named` ones.
fn parents(
    model: &SemanticModel,
    machine: &Machine<'_>,
    of: EntityKey,
    named: Vec<(EntityKey, Vec<(String, String)>)>,
    rows: &[Row],
) -> Result<Vec<Row>, String> {
    let above = |entity: EntityKey, row: &Row| -> Vec<(EntityKey, Vec<(String, String)>)> {
        let keys = keys_from(model, entity).filter_map(|fk| {
            let value = |(child, parent): &(String, String)| {
                let text = machine.column(row, child).filter(|t| *t != NULL)?;
                Some((parent.clone(), text.clone()))
            };
            let key: Option<Vec<_>> = fk.columns.iter().map(value).collect();
            Some((fk.parent, key?))
        });
        keys.collect()
    };
    let mut wanted = named;
    wanted.extend(rows.iter().flat_map(|row| above(of, row)));
    let mut out: Vec<Row> = Vec::new();
    let mut made: Vec<(EntityKey, Vec<(String, String)>)> = Vec::new();
    for _ in 0..GENERATIONS {
        let mut next = Vec::new();
        for want in std::mem::take(&mut wanted) {
            if made.contains(&want) {
                continue;
            }
            let (entity, key) = &want;
            let decl = &model.entities[*entity];
            if *entity == of {
                return Err(format!(
                    "its rows of {0} belong to other rows of {0}",
                    decl.id
                ));
            }
            let at = machine
                .entity(&decl.id)
                .ok_or_else(|| kept_by_none(&decl.id))?;
            let first = |column: &str| {
                let of: Option<&ModelColumn> = decl.columns.iter().find(|c| c.name == column);
                of.and_then(|c| c.default_val.clone())
            };
            let n = made.iter().filter(|(e, _)| e == entity).count();
            let texts = parent(
                machine.domain,
                &decl.id,
                key,
                &rules_of(model, *entity),
                &first,
                n,
            )
            .ok_or_else(|| {
                format!(
                    "no row of {} was found that the rules of the model allow",
                    decl.id
                )
            })?;
            let row = Row { entity: at, texts };
            next.extend(above(*entity, &row));
            out.push(row);
            made.push(want);
        }
        if next.is_empty() {
            return Ok(out);
        }
        wanted = next;
    }
    Err("its rows belong to rows of entities that belong to each other".to_string())
}

/// Where the values of a request go.
struct Place<'a> {
    machine: &'a Machine<'a>,
    api: &'a ApiDecl,
    params: &'a [usize],
    equal: &'a [String],
}

impl Place<'_> {
    /// The lines of the request for `listing`. One that tries the API without a caller is not
    /// `whole`: it has nothing beside the path.
    fn request(
        &self,
        listing: &Listing,
        caller: Option<&str>,
        whole: bool,
    ) -> Result<String, String> {
        let api = self.api;
        let mut path = String::new();
        let mut rest = api.path.as_str();
        while let Some((before, after)) = rest.split_once('{') {
            let (name, after) = after.split_once('}').unwrap_or((after, ""));
            path.push_str(before);
            if let Some(i) = api.path_params.iter().position(|p| p.name == name) {
                let text = &listing.equal[self.params[i]];
                let typed = api.path_params[i].typed.as_ref();
                if typed.is_some_and(|f| !takes(self.machine.domain, f, text)) {
                    return Err(format!("{}.{name} refuses the values of its rows", api.id));
                }
                path.push_str(&encoded(text));
            }
            rest = after;
        }
        path.push_str(rest);
        let mut out = format!("H {} GET {path} {}\n", api.id, caller.unwrap_or("~"));
        for (i, column) in self.equal.iter().enumerate() {
            if whole && !self.params.contains(&i) {
                out.push_str(&format!("L {column} {}\n", listing.equal[i]));
            }
        }
        Ok(out)
    }
}

fn write_rows(out: &mut String, machine: &Machine<'_>, rows: &[Row]) {
    for row in rows {
        let entity = &machine.port.entities[row.entity].entity;
        out.push_str(&format!("R {entity} {}\n", row.texts.join(" ")));
    }
}

/// The fields that hold one value in every item, but for a column that the list is read by.
fn alike(
    machine: &Machine<'_>,
    entity: usize,
    listed: &Listed,
    items: &Items,
    asks: &crate::sql::Asks,
) -> Vec<String> {
    let columns = &machine.port.entities[entity].columns;
    let read_by =
        |wire: &String| asks.equal.contains(wire) || asks.fixed.iter().any(|c| c.column() == wire);
    let shown: BTreeSet<usize> = (listed.requests.iter())
        .flat_map(|l| l.found.iter().copied())
        .collect();
    let one = items.fields.iter().filter(|field| {
        let (_, at) = field.split_once('=').expect("a name and a place");
        let at: usize = at
            .trim_end_matches(['?', 's', 'n'])
            .parse()
            .expect("a place");
        let values: BTreeSet<&String> = shown.iter().map(|i| &listed.rows[*i][at]).collect();
        values.len() < 2 && !read_by(&columns[at].wire)
    });
    one.map(|field| format!("the field {}", field.split('=').next().unwrap_or_default()))
        .collect()
}
