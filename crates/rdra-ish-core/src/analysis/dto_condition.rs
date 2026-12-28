//! What a DTO field makes of the value condition of the column it maps to: `DtoConditionWider`,
//! `DtoConditionUnmeetable` and `DtoConditionNotInherited`.

use crate::diagnostics::*;
use crate::model::*;

pub(super) fn check(model: &SemanticModel, diags: &mut Vec<Diagnostic>) {
    for (key, dto) in &model.dtos {
        for condition in model.inherited_conditions(key) {
            let InheritedCondition {
                mapping,
                inherited,
                own,
                fit,
            } = condition;
            let field = format!("{}.{}", dto.id, mapping.field);
            let column = format!("{}.{}", model.entities[mapping.entity].id, mapping.column);
            let own = own.unwrap_or_default();
            let err = match fit {
                ConditionFit::Held => continue,
                ConditionFit::Wider => RdraError::DtoConditionWider {
                    field,
                    own,
                    column,
                    inherited,
                },
                ConditionFit::Unmeetable => RdraError::DtoConditionUnmeetable {
                    field,
                    own,
                    column,
                    inherited,
                },
                ConditionFit::OtherType => RdraError::DtoConditionNotInherited {
                    field,
                    column,
                    condition: inherited,
                },
            };
            diags.push(match (&mapping.site, fit) {
                (Some(site), ConditionFit::Unmeetable) => Diagnostic::error_at(err, site.clone()),
                (None, ConditionFit::Unmeetable) => Diagnostic::error(err),
                (Some(site), _) => Diagnostic::warning_at(err, site.clone()),
                (None, _) => Diagnostic::warning(err),
            });
        }
    }
}
