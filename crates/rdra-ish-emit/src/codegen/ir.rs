//! The language-neutral domain model the printers print. Every choice (a name, a type, an
//! obligation) is made here once, so the three languages agree.

use rdra_ish_core::model::{
    ClockMarks, DerivedExpr, Sensitivity, TextFormat, TypeDetail, ULID_LENGTH,
};
use rdra_ish_syntax::ast::ArithOp;

use super::limit::{email_domain, LARGEST_INT};
pub use super::limit::{ColumnLimit, Limit};

/// The type that holds the value of a `@personal` or `@secret` column in a domain type.
pub const SENSITIVE: &str = "Sensitive";
/// The function that makes one, in Go.
pub const SENSITIVE_OF: &str = "SensitiveOf";

/// A column's value type before a printer names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Int,
    String,
    Bool,
    Money,
    Decimal,
    Date,
    DateTime,
}

impl Scalar {
    /// The scalars whose representation a project picks: printed in the prelude.
    pub const PRELUDE: [Scalar; 4] = [
        Scalar::Money,
        Scalar::Decimal,
        Scalar::Date,
        Scalar::DateTime,
    ];

    /// Whether a value of it is a number: what a `@range` is on.
    pub fn is_number(self) -> bool {
        matches!(self, Scalar::Int | Scalar::Money | Scalar::Decimal)
    }

    /// Whether one value has several texts: `1` and `1.00`, or one time in two zones.
    pub fn has_several_texts(self) -> bool {
        matches!(self, Scalar::Money | Scalar::Decimal | Scalar::DateTime)
    }

    /// The prelude type name.
    pub fn name(self) -> &'static str {
        match self {
            Scalar::Int => "Int",
            Scalar::String => "String",
            Scalar::Bool => "Bool",
            Scalar::Money => "Money",
            Scalar::Decimal => "Decimal",
            Scalar::Date => "Date",
            Scalar::DateTime => "DateTime",
        }
    }

    /// What a prelude scalar holds by default, for its doc comment.
    pub fn default_doc(self) -> &'static str {
        match self {
            Scalar::Money => "A monetary amount as decimal text, such as \"1200.50\".",
            Scalar::Decimal => "A decimal number as text, such as \"0.3\".",
            Scalar::Date => "A date in ISO 8601, such as \"2026-11-07\".",
            Scalar::DateTime => {
                "A date and time in ISO 8601 with offset, such as \"2026-11-07T09:00:00+09:00\"."
            }
            Scalar::Int | Scalar::String | Scalar::Bool => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldType {
    Scalar(Scalar),
    /// A generated enum, by its type name.
    Enum(String),
    /// A generated id type, by its type name.
    Id(String),
}

/// The type of a function input: a value, or the rows a `.has` / `.none` ranges over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputType {
    Value(FieldType),
    /// A list of rows of a record or row type, by its type name.
    Rows(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumValue {
    /// The value as the model and the wire spell it.
    pub wire: String,
    /// The value as an identifier: PascalCase.
    pub ident: String,
    pub label: Option<String>,
}

#[derive(Clone, Debug)]
pub struct EnumDecl {
    pub name: String,
    pub doc: Vec<String>,
    pub values: Vec<EnumValue>,
}

/// The id of an entity: of its one-column primary key, or of a key over several columns.
#[derive(Clone, Debug)]
pub struct IdDecl {
    pub name: String,
    pub entity: String,
    /// A shared primary key keeps its entity-specific name but aliases this id type.
    pub alias: Option<String>,
    /// What a one-column key holds; `String` for a key over several columns, whose id is
    /// `parts`.
    pub repr: Scalar,
    /// The column of a one-column key. A key of the entity to itself has the same id type, so
    /// the type alone does not tell which column this is.
    pub column: Option<String>,
    /// How a store numbers a new row; `None` where no number, nor the text of one, is a key.
    pub numbering: Option<Numbering>,
    /// The columns of a key over several columns, in key order, as the row type has them: the
    /// id is a struct of them. Empty for a one-column key, whose column has the id type.
    pub parts: Vec<Field>,
}

/// The rest of a UUID whose first eight digits are a number.
pub const UUID_AFTER_A_NUMBER: &str = "-0000-4000-8000-000000000000";

/// The ids a store gives new rows: `first`, or one more than the highest before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numbering {
    /// 1, or the first positive number of the key's `@range`.
    pub first: i64,
    /// The fewest characters of a text key, which zeros in front of the number fill: 1 or more.
    pub width: usize,
    /// What follows the number in a text key: the rest of a UUID.
    pub suffix: &'static str,
    /// What a database gives in place of the number.
    pub issue: Issue,
}

/// What a store on a database makes a new id of. A store in memory numbers the rows, in the
/// spelling of the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    /// The next number, or a random UUID as the text of a key with room for one.
    Number,
    /// A random UUID.
    Uuid,
    /// A ULID: the time in milliseconds, then 80 random bits.
    Ulid,
}

/// How a row names itself: its id type and the columns that hold the id.
#[derive(Clone, Debug)]
pub struct RowKey {
    /// The id type.
    pub ty: String,
    /// One column, whose type is `ty`; or the columns of the struct `ty`, in key order.
    pub parts: Vec<Field>,
}

impl RowKey {
    /// The one column that holds the id; `None` for a key over several columns.
    pub fn column(&self) -> Option<&Field> {
        match self.parts.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }

    /// Whether the column `wire` is part of the key.
    pub fn has(&self, wire: &str) -> bool {
        self.parts.iter().any(|f| f.wire == wire)
    }

    /// The id column, for the outputs that take one-column keys alone and refuse any other
    /// model first ([`DomainModel::composite_key`]).
    pub fn only(&self) -> &Field {
        self.column()
            .expect("an output that covers one-column keys alone refuses the others first")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// The column name, as the model and the wire spell it: the name in `<Entity>Row`.
    pub wire: String,
    /// The field's name in the domain types, snake_case: `wire`, except a column `kind` of a
    /// state type, which is `kind_` there, since `kind` is the discriminant
    /// (docs/design/algebraic-codegen.md, "Generated code style").
    pub name: String,
    /// The column name as an exported identifier: PascalCase.
    pub pascal: String,
    /// The type of its value, without the [`Self::wrapped`] wrapper.
    pub ty: FieldType,
    pub nullable: bool,
    pub doc: Vec<String>,
    /// The column's `@personal` or `@secret`.
    pub mark: Option<Sensitivity>,
    /// Whether the type that declares it holds the value of a marked column in the redacting
    /// wrapper [`SENSITIVE`]: a domain type does, a row or a DTO holds it as it is.
    pub wrapped: bool,
    /// The column's `@range`, or the length of its text.
    pub limit: Option<Limit>,
    /// The length, precision and scale the column declares.
    pub detail: TypeDetail,
    /// The expression of the column's `@derived`.
    pub derived: Option<Box<DerivedExpr>>,
}

impl Field {
    /// This field as a domain type declares it: wrapped where its column has a mark.
    pub fn domain(self) -> Self {
        Self {
            wrapped: self.mark.is_some(),
            ..self
        }
    }

    /// The enum type of a field an [`Expr::EnumEq`] reads, which is always of an enum type.
    pub fn enum_ty(&self) -> &str {
        match &self.ty {
            FieldType::Enum(name) => name,
            other => unreachable!("an enum comparison reads a field of type {other:?}"),
        }
    }

    /// The domain name in PascalCase: `pascal`, with the `_` of an escaped name (`Kind_`).
    pub fn domain_pascal(&self) -> String {
        if self.name == self.wire {
            self.pascal.clone()
        } else {
            format!("{}_", self.pascal)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKind {
    Entity,
    Dto,
}

#[derive(Clone, Debug)]
pub struct RecordDecl {
    pub name: String,
    /// The entity or DTO id.
    pub id: String,
    pub kind: RecordKind,
    pub doc: Vec<String>,
    pub fields: Vec<Field>,
    /// The fields of a DTO that hold others, after `fields`; an entity has none.
    pub lists: Vec<ListDecl>,
    /// The flat row type `<Entity>Row` of an entity with a marked column, which holds the
    /// values as they are: the shape a store or the wire holds. `None` when the record is its
    /// own row.
    pub row: Option<RowDecl>,
}

impl RecordDecl {
    /// The type a store holds the record as, and its fields.
    pub fn stored(&self) -> (&String, &Vec<Field>) {
        self.row
            .as_ref()
            .map_or((&self.name, &self.fields), |r| (&r.name, &r.fields))
    }
}

/// A field of a DTO that holds a list of another DTO.
#[derive(Clone, Debug)]
pub struct ListDecl {
    pub wire: String,
    pub pascal: String,
    /// The type name of the DTO it holds.
    pub of: String,
    pub nullable: bool,
    pub min: Option<u32>,
    pub max: Option<u32>,
    /// That DTO has a marked field, or holds one that has.
    pub redacts: bool,
    pub doc: Vec<String>,
}

impl ListDecl {
    /// Why a list is not as long as this one is; `(None, None)` takes every length.
    pub fn wrong_size(&self) -> String {
        let items = |n: u32| format!("{n} item{}", if n == 1 { "" } else { "s" });
        match (self.min, self.max) {
            (Some(min), Some(max)) if min == max => format!("not {}", items(min)),
            (Some(min), Some(max)) => format!("not {min} to {}", items(max)),
            (Some(1), None) => "an empty list".to_string(),
            (Some(min), None) => format!("fewer than {}", items(min)),
            (None, Some(max)) => format!("more than {}", items(max)),
            (None, None) => "not a list".to_string(),
        }
    }
}

/// The flat row type of a [`RecordDecl`].
#[derive(Clone, Debug)]
pub struct RowDecl {
    pub name: String,
    pub fields: Vec<Field>,
}

/// What the verification assumed and a type cannot enforce: the code that finishes the
/// output must keep it.
#[derive(Clone, Debug)]
pub struct Obligation {
    /// A name built from model identifiers only, so it does not move when the model gains an
    /// unrelated declaration: the invariant's name where `check` and `verify` check it
    /// (`Unique_Payment_Order`), else one of its own (`Ref_Product_category_id`).
    pub name: String,
    /// Whether `check` and `verify` check it, under `name`.
    pub checked: bool,
    pub text: String,
    pub site: Option<String>,
    /// What it is about, as data for a consumer that keeps it (a database mapper reading
    /// `codegen --format json`).
    pub subject: ObligationSubject,
}

/// The kind of an [`Obligation`] and the entity and columns it is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObligationSubject {
    /// `reference`, `unique`, `no-overlap`, `min-children`, `max-children`, `on-delete`, `on-update`,
    /// `check`, `derived`, `invariant`, `rule-checks`, `transaction`, `run-marks`,
    /// `complete-rows`, `fairness`, `timer`, or `not-met`.
    pub kind: &'static str,
    /// The entity whose rows it constrains, where it is one entity's.
    pub entity: Option<String>,
    /// Its columns of `entity`: the key columns of a reference, the columns a unique key
    /// spans, the column a check or a derivation is on.
    pub columns: Vec<String>,
    /// The entity a reference names: of `reference`, a `unique` through a key,
    /// `min-children`, `max-children`, `on-delete`, `on-update`.
    pub parent: Option<String>,
    /// The use cases a `fairness` or `timer` one asks the service to keep running.
    pub usecases: Vec<String>,
}

impl ObligationSubject {
    /// A subject of `kind` about no entity.
    pub fn of(kind: &'static str) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }
}

/// An entity with a lifecycle column: one variant per value of its tag column.
#[derive(Clone, Debug)]
pub struct SumDecl {
    /// The entity's type name: the union of the variants.
    pub name: String,
    pub entity: String,
    pub doc: Vec<String>,
    /// The tag column: a field whose type is the column's enum.
    pub tag: Field,
    pub variants: Vec<VariantDecl>,
    /// The flat row type `<Entity>Row`: every column as the data layer declares it, the
    /// shape a store or the wire holds.
    pub row: String,
    pub row_fields: Vec<Field>,
    /// The discriminant type `<Entity>Kind` (`<Entity>StateKind` when a column's enum has that
    /// name): one value per state, the domain's own, apart from the tag column.
    pub kind: String,
}

/// The error type of one use case, `<UseCase>Error`: the ways its functions, its dispatcher,
/// and a store's commit of its result fail.
#[derive(Clone, Debug)]
pub struct UseCaseErrorDecl {
    pub name: String,
    pub usecase: String,
    /// Whether a condition applied to it can reject a call.
    pub rejects: bool,
    /// Whether its arguments can break what the verified model keeps.
    pub invalid_argument: bool,
}

impl SumDecl {
    /// The columns every state holds alike, readable without telling the states apart.
    pub fn shared_fields(&self) -> Vec<&Field> {
        let Some((first, rest)) = self.variants.split_first() else {
            return Vec::new();
        };
        let same = |a: &Field, b: &Field| {
            (&a.wire, &a.ty, a.nullable, a.wrapped) == (&b.wire, &b.ty, b.nullable, b.wrapped)
        };
        (first.fields.iter())
            .filter(|f| rest.iter().all(|v| v.fields.iter().any(|g| same(f, g))))
            .collect()
    }
}

/// One state of a [`SumDecl`].
#[derive(Clone, Debug)]
pub struct VariantDecl {
    /// `<Entity><Value>`.
    pub name: String,
    /// The tag value of this state.
    pub value: EnumValue,
    pub doc: Vec<String>,
    /// Every column but the tag and the ones always null here. A nullable column a rule
    /// keeps present here is not nullable.
    pub fields: Vec<Field>,
    /// The nullable columns a rule keeps null in this state: no value to hold.
    pub always_null: Vec<Field>,
}

#[derive(Clone, Debug, Default)]
pub struct DomainModel {
    pub enums: Vec<EnumDecl>,
    pub ids: Vec<IdDecl>,
    pub records: Vec<RecordDecl>,
    pub sums: Vec<SumDecl>,
    pub events: Vec<EventDecl>,
    pub fns: Vec<FnDecl>,
    /// The dates of the clock's marks in the traces and the generated tests.
    pub calendar: Calendar,
    /// The columns creating functions fill and no line of the model gives a value.
    pub unstated: Vec<UnstatedColumn>,
    pub keys: Vec<KeyDecl>,
    pub skipped: Vec<Skipped>,
    pub validators: Vec<ValidatorDecl>,
    pub dispatchers: Vec<DispatchDecl>,
    /// One per use case with functions, in the order of their first function.
    pub errors: Vec<UseCaseErrorDecl>,
    /// The names a language's printer derives, by key (`crate::codegen::derived_names`):
    /// the name as derived, or with `_` appended when a model type had it.
    pub derived: std::collections::BTreeMap<String, String>,
    /// One per actor that performs a use case with a contract, in id order (#337).
    pub capabilities: Vec<CapabilityDecl>,
    pub marks: Vec<MarkDecl>,
    /// Rules the reachable states agree with and the model does not state.
    pub candidates: Vec<String>,
    pub obligations: Vec<Obligation>,
    /// Every use case of the model, in model order, with the actions the transition system
    /// runs it as: empty for a model `check` rejects.
    pub usecases: Vec<UseCaseDecl>,
    /// The conformance port: its contracts are printed whenever it is set, and the harness
    /// when [`PortDecl::harness`] says so.
    pub port: Option<PortDecl>,
    /// Why there is no port, and so no contract, when `check` passed and it could not be
    /// built.
    pub no_port: Option<String>,
}

/// A foreign key: rows of `child` name one of `parent` in `columns`.
#[derive(Clone, Debug)]
pub struct KeyDecl {
    pub child: String,
    pub parent: String,
    pub columns: Vec<String>,
    /// Deleting the parent deletes the child.
    pub cascade: bool,
}

/// A column that holds the same in every row, since no line of the model gives it a value.
#[derive(Clone, Debug)]
pub struct UnstatedColumn {
    pub entity: String,
    pub column: String,
    /// What it holds; null when none.
    pub value: Option<Lit>,
    /// The use cases that create the rows.
    pub usecases: std::collections::BTreeSet<String>,
}

// ── Transition functions ─────────────────────────────────────────────────────

/// One function per action and per combination of the source states of its rows: every
/// type in it is concrete, so the three languages print it alike.
#[derive(Clone, Debug)]
pub struct FnDecl {
    /// PascalCase; the printers derive `camelCase` and `snake_case` from it.
    pub name: String,
    /// The use case it runs, and its source site.
    pub usecase: String,
    /// The transition system's action it prints.
    pub action: String,
    pub doc: Vec<String>,
    pub rows: Vec<RowParam>,
    pub inputs: Vec<FnInput>,
    /// Checks of the caller's arguments: a failure is a programming error, not a business
    /// outcome, and the function throws or panics.
    pub checks: Vec<ArgCheck>,
    /// The rows written by two roles, which one row cannot take both of: `NotEnabled` where the
    /// two are one.
    pub distinct: Vec<Distinct>,
    /// The use case's condition guards: a failure returns `Rejected`.
    pub conditions: Vec<CondGuard>,
    /// The conditions a state of a row breaks: the same for every function of the action.
    pub state_conditions: Vec<StateCondition>,
    /// The numbers it calculates, each after those it reads: once the conditions hold, or where
    /// a condition reads one, before that condition ([`FnDecl::steps`]).
    pub locals: Vec<Local>,
    /// The dates it computes, each after those it reads: like a number, right before the first
    /// condition that reads it, or after the last.
    pub dates: Vec<DateLocal>,
    pub outputs: Vec<RowOut>,
    /// What it does to every matching row of a list (`updates(..).each(..)`).
    pub each: Option<EachDecl>,
    /// The event types the use case raises.
    pub raises: Vec<RaisedEvent>,
    /// For a use case an event triggers: the event it runs on.
    pub event_in: Option<EventIn>,
    /// The rows a quantifier binds, numbered after `rows`: row `rows.len() + k` of an
    /// `Expr` is `elems[k]`.
    pub elems: Vec<RowParam>,
    /// The arms chosen among several from one value: of the state tag, or of a second
    /// lifecycle column.
    pub chosen: Vec<Chosen>,
    /// The result record's type name.
    pub result: String,
    /// For a step of a use case split into transactions: `(step, steps)`.
    pub step: Option<(u8, u8)>,
    /// The run marks of earlier steps the step continues, one per row they bound.
    pub marks_in: Vec<MarkIn>,
    /// The run marks the step leaves on its rows for the next step.
    pub marks_out: Vec<MarkOut>,
}

/// What a function does to every row of a list that matches. The rows are [`FnDecl::elems`], and
/// a store holds each as its flat row, which the function returns where it changes one.
#[derive(Clone, Debug)]
pub struct EachDecl {
    pub rows: ChangedRows,
    /// Whether the row `rows.elem` is one the call changes.
    pub matches: Expr,
    /// What the matching rows come to, for a row of the function's own.
    pub totals: Vec<EachTotal>,
    /// The rows of other lists that the matching rows name and add to.
    pub named: Vec<NamedRows>,
}

impl EachDecl {
    /// Every list whose rows it changes.
    pub fn lists(&self) -> impl Iterator<Item = &ChangedRows> {
        std::iter::once(&self.rows).chain(self.named.iter().map(|n| &n.rows))
    }

    /// Every condition it asks of a row that the matching ones add to.
    pub fn conditions(&self) -> impl Iterator<Item = &CondGuard> {
        self.named.iter().flat_map(|n| &n.conditions)
    }
}

/// The rows of a list that a function changes.
#[derive(Clone, Debug)]
pub struct ChangedRows {
    /// The result's field, snake_case: the input's name.
    pub field: String,
    pub input: usize,
    /// The row of an [`Expr`] that stands for one of them.
    pub elem: usize,
    /// The columns it changes. The others stay as they are.
    pub writes: Vec<(Field, Assigned)>,
}

/// The sum of a number of each matching row: an [`Amount::Local`]. It ends at the largest number,
/// or the least, where the sum goes past it, so the test of the column refuses it.
#[derive(Clone, Debug)]
pub struct EachTotal {
    /// snake_case.
    pub name: String,
    pub amount: Field,
}

/// The rows that matching rows name by a key, each changed by what those that name it come to.
#[derive(Clone, Debug)]
pub struct NamedRows {
    pub rows: ChangedRows,
    /// Whether the matching row names the row `rows.elem`.
    pub key: Expr,
    pub totals: Vec<EachTotal>,
    /// What the use case asks of each of them.
    pub conditions: Vec<CondGuard>,
}

/// Whether more than one column of the rows `f` returns takes the amount in local `name`, so that
/// a language which moves a value has to copy it.
pub fn copies_local(f: &FnDecl, name: &str) -> bool {
    let whole = (f.locals.iter()).any(|l| l.name == name && l.ty == Scalar::Int);
    let takes = |a: &Assigned| matches!(a, Assigned::Local { name: n, .. } if n == name);
    let uses = f.outputs.iter().map(|o| match &o.kind {
        OutKind::Row { fields, .. } => fields.iter().filter(|(_, a)| takes(a)).count(),
        OutKind::Deleted { .. } => 0,
    });
    !whole && uses.sum::<usize>() > 1
}

/// What a function does between its argument checks and its result, in order.
#[derive(Clone, Copy, Debug)]
pub enum Step<'f> {
    Condition(&'f CondGuard),
    Local(&'f Local),
    Date(&'f DateLocal),
}

impl FnDecl {
    /// The conditions and the numbers it calculates: a number comes right before the first
    /// condition that reads it, and after the last where none does.
    pub fn steps(&self) -> Vec<Step<'_>> {
        let mut out = Vec::new();
        let mut done = vec![false; self.locals.len()];
        let mut dated = 0;
        for c in &self.conditions {
            let mut needed: Vec<bool> = (self.locals.iter())
                .map(|l| c.expr.reads_local(&l.name))
                .collect();
            // Each local reads only those before it.
            for k in (0..self.locals.len())
                .rev()
                .filter(|&k| needed[k])
                .collect::<Vec<_>>()
            {
                self.needs(k, &mut needed);
            }
            for (k, l) in self.locals.iter().enumerate() {
                if needed[k] && !std::mem::replace(&mut done[k], true) {
                    out.push(Step::Local(l));
                }
            }
            let read = (self.dates.iter()).rposition(|d| c.expr.reads_local(&d.name));
            if let Some(last) = read.filter(|last| *last >= dated) {
                out.extend(self.dates[dated..=last].iter().map(Step::Date));
                dated = last + 1;
            }
            out.push(Step::Condition(c));
        }
        let rest = self.locals.iter().zip(done).filter(|(_, done)| !done);
        out.extend(rest.map(|(l, _)| Step::Local(l)));
        out.extend(self.dates[dated..].iter().map(Step::Date));
        out
    }

    /// Marks in `needed` the locals that local `k` reads, through others too.
    fn needs(&self, k: usize, needed: &mut [bool]) {
        for side in [&self.locals[k].left, &self.locals[k].right] {
            let Operand::Local { name, .. } = side else {
                continue;
            };
            if let Some(j) = self.locals.iter().position(|l| l.name == *name) {
                needed[j] = true;
                self.needs(j, needed);
            }
        }
    }

    /// Every condition it checks, those of the rows of a list among them.
    pub fn all_conditions(&self) -> impl Iterator<Item = &CondGuard> {
        (self.conditions.iter()).chain(self.each.iter().flat_map(EachDecl::conditions))
    }

    pub(in crate::codegen) fn all_conditions_mut(
        &mut self,
    ) -> impl Iterator<Item = &mut CondGuard> {
        let named = self.each.iter_mut().flat_map(|e| &mut e.named);
        (self.conditions.iter_mut()).chain(named.flat_map(|n| &mut n.conditions))
    }

    /// The conditions that read its value input `i`, or a number or a date it calculates from it.
    pub fn conditions_on(&self, i: usize) -> impl Iterator<Item = &CondGuard> {
        let mut from: Vec<&str> = Vec::new();
        for l in &self.locals {
            let reads = |o: &Operand| {
                o.reads_input(i)
                    || matches!(o, Operand::Local { name, .. } if from.contains(&name.as_str()))
            };
            if reads(&l.left) || reads(&l.right) {
                from.push(&l.name);
            }
        }
        for d in &self.dates {
            let mut bases = d.lines.iter().filter_map(|l| l.base.as_ref());
            if bases.any(|o| {
                o.reads_input(i)
                    || matches!(o, Operand::Local { name, .. } if from.contains(&name.as_str()))
            }) {
                from.push(&d.name);
            }
        }
        (self.conditions.iter())
            .filter(move |c| c.expr.reads_input(i) || from.iter().any(|l| c.expr.reads_local(l)))
    }
}

/// The target a function takes among several arms from one value.
#[derive(Clone, Debug)]
pub struct Chosen {
    /// The function row the arms move.
    pub row: usize,
    /// The second lifecycle column the arms move; `None` for the state tag.
    pub column: Option<String>,
    /// The enum type of the tag or the column.
    pub enum_ty: String,
    pub value: EnumValue,
}

impl FnDecl {
    /// The input that is the current time, which its conditions compare with and its dates count
    /// from.
    pub fn clock(&self) -> Option<usize> {
        self.inputs.iter().position(|i| i.clock)
    }

    /// The dispatcher's argument that takes the choice `c`: `<row>_to` for the state tag,
    /// `<row>_<column>_to` for a second lifecycle column.
    pub fn choice_name(&self, c: &Chosen) -> String {
        match &c.column {
            None => format!("{}_to", self.rows[c.row].name),
            Some(column) => format!("{}_{column}_to", self.rows[c.row].name),
        }
    }

    /// Row `r` of an `Expr`: an argument row, or a quantifier's element after them.
    pub fn row(&self, r: usize) -> &RowParam {
        self.rows
            .get(r)
            .unwrap_or_else(|| &self.elems[r - self.rows.len()])
    }

    /// What the row `o` writes must still be when the write commits: the state the function
    /// read it in, present, or absent for a row it creates.
    pub fn expected(&self, o: &RowOut) -> Expected {
        if let Some(row) = self.rows.iter().find(|r| r.param == Some(o.param)) {
            return match &row.state {
                Some((column, value)) => Expected::In {
                    column: column.clone(),
                    value: value.clone(),
                },
                None => Expected::Present,
            };
        }
        if self.marks_in.iter().any(|m| m.param == o.param) {
            return Expected::Present;
        }
        Expected::Absent
    }

    /// The run marks the step takes and does not advance, so the run ends on their rows: each
    /// is returned in the result field `ended_<mark>`, for the commit to delete
    /// (docs/design/algebraic-codegen.md, "Committing a result").
    pub fn marks_ended(&self) -> Vec<(&MarkIn, String)> {
        self.marks_in
            .iter()
            .filter(|m| !self.marks_out.iter().any(|o| o.param == m.param))
            .map(|m| (m, format!("ended_{}", m.name)))
            .collect()
    }
}

/// The source a written row must still have when the write commits, so a store can write it
/// conditionally (`UPDATE .. WHERE id = ? AND status = ?`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expected {
    /// A row the function creates: no row with its id exists.
    Absent,
    /// A row of a record type: it exists.
    Present,
    /// A row of a state type: its tag column holds the value the function read.
    In { column: String, value: String },
}

/// A run mark: the id of a row step `step` of a split use case wrote, which the next step
/// takes (docs/design/algebraic-codegen.md, "Use cases split into transactions").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkDecl {
    /// `<UseCase><Entity>Mark<step>`.
    pub name: String,
    pub usecase: String,
    pub entity: String,
    pub step: u8,
    /// The entity's id type.
    pub id_ty: String,
}

#[derive(Clone, Debug)]
pub struct MarkIn {
    /// snake_case.
    pub name: String,
    pub ty: String,
    /// The action param (an `Earlier` row) it stands for.
    pub param: usize,
}

#[derive(Clone, Debug)]
pub struct MarkOut {
    /// The result field, snake_case.
    pub name: String,
    pub ty: String,
    pub param: usize,
    /// The step it leaves the row at.
    pub step: u8,
    /// The step the row's mark must be at: that of a row an earlier step wrote. A row this
    /// step writes first has no mark, whatever the step's number.
    pub from: Option<u8>,
    pub source: MarkSource,
}

/// Where a mark's id comes from.
#[derive(Clone, Debug)]
pub enum MarkSource {
    /// The id field of a row argument.
    Row { row: usize, field: Field },
    /// The id input of a created row.
    Input(usize),
    /// The id of a mark argument, advanced to this step.
    Mark(usize),
    /// A column of a created row's key over several that the use case sets itself.
    Lit { lit: Lit, ty: FieldType },
    /// An id of a key over several columns: its type, and where each column comes from.
    Key {
        ty: String,
        parts: Vec<(Field, MarkSource)>,
    },
}

/// A row the function reads: a row it writes, or a parent it links a child to.
#[derive(Clone, Debug)]
pub struct RowParam {
    /// snake_case.
    pub name: String,
    /// The action param this row binds; none for a row a quantifier or a validator binds.
    pub param: Option<usize>,
    /// For a state type: the tag column and the source state.
    pub state: Option<(String, String)>,
    pub entity: String,
    /// The record or state type.
    pub ty: String,
    /// The type's fields, as it declares them.
    pub fields: Vec<Field>,
    /// The type's columns that are null in this state (absent from the Rust and Go struct).
    pub always_null: Vec<String>,
    /// Whether `ty` is the entity's state type and the row may be in any of its states:
    /// `fields` are the ones every state holds, read through their accessors.
    pub any_state: bool,
    /// For a row the use case writes by its role (`updates(UC, E).role(role)`): where its id is,
    /// unless the call itself sets the key that names it. No caller gives an id another row holds.
    pub named_by: Option<NamedBy>,
}

/// The column of another row of the function that holds a row's id.
#[derive(Clone, Debug)]
pub struct NamedBy {
    pub row: usize,
    pub field: Field,
}

#[derive(Clone, Debug)]
pub struct FnInput {
    /// snake_case.
    pub name: String,
    pub ty: InputType,
    pub nullable: bool,
    /// Whether it takes the value of a marked column, in the redacting wrapper
    /// ([`Field::wrapped`]).
    pub wrapped: bool,
    pub doc: String,
    /// The marks of the model's clock a Date or DateTime stands for in the traces: those the
    /// use case writes, or every mark for the current time. Empty for any other input.
    pub marks: Vec<i64>,
    /// Whether it is the current time ([`FnDecl::clock`]).
    pub clock: bool,
    /// The version of this row that the caller last saw, which a condition compares with the
    /// one the row holds.
    pub seen: Option<usize>,
    /// What every column the function writes it to takes.
    pub limit: Option<Limit>,
    /// The values the use case's `chooses(UC, E.column, value)` lines offer: a condition refuses
    /// any other. Empty where the caller may pass each value of the type.
    pub listed: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum ArgCheck {
    /// The child row's key names the parent row.
    Link {
        child: usize,
        child_field: Field,
        parent: usize,
        parent_field: Field,
        message: String,
    },
    /// The row is the one the event argument was raised on.
    EventRow {
        row: usize,
        /// The columns that hold the id: the row's own key, or its key to the event's row.
        key: RowKey,
        event_field: String,
        message: String,
    },
    /// The row is the one the run mark argument `mark` names: a later step of a split use
    /// case that reads an earlier step's row takes it beside its mark.
    MarkRow {
        row: usize,
        key: RowKey,
        mark: usize,
        message: String,
    },
    /// The verified model keeps this column null here; a value means the rows broke a rule.
    MustBeNull {
        row: usize,
        field: Field,
        message: String,
    },
}

/// Two rows of one entity that the function does not run on when they are the same.
#[derive(Clone, Debug)]
pub struct Distinct {
    pub rows: (usize, usize),
    pub key: RowKey,
}

#[derive(Clone, Debug)]
pub struct CondGuard {
    /// The condition's id.
    pub id: String,
    pub label: String,
    pub expr: Expr,
    pub site: Option<String>,
}

/// A condition of the use case that the state of one row can break by itself. No function takes
/// rows in such a state, so the dispatcher names the condition beside its `NotEnabled`.
#[derive(Clone, Debug)]
pub struct StateCondition {
    pub id: String,
    pub label: String,
    pub site: Option<String>,
    /// The states it fails in, whatever else holds: `(row, state)`, the row as the function
    /// numbers it and the state's declared value.
    pub fails: Vec<(usize, String)>,
}

/// A condition body read on the function's rows. Atoms whose value the source state fixes
/// are folded to `True` or `False` when built.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    True,
    False,
    Not(Box<Expr>),
    And(Vec<Expr>),
    Or(Vec<Expr>),
    /// A nullable field of a row is null.
    IsNull {
        row: usize,
        field: Field,
    },
    /// A field of an enum type holds `value`.
    EnumEq {
        row: usize,
        field: Field,
        value: EnumValue,
    },
    BoolEq {
        row: usize,
        field: Field,
        value: bool,
    },
    /// A nullable field that is null is `!=` every number and holds no other comparison.
    IntCmp {
        row: usize,
        field: Field,
        op: CmpOp,
        value: i64,
    },
    /// An addition's sum stays at or below the column's ceiling: `field <= CEILING - k`, the
    /// ceiling a named constant of the module ([`Ceiling`]).
    Ceiling {
        row: usize,
        field: Field,
        k: i64,
        ceiling: Ceiling,
    },
    /// The amount a step takes from the base, or with a `ceiling` adds to it, leaves the column
    /// written in its range: `amount <= base`, or `amount <= CEILING - base`.
    Amount {
        base: Amount,
        /// Whether the base may be below 0, as a column whose `@range` holds such numbers.
        base_signed: bool,
        amount: Amount,
        /// Whether the amount may be.
        signed: bool,
        ceiling: Option<Ceiling>,
    },
    /// A value the function writes is one its column takes (`@range`, or the length of its
    /// text). A null one passes.
    Takes {
        value: Operand,
        /// What the value is, or what the id holds.
        ty: Scalar,
        /// Whether the value is an id.
        id: bool,
        column: ColumnLimit,
    },
    /// The base plus `add` is in the `@range` of the column written.
    SumTaken {
        base: Amount,
        add: Addend,
        column: ColumnLimit,
    },
    /// A nullable input is null: a condition on a value the caller chooses.
    InputIsNull {
        input: usize,
    },
    /// A nullable [`Local`] is null.
    LocalIsNull {
        name: String,
    },
    /// An enum input holds a value; a null input holds none (#359).
    InputEnumEq {
        input: usize,
        nullable: bool,
        enum_ty: String,
        value: EnumValue,
    },
    /// A Bool input holds a value; a null input holds none (#359).
    InputBoolEq {
        input: usize,
        nullable: bool,
        value: bool,
    },
    /// A number (Int, Money or Decimal) the caller gives or the function calculates is from 0 to
    /// the ceiling of the column it is written to: what the model was checked with. A null one
    /// passes: the column takes it.
    ValueCeiling {
        value: Operand,
        ceiling: Ceiling,
    },
    /// A Date or DateTime against the current time, the input `now`: `left op now`. A null
    /// one is `!=` every time and holds no other comparison.
    TimeCmp {
        left: TimeOperand,
        op: CmpOp,
        now: usize,
    },
    /// Two values the model gives no name to, of one scalar type, by the value and not by its
    /// text: a column against a column, or an input against either. A null one is `!=` every
    /// value, null included, and holds no other comparison.
    Compare {
        left: Operand,
        op: CmpOp,
        right: Operand,
    },
    /// The child row's key names the parent row.
    KeyEq {
        child: usize,
        child_field: Field,
        parent: usize,
        parent_field: Field,
    },
    /// Some row of the input list `input`, bound as row `elem`, makes `body` hold.
    Exists {
        input: usize,
        elem: usize,
        body: Box<Expr>,
    },
    /// Every row of the input list `input`, bound as row `elem`, makes `body` hold.
    Forall {
        input: usize,
        elem: usize,
        body: Box<Expr>,
    },
    /// The rows of the input list `input`, bound as row `elem`, that make `body` hold,
    /// counted: `count op n`.
    Count {
        input: usize,
        elem: usize,
        body: Box<Expr>,
        op: CmpOp,
        n: u8,
    },
    /// Rows added up, or counted beside a column: the true sum, whatever its size.
    Total(Box<Total>),
}

/// `left op right`, where `left` is a [`Tally`].
#[derive(Clone, Debug, PartialEq)]
pub struct Total {
    pub left: Tally,
    pub op: CmpOp,
    pub right: Against,
}

/// What the rows of the input list `input` that make `of` hold, each bound as row `elem`, come to.
#[derive(Clone, Debug, PartialEq)]
pub struct Tally {
    pub input: usize,
    pub elem: usize,
    pub of: Expr,
    /// The number column added up, which is never null; `None` counts the rows.
    pub amount: Option<Field>,
}

/// What a [`Tally`] is compared with.
#[derive(Clone, Debug, PartialEq)]
pub enum Against {
    Rows(Box<Tally>),
    /// A number, never null.
    Value(Operand),
}

impl Total {
    pub fn tallies(&self) -> impl Iterator<Item = &Tally> {
        let right = match &self.right {
            Against::Rows(t) => Some(&**t),
            Against::Value(_) => None,
        };
        [&self.left].into_iter().chain(right)
    }

    pub fn tallies_mut(&mut self) -> impl Iterator<Item = &mut Tally> {
        let right = match &mut self.right {
            Against::Rows(t) => Some(&mut **t),
            Against::Value(_) => None,
        };
        [&mut self.left].into_iter().chain(right)
    }

    /// The number it is compared with, when that is no tally.
    pub fn value(&self) -> Option<&Operand> {
        match &self.right {
            Against::Rows(_) => None,
            Against::Value(v) => Some(v),
        }
    }

    /// Whether a number in it is a `Money` or a `Decimal`, which the code holds as text.
    pub fn is_decimal(&self) -> bool {
        let decimal = |ty: Option<Scalar>| matches!(ty, Some(Scalar::Money | Scalar::Decimal));
        let of = |t: &Tally| match t.amount.as_ref().map(|f| &f.ty) {
            Some(FieldType::Scalar(ty)) => decimal(Some(*ty)),
            _ => false,
        };
        self.tallies().any(of) || self.value().is_some_and(|v| decimal(v.scalar()))
    }

    /// Whether an `Int` in it is added to amounts the code holds as text.
    pub fn writes_ints(&self) -> bool {
        let int = |t: &Tally| {
            let ty = t.amount.as_ref().map(|f| &f.ty);
            ty == Some(&FieldType::Scalar(Scalar::Int))
        };
        let value =
            |v: &Operand| !matches!(v, Operand::Number { .. }) && v.scalar() == Some(Scalar::Int);
        self.is_decimal() && (self.tallies().any(int) || self.value().is_some_and(value))
    }

    /// Whether it only counts.
    pub fn is_count(&self) -> bool {
        self.tallies().all(|t| t.amount.is_none())
    }
}

/// A side of [`Expr::Compare`].
#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    Field {
        row: usize,
        field: Field,
    },
    /// A value the caller chooses.
    Input {
        input: usize,
        nullable: bool,
        ty: Scalar,
    },
    /// One value of an enum the caller chooses.
    Choice {
        input: usize,
        nullable: bool,
    },
    /// A number of the model, written as the type of the other side.
    Number {
        n: i64,
        ty: Scalar,
    },
    /// A [`Local`] of the function.
    Local {
        name: String,
        nullable: bool,
        ty: Scalar,
    },
    /// The sum the function writes to an Int column ([`Assigned::SumOf`]).
    Sum {
        base: Box<Amount>,
        amount: Box<Amount>,
        minus: bool,
    },
}

impl Operand {
    pub fn nullable(&self) -> bool {
        match self {
            Operand::Field { field, .. } => field.nullable,
            Operand::Input { nullable, .. }
            | Operand::Choice { nullable, .. }
            | Operand::Local { nullable, .. } => *nullable,
            Operand::Number { .. } | Operand::Sum { .. } => false,
        }
    }

    /// The type of its value; `None` for a key and for a value of an enum.
    pub fn scalar(&self) -> Option<Scalar> {
        match self {
            Operand::Field { field, .. } => match field.ty {
                FieldType::Scalar(s) => Some(s),
                FieldType::Id(_) | FieldType::Enum(_) => None,
            },
            Operand::Choice { .. } => None,
            Operand::Input { ty, .. } | Operand::Number { ty, .. } | Operand::Local { ty, .. } => {
                Some(*ty)
            }
            Operand::Sum { .. } => Some(Scalar::Int),
        }
    }

    /// The type its value is compared as: a key's too, but for a key over several columns.
    pub fn compared(&self, domain: &DomainModel) -> Option<Scalar> {
        match self {
            Operand::Field { field, .. } => domain.scalar(&field.ty),
            Operand::Choice { .. } => None,
            Operand::Input { ty, .. } | Operand::Number { ty, .. } | Operand::Local { ty, .. } => {
                Some(*ty)
            }
            Operand::Sum { .. } => Some(Scalar::Int),
        }
    }

    /// Whether it holds a value of an enum.
    pub fn is_enum(&self) -> bool {
        match self {
            Operand::Field { field, .. } => matches!(field.ty, FieldType::Enum(_)),
            Operand::Choice { .. } => true,
            _ => false,
        }
    }

    pub(in crate::codegen) fn reads_row(&self, r: usize) -> bool {
        match self {
            Operand::Field { row, .. } => *row == r,
            Operand::Sum { base, amount, .. } => base.reads_row(r) || amount.reads_row(r),
            _ => false,
        }
    }

    pub(in crate::codegen) fn reads_local(&self, name: &str) -> bool {
        match self {
            Operand::Local { name: n, .. } => n == name,
            Operand::Sum { base, amount, .. } => base.reads_local(name) || amount.reads_local(name),
            _ => false,
        }
    }

    pub(in crate::codegen) fn reads_input(&self, i: usize) -> bool {
        match self {
            Operand::Input { input, .. } | Operand::Choice { input, .. } => *input == i,
            Operand::Sum { base, amount, .. } => {
                [base, amount].iter().any(|a| ***a == Amount::Input(i))
            }
            _ => false,
        }
    }
}

/// The number a [`Local`] holds: what the function writes to `column` of the result's `row`, as a
/// number of type `cast` where it is compared with one.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalOf {
    pub row: String,
    pub column: String,
    pub cast: Option<Scalar>,
}

/// A number the function calculates before it builds its result: a `@derived` column's value, or a
/// sum another `@derived` column reads. It is null where an operand is.
#[derive(Clone, Debug, PartialEq)]
pub struct Local {
    /// snake_case.
    pub name: String,
    pub of: LocalOf,
    pub left: Operand,
    pub op: ArithOp,
    pub right: Operand,
    /// `Int`, `Money` or `Decimal`.
    pub ty: Scalar,
    /// The digits the column holds, and those after the point, which the number is rounded to.
    pub precision: Option<u32>,
    pub scale: Option<u32>,
    /// What the caller is told where the number does not fit.
    pub message: String,
}

impl Local {
    pub fn nullable(&self) -> bool {
        self.left.nullable() || self.right.nullable()
    }

    /// Whether every number in it is an `Int`, so that no digit is after a point.
    pub fn is_whole(&self) -> bool {
        (self.left.scalar(), self.right.scalar(), self.ty)
            == (Some(Scalar::Int), Some(Scalar::Int), Scalar::Int)
    }

    pub fn operand(&self) -> Operand {
        Operand::Local {
            name: self.name.clone(),
            nullable: self.nullable(),
            ty: self.ty,
        }
    }

    pub(in crate::codegen) fn reads_row(&self, r: usize) -> bool {
        self.left.reads_row(r) || self.right.reads_row(r)
    }
}

/// A date the function computes before it builds its result: `sets(UC, E.due == now + days(14))`.
#[derive(Clone, Debug, PartialEq)]
pub struct DateLocal {
    /// snake_case.
    pub name: String,
    /// `Date` or `DateTime`.
    pub ty: Scalar,
    pub nullable: bool,
    /// The first one whose condition holds gives the date. The last has none: a condition of the
    /// function refuses a call that none takes.
    pub lines: Vec<DateLine>,
    /// What the caller is told where the date leaves the years 1 to 9999.
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DateLine {
    pub when: Option<Expr>,
    /// The date it moves; `None` for null.
    pub base: Option<Operand>,
    /// What it adds, in minutes: whole days for a `Date`, below 0 for one it takes away.
    pub minutes: i64,
    /// The same in marks of the model's clock.
    pub marks: i64,
}

impl DateLocal {
    /// Whether a line moves its date by some time, which can leave the years a date holds.
    pub fn moves(&self) -> bool {
        self.lines
            .iter()
            .any(|l| l.base.is_some() && l.minutes != 0)
    }

    pub fn operand(&self) -> Operand {
        Operand::Local {
            name: self.name.clone(),
            nullable: self.nullable,
            ty: self.ty,
        }
    }

    pub(in crate::codegen) fn reads_row(&self, r: usize) -> bool {
        (self.lines.iter()).any(|l| {
            l.base.as_ref().is_some_and(|o| o.reads_row(r))
                || l.when.as_ref().is_some_and(|e| e.reads_row(r))
        })
    }
}

/// The minutes after the start of 2026 that a mark of the model's clock stands for in the traces
/// and the generated tests: in the order of the marks, and as far apart as the lengths of time
/// the model writes, as far as the marks keep them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Calendar {
    /// The minutes of one mark past `lengths`.
    mark: i64,
    /// The minutes of mark 1, 2 and so on, where the marks keep only the order of the lengths.
    lengths: Vec<i64>,
}

impl Default for Calendar {
    fn default() -> Self {
        Calendar {
            mark: Self::DAY,
            lengths: Vec::new(),
        }
    }
}

impl Calendar {
    const DAY: i64 = 24 * 60;

    /// `whole_days` where a `Date` is on the clock, which holds no time of day.
    pub fn of(clock: Option<&ClockMarks>, whole_days: bool) -> Self {
        let Some(clock) = clock else {
            return Self::default();
        };
        let calendar = match clock.exact() {
            Some(mark) => Calendar {
                mark,
                lengths: Vec::new(),
            },
            None => Calendar {
                mark: Self::DAY,
                lengths: clock.table().map(|(minutes, _)| minutes).collect(),
            },
        };
        let days = (calendar.lengths.iter())
            .chain([&calendar.mark])
            .all(|m| m % Self::DAY == 0);
        if whole_days && !days {
            return Self::default();
        }
        calendar
    }

    /// How much of the text of a time the generated tests compare for its order: the day, which a
    /// `Date` and a `DateTime` both begin with, or the whole of it where a mark is less than one.
    pub fn day_width(&self) -> usize {
        let days = (self.lengths.iter())
            .chain([&self.mark])
            .all(|m| m % Self::DAY == 0);
        if days {
            10
        } else {
            20
        }
    }

    /// The minutes of mark `n`: below 0 for a date before the first mark, which only a `@derived`
    /// column holds.
    pub fn minutes(&self, n: i64) -> i64 {
        if n < 0 {
            return -self.minutes(-n);
        }
        let known = i64::try_from(self.lengths.len()).unwrap_or(i64::MAX);
        match usize::try_from(n - 1) {
            Ok(at) if at < self.lengths.len() => self.lengths[at],
            Ok(_) => self.lengths.last().unwrap_or(&0) + (n - known) * self.mark,
            Err(_) => 0,
        }
    }
}

/// What [`Expr::TimeCmp`] compares with the current time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimeOperand {
    Field {
        row: usize,
        field: Field,
    },
    /// A date the caller chooses.
    Input {
        input: usize,
        nullable: bool,
        ty: Scalar,
    },
    /// A date the function computes.
    Local {
        name: String,
        nullable: bool,
        ty: Scalar,
    },
}

impl TimeOperand {
    /// Whether it is a DateTime, whose text does not sort by time.
    pub fn is_date_time(&self) -> bool {
        match self {
            TimeOperand::Field { field, .. } => field.ty == FieldType::Scalar(Scalar::DateTime),
            TimeOperand::Input { ty, .. } | TimeOperand::Local { ty, .. } => {
                *ty == Scalar::DateTime
            }
        }
    }
}

impl Expr {
    /// The ceiling the condition reads.
    pub fn ceiling(&self) -> Option<&Ceiling> {
        match self {
            Expr::Ceiling { ceiling, .. }
            | Expr::ValueCeiling { ceiling, .. }
            | Expr::Amount {
                ceiling: Some(ceiling),
                ..
            } => Some(ceiling),
            _ => None,
        }
    }

    /// Each limit of a column the condition holds a value in.
    pub(in crate::codegen) fn column_limits(&self) -> Vec<&ColumnLimit> {
        match self {
            Expr::Takes { column, .. } | Expr::SumTaken { column, .. } => vec![column],
            Expr::And(items) => items.iter().flat_map(Expr::column_limits).collect(),
            _ => Vec::new(),
        }
    }

    /// [`Self::column_limits`], to lower.
    pub(in crate::codegen) fn column_limits_mut(&mut self) -> Vec<&mut ColumnLimit> {
        match self {
            Expr::Takes { column, .. } | Expr::SumTaken { column, .. } => vec![column],
            Expr::And(items) => (items.iter_mut())
                .flat_map(Expr::column_limits_mut)
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Each comparison with the current time in it.
    pub fn time_cmps(&self) -> Vec<(&TimeOperand, usize)> {
        match self {
            Expr::TimeCmp { left, now, .. } => vec![(left, *now)],
            Expr::Not(x) => x.time_cmps(),
            Expr::And(xs) | Expr::Or(xs) => xs.iter().flat_map(Expr::time_cmps).collect(),
            Expr::Exists { body, .. } | Expr::Forall { body, .. } | Expr::Count { body, .. } => {
                body.time_cmps()
            }
            Expr::Total(t) => t.tallies().flat_map(|t| t.of.time_cmps()).collect(),
            _ => Vec::new(),
        }
    }

    /// Each total in it.
    pub fn totals(&self) -> Vec<&Total> {
        match self {
            Expr::Not(x) => x.totals(),
            Expr::And(xs) | Expr::Or(xs) => xs.iter().flat_map(Expr::totals).collect(),
            Expr::Exists { body, .. } | Expr::Forall { body, .. } | Expr::Count { body, .. } => {
                body.totals()
            }
            Expr::Total(t) => vec![t],
            _ => Vec::new(),
        }
    }

    /// Whether it reads the row `r`.
    pub fn reads_row(&self, r: usize) -> bool {
        match self {
            Expr::Not(x) => x.reads_row(r),
            Expr::And(xs) | Expr::Or(xs) => xs.iter().any(|x| x.reads_row(r)),
            Expr::Exists { body, .. } | Expr::Forall { body, .. } | Expr::Count { body, .. } => {
                body.reads_row(r)
            }
            Expr::Total(t) => {
                t.tallies()
                    .any(|t| t.of.reads_row(r) || (t.amount.is_some() && t.elem == r))
                    || t.value().is_some_and(|v| v.reads_row(r))
            }
            Expr::IsNull { row, .. }
            | Expr::EnumEq { row, .. }
            | Expr::BoolEq { row, .. }
            | Expr::IntCmp { row, .. }
            | Expr::Ceiling { row, .. }
            | Expr::Takes {
                value: Operand::Field { row, .. },
                ..
            }
            | Expr::TimeCmp {
                left: TimeOperand::Field { row, .. },
                ..
            } => *row == r,
            Expr::Compare { left, right, .. } => left.reads_row(r) || right.reads_row(r),
            Expr::ValueCeiling { value, .. } => value.reads_row(r),
            Expr::Amount { base, amount, .. } => base.reads_row(r) || amount.reads_row(r),
            Expr::SumTaken { base, add, .. } => {
                base.reads_row(r)
                    || matches!(add, Addend::Amount { amount, .. } if amount.reads_row(r))
            }
            Expr::KeyEq { child, parent, .. } => *child == r || *parent == r,
            Expr::True
            | Expr::False
            | Expr::InputIsNull { .. }
            | Expr::LocalIsNull { .. }
            | Expr::InputEnumEq { .. }
            | Expr::InputBoolEq { .. }
            | Expr::Takes { .. }
            | Expr::TimeCmp {
                left: TimeOperand::Input { .. } | TimeOperand::Local { .. },
                ..
            } => false,
        }
    }

    /// Whether it reads the value input `i` itself, and not through a [`Local`].
    fn reads_input(&self, i: usize) -> bool {
        match self {
            Expr::Not(x) => x.reads_input(i),
            Expr::And(xs) | Expr::Or(xs) => xs.iter().any(|x| x.reads_input(i)),
            Expr::Exists { body, .. } | Expr::Forall { body, .. } | Expr::Count { body, .. } => {
                body.reads_input(i)
            }
            Expr::Total(t) => {
                t.tallies().any(|t| t.of.reads_input(i))
                    || t.value().is_some_and(|v| v.reads_input(i))
            }
            Expr::InputIsNull { input }
            | Expr::InputEnumEq { input, .. }
            | Expr::InputBoolEq { input, .. }
            | Expr::TimeCmp {
                left: TimeOperand::Input { input, .. },
                ..
            } => *input == i,
            Expr::Compare { left, right, .. } => left.reads_input(i) || right.reads_input(i),
            Expr::Takes { value, .. } | Expr::ValueCeiling { value, .. } => value.reads_input(i),
            Expr::Amount { base, amount, .. } => base.reads_input(i) || amount.reads_input(i),
            Expr::SumTaken { base, add, .. } => {
                base.reads_input(i)
                    || matches!(add, Addend::Amount { amount, .. } if amount.reads_input(i))
            }
            Expr::True
            | Expr::False
            | Expr::IsNull { .. }
            | Expr::EnumEq { .. }
            | Expr::BoolEq { .. }
            | Expr::IntCmp { .. }
            | Expr::Ceiling { .. }
            | Expr::LocalIsNull { .. }
            | Expr::TimeCmp { .. }
            | Expr::KeyEq { .. } => false,
        }
    }

    /// Whether it reads a sum the function writes.
    pub(in crate::codegen) fn reads_sum(&self) -> bool {
        match self {
            Expr::Not(x) => x.reads_sum(),
            Expr::And(xs) | Expr::Or(xs) => xs.iter().any(Expr::reads_sum),
            Expr::Exists { body, .. } | Expr::Forall { body, .. } | Expr::Count { body, .. } => {
                body.reads_sum()
            }
            Expr::Total(t) => t.tallies().any(|t| t.of.reads_sum()),
            Expr::Compare { left, right, .. } => {
                let sum = |o: &Operand| matches!(o, Operand::Sum { .. });
                sum(left) || sum(right)
            }
            _ => false,
        }
    }

    /// Whether it reads the [`Local`] `name`.
    pub(in crate::codegen) fn reads_local(&self, name: &str) -> bool {
        match self {
            Expr::Not(x) => x.reads_local(name),
            Expr::And(xs) | Expr::Or(xs) => xs.iter().any(|x| x.reads_local(name)),
            Expr::Exists { body, .. } | Expr::Forall { body, .. } | Expr::Count { body, .. } => {
                body.reads_local(name)
            }
            Expr::Total(t) => {
                t.tallies().any(|t| t.of.reads_local(name))
                    || t.value().is_some_and(|v| v.reads_local(name))
            }
            Expr::LocalIsNull { name: n }
            | Expr::TimeCmp {
                left: TimeOperand::Local { name: n, .. },
                ..
            } => n == name,
            Expr::Compare { left, right, .. } => left.reads_local(name) || right.reads_local(name),
            Expr::Takes { value, .. } | Expr::ValueCeiling { value, .. } => value.reads_local(name),
            Expr::Amount { base, amount, .. } => base.reads_local(name) || amount.reads_local(name),
            Expr::SumTaken { base, add, .. } => {
                base.reads_local(name)
                    || matches!(add, Addend::Amount { amount, .. } if amount.reads_local(name))
            }
            _ => false,
        }
    }

    /// Whether `test` says that an operand of the comparison `self` is not null, where `self`
    /// already holds for no null: every one but `!=`.
    fn compares_present(&self, test: &Expr) -> bool {
        let Expr::Compare { left, op, right } = self else {
            return false;
        };
        let Expr::Not(null) = test else {
            return false;
        };
        let reads = |o: &Operand| match (&**null, o) {
            (Expr::IsNull { row, field }, Operand::Field { row: r, field: f }) => {
                row == r && field == f
            }
            (
                Expr::InputIsNull { input },
                Operand::Input { input: i, .. } | Operand::Choice { input: i, .. },
            ) => input == i,
            (Expr::LocalIsNull { name }, Operand::Local { name: n, .. }) => name == n,
            _ => false,
        };
        *op != CmpOp::Ne && (reads(left) || reads(right))
    }

    /// Folds the constant parts of an expression.
    pub(in crate::codegen) fn simplify(self) -> Expr {
        match self {
            Expr::Exists { input, elem, body } => match body.simplify() {
                Expr::False => Expr::False,
                body => Expr::Exists {
                    input,
                    elem,
                    body: Box::new(body),
                },
            },
            Expr::Forall { input, elem, body } => match body.simplify() {
                Expr::True => Expr::True,
                body => Expr::Forall {
                    input,
                    elem,
                    body: Box::new(body),
                },
            },
            Expr::Count {
                input,
                elem,
                body,
                op,
                n,
            } => Expr::Count {
                input,
                elem,
                body: Box::new(body.simplify()),
                op,
                n,
            },
            Expr::Total(mut t) => {
                for tally in t.tallies_mut() {
                    tally.of = std::mem::replace(&mut tally.of, Expr::True).simplify();
                }
                Expr::Total(t)
            }
            Expr::Not(inner) => match inner.simplify() {
                Expr::True => Expr::False,
                Expr::False => Expr::True,
                Expr::Not(x) => *x,
                other => Expr::Not(Box::new(other)),
            },
            Expr::And(items) => {
                let mut kept = Vec::new();
                for item in items.into_iter().map(Expr::simplify) {
                    match item {
                        Expr::True => {}
                        Expr::False => return Expr::False,
                        other => kept.push(other),
                    }
                }
                // A comparison tests its own operands for null.
                let tested = |x: &Expr| kept.iter().any(|e| e.compares_present(x));
                let redundant: Vec<bool> = kept.iter().map(tested).collect();
                let mut redundant = redundant.into_iter();
                kept.retain(|_| !redundant.next().expect("one per item"));
                match kept.len() {
                    0 => Expr::True,
                    1 => kept.pop().expect("one item"),
                    _ => Expr::And(kept),
                }
            }
            Expr::Or(items) => {
                let mut kept = Vec::new();
                for item in items.into_iter().map(Expr::simplify) {
                    match item {
                        Expr::False => {}
                        Expr::True => return Expr::True,
                        other => kept.push(other),
                    }
                }
                match kept.len() {
                    0 => Expr::False,
                    1 => kept.pop().expect("one item"),
                    _ => Expr::Or(kept),
                }
            }
            other => other,
        }
    }

    /// The condition under which `self` fails, folded so that a negated comparison reads
    /// plainly.
    pub(in crate::codegen) fn fails(&self) -> Expr {
        Expr::Not(Box::new(self.clone())).simplify()
    }
}

/// The top of an Int column that a use case adds to (`sets(UC, E.col == E.col + k)`) or takes
/// a value for (`sets(UC, E.col == present)`). The model holds no value past the top of the
/// Int range it was checked at, `top`; that is a bound of the check, not a rule of the model,
/// so the module declares the ceiling as a constant, `top` unless `[code.ceilings]` in `rdra.toml` sets it (`set`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ceiling {
    pub entity: String,
    pub column: String,
    /// The top of the Int range the model was checked at.
    pub top: i64,
    /// The value `[code.ceilings]` sets, never below `top`.
    pub set: Option<i64>,
}

impl Ceiling {
    /// The constant's name: `CEILING_VISIT_COUNT` (TypeScript, Rust), `CeilingVisitCount` (Go).
    pub fn name(&self, lang: super::Lang) -> String {
        let snake = format!(
            "{}_{}",
            super::snake(&self.entity),
            super::snake(&self.column)
        );
        match lang {
            super::Lang::Go => format!("Ceiling{}", super::type_ident(&snake)),
            _ => format!("CEILING_{}", snake.to_uppercase()),
        }
    }

    /// `value + k` stays at or below the ceiling, as `value <= CEILING - k` (`value < CEILING`
    /// for `k = 1`, the form linters ask for).
    pub fn holds(&self, value: &str, k: i64, lang: super::Lang) -> String {
        let name = self.name(lang);
        match (k, lang) {
            (1, _) => format!("{value} < {name}"),
            // gofmt binds the subtraction tighter than the comparison.
            (_, super::Lang::Go) => format!("{value} <= {name}-{k}"),
            _ => format!("{value} <= {name} - {k}"),
        }
    }

    /// The constant's value: what `[code.ceilings]` sets, else the checked top.
    pub fn value(&self) -> i64 {
        self.set.unwrap_or(self.top)
    }

    /// The `[code.ceilings]` key of the column: `Entity.column`.
    pub fn key(&self) -> String {
        format!("{}.{}", self.entity, self.column)
    }

    /// The constant's doc comment, one line per entry: where its value comes from.
    pub fn doc(&self) -> Vec<String> {
        let first = format!(
            "The largest value {} takes: a use case that would pass it is Rejected (condition Ceiling_{}_{}).",
            self.key(),
            self.entity,
            self.column
        );
        let second = match self.set {
            Some(n) if n == self.top => format!(
                "rdra.toml sets it ([code.ceilings]), at the top of the Int range the model was checked at (0..{n})."
            ),
            None => format!(
                "It is the top of the Int range the model was checked at (0..{}), a bound of the check, not a business limit: set the project's own in rdra.toml, [code.ceilings] \"{}\" = N.",
                self.top,
                self.key()
            ),
            Some(n) => format!(
                "rdra.toml sets it ([code.ceilings]); the model was checked at 0..{}, so the values {}..{n} are past what the check reached.",
                self.top,
                self.top + 1
            ),
        };
        vec![first, second]
    }
}

/// The bound of an amount: `end - own`, or for a subtraction `own - end`.
fn left_of(own: &str, end: i64, minus: bool, lang: super::Lang) -> String {
    // gofmt binds a sum tighter than the comparison it stands in.
    let sp = if lang == super::Lang::Go { "" } else { " " };
    match (minus, end) {
        (true, 0) => own.to_string(),
        (true, end) if end < 0 => format!("{own}{sp}+{sp}{}", end.unsigned_abs()),
        (true, end) => format!("{own}{sp}-{sp}{end}"),
        (false, 0) => format!("-{own}"),
        (false, end) => format!("{end}{sp}-{sp}{own}"),
    }
}

/// `Expr::SumTaken` as text, `own` being the base and `amount` how the language reads the
/// amount. Both ends of the range are held, since a row loaded from a store may be outside it; an
/// end the range leaves open only where the sum goes toward it.
pub fn sum_taken(
    own: &str,
    add: &Addend,
    amount: &dyn Fn(&Amount) -> String,
    column: &ColumnLimit,
    lang: super::Lang,
) -> String {
    let (min, max) = column.limit.ints();
    let (min_open, max_open) = (min == -LARGEST_INT, max == LARGEST_INT);
    let ends = |low: Option<String>, high: Option<String>| {
        let ends: Vec<String> = low.into_iter().chain(high).collect();
        ends.join(" && ")
    };
    match add {
        Addend::Number(k) => {
            let (low, high) = (min.saturating_sub(*k), max.saturating_sub(*k));
            let (low_held, high_held) = (!min_open || *k < 0, !max_open || *k > 0);
            if lang == super::Lang::Rust && low_held && high_held {
                return format!("({low}..={high}).contains(&{own})");
            }
            // The order of a range where there are both, else the field first.
            let least = match high_held {
                true => format!("{low} <= {own}"),
                false => format!("{own} >= {low}"),
            };
            ends(
                low_held.then_some(least),
                high_held.then(|| format!("{own} <= {high}")),
            )
        }
        Addend::Amount {
            amount: by,
            minus,
            signed,
        } => {
            let by = amount(by);
            if lang == super::Lang::Rust {
                let sum = if *minus { "checked_sub" } else { "checked_add" };
                return format!(
                    "i64::{sum}({own}, {by}).is_some_and(|n| ({min}..={max}).contains(&n))"
                );
            }
            // The end a sum with an amount of 0 or more goes away from, and the other.
            let (from, to, open) = match minus {
                true => (max, min, max_open),
                false => (min, max, min_open),
            };
            ends(
                (*signed || !open).then(|| format!("{by} >= {}", left_of(own, from, *minus, lang))),
                Some(format!("{by} <= {}", left_of(own, to, *minus, lang))),
            )
        }
    }
}

/// `base + amount`, or `base - amount`, as text. A sum on a created row often starts at 0, and is
/// then the amount.
pub fn sum_text(base: &str, amount: &str, minus: bool, lang: super::Lang) -> String {
    if base == "0" && !minus {
        return amount.to_string();
    }
    match (lang, minus) {
        (super::Lang::Rust, true) => format!("i64::saturating_sub({base}, {amount})"),
        (super::Lang::Rust, false) => format!("i64::saturating_add({base}, {amount})"),
        (_, true) => format!("{base} - {amount}"),
        (_, false) => format!("{base} + {amount}"),
    }
}

/// `Expr::Amount` as text: `amount <= own`, or `amount <= CEILING - own`.
pub fn amount_fits(
    (amount, signed): (&str, bool),
    (own, own_signed): (&str, bool),
    ceiling: &Option<Ceiling>,
    lang: super::Lang,
) -> String {
    // Added to 0, the sum is the amount.
    if let (Some(c), "0") = (ceiling, own) {
        let top = c.name(lang);
        return match lang {
            super::Lang::Rust => format!("(0..={top}).contains(&{amount})"),
            _ if signed => format!("{amount} >= 0 && {amount} <= {top}"),
            _ => format!("{amount} <= {top}"),
        };
    }
    // Rust's tests hold the sign of what is taken away but of no number's.
    let number = amount.parse::<i64>().is_ok_and(|n| n >= 0);
    let least = match (ceiling, lang) {
        (None, super::Lang::Rust) if !number => format!("{amount} >= 0 && "),
        (None, super::Lang::TypeScript | super::Lang::Go) if signed => {
            format!("{amount} >= 0 && ")
        }
        // With both 0 or more, so is the sum.
        (Some(_), super::Lang::TypeScript) if signed || own_signed => {
            format!("{own} + {amount} >= 0 && ")
        }
        (Some(_), super::Lang::Go) if signed || own_signed => format!("{own}+{amount} >= 0 && "),
        _ => String::new(),
    };
    match (ceiling, lang) {
        (None, super::Lang::Rust) => {
            format!("{least}i64::checked_sub({own}, {amount}).is_some_and(|n| n >= 0)")
        }
        (Some(c), super::Lang::Rust) => format!(
            "{least}i64::checked_add({own}, {amount}).is_some_and(|n| (0..={}).contains(&n))",
            c.name(lang)
        ),
        (None, _) => format!("{least}{amount} <= {own}"),
        // gofmt binds the subtraction tighter than the comparison.
        (Some(c), super::Lang::Go) => format!("{least}{amount} <= {}-{own}", c.name(lang)),
        (Some(c), _) => format!("{least}{amount} <= {} - {own}", c.name(lang)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    pub fn symbol(self) -> &'static str {
        match self {
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::Lt => "<",
            CmpOp::Le => "<=",
            CmpOp::Gt => ">",
            CmpOp::Ge => ">=",
        }
    }

    /// Whether `a op b` holds.
    pub fn holds(self, a: i64, b: i64) -> bool {
        match self {
            CmpOp::Eq => a == b,
            CmpOp::Ne => a != b,
            CmpOp::Lt => a < b,
            CmpOp::Le => a <= b,
            CmpOp::Gt => a > b,
            CmpOp::Ge => a >= b,
        }
    }
}

/// A row the function returns.
#[derive(Clone, Debug)]
pub struct RowOut<A = Assigned> {
    /// The result field, snake_case.
    pub name: String,
    /// The action param this row is.
    pub param: usize,
    pub kind: OutKind<A>,
}

impl RowOut {
    /// The result field that names what the row must still be when the write commits.
    pub fn expected_name(&self) -> String {
        format!("{}_expected", self.name)
    }
}

#[derive(Clone, Debug)]
pub enum OutKind<A = Assigned> {
    /// A written or created row: its type, its tag (for a state type), and every field.
    Row {
        ty: String,
        tag: Option<(String, EnumValue)>,
        fields: Vec<(Field, A)>,
        /// The type's columns that are null in this state.
        always_null: Vec<String>,
    },
    /// A deleted row: the result names its id, when its entity has an id type.
    Deleted { row: usize, id: Option<RowKey> },
}

/// A side of a sum of two columns (`sets(UC, E.col == B.base - F.amount)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Amount {
    /// A field of an argument row.
    Field { row: usize, field: Field },
    /// A value the caller passes, which the step also writes.
    Input(usize),
    /// The number the step writes to the column of a row it creates.
    Number(i64),
    /// A [`Local`] of the function.
    Local(String),
}

/// What [`Expr::SumTaken`] adds to a column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Addend {
    Number(i64),
    /// The amount, or with `minus` its opposite.
    Amount {
        amount: Amount,
        minus: bool,
        /// [`Expr::Amount`]'s: a sum with an amount of 0 or more goes toward one end alone.
        signed: bool,
    },
}

impl Amount {
    fn reads_input(&self, i: usize) -> bool {
        *self == Amount::Input(i)
    }

    pub(in crate::codegen) fn reads_local(&self, name: &str) -> bool {
        matches!(self, Amount::Local(n) if n == name)
    }

    pub fn reads_row(&self, r: usize) -> bool {
        matches!(self, Amount::Field { row, .. } if *row == r)
    }
}

/// What a field of an output row holds.
#[derive(Clone, Debug)]
pub enum Assigned {
    /// The source row's field. `adapt` turns its nullability into the target's.
    From {
        row: usize,
        field: Field,
        adapt: Adapt,
    },
    Lit {
        lit: Lit,
        wrap: bool,
    },
    Input {
        input: usize,
        wrap: bool,
    },
    /// The id of a parent row.
    ParentId {
        row: usize,
        field: Field,
        wrap: bool,
    },
    /// The source row's Int field plus `k`: `sets(UC, E.col == E.col + k)`, `k` negative for
    /// `- k`.
    Sum {
        row: usize,
        field: Field,
        k: i64,
    },
    /// The `base` less `amount`, or plus it.
    SumOf {
        base: Amount,
        amount: Amount,
        minus: bool,
    },
    /// A second lifecycle column: the `to` of the arm whose `from` the row holds.
    Switch {
        row: usize,
        field: Field,
        enum_ty: String,
        arms: Vec<(EnumValue, EnumValue)>,
    },
    /// The id of the row the event argument was raised on; `param` is the action param.
    EventId {
        field: String,
        param: usize,
        wrap: bool,
    },
    /// The id of the row a mark argument names (a row an earlier step wrote).
    MarkId {
        mark: usize,
        wrap: bool,
    },
    Null,
    /// A `@derived` Bool column: its expression, read on what the function writes to the
    /// columns it names (an argument row's column it copies, or a value folded in).
    Derived {
        expr: Expr,
        /// Where the expression is false, for one that a null operand can leave neither true nor
        /// false: the column is null there.
        fails: Option<Box<Expr>>,
        wrap: bool,
    },
    /// A `@derived` number or a copy of one, which a [`Local`] holds, or a date, which a
    /// [`DateLocal`] does.
    Local {
        name: String,
        nullable: bool,
        wrap: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Adapt {
    Same,
    /// Non-null into a nullable target.
    Wrap,
    /// Nullable into a non-null target: the verified model keeps it present here.
    Unwrap(String),
    /// The source state holds no such field (always null): the target is nullable.
    AbsentNull,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Lit {
    Enum { ty: String, value: EnumValue },
    Bool(bool),
    Int(i64),
}

/// An event type a use case raises.
#[derive(Clone, Debug)]
pub struct EventDecl {
    pub name: String,
    /// The event's model ID, before conversion to a type name.
    pub id: String,
    pub doc: Vec<String>,
    /// The ids of the rows the raise marks: a use case the event triggers runs only on them.
    pub fields: Vec<EventField>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventField {
    pub entity: String,
    /// snake_case: `<entity>_id`.
    pub name: String,
    pub id_ty: String,
}

/// An event a function raises, with where each id of its payload comes from.
#[derive(Clone, Debug)]
pub struct RaisedEvent {
    pub ty: String,
    pub ids: Vec<(EventField, MarkSource)>,
}

/// The event a triggered use case's function takes.
#[derive(Clone, Debug)]
pub struct EventIn {
    /// snake_case.
    pub name: String,
    pub ty: String,
    /// The event's id.
    pub event: String,
}

/// A use case the generator printed no function for, and why.
#[derive(Clone, Debug)]
pub struct Skipped {
    pub action: String,
    /// The use case the action runs.
    pub usecase: String,
    pub reason: String,
}

/// The type a row that fits no state of its entity is refused with (`from_row` and the like).
pub const INVALID_ROW: &str = "InvalidRow";

/// The cases of every `<UseCase>Error`, each a type of its own every use case shares: a call
/// from states the use case does not run from (or a commit that found a row changed), a row
/// the call names that does not exist, a condition that does not hold, arguments that break
/// what the verified model keeps, and a store that failed.
pub const ERROR_CASES: [&str; 5] = [
    "NotEnabled",
    "NotFound",
    "Rejected",
    "InvalidArgument",
    "StoreFailed",
];

/// A use case of the model.
#[derive(Clone, Debug)]
pub struct UseCaseDecl {
    pub id: String,
    pub label: String,
    /// Its declaration's site.
    pub site: Option<String>,
    /// Why the model has it and where it is used, one sentence per line (`intent.rs`).
    pub intent: Vec<String>,
    /// The transition system's actions it runs as, in order: one, one per step of a split use
    /// case, or one per event of a triggered one. None for a use case that writes nothing.
    pub actions: Vec<String>,
    /// Its error type `<UseCase>Error` ([`UseCaseErrorDecl`]), when it has functions.
    pub error: Option<String>,
}

/// What the generated code offers for a use case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UseCaseKind {
    /// Every action has functions.
    Functions,
    /// Some action has no function, or the use case only raises events.
    Unprinted,
    /// It writes nothing: no action, no function, no entry point (decision 13 of
    /// docs/design/code-check.md).
    ReadOnly,
}

impl RowOut {
    /// Whether `f` writes this row back as it read it: the same state, every column copied.
    fn unchanged(&self, f: &FnDecl) -> bool {
        let OutKind::Row { ty, fields, .. } = &self.kind else {
            return false;
        };
        let Some(source) = f.rows.iter().position(|r| r.param == Some(self.param)) else {
            return false;
        };
        f.rows[source].ty == *ty
            && fields.iter().all(|(to, from)| match from {
                Assigned::From { row, field, .. } => *row == source && field.wire == to.wire,
                // Read from the row's other columns.
                Assigned::Derived { .. } | Assigned::Local { .. } => to.derived.is_some(),
                _ => false,
            })
    }
}

impl DomainModel {
    /// The case of its dispatcher's outcome that holds what `f` returns; `None` for a function
    /// with no dispatcher.
    pub(in crate::codegen) fn outcome_case(&self, f: &FnDecl) -> Option<&str> {
        (self.dispatchers.iter().flat_map(|d| &d.cases))
            .find(|c| c.function == f.name)
            .map(|c| c.case.as_str())
    }

    /// The use cases and entities whose updates leave every column of the row as it was,
    /// whatever the state: the model names no value for the update to write.
    pub fn unchanged_updates(&self) -> Vec<(String, String)> {
        let mut changed: std::collections::BTreeMap<(&str, &str), bool> = Default::default();
        for f in &self.fns {
            for out in &f.outputs {
                let row = f.rows.iter().find(|r| r.param == Some(out.param));
                let Some(row) = row else { continue };
                *changed.entry((&f.usecase, &row.entity)).or_default() |= !out.unchanged(f);
            }
        }
        (changed.into_iter())
            .filter(|(_, changed)| !changed)
            .map(|((usecase, entity), _)| (usecase.to_string(), entity.to_string()))
            .collect()
    }

    /// Whether some column has a mark, so the output declares [`SENSITIVE`].
    pub fn has_marks(&self) -> bool {
        let rows = self.sums.iter().flat_map(|s| &s.row_fields);
        (self.records.iter().flat_map(|r| &r.fields))
            .chain(rows)
            .any(|f| f.mark.is_some())
    }

    /// This model with every record as its own row: what a printer that writes no
    /// [`SENSITIVE`] wrapper reads.
    pub fn without_wrappers(&self) -> Self {
        let mut plain = self.clone();
        let rows: Vec<(String, String)> = (plain.records.iter_mut())
            .filter_map(|r| Some((r.row.take()?.name, r.name.clone())))
            .collect();
        let inputs = (plain.fns.iter_mut().flat_map(|f| &mut f.inputs))
            .chain(plain.dispatchers.iter_mut().flat_map(|d| &mut d.inputs));
        for input in inputs {
            input.wrapped = false;
            if let InputType::Rows(ty) = &mut input.ty {
                if let Some((_, record)) = rows.iter().find(|(row, _)| row == ty) {
                    ty.clone_from(record);
                }
            }
        }
        plain
    }

    /// The record of `entity`, when it has a row type of its own.
    pub fn record_with_row(&self, entity: &str) -> Option<&RecordDecl> {
        (self.records.iter())
            .find(|r| r.id == entity && r.kind == RecordKind::Entity && r.row.is_some())
    }

    /// The flat row type of `entity`, as a store holds it, with its columns.
    pub fn flat_row(&self, entity: &str) -> (&String, &Vec<Field>) {
        if let Some(sum) = self.sums.iter().find(|s| s.entity == entity) {
            return (&sum.row, &sum.row_fields);
        }
        (self.records.iter())
            .find(|r| r.id == entity && r.kind == RecordKind::Entity)
            .expect("every entity is a record or a state type")
            .stored()
    }

    /// Whether the service layer has stores for the harness to try: some action writes.
    pub fn keeps_stores(&self) -> bool {
        (self.port.as_ref()).is_some_and(|p| p.harness && !p.methods.is_empty())
    }

    /// Whether a store keeps run marks or raised events for the model.
    pub fn keeps_runs(&self) -> bool {
        !self.marks.is_empty() || !self.events.is_empty()
    }

    /// Whether a function moves a date by some time.
    pub fn moves_dates(&self) -> bool {
        let mut dates = self.fns.iter().flat_map(|f| &f.dates);
        dates.any(DateLocal::moves)
    }

    /// Every total the functions' conditions read.
    pub fn totals(&self) -> impl Iterator<Item = &Total> {
        let conditions = self.fns.iter().flat_map(FnDecl::all_conditions);
        conditions.flat_map(|c| c.expr.totals())
    }

    /// Whether a function adds up amounts it holds as text.
    pub fn adds_decimals(&self) -> bool {
        self.totals().any(Total::is_decimal)
    }

    /// Whether a function takes the current time.
    pub fn reads_clock(&self) -> bool {
        self.fns.iter().any(|f| f.clock().is_some())
    }

    /// The ceilings the functions' conditions read, each once, in order.
    pub fn ceilings(&self) -> Vec<Ceiling> {
        let mut out: Vec<Ceiling> = (self.fns.iter())
            .flat_map(FnDecl::all_conditions)
            .filter_map(|c| c.expr.ceiling().cloned())
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// The columns a function writes under a `@range` whose ends, the least and the largest
    /// number, meet `past`, as `Entity.column`.
    pub(in crate::codegen) fn ranges_where(
        &self,
        past: impl Fn((i64, i64)) -> bool,
    ) -> Vec<String> {
        (self.fns.iter())
            .flat_map(FnDecl::all_conditions)
            .flat_map(|c| c.expr.column_limits())
            .filter(|column| matches!(column.limit, Limit::Range(_)))
            .filter(|column| past(column.limit.ints()))
            .map(ColumnLimit::key)
            .collect()
    }

    /// The name a printer derived under `key`, as claimed (`crate::codegen::derived_names`).
    pub fn derived(&self, key: &str) -> Option<&str> {
        self.derived.get(key).map(String::as_str)
    }

    /// The error type of the use case `usecase`.
    pub fn error_of(&self, usecase: &str) -> Option<&UseCaseErrorDecl> {
        self.errors.iter().find(|e| e.usecase == usecase)
    }

    /// The columns of the id type `id` when it is a key over several columns.
    pub fn id_parts(&self, id: &str) -> Option<&[Field]> {
        self.ids
            .iter()
            .find(|i| i.name == id && !i.parts.is_empty())
            .map(|i| i.parts.as_slice())
    }

    /// The key of `entity` over `fields`, the columns of its row type or of a state.
    pub fn row_key(&self, entity: &str, fields: &[Field]) -> Option<RowKey> {
        let id = self.ids.iter().find(|i| i.entity == entity)?;
        let columns: Vec<&String> = match &id.column {
            Some(column) => vec![column],
            None => id.parts.iter().map(|p| &p.wire).collect(),
        };
        let parts = columns
            .into_iter()
            .map(|c| fields.iter().find(|f| f.wire == *c).cloned())
            .collect::<Option<_>>()?;
        Some(RowKey {
            ty: id.name.clone(),
            parts,
        })
    }

    /// The first entity of the port whose key is over several columns: what the model
    /// adapter, which names a row by one value, does not cover yet.
    pub fn composite_key(&self) -> Option<&str> {
        self.port
            .iter()
            .flat_map(|p| &p.entities)
            .find(|e| e.key.column().is_none())
            .map(|e| e.entity.as_str())
    }

    /// The representation of the id type `id`; `Int` when the model declares no such id.
    /// How a store numbers new rows by the id type.
    pub fn numbering(&self, id: &str) -> Option<Numbering> {
        self.ids.iter().find(|i| i.name == id)?.numbering
    }

    pub fn id_repr(&self, id: &str) -> Scalar {
        self.ids
            .iter()
            .find(|i| i.name == id)
            .map_or(Scalar::Int, |i| i.repr)
    }

    /// Whether `ty` holds a decimal number, which a database may give back with more zeros than it
    /// was stored with: the harness compares it without them.
    pub fn is_decimal(&self, ty: &FieldType) -> bool {
        matches!(self.scalar(ty), Some(Scalar::Money | Scalar::Decimal))
    }

    /// The scalar a value of `ty` is, or the id holds; `None` for an enum and for an id of several
    /// columns.
    pub fn scalar(&self, ty: &FieldType) -> Option<Scalar> {
        match ty {
            FieldType::Id(id) if self.id_parts(id).is_none() => Some(self.id_repr(id)),
            FieldType::Scalar(s) => Some(*s),
            _ => None,
        }
    }

    /// The port, when the conformance harness is printed.
    pub fn harness(&self) -> Option<&PortDecl> {
        self.port.as_ref().filter(|p| p.harness)
    }

    /// The port, when it has a contract to probe.
    pub fn port_with_contracts(&self) -> Option<&PortDecl> {
        self.port.as_ref().filter(|p| !p.contracts.is_empty())
    }

    /// The name of the error type of `usecase`, which has a function or an entry point: every
    /// such use case has one.
    pub fn error_name(&self, usecase: &str) -> &str {
        &self
            .error_of(usecase)
            .expect("a use case with a function or an entry point has an error type")
            .name
    }

    /// Whether the arguments of `f` can break what the verified model keeps: an argument
    /// check, a nullable column read as present, or a second lifecycle column in no `from`
    /// state of its arms.
    pub fn invalid_argument_possible(&self, f: &FnDecl) -> bool {
        let moves = f.dates.iter().any(DateLocal::moves);
        if !f.checks.is_empty() || !f.locals.is_empty() || moves {
            return true;
        }
        f.outputs.iter().any(|o| match &o.kind {
            OutKind::Row { fields, .. } => fields.iter().any(|(_, a)| match a {
                Assigned::From {
                    adapt: Adapt::Unwrap(_),
                    ..
                } => true,
                Assigned::Switch { enum_ty, arms, .. } => {
                    arms.len()
                        < self
                            .enums
                            .iter()
                            .find(|e| e.name == *enum_ty)
                            .map_or(0, |e| e.values.len())
                }
                _ => false,
            }),
            OutKind::Deleted { .. } => false,
        })
    }

    /// What the code offers for the use case `uc`.
    pub fn usecase_kind(&self, uc: &UseCaseDecl) -> UseCaseKind {
        if self.skipped.iter().any(|s| s.usecase == uc.id) {
            UseCaseKind::Unprinted
        } else if uc.actions.is_empty() {
            UseCaseKind::ReadOnly
        } else {
            UseCaseKind::Functions
        }
    }
}

// ── Rule validators ──────────────────────────────────────────────────────────

/// The entity-local rules of one record or state type, as checks on one row.
#[derive(Clone, Debug)]
pub struct ValidatorDecl {
    /// The record or state type it validates.
    pub ty: String,
    /// The entity id.
    pub entity: String,
    /// The row, as `Expr` reads it (row 0).
    pub row: RowParam,
    pub rules: Vec<RuleCheck>,
}

/// One rule: the row keeps it when `expr` holds.
#[derive(Clone, Debug)]
pub struct RuleCheck {
    /// The invariant's name, as `check` and `verify` report it.
    pub name: String,
    pub text: String,
    pub expr: Expr,
}

// ── Dispatch ─────────────────────────────────────────────────────────────────

/// One function per use case over its rows' entity types: it picks the transition function
/// of the rows' states, or reports that the use case does not run from them.
#[derive(Clone, Debug)]
pub struct DispatchDecl {
    /// `Run<Action>`.
    pub name: String,
    pub usecase: String,
    /// The outcome type: one case per transition function.
    pub outcome: String,
    /// `(name, entity type)` per row, in the transition functions' order.
    pub rows: Vec<(String, String)>,
    /// `(name, type)` per run mark argument, after the rows.
    pub marks: Vec<(String, String)>,
    /// `(name, tag enum)` per choice argument: the state the actor picks, after the inputs.
    pub choices: Vec<(String, String)>,
    /// Every input any of the functions takes, by name.
    pub inputs: Vec<FnInput>,
    pub cases: Vec<DispatchCase>,
    /// The conditions a state of a row breaks, which a `NotEnabled` names.
    pub unmet: Vec<UnmetDecl>,
    /// Whether some case can be rejected by a condition.
    pub rejects: bool,
}

// ── Conformance ──────────────────────────────────────────────────────────────

/// The port a finished service implements so the conformance harness can drive it, and what
/// the harness reads of the store (docs/design/algebraic-codegen.md, "The conformance
/// harness"). Printed only on request.
#[derive(Clone, Debug, Default)]
pub struct PortDecl {
    /// Every entity of the transition system: the rows a snapshot holds.
    pub entities: Vec<PortEntity>,
    /// Every run mark the system keeps: one per split use case and entity a step before the
    /// last writes.
    pub runs: Vec<PortRun>,
    /// Every event the system remembers being raised on a row.
    pub events: Vec<PortEvent>,
    /// One per action the generator printed functions for.
    pub methods: Vec<PortMethod>,
    /// One contract per use case with methods, in the order of its first method:
    /// `ConformancePort` is their composition, with `seed` and `snapshot`.
    pub contracts: Vec<ContractDecl>,
    /// What the store holds that the harness does not compare, for the header.
    pub unchecked: Vec<String>,
    /// Whether the conformance harness is printed (`--conformance`): the snapshot,
    /// `ConformancePort`, and `conform`.
    pub harness: bool,
    /// Rust: whether the service's methods are async, on `&self` with `Send` futures.
    pub asynchronous: bool,
}

/// The contract of one use case (docs/design/code-check.md, decision 6): a trait / interface
/// with the prepare and commit methods of its actions, which the service implements and the
/// probe names. One per use case, so a compiler error on it names the use case.
#[derive(Clone, Debug)]
pub struct ContractDecl {
    /// `<UseCase>UseCase`, or `<UseCase>Contract` when a model type has that name.
    pub name: String,
    /// The use case's id.
    pub usecase: String,
    pub label: String,
    /// Where the use case is declared, `path:line:col`.
    pub site: Option<String>,
    /// [`UseCaseDecl::intent`], printed in the contract's doc.
    pub intent: Vec<String>,
    /// The use case's error type, `<UseCase>Error`.
    pub error: String,
    /// Its methods: indices into [`PortDecl::methods`], one per action with functions.
    pub methods: Vec<usize>,
    /// One entry point per action the generator printed no function for (#335): the service
    /// runs it whole, so the probe still requires it.
    pub entries: Vec<EntryDecl>,
    /// Who may run it (#337): `None` for a use case no actor performs (an event or a timer
    /// starts it, or the model names no actor).
    pub caller: Option<CallerDecl>,
}

/// The capability of one actor (#337): a value the code that authenticated the actor makes,
/// and that every prepare and entry point of a use case the actor performs takes.
#[derive(Clone, Debug)]
pub struct CapabilityDecl {
    /// The actor's id.
    pub actor: String,
    pub label: String,
    /// `<Actor>Capability`, or `<Actor>Cap` when a model type has that name.
    pub name: String,
}

/// Who may run one use case: one of the capabilities of the actors that perform it.
#[derive(Clone, Debug)]
pub struct CallerDecl {
    /// `<UseCase>Caller`, or `<UseCase>UseCaseCaller`.
    pub name: String,
    /// Indices into [`DomainModel::capabilities`], in actor id order.
    pub actors: Vec<usize>,
}

/// The entry point of an action with no printed function: `run_<action>` / `Run<Action>`
/// by the ids of its rows, returning the use case's error when it does not run.
#[derive(Clone, Debug)]
pub struct EntryDecl {
    /// The transition system's action.
    pub action: String,
    /// PascalCase.
    pub name: String,
    /// `(name, id type)` per row of the action: an existing row, or the id of a created one.
    pub rows: Vec<(String, String)>,
}

/// The rows of one entity in a snapshot.
#[derive(Clone, Debug)]
pub struct PortEntity {
    pub entity: String,
    /// The snapshot field, snake_case.
    pub field: String,
    /// The row type: `<Entity>Row` of a state type, or the entity's record.
    pub ty: String,
    /// The primary key.
    pub key: RowKey,
    /// Every column of the row type, in order.
    pub columns: Vec<Field>,
    /// The columns the transition system tracks, in column order, and how.
    pub tracked: Vec<(Field, Track)>,
    /// The use cases whose caller gives a column of a new row's key: `chooses(UC, E.key)`.
    pub key_given_in: Vec<String>,
    /// The ids the traces give its rows; for a key over several columns, each part's are
    /// [`Self::part_ids`].
    pub ids: RowIds,
    /// Per column of the key, what the traces write there where the system does not track it.
    pub part_ids: Vec<RowIds>,
    /// The column that marks a deleted row (`SemanticModel::delete_marker`): a store holds no row
    /// that has the mark.
    pub marker: Option<String>,
    /// Every way a use case moves a row that is there from one value of a column to another.
    pub moves: Vec<Move>,
}

/// A use case takes a row whose `column` holds `from` to `to`, `None` where that is any value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub column: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

impl PortEntity {
    /// The values the traces give the column `wire` of the key.
    pub fn ids_in(&self, wire: &str) -> RowIds {
        let part = self.key.parts.iter().position(|f| f.wire == wire);
        part.and_then(|k| self.part_ids.get(k).copied())
            .unwrap_or(self.ids)
    }
}

/// How the traces spell the number of a row as a value of its key's type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spelling {
    /// Its digits, with zeros in front to `width` and with `suffix` behind: what makes an email
    /// address or a UUID of it where the column holds those.
    Digits { width: usize, suffix: &'static str },
    /// A day in a year from 2100 on for each hundred, past the dates that stand for the marks of the
    /// model's clock: the last two digits plus ten are a month and the day after the tenth. The last
    /// ten of a hundred have none, more rows than the traces give an entity.
    Date,
    /// The start of that day in UTC.
    DateTime,
    /// With this many of its digits after the point, for a decimal with no room for it before.
    Decimal(u32),
}

impl Spelling {
    /// As it is: a number or a text.
    pub const NUMBER: Self = Self::Digits {
        width: 1,
        suffix: "",
    };

    /// For a column of type `ty` that takes the numbers from `first` on.
    fn of(ty: Option<Scalar>, detail: &TypeDetail, first: i64) -> Self {
        match ty {
            Some(Scalar::Date) => Self::Date,
            Some(Scalar::DateTime) => Self::DateTime,
            Some(Scalar::Money | Scalar::Decimal) => {
                let digits = |n: i64| n.unsigned_abs().checked_ilog10().unwrap_or(0) + 1;
                let last = digits(first.saturating_add(LAST_ROW));
                match (detail.precision, detail.scale) {
                    (Some(p), Some(s)) if (1..=p).contains(&s) && p - s < last && last <= p => {
                        Self::Decimal(s)
                    }
                    _ => Self::NUMBER,
                }
            }
            _ => Self::NUMBER,
        }
    }

    /// What it adds to a number before it writes the digits.
    pub fn offset(self) -> i64 {
        match self {
            Self::Digits { .. } | Self::Decimal(_) => 0,
            Self::Date | Self::DateTime => 210_010,
        }
    }

    pub fn text(self, n: i64) -> String {
        let n = n.saturating_add(self.offset());
        match self {
            Self::Digits { width, suffix } => format!("{n:0width$}{suffix}"),
            Self::Date => {
                let digits = n.to_string();
                let (year, day) = digits.split_at(digits.len() - 2);
                let (month, day) = day.split_at(1);
                format!("{year}-0{month}-1{day}")
            }
            Self::DateTime => format!("{}T00:00:00Z", Self::Date.text(n - self.offset())),
            Self::Decimal(scale) => {
                // A digit before the point.
                let digits = format!("{n:0>width$}", width = scale as usize + 1);
                let (whole, fraction) = digits.split_at(digits.len() - scale as usize);
                format!("{whole}.{fraction}")
            }
        }
    }

    /// The text of an id no row has, `n` being a number none has: of the type of the key, but not
    /// always in its limit.
    pub fn absent(self, n: i64) -> String {
        match self {
            Self::Digits { .. } => n.to_string(),
            _ => self.text(n),
        }
    }
}

/// How far the numbers of the rows a test counts on go past the first one: ten rows of an entity.
const LAST_ROW: i64 = 9;

/// The ids the traces give the rows of one entity, or the values of one column of its key over
/// several.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowIds {
    /// This number for the row in slot 0, and the next ones for the others.
    From(i64, Spelling),
    /// The number the model writes to the key of each row: `sets(Open, Ledger.id == 1)`.
    Written(i64),
    /// The time each state holds in the key, which a condition of the model compares:
    /// `holds(Future, Slot.at > now)`. The number, spelled so, is one no row has.
    Tracked(i64, Spelling),
}

impl RowIds {
    /// The ids from `band` for a column of type `ty`, or those the first rows take where `limit`,
    /// on the column, leaves `band` out.
    pub fn within(
        band: i64,
        ty: Option<Scalar>,
        detail: &TypeDetail,
        limit: Option<&Limit>,
    ) -> Self {
        // The most digits every language pads to.
        const WIDEST: usize = u16::MAX as usize;
        let from = |first: i64| (first, Spelling::of(ty, detail, first));
        let (first, spelling) = match limit {
            None => from(band),
            Some(limit @ Limit::Range(range)) => {
                let first = range.first_positive();
                // `5.00` for a column with no room for 14, the tenth row from 5 on.
                let cents = first.zip(detail.scale.and_then(|s| 10_i64.checked_pow(s)));
                let cents = cents.and_then(|(first, one)| first.checked_mul(one));
                (std::iter::once(band).chain(first).chain(cents))
                    .map(from)
                    .find(|(first, spelling)| {
                        let last = first.saturating_add(LAST_ROW);
                        [*first, last]
                            .iter()
                            .all(|n| limit.takes(&spelling.text(*n)))
                    })
                    .unwrap_or((first.unwrap_or(band), Spelling::NUMBER))
            }
            Some(Limit::Text { min, max, format }) => {
                let digits = |first: i64| (first + LAST_ROW).to_string().len();
                let (min, max) = (*min as usize, max.map(|max| max as usize));
                // The digits that the longest text has room for.
                let room = match format {
                    None => max,
                    Some(TextFormat::Email) => max.map(|max| max.saturating_sub("@b".len())),
                    Some(TextFormat::Uuid | TextFormat::Guid) => Some(8),
                    Some(TextFormat::Ulid) => Some(ULID_LENGTH),
                    Some(TextFormat::Base64) => max.map(|max| max / 4 * 4),
                };
                let long = room.is_some_and(|room| digits(band) > room);
                let first = if long { 1 } else { band };
                let (width, suffix) = match format {
                    None => (min, ""),
                    Some(TextFormat::Email) => {
                        let suffix = email_domain(max, digits(first));
                        (min.saturating_sub(suffix.len()), suffix)
                    }
                    Some(TextFormat::Uuid | TextFormat::Guid) => (8, UUID_AFTER_A_NUMBER),
                    Some(TextFormat::Ulid) => (ULID_LENGTH, ""),
                    // Digits alone are base64 where there are four for each three bytes.
                    Some(TextFormat::Base64) => (min.max(digits(first)).next_multiple_of(4), ""),
                };
                let width = width.clamp(1, WIDEST);
                (first, Spelling::Digits { width, suffix })
            }
        };
        Self::From(first, spelling)
    }

    /// The number of the row in slot 0.
    pub fn first(self) -> i64 {
        match self {
            Self::From(n, _) | Self::Written(n) | Self::Tracked(n, _) => n,
        }
    }

    pub fn spelling(self) -> Spelling {
        match self {
            Self::From(_, spelling) | Self::Tracked(_, spelling) => spelling,
            Self::Written(_) => Spelling::NUMBER,
        }
    }

    /// The text of the id of the row at `slot`.
    pub fn at(self, slot: usize) -> String {
        let n = match self {
            Self::From(n, _) | Self::Tracked(n, _) => n + slot as i64,
            Self::Written(n) => n,
        };
        self.spelling().text(n)
    }

    /// The slot `id` names, of the first `slots`.
    pub fn slot(self, id: &str, slots: usize) -> Option<usize> {
        let slots = match self {
            Self::Written(_) => slots.min(1),
            Self::From(..) | Self::Tracked(..) => slots,
        };
        (0..slots).find(|slot| self.at(*slot) == id)
    }
}

/// How the harness abstracts a tracked column to the value the transition system holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    /// The value itself: an enum's name, a bool, an integer, a key's id; `~` for null.
    Exact,
    /// Only whether it is set: `+`, or `~` for null.
    Presence,
}

/// The run marks of one split use case on one entity, as a store keeps them.
#[derive(Clone, Debug)]
pub struct PortRun {
    /// `<UseCase><Entity>Run`.
    pub name: String,
    /// The snapshot field, snake_case.
    pub field: String,
    /// The snapshot field in Go, `<name>s`.
    pub plural: String,
    pub usecase: String,
    pub entity: String,
    pub id_ty: String,
}

/// The events of one type a store remembers being raised.
#[derive(Clone, Debug)]
pub struct PortEvent {
    pub ty: String,
    /// The snapshot field, snake_case.
    pub field: String,
    /// The event's id fields; `true` where the system remembers the raise on that row.
    pub ids: Vec<(EventField, bool)>,
}

/// One action as the service runs it: it loads the rows by id and stores what the core returns.
#[derive(Clone, Debug)]
pub struct PortMethod {
    /// The transition system's action, which the traces name.
    pub action: String,
    /// PascalCase: `run_<snake>` in Rust, `Run<Pascal>` in Go.
    pub name: String,
    pub usecase: String,
    /// Per row the functions take: its id type.
    pub rows: Vec<Arg>,
    /// Per run mark the functions take: the id type of the row it marks.
    pub marks: Vec<Arg>,
    /// The event a triggered use case takes: its event type.
    pub event: Option<Arg>,
    /// Every input any of the functions takes but the lists of related rows, which the
    /// service loads.
    pub inputs: Vec<PortInput>,
    /// Per choice among arms: its tag enum.
    pub choices: Vec<Arg>,
    /// What the read returns and the write takes: the dispatcher's outcome, or the one
    /// function's result.
    pub write: String,
    /// Set on a step that adds a row to a call of its use case (`creates(..).many()`).
    pub adds: Option<AddedRow>,
}

/// The row a step adds to a call: a row of `child`, under the row of `parent` the call created,
/// which the step takes as its row `at`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddedRow {
    pub child: String,
    pub parent: String,
    pub at: usize,
}

/// A value input of a port method: the lists of related rows are the service's to load.
#[derive(Clone, Debug)]
pub struct PortInput {
    /// snake_case, as the functions name it.
    pub name: String,
    pub ty: FieldType,
    pub nullable: bool,
    /// [`FnInput::wrapped`].
    pub wrapped: bool,
    /// [`FnInput::marks`] of every function of the action.
    pub marks: Vec<i64>,
    /// The current time, which the use case's conditions read as `now`.
    pub clock: bool,
    /// [`FnInput::limit`] of every function of the action.
    pub limit: Option<Limit>,
    /// [`FnInput::listed`], the same in every function of the action.
    pub listed: Vec<String>,
    /// The entity whose row's version it is, as the caller last saw it ([`FnInput::seen`]).
    pub seen: Option<String>,
}

/// A port method's argument whose type the IR names.
#[derive(Clone, Debug)]
pub struct Arg {
    pub name: String,
    pub ty: String,
    /// [`RowParam::named_by`]: the call then takes no such argument ([`PortMethod::passed`]).
    pub named_by: Option<NamedBy>,
}

/// One argument of a port method.
#[derive(Clone, Copy, Debug)]
pub enum PortArg<'a> {
    /// A row's or a run mark's id; `ty` is the id type.
    Id(&'a Arg),
    /// The event a triggered use case takes; `ty` is the event type.
    Event(&'a Arg),
    Input(&'a PortInput),
    /// A choice among arms; `ty` is the tag enum.
    Choice(&'a Arg),
}

impl PortArg<'_> {
    /// The argument's name, as the IR spells it.
    pub fn name(&self) -> &str {
        match self {
            PortArg::Id(a) | PortArg::Event(a) | PortArg::Choice(a) => &a.name,
            PortArg::Input(i) => &i.name,
        }
    }

    /// The row whose column holds this id.
    pub fn named_by(&self) -> Option<&NamedBy> {
        match self {
            PortArg::Id(a) => a.named_by.as_ref(),
            _ => None,
        }
    }

    /// Whether the caller of a use case passes it, as it does an id. The service gives any other
    /// inside the transaction. There the version of the loaded row is at hand, which always fits,
    /// so the version the caller saw comes with the call.
    pub fn of_call(&self) -> bool {
        match self {
            PortArg::Id(_) | PortArg::Event(_) => true,
            PortArg::Input(i) => i.seen.is_some(),
            PortArg::Choice(_) => false,
        }
    }
}

impl PortMethod {
    /// The arguments in the order every language passes them: rows, run marks, the event,
    /// inputs, choices.
    pub fn args(&self) -> impl Iterator<Item = PortArg<'_>> {
        self.rows
            .iter()
            .chain(&self.marks)
            .map(PortArg::Id)
            .chain(self.event.iter().map(PortArg::Event))
            .chain(self.inputs.iter().map(PortArg::Input))
            .chain(self.choices.iter().map(PortArg::Choice))
    }

    /// Those that a caller passes: an id that another row of the call holds is in a trace, to be
    /// read, and in no signature.
    pub fn passed(&self) -> impl Iterator<Item = PortArg<'_>> {
        self.args().filter(|a| a.named_by().is_none())
    }

    /// How many of them are ids of rows: the first ones.
    pub fn passed_rows(&self) -> usize {
        self.rows.iter().filter(|r| r.named_by.is_none()).count()
    }
}

/// A condition of the use case, and the states of the dispatcher's rows it fails in.
#[derive(Clone, Debug)]
pub struct UnmetDecl {
    pub id: String,
    pub label: String,
    pub site: Option<String>,
    /// `(row, value of the row's state tag)`: any of them breaks the condition.
    pub states: Vec<(usize, EnumValue)>,
}

#[derive(Clone, Debug)]
pub struct DispatchCase {
    /// The transition function, its result type, and the outcome case (PascalCase).
    pub function: String,
    pub result: String,
    pub case: String,
    pub rejects: bool,
    /// Per row: `None` for a record, or the state's (type, tag column, value).
    pub states: Vec<Option<(String, String, EnumValue)>>,
    /// The indices into the dispatcher's inputs the function takes, in its order.
    pub inputs: Vec<usize>,
    /// The target state a choice argument must name: `(index into choices, target)`.
    pub choice: Vec<(usize, EnumValue)>,
}
