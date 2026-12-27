//! The `@check`s of DTO fields that the generated readers leave out, each a `DtoCheckNotRead`
//! warning.

use crate::diagnostics::*;
use crate::model::*;

pub(super) fn check(model: &SemanticModel, diags: &mut Vec<Diagnostic>) {
    for (_, dto) in &model.dtos {
        for field in &dto.fields {
            for check in &field.check_constraints {
                let refused = (check.expr.comparisons().into_iter())
                    .find_map(|comparison| model.dto_order(dto, comparison).err());
                let Some(why) = refused else {
                    continue;
                };
                let err = RdraError::DtoCheckNotRead {
                    field: format!("{}.{}", dto.id, field.name),
                    check: check.expr.display(),
                    why: why.to_string(),
                };
                diags.push(match &check.site {
                    Some(site) => Diagnostic::warning_at(err, site.clone()),
                    None => Diagnostic::warning(err),
                });
            }
        }
    }
}
