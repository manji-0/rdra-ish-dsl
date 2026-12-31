//! State sums and declared refinement (docs/design/algebraic-codegen.md, "State sums").
//!
//! An entity with a lifecycle column is a sum with one variant per value of its tag column.
//! A variant refines a nullable column (always present, or always null, in that state) only
//! when a rule of the model says so, in one of these shapes:
//!
//! - `required(E, x == present)`: present in every state (each conjunct on its own).
//! - `forbidden(E, tag == v, x == present)`: null in `v` (`tag in (..)` names several states,
//!   no tag atom names every state); `x == null` makes it present.
//! - `invariant(E).when(tag == v).then(x == present)`: present in `v`; `x == null`, null.
//!
//! A rule with any other atom, or with a `.when(Cond)`, refines nothing: it states a fact
//! about a combination, not about one state. A state two rules refine both ways (present and
//! null) keeps the column nullable: no reachable state holds that tag, so it says nothing.

use std::collections::BTreeMap;

use rdra_ish_core::lifecycle::{AbstractValue, StatesReport};
use rdra_ish_core::location::LocatedSpan;
use rdra_ish_core::model::{
    CmpOpModel, CmpRhs, ColumnType, EffectValue, Entity, EntityCondition, EntityKey, RuleRef,
    SemanticModel,
};
use serde::{Deserialize, Serialize};

/// The states an exploration of the whole model reached, per entity, as [`candidates`] reads
/// them. An entity whose states a cap cut short is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reached(Vec<ReachedRows>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ReachedRows {
    entity: String,
    /// The values of the state columns of each reached row.
    patterns: Vec<BTreeMap<String, AbstractValue>>,
}

impl Reached {
    pub fn of(report: &StatesReport) -> Self {
        let views = report.views.iter().filter(|v| !v.truncated);
        let rows = views.map(|v| ReachedRows {
            entity: v.entity_id.clone(),
            patterns: (v.patterns.iter())
                .map(|p| p.pattern.values.clone())
                .collect(),
        });
        Reached(rows.collect())
    }
}

/// What a rule makes of a nullable column in some states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refined {
    Present,
    Null,
}

/// One refinement and the rule that states it.
#[derive(Clone, Debug)]
pub(super) struct Refinement {
    pub refined: Refined,
    pub site: Option<LocatedSpan>,
}

/// `(tag value, column) -> refinement` for one entity. Absent: the column stays nullable.
pub(super) type Refinements = BTreeMap<(String, String), Refinement>;

/// The declared refinements of `entity`, whose tag column `tag` holds `values`.
pub(super) fn refinements(
    model: &SemanticModel,
    key: EntityKey,
    entity: &Entity,
    tag: &str,
    values: &[String],
) -> Refinements {
    let nullable = |column: &str| {
        column != tag
            && entity
                .columns
                .iter()
                .any(|c| c.name == column && c.is_nullable && c.derived_expr.is_none())
    };
    let guarded = |rule: RuleRef| model.rule_guards.iter().any(|g| g.rule == rule);
    // (states, column, refined, site), before conflicts are resolved.
    let mut found: Vec<(Vec<String>, String, Refined, Option<LocatedSpan>)> = Vec::new();

    for rule in model
        .required_constraints
        .iter()
        .filter(|r| r.entity == key)
    {
        for (column, value) in rule.equals() {
            if let (true, Some(refined)) = (nullable(column), presence(value)) {
                found.push((
                    values.to_vec(),
                    column.to_string(),
                    refined,
                    rule.site.clone(),
                ));
            }
        }
    }

    for (i, rule) in model.forbidden_constraints.iter().enumerate() {
        if rule.entity != key || guarded(RuleRef::Forbidden(i)) {
            continue;
        }
        let Some(states) = tag_states(tag, values, &rule.conditions) else {
            continue;
        };
        let others: Vec<_> = rule.equals().filter(|(c, _)| *c != tag).collect();
        let [(column, value)] = others.as_slice() else {
            continue;
        };
        if let (true, Some(refined)) = (nullable(column), presence(value)) {
            let opposite = match refined {
                Refined::Present => Refined::Null,
                Refined::Null => Refined::Present,
            };
            found.push((states, column.to_string(), opposite, rule.site.clone()));
        }
    }

    for (i, rule) in model.entity_invariants.iter().enumerate() {
        if rule.entity != key || guarded(RuleRef::Invariant(i)) {
            continue;
        }
        let reads_tag = |cond: &EntityCondition| match cond {
            EntityCondition::Equals { column, .. } => column == tag,
            EntityCondition::Comparison(p) => p.lhs_column == tag,
        };
        if !rule.guards.iter().any(reads_tag) {
            continue;
        }
        let Some(states) = tag_states(tag, values, &rule.guards) else {
            continue;
        };
        if EntityCondition::equals(&rule.guards).any(|(c, _)| c != tag) {
            continue;
        }
        for (column, value) in EntityCondition::equals(&rule.requireds) {
            if let (true, Some(refined)) = (nullable(column), presence(value)) {
                found.push((
                    states.clone(),
                    column.to_string(),
                    refined,
                    rule.site.clone(),
                ));
            }
        }
    }

    let mut out = Refinements::new();
    let mut conflicting: Vec<(String, String)> = Vec::new();
    for (states, column, refined, site) in found {
        for state in states {
            let slot = (state, column.clone());
            if conflicting.contains(&slot) {
                continue;
            }
            match out.get(&slot) {
                Some(existing) if existing.refined != refined => {
                    out.remove(&slot);
                    conflicting.push(slot);
                }
                Some(_) => {}
                None => {
                    out.insert(
                        slot,
                        Refinement {
                            refined,
                            site: site.clone(),
                        },
                    );
                }
            }
        }
    }
    out
}

/// The tag values a rule's tag atoms select: every value when it has none, `None` when an
/// atom is not a plain `==` or `in` on the tag, or when a comparison reads another column.
fn tag_states(tag: &str, values: &[String], conditions: &[EntityCondition]) -> Option<Vec<String>> {
    let mut states: Vec<String> = values.to_vec();
    for (_, value) in EntityCondition::equals(conditions).filter(|(c, _)| *c == tag) {
        let EffectValue::EnumVariant(v) = value else {
            return None;
        };
        states.retain(|s| s.eq_ignore_ascii_case(v));
    }
    for prop in EntityCondition::comparisons(conditions) {
        if prop.lhs_column != tag || prop.op != CmpOpModel::In {
            return None;
        }
        let CmpRhs::Values(listed) = &prop.rhs else {
            return None;
        };
        states.retain(|s| {
            listed
                .iter()
                .any(|v| matches!(v, EffectValue::EnumVariant(v) if s.eq_ignore_ascii_case(v)))
        });
    }
    Some(states)
}

fn presence(value: &EffectValue) -> Option<Refined> {
    match value {
        EffectValue::Present => Some(Refined::Present),
        EffectValue::Null => Some(Refined::Null),
        _ => None,
    }
}

/// The values of the entity's tag column, when it has one.
pub(super) fn tag_column<'m>(
    model: &'m SemanticModel,
    key: EntityKey,
    entity: &'m Entity,
) -> Option<(&'m str, &'m [String])> {
    let tag = rdra_ish_core::entity_lifecycle::discriminator_column(model, key)?;
    let column = entity.columns.iter().find(|c| c.name == tag)?;
    match &column.col_type {
        ColumnType::Enum(values) if !values.is_empty() => Some((tag, values.as_slice())),
        _ => None,
    }
}

/// Refinements the reachable states show and no rule states: for each state type, a
/// nullable column every reachable row of that state holds present (or null). Each is
/// printed as the rule that would narrow the type; the modeler decides whether it is a rule
/// of the business or an accident of the model.
pub(super) fn candidates(sums: &[super::ir::SumDecl], reached: &Reached) -> Vec<String> {
    let mut out = Vec::new();
    for view in &reached.0 {
        let Some(sum) = sums.iter().find(|s| s.entity == view.entity) else {
            continue;
        };
        let tag = &sum.tag.wire;
        let mut found: Vec<(String, String, AbstractValue)> = Vec::new();
        let mut reached = 0usize;
        for variant in &sum.variants {
            let patterns: Vec<_> = view
                .patterns
                .iter()
                .filter(|p| {
                    matches!(p.get(tag),
                        Some(AbstractValue::Enum(v)) if v.eq_ignore_ascii_case(&variant.value.wire))
                })
                .collect();
            if patterns.is_empty() {
                continue;
            }
            reached += 1;
            for field in variant.fields.iter().filter(|f| f.nullable) {
                let values: Vec<_> = patterns.iter().map(|p| p.get(&field.wire)).collect();
                let all = |want: &AbstractValue| values.iter().all(|v| *v == Some(want));
                for want in [AbstractValue::Present, AbstractValue::Null] {
                    if all(&want) {
                        found.push((variant.value.wire.clone(), field.wire.clone(), want));
                    }
                }
            }
        }
        // A column null in every reached state is one no use case writes: a gap, not a rule.
        let entity = &sum.entity;
        let mut never: Vec<String> = Vec::new();
        for (_, column, _) in &found {
            let nulls = found
                .iter()
                .filter(|(_, c, v)| c == column && *v == AbstractValue::Null)
                .count();
            if reached > 1 && nulls == reached && !never.contains(column) {
                never.push(column.clone());
            }
        }
        for column in &never {
            out.push(format!(
                "{entity}.{column} is null in every reachable state: no use case writes it (a gap, or a column to drop)"
            ));
        }
        for (state, column, value) in &found {
            if never.contains(column) {
                continue;
            }
            out.push(match value {
                AbstractValue::Present => {
                    format!("invariant({entity}).when({tag} == {state}).then({column} == present)")
                }
                _ => format!("forbidden({entity}, {tag} == {state}, {column} == present)"),
            });
        }
    }
    out
}
