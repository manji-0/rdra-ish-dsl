//! The fields of a DTO that hold lists of another: `lines: List(OrderLineRequest, 1..50)`.

use rdra_ish_syntax::ast::{Annotation, ColType, Column, InstanceDecl, Item, Kind, TypeArg};

use super::arg_resolve::resolve_dto;
use crate::analysis_diag::push_error;
use crate::diagnostics::{Diagnostic, RdraError};
use crate::location::{DiagCtxt, SourceId};
use crate::model::{DtoKey, DtoList, SemanticModel};

/// The DTO `column` names, and the arguments after it, where it is written as such a list.
pub(super) fn written(column: &Column) -> Option<(&str, &[TypeArg])> {
    match (&column.col_type, column.type_args.as_slice()) {
        (ColType::Named(name), [TypeArg::Ident(of), size @ ..]) if name == "List" => {
            Some((of, size))
        }
        _ => None,
    }
}

/// Fills `lists` of every DTO, once each DTO has its key.
pub(super) fn resolve(
    model: &mut SemanticModel,
    items: &[(SourceId, Item)],
    diags: &mut Vec<Diagnostic>,
) {
    for (source_id, item) in items {
        let ctx = DiagCtxt::new(*source_id);
        let Item::Instance(inst) = item else {
            continue;
        };
        if inst.kind != Kind::Dto {
            continue;
        }
        let Some(dto) = resolve_dto(model, &inst.id, ctx) else {
            continue;
        };
        for column in &inst.columns {
            match list_of(model, dto, column, ctx) {
                None => {}
                Some(Ok(list)) => model.dtos[dto].lists.push(list),
                Some(Err(reason)) => push_error(
                    ctx,
                    diags,
                    column.span.clone(),
                    RdraError::InvalidDtoList {
                        field: name_of(inst, column),
                        reason,
                    },
                ),
            }
        }
    }
}

fn name_of(inst: &InstanceDecl, column: &Column) -> String {
    format!("{}.{}", inst.id, column.name)
}

/// The list `column` of `dto` holds, or why it can hold none; `None` for a field of one value.
fn list_of(
    model: &SemanticModel,
    dto: DtoKey,
    column: &Column,
    ctx: DiagCtxt,
) -> Option<Result<DtoList, String>> {
    let (name, size) = written(column)?;
    let Some(of) = resolve_dto(model, name, ctx) else {
        return Some(Err(format!("{name} names no `dto`")));
    };
    if holds(model, of, dto) {
        return Some(Err(format!("{name} would hold itself")));
    }
    let number = |n: &String| n.parse::<u32>().ok();
    let size = match size {
        [] => Some((None, None)),
        [TypeArg::Int(max)] => number(max).map(|max| (None, Some(max))),
        [TypeArg::Range(min, None)] => number(min).map(|min| (Some(min), None)),
        [TypeArg::Range(min, Some(max))] => (number(min).zip(number(max)))
            .filter(|(min, max)| min <= max)
            .map(|(min, max)| (Some(min), Some(max))),
        _ => None,
    };
    let Some((min, max)) = size.filter(|(_, max)| *max != Some(0)) else {
        let reason = "its size is written `50`, `1..50` or `1..*`, with a largest size above 0";
        return Some(Err(reason.to_string()));
    };
    let mut list = DtoList {
        name: column.name.clone(),
        of,
        min: min.filter(|min| *min > 0),
        max,
        is_nullable: false,
        label: None,
    };
    for annotation in &column.annotations {
        match annotation {
            Annotation::Null => list.is_nullable = true,
            Annotation::Label(label) => list.label = Some(label.clone()),
            _ => {
                let reason = format!(
                    "it takes `@null` and `@label` alone; put a condition on a field of {name}"
                );
                return Some(Err(reason));
            }
        }
    }
    Some(Ok(list))
}

/// Whether a value of `outer` can hold one of `inner`, itself included.
fn holds(model: &SemanticModel, outer: DtoKey, inner: DtoKey) -> bool {
    outer == inner || (model.dtos[outer].lists.iter()).any(|list| holds(model, list.of, inner))
}
