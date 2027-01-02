//! Rule text for diagnostics: the display of a local or cross-entity condition, a quantifier, and an entity list.

use crate::model::{
    ComparisonProp, CrossCmpRhs, CrossEntityCondition, EffectValue, EntityCondition, EntityKey,
    RelatedQuantifier,
};

pub(super) fn local_display(conds: &[EntityCondition]) -> String {
    local_displays(conds).join(" AND ")
}

/// Each condition as written, in the order `Builder::local_conds` builds their predicates:
/// the equalities, then the comparisons.
pub(super) fn local_displays(conds: &[EntityCondition]) -> Vec<String> {
    EntityCondition::equals(conds)
        .map(|(c, v)| format!("{c}={}", v.literal()))
        // A comparison prints as written, `status != oa` or `status in (a, b)`.
        .chain(EntityCondition::comparisons(conds).map(ComparisonProp::display))
        .collect()
}

pub(super) fn cross_rhs_display(model: &crate::model::SemanticModel, rhs: &CrossCmpRhs) -> String {
    match rhs {
        CrossCmpRhs::Column(c) => c.display(model),
        CrossCmpRhs::IntLit(n) => n.to_string(),
        CrossCmpRhs::Now => "now".to_string(),
        CrossCmpRhs::Value(v) => v.literal(),
        CrossCmpRhs::Values(vs) => crate::model::values_display(vs, EffectValue::literal),
    }
}

pub(super) fn cross_display(
    model: &crate::model::SemanticModel,
    conds: &[CrossEntityCondition],
) -> String {
    cross_displays(model, conds).join(" AND ")
}

pub(in crate::lifecycle) fn holds_formula(
    model: &crate::model::SemanticModel,
    body: &crate::model::HoldsBody,
) -> String {
    let mut formula = cross_display(model, &body.conds);
    for role in &body.by {
        formula.push_str(&format!(".role({role})"));
    }
    if let crate::model::CrossConstraintScope::RelationPath {
        path, branches, by, ..
    } = &body.along
    {
        let split = path.len() - branches;
        let mut path_text = entity_list(model, &path[..split]);
        if *branches > 0 {
            path_text.push_str(&format!(", {{{}}}", entity_list(model, &path[split..])));
        }
        formula.push_str(&format!(".along({path_text})"));
        for role in by {
            formula.push_str(&format!(".role({role})"));
        }
    }
    for q in &body.quantifiers {
        if let crate::model::QuantifierKind::Tally(tally) = &q.kind {
            let show = |c: &CrossEntityCondition| cross_display(model, std::slice::from_ref(c));
            let total = crate::rules::tally_display(model, q, tally, show);
            formula.push_str(&format!(", {total}"));
            continue;
        }
        let predicates = if q.conditions.is_empty() {
            model.entities[q.related].id.clone()
        } else {
            cross_display(model, &q.conditions)
        };
        formula.push_str(&format!(
            ".{}({}{predicates})",
            q.kind.method(),
            q.kind.count_arg()
        ));
        for role in &q.by {
            formula.push_str(&format!(".role({role})"));
        }
        formula.push_str(&crate::rules::peers_display(&q.peers));
    }
    formula
}

/// Each condition as written, in the order `Builder::cross_all` builds their predicates.
pub(super) fn cross_displays(
    model: &crate::model::SemanticModel,
    conds: &[CrossEntityCondition],
) -> Vec<String> {
    conds
        .iter()
        .map(|c| match c {
            CrossEntityCondition::Equals { column, value } => {
                format!("{}={}", column.display(model), value.literal())
            }
            CrossEntityCondition::Comparison(p) => format!(
                "{} {} {}",
                p.lhs.display(model),
                p.op.as_str(),
                cross_rhs_display(model, &p.rhs)
            ),
            CrossEntityCondition::Mark { entity, mark } => mark.display(model, *entity),
            CrossEntityCondition::Row { entity } => model.entities[*entity].id.clone(),
        })
        .collect()
}

/// `.none(Related.col == v).role(role)` as written, for a diagnostic that names the call.
pub(super) fn quantifier_display(
    model: &crate::model::SemanticModel,
    q: &RelatedQuantifier,
) -> String {
    let method = q.kind.method();
    let arg = if q.conditions.is_empty() {
        model.entities[q.related].id.clone()
    } else {
        "...".to_string()
    };
    format!(".{method}({}{arg})", q.kind.count_arg())
}

pub(super) fn entity_list(model: &crate::model::SemanticModel, scope: &[EntityKey]) -> String {
    scope
        .iter()
        .map(|ek| model.entities[*ek].id.clone())
        .collect::<Vec<_>>()
        .join(", ")
}
