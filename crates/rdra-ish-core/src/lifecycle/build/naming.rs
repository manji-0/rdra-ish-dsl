//! Which columns something names (R-var): a column becomes a state var only when a `sets`,
//! a constraint, an applied or `.when` condition body, a guarded `chooses` value, an assert,
//! or a property reads or writes it.

use std::collections::HashSet;

use crate::analysis::applied_bodies;
use crate::model::{
    CheckExpr, ClockMarks, CmpRhs, ColumnEffect, ColumnType, ComparisonProp, ConditionKey,
    CrossCmpRhs, CrossEntityCondition, DeclaredIndex, DerivedExpr, Duration, EffectValue,
    EntityCondition, EntityKey, EntityRule, PeerColumn, QuantifierKind, SemanticModel, SetValue,
    TallyThan, TemporalExpr, TemporalRhs, TimeBase,
};

/// The conditions of every `.when(Cond)` guard, on a `transitions` arm, a `chooses` value or a
/// `sets` value.
fn when_guards(model: &SemanticModel) -> impl Iterator<Item = ConditionKey> + '_ {
    let arms = model.state_transitions.iter().filter_map(|t| t.guard);
    let values = model
        .column_choices
        .iter()
        .flat_map(|c| c.values.iter().filter_map(|v| v.guard));
    let sets = model.column_effects.iter().filter_map(|ce| ce.guard);
    arms.chain(values).chain(sets)
}

#[derive(Default)]
pub(super) struct Named {
    /// Named at all (variation columns become vars).
    pub any: HashSet<(EntityKey, String)>,
    /// Named by an Int literal or a comparison (scalar columns become Int vars).
    pub numeric: HashSet<(EntityKey, String)>,
    pub reads_now: bool,
    /// The Int literals each column is compared with or set to.
    pub literals: Vec<((EntityKey, String), i64)>,
    /// Columns that a copy, a comparison or a sum joins, and a calculated column and the ones it is
    /// worked out from: what tells the numbers of one apart does so for the other.
    pub joined: Vec<[(EntityKey, String); 2]>,
    /// The pairs of `joined` that a comparison joins, each in one order, and a column whose rows are
    /// compared with each other as a pair of itself.
    pub compared: std::collections::BTreeSet<[(EntityKey, String); 2]>,
}

impl SemanticModel {
    /// The marks of the model's lengths of time ([`Named::clock`]).
    pub fn clock_marks(&self) -> Option<ClockMarks> {
        Named::collect(self).clock(self)
    }
}

/// Whether `ce` writes a `@version` column.
fn is_version(model: &SemanticModel, ce: &ColumnEffect) -> bool {
    let columns = &model.entities[ce.entity].columns;
    (columns.iter()).any(|c| c.is_version && c.name == ce.column)
}

impl Named {
    /// The marks of the lengths of time that move a date which something reads as a date; `None`
    /// where none does. The other dates have no value in the lifecycle, so their lengths do not
    /// blur the marks of these.
    pub fn clock(&self, model: &SemanticModel) -> Option<ClockMarks> {
        let read = |ce: &&ColumnEffect| self.numeric.contains(&(ce.entity, ce.column.clone()));
        let written = (model.column_effects.iter().filter(read)).filter_map(|ce| ce.value.shift());
        let derived = (model.entities.iter())
            .flat_map(|(ek, e)| e.columns.iter().map(move |c| (ek, c)))
            .filter(|(ek, c)| self.any.contains(&(*ek, c.name.clone())))
            .filter_map(|(_, c)| match &c.derived_expr {
                Some(DerivedExpr::Moved(date)) => Some(&date.shift),
                _ => None,
            });
        ClockMarks::of(written.chain(derived).map(Duration::minutes).collect())
    }

    pub fn collect(model: &SemanticModel) -> Self {
        let mut n = Named::default();
        for ce in &model.column_effects {
            match &ce.value {
                SetValue::Value(v) => n.value(ce.entity, &ce.column, v),
                SetValue::Copy(_) | SetValue::AddColumn { .. } => {
                    n.typed(model, ce.entity, &ce.column);
                    for source in ce.value.sources() {
                        n.typed(model, source.entity, &source.column);
                        n.join((ce.entity, &ce.column), (source.entity, &source.column));
                    }
                }
                // Each update advances the version, which no other step sees: read below.
                SetValue::Add(_) if is_version(model, ce) => {}
                SetValue::Add(_) => n.typed(model, ce.entity, &ce.column),
                // A date from the clock names no number: a column that rules only compare with
                // `null` stays null or present, and needs no clock. One that is never null has
                // no var then, so lines with conditions, or that clash, name it.
                SetValue::Time {
                    base: TimeBase::Now,
                    ..
                } => {
                    let columns = &model.entities[ce.entity].columns;
                    let nullable = (columns.iter()).any(|c| c.name == ce.column && c.is_nullable);
                    let line = |l: &&ColumnEffect| {
                        (l.origin, l.entity) == (ce.origin, ce.entity) && l.column == ce.column
                    };
                    let lines = model.column_effects.iter().filter(line).count();
                    if !nullable && (ce.guard.is_some() || lines > 1) {
                        n.typed(model, ce.entity, &ce.column);
                    } else {
                        n.name(ce.entity, &ce.column);
                    }
                }
                SetValue::Time { .. } => {
                    n.typed(model, ce.entity, &ce.column);
                    for source in ce.value.sources() {
                        n.typed(model, source.entity, &source.column);
                        n.join((ce.entity, &ce.column), (source.entity, &source.column));
                    }
                }
            }
        }
        let local = model
            .forbidden_constraints
            .iter()
            .chain(&model.required_constraints)
            .chain(&model.exclusive_constraints)
            .map(|c| (c.entity, &c.conditions))
            .chain(
                model
                    .entity_invariants
                    .iter()
                    .flat_map(|c| [(c.entity, &c.guards), (c.entity, &c.requireds)]),
            );
        for (ek, conds) in local {
            n.local(model, ek, conds);
        }
        let cross = model
            .cross_forbidden_constraints
            .iter()
            .flat_map(|c| c.conditions.iter())
            .chain(
                model
                    .cross_entity_invariants
                    .iter()
                    .flat_map(|c| c.guards.iter().chain(c.requireds.iter())),
            )
            .chain(
                model
                    .quantifier_constraints
                    .iter()
                    .flat_map(|c| c.guards.iter().chain(c.quantifier.conditions.iter())),
            )
            .chain(
                model
                    .temporal_assertions
                    .iter()
                    .flat_map(|c| c.requireds.iter()),
            )
            .chain(
                applied_bodies(model)
                    .into_iter()
                    .flat_map(|b| b.body.read_conditions()),
            )
            .chain(
                when_guards(model)
                    .filter_map(|ck| model.conditions[ck].body.as_ref())
                    .flat_map(|body| body.read_conditions()),
            );
        for cond in cross {
            n.cross(model, cond);
        }
        // A total adds up every number of a column and compares it with another.
        let of_rules = model.quantifier_constraints.iter().map(|c| &c.quantifier);
        let of_bodies = (applied_bodies(model).into_iter().map(|b| b.body))
            .chain(when_guards(model).filter_map(|ck| model.conditions[ck].body.as_ref()))
            .flat_map(|body| &body.quantifiers);
        for q in of_rules.chain(of_bodies) {
            let QuantifierKind::Tally(tally) = &q.kind else {
                continue;
            };
            let added = tally.sides().filter_map(|rows| rows.column.as_deref());
            let than = match &tally.than {
                TallyThan::Column(c) => Some((c.entity, c.column.as_str())),
                TallyThan::Rows(_) | TallyThan::Int(_) => None,
            };
            let all: Vec<_> = added.map(|c| (q.related, c)).chain(than).collect();
            for &(ek, column) in &all {
                n.number(ek, column);
            }
            // `sum(Line.amount) <= 500` can fail only where an amount goes past 5.
            if let TallyThan::Int(than) = &tally.than {
                let of = |&(ek, column): &(EntityKey, &str)| ((ek, column.to_string()), *than);
                n.literals.extend(all.iter().map(of));
            }
            // Two counts compare no column.
            for pair in all.windows(2) {
                n.join(pair[0], pair[1]);
            }
        }
        // `.same(col, ..)`, `.below(col)` and `.above(col)` compare a column of two rows; a key column is read off its owner.
        let bodies = (applied_bodies(model).into_iter().map(|b| b.body))
            .chain(when_guards(model).filter_map(|ck| model.conditions[ck].body.as_ref()));
        for q in bodies.flat_map(|body| &body.quantifiers) {
            for PeerColumn { column, .. } in &q.peers {
                if model.column_fk(q.related, column).is_none() {
                    n.typed(model, q.related, column);
                    n.compare((q.related, column), (q.related, column));
                }
            }
        }
        // A guarded `chooses` value is read by its guard on the successor.
        for choice in &model.column_choices {
            if choice.values.iter().any(|v| v.guard.is_some()) {
                n.any.insert((choice.entity, choice.column.clone()));
            }
        }
        for (ek, entity) in &model.entities {
            for check in entity.columns.iter().flat_map(|c| &c.check_constraints) {
                n.check(model, ek, &check.expr);
            }
        }
        for prop in &model.temporal_properties {
            for e in prop.formula.exprs() {
                n.temporal(model, e);
            }
            // `unchanged` compares each column with itself in the successor, every value.
            if let crate::model::TemporalFormula::Unchanged { columns, .. } = &prop.formula {
                for col in columns {
                    n.name(col.entity, &col.column);
                }
            }
        }
        for ce in model
            .column_effects
            .iter()
            .filter(|ce| is_version(model, ce))
        {
            if n.any.contains(&(ce.entity, ce.column.clone())) {
                n.typed(model, ce.entity, &ce.column);
            }
        }
        // A read of a `@derived` column reads the columns of its expression, which may name
        // another derived column declared before it: repeat until nothing new is named.
        // Analysis rejects a cycle, so each column is expanded once.
        let mut expanded = HashSet::new();
        loop {
            let before = expanded.len();
            for (ek, entity) in &model.entities {
                for col in &entity.columns {
                    let Some(derived) = &col.derived_expr else {
                        continue;
                    };
                    let key = (ek, col.name.clone());
                    if !n.any.contains(&key) || !expanded.insert(key) {
                        continue;
                    }
                    match derived {
                        DerivedExpr::Logical(expr) => n.check(model, ek, expr),
                        DerivedExpr::Arith(_) | DerivedExpr::Moved(_) => {
                            for operand in derived.operands().unwrap_or_default() {
                                n.number(ek, operand);
                                // `left >= 500` needs an `amount` of 500 for `amount - used`.
                                n.join((ek, &col.name), (ek, operand));
                            }
                        }
                    }
                }
            }
            if expanded.len() == before {
                break;
            }
        }
        n.unique_sets(model);
        n.reads_now |= (model.column_effects.iter())
            .any(|ce| ce.value.reads_now() && n.numeric.contains(&(ce.entity, ce.column.clone())));
        n
    }

    /// A unique set compares the variation columns in it, row against row, when the lifecycle
    /// holds its other columns by value too. It names no number: a number nothing else reads
    /// has no value in the lifecycle but its base.
    fn unique_sets(&mut self, model: &SemanticModel) {
        for (ek, entity) in &model.entities {
            let singles = entity.columns.iter().filter(|c| c.is_unique);
            let sets = (singles.map(|c| vec![c.name.clone()]))
                .chain(model.unique_keys(ek).into_iter().map(|u| u.columns))
                .chain(
                    model
                        .primary_key_is_checkable(ek)
                        .then(|| entity.primary_key.clone()),
                );
            for set in sets {
                self.unique_set(model, ek, &set);
            }
        }
        // A filter may name a number that another set holds, so the sets are read until none
        // is new.
        let mut left: Vec<&DeclaredIndex> =
            model.declared_indexes.iter().filter(|d| d.unique).collect();
        loop {
            let before = left.len();
            left.retain(|d| {
                let held = self.unique_set(model, d.entity, &d.column_names());
                if held {
                    self.local(model, d.entity, &d.filter);
                }
                !held
            });
            if left.len() == before {
                break;
            }
        }
    }

    /// Names the variation columns of a unique set the lifecycle holds whole, and says whether
    /// it does.
    fn unique_set(&mut self, model: &SemanticModel, ek: EntityKey, set: &[String]) -> bool {
        let entity = &model.entities[ek];
        let column = |name: &String| entity.columns.iter().find(|c| c.name == *name);
        let held = |name: &String| {
            model.column_fk(ek, name).is_some()
                || column(name).is_some_and(|c| match c.col_type {
                    ColumnType::Enum(_) | ColumnType::Bool | ColumnType::Variation(_) => true,
                    ColumnType::String => false,
                    _ => c.derived_expr.is_none() && self.numeric.contains(&(ek, name.clone())),
                })
        };
        if !set.iter().all(held) {
            return false;
        }
        for name in set {
            if matches!(column(name), Some(c) if matches!(c.col_type, ColumnType::Variation(_))) {
                self.any.insert((ek, name.clone()));
            }
        }
        true
    }

    fn local(&mut self, model: &SemanticModel, ek: EntityKey, conds: &[EntityCondition]) {
        for cond in conds {
            match cond {
                EntityCondition::Equals { column, value } => self.value(ek, column, value),
                EntityCondition::Comparison(prop) => {
                    if !is_driven(model, ek, prop) {
                        self.comparison(model, ek, prop);
                    }
                }
            }
        }
    }

    fn check(&mut self, model: &SemanticModel, ek: EntityKey, expr: &CheckExpr) {
        for prop in expr.comparisons() {
            if !is_driven(model, ek, prop) {
                self.comparison(model, ek, prop);
            }
        }
    }

    fn name(&mut self, ek: EntityKey, column: &str) {
        self.any.insert((ek, column.to_string()));
    }

    fn join(&mut self, a: (EntityKey, &str), b: (EntityKey, &str)) {
        self.joined.push([a, b].map(|(ek, c)| (ek, c.to_string())));
    }

    fn compare(&mut self, a: (EntityKey, &str), b: (EntityKey, &str)) {
        self.join(a, b);
        let mut pair = [a, b].map(|(ek, c)| (ek, c.to_string()));
        pair.sort();
        self.compared.insert(pair);
    }

    fn number(&mut self, ek: EntityKey, column: &str) {
        self.name(ek, column);
        self.numeric.insert((ek, column.to_string()));
    }

    /// A column compared with or copied from another column: an Int var when it is Int- or
    /// Date-typed.
    fn typed(&mut self, model: &SemanticModel, ek: EntityKey, column: &str) {
        let numeric = model.entities[ek]
            .columns
            .iter()
            .any(|c| c.name == column && c.col_type.is_ordered());
        if numeric {
            self.number(ek, column);
        } else {
            self.name(ek, column);
        }
    }

    fn value(&mut self, ek: EntityKey, column: &str, value: &EffectValue) {
        if let EffectValue::Int(n) = value {
            self.number(ek, column);
            self.literals.push(((ek, column.to_string()), *n));
        } else {
            self.name(ek, column);
        }
    }

    fn comparison(&mut self, model: &SemanticModel, ek: EntityKey, prop: &ComparisonProp) {
        match &prop.rhs {
            CmpRhs::Column(c)
                if !prop.op.is_ordered() && links(model, (ek, &prop.lhs_column), (ek, c)) =>
            {
                return;
            }
            CmpRhs::Value(v) => return self.value(ek, &prop.lhs_column, v),
            CmpRhs::Values(vs) => {
                return vs.iter().for_each(|v| self.value(ek, &prop.lhs_column, v));
            }
            _ => {}
        }
        self.number(ek, &prop.lhs_column);
        match &prop.rhs {
            CmpRhs::Column(c) => {
                self.number(ek, c);
                self.compare((ek, &prop.lhs_column), (ek, c));
            }
            CmpRhs::IntLit(n) => self.literals.push(((ek, prop.lhs_column.clone()), *n)),
            CmpRhs::Value(_) | CmpRhs::Values(_) => {}
            CmpRhs::Now => self.reads_now = true,
        }
    }

    fn cross(&mut self, model: &SemanticModel, cond: &CrossEntityCondition) {
        if cond.seen_version(model).is_some() {
            return;
        }
        match cond {
            CrossEntityCondition::Equals { column, value } => {
                self.value(column.entity, &column.column, value)
            }
            CrossEntityCondition::Mark { .. } | CrossEntityCondition::Row { .. } => {}
            CrossEntityCondition::Comparison(prop) => {
                let ordered = prop.op.is_ordered();
                match &prop.rhs {
                    CrossCmpRhs::Column(c) if ordered => {
                        self.number(prop.lhs.entity, &prop.lhs.column);
                        self.number(c.entity, &c.column);
                        self.compare((prop.lhs.entity, &prop.lhs.column), (c.entity, &c.column));
                    }
                    CrossCmpRhs::Column(c)
                        if links(
                            model,
                            (prop.lhs.entity, &prop.lhs.column),
                            (c.entity, &c.column),
                        ) => {}
                    CrossCmpRhs::Column(c) => {
                        self.typed(model, prop.lhs.entity, &prop.lhs.column);
                        self.typed(model, c.entity, &c.column);
                        self.compare((prop.lhs.entity, &prop.lhs.column), (c.entity, &c.column));
                    }
                    CrossCmpRhs::IntLit(n) => {
                        self.value(prop.lhs.entity, &prop.lhs.column, &EffectValue::Int(*n));
                    }
                    CrossCmpRhs::Value(v) => self.value(prop.lhs.entity, &prop.lhs.column, v),
                    CrossCmpRhs::Values(vs) => vs
                        .iter()
                        .for_each(|v| self.value(prop.lhs.entity, &prop.lhs.column, v)),
                    CrossCmpRhs::Now => {
                        self.number(prop.lhs.entity, &prop.lhs.column);
                        self.reads_now = true;
                    }
                }
            }
        }
    }

    fn temporal(&mut self, model: &SemanticModel, expr: &TemporalExpr) {
        match expr {
            TemporalExpr::Atom(atom) => {
                let ek = atom.entity;
                let ordered = atom.op.is_ordered();
                match &atom.rhs {
                    TemporalRhs::Value(v) if !ordered => self.value(ek, &atom.column, v),
                    TemporalRhs::Values(vs) => {
                        vs.iter().for_each(|v| self.value(ek, &atom.column, v))
                    }
                    TemporalRhs::Column { entity: rk, column } => {
                        if ordered {
                            self.number(ek, &atom.column);
                            self.number(*rk, column);
                            self.compare((ek, &atom.column), (*rk, column));
                        } else if !links(model, (ek, &atom.column), (*rk, column)) {
                            // As a rule's `==` between columns: an Int column is a number.
                            // `name` alone makes no var for one, and a comparison of a
                            // column with no var is `UnsupportedComparison`.
                            self.typed(model, ek, &atom.column);
                            self.typed(model, *rk, column);
                            self.compare((ek, &atom.column), (*rk, column));
                        }
                    }
                    TemporalRhs::Value(v @ EffectValue::Int(_)) => self.value(ek, &atom.column, v),
                    _ => self.number(ek, &atom.column),
                }
            }
            TemporalExpr::Not(inner) => self.temporal(model, inner),
            TemporalExpr::And(a, b) | TemporalExpr::Or(a, b) => {
                self.temporal(model, a);
                self.temporal(model, b);
            }
        }
    }
}

/// The two columns name rows of one parent, so the comparison reads the owner vars and the
/// rows, and neither column is a number.
fn links(model: &SemanticModel, lhs: (EntityKey, &str), rhs: (EntityKey, &str)) -> bool {
    model.key_comparison(lhs, rhs).is_some()
}

/// A `drives(UC, E, cmp, bool)` names this comparison, so it reads a proposition var.
pub(super) fn is_driven(model: &SemanticModel, ek: EntityKey, prop: &ComparisonProp) -> bool {
    let key = prop.axis_key();
    model
        .proposition_effects
        .iter()
        .any(|pe| pe.entity == ek && pe.prop.axis_key() == key)
}

/// A `drives(UC, E.cmp, bool)` names a comparison over `column` of `ek`, on either side: its
/// truth moves with no step writing the column.
pub(super) fn drives_column(model: &SemanticModel, ek: EntityKey, column: &str) -> bool {
    (model.proposition_effects.iter()).any(|pe| {
        pe.entity == ek
            && (pe.prop.lhs_column == column
                || matches!(&pe.prop.rhs, CmpRhs::Column(c) if c == column))
    })
}

/// Driven proposition keys of an entity, in the order `states` has listed them: constraint
/// comparisons first, then the remaining `drives(.., cmp, bool)` keys.
pub(super) fn driven_props(model: &SemanticModel, ek: EntityKey) -> Vec<String> {
    let constraint_props = model
        .forbidden_constraints
        .iter()
        .filter(|c| c.entity == ek)
        .flat_map(EntityRule::comparisons)
        .chain(
            model
                .entity_invariants
                .iter()
                .filter(|c| c.entity == ek)
                .flat_map(|c| {
                    EntityCondition::comparisons(&c.guards)
                        .chain(EntityCondition::comparisons(&c.requireds))
                }),
        )
        .chain(
            model
                .required_constraints
                .iter()
                .filter(|c| c.entity == ek)
                .flat_map(EntityRule::comparisons),
        )
        .chain(
            model
                .exclusive_constraints
                .iter()
                .filter(|c| c.entity == ek)
                .flat_map(EntityRule::comparisons),
        );
    let effect_props = model
        .proposition_effects
        .iter()
        .filter(|pe| pe.entity == ek)
        .map(|pe| &pe.prop);
    let mut keys: Vec<String> = Vec::new();
    for prop in constraint_props.chain(effect_props) {
        let key = prop.axis_key();
        if is_driven(model, ek, prop) && !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}
