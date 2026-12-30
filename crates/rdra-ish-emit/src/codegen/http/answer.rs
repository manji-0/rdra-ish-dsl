//! What the body of a response has to say: the stored values that `maps_field` ties its fields to.

use std::collections::BTreeSet;

use rdra_ish_core::SemanticModel;

use super::super::api_ir::{ApiBoundaryModel, ApiDecl, DtoField};
use super::super::ir::{
    DomainModel, Field, FieldType, FnDecl, OutKind, PortDecl, PortEntity, Scalar,
};
use super::is_row_type;

/// The row that fields of a response are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Of {
    /// The one the call creates.
    New,
    /// The one that the argument names.
    Named(usize),
}

/// The fields of a response that hold columns of one row.
#[derive(Debug)]
pub(super) struct Said {
    pub entity: String,
    pub of: Of,
    /// Per field, as the cases spell it: its name in the JSON, the place of the column in the row,
    /// `n` for a number or a Bool and `s` for a text, and `?` for one that may be null.
    pub fields: Vec<String>,
}

/// What the response of `api` says of the rows of the call that `fns` run, and the fields that the
/// check does not compare. A call may take more than one row of the entities `several`.
pub(super) fn said(
    model: &SemanticModel,
    domain: &DomainModel,
    port: &PortDecl,
    boundary: &ApiBoundaryModel,
    api: &ApiDecl,
    fns: &[&FnDecl],
    several: &[&str],
) -> (Vec<Said>, Vec<String>) {
    let dto = match api.response.as_slice() {
        [] => return (Vec::new(), Vec::new()),
        [one] => boundary.dtos.iter().find(|d| d.name == *one),
        several => return (Vec::new(), vec![several.join(" or ")]),
    };
    let Some(dto) = dto else {
        return (Vec::new(), Vec::new());
    };
    let mut out: Vec<Said> = Vec::new();
    let mut left: Vec<String> = Vec::new();
    for (field, of_dto) in dto.fields.iter().map(|f| (f, &f.field)) {
        let columns: BTreeSet<(&str, &str)> = (model.dto_mappings.iter())
            .filter(|m| model.dtos[m.dto].id == dto.id && m.field == of_dto.wire)
            .map(|m| (model.entities[m.entity].id.as_str(), m.column.as_str()))
            .collect();
        let mut rows = columns.iter().filter_map(|(entity, column)| {
            let e = port.entities.iter().find(|e| e.entity == *entity)?;
            let at = e.columns.iter().position(|c| c.wire == *column)?;
            let of = row_of(domain, e, fns).filter(|_| !several.contains(entity))?;
            alike(domain, of_dto, &e.columns[at]).then_some((e, at, of))
        });
        let (Some((e, at, of)), None) = (rows.next(), rows.next()) else {
            left.push(format!("{}.{}", dto.id, of_dto.wire));
            continue;
        };
        let text = spelled(field, at);
        match out.iter_mut().find(|s| s.entity == e.entity) {
            Some(said) => said.fields.push(text),
            None => out.push(Said {
                entity: e.entity.clone(),
                of,
                fields: vec![text],
            }),
        }
    }
    left.extend(dto.lists.iter().map(|l| format!("{}.{}", dto.id, l.wire)));
    (out, left)
}

/// The field as [`Said::fields`] has it, for the column at `at`.
pub(super) fn spelled(field: &DtoField, at: usize) -> String {
    let kind = match field.wire {
        Scalar::Int | Scalar::Bool => "n",
        _ => "s",
    };
    let null = if field.field.nullable { "?" } else { "" };
    format!("{}={at}{kind}{null}", field.field.wire)
}

/// Whether a field holds the value of `column` as it is: the model compares no types where it ties
/// the two, and a service then translates.
pub(super) fn alike(domain: &DomainModel, field: &Field, column: &Field) -> bool {
    let values = |name: &str| {
        let of = domain.enums.iter().find(|e| e.name == *name);
        of.into_iter()
            .flat_map(|e| e.values.iter().map(|v| v.wire.as_str()))
            .collect::<BTreeSet<_>>()
    };
    let is_text = |f: &Field| domain.scalar(&f.ty) == Some(Scalar::String);
    match (&field.ty, &column.ty) {
        (FieldType::Enum(a), FieldType::Enum(b)) => values(b).is_subset(&values(a)),
        (_, FieldType::Enum(_)) => is_text(field),
        (FieldType::Enum(_), _) => false,
        (_, of) => {
            let (a, b) = (domain.scalar(&field.ty), domain.scalar(of));
            let number = |s| matches!(s, Some(Scalar::Money | Scalar::Decimal));
            a == b
                || number(a) && number(b)
                || is_text(field) && b == Some(Scalar::Int) && matches!(of, FieldType::Id(_))
        }
    }
}

/// The one row of `e` that a call has to do with; `None` where it has none, or several.
fn row_of(domain: &DomainModel, e: &PortEntity, fns: &[&FnDecl]) -> Option<Of> {
    let creates = |f: &&FnDecl| {
        let new = f.outputs.iter().filter(|o| {
            let named = f.rows.iter().any(|r| r.param == Some(o.param));
            !named && matches!(&o.kind, OutKind::Row { ty, .. } if is_row_type(domain, e, ty))
        });
        new.count()
    };
    let created: BTreeSet<usize> = fns.iter().map(creates).collect();
    let named: Vec<usize> = (fns[0].rows.iter().enumerate())
        .filter(|(_, r)| r.entity == e.entity)
        .map(|(i, _)| i)
        .collect();
    match (
        created.iter().copied().collect::<Vec<_>>().as_slice(),
        named.as_slice(),
    ) {
        ([1], []) => Some(Of::New),
        ([0], [one]) => Some(Of::Named(*one)),
        _ => None,
    }
}
