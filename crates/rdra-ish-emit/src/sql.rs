//! `export --kind sql`: the logical data model as SQL DDL for one dialect.
//!
//! Tables come from `entity` declarations, keys from `@pk`, `@unique`, and `relate`, indexes
//! from `@index` and every foreign key, and `CHECK` constraints from every entity-local rule
//! (`@check`, `forbidden`, `invariant`, `required`, `exclusive`), named as `check` and
//! `verify` name them. A rule reads a comparison with a null operand as false, except `!=`
//! (docs/language-reference.md, "Null"); SQL would read it as unknown, which a `CHECK`
//! accepts, so each comparison is written out with its null case. Rules the schema cannot
//! enforce (several entities, related rows other than `.at_most(1, ...)`, minimum
//! cardinality, a condition guard, `now`) close the script as a comment, by name.

use std::collections::{BTreeMap, BTreeSet};

use crate::codegen::ir::Obligation;
use crate::{EmitError, Emitter, View};
use rdra_ish_core::lifecycle::{Bounds, InvKind, Invariant, ModelRef, Scope, TransitionSystem};
use rdra_ish_core::model::{
    ArithExpr, ArithOperand, CheckExpr, CmpOpModel, CmpRhs, ColumnType, ComparisonProp,
    DeclaredIndex, DefaultFn, DerivedExpr, EffectValue, Entity, EntityCondition, EntityKey,
    ForeignKey, IdGeneration, ModelColumn, MovedDate, Number, RefAction, RuleRef, SemanticModel,
};
use rdra_ish_syntax::ast::ArithOp;

/// The SQL dialect a script is written for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    /// PostgreSQL: `CREATE TYPE ... AS ENUM`, `TIMESTAMPTZ`, foreign keys added after every
    /// table exists.
    Postgres,
    /// SQLite: Enum values as a `CHECK`, temporal columns as ISO-8601 text, foreign keys
    /// inline (SQLite resolves them when it uses them).
    Sqlite,
}

impl Dialect {
    pub fn as_str(self) -> &'static str {
        match self {
            Dialect::Postgres => "postgres",
            Dialect::Sqlite => "sqlite",
        }
    }
}

pub struct SqlEmitter {
    pub dialect: Dialect,
}

/// The rules a schema of `dialect` does not enforce, by the names `check` and `verify` report,
/// each with why: the rules the script's "Not enforced by this schema" comment lists, which
/// the application or a trigger keeps.
pub fn unenforced_rules(model: &SemanticModel, dialect: Dialect) -> Vec<(String, &'static str)> {
    Script::new(model, dialect)
        .obligations()
        .into_iter()
        .map(|r| (r.name, r.why))
        .collect()
}

/// Which of `obligations` the constraints of a schema of `dialect` keep.
pub fn kept_obligations<'o>(
    model: &SemanticModel,
    dialect: Dialect,
    obligations: &'o [Obligation],
) -> Vec<&'o str> {
    let script = Script::new(model, dialect);
    let schema = script.document();
    let named: String = statement_lines(&schema)
        .into_iter()
        .map(|(head, line)| if line.is_empty() { head } else { line })
        .collect::<Vec<_>>()
        .join("\n");
    let computed = |entity: &str, column: &str| {
        let (_, entity) = model.entities.iter().find(|(_, e)| e.id == entity)?;
        let column = entity.columns.iter().find(|c| c.name == column)?;
        script.computed_by(entity, column, column.derived_expr.as_ref()?)
    };
    let kept = |o: &&Obligation| match o.subject.kind {
        // Every key and every unique set of the model has its constraint or index.
        "reference" | "unique" | "on-delete" | "on-update" => true,
        // A constraint of a rule has the rule's name.
        "check" | "invariant" | "min-children" | "max-children" | "no-overlap" => {
            named.contains(&ident(&o.name))
        }
        "derived" => {
            let of = o.subject.entity.iter().zip(&o.subject.columns).next();
            of.is_some_and(|(entity, column)| computed(entity, column).is_some())
        }
        _ => false,
    };
    let kept = obligations.iter().filter(kept);
    kept.map(|o| o.name.as_str()).collect()
}

/// The lines of the schema `export --kind sql` writes that `text`, a schema file, lacks, each with
/// the first line of its statement. Comments do not count, and neither does an index that keeps no
/// rule. What `text` has besides is its own.
pub fn missing_lines(model: &SemanticModel, dialect: Dialect, text: &str) -> Vec<String> {
    let schema = Script::new(model, dialect).document();
    let held: BTreeSet<_> = statement_lines(text).into_iter().collect();
    let mut missing = statement_lines(&schema);
    missing.retain(|line| !held.contains(line));
    let shown = missing.into_iter().map(|(head, line)| match line {
        "" => head.to_string(),
        line => format!("{head} {line}"),
    });
    shown.collect()
}

/// Each line of `sql` with the first line of its statement, and that line with an empty one.
fn statement_lines(sql: &str) -> Vec<(&str, &str)> {
    let mut head = "";
    let mut lines = Vec::new();
    for line in sql.lines() {
        let line = line.split(" /*").next().unwrap_or_default().trim();
        let line = line.trim_end_matches([',', ';']);
        if line.is_empty() || line.starts_with("--") || line.starts_with("CREATE INDEX ") {
            continue;
        }
        if ["CREATE ", "ALTER "].iter().any(|w| line.starts_with(w)) {
            head = line;
            lines.push((line, ""));
        } else {
            lines.push((head, line));
        }
    }
    lines
}

impl Emitter for SqlEmitter {
    fn emit(&self, model: &SemanticModel, _view: &View) -> Result<String, EmitError> {
        Ok(Script::new(model, self.dialect).document())
    }
}

/// A rule the script enforces as a `CHECK`, or lists as an obligation.
#[derive(Clone)]
pub(crate) struct Rule {
    pub(crate) name: String,
    /// The rule's `.label("...")`.
    pub(crate) label: Option<String>,
    /// `CHECK (...)` body; `None` when the schema cannot enforce the rule.
    check: Option<String>,
    /// Why the schema cannot enforce it.
    pub(crate) why: &'static str,
    /// The rule as the model writes it.
    pub(crate) text: String,
    /// The first entity a rule over several rows binds; `None` for an entity-local rule.
    pub(crate) entity: Option<String>,
}

impl Rule {
    /// `"label": text`, or the text alone for a rule without a label.
    pub(crate) fn described(&self) -> String {
        match &self.label {
            Some(label) => format!("\"{}\": {}", one_line(label), self.text),
            None => self.text.clone(),
        }
    }
}

pub(crate) struct Script<'m> {
    model: &'m SemanticModel,
    dialect: Dialect,
    /// The system `check` builds, for the rule names it prints.
    invariants: Vec<Invariant>,
    /// The system's entity ids, by `EntId`.
    entity_ids: Vec<String>,
}

impl<'m> Script<'m> {
    pub(crate) fn new(model: &'m SemanticModel, dialect: Dialect) -> Self {
        let ts = TransitionSystem::build(model, Bounds::STATES, &Scope::ALL).ts;
        Script {
            model,
            dialect,
            invariants: ts.invariants().to_vec(),
            entity_ids: ts.entities().iter().map(|e| e.id.clone()).collect(),
        }
    }

    /// The rules the schema leaves to the application: each table's rules without a `CHECK`,
    /// table by table, then the rules over several rows.
    fn obligations(&self) -> Vec<Rule> {
        self.entities()
            .into_iter()
            .flat_map(|(key, entity)| self.entity_rules(key, entity))
            .filter(|r| r.check.is_none())
            .chain(self.no_overlap_obligations())
            .chain(self.unindexed_obligations())
            .collect()
    }

    fn entities(&self) -> Vec<(EntityKey, &'m Entity)> {
        let mut entities: Vec<_> = self.model.entities.iter().collect();
        entities.sort_by_key(|(_, e)| e.id.as_str());
        entities
    }

    fn document(&self) -> String {
        let mut out = format!(
            "-- Generated by rdra-ish export --kind sql --dialect {} from the logical data model.\n\
             -- CHECK constraints carry the names check and verify report.\n\n",
            self.dialect.as_str()
        );
        out.push_str(&self.no_overlap_extension());
        let types = self.enum_types();
        if !types.is_empty() {
            out.push_str(match self.dialect {
                Dialect::Postgres => "-- Types\n\n",
                Dialect::Sqlite => {
                    "-- Value sets: SQLite has no enum type, so each column checks its values.\n\n"
                }
            });
            for ty in types {
                out.push_str(&ty);
                out.push_str("\n\n");
            }
        }
        if !self.model.entities.is_empty() {
            out.push_str("-- Tables\n\n");
        }
        for (key, entity) in self.entities() {
            let rules = self.entity_rules(key, entity);
            out.push_str(&self.table(key, entity, &rules));
            out.push('\n');
            let indexes = self.indexes(key, entity).into_iter();
            for statement in indexes.chain(self.no_overlap_constraints(key)) {
                out.push_str(&statement);
                out.push('\n');
            }
            out.push('\n');
        }
        if self.dialect == Dialect::Postgres {
            let fks: Vec<String> = self
                .entities()
                .into_iter()
                .flat_map(|(key, entity)| {
                    self.foreign_keys(key)
                        .into_iter()
                        .map(move |fk| self.alter_foreign_key(entity, fk))
                })
                .collect();
            if !fks.is_empty() {
                out.push_str("-- Foreign keys\n\n");
                for fk in fks {
                    out.push_str(&fk);
                    out.push('\n');
                }
            }
        }
        out.push_str(&self.reads_section());
        let obligations = self.obligations();
        if !obligations.is_empty() {
            out.push_str(
                "\n-- Not enforced by this schema: the application or a trigger keeps these rules.\n",
            );
            for rule in obligations {
                out.push_str(&format!(
                    "-- {} ({}): {}\n",
                    rule.name,
                    rule.why,
                    rule.described()
                ));
            }
        }
        while out.ends_with("\n\n") {
            out.pop();
        }
        out
    }

    // ── Types ───────────────────────────────────────────────────────────────

    /// PostgreSQL: a `CREATE TYPE` per inline Enum column and per variation, a variation's
    /// under a comment with its label and its values' labels. SQLite: that comment alone
    /// per variation, since its columns check their values.
    fn enum_types(&self) -> Vec<String> {
        let mut types = Vec::new();
        if self.dialect == Dialect::Postgres {
            for (_, entity) in self.entities() {
                for column in &entity.columns {
                    if let ColumnType::Enum(values) = &column.col_type {
                        types.push(create_enum(&enum_type_name(entity, column), values));
                    }
                }
            }
        }
        let mut variations: Vec<_> = self.model.variations.values().collect();
        variations.sort_by_key(|v| v.id.as_str());
        for variation in variations {
            let note = variation_note(variation);
            types.push(match self.dialect {
                Dialect::Postgres => {
                    format!(
                        "{note}\n{}",
                        create_enum(&variation.id, &variation.value_names())
                    )
                }
                Dialect::Sqlite => note,
            });
        }
        types
    }

    fn column_type(&self, entity: &Entity, column: &ModelColumn) -> String {
        let pg = self.dialect == Dialect::Postgres;
        let detail = column.detail;
        match &column.col_type {
            // The generated code and OpenAPI hold an `Int` in 64 bits. SQLite has one integer type, and
            // numbers a key by this name of it alone.
            ColumnType::Int => if pg { "BIGINT" } else { "INTEGER" }.to_string(),
            ColumnType::String => match detail.length {
                Some(n) => format!("VARCHAR({n})"),
                None => "TEXT".to_string(),
            },
            ColumnType::Money | ColumnType::Decimal => match (detail.precision, detail.scale) {
                (Some(p), Some(s)) => format!("NUMERIC({p}, {s})"),
                _ => "NUMERIC".to_string(),
            },
            ColumnType::DateTime if pg && detail.time_zone == Some(false) => {
                "TIMESTAMP".to_string()
            }
            ColumnType::DateTime if pg => "TIMESTAMPTZ".to_string(),
            ColumnType::Date if pg => "DATE".to_string(),
            ColumnType::DateTime | ColumnType::Date => "TEXT".to_string(),
            ColumnType::Bool => "BOOLEAN".to_string(),
            ColumnType::Enum(_) if pg => ident(&enum_type_name(entity, column)),
            ColumnType::Variation(key) if pg => self
                .model
                .variations
                .get(*key)
                .map_or_else(|| "TEXT".to_string(), |v| ident(&v.id)),
            ColumnType::Enum(_) | ColumnType::Variation(_) => "TEXT".to_string(),
        }
    }

    /// The values of an Enum or variation column, for SQLite's `CHECK (col IN (...))`.
    fn enum_values(&self, column: &ModelColumn) -> Option<Vec<String>> {
        match &column.col_type {
            ColumnType::Enum(values) => Some(values.clone()),
            ColumnType::Variation(key) => self.model.variations.get(*key).map(|v| v.value_names()),
            _ => None,
        }
    }

    // ── Tables ──────────────────────────────────────────────────────────────

    fn table(&self, key: EntityKey, entity: &Entity, rules: &[Rule]) -> String {
        let mut lines: Vec<String> = entity
            .columns
            .iter()
            .map(|c| self.column_def(entity, c))
            .collect();
        if !entity.primary_key.is_empty() {
            lines.push(format!("PRIMARY KEY ({})", idents(&entity.primary_key)));
        }
        for unique in self.unique_sets(key, entity) {
            if self.live_predicate(key, &unique).is_none() {
                lines.push(format!("UNIQUE ({})", idents(&unique)));
            }
        }
        if self.dialect == Dialect::Sqlite {
            for column in &entity.columns {
                if let Some(values) = self.enum_values(column) {
                    lines.push(format!(
                        "CONSTRAINT {} CHECK ({} IN ({}))",
                        made_name(&format!("{}_{}_values", entity.table_name(), column.name)),
                        ident(&column.name),
                        values
                            .iter()
                            .map(|v| string(v))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                // SQLite holds a number past its floats as `Inf`, which the generated code
                // cannot read back.
                if matches!(column.col_type, ColumnType::Money | ColumnType::Decimal) {
                    lines.push(format!(
                        "CONSTRAINT {} CHECK ({} BETWEEN -1e308 AND 1e308)",
                        made_name(&format!("{}_{}_finite", entity.table_name(), column.name)),
                        ident(&column.name),
                    ));
                }
            }
            for fk in self.foreign_keys(key) {
                lines.push(self.foreign_key_clause(entity, fk));
            }
        }
        for rule in rules {
            if let Some(check) = &rule.check {
                let constraint = format!("CONSTRAINT {} CHECK ({check})", made_name(&rule.name));
                lines.push(match &rule.label {
                    Some(label) => format!("-- {}\n  {constraint}", one_line(label)),
                    None => constraint,
                });
            }
        }
        let mut out = String::new();
        let note = table_note(entity);
        if !note.is_empty() {
            out.push_str(&format!("-- {note}\n"));
        }
        out.push_str(&format!("CREATE TABLE {} (\n", ident(entity.table_name())));
        out.push_str(
            &lines
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join(",\n"),
        );
        out.push_str("\n);");
        out
    }

    fn column_def(&self, entity: &Entity, column: &ModelColumn) -> String {
        let mut def = format!(
            "{} {}",
            ident(&column.name),
            self.column_type(entity, column)
        );
        if let Some(expr) = &column.derived_expr {
            // Without `@null` it may be null still, where a column it reads is.
            if !self.nullable(entity, &column.name) {
                def.push_str(" NOT NULL");
            }
            if let Some(sql) = self.computed_by(entity, column, expr) {
                let storage = match self.dialect {
                    Dialect::Postgres => "STORED",
                    Dialect::Sqlite => "VIRTUAL",
                };
                def.push_str(&format!(" GENERATED ALWAYS AS ({sql}) {storage}"));
            }
            return with_note(def, column);
        }
        if !column.is_nullable {
            def.push_str(" NOT NULL");
        }
        let (computed, note) = self.computed(column);
        if let Some(clause) = computed {
            def.push_str(&format!(" {clause}"));
        } else if let Some(default) = column.default_val.as_deref() {
            if let Some(value) = self.default_literal(column, default) {
                def.push_str(&format!(" DEFAULT {value}"));
            }
        }
        let def = with_note(def, column);
        match note {
            Some(note) if def.ends_with(" */") => {
                format!("{}; {note} */", &def[..def.len() - 3])
            }
            Some(note) => format!("{def} /* {note} */"),
            None => def,
        }
    }

    /// What the database computes for the column (`@generated`, `@default(now())`), as a
    /// clause; and, when the dialect has no clause for it, what the application does.
    fn computed(&self, column: &ModelColumn) -> (Option<String>, Option<String>) {
        let pg = self.dialect == Dialect::Postgres;
        if column.is_version {
            // Optimistic locking: `UPDATE ... SET v = v + 1 WHERE id = ? AND v = ?`.
            let note = "version: each update checks it and adds 1".to_string();
            let clause = column
                .default_val
                .is_none()
                .then(|| "DEFAULT 1".to_string());
            return (clause, Some(note));
        }
        let mut note = column
            .on_update
            .map(|f| format!("on update: {} (trigger or application)", f.as_str()));
        let clause = match (column.generated, column.default_fn) {
            (Some(IdGeneration::Identity), _) if pg => {
                let first = (column.range.as_ref()).and_then(|range| range.first_positive());
                let start = match first {
                    None | Some(1) => String::new(),
                    Some(first) => format!(" (START WITH {first} MINVALUE {first})"),
                };
                Some(format!("GENERATED BY DEFAULT AS IDENTITY{start}"))
            }
            (Some(IdGeneration::Identity), _) => {
                // A single INTEGER primary key is the rowid, which SQLite numbers.
                None
            }
            (Some(IdGeneration::Uuid), _) | (None, Some(DefaultFn::Uuid)) if pg => {
                Some("DEFAULT gen_random_uuid()::text".to_string())
            }
            (Some(how), _) => {
                note = Some(join_notes(
                    note,
                    format!("{} generated by the application", how.as_str()),
                ));
                None
            }
            (None, Some(DefaultFn::Uuid)) => {
                note = Some(join_notes(
                    note,
                    "default: uuid() by the application".to_string(),
                ));
                None
            }
            (None, Some(DefaultFn::Now)) => Some(match column.col_type {
                ColumnType::Date => "DEFAULT CURRENT_DATE".to_string(),
                _ => "DEFAULT CURRENT_TIMESTAMP".to_string(),
            }),
            (None, None) => None,
        };
        (clause, note)
    }

    fn default_literal(&self, column: &ModelColumn, default: &str) -> Option<String> {
        if default == "null" {
            return None;
        }
        Some(match &column.col_type {
            ColumnType::Bool => match default.to_ascii_lowercase().as_str() {
                "true" => "TRUE".to_string(),
                "false" => "FALSE".to_string(),
                _ => return None,
            },
            ColumnType::Int | ColumnType::Money | ColumnType::Decimal
                if default.parse::<f64>().is_ok() =>
            {
                default.to_string()
            }
            _ => string(default),
        })
    }

    /// Composite unique sets and single-column `@unique`, each once, in column order.
    fn unique_sets(&self, key: EntityKey, entity: &Entity) -> Vec<Vec<String>> {
        let mut sets: Vec<Vec<String>> = entity
            .columns
            .iter()
            .filter(|c| c.is_unique && !(entity.primary_key == [c.name.clone()]))
            .map(|c| vec![c.name.clone()])
            .collect();
        for unique in self.model.unique_keys(key) {
            if !sets.iter().any(|s| same_set(s, &unique.columns)) {
                sets.push(unique.columns.clone());
            }
        }
        sets
    }

    fn indexes(&self, key: EntityKey, entity: &Entity) -> Vec<String> {
        let mut covered: Vec<Vec<String>> = Vec::new();
        if !entity.primary_key.is_empty() {
            covered.push(entity.primary_key.clone());
        }
        let mut live = Vec::new();
        for unique in self.unique_sets(key, entity) {
            match self.live_predicate(key, &unique) {
                // A partial index does not hold every row, so it covers no foreign key.
                Some(pred) => live.push(format!(
                    "CREATE UNIQUE INDEX {} ON {} ({}) WHERE {pred};",
                    made_name(&format!(
                        "{}_{}_live_key",
                        entity.table_name(),
                        unique.join("_")
                    )),
                    ident(entity.table_name()),
                    idents(&unique)
                )),
                None => covered.push(unique),
            }
        }
        live.extend(self.at_most_one_indexes(key));
        live.extend(self.declared_indexes(key));
        let whole = |d: &&DeclaredIndex| d.entity == key && d.filter.is_empty();
        covered
            .extend((self.model.declared_indexes.iter().filter(whole)).map(|d| d.column_names()));
        let mut wanted: Vec<Vec<String>> = Vec::new();
        for columns in &entity.indexes {
            if !wanted.contains(columns) {
                wanted.push(columns.clone());
            }
        }
        // A foreign key is read on every join and on each delete of its parent.
        for fk in self.foreign_keys(key) {
            let columns: Vec<String> = fk.columns.iter().map(|(c, _)| c.clone()).collect();
            let has_prefix = |set: &Vec<String>| set.starts_with(&columns);
            if !covered.iter().any(has_prefix) && !wanted.iter().any(has_prefix) {
                wanted.push(columns);
            }
        }
        live.extend(wanted.into_iter().map(|columns| {
            format!(
                "CREATE INDEX {} ON {} ({});",
                made_name(&format!(
                    "{}_{}_idx",
                    entity.table_name(),
                    columns.join("_")
                )),
                ident(entity.table_name()),
                idents(&columns)
            )
        }));
        live
    }

    /// On an entity with a `@soft_delete` column, a declared unique set holds among the rows
    /// not deleted: the condition a partial unique index keeps them by. `None` for a key a
    /// relate makes (1:1, junction) or one a foreign key references, which hold over every
    /// row, and on an entity without the marker.
    fn live_predicate(&self, key: EntityKey, set: &[String]) -> Option<String> {
        self.model.live_marker(key, set).and_then(live_condition)
    }

    // ── Foreign keys ────────────────────────────────────────────────────────

    fn foreign_keys(&self, key: EntityKey) -> Vec<&'m ForeignKey> {
        self.model
            .foreign_keys()
            .map(|(_, fk)| fk)
            .filter(|fk| fk.child == key && !fk.columns.is_empty())
            .collect()
    }

    fn foreign_key_clause(&self, entity: &Entity, fk: &ForeignKey) -> String {
        let parent = &self.model.entities[fk.parent];
        let child_cols: Vec<String> = fk.columns.iter().map(|(c, _)| c.clone()).collect();
        let parent_cols: Vec<String> = fk.columns.iter().map(|(_, p)| p.clone()).collect();
        let mut clause = format!(
            "CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({})",
            made_name(&format!(
                "{}_{}_fkey",
                entity.table_name(),
                child_cols.join("_")
            )),
            idents(&child_cols),
            ident(parent.table_name()),
            idents(&parent_cols)
        );
        if let Some(action) = fk.on_delete {
            clause.push_str(&format!(" ON DELETE {}", ref_action(action)));
        }
        if let Some(action) = fk.on_update {
            clause.push_str(&format!(" ON UPDATE {}", ref_action(action)));
        }
        clause
    }

    fn alter_foreign_key(&self, entity: &Entity, fk: &ForeignKey) -> String {
        format!(
            "ALTER TABLE {} ADD {};",
            ident(entity.table_name()),
            self.foreign_key_clause(entity, fk)
        )
    }

    // ── Rules ───────────────────────────────────────────────────────────────

    /// The name `check` gives the rule declared at `fact`, and its label.
    fn rule_name(&self, fact: &ModelRef, fallback: String) -> (String, Option<String>) {
        self.invariants
            .iter()
            .find(|inv| inv.site.fact == *fact)
            .map_or((fallback, None), |inv| {
                (inv.name.clone(), inv.label.clone())
            })
    }

    fn guarded(&self, rule: RuleRef) -> bool {
        self.model.rule_guards.iter().any(|g| g.rule == rule)
    }

    pub(crate) fn entity_rules(&self, key: EntityKey, entity: &Entity) -> Vec<Rule> {
        let model = self.model;
        let mut rules = Vec::new();
        for column in &entity.columns {
            let fact = ModelRef::Column {
                entity: key,
                column: column.name.clone(),
            };
            let names: Vec<&Invariant> = self
                .invariants
                .iter()
                .filter(|inv| inv.text.kind() == InvKind::Check && inv.site.fact == fact)
                .collect();
            for (i, check) in column.check_constraints.iter().enumerate() {
                let name = names.get(i).map_or_else(
                    || (format!("Check_{}_{}_{i}", entity.id, column.name), None),
                    |inv| (inv.name.clone(), inv.label.clone()),
                );
                rules.push(self.rule(
                    name,
                    self.check_expr(entity, &check.expr),
                    check.expr.display(),
                    false,
                ));
            }
            rules.extend(self.value_rules(key, entity, column));
        }
        for (i, c) in model.forbidden_constraints.iter().enumerate() {
            if c.entity != key {
                continue;
            }
            let name = self.rule_name(
                &ModelRef::Forbidden(i),
                format!("Forbidden_{}_{i}", entity.id),
            );
            let conds = self.conjuncts(entity, &c.conditions);
            let check = conds.map(|c| format!("NOT ({})", and(&c)));
            let text = local_text(&c.conditions);
            rules.push(self.rule(name, check, text, self.guarded(RuleRef::Forbidden(i))));
        }
        for (i, c) in model.entity_invariants.iter().enumerate() {
            if c.entity != key {
                continue;
            }
            let name = self.rule_name(
                &ModelRef::EntityInvariant(i),
                format!("Inv_{}_{i}", entity.id),
            );
            let guards = self.conjuncts(entity, &c.guards);
            let reqs = self.conjuncts(entity, &c.requireds);
            let check = match (guards, reqs) {
                (Some(g), Some(r)) if !g.is_empty() => {
                    Some(format!("NOT ({}) OR ({})", and(&g), and(&r)))
                }
                (Some(_), Some(r)) => Some(and(&r)),
                _ => None,
            };
            let text = format!(
                "when {} then {}",
                local_text(&c.guards),
                local_text(&c.requireds)
            );
            rules.push(self.rule(name, check, text, self.guarded(RuleRef::Invariant(i))));
        }
        for (i, c) in model.required_constraints.iter().enumerate() {
            if c.entity != key {
                continue;
            }
            let name = self.rule_name(
                &ModelRef::Required(i),
                format!("Required_{}_{i}", entity.id),
            );
            let check = self.conjuncts(entity, &c.conditions).map(|c| and(&c));
            let text = local_text(&c.conditions);
            rules.push(self.rule(name, check, text, false));
        }
        for (i, c) in model.exclusive_constraints.iter().enumerate() {
            if c.entity != key {
                continue;
            }
            let name = self.rule_name(
                &ModelRef::Exclusive(i),
                format!("Exclusive_{}_{i}", entity.id),
            );
            // At most one of the conditions holds.
            let check = self.conjuncts(entity, &c.conditions).map(|conds| {
                let terms: Vec<String> = conds
                    .iter()
                    .map(|c| format!("(CASE WHEN {c} THEN 1 ELSE 0 END)"))
                    .collect();
                format!("{} <= 1", terms.join(" + "))
            });
            let text = local_text(&c.conditions);
            rules.push(self.rule(name, check, text, false));
        }
        rules
    }

    /// The column's `@range`, its `@format`, and its length where the type of the column does not
    /// hold it: a `VARCHAR(n)` holds the longest in PostgreSQL alone. A foreign key has the values
    /// of its parent, which is held to them.
    fn value_rules(&self, key: EntityKey, entity: &Entity, column: &ModelColumn) -> Vec<Rule> {
        if self.model.column_fk(key, &column.name).is_some() {
            return Vec::new();
        }
        let name = ident(&column.name);
        let within = |value: &str, min: Option<String>, max: Option<String>| match (min, max) {
            (None, None) => None,
            (Some(min), None) => Some(format!("{value} >= {min}")),
            (None, Some(max)) => Some(format!("{value} <= {max}")),
            (Some(min), Some(max)) => Some(format!("{value} >= {min} AND {value} <= {max}")),
        };
        let mut rules = Vec::new();
        let mut rule = |kind: &str, check: Option<String>, words: Option<String>| {
            if let (Some(check), Some(words)) = (check, words) {
                rules.push(self.rule(
                    (format!("{kind}_{}_{}", entity.id, column.name), None),
                    Some(check),
                    format!("{} {words}", column.name),
                    false,
                ));
            }
        };
        if let Some(range) = &column.range {
            let bound = |n: &Option<Number>| n.as_ref().map(Number::to_string);
            let check = within(&name, bound(&range.min), bound(&range.max));
            rule("Range", check, Some(range.words()));
        }
        let (length, max) = match self.dialect {
            Dialect::Postgres => ("char_length", None),
            Dialect::Sqlite => ("length", column.detail.length),
        };
        let bound = |n: Option<u32>| n.map(|n| n.to_string());
        let check = within(
            &format!("{length}({name})"),
            bound(column.detail.min_length),
            bound(max),
        );
        rule("Length", check, column.detail.length_words());
        if let Some(format) = column.format {
            let matches = format!("{name} ~ {}", string(format.pattern()));
            let mut format = self.rule(
                (format!("Format_{}_{}", entity.id, column.name), None),
                (self.dialect == Dialect::Postgres).then_some(matches),
                format!("{} is {}", column.name, format.words()),
                false,
            );
            if format.check.is_none() {
                format.why = "SQLite has no regular expressions";
            }
            rules.push(format);
        }
        rules
    }

    fn rule(
        &self,
        (name, label): (String, Option<String>),
        check: Option<String>,
        text: String,
        guarded: bool,
    ) -> Rule {
        let (check, why) = match (check, guarded) {
            (_, true) => (None, "guarded by a condition"),
            (None, false) => (None, "reads now"),
            (Some(c), false) => (Some(c), ""),
        };
        Rule {
            name,
            label,
            check,
            why,
            text,
            entity: None,
        }
    }

    /// The rules over several rows, by the names `check` gives them.
    pub(crate) fn model_obligations(&self) -> Vec<Rule> {
        self.invariants
            .iter()
            .filter_map(|inv| {
                let why = match inv.text.kind() {
                    InvKind::CrossForbidden | InvKind::CrossInvariant => "several entities",
                    InvKind::Quantifier => "related rows",
                    InvKind::MinCard => "minimum cardinality",
                    InvKind::MaxCard => "maximum cardinality",
                    _ => return None,
                };
                let ts_entity = inv
                    .binders
                    .first()
                    .map(|e| self.entity_ids[e.index()].clone());
                Some(Rule {
                    name: inv.name.clone(),
                    label: inv.label.clone(),
                    check: None,
                    why,
                    text: inv_text(inv),
                    entity: ts_entity,
                })
            })
            .collect()
    }

    /// Each equality and comparison as a two-valued SQL condition; `None` when one reads `now`.
    fn conjuncts(&self, entity: &Entity, conds: &[EntityCondition]) -> Option<Vec<String>> {
        let mut out = Vec::new();
        for (column, value) in EntityCondition::equals(conds) {
            out.push(self.compare(
                entity,
                column,
                CmpOpModel::Eq,
                &CmpRhs::Value(value.clone()),
            )?);
        }
        for prop in EntityCondition::comparisons(conds) {
            out.push(self.compare(entity, &prop.lhs_column, prop.op, &prop.rhs)?);
        }
        Some(out)
    }

    fn check_expr(&self, entity: &Entity, expr: &CheckExpr) -> Option<String> {
        Some(match expr {
            CheckExpr::Cmp(p) => self.compare(entity, &p.lhs_column, p.op, &p.rhs)?,
            CheckExpr::Not(inner) => format!("NOT ({})", self.check_expr(entity, inner)?),
            CheckExpr::And(a, b) => format!(
                "({}) AND ({})",
                self.check_expr(entity, a)?,
                self.check_expr(entity, b)?
            ),
            CheckExpr::Or(a, b) => format!(
                "({}) OR ({})",
                self.check_expr(entity, a)?,
                self.check_expr(entity, b)?
            ),
        })
    }

    fn nullable(&self, entity: &Entity, column: &str) -> bool {
        let column = entity.columns.iter().find(|c| c.name == column);
        column.is_none_or(|c| nulls::may_be_null(entity, c))
    }

    /// `lhs op rhs` as a rule reads it: a null operand satisfies `!=` and nothing else.
    fn compare(&self, entity: &Entity, lhs: &str, op: CmpOpModel, rhs: &CmpRhs) -> Option<String> {
        let col = ident(lhs);
        let lhs_null = self.nullable(entity, lhs);
        Some(match rhs {
            CmpRhs::Now => return None,
            // A list of plain values is `IN (...)`; a null `col` is in no list and outside
            // every one, as `==` and `!=` read it.
            CmpRhs::Values(values)
                if values
                    .iter()
                    .all(|v| !matches!(v, EffectValue::Null | EffectValue::Present)) =>
            {
                let list: Vec<String> = values.iter().map(literal).collect();
                let list = list.join(", ");
                match (op, lhs_null) {
                    (CmpOpModel::NotIn, false) => format!("{col} NOT IN ({list})"),
                    (CmpOpModel::NotIn, true) => {
                        format!("({col} IS NULL OR {col} NOT IN ({list}))")
                    }
                    (_, false) => format!("{col} IN ({list})"),
                    (_, true) => format!("({col} IS NOT NULL AND {col} IN ({list}))"),
                }
            }
            CmpRhs::Values(values) => {
                let (each, join) = match op {
                    CmpOpModel::NotIn => (CmpOpModel::Ne, " AND "),
                    _ => (CmpOpModel::Eq, " OR "),
                };
                let parts: Option<Vec<String>> = values
                    .iter()
                    .map(|v| self.compare(entity, lhs, each, &CmpRhs::Value(v.clone())))
                    .collect();
                format!("({})", parts?.join(join))
            }
            CmpRhs::Value(EffectValue::Null) => match op {
                CmpOpModel::Ne => format!("{col} IS NOT NULL"),
                _ => format!("{col} IS NULL"),
            },
            CmpRhs::Value(EffectValue::Present) => match op {
                CmpOpModel::Ne => format!("{col} IS NULL"),
                _ => format!("{col} IS NOT NULL"),
            },
            CmpRhs::Value(v) => guard_nulls(&[(&col, lhs_null)], op, &col, &literal(v)),
            CmpRhs::IntLit(n) => guard_nulls(&[(&col, lhs_null)], op, &col, &n.to_string()),
            CmpRhs::Column(other) => {
                let rcol = ident(other);
                let rhs_null = self.nullable(entity, other);
                guard_nulls(&[(&col, lhs_null), (&rcol, rhs_null)], op, &col, &rcol)
            }
        })
    }

    /// A `@derived` expression, read with SQL's three-valued logic, which is the meaning a
    /// derived value has (docs/state-derivation.md); `None` when it reads `now`, which a
    /// generated column cannot, and as [`Self::moved`].
    fn derived(&self, entity: &Entity, expr: &DerivedExpr) -> Option<String> {
        match expr {
            DerivedExpr::Arith(ArithExpr { lhs, op, rhs }) => {
                let op = match op {
                    ArithOp::Add => "+",
                    ArithOp::Sub => "-",
                    ArithOp::Mul => "*",
                };
                let operand = |o: &ArithOperand| match o {
                    ArithOperand::Column(c) => self.operand(entity, c),
                    ArithOperand::Int(n) => n.to_string(),
                };
                Some(format!("{} {op} {}", operand(lhs), operand(rhs)))
            }
            DerivedExpr::Moved(date) => self.moved(entity, date),
            DerivedExpr::Logical(expr) => self.sql_logic(entity, expr),
        }
    }

    /// A date moved by a length of time; `None` for a `DateTime` in SQLite, whose date functions
    /// drop the digits past a millisecond and write another form of text. PostgreSQL refuses a
    /// generated column that adds to a time with a zone, since a day of some zones is not 24 hours
    /// long, so it is moved in UTC.
    fn moved(&self, entity: &Entity, date: &MovedDate) -> Option<String> {
        let base = self.operand(entity, &date.column);
        let shift = &date.shift;
        let sign = if shift.minus() { '-' } else { '+' };
        let (count, unit) = (shift.count(), shift.unit().as_str());
        let ty = (entity.columns.iter().find(|c| c.name == date.column)).map(|c| &c.col_type);
        Some(match (ty == Some(&ColumnType::Date), self.dialect) {
            (true, Dialect::Postgres) => format!("{base} {sign} {count}"),
            (true, Dialect::Sqlite) => format!("date({base}, '{sign}{count} {unit}')"),
            (false, Dialect::Sqlite) => return None,
            (false, Dialect::Postgres) => {
                let column = entity.columns.iter().find(|c| c.name == date.column)?;
                let by = format!("{sign} INTERVAL '{count} {unit}'");
                match self.column_type(entity, column).as_str() {
                    "TIMESTAMP" => format!("{base} {by}"),
                    _ => format!("({base} AT TIME ZONE 'UTC' {by}) AT TIME ZONE 'UTC'"),
                }
            }
        })
    }

    /// The expression the database computes the `@derived` column by, or `None` as
    /// [`Self::derived`]. SQLite calculates in binary fractions, `0.09 - 0.1` as
    /// `-0.010000000000000009`, and keeps what comes out whatever the column declares: the
    /// expression rounds it, so two amounts that are equal compare so.
    fn computed_by(
        &self,
        entity: &Entity,
        column: &ModelColumn,
        expr: &DerivedExpr,
    ) -> Option<String> {
        let sql = self.derived(entity, expr)?;
        let DerivedExpr::Arith(a) = expr else {
            return Some(sql);
        };
        // An operand as SQL, its decimal places where it declares them, and its digits before the
        // point.
        let operand = |o: &ArithOperand| match o {
            ArithOperand::Int(n) => (
                n.to_string(),
                Some(0),
                n.unsigned_abs().checked_ilog10().unwrap_or(0) + 1,
            ),
            ArithOperand::Column(name) => {
                let column = entity.columns.iter().find(|c| c.name == *name);
                let (places, whole) = match column.map(|c| (&c.col_type, &c.detail)) {
                    Some((ColumnType::Int, _)) => (Some(0), 10),
                    Some((_, d)) => {
                        let whole = d.precision.zip(d.scale).map(|(p, s)| p.saturating_sub(s));
                        (d.scale, whole.unwrap_or(u32::MAX))
                    }
                    None => (None, u32::MAX),
                };
                (ident(name), places, whole)
            }
        };
        let ((l, l_places, l_whole), (r, r_places, r_whole)) = (operand(&a.lhs), operand(&a.rhs));
        if self.dialect == Dialect::Postgres || (l_places, r_places) == (Some(0), Some(0)) {
            return Some(sql);
        }
        let scale = match (&column.col_type, column.detail.scale) {
            (ColumnType::Int, _) => 0,
            (_, Some(scale)) => scale,
            _ => return Some(format!("round({sql}, {MOST_DERIVED_DIGITS})")),
        };
        // Half a unit goes away from zero, as in PostgreSQL. In binary fractions it can be a little
        // less than half, so the amounts are counted in whole units of their last places.
        let (op, exact) = match a.op {
            ArithOp::Mul => ("*", l_places.zip(r_places).map(|(l, r)| (l, r, l + r))),
            ArithOp::Add => ("+", l_places.zip(r_places).map(|(l, r)| aligned(l, r))),
            ArithOp::Sub => ("-", l_places.zip(r_places).map(|(l, r)| aligned(l, r))),
        };
        Some(match exact {
            Some((_, _, places)) if places <= scale => format!("round({sql}, {scale})"),
            Some((l_at, r_at, places))
                if places <= MOST_INTEGER_DIGITS
                    && l_whole.saturating_add(l_at) <= MOST_INTEGER_DIGITS
                    && r_whole.saturating_add(r_at) <= MOST_INTEGER_DIGITS =>
            {
                let units = |x: &str, at: u32| match at {
                    0 => x.to_string(),
                    _ => format!("CAST(round({x} * 1{:0<1$}) AS INTEGER)", "", at as usize),
                };
                let (l, r) = (units(&l, l_at), units(&r, r_at));
                let unit = 10u64.pow(places - scale);
                // A product past the integers of SQLite is a binary fraction again.
                let whole = format!(
                    "CAST(({l} {op} {r} + sign({sql}) * {}) / {unit} AS INTEGER)",
                    unit / 2
                );
                format!("round({whole} / {}.0, {scale})", 10u64.pow(scale))
            }
            // Any other half gets a part in 10^15 more.
            _ if a.op == ArithOp::Mul => format!("round(({sql}) * {OVER_HALF}, {scale})"),
            _ => format!("round(round({sql}, {MOST_DERIVED_DIGITS}) * {OVER_HALF}, {scale})"),
        })
    }

    /// The column `name` as the expression of a generated column reads it. PostgreSQL refuses one
    /// that reads another generated column, so that column's own expression stands in its place,
    /// rounded as the column rounds it.
    fn operand(&self, entity: &Entity, name: &str) -> String {
        let column = (entity.columns.iter())
            .filter(|_| self.dialect == Dialect::Postgres)
            .find(|c| c.name == name && inlined_reads(entity, name) <= MOST_INLINED);
        let derived = column.and_then(|c| {
            let expr = c.derived_expr.as_ref()?;
            let sql = self.derived(entity, expr)?;
            let scaled = c.detail.scale.is_some() || c.col_type == ColumnType::Int;
            Some(match expr {
                DerivedExpr::Arith(_) if scaled => {
                    format!("CAST({sql} AS {})", self.column_type(entity, c))
                }
                _ => format!("({sql})"),
            })
        });
        derived.unwrap_or_else(|| ident(name))
    }

    fn sql_logic(&self, entity: &Entity, expr: &CheckExpr) -> Option<String> {
        Some(match expr {
            CheckExpr::Cmp(p) => {
                let col = self.operand(entity, &p.lhs_column);
                match &p.rhs {
                    CmpRhs::Now => return None,
                    CmpRhs::Column(c) => {
                        format!("{col} {} {}", sql_op(p.op), self.operand(entity, c))
                    }
                    CmpRhs::IntLit(n) => format!("{col} {} {n}", sql_op(p.op)),
                    // `in` is the `or` of its equalities, and `null` / `present` ask `IS NULL`
                    // / `IS NOT NULL`, which `IN (.., NULL)` would read as `= NULL` (#374).
                    CmpRhs::Values(vs) if vs.iter().any(EffectValue::is_nullable_axis) => {
                        let any = vs
                            .iter()
                            .map(|v| match v {
                                EffectValue::Null => format!("{col} IS NULL"),
                                EffectValue::Present => format!("{col} IS NOT NULL"),
                                v => format!("{col} = {}", literal(v)),
                            })
                            .collect::<Vec<_>>()
                            .join(" OR ");
                        if p.op == CmpOpModel::NotIn {
                            format!("NOT ({any})")
                        } else {
                            format!("({any})")
                        }
                    }
                    CmpRhs::Values(vs) => format!(
                        "{col} {} ({})",
                        if p.op == CmpOpModel::NotIn {
                            "NOT IN"
                        } else {
                            "IN"
                        },
                        vs.iter().map(literal).collect::<Vec<_>>().join(", ")
                    ),
                    CmpRhs::Value(v @ (EffectValue::Null | EffectValue::Present)) => {
                        let null = (*v == EffectValue::Null) != (p.op == CmpOpModel::Ne);
                        format!("{col} IS {}", if null { "NULL" } else { "NOT NULL" })
                    }
                    CmpRhs::Value(v) => format!("{col} {} {}", sql_op(p.op), literal(v)),
                }
            }
            CheckExpr::Not(inner) => format!("NOT ({})", self.sql_logic(entity, inner)?),
            CheckExpr::And(a, b) => format!(
                "({}) AND ({})",
                self.sql_logic(entity, a)?,
                self.sql_logic(entity, b)?
            ),
            CheckExpr::Or(a, b) => format!(
                "({}) OR ({})",
                self.sql_logic(entity, a)?,
                self.sql_logic(entity, b)?
            ),
        })
    }
}

/// The digits after the point that SQLite keeps of a calculated amount whose column declares no
/// scale: an amount below ten million has no error in them.
pub(crate) const MOST_DERIVED_DIGITS: u32 = 8;

/// The digits of a number that every 64-bit integer has room for.
const MOST_INTEGER_DIGITS: u32 = 18;

/// The places at which two operands of a sum with these places are added, and those of the sum.
fn aligned(l: u32, r: u32) -> (u32, u32, u32) {
    let places = l.max(r);
    (places, places, places)
}

/// What puts half a unit that binary fractions make a little less over the half.
const OVER_HALF: &str = "1.000000000000001";

/// The most columns an expression may read once [`Script::operand`] has put others in it: each one
/// that reads another twice doubles them.
const MOST_INLINED: usize = 1000;

/// The columns the expression of `name` reads once those of the derived columns stand in it.
fn inlined_reads(entity: &Entity, name: &str) -> usize {
    fn reads<'e>(entity: &'e Entity, name: &'e str, seen: &mut BTreeMap<&'e str, usize>) -> usize {
        if let Some(known) = seen.get(name) {
            return *known;
        }
        let column = entity.columns.iter().find(|c| c.name == name);
        let total = match column.and_then(|c| c.derived_expr.as_ref()) {
            Some(expr) => (columns_read(expr).into_iter())
                .map(|c| reads(entity, c, seen))
                .fold(0, usize::saturating_add),
            None => 1,
        };
        seen.insert(name, total);
        total
    }
    reads(entity, name, &mut BTreeMap::new())
}

/// The columns `expr` reads, once per place.
pub(crate) fn columns_read(expr: &DerivedExpr) -> Vec<&str> {
    match expr {
        DerivedExpr::Arith(_) | DerivedExpr::Moved(_) => expr.operands().unwrap_or_default(),
        DerivedExpr::Logical(e) => (e.comparisons().into_iter())
            .flat_map(|p| {
                let rhs = match &p.rhs {
                    CmpRhs::Column(c) => Some(c.as_str()),
                    _ => None,
                };
                [Some(p.lhs_column.as_str()), rhs]
            })
            .flatten()
            .collect(),
    }
}

/// `col op value`, false when a nullable operand is null, except `!=`, which is then true.
fn guard_nulls(nullable: &[(&String, bool)], op: CmpOpModel, lhs: &str, rhs: &str) -> String {
    let nulls: Vec<&String> = nullable
        .iter()
        .filter(|(_, n)| *n)
        .map(|(c, _)| *c)
        .collect();
    let cmp = format!("{lhs} {} {rhs}", sql_op(op));
    if nulls.is_empty() {
        return cmp;
    }
    if op == CmpOpModel::Ne {
        let mut parts: Vec<String> = nulls.iter().map(|c| format!("{c} IS NULL")).collect();
        parts.push(cmp);
        format!("({})", parts.join(" OR "))
    } else {
        let mut parts: Vec<String> = nulls.iter().map(|c| format!("{c} IS NOT NULL")).collect();
        parts.push(cmp);
        format!("({})", parts.join(" AND "))
    }
}

fn sql_op(op: CmpOpModel) -> &'static str {
    match op {
        CmpOpModel::Lt => "<",
        CmpOpModel::Gt => ">",
        CmpOpModel::Le => "<=",
        CmpOpModel::Ge => ">=",
        CmpOpModel::Eq | CmpOpModel::In => "=",
        CmpOpModel::Ne | CmpOpModel::NotIn => "<>",
    }
}

fn and(parts: &[String]) -> String {
    if parts.is_empty() {
        "TRUE".to_string()
    } else {
        parts.join(" AND ")
    }
}

fn literal(value: &EffectValue) -> String {
    match value {
        EffectValue::EnumVariant(v) => string(v),
        EffectValue::Bool(true) => "TRUE".to_string(),
        EffectValue::Bool(false) => "FALSE".to_string(),
        EffectValue::Int(n) => n.to_string(),
        EffectValue::Null => "NULL".to_string(),
        EffectValue::Present => "NULL".to_string(),
    }
}

fn local_text(conds: &[EntityCondition]) -> String {
    EntityCondition::equals(conds)
        .map(|(c, v)| format!("{c} == {}", v.literal()))
        .chain(EntityCondition::comparisons(conds).map(ComparisonProp::display))
        .collect::<Vec<_>>()
        .join(", ")
}

fn inv_text(inv: &Invariant) -> String {
    use rdra_ish_core::lifecycle::InvText;
    match &inv.text {
        InvText::Forbidden(c)
        | InvText::Required(c)
        | InvText::Exclusive(c)
        | InvText::Check(c) => c.clone(),
        InvText::Invariant { guards, requireds } => format!("when {guards} then {requireds}"),
        InvText::CrossForbidden {
            entities,
            conditions,
        } => format!("{entities}: {conditions}"),
        InvText::CrossInvariant {
            entities,
            guards,
            requireds,
        } => format!("{entities}: when {guards} then {requireds}"),
        InvText::Quantifier {
            anchor, constraint, ..
        } => format!("{anchor}: {constraint}"),
        InvText::Unique {
            child,
            parent,
            role,
        }
        | InvText::MinCard {
            child,
            parent,
            role,
        }
        | InvText::DanglingKey {
            child,
            parent,
            role,
            ..
        }
        | InvText::MaxCard {
            child,
            parent,
            role,
            ..
        } => format!("{child} -> {parent} ({role})"),
        InvText::UniqueSet {
            entity,
            columns,
            filter,
        } => format!("{entity} unique ({columns}){filter}"),
        InvText::Overflow {
            event,
            usecase,
            cap,
        } => format!("{event} has at most {cap} raises pending for {usecase}"),
    }
}

fn join_notes(note: Option<String>, more: String) -> String {
    match note {
        Some(n) => format!("{n}; {more}"),
        None => more,
    }
}

fn with_note(def: String, column: &ModelColumn) -> String {
    let mut notes = Vec::new();
    if let Some(label) = &column.label {
        notes.push(label.clone());
    }
    if column.is_soft_delete {
        notes.push("soft delete marker".to_string());
    }
    if column.is_history {
        notes.push("history/versioning marker".to_string());
    }
    if column.is_tenant_scope {
        notes.push("tenant scope discriminator".to_string());
    }
    if let Some(kind) = column.sensitivity {
        notes.push(format!("{} data", kind.as_str()));
    }
    if let Some(expr) = &column.derived_expr {
        notes.push(format!("derived: {}", expr.display()));
    }
    if notes.is_empty() {
        def
    } else {
        format!("{def} /* {} */", notes.join("; ").replace("*/", "* /"))
    }
}

fn table_note(entity: &Entity) -> String {
    let mut note = entity.label.clone();
    if let Some(description) = &entity.description {
        if !description.trim().is_empty() {
            note.push_str(": ");
            note.push_str(description.trim());
        }
    }
    note.replace('\n', " ")
}

/// One line: a label or description may hold a line break, which would end a `--` comment.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `-- PaymentMethod (支払方法): cash = 現金, card`: a variation's label and its values'.
fn variation_note(variation: &rdra_ish_core::model::Variation) -> String {
    let values: Vec<String> = variation
        .values
        .iter()
        .map(|v| match &v.label {
            Some(label) => format!("{} = {}", v.value, one_line(label)),
            None => v.value.clone(),
        })
        .collect();
    format!(
        "-- {} ({}): {}",
        variation.id,
        one_line(&variation.label),
        values.join(", ")
    )
}

fn create_enum(name: &str, values: &[String]) -> String {
    format!(
        "CREATE TYPE {} AS ENUM ({});",
        ident(name),
        values
            .iter()
            .map(|v| string(v))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn enum_type_name(entity: &Entity, column: &ModelColumn) -> String {
    format!("{}_{}", entity.id, column.name)
}

fn ref_action(action: RefAction) -> String {
    action.as_str().replace('_', " ").to_ascii_uppercase()
}

/// The condition a row not soft-deleted meets: the marker is null, or `FALSE` for a `Bool`.
fn live_condition(marker: &ModelColumn) -> Option<String> {
    let col = ident(&marker.name);
    match marker.col_type {
        ColumnType::Bool => Some(format!("{col} = FALSE")),
        _ if marker.is_nullable => Some(format!("{col} IS NULL")),
        _ => None,
    }
}

/// [`live_condition`] as the model writes conditions.
fn is_live(marker: &ModelColumn) -> Option<EntityCondition> {
    live_condition(marker).map(|_| EntityCondition::Equals {
        column: marker.name.clone(),
        value: match marker.col_type {
            ColumnType::Bool => EffectValue::Bool(false),
            _ => EffectValue::Null,
        },
    })
}

fn same_set(a: &[String], b: &[String]) -> bool {
    let a: BTreeSet<&String> = a.iter().collect();
    let b: BTreeSet<&String> = b.iter().collect();
    a == b
}

fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// The bytes of a name that PostgreSQL keeps.
const LONGEST_NAME: usize = 63;

/// `name` as PostgreSQL keeps it: no character is cut in two.
fn cut(name: &str) -> &str {
    let mut end = LONGEST_NAME.min(name.len());
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// The name of a constraint or an index that the export makes up. PostgreSQL cuts a name at 63
/// bytes, where two of one table can meet; a longer one ends in a hash of the whole name.
fn made_name(name: &str) -> String {
    if name.len() <= LONGEST_NAME {
        return ident(name);
    }
    let hash = &rdra_ish_core::fingerprint::hash(name.as_bytes())[..8];
    let mut end = LONGEST_NAME - 1 - hash.len();
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    ident(&format!("{}_{hash}", &name[..end]))
}

fn idents(names: &[String]) -> String {
    names
        .iter()
        .map(|n| ident(n))
        .collect::<Vec<_>>()
        .join(", ")
}

fn string(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

mod at_most_one;
mod declared_index;
mod no_overlap;
mod nulls;
pub(crate) use nulls::source as null_source;
mod query;
mod reads;
mod stores;

pub(crate) use at_most_one::Unique;
pub(crate) use query::{name_apart, QueryBuilder};
pub use query::{Cardinality, QueryParam, ResultColumn, Source, TypedQuery, ValueType, Wire};
pub(crate) use reads::Asks;
pub use reads::{declared_reads, read_queries, CursorColumn, DeclaredRead};
pub use stores::{cut_result, StoreTables};
pub(crate) use stores::{StoreColumn, StoreTable};

#[cfg(test)]
mod tests;
