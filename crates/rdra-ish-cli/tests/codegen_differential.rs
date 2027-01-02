//! The Rust and Go functions `codegen` prints do what BFS does, run as printed. On every
//! `samples.txt` root that `check` passes, each BFS move of a use case the generator printed
//! a function for becomes a case: the rows the function takes, as BFS's pre-state holds them,
//! with every column BFS does not track set to a value of its own. A driver generated from
//! the IR decodes the cases (one JSON line each), runs the function, and prints what it
//! returns; one compile per sample and language runs them all.
//!
//! - **Ran.** Every column of a returned row that BFS tracks holds what the successor holds
//!   (a value, null or present, the slot a key names); the id of a returned, deleted, marked
//!   or raised row names the slot BFS bound. A column BFS does not track holds what the IR
//!   writes (the source row's value, the input, a literal), so a printer that copies the
//!   wrong column fails here too. A logical `@derived` column, which BFS never tracks, holds
//!   what its expression gives on the other columns of the returned row, read here from the
//!   model, not from the IR; one the IR leaves to an input holds the input.
//! - **Refused.** On a row in the function's source state where BFS makes no move of it (the
//!   converse scope of `codegen_equivalence.rs`: one existing row, no run guard), the
//!   function returns `Rejected`.
//!
//! The cases are deduplicated by function and arguments. The domain samples are a test of
//! their own, which `scripts/diff-test.sh` skips and CI's check job runs when a change
//! touches codegen, and its slow-tests job on main. `RDRA_CODEGEN_SAMPLE=<part>` keeps the samples whose path contains `<part>`. A
//! missing `go` skips Go, except under `RDRA_REQUIRE_CODEGEN_TOOLS=1`. The driver preludes
//! are `tests/fixtures/codegen/differential/prelude.{rs,go}`.

mod codegen_cases;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use codegen_cases::{
    check_passes, clocked, column_var, enum_name, explore, matching, past_the_clock, pick,
    row_slots, samples, Explored, Rows,
};
use rdra_ish_core::lifecycle::{
    Action, ActionOrigin, Domain, GuardWhy, ParamRole, StateSlice, TransitionSystem, Value, VarKind,
};
use rdra_ish_core::model::{
    ArithOperand, CheckExpr, CmpOpModel, CmpRhs, ColumnType, DerivedExpr, EffectValue, ModelColumn,
};
use rdra_ish_core::SemanticModel;
use rdra_ish_emit::codegen::conformance::eval::{now, Given};
use rdra_ish_emit::codegen::ir::{
    Adapt, Amount, Assigned, DomainModel, Expr, Field, FieldType, FnDecl, FnInput, InputType,
    Limit, Lit, MarkSource, Operand, OutKind, Scalar,
};
use rdra_ish_emit::codegen::{generate, CheckStatus, Lang, Options};
use rdra_ish_syntax::ast::ArithOp;
use serde_json::{json, Map, Value as Json};

#[path = "common/tools.rs"]
mod tools;
use tools::{tool, CODEGEN};

// ── Names, as the printers spell them ────────────────────────────────────────

/// PascalCase of an id, as codegen's `type_ident`.
fn type_ident(id: &str) -> String {
    let mut out = String::new();
    let mut upper = true;
    for ch in id.chars() {
        if ch == '_' || ch == '-' || ch == ' ' {
            upper = true;
            continue;
        }
        if upper {
            out.extend(ch.to_uppercase());
            upper = false;
        } else {
            out.push(ch);
        }
    }
    match out.chars().next() {
        Some(c) if c.is_ascii_uppercase() => out,
        _ => format!("V{out}"),
    }
}

/// snake_case of a PascalCase name, as codegen's `snake`.
fn snake(id: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for ch in id.chars() {
        if ch == '-' || ch == ' ' {
            out.push('_');
            prev_lower = false;
            continue;
        }
        if ch.is_uppercase() {
            if prev_lower {
                out.push('_');
            }
            out.extend(ch.to_lowercase());
            prev_lower = false;
        } else {
            out.push(ch);
            prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
        }
    }
    out
}

/// A Rust field or function name, as the Rust printer escapes it.
fn rs_ident(name: &str) -> String {
    const NOT_RAW: [&str; 5] = ["self", "Self", "super", "crate", "_"];
    const KEYWORDS: [&str; 48] = [
        "as", "async", "await", "break", "const", "continue", "dyn", "else", "enum", "extern",
        "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut",
        "pub", "ref", "return", "static", "struct", "trait", "true", "type", "unsafe", "use",
        "where", "while", "abstract", "become", "box", "do", "final", "macro", "override", "priv",
        "typeof", "unsized", "virtual", "yield", "try", "gen",
    ];
    if NOT_RAW.contains(&name) {
        format!("{name}_")
    } else if KEYWORDS.contains(&name) {
        format!("r#{name}")
    } else {
        name.to_string()
    }
}

fn rs_variant(ident: &str) -> String {
    if ident == "Self" {
        "Self_".to_string()
    } else {
        ident.to_string()
    }
}

// ── The types a case passes and reads ────────────────────────────────────────

/// The columns an entity's rows hold, as its record or flat row declares them.
fn entity_fields<'d>(domain: &'d DomainModel, entity: &str) -> &'d [Field] {
    if let Some(s) = domain.sums.iter().find(|s| s.entity == entity) {
        return &s.row_fields;
    }
    domain
        .records
        .iter()
        .find(|r| r.id == entity)
        .map(|r| r.fields.as_slice())
        .unwrap_or_else(|| panic!("entity {entity} has no generated type"))
}

fn id_repr(domain: &DomainModel, id_ty: &str) -> Scalar {
    domain
        .ids
        .iter()
        .find(|i| i.name == id_ty)
        .unwrap_or_else(|| panic!("no id type {id_ty}"))
        .repr
}

/// The columns of an id over several columns; empty for a one-column id.
fn id_parts<'d>(domain: &'d DomainModel, id_ty: &str) -> &'d [Field] {
    (domain.ids.iter().find(|i| i.name == id_ty)).map_or(&[], |i| i.parts.as_slice())
}

// ── Concrete values ──────────────────────────────────────────────────────────

/// A value of its own for an untracked column: equal to no other column's.
fn sentinel(domain: &DomainModel, ty: &FieldType, tag: &str) -> Json {
    let h = tag.bytes().fold(2_166_136_261u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(16_777_619)
    });
    match ty {
        FieldType::Scalar(Scalar::Int) => json!(1_000 + (h % 1_000_000) as i64),
        FieldType::Scalar(Scalar::Bool) => json!(h % 2 == 0),
        FieldType::Scalar(s) => json!(scalar_sentinel(*s, tag, h)),
        FieldType::Enum(name) => {
            let decl = domain.enums.iter().find(|e| e.name == *name).expect("enum");
            json!(decl.values[(h as usize) % decl.values.len()].wire)
        }
        FieldType::Id(name) => match id_repr(domain, name) {
            Scalar::Int => json!(1_000 + (h % 1_000_000) as i64),
            Scalar::Bool => json!(true),
            s => json!(scalar_sentinel(s, tag, h)),
        },
    }
}

/// A text value of `s` for `tag`, of the shape the generated parsers take (the row is the
/// boundary: `from_row` checks Money, Decimal, Date and DateTime), and with as many values as
/// a hash gives, so two tags of one case do not share one.
fn scalar_sentinel(s: Scalar, tag: &str, h: u64) -> String {
    let date = |h: u64| {
        format!(
            "{:04}-{:02}-{:02}",
            2000 + h % 1000,
            1 + (h / 1000) % 12,
            1 + (h / 12_000) % 28
        )
    };
    match s {
        Scalar::Money | Scalar::Decimal => {
            format!("{}.{:03}", h % 1_000_000, (h / 1_000_000) % 1000)
        }
        Scalar::Date => date(h),
        Scalar::DateTime => {
            let t = (h / 336_000) % 86_400;
            format!(
                "{}T{:02}:{:02}:{:02}Z",
                date(h),
                t / 3600,
                (t / 60) % 60,
                t % 60
            )
        }
        Scalar::String | Scalar::Int | Scalar::Bool => format!("~{tag}"),
    }
}

#[test]
fn scalar_sentinels_have_the_shapes_the_parsers_take() {
    for tag in ["a", "Order.paid_at#0", "x.y#3"] {
        let h = tag.bytes().fold(2_166_136_261u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(16_777_619)
        });
        let money = scalar_sentinel(Scalar::Money, tag, h);
        let (whole, part) = money.split_once('.').expect("a decimal part");
        assert!(
            whole
                .bytes()
                .chain(part.bytes())
                .all(|b| b.is_ascii_digit()),
            "{money}"
        );
        let date = scalar_sentinel(Scalar::Date, tag, h);
        assert_eq!(date.len(), 10, "{date}");
        let at = scalar_sentinel(Scalar::DateTime, tag, h);
        assert!(
            at.starts_with(&date) && at.ends_with('Z') && at.len() == 20,
            "{at}"
        );
    }
    assert_ne!(
        scalar_sentinel(Scalar::Date, "a", 1),
        scalar_sentinel(Scalar::Date, "b", 2)
    );
}

/// Whether the values of `f` have a `@format`.
fn formatted(f: &Field) -> bool {
    matches!(
        f.limit,
        Some(Limit::Text {
            format: Some(_),
            ..
        })
    )
}

/// How a column's value is known.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Known {
    /// BFS holds this value (an enum value, a number, a bool, null, a key's slot, an id).
    Exact,
    /// BFS holds only that it is present: the value is a stand-in.
    Present,
    /// BFS does not track the column: the value is a stand-in.
    Untracked,
    /// A `@derived` column: what its expression gives on the row's other columns.
    Derived,
}

struct Conc<'a> {
    ts: &'a TransitionSystem,
    model: &'a SemanticModel,
    domain: &'a DomainModel,
}

impl Conc<'_> {
    fn entity(&self, id: &str) -> rdra_ish_core::lifecycle::EntId {
        self.ts
            .entity_ids()
            .find(|e| self.ts.entity(*e).id == id)
            .unwrap_or_else(|| panic!("no entity {id}"))
    }

    /// The id of row `slot` of `entity`.
    fn id(&self, entity: &str, slot: usize) -> Json {
        let ty = format!("{}Id", type_ident(entity));
        match id_repr(self.domain, &ty) {
            Scalar::Int => json!(100 * (slot as i64 + 1) + 7),
            Scalar::Bool => json!(slot % 2 == 1),
            // The one format of a key here is a UUID.
            _ if (entity_fields(self.domain, entity).iter())
                .any(|f| f.ty == FieldType::Id(ty.clone()) && formatted(f)) =>
            {
                json!(format!("00000000-0000-4000-8000-{slot:012}"))
            }
            _ => json!(format!("{entity}#{slot}")),
        }
    }

    /// The columns the state type of row `slot` keeps null.
    fn always_null(&self, state: &StateSlice, entity: &str, slot: usize) -> Vec<String> {
        let Some(sum) = self.domain.sums.iter().find(|s| s.entity == entity) else {
            return Vec::new();
        };
        let Some(var) = column_var(self.ts, entity, &sum.tag.wire) else {
            return Vec::new();
        };
        let Some(tag) = enum_name(self.ts, var, state.get(self.ts, var, slot)) else {
            return Vec::new();
        };
        sum.variants
            .iter()
            .find(|v| v.value.wire == tag)
            .map(|v| v.always_null.iter().map(|f| f.wire.clone()).collect())
            .unwrap_or_default()
    }

    /// Column `field` of row `slot` of `entity` in `state`.
    fn column(
        &self,
        state: &StateSlice,
        entity: &str,
        slot: usize,
        field: &Field,
    ) -> (Json, Known) {
        let ts = self.ts;
        let tag = format!("{entity}.{}#{slot}", field.wire);
        let e = self.entity(entity);
        let owner = ts.var_ids().find(|v| match &ts.var(*v).kind {
            VarKind::Owner { child, fk, .. } => {
                *child == e
                    && self
                        .model
                        .foreign_key(*fk)
                        .columns
                        .iter()
                        .any(|(c, _)| *c == field.wire)
            }
            _ => false,
        });
        if let Some(owner) = owner {
            let Domain::Instance { parent, .. } = ts.var(owner).domain else {
                panic!("an owner var ranges over a parent's slots");
            };
            return match ts.var(owner).domain.slot(state.get(ts, owner, slot)) {
                Some(p) => (
                    self.id(&ts.entity(parent).id.clone(), usize::from(p)),
                    Known::Exact,
                ),
                None => (Json::Null, Known::Exact),
            };
        }
        // After the keys: one to its own entity has the type of the row's id too.
        if field.ty == FieldType::Id(format!("{}Id", type_ident(entity))) {
            return (self.id(entity, slot), Known::Exact);
        }
        let Some(var) = column_var(ts, entity, &field.wire) else {
            if field.nullable && self.always_null(state, entity, slot).contains(&field.wire) {
                return (Json::Null, Known::Untracked);
            }
            return (sentinel(self.domain, &field.ty, &tag), Known::Untracked);
        };
        let value = state.get(ts, var, slot);
        match &ts.var(var).domain {
            Domain::NullableEnum(_) | Domain::NullableBool if value == Value::NULL => {
                (Json::Null, Known::Exact)
            }
            Domain::Enum(_) | Domain::NullableEnum(_) => (
                json!(enum_name(ts, var, value).expect("an enum value")),
                Known::Exact,
            ),
            d @ (Domain::Bool | Domain::NullableBool) => {
                (json!(d.truth(value).expect("a truth value")), Known::Exact)
            }
            Domain::Int(_) | Domain::NullableInt(_) if is_time(&field.ty) => {
                match ts.var(var).domain.number(value) {
                    Some(mark) => (
                        json!(date_of(self.domain, &field.ty, mark, false)),
                        Known::Exact,
                    ),
                    None => (Json::Null, Known::Exact),
                }
            }
            Domain::Int(_) | Domain::NullableInt(_) => match ts.var(var).domain.number(value) {
                Some(n) => (number_of(&field.ty, n), Known::Exact),
                None => (Json::Null, Known::Exact),
            },
            Domain::Nullable if value == Value::NULL => (Json::Null, Known::Exact),
            Domain::Nullable => (sentinel(self.domain, &field.ty, &tag), Known::Present),
            other => panic!("column {tag} has a {other:?} var"),
        }
    }

    /// Row `slot` of `entity` in `state`, as a JSON object of its columns.
    fn row(&self, state: &StateSlice, entity: &str, slot: usize) -> Json {
        let mut out = Map::new();
        for field in entity_fields(self.domain, entity) {
            out.insert(
                field.wire.clone(),
                self.column(state, entity, slot, field).0,
            );
        }
        // A stored row holds what the expression of a derived column gives, which a condition
        // may read. One declared after another may read it.
        let model = self.model;
        let columns = &(model.entities.values().find(|e| e.id == entity))
            .expect("an entity")
            .columns;
        let mut row: BTreeMap<String, Json> = out.clone().into_iter().collect();
        for column in columns {
            let Some(expr) = &column.derived_expr else {
                continue;
            };
            let null = out.get(&column.name).is_none_or(Json::is_null);
            if let (false, Some(value)) = (null, derived(model, columns, column, expr, &row)) {
                row.insert(column.name.clone(), value.clone());
                out.insert(column.name.clone(), value);
            }
        }
        Json::Object(out)
    }

    /// Every present row of `entity` in `state`.
    fn rows(&self, state: &StateSlice, entity: &str) -> Json {
        let e = self.entity(entity);
        Json::Array(
            (0..self.ts.slots(e))
                .filter(|s| state.is_present(self.ts, e, *s))
                .map(|s| self.row(state, entity, s))
                .collect(),
        )
    }
}

// ── Cases ────────────────────────────────────────────────────────────────────

/// What a case checks in the function's result.
#[derive(Clone, Debug, PartialEq)]
enum Expect {
    /// The function runs: each `(path, value, how known)` holds in what it returns.
    Ran(Vec<(String, Json, Known)>),
    /// The function returns `Rejected`.
    Refused,
}

#[derive(Clone, Debug)]
struct Case {
    /// The index of the function in `domain.fns`.
    f: usize,
    args: Vec<Json>,
    expect: Expect,
    /// Where the case comes from, for a failure.
    from: String,
}

/// A number of the model as a value of the type `ty`: the text of a Money or Decimal.
fn number_of(ty: &FieldType, n: i64) -> Json {
    match ty {
        FieldType::Scalar(Scalar::Money | Scalar::Decimal) => json!(n.to_string()),
        _ => json!(n),
    }
}

fn is_time(ty: &FieldType) -> bool {
    matches!(ty, FieldType::Scalar(Scalar::Date | Scalar::DateTime))
}

/// The date of mark `mark` of the model's clock; a DateTime `abroad` is the same instant in
/// another time zone, so that comparing the texts gives another order.
fn date_of(domain: &DomainModel, ty: &FieldType, mark: i64, abroad: bool) -> String {
    let start = match (ty, abroad) {
        (FieldType::Scalar(Scalar::Date), _) => "2026-02-01",
        (_, false) => "2026-02-01T00:00:00Z",
        (_, true) => "2026-01-31T14:00:00.0-10:00",
    };
    later(start, domain.calendar.minutes(mark))
}

/// The arguments of `f` on the rows BFS binds in `pre`; inputs as `post` holds what they
/// write, or a stand-in where the function writes no column from one.
fn arguments(
    c: &Conc<'_>,
    f: &FnDecl,
    action: &Action,
    params: &[u8],
    pre: &StateSlice,
    post: Option<&StateSlice>,
) -> Vec<Json> {
    let ts = c.ts;
    let entity_of = |p: usize| ts.entity(action.params[p].entity).id.clone();
    let slot_of = |p: usize| usize::from(params[p]);
    let mut args = Vec::new();
    for r in &f.rows {
        let p = r.param.expect("a function row binds a param");
        args.push(c.row(pre, &entity_of(p), slot_of(p)));
    }
    for m in &f.marks_in {
        args.push(c.id(&entity_of(m.param), slot_of(m.param)));
    }
    if let Some(ev) = &f.event_in {
        let decl = c
            .domain
            .events
            .iter()
            .find(|e| e.name == ev.ty)
            .expect("an event type");
        let mut obj = Map::new();
        for field in &decl.fields {
            let e = c.entity(&field.entity);
            let p = action
                .params
                .iter()
                .position(|q| q.entity == e && q.role == ParamRole::Triggered)
                .or_else(|| action.params.iter().position(|q| q.entity == e));
            obj.insert(
                field.name.clone(),
                c.id(&field.entity, p.map_or(0, slot_of)),
            );
        }
        args.push(Json::Object(obj));
    }
    for (i, input) in f.inputs.iter().enumerate() {
        let value = match &input.ty {
            InputType::Rows(ty) => c.rows(pre, &list_entity(c.domain, ty)),
            InputType::Value(ty) if f.clock() == Some(i) => {
                match now(ts, pre) {
                    Some(mark) => json!(date_of(c.domain, ty, mark, true)),
                    // No rule reads the time.
                    None => sentinel(c.domain, ty, "now"),
                }
            }
            // Of a refusal a value of the test's own, or the one the row holds where a condition
            // compares it: BFS refuses the values of its range alone, and a function may well
            // take one past it.
            InputType::Value(_) if input.seen.is_some() => {
                let row: &Json = &args[input.seen.expect("a row")];
                row["version"].clone()
            }
            InputType::Value(ty) => {
                let compared = f.conditions.iter().any(|c| compares_input(&c.expr, i));
                let held = compared.then_some(pre);
                input_value(c, f, action, params, post.or(held), i)
                    .filter(|v| post.is_some() || input.nullable || !v.is_null())
                    // A column BFS does not track holds a value of the test's own, which the caller
                    // may not pass where the use case lists others.
                    .filter(|v| {
                        input.listed.is_empty()
                            || input.listed.iter().any(|l| v.as_str() == Some(l))
                    })
                    .or_else(|| input.listed.first().map(|l| json!(l)))
                    .unwrap_or_else(|| sentinel(c.domain, ty, &format!("input {}", input.name)))
            }
        };
        args.push(value);
    }
    args
}

/// Whether `expr` compares the value of input `i` with a column or another input.
fn compares_input(expr: &Expr, i: usize) -> bool {
    let is = |o: &Operand| matches!(o, Operand::Input { input, .. } | Operand::Choice { input, .. } if *input == i);
    match expr {
        Expr::Not(x) => compares_input(x, i),
        Expr::And(xs) | Expr::Or(xs) => xs.iter().any(|x| compares_input(x, i)),
        Expr::Compare { left, right, .. } => is(left) || is(right),
        _ => false,
    }
}

/// The entity whose rows a list of `ty` holds: a record's, or a flat row's.
fn list_entity(d: &DomainModel, ty: &str) -> String {
    d.records
        .iter()
        .find(|r| r.name == ty || r.row.as_ref().is_some_and(|row| row.name == ty))
        .map(|r| r.id.clone())
        .or_else(|| {
            d.sums
                .iter()
                .find(|s| s.row == ty)
                .map(|s| s.entity.clone())
        })
        .unwrap_or_else(|| panic!("no record or row type {ty}"))
}

/// The value of input `i`: the column it writes as `post` holds it, or the id of the row it
/// names.
fn input_value(
    c: &Conc<'_>,
    f: &FnDecl,
    action: &Action,
    params: &[u8],
    post: Option<&StateSlice>,
    i: usize,
) -> Option<Json> {
    let ts = c.ts;
    let post = post?;
    for o in &f.outputs {
        let OutKind::Row { fields, .. } = &o.kind else {
            continue;
        };
        for (target, assigned) in fields {
            if let Assigned::Input { input, .. } = assigned {
                if *input == i {
                    let entity = ts.entity(action.params[o.param].entity).id.clone();
                    let slot = usize::from(params[o.param]);
                    return Some(c.column(post, &entity, slot, target).0);
                }
            }
        }
    }
    let marks = f.marks_out.iter().map(|m| (&m.source, m.param));
    let raised = f.raises.iter().flat_map(|ev| {
        ev.ids.iter().filter_map(|(field, source)| {
            let e = c.entity(&field.entity);
            action
                .params
                .iter()
                .position(|q| q.entity == e)
                .map(|p| (source, p))
        })
    });
    for (source, p) in marks.chain(raised) {
        if matches!(source, MarkSource::Input(k) if *k == i) {
            let entity = ts.entity(action.params[p].entity).id.clone();
            return Some(c.id(&entity, usize::from(params[p])));
        }
    }
    None
}

/// What `f` must return on a BFS move to `post`: each column of a returned row as BFS holds
/// it (or, where BFS does not track it or holds only that it is present, as the IR writes
/// it from the arguments), and the ids of the deleted, marked and raised rows.
fn expected(
    c: &Conc<'_>,
    f: &FnDecl,
    action: &Action,
    params: &[u8],
    args: &[Json],
    (pre, post): (&StateSlice, &StateSlice),
) -> Vec<(String, Json, Known)> {
    let ts = c.ts;
    let entity_of = |p: usize| ts.entity(action.params[p].entity).id.clone();
    let slot_of = |p: usize| usize::from(params[p]);
    let n_rows = f.rows.len();
    let n_marks = f.marks_in.len();
    let n_event = usize::from(f.event_in.is_some());
    let input_arg = |i: usize| &args[n_rows + n_marks + n_event + i];
    let row_arg = |r: usize, wire: &str| args[r].get(wire).cloned().unwrap_or(Json::Null);
    let slots = row_slots(ts, action, params, f);
    let elems = f.elems.iter().map(|e| e.entity.clone()).collect();
    let mut rows = clocked(ts, f, Rows::new(ts, c.model, pre, slots, elems), pre);
    for (i, _) in (f.inputs.iter().enumerate()).filter(|(i, _)| f.clock() != Some(*i)) {
        let given = match input_arg(i) {
            Json::String(text) => Given::Text(text.clone()),
            Json::Bool(b) => Given::Bool(*b),
            Json::Number(n) => Given::Number(n.as_i64().expect("a whole number")),
            Json::Null => Given::Null,
            _ => continue,
        };
        rows.give(i, Some(given));
    }
    let date = |name: &str| {
        let read = |r: usize, wire: &str| row_arg(r, wire);
        date_value(f, name, &rows, &read, &|i| input_arg(i).clone())
    };
    let local = |name: &str| {
        let read = |r: usize, wire: &str| row_arg(r, wire);
        local_value(f, name, &read, &|i| input_arg(i).clone())
    };
    let mut out = Vec::new();
    for o in &f.outputs {
        let entity = entity_of(o.param);
        let slot = slot_of(o.param);
        match &o.kind {
            OutKind::Deleted { id: Some(key), .. } => {
                let parts = id_parts(c.domain, &key.ty);
                let id = if parts.is_empty() {
                    c.id(&entity, slot)
                } else {
                    let row = (f.rows.iter().position(|r| r.param == Some(o.param)))
                        .expect("the function takes the row it deletes");
                    let column = |p: &Field| (p.wire.clone(), row_arg(row, &p.wire));
                    Json::Object(parts.iter().map(column).collect())
                };
                out.push((format!("deleted.{}", o.name), id, Known::Exact));
            }
            OutKind::Deleted { id: None, .. } => {}
            OutKind::Row { fields, .. } => {
                let columns = &c
                    .model
                    .entities
                    .values()
                    .find(|e| e.id == entity)
                    .expect("entity")
                    .columns;
                // A `@derived` column holds what its expression gives, whatever the
                // IR writes there, unless the IR leaves it to an input.
                let by_expression = |wire: &str| {
                    let assigned = fields.iter().find(|(t, _)| t.wire == wire).map(|(_, a)| a);
                    let column = columns.iter().find(|col| col.name == wire)?;
                    match (&column.derived_expr, assigned) {
                        (_, Some(Assigned::Input { .. })) => None,
                        (Some(e), Some(_)) => Some((column, e)),
                        _ => None,
                    }
                };
                for field in entity_fields(c.domain, &entity) {
                    if by_expression(&field.wire).is_some() {
                        continue;
                    }
                    let path = format!("row.{}.{}", o.name, field.wire);
                    let (mut bfs, known) = c.column(post, &entity, slot, field);
                    // BFS names a row by its slot, and the function writes the model's number.
                    if let (
                        FieldType::Id(_),
                        Some(Assigned::Lit {
                            lit: Lit::Int(n), ..
                        }),
                    ) = (
                        &field.ty,
                        fields
                            .iter()
                            .find(|(t, _)| t.wire == field.wire)
                            .map(|(_, a)| a),
                    ) {
                        bfs = json!(n);
                    }
                    let assigned =
                        (fields.iter().find(|(t, _)| t.wire == field.wire)).map(|(_, a)| a);
                    // The date itself, where BFS holds a mark of the clock.
                    let dated = match assigned {
                        Some(Assigned::Input { input, .. }) => f.clock() == Some(*input),
                        Some(Assigned::Local { name, .. }) => {
                            f.dates.iter().any(|d| d.name == *name)
                        }
                        _ => false,
                    };
                    match known {
                        Known::Exact if dated => {}
                        Known::Exact => {
                            out.push((path, bfs, known));
                            continue;
                        }
                        // Present in BFS, and the value the IR writes.
                        Known::Present => out.push((path.clone(), Json::Null, known)),
                        Known::Untracked | Known::Derived => {}
                    }
                    let ir = match fields.iter().find(|(t, _)| t.wire == field.wire) {
                        None => Json::Null,
                        Some((target, assigned)) => match assigned {
                            Assigned::From { row, field, adapt } => match adapt {
                                Adapt::AbsentNull => Json::Null,
                                _ => row_arg(*row, &field.wire),
                            },
                            Assigned::Lit { lit, .. } => match lit {
                                Lit::Enum { value, .. } => json!(value.wire),
                                Lit::Bool(b) => json!(b),
                                Lit::Int(n) => number_of(&target.ty, *n),
                            },
                            Assigned::Input { input, .. } => input_arg(*input).clone(),
                            Assigned::ParentId { row, field, .. } => row_arg(*row, &field.wire),
                            Assigned::Sum { row, field, k } => row_arg(*row, &field.wire)
                                .as_i64()
                                .map_or(Json::Null, |n| json!(n + k)),
                            Assigned::SumOf {
                                base,
                                amount,
                                minus,
                            } => {
                                let value = |of: &Amount| match of {
                                    Amount::Number(n) => Some(*n),
                                    Amount::Field { row, field } => {
                                        row_arg(*row, &field.wire).as_i64()
                                    }
                                    Amount::Input(i) => input_arg(*i).as_i64(),
                                    Amount::Local(name) => local(name),
                                };
                                match (value(base), value(amount)) {
                                    (Some(n), Some(by)) if *minus => json!(n - by),
                                    (Some(n), Some(by)) => json!(n + by),
                                    _ => Json::Null,
                                }
                            }
                            Assigned::Switch {
                                row, field, arms, ..
                            } => {
                                let from = row_arg(*row, &field.wire);
                                arms.iter()
                                    .find(|(a, _)| json!(a.wire) == from)
                                    .map_or(Json::Null, |(_, to)| json!(to.wire))
                            }
                            Assigned::EventId { field, .. } => args[n_rows + n_marks]
                                .get(field)
                                .cloned()
                                .unwrap_or(Json::Null),
                            Assigned::MarkId { mark, .. } => args[n_rows + *mark].clone(),
                            Assigned::Null => Json::Null,
                            Assigned::Local { name, .. } if dated => date(name),
                            Assigned::Local { name, .. } => {
                                local(name).map_or(Json::Null, |n| number_of(&target.ty, n))
                            }
                            Assigned::Derived { .. } => {
                                panic!("{}: {entity}.{} is printed as derived", f.name, field.wire)
                            }
                        },
                    };
                    out.push((path, ir, Known::Untracked));
                }
                // The derived columns, on the values the checks above expect of the row.
                let prefix = format!("row.{}.", o.name);
                let mut row: BTreeMap<String, Json> = out
                    .iter()
                    .filter_map(|(path, value, known)| {
                        let wire = path.strip_prefix(&prefix)?;
                        (*known != Known::Present).then(|| (wire.to_string(), value.clone()))
                    })
                    .collect();
                for (target, _) in fields {
                    let Some((column, e)) = by_expression(&target.wire) else {
                        continue;
                    };
                    let value = derived(c.model, columns, column, e, &row).unwrap_or_else(|| {
                        panic!(
                            "{}: this test cannot evaluate {entity}.{} = {} on {row:?}",
                            f.name,
                            target.wire,
                            e.display()
                        )
                    });
                    // One declared after it may read it.
                    row.insert(target.wire.clone(), value.clone());
                    out.push((format!("{prefix}{}", target.wire), value, Known::Derived));
                }
            }
        }
    }
    for list in f.each.iter().flat_map(|e| e.lists()) {
        let InputType::Rows(ty) = &f.inputs[list.input].ty else {
            panic!("{}: {} is no list", f.name, list.field);
        };
        let entity = list_entity(c.domain, ty);
        let e = c.entity(&entity);
        let fields = entity_fields(c.domain, &entity);
        let written = |field: &Field| (list.writes.iter()).find(|(w, _)| w.wire == field.wire);
        // The rows a tracked column of which the move writes, in the order of the list.
        let changed: Vec<usize> = (0..ts.slots(e))
            .filter(|s| pre.is_present(ts, e, *s))
            .filter(|s| {
                let value = |state, field| c.column(state, &entity, *s, field);
                (fields.iter().filter(|x| written(x).is_some()))
                    .any(|x| value(pre, x).1 == Known::Exact && value(pre, x) != value(post, x))
            })
            .collect();
        out.push((
            format!("count.{}", list.field),
            json!(changed.len()),
            Known::Exact,
        ));
        for (at, slot) in changed.into_iter().enumerate() {
            for field in fields {
                let (held, known) = c.column(pre, &entity, slot, field);
                let (value, known) = match (written(field), known) {
                    (Some((_, Assigned::Input { input, .. })), _) => {
                        (input_arg(*input).clone(), Known::Untracked)
                    }
                    (Some((_, Assigned::Sum { k, .. })), Known::Untracked) => {
                        let n = held.as_i64().expect("a number");
                        (json!(n + k), Known::Untracked)
                    }
                    (Some(_), Known::Exact) => c.column(post, &entity, slot, field),
                    (Some((_, a)), _) => panic!("{}: {} is {a:?}", f.name, field.wire),
                    (None, known) => (held, known),
                };
                let path = format!("each.{}.{at}.{}", list.field, field.wire);
                out.push((path, value, known));
            }
        }
    }
    for m in &f.marks_out {
        out.push((
            format!("mark.{}", m.name),
            c.id(&entity_of(m.param), slot_of(m.param)),
            Known::Exact,
        ));
    }
    for ev in &f.raises {
        for (field, _) in &ev.ids {
            let e = c.entity(&field.entity);
            if let Some(p) = action.params.iter().position(|q| q.entity == e) {
                out.push((
                    format!("event.{}.{}", snake(&ev.ty), field.name),
                    c.id(&field.entity, slot_of(p)),
                    Known::Exact,
                ));
            }
        }
    }
    out
}

/// The date `f` computes as `name`: of the line that holds on `rows`, from what `row` and `input`
/// say it is given.
fn date_value(
    f: &FnDecl,
    name: &str,
    rows: &Rows<'_>,
    row: &dyn Fn(usize, &str) -> Json,
    input: &dyn Fn(usize) -> Json,
) -> Json {
    let d = (f.dates.iter().find(|d| d.name == name)).expect("a row holds a date of its function");
    let (line, _) = rows.date(d).expect("the rows tell which line holds");
    let base = match &line.base {
        None => Json::Null,
        Some(Operand::Field { row: r, field }) => row(*r, &field.wire),
        Some(Operand::Input { input: i, .. }) => input(*i),
        Some(Operand::Local { name, .. }) => date_value(f, name, rows, row, input),
        Some(other) => panic!("{}: a date starts from {other:?}", f.name),
    };
    base.as_str()
        .map_or(Json::Null, |text| json!(later(text, line.minutes)))
}

/// The date, or the date and time, `minutes` after `text`, by the calendar, a day at a time.
fn later(text: &str, minutes: i64) -> String {
    let n = |at: std::ops::Range<usize>| text[at].parse::<i64>().expect("digits");
    let (mut year, mut month, mut day) = (n(0..4), n(5..7), n(8..10));
    let time = match text.len() {
        10 => 0,
        _ => n(11..13) * 60 + n(14..16),
    };
    let days_of = |year: i64, month: i64| match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let (days, left) = (
        (time + minutes).div_euclid(1440),
        (time + minutes).rem_euclid(1440),
    );
    for _ in 0..days.abs() {
        day += days.signum();
        if day == 0 {
            month -= 1;
            if month == 0 {
                (year, month) = (year - 1, 12);
            }
            day = days_of(year, month);
        } else if day > days_of(year, month) {
            (month, day) = (month + 1, 1);
            if month == 13 {
                (year, month) = (year + 1, 1);
            }
        }
    }
    let date = format!("{year:04}-{month:02}-{day:02}");
    match text.len() {
        10 => date,
        _ => format!("{date}T{:02}:{:02}{}", left / 60, left % 60, &text[16..]),
    }
}

/// The whole number `v` holds, as the text of a Money too.
fn whole(v: &Json) -> Option<i64> {
    match v {
        Json::String(text) => text.parse().ok(),
        other => other.as_i64(),
    }
}

/// Whether `got` is `want`, or the same amount written with zeros after its point.
fn same(got: &Json, want: &Json) -> bool {
    let amount = |v: &Json| {
        let (units, digits) = v.as_str()?.split_once('.')?;
        (digits.bytes().all(|b| b == b'0')).then(|| json!(units))
    };
    got == want || amount(got).is_some_and(|got| got == *want)
}

/// The whole number `f` calculates as `name` from what `row` and `input` say it is given; `None`
/// for null.
fn local_value(
    f: &FnDecl,
    name: &str,
    row: &dyn Fn(usize, &str) -> Json,
    input: &dyn Fn(usize) -> Json,
) -> Option<i64> {
    let side = |o: &Operand| match o {
        Operand::Field { row: r, field } => whole(&row(*r, &field.wire)),
        Operand::Input { input: i, .. } => whole(&input(*i)),
        Operand::Number { n, .. } => Some(*n),
        Operand::Local { name, .. } => local_value(f, name, row, input),
        other => panic!("{}: a local reads {other:?}", f.name),
    };
    let l =
        (f.locals.iter().find(|l| l.name == name)).expect("a row holds a local of its function");
    let (a, b) = (side(&l.left)?, side(&l.right)?);
    Some(match l.op {
        ArithOp::Add => a + b,
        ArithOp::Sub => a - b,
        ArithOp::Mul => a * b,
    })
}

/// A `@derived` expression on a row's columns, as SQL reads it: a null operand makes it null.
/// `None` when an operand is missing or this test does not evaluate its type.
fn derived(
    model: &SemanticModel,
    columns: &[ModelColumn],
    column: &ModelColumn,
    e: &DerivedExpr,
    row: &BTreeMap<String, Json>,
) -> Option<Json> {
    let e = match e {
        DerivedExpr::Logical(e) => {
            return Some(json!(truth(model, columns, e, row)?));
        }
        DerivedExpr::Moved(date) => {
            return Some(match row.get(&date.column)? {
                Json::Null => Json::Null,
                at => json!(later(at.as_str()?, date.shift.signed_minutes())),
            });
        }
        DerivedExpr::Arith(e) => e,
    };
    let number = |operand: &ArithOperand| match operand {
        ArithOperand::Int(n) => Some(Some(*n)),
        ArithOperand::Column(c) => match row.get(c)? {
            Json::Null => Some(None),
            n => whole(n).map(Some),
        },
    };
    Some(match (number(&e.lhs)?, number(&e.rhs)?) {
        (Some(l), Some(r)) => {
            let n = match e.op {
                ArithOp::Add => l + r,
                ArithOp::Sub => l - r,
                ArithOp::Mul => l * r,
            };
            match column.col_type {
                ColumnType::Money | ColumnType::Decimal => json!(n.to_string()),
                _ => json!(n),
            }
        }
        _ => Json::Null,
    })
}

/// The value of a logical expression: `Some(None)` where it is neither true nor false.
fn truth(
    model: &SemanticModel,
    columns: &[ModelColumn],
    e: &CheckExpr,
    row: &BTreeMap<String, Json>,
) -> Option<Option<bool>> {
    let not = |t: Option<bool>| t.map(|t| !t);
    let any = |ts: &[Option<bool>]| match ts {
        _ if ts.contains(&Some(true)) => Some(true),
        _ if ts.contains(&None) => None,
        _ => Some(false),
    };
    let ints = |op: &CmpOpModel, a: i64, b: i64| match op {
        CmpOpModel::Eq => a == b,
        CmpOpModel::Ne => a != b,
        CmpOpModel::Lt => a < b,
        CmpOpModel::Le => a <= b,
        CmpOpModel::Gt => a > b,
        _ => a >= b,
    };
    Some(match e {
        CheckExpr::Not(inner) => not(truth(model, columns, inner, row)?),
        CheckExpr::And(a, b) => {
            let both = [a, b].map(|e| truth(model, columns, e, row).map(not));
            not(any(&[both[0]?, both[1]?]))
        }
        CheckExpr::Or(a, b) => {
            let both = [a, b].map(|e| truth(model, columns, e, row));
            any(&[both[0]?, both[1]?])
        }
        CheckExpr::Cmp(prop) => {
            let lhs = row.get(&prop.lhs_column)?;
            let column = columns.iter().find(|col| col.name == prop.lhs_column)?;
            let eq = |v: &EffectValue| -> Option<Option<bool>> {
                Some(Some(match v {
                    EffectValue::Null => lhs.is_null(),
                    EffectValue::Present => !lhs.is_null(),
                    _ if lhs.is_null() => return Some(None),
                    EffectValue::Bool(b) => lhs.as_bool()? == *b,
                    EffectValue::Int(n) => lhs.as_i64()? == *n,
                    EffectValue::EnumVariant(name) => {
                        let declared = model.column_values(column)?;
                        let spelled = declared
                            .iter()
                            .find(|d| **d == name.as_str())
                            .or_else(|| declared.iter().find(|d| d.eq_ignore_ascii_case(name)))?;
                        lhs.as_str()? == *spelled
                    }
                }))
            };
            let of = |vs: &[EffectValue]| {
                let each: Option<Vec<_>> = vs.iter().map(eq).collect();
                each.map(|each| any(&each))
            };
            match (&prop.op, &prop.rhs) {
                (CmpOpModel::In | CmpOpModel::NotIn, CmpRhs::IntLit(_)) => return None,
                (_, CmpRhs::IntLit(_)) if lhs.is_null() => None,
                (op, CmpRhs::IntLit(n)) => Some(ints(op, lhs.as_i64()?, *n)),
                (CmpOpModel::In | CmpOpModel::NotIn, CmpRhs::Column(_)) => return None,
                (op, CmpRhs::Column(c)) => match (lhs, row.get(c)?) {
                    (Json::Null, _) | (_, Json::Null) => None,
                    (a, b) => Some(ints(op, a.as_i64()?, b.as_i64()?)),
                },
                (CmpOpModel::Eq | CmpOpModel::In, CmpRhs::Value(v)) => eq(v)?,
                (CmpOpModel::Ne | CmpOpModel::NotIn, CmpRhs::Value(v)) => not(eq(v)?),
                (CmpOpModel::Eq | CmpOpModel::In, CmpRhs::Values(vs)) => of(vs)?,
                (CmpOpModel::Ne | CmpOpModel::NotIn, CmpRhs::Values(vs)) => not(of(vs)?),
                _ => return None,
            }
        }
    })
}

/// Every case of a sample: a move of each BFS edge, and a refusal on each row in a
/// function's source state BFS makes no move of it from.
fn cases(sample: &str, x: &Explored) -> (Vec<Case>, Vec<String>) {
    let Explored {
        model, domain, run, ..
    } = x;
    let ts = &run.system;
    let c = Conc { ts, model, domain };
    let index: BTreeMap<&str, usize> = domain
        .fns
        .iter()
        .enumerate()
        .map(|(i, f)| (f.name.as_str(), i))
        .collect();
    let mut out: Vec<Case> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut failures = Vec::new();
    // (state, function, slot) of every move of a one-row function.
    let mut moved: BTreeSet<(u32, usize, u8)> = BTreeSet::new();
    let mut push = |case: Case, out: &mut Vec<Case>| {
        let key = format!("{} {:?} {:?}", case.f, case.args, case.expect);
        if seen.insert(key) {
            out.push(case);
        }
    };
    for edge in run.edges() {
        let (act, params) = run.step(edge);
        let action = &ts.actions()[act.index()];
        let ActionOrigin::UseCase { .. } = action.origin else {
            continue;
        };
        if domain.skipped.iter().any(|s| s.action == action.name) {
            continue;
        }
        let pre = &run.states.at(edge.from as usize);
        let post = &run.states.at(edge.to as usize);
        let f = match pick(domain, model, ts, action, params, pre, post) {
            Ok(f) => f,
            Err(why) => {
                failures.push(format!("{sample}: {why}"));
                continue;
            }
        };
        let fi = index[f.name.as_str()];
        if params.len() == 1 {
            moved.insert((edge.from, fi, params[0]));
        }
        let args = arguments(&c, f, action, params, pre, Some(post));
        let expect = Expect::Ran(expected(&c, f, action, params, &args, (pre, post)));
        push(
            Case {
                f: fi,
                args,
                expect,
                from: format!("the move of state {} to {}", edge.from, edge.to),
            },
            &mut out,
        );
    }
    if !run.complete {
        return (out, failures);
    }
    // Refusals, in the converse scope of codegen_equivalence.rs.
    for (fi, f) in domain.fns.iter().enumerate() {
        let Some(action) = ts.actions().iter().find(|a| a.name == f.action) else {
            continue;
        };
        if action.params.len() != 1
            || action.params[0].role != ParamRole::Existing
            || f.rows.len() != 1
            || action
                .guards
                .iter()
                .any(|g| matches!(g.why, GuardWhy::Run { .. }))
        {
            continue;
        }
        let e = action.params[0].entity;
        let entity = ts.entity(e).id.clone();
        for (at, state) in run.states.iter().enumerate() {
            for slot in 0..ts.slots(e) {
                if !state.is_present(ts, e, slot) || moved.contains(&(at as u32, fi, slot as u8)) {
                    continue;
                }
                let rows = Rows::new(
                    ts,
                    model,
                    &state,
                    vec![(entity.clone(), slot)],
                    f.elems.iter().map(|e| e.entity.clone()).collect(),
                );
                if matching(std::slice::from_ref(f), &f.action, &rows).is_empty()
                    || !rows.checks_pass(f)
                    || past_the_clock(ts, f, &clocked(ts, f, rows, &state))
                {
                    continue;
                }
                let args = arguments(&c, f, action, &[slot as u8], &state, None);
                push(
                    Case {
                        f: fi,
                        args,
                        expect: Expect::Refused,
                        from: format!("{entity}#{slot} in state {at}, where BFS makes no move"),
                    },
                    &mut out,
                );
            }
        }
    }
    (out, failures)
}

/// Every record and flat row, with its fields.
fn shapes(d: &DomainModel) -> Vec<(&str, &[Field])> {
    let records = d.records.iter().flat_map(|r| {
        let own = (r.name.as_str(), r.fields.as_slice());
        let row = (r.row.as_ref()).map(|row| (row.name.as_str(), row.fields.as_slice()));
        std::iter::once(own).chain(row)
    });
    let rows = (d.sums.iter()).map(|s| (s.row.as_str(), s.row_fields.as_slice()));
    records.chain(rows).collect()
}

// ── The Rust driver ──────────────────────────────────────────────────────────

const RS_PRELUDE: &str = include_str!("fixtures/codegen/differential/prelude.rs");

fn rs_scalar_dec(s: Scalar, j: &str) -> String {
    match s {
        Scalar::Int => format!("{j}.int()"),
        Scalar::String => format!("{j}.str()"),
        Scalar::Bool => format!("{j}.bool()"),
        other => format!(
            "{j}.str().parse::<{0}>().expect(\"driver: a {0}\")",
            other.name()
        ),
    }
}

fn rs_scalar_enc(s: Scalar, r: &str) -> String {
    match s {
        Scalar::Int => format!("DrvJ::Num(*{r})"),
        Scalar::String => format!("DrvJ::Str({r}.clone())"),
        Scalar::Bool => format!("DrvJ::Bool(*{r})"),
        _ => format!("DrvJ::Str({r}.to_string())"),
    }
}

/// An expression decoding JSON `j` (a `&DrvJ`) as a value of `ty`.
fn rs_dec(d: &DomainModel, ty: &FieldType, nullable: bool, j: &str) -> String {
    if nullable {
        return format!("drv_opt({j}, |j| {})", rs_dec(d, ty, false, "j"));
    }
    match ty {
        FieldType::Scalar(s) => rs_scalar_dec(*s, j),
        FieldType::Enum(name) => {
            format!("{j}.str().parse::<{name}>().expect(\"driver: a value of {name}\")")
        }
        FieldType::Id(name) => match id_repr(d, name) {
            s @ (Scalar::Int | Scalar::Bool | Scalar::String) => {
                format!("{name}::from({})", rs_scalar_dec(s, j))
            }
            _ => format!("{j}.str().parse::<{name}>().expect(\"driver: a {name}\")"),
        },
    }
}

/// [`rs_dec`] into the wrapper of a marked column where `wrapped`.
fn rs_dec_wrapped(d: &DomainModel, ty: &FieldType, null: bool, wrapped: bool, j: &str) -> String {
    match (wrapped, null) {
        (false, _) => rs_dec(d, ty, null, j),
        (true, true) => format!(
            "drv_opt({j}, |j| {})",
            rs_dec_wrapped(d, ty, false, true, "j")
        ),
        (true, false) => format!("Sensitive::new({})", rs_dec(d, ty, false, j)),
    }
}

/// An expression decoding the input `j` (a `&DrvJ`).
fn rs_input_dec(d: &DomainModel, i: &FnInput, j: &str) -> String {
    match &i.ty {
        InputType::Value(ty) => rs_dec_wrapped(d, ty, i.nullable, i.wrapped, j),
        InputType::Rows(name) => format!("{j}.arr().iter().map(dec_{name}).collect::<Vec<_>>()"),
    }
}

/// An expression encoding `r` (a reference to a value of `ty`) as a `DrvJ`.
fn rs_enc(d: &DomainModel, ty: &FieldType, nullable: bool, r: &str) -> String {
    if nullable {
        return format!("drv_opt_enc({r}, |x| {})", rs_enc(d, ty, false, "x"));
    }
    match ty {
        FieldType::Scalar(s) => rs_scalar_enc(*s, r),
        FieldType::Enum(_) => format!("DrvJ::Str({r}.as_str().to_string())"),
        FieldType::Id(name) if !id_parts(d, name).is_empty() => {
            let parts = id_parts(d, name).iter().map(|p| {
                let part = rs_enc(d, &p.ty, false, &format!("(&{r}.{})", rs_ident(&p.wire)));
                format!("(\"{}\", {part})", p.wire)
            });
            format!("drv_obj(vec![{}])", parts.collect::<Vec<_>>().join(", "))
        }
        FieldType::Id(name) => match id_repr(d, name) {
            Scalar::Int => format!("DrvJ::Num({r}.get())"),
            Scalar::Bool => format!("DrvJ::Bool({r}.get())"),
            _ => format!("DrvJ::Str({r}.to_string())"),
        },
    }
}

/// [`rs_enc`] of the field `f` of `v`.
fn rs_field_enc(d: &DomainModel, f: &Field) -> String {
    let at = format!("v.{}", rs_ident(&f.wire));
    match (f.wrapped, f.nullable) {
        (false, _) => rs_enc(d, &f.ty, f.nullable, &format!("(&{at})")),
        (true, true) => format!(
            "drv_opt_enc((&{at}), |x| {})",
            rs_enc(d, &f.ty, false, "x.expose()")
        ),
        (true, false) => rs_enc(d, &f.ty, false, &format!("{at}.expose()")),
    }
}

fn rust_driver(d: &DomainModel) -> String {
    let mut out = String::from(RS_PRELUDE);
    // Decoders and encoders of every record and flat row.
    let shapes = shapes(d);
    for (name, fields) in &shapes {
        let inits: Vec<String> = fields
            .iter()
            .map(|f| {
                format!(
                    "{}: {}",
                    rs_ident(&f.wire),
                    rs_dec_wrapped(
                        d,
                        &f.ty,
                        f.nullable,
                        f.wrapped,
                        &format!("j.get({:?})", f.wire)
                    )
                )
            })
            .collect();
        let _ = writeln!(
            out,
            "fn dec_{name}(j: &DrvJ) -> {name} {{ {name} {{ {} }} }}",
            inits.join(", ")
        );
        let pairs: Vec<String> = fields
            .iter()
            .map(|f| format!("({:?}, {})", f.wire, rs_field_enc(d, f)))
            .collect();
        let _ = writeln!(
            out,
            "fn enc_{name}(v: &{name}) -> DrvJ {{ drv_obj(vec![{}]) }}",
            pairs.join(", ")
        );
    }
    for sum in &d.sums {
        for v in &sum.variants {
            let _ = writeln!(
                out,
                "fn dec_{0}(j: &DrvJ) -> {0} {{ match {1}::from_row(dec_{2}(j)) {{ ::core::result::Result::Ok({1}::{3}(v)) => v, other => panic!(\"driver: from_row gives {{other:?}}\") }} }}",
                v.name,
                sum.name,
                sum.row,
                rs_variant(&v.value.ident)
            );
            let _ = writeln!(
                out,
                "fn enc_{0}(v: &{0}) -> DrvJ {{ enc_{2}(&{1}::from(v.clone()).into_row()) }}",
                v.name, sum.name, sum.row
            );
        }
    }
    for s in &d.sums {
        let _ = writeln!(
            out,
            "fn dec_{0}(j: &DrvJ) -> {0} {{ {0}::from_row(dec_{1}(j)).expect(\"driver: from_row\") }}",
            s.name, s.row
        );
    }
    let mut run = String::from("fn drv_run(f: i64, a: &[DrvJ]) -> DrvJ {\n    match f {\n");
    for (k, f) in d.fns.iter().enumerate() {
        let _ = writeln!(run, "        {k} => case_{k}(a),");
        let mut body = String::new();
        let mut call = Vec::new();
        let mut at = 0;
        for r in &f.rows {
            let _ = writeln!(body, "    let a{at} = dec_{}(&a[{at}]);", r.ty);
            call.push(format!("a{at}"));
            at += 1;
        }
        for m in &f.marks_in {
            let id_ty = d
                .marks
                .iter()
                .find(|x| x.name == m.ty)
                .expect("a mark")
                .id_ty
                .clone();
            let _ = writeln!(
                body,
                "    let a{at} = {} {{ id: {} }};",
                m.ty,
                rs_dec(d, &FieldType::Id(id_ty), false, &format!("(&a[{at}])"))
            );
            call.push(format!("a{at}"));
            at += 1;
        }
        if let Some(ev) = &f.event_in {
            let decl = d.events.iter().find(|e| e.name == ev.ty).expect("an event");
            let value = if decl.fields.is_empty() {
                ev.ty.clone()
            } else {
                let inits: Vec<String> = decl
                    .fields
                    .iter()
                    .map(|x| {
                        format!(
                            "{}: {}",
                            rs_ident(&x.name),
                            rs_dec(
                                d,
                                &FieldType::Id(x.id_ty.clone()),
                                false,
                                &format!("a[{at}].get({:?})", x.name)
                            )
                        )
                    })
                    .collect();
                format!("{} {{ {} }}", ev.ty, inits.join(", "))
            };
            let _ = writeln!(body, "    let a{at} = {value};");
            call.push(format!("a{at}"));
            at += 1;
        }
        for i in &f.inputs {
            let _ = writeln!(
                body,
                "    let a{at} = {};",
                rs_input_dec(d, i, &format!("(&a[{at}])"))
            );
            call.push(if matches!(i.ty, InputType::Rows(_)) {
                format!("&a{at}")
            } else {
                format!("a{at}")
            });
            at += 1;
        }
        let _ = writeln!(
            body,
            "    let r = {}({});",
            rs_ident(&snake(&f.name)),
            call.join(", ")
        );
        let error = &d.error_of(&f.usecase).expect("an error type").name;
        let rejected = if f.conditions.is_empty() {
            String::new()
        } else {
            format!("::core::result::Result::Err({error}::Rejected(e)) => return drv_obj(vec![(\"rejected\", DrvJ::Str(e.condition.to_string()))]), ")
        };
        let _ = writeln!(
            body,
            "    let r = match r {{ ::core::result::Result::Ok(r) => r, {rejected}::core::result::Result::Err(e) => panic!(\"driver: {{e}}\") }};"
        );
        let mut pairs = Vec::new();
        for o in &f.outputs {
            match &o.kind {
                OutKind::Row { ty, .. } => pairs.push(format!(
                    "(\"row.{}\", enc_{ty}(&r.{}))",
                    o.name,
                    rs_ident(&o.name)
                )),
                OutKind::Deleted { id: Some(key), .. } => pairs.push(format!(
                    "(\"deleted.{}\", {})",
                    o.name,
                    rs_enc(
                        d,
                        &FieldType::Id(key.ty.clone()),
                        false,
                        &format!("(&r.{})", rs_ident(&o.name))
                    )
                )),
                OutKind::Deleted { id: None, .. } => {}
            }
        }
        for list in f.each.iter().flat_map(|e| e.lists()) {
            let InputType::Rows(ty) = &f.inputs[list.input].ty else {
                panic!("{}: {} is no list", f.name, list.field);
            };
            let (name, rows) = (&list.field, rs_ident(&list.field));
            pairs.push(format!(
                "(\"each.{name}\", DrvJ::Arr(r.{rows}.iter().map(|c| enc_{ty}(&c.row)).collect()))"
            ));
            pairs.push(format!(
                "(\"count.{name}\", DrvJ::Num(r.{rows}.len() as i64))"
            ));
        }
        for m in &f.marks_out {
            let id_ty = d
                .marks
                .iter()
                .find(|x| x.name == m.ty)
                .expect("a mark")
                .id_ty
                .clone();
            pairs.push(format!(
                "(\"mark.{}\", {})",
                m.name,
                rs_enc(
                    d,
                    &FieldType::Id(id_ty),
                    false,
                    &format!("(&r.{}.id)", rs_ident(&m.name))
                )
            ));
        }
        for ev in &f.raises {
            let ev_field = rs_ident(&snake(&ev.ty));
            for (field, _) in &ev.ids {
                pairs.push(format!(
                    "(\"event.{}.{}\", {})",
                    snake(&ev.ty),
                    field.name,
                    rs_enc(
                        d,
                        &FieldType::Id(field.id_ty.clone()),
                        false,
                        &format!("(&r.{ev_field}.{})", rs_ident(&field.name))
                    )
                ));
            }
        }
        let _ = writeln!(
            out,
            "fn case_{k}(a: &[DrvJ]) -> DrvJ {{\n{body}    drv_obj(vec![(\"ran\", drv_obj(vec![{}]))])\n}}",
            pairs.join(", ")
        );
    }
    run.push_str("        _ => panic!(\"driver: no function {f}\"),\n    }\n}\n");
    out.push_str(&run);
    out
}

// ── The Go driver ────────────────────────────────────────────────────────────

const GO_PRELUDE: &str = include_str!("fixtures/codegen/differential/prelude.go");

fn go_scalar(s: Scalar) -> &'static str {
    match s {
        Scalar::Int => "int64",
        Scalar::String => "string",
        Scalar::Bool => "bool",
        other => other.name(),
    }
}

fn go_type(ty: &FieldType) -> String {
    match ty {
        FieldType::Scalar(s) => go_scalar(*s).to_string(),
        FieldType::Enum(n) | FieldType::Id(n) => n.clone(),
    }
}

fn go_scalar_dec(s: Scalar, j: &str) -> String {
    match s {
        Scalar::Int => format!("drvInt({j})"),
        Scalar::String => format!("drvStr({j})"),
        Scalar::Bool => format!("drvBool({j})"),
        other => format!("{}(drvStr({j}))", other.name()),
    }
}

fn go_scalar_enc(s: Scalar, v: &str) -> String {
    match s {
        Scalar::Int => format!("int64({v})"),
        Scalar::Bool => format!("bool({v})"),
        _ => format!("string({v})"),
    }
}

fn go_dec(d: &DomainModel, ty: &FieldType, nullable: bool, j: &str) -> String {
    if nullable {
        return format!(
            "drvOpt({j}, func(j any) {} {{ return {} }})",
            go_type(ty),
            go_dec(d, ty, false, "j")
        );
    }
    match ty {
        FieldType::Scalar(s) => go_scalar_dec(*s, j),
        FieldType::Enum(name) => format!("{name}(drvStr({j}))"),
        FieldType::Id(name) => format!("{name}({})", go_scalar_dec(id_repr(d, name), j)),
    }
}

/// [`go_dec`] into the wrapper of a marked column where `wrapped`.
fn go_dec_wrapped(d: &DomainModel, ty: &FieldType, null: bool, wrapped: bool, j: &str) -> String {
    match (wrapped, null) {
        (false, _) => go_dec(d, ty, null, j),
        (true, true) => format!(
            "drvOpt({j}, func(j any) Sensitive[{}] {{ return {} }})",
            go_type(ty),
            go_dec_wrapped(d, ty, false, true, "j")
        ),
        (true, false) => format!("SensitiveOf({})", go_dec(d, ty, false, j)),
    }
}

/// An expression decoding the input `j`.
fn go_input_dec(d: &DomainModel, i: &FnInput, j: &str) -> String {
    match &i.ty {
        InputType::Value(ty) => go_dec_wrapped(d, ty, i.nullable, i.wrapped, j),
        InputType::Rows(name) => format!("drvList({j}, drvDec{name})"),
    }
}

fn go_enc(d: &DomainModel, ty: &FieldType, nullable: bool, v: &str) -> String {
    if nullable {
        return format!(
            "drvPtr({v}, func(x {}) any {{ return {} }})",
            go_type(ty),
            go_enc(d, ty, false, "x")
        );
    }
    match ty {
        FieldType::Scalar(s) => go_scalar_enc(*s, v),
        FieldType::Enum(_) => format!("string({v})"),
        FieldType::Id(name) if !id_parts(d, name).is_empty() => {
            let parts = id_parts(d, name).iter().map(|p| {
                let part = go_enc(d, &p.ty, false, &format!("{v}.{}", p.pascal));
                format!("\"{}\": {part}", p.wire)
            });
            format!("map[string]any{{{}}}", parts.collect::<Vec<_>>().join(", "))
        }
        FieldType::Id(name) => go_scalar_enc(id_repr(d, name), v),
    }
}

/// [`go_enc`] of the field `f` of `v`.
fn go_field_enc(d: &DomainModel, f: &Field) -> String {
    let at = format!("v.{}", f.pascal);
    match (f.wrapped, f.nullable) {
        (false, _) => go_enc(d, &f.ty, f.nullable, &at),
        (true, true) => format!(
            "drvPtr({at}, func(x Sensitive[{}]) any {{ return {} }})",
            go_type(&f.ty),
            go_enc(d, &f.ty, false, "x.Expose()")
        ),
        (true, false) => go_enc(d, &f.ty, false, &format!("{at}.Expose()")),
    }
}

fn go_driver(d: &DomainModel) -> String {
    let mut out = String::from(GO_PRELUDE);
    let shapes = shapes(d);
    for (name, fields) in &shapes {
        let inits: Vec<String> = fields
            .iter()
            .map(|f| {
                format!(
                    "{}: {}",
                    f.pascal,
                    go_dec_wrapped(
                        d,
                        &f.ty,
                        f.nullable,
                        f.wrapped,
                        &format!("drvGet(j, {:?})", f.wire)
                    )
                )
            })
            .collect();
        let _ = writeln!(
            out,
            "\nfunc drvDec{name}(j any) {name} {{ return {name}{{{}}} }}",
            inits.join(", ")
        );
        let pairs: Vec<String> = fields
            .iter()
            .map(|f| format!("{:?}: {}", f.wire, go_field_enc(d, f)))
            .collect();
        let _ = writeln!(
            out,
            "\nfunc drvEnc{name}(v {name}) map[string]any {{ return map[string]any{{{}}} }}",
            pairs.join(", ")
        );
    }
    for sum in &d.sums {
        for v in &sum.variants {
            let _ = writeln!(
                out,
                "\nfunc drvDec{0}(j any) {0} {{\n\ts, err := {1}FromRow(drvDec{2}(j))\n\tif err != nil {{\n\t\tpanic(\"driver: from_row: \" + err.Error())\n\t}}\n\tv, ok := s.({0})\n\tif !ok {{\n\t\tpanic(fmt.Sprintf(\"driver: from_row gives %T\", s))\n\t}}\n\treturn v\n}}",
                v.name, sum.name, sum.row
            );
            let _ = writeln!(
                out,
                "\nfunc drvEnc{0}(v {0}) map[string]any {{ return drvEnc{2}({1}ToRow(v)) }}",
                v.name, sum.name, sum.row
            );
        }
    }
    for s in &d.sums {
        let _ = writeln!(
            out,
            "\nfunc drvDec{0}(j any) {0} {{\n\ts, err := {0}FromRow(drvDec{1}(j))\n\tif err != nil {{\n\t\tpanic(\"driver: from_row: \" + err.Error())\n\t}}\n\treturn s\n}}",
            s.name, s.row
        );
    }
    let mut run = String::from("\nfunc drvRun(f int64, a []any) map[string]any {\n\tswitch f {\n");
    for (k, f) in d.fns.iter().enumerate() {
        let _ = writeln!(run, "\tcase {k}:\n\t\treturn drvCase{k}(a)");
        let mut call = Vec::new();
        let mut at = 0;
        for r in &f.rows {
            call.push(format!("drvDec{}(a[{at}])", r.ty));
            at += 1;
        }
        for m in &f.marks_in {
            let id_ty = d
                .marks
                .iter()
                .find(|x| x.name == m.ty)
                .expect("a mark")
                .id_ty
                .clone();
            call.push(format!(
                "{}{{Id: {}}}",
                m.ty,
                go_dec(d, &FieldType::Id(id_ty), false, &format!("a[{at}]"))
            ));
            at += 1;
        }
        if let Some(ev) = &f.event_in {
            let decl = d.events.iter().find(|e| e.name == ev.ty).expect("an event");
            let inits: Vec<String> = decl
                .fields
                .iter()
                .map(|x| {
                    format!(
                        "{}: {}",
                        type_ident(&x.name),
                        go_dec(
                            d,
                            &FieldType::Id(x.id_ty.clone()),
                            false,
                            &format!("drvGet(a[{at}], {:?})", x.name)
                        )
                    )
                })
                .collect();
            call.push(format!("{}{{{}}}", ev.ty, inits.join(", ")));
            at += 1;
        }
        for i in &f.inputs {
            call.push(go_input_dec(d, i, &format!("a[{at}]")));
            at += 1;
        }
        // Only `Rejected` is a refusal; any other error (`InvalidArgument`) is reported as
        // itself, so the judge fails it.
        let mut body = String::new();
        let _ = writeln!(
            body,
            "\tr, err := {}({})\n\tif err != nil {{\n\t\treturn drvErr(err)\n\t}}",
            f.name,
            call.join(", ")
        );
        let mut pairs = Vec::new();
        for o in &f.outputs {
            let field = type_ident(&o.name);
            match &o.kind {
                OutKind::Row { ty, .. } => {
                    pairs.push(format!("\"row.{}\": drvEnc{ty}(r.{field})", o.name))
                }
                OutKind::Deleted { id: Some(key), .. } => pairs.push(format!(
                    "\"deleted.{}\": {}",
                    o.name,
                    go_enc(
                        d,
                        &FieldType::Id(key.ty.clone()),
                        false,
                        &format!("r.{field}")
                    )
                )),
                OutKind::Deleted { id: None, .. } => {}
            }
        }
        for list in f.each.iter().flat_map(|e| e.lists()) {
            let InputType::Rows(ty) = &f.inputs[list.input].ty else {
                panic!("{}: {} is no list", f.name, list.field);
            };
            let (name, rows) = (&list.field, type_ident(&list.field));
            pairs.push(format!(
                "\"each.{name}\": drvChanged(r.{rows}, drvEnc{ty}), \"count.{name}\": len(r.{rows})"
            ));
        }
        for m in &f.marks_out {
            let id_ty = d
                .marks
                .iter()
                .find(|x| x.name == m.ty)
                .expect("a mark")
                .id_ty
                .clone();
            pairs.push(format!(
                "\"mark.{}\": {}",
                m.name,
                go_enc(
                    d,
                    &FieldType::Id(id_ty),
                    false,
                    &format!("r.{}.Id", type_ident(&m.name))
                )
            ));
        }
        for ev in &f.raises {
            for (field, _) in &ev.ids {
                pairs.push(format!(
                    "\"event.{}.{}\": {}",
                    snake(&ev.ty),
                    field.name,
                    go_enc(
                        d,
                        &FieldType::Id(field.id_ty.clone()),
                        false,
                        &format!("r.{}.{}", ev.ty, type_ident(&field.name))
                    )
                ));
            }
        }
        if pairs.is_empty() {
            body.push_str("\t_ = r\n");
        }
        let _ = writeln!(
            out,
            "\nfunc drvCase{k}(a []any) map[string]any {{\n{body}\treturn map[string]any{{\"ran\": map[string]any{{{}}}}}\n}}",
            pairs.join(", ")
        );
    }
    run.push_str("\t}\n\tpanic(fmt.Sprintf(\"driver: no function %d\", f))\n}\n");
    out.push_str(&run);
    if d.fns.iter().any(|f| f.each.is_some()) {
        out.push_str("\nfunc drvChanged[R any](rows []ChangedRow[R], enc func(R) map[string]any) []any {\n\tout := []any{}\n\tfor _, c := range rows {\n\t\tout = append(out, enc(c.Row))\n\t}\n\treturn out\n}\n");
    }
    out
}

// ── Running ──────────────────────────────────────────────────────────────────

fn scratch(lang: &str, sample: &str) -> PathBuf {
    let name: String = sample
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let dir = std::env::temp_dir()
        .join(format!(
            "rdra-ish-codegen-differential-{}",
            std::process::id()
        ))
        .join(lang)
        .join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn printed(x: &Explored, lang: Lang, package: &str) -> String {
    let options = Options {
        lang,
        package: package.to_string(),
        model_path: "sample".to_string(),
        model_hash: None,
        slice: None,
        version: "test".to_string(),
        conformance: None,
        seal: false,
        serde: false,
        asynchronous: false,
        skeletons: false,
        http: false,
        ceilings: Default::default(),
        check: CheckStatus::Passed {
            bounds: "test".to_string(),
            run: x.check.clone(),
            reached: Default::default(),
        },
    };
    generate(&x.model, &options, &|_| None).expect("generates")
}

fn must(cmd: &mut Command, what: &str) {
    let output = cmd.output().unwrap_or_else(|e| panic!("{what}: {e}"));
    assert!(
        output.status.success(),
        "{what}:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Runs `exe` on the cases, one JSON line each, and returns its result lines.
fn drive(exe: &Path, cases: &[Case]) -> Vec<Json> {
    let mut input = String::new();
    for c in cases {
        input.push_str(&json!({ "f": c.f, "a": c.args }).to_string());
        input.push('\n');
    }
    let mut child = Command::new(exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("runs the driver");
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        use std::io::Write;
        stdin.write_all(input.as_bytes()).unwrap();
    });
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap();
    assert!(
        output.status.success(),
        "{} failed:\n{}",
        exe.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    let lines: Vec<Json> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).expect("a JSON result line"))
        .collect();
    assert_eq!(lines.len(), cases.len(), "one result line per case");
    lines
}

/// The value at a path: `row.<out>.<column>` is a column of a returned row (the driver
/// returns the row as an object under `row.<out>`); `deleted.<out>`, `mark.<name>` and
/// `event.<type>.<field>` are ids under their own keys. `each.<list>.<n>.<column>` is a column of
/// the changed row `n` of a list, of which `count.<list>` is the number.
fn at<'j>(ran: &'j Json, path: &str) -> Option<&'j Json> {
    if let Some(rest) = path.strip_prefix("each.") {
        let mut parts = rest.splitn(3, '.');
        let rows = ran.get(format!("each.{}", parts.next()?))?;
        let row = rows.get(parts.next()?.parse::<usize>().ok()?)?;
        return row.get(parts.next()?);
    }
    match path.strip_prefix("row.") {
        Some(rest) => {
            let (name, column) = rest.split_once('.')?;
            ran.get(format!("row.{name}"))?.get(column)
        }
        None => ran.get(path),
    }
}

/// Failures of one language's results against the cases.
fn judge(
    lang: &str,
    sample: &str,
    d: &DomainModel,
    cases: &[Case],
    results: &[Json],
    tally: &mut Tally,
) -> Vec<String> {
    let mut failures = Vec::new();
    for (case, result) in cases.iter().zip(results) {
        let f = &d.fns[case.f];
        let say = |what: String| format!("{lang} {sample}: {} on {}: {what}", f.name, case.from);
        match (&case.expect, result) {
            (Expect::Ran(checks), r) if r.get("ran").is_some() => {
                tally.ran += 1;
                let ran = &r["ran"];
                for (path, want, known) in checks {
                    let got = at(ran, path);
                    let ok = match known {
                        Known::Present => got.is_some_and(|g| !g.is_null()),
                        _ => got.is_some_and(|got| same(got, want)),
                    };
                    if !ok {
                        let by = match known {
                            Known::Untracked => "the IR writes",
                            Known::Derived => "its @derived expression gives",
                            _ => "BFS holds",
                        };
                        failures.push(say(format!(
                            "{path} is {}, {by} {}",
                            got.map_or("missing".to_string(), Json::to_string),
                            if *known == Known::Present {
                                "a value".to_string()
                            } else {
                                want.to_string()
                            }
                        )));
                    }
                }
            }
            (Expect::Refused, r) if r.get("rejected").is_some() => tally.refused += 1,
            (Expect::Ran(_), r) => {
                failures.push(say(format!("BFS moves; the function returns {r}")))
            }
            (Expect::Refused, r) => {
                failures.push(say(format!("BFS makes no move; the function returns {r}")))
            }
        }
    }
    failures
}

#[derive(Default)]
struct Tally {
    ran: usize,
    refused: usize,
}

/// The samples whose check and BFS take seconds each in a debug build: the domain samples.
/// They run in `printed_code_agrees_on_the_domain_samples`.
const DOMAIN: [&str; 5] = [
    "samples/clinic-ops",
    "samples/patent-ops",
    "samples/food-permit-ops",
    "samples/insurance-claim-ops",
    "samples/oidc-auth",
];

/// Every `samples.txt` root but the domain samples: about 30 s in a debug build.
#[test]
fn printed_code_agrees_on_the_small_samples() {
    agree(|s| !DOMAIN.contains(&s));
}

/// The domain samples: about 100 s in a debug build. `scripts/diff-test.sh` skips it; CI's
/// check job runs it when a change touches codegen, and its slow-tests job on main.
#[test]
fn printed_code_agrees_on_the_domain_samples() {
    agree(|s| DOMAIN.contains(&s));
}

/// The `@derived` columns the functions compute, on a model of its own: a Bool derived from
/// an Int, from the state tag, and from a nullable column, by a create, transitions, and
/// updates (tests/fixtures/codegen/derived.rdra).
#[test]
fn printed_code_computes_the_derived_columns() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/derived.rdra".to_string(),
    ]);
}

/// Conditions that read a derived number: a product, a difference that is null while an operand
/// is, one of a parent row, and one against another
/// (tests/fixtures/codegen/derived_conditions.rdra).
#[test]
fn printed_code_checks_conditions_on_derived_numbers() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/derived_conditions.rdra".to_string(),
    ]);
}

/// `sets` that move a date by a length of time, over the ends of months and in another time zone
/// (tests/fixtures/codegen/moved_times.rdra, moved_days.rdra), and `@derived` dates
/// (derived_times.rdra, derived_days.rdra).
#[test]
fn printed_code_moves_dates() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/moved_times.rdra".to_string(),
        "crates/rdra-ish-cli/tests/fixtures/codegen/moved_days.rdra".to_string(),
        "crates/rdra-ish-cli/tests/fixtures/codegen/derived_times.rdra".to_string(),
        "crates/rdra-ish-cli/tests/fixtures/codegen/derived_days.rdra".to_string(),
    ]);
}

/// `sets` that take away a calculated number (tests/fixtures/codegen/derived_sets.rdra).
#[test]
fn printed_code_writes_calculated_numbers() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/derived_sets.rdra".to_string(),
    ]);
}

/// `sets` that copy a calculated number, or a sum of a sum
/// (tests/fixtures/codegen/derived_copies.rdra).
#[test]
fn printed_code_copies_calculated_numbers() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/derived_copies.rdra".to_string(),
    ]);
}

/// `sets` to the calculated total of the rows of one call
/// (tests/fixtures/codegen/many_derived_total.rdra).
#[test]
fn printed_code_writes_the_calculated_total_of_a_call() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/many_derived_total.rdra".to_string(),
    ]);
}

/// Derived numbers whose names meet each other, a row or a variable of the generated code
/// (tests/fixtures/codegen/derived_names.rdra).
#[test]
fn derived_numbers_keep_their_own_names() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/derived_names.rdra".to_string(),
    ]);
}

/// Enum and Bool columns marked `@null`, which hold null (#359): a create leaves them null
/// where they have no default, and a set writes a value and null back
/// (tests/fixtures/codegen/nullable_enum_bool.rdra).
#[test]
fn printed_code_writes_null_to_nullable_enum_and_bool_columns() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/nullable_enum_bool.rdra".to_string(),
    ]);
}

/// Columns typed by a `variation` and marked `@null`: `sets(.., null)` on a create and an
/// update, a created row's unset column, `chooses`, and a condition that reads null
/// (tests/fixtures/codegen/nullable_variation.rdra).
#[test]
fn printed_code_writes_null_to_nullable_variation_columns() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/nullable_variation.rdra".to_string(),
    ]);
}

/// Values the caller chooses for nullable Enum, Bool and Int columns (`== present`), and
/// `==`, `!=` and orderings on a nullable Int, which a null satisfies only as `!=`
/// (tests/fixtures/codegen/nullable_inputs.rdra).
#[test]
fn printed_code_takes_and_compares_values_of_nullable_columns() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/nullable_inputs.rdra".to_string(),
    ]);
}

/// `chooses` on columns of every type: the function writes the value the caller gives, null
/// where the column may be null, and refuses an Int past its ceiling
/// (tests/fixtures/codegen/caller_values.rdra).
#[test]
fn printed_code_writes_the_values_the_caller_gives() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/caller_values.rdra".to_string(),
    ]);
}

/// Date and DateTime columns compared with `now`: the function takes the current time, here in
/// another time zone than the rows' DateTimes, and compares instants. A mark the model writes
/// to such a column is an input (tests/fixtures/codegen/deadlines.rdra).
#[test]
fn printed_code_compares_dates_with_the_current_time() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/deadlines.rdra".to_string(),
    ]);
}

/// One column plus or minus another, written to a third (tests/fixtures/codegen/sum_columns.rdra).
#[test]
fn printed_code_adds_one_column_to_another() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/sum_columns.rdra".to_string(),
    ]);
}

/// Columns copied from a row the step creates, and a caller that picks from a part of a column's
/// values (tests/fixtures/codegen/created_copies.rdra).
#[test]
fn printed_code_copies_from_a_created_row() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/created_copies.rdra".to_string(),
    ]);
}

/// Conditions on the value the caller gives a column that the step updates
/// (tests/fixtures/codegen/given_values.rdra and given_fields.rdra).
#[test]
fn printed_code_checks_the_value_a_caller_gives() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/given_values.rdra".to_string(),
        "crates/rdra-ish-cli/tests/fixtures/codegen/given_fields.rdra".to_string(),
    ]);
}

/// Conditions that compare columns, amounts and the values the caller gives, and numbers written
/// to a Money column (tests/fixtures/codegen/compare_columns.rdra, compare_amounts.rdra
/// and compare_times.rdra).
#[test]
fn printed_code_compares_columns_and_amounts() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/compare_columns.rdra".to_string(),
        "crates/rdra-ish-cli/tests/fixtures/codegen/compare_amounts.rdra".to_string(),
        "crates/rdra-ish-cli/tests/fixtures/codegen/compare_times.rdra".to_string(),
    ]);
}

/// A use case that runs only with two rows of an entity, which `instances` under `[check]`
/// gives (tests/fixtures/codegen/quorum).
#[test]
fn printed_code_takes_the_second_row_a_condition_counts() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/quorum".to_string()
    ]);
}

/// Conditions that compare a key with a key or with the row it names, and one that reads a row
/// for its related rows alone (tests/fixtures/codegen/compare_keys).
#[test]
fn printed_code_compares_keys() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/compare_keys".to_string(),
        "crates/rdra-ish-cli/tests/fixtures/codegen/same_columns".to_string(),
        "crates/rdra-ish-cli/tests/fixtures/codegen/peer_order".to_string(),
        "crates/rdra-ish-cli/tests/fixtures/codegen/peer_amount".to_string(),
    ]);
}

/// A primary key the model writes as a number, and columns copied from a row the same step
/// updates (tests/fixtures/codegen/written_values.rdra).
#[test]
fn printed_code_writes_the_values_the_model_gives() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/written_values.rdra".to_string(),
    ]);
}

/// The use case vocabulary #335 prints: a created row's optional key left null, `links`,
/// `relinks` and `unlinks`, a `.when` on a chosen value and on a value chosen present or
/// null, a copy from the parent row, a condition on the key of the created row, a later step
/// that takes the rows of an earlier step and checks the key between them, and a choice among
/// arms of a second lifecycle column (tests/fixtures/codegen/use_case_vocabulary.rdra).
#[test]
fn printed_code_agrees_on_the_use_case_vocabulary() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/use_case_vocabulary.rdra".to_string(),
    ]);
}

/// Additions to an Int column, `sets(UC, E.col == E.col + k)` and `- k`: the functions write the
/// row's value plus the constant, a subtraction is refused below 0 and an addition past the
/// column's ceiling
/// (tests/fixtures/codegen/offsets.rdra). Additions of another row's column,
/// `sets(UC, E.col == E.col - F.n)`: the amount is a value the caller gives a created row, for
/// each row of a call with several, or one a loaded row holds
/// (tests/fixtures/codegen/many_stock.rdra). Additions to a column of a row the call creates, from
/// its `@default` up (tests/fixtures/codegen/many_total.rdra).
#[test]
fn printed_code_adds_to_a_column() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/offsets.rdra".to_string(),
        "crates/rdra-ish-cli/tests/fixtures/codegen/many_stock.rdra".to_string(),
        "crates/rdra-ish-cli/tests/fixtures/codegen/many_total.rdra".to_string(),
    ]);
}

/// A call of `updates(..).each(..)` takes the rows of the parent as a list, changes those that match
/// and adds their amounts to the rows they name (tests/fixtures/codegen/each_rows.rdra).
#[test]
fn printed_code_changes_every_matching_row() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/each_rows.rdra".to_string(),
    ]);
}

/// A call of `updates(..).role(..)` takes each row by its role, and writes the row of a role only as
/// the lines of that role say (tests/fixtures/codegen/role_rows.rdra).
#[test]
fn printed_code_writes_each_row_by_its_role() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/role_rows.rdra".to_string(),
    ]);
}

/// A condition on a total adds up, or counts, the rows linked to the call's own
/// (tests/fixtures/codegen/total_rows.rdra).
#[test]
fn printed_code_adds_up_the_rows_of_a_condition() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/total_rows.rdra".to_string(),
    ]);
}

/// A `@version` column starts at 1 and gains 1 on each update, and a function takes the version
/// its caller saw (tests/fixtures/codegen/seen_version.rdra).
#[test]
fn printed_code_advances_a_version() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/seen_version.rdra".to_string(),
    ]);
}

/// `in` and `not in` in a logical `@derived` over a nullable Int, read in conditions, are
/// null while the Int is (#374): the functions take the derived columns as inputs, and their
/// conditions compare the nullable Int
/// (tests/fixtures/codegen/derived_null_in.rdra).
#[test]
fn printed_code_agrees_on_a_derived_in_over_a_null_int() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/derived_null_in.rdra".to_string(),
    ]);
}

/// The functions take and return the values of `@personal` and `@secret` columns wrapped, and
/// their conditions read them (tests/fixtures/codegen/personal_data.rdra).
#[test]
fn printed_code_agrees_on_marked_columns() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/personal_data.rdra".to_string(),
    ]);
}

/// A key of an entity to itself, with two rows: the row a function writes takes the parent it
/// was given, not its own id (tests/fixtures/codegen/self_key.rdra).
#[test]
fn printed_code_links_a_row_to_another_of_its_entity() {
    agree_on(vec![
        "crates/rdra-ish-cli/tests/fixtures/codegen/self_key.rdra".to_string(),
    ]);
}

fn agree(pick_sample: impl Fn(&str) -> bool) {
    agree_on(samples().into_iter().filter(|s| pick_sample(s)).collect());
}

fn agree_on(samples: Vec<String>) {
    let only = std::env::var("RDRA_CODEGEN_SAMPLE").ok();
    let go = tool("go", CODEGEN);
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let mut failures: Vec<String> = Vec::new();
    let mut rust = Tally::default();
    let mut golang = Tally::default();
    let (mut total, mut refusals) = (0usize, 0usize);
    for sample in samples {
        if only.as_ref().is_some_and(|o| !sample.contains(o.as_str())) {
            continue;
        }
        let start = Instant::now();
        if !check_passes(&sample) {
            continue;
        }
        let x = explore(&sample);
        let (cases, why) = cases(&sample, &x);
        failures.extend(why);
        if cases.is_empty() {
            continue;
        }
        total += cases.len();
        refusals += (cases.iter())
            .filter(|c| matches!(c.expect, Expect::Refused))
            .count();
        let d = &x.domain;
        let explored = start.elapsed();

        let dir = scratch("rust", &sample);
        std::fs::write(dir.join("domain.rs"), printed(&x, Lang::Rust, "domain")).unwrap();
        std::fs::write(dir.join("driver.rs"), rust_driver(d)).unwrap();
        let exe = dir.join(format!("driver{}", std::env::consts::EXE_SUFFIX));
        must(
            Command::new(&rustc)
                .args(["--edition", "2021", "-A", "warnings", "-o"])
                .arg(&exe)
                .arg(dir.join("driver.rs")),
            &format!("rustc on the driver of {sample}"),
        );
        let results = drive(&exe, &cases);
        failures.extend(judge("rust", &sample, d, &cases, &results, &mut rust));
        let ran_rust = start.elapsed();

        if go {
            let dir = scratch("go", &sample);
            std::fs::write(dir.join("domain.go"), printed(&x, Lang::Go, "main")).unwrap();
            std::fs::write(dir.join("driver.go"), go_driver(d)).unwrap();
            std::fs::write(dir.join("go.mod"), "module example.com/driver\n\ngo 1.21\n").unwrap();
            let exe = dir.join(format!("driver{}", std::env::consts::EXE_SUFFIX));
            must(
                Command::new("go")
                    .args(["build", "-o"])
                    .arg(&exe)
                    .arg(".")
                    .current_dir(&dir)
                    .env("GOFLAGS", "-mod=mod"),
                &format!("go build on the driver of {sample}"),
            );
            let results = drive(&exe, &cases);
            failures.extend(judge("go", &sample, d, &cases, &results, &mut golang));
        }
        eprintln!(
            "{sample}: {} cases; check and BFS {:.1}s, Rust {:.1}s, Go {:.1}s",
            cases.len(),
            explored.as_secs_f64(),
            (ran_rust - explored).as_secs_f64(),
            (start.elapsed() - ran_rust).as_secs_f64()
        );
    }
    failures.sort();
    failures.dedup();
    // One failure per language, sample and function, with how many it stands for.
    let mut groups: BTreeMap<&str, (&str, usize)> = BTreeMap::new();
    for f in &failures {
        let key = f.split(" on ").next().unwrap_or(f);
        groups.entry(key).or_insert((f, 0)).1 += 1;
    }
    assert!(
        failures.is_empty(),
        "{} disagreement(s); one of each language, sample and function:\n{}",
        failures.len(),
        groups
            .values()
            .take(60)
            .map(|(f, n)| format!("{f} (and {} more)", n - 1))
            .collect::<Vec<_>>()
            .join("\n")
    );
    eprintln!(
        "{total} cases; Rust ran {} and refused {}; Go ran {} and refused {}",
        rust.ran, rust.refused, golang.ran, golang.refused
    );
    if only.is_some() {
        return;
    }
    assert!(
        rust.ran > 0 && (rust.refused > 0 || refusals == 0),
        "Rust ran or refused no case"
    );
    if go {
        assert!(
            golang.ran > 0 && (golang.refused > 0 || refusals == 0),
            "Go ran or refused no case"
        );
    }
}
