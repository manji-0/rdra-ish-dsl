//! `invariant(Parent).at_most(1, Child...)` as a unique index over the child's key: one row
//! per parent among the rows the condition holds for.

use super::{ident, idents, made_name, one_line, Rule, Script};
use rdra_ish_core::lifecycle::ModelRef;
use rdra_ish_core::model::{
    CountBound, CrossConstraintScope, EntityCondition, EntityKey, ForeignKey, QuantifierConstraint,
    QuantifierKind,
};

impl Script<'_> {
    /// The `CREATE UNIQUE INDEX` of each `.at_most(1, ...)` rule that counts rows of `key`,
    /// named as `check` names the rule, under its label.
    pub(super) fn at_most_one_indexes(&self, key: EntityKey) -> Vec<String> {
        let table = ident(self.model.entities[key].table_name());
        self.model
            .quantifier_constraints
            .iter()
            .enumerate()
            .filter(|(_, c)| c.quantifier.related == key)
            .filter_map(|(i, c)| {
                let (fk, filter) = self.at_most_one(c)?;
                let columns: Vec<String> = fk.columns.iter().map(|(c, _)| c.clone()).collect();
                let anchor = &self.model.entities[c.anchor].id;
                let (name, label) =
                    self.rule_name(&ModelRef::Quantifier(i), format!("Quantifier_{anchor}_{i}"));
                let note = label.map_or(String::new(), |l| format!("-- {}\n", one_line(&l)));
                let filter = match filter.as_slice() {
                    [] => String::new(),
                    parts => format!(" WHERE {}", parts.join(" AND ")),
                };
                Some(format!(
                    "{note}CREATE UNIQUE INDEX {} ON {table} ({}){filter};",
                    made_name(&name),
                    idents(&columns)
                ))
            })
            .collect()
    }

    /// The rules over several rows that no unique index above holds.
    pub(super) fn unindexed_obligations(&self) -> Vec<Rule> {
        let indexed: Vec<String> = self
            .model
            .quantifier_constraints
            .iter()
            .enumerate()
            .filter(|(_, c)| self.at_most_one(c).is_some())
            .map(|(i, c)| {
                let anchor = &self.model.entities[c.anchor].id;
                self.rule_name(&ModelRef::Quantifier(i), format!("Quantifier_{anchor}_{i}"))
                    .0
            })
            .collect();
        let mut rules = self.model_obligations();
        rules.retain(|r| !indexed.contains(&r.name));
        rules
    }

    /// The key and the row filter of a rule one unique index states: at most one child of a
    /// parent, over one key, for every parent (no `.when`), with conditions that read the
    /// child's own columns and not `now`. `None` for any other rule, `.exactly(1, ...)`
    /// included, since no index requires a row.
    fn at_most_one(&self, rule: &QuantifierConstraint) -> Option<(&ForeignKey, Vec<String>)> {
        let q = &rule.quantifier;
        let at_most_one = QuantifierKind::Count {
            bound: CountBound::AtMost,
            n: 1,
        };
        if q.kind != at_most_one
            || !rule.guards.is_empty()
            || !matches!(rule.along, CrossConstraintScope::GlobalProduct)
            || q.related == rule.anchor
        {
            return None;
        }
        let mut keys = self.model.foreign_keys().map(|(_, fk)| fk).filter(|fk| {
            fk.child == q.related
                && fk.parent == rule.anchor
                && !fk.columns.is_empty()
                && q.by.iter().all(|role| self.model.key_named(fk, role))
        });
        let (Some(fk), None) = (keys.next(), keys.next()) else {
            return None;
        };
        let conditions: Option<Vec<EntityCondition>> = q
            .conditions
            .iter()
            .map(|c| c.on_entity(q.related))
            .collect();
        let filter = self.conjuncts(&self.model.entities[q.related], &conditions?)?;
        Some((fk, filter))
    }
}
