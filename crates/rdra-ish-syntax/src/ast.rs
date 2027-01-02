use std::ops::Range;

pub type Span = Range<usize>;
pub type Spanned<T> = (T, Span);

// ── Dotted name (e.g. "shared.actors") ──────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct DottedName(pub Vec<String>);

// ── Import ───────────────────────────────────────────────────────────────────

/// One item in a selective import: `Customer` or `Customer as C`
#[derive(Debug, Clone, PartialEq)]
pub struct SelectItem {
    pub name: String,
    pub alias: Option<String>,
    pub span: Span,
}

/// How an import is scoped.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportKind {
    /// `import shared.actors`
    All,
    /// `import shared.actors as a`
    Alias(String),
    /// `import shared.actors.{Customer, Staff as S}`
    Select(Vec<SelectItem>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportDecl {
    pub path: DottedName,
    pub kind: ImportKind,
    pub span: Span,
}

// ── RDRA element kinds ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Actor,
    ExtSystem,
    System,
    Requirement,
    Adr,
    Goal,
    Nfr,
    Quality,
    Constraint,
    Business,
    Buc,
    Flow,
    Step,
    UseCase,
    Screen,
    Field,
    Event,
    Entity,
    Api,
    Dto,
    Timer,
    Medium,
    Permission,
    Variation,
    Condition,
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Actor => "actor",
            Kind::ExtSystem => "extsystem",
            Kind::System => "system",
            Kind::Requirement => "requirement",
            Kind::Adr => "adr",
            Kind::Goal => "goal",
            Kind::Nfr => "nfr",
            Kind::Quality => "quality",
            Kind::Constraint => "constraint",
            Kind::Business => "business",
            Kind::Buc => "buc",
            Kind::Flow => "flow",
            Kind::Step => "step",
            Kind::UseCase => "usecase",
            Kind::Screen => "screen",
            Kind::Field => "field",
            Kind::Event => "event",
            Kind::Entity => "entity",
            Kind::Api => "api",
            Kind::Dto => "dto",
            Kind::Timer => "timer",
            Kind::Medium => "medium",
            Kind::Permission => "permission",
            Kind::Variation => "variation",
            Kind::Condition => "condition",
        }
    }

    /// The kind whose `name` is `name`, if any.
    pub fn from_name(name: &str) -> Option<Kind> {
        Some(match name {
            "actor" => Kind::Actor,
            "extsystem" => Kind::ExtSystem,
            "system" => Kind::System,
            "requirement" => Kind::Requirement,
            "adr" => Kind::Adr,
            "goal" => Kind::Goal,
            "nfr" => Kind::Nfr,
            "quality" => Kind::Quality,
            "constraint" => Kind::Constraint,
            "business" => Kind::Business,
            "buc" => Kind::Buc,
            "flow" => Kind::Flow,
            "step" => Kind::Step,
            "usecase" => Kind::UseCase,
            "screen" => Kind::Screen,
            "field" => Kind::Field,
            "event" => Kind::Event,
            "entity" => Kind::Entity,
            "api" => Kind::Api,
            "dto" => Kind::Dto,
            "timer" => Kind::Timer,
            "medium" => Kind::Medium,
            "permission" => Kind::Permission,
            "variation" => Kind::Variation,
            "condition" => Kind::Condition,
            _ => return None,
        })
    }
}

// ── Column type ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum ColType {
    Int,
    String,
    Money,
    DateTime,
    Date,
    Bool,
    Decimal,
    /// `Enum(active "販売中", discontinued)`: an inline value set, each value with an optional
    /// label. With `transitions` it is a state axis.
    Enum(Vec<EnumValue>),
    /// `PaymentMethod`: a variation id in type position. Resolved at model build.
    Named(std::string::String),
}

/// One value of an inline `Enum`: `paid "支払済"` or `paid`.
#[derive(Debug, Clone, PartialEq)]
pub struct EnumValue {
    pub value: std::string::String,
    pub label: Option<std::string::String>,
}

/// One value of a `variation` declaration: `cash "Cash"`.
#[derive(Debug, Clone, PartialEq)]
pub struct VariationValue {
    pub value: std::string::String,
    pub label: Option<std::string::String>,
    pub span: Span,
}

// ── Column annotation ────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum Annotation {
    /// `@pk`
    Pk,
    /// `@pk(a, b)`
    PkComposite(Vec<std::string::String>),
    /// `@unique`
    Unique,
    /// `@unique(a, b)`
    UniqueComposite(Vec<std::string::String>),
    /// `@index`
    Index,
    /// `@index(a, b)`
    IndexComposite(Vec<std::string::String>),
    /// `@check(expr)`
    Check(ColumnExpr),
    /// `@range(1..100)`: each bound a number as written, `None` for `*`.
    Range {
        min: Option<std::string::String>,
        max: Option<std::string::String>,
    },
    /// `@format(email)`
    Format(std::string::String),
    /// `@null`
    Null,
    /// `@default(value)`: `quoted` when the value was written as a string, `@default("x")`.
    Default {
        value: std::string::String,
        quoted: bool,
    },
    /// `@label("...")`
    Label(std::string::String),
    /// `@soft_delete`
    SoftDelete,
    /// `@history`
    History,
    /// `@tenant`
    Tenant,
    /// `@personal`: the column holds personal data.
    Personal,
    /// `@secret`: the column holds a credential.
    Secret,
    /// `@derived(expr)`
    Derived(ColumnExpr),
    /// `@end(a, b)`: values of a lifecycle `Enum` column a row may stay at for good.
    End(Vec<std::string::String>),
    /// `@default(now())` / `@default(uuid())`: a default the database computes, by function.
    DefaultCall(std::string::String),
    /// `@generated(identity | uuid | ulid)`: how a key's value is made.
    Generated(std::string::String),
    /// `@on_update(now())`: the value a row's update writes, by function.
    OnUpdate(std::string::String),
    /// `@version`: the row's version for optimistic locking.
    Version,
}

/// An argument of a column type: `255` in `String(255)`, `1..50` in `String(1..50)`, `tz` in
/// `DateTime(tz)`.
#[derive(Debug, Clone, PartialEq)]
pub enum TypeArg {
    Int(std::string::String),
    /// The upper bound is `None` for `*`.
    Range(std::string::String, Option<std::string::String>),
    Ident(std::string::String),
}

// ── Column definition ────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: std::string::String,
    pub col_type: ColType,
    /// `(255)` in `String(255)`, `(10, 2)` in `Decimal(10, 2)`; empty without parentheses.
    pub type_args: Vec<TypeArg>,
    pub annotations: Vec<Annotation>,
    pub span: Span,
}

// ── Instance declaration ─────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RequirementMetadata {
    pub priority: Option<std::string::String>,
    pub sources: Vec<std::string::String>,
    pub stakeholders: Vec<std::string::String>,
    pub owner: Option<std::string::String>,
    pub acceptance_criteria: Vec<std::string::String>,
    pub status: Option<std::string::String>,
    pub risk: Option<std::string::String>,
    pub rationale: Option<std::string::String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AdrMetadata {
    pub status: Option<std::string::String>,
    pub context: Vec<std::string::String>,
    pub decision: Option<std::string::String>,
    pub consequences: Vec<std::string::String>,
    pub accepted_options: Vec<std::string::String>,
    pub rejected_options: Vec<std::string::String>,
    pub reasons: Vec<std::string::String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ApiMetadata {
    pub method: Option<std::string::String>,
    pub path: Option<std::string::String>,
    pub idempotency: Option<std::string::String>,
    pub mode: Option<std::string::String>,
    pub auth_scheme: Option<std::string::String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NfrMetadata {
    pub metric: Option<std::string::String>,
    /// `goal` only.
    pub baseline: Option<std::string::String>,
    pub target: Option<std::string::String>,
    pub window: Option<std::string::String>,
    pub slo: Option<std::string::String>,
    pub availability: Option<std::string::String>,
    pub resilience: Option<std::string::String>,
    pub audit: Option<std::string::String>,
    pub logging: Option<std::string::String>,
    pub retention: Option<std::string::String>,
    pub privacy: Option<std::string::String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FieldMetadata {
    pub access: Option<std::string::String>,
    pub required: Option<bool>,
    pub source: Option<std::string::String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UseCaseMetadata {
    pub preconditions: Vec<std::string::String>,
    pub postconditions: Vec<std::string::String>,
    pub guards: Vec<std::string::String>,
    pub alternatives: Vec<std::string::String>,
    pub errors: Vec<std::string::String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InstanceDecl {
    pub kind: Kind,
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    /// The clauses of the requirement group, which the parser accepts on a declaration of any kind.
    pub requirement: RequirementMetadata,
    /// The clauses of the adr group, which the parser accepts on a declaration of any kind.
    pub adr: AdrMetadata,
    /// The clauses of the api group, which the parser accepts on a declaration of any kind.
    pub api: ApiMetadata,
    /// The clauses of the nfr group, which the parser accepts on a declaration of any kind.
    pub nfr: NfrMetadata,
    /// The clauses of the field group, which the parser accepts on a declaration of any kind.
    pub field: FieldMetadata,
    /// The clauses of the usecase group, which the parser accepts on a declaration of any kind.
    pub usecase: UseCaseMetadata,
    /// `table "orders"`: an entity's physical table name.
    pub table: Option<std::string::String>,
    /// `rows 1000000`: an entity's expected row count, as written.
    pub rows: Option<std::string::String>,
    /// `(clause keyword, value)` for each metadata value (and the description) written as a
    /// bare token rather than a quoted string, so `fmt` writes it back the same way.
    pub bare_values: Vec<(std::string::String, std::string::String)>,
    /// Non-empty only for `entity` declarations.
    /// DTO declarations also reuse this column shape for contract fields.
    pub columns: Vec<Column>,
    /// Non-empty only for `variation` declarations.
    pub variation_values: Vec<VariationValue>,
    /// `@per(Parent)` before an entity's body: each `Parent` row has one row of this entity
    /// from the start, joined 1:1 (`analysis::per` expands it). `None` on every other kind.
    pub per: Option<QRef>,
    pub span: Span,
}

// ── Qualified reference ──────────────────────────────────────────────────────

/// A reference to a declared element, optionally qualified by kind.
///
/// Plain:   `Customer` or `a.Customer`  → `kind_qualifier = None`
/// Typed:   `usecase::Browse`            → `kind_qualifier = Some(Kind::UseCase)`
#[derive(Debug, Clone, PartialEq)]
pub struct QRef {
    /// Present when the reference uses the `kind::Id` syntax.
    pub kind_qualifier: Option<Kind>,
    /// Namespace segments plus the final identifier name.
    /// For typed references this is always a single element.
    pub parts: Vec<std::string::String>,
    pub span: Span,
}

// ── Comparison expressions ───────────────────────────────────────────────────

/// Comparison operator used in comparison expressions (e.g. `stock < selling`).
#[derive(Debug, Clone, PartialEq)]
pub enum CmpOp {
    Lt, // <
    Gt, // >
    Le, // <=
    Ge, // >=
    Eq, // ==
    Ne, // !=
    /// `col in (a, b)`: the right-hand side is `Operand::Values`.
    In,
    /// `col not in (a, b)`: the right-hand side is `Operand::Values`.
    NotIn,
}

impl CmpOp {
    /// Returns the canonical operator symbol string (used for axis key generation).
    pub fn as_str(&self) -> &'static str {
        match self {
            CmpOp::Lt => "<",
            CmpOp::Gt => ">",
            CmpOp::Le => "<=",
            CmpOp::Ge => ">=",
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::In => "in",
            CmpOp::NotIn => "not in",
        }
    }

    /// `in` or `not in`, whose right-hand side is a list of values.
    pub fn is_membership(&self) -> bool {
        matches!(self, CmpOp::In | CmpOp::NotIn)
    }
}

/// One operand in a comparison expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Operand {
    /// A bare identifier referencing a column (e.g. `stock`, `expired_at`).
    Column(std::string::String),
    /// An entity-qualified column reference (e.g. `Order.status`).
    QualifiedColumn(QualifiedColumnRef),
    /// `given(Entity.column)`: the value the caller gives the column in the call a condition
    /// guards. The parser reports it anywhere but in a comparison of `holds(...)`.
    Given(QualifiedColumnRef),
    /// An integer literal (stored as string to avoid lossy conversion).
    IntLit(std::string::String),
    /// The built-in temporal reference `now`.
    Now,
    /// The values after `in` / `not in`, as written: bare words or integer literals. The
    /// parser builds it only on the right of `CmpOp::In` / `CmpOp::NotIn`, never empty.
    Values(Vec<std::string::String>),
    /// `days(14)`: a length of time. The parser builds it only as the amount of an [`Offset`].
    Duration(DurationLit),
    /// `sum(Line.amount, ..)` or `count(Line, ..)`. The parser reports it anywhere but in a
    /// comparison of `required`, `holds`, or the `.then` of an `invariant`.
    Tally(Box<TallyCall>),
}

/// `sum(Line.amount, Line.side == debit)`: a column of the linked rows that meet the conditions,
/// added up. `count(Line, Line.side == debit)`: those rows, counted.
#[derive(Debug, Clone, PartialEq)]
pub struct TallyCall {
    pub entity: QRef,
    /// The column a `sum` adds up; `None` for a `count`.
    pub column: Option<std::string::String>,
    /// Comparisons with no tally in them.
    pub conditions: Vec<Comparison>,
    pub span: Span,
}

impl TallyCall {
    /// The word it is written with.
    pub fn word(&self) -> &'static str {
        match self.column {
            Some(_) => "sum",
            None => "count",
        }
    }
}

/// `days(14)`, `hours(4)`, `minutes(10)`.
#[derive(Debug, Clone, PartialEq)]
pub struct DurationLit {
    /// The number as written.
    pub count: std::string::String,
    /// The unit as written. The parser reports one that `unit` does not know.
    pub name: std::string::String,
}

impl DurationLit {
    pub fn unit(&self) -> Option<TimeUnit> {
        TimeUnit::from_name(&self.name)
    }
}

/// The unit of a [`DurationLit`]. A month is none: its length depends on the month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimeUnit {
    Days,
    Hours,
    Minutes,
}

impl TimeUnit {
    /// The name the DSL writes it by.
    pub fn as_str(self) -> &'static str {
        match self {
            TimeUnit::Days => "days",
            TimeUnit::Hours => "hours",
            TimeUnit::Minutes => "minutes",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [TimeUnit::Days, TimeUnit::Hours, TimeUnit::Minutes]
            .into_iter()
            .find(|unit| unit.as_str() == name)
    }

    /// How many minutes one of it is. A day is 24 hours.
    pub fn minutes(self) -> i64 {
        match self {
            TimeUnit::Days => 24 * 60,
            TimeUnit::Hours => 60,
            TimeUnit::Minutes => 1,
        }
    }
}

/// A column reference qualified by an entity id.
///
/// This is intentionally separate from `QRef`: the entity portion resolves to a
/// declared entity, while `column` resolves inside that entity's column list.
#[derive(Debug, Clone, PartialEq)]
pub struct QualifiedColumnRef {
    pub entity: QRef,
    pub column: std::string::String,
    pub span: Span,
}

/// A single comparison expression, e.g. `stock < selling` or `expired_at < now`.
/// Represents one boolean proposition whose truth value drives the comparison axis.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    pub lhs: Operand,
    pub op: CmpOp,
    pub rhs: Operand,
    /// `+ k` or `- k` after the right operand: `Counter.n == Counter.n + 1`,
    /// `Product.stock == Product.stock - Line.qty`, or `Loan.due_on == now + days(14)`. The parser
    /// keeps it only in the second argument of `sets` and reports it anywhere else.
    pub offset: Option<Box<Offset>>,
    pub span: Span,
}

/// `+ k` / `- k` after a comparison's right operand.
#[derive(Debug, Clone, PartialEq)]
pub struct Offset {
    /// `ArithOp::Add` or `ArithOp::Sub`; the parser admits nothing else.
    pub op: ArithOp,
    /// `Operand::IntLit`, `Operand::QualifiedColumn` or `Operand::Duration`; the parser admits
    /// nothing else.
    pub amount: Operand,
    pub span: Span,
}

/// Expression node for comparisons and logical combinations.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A comparison predicate, e.g. `stock < selling`.
    Cmp(Comparison),
    /// Logical AND: `a and b` or `/\ a b` (TLA alias).
    And(Box<Expr>, Box<Expr>),
    /// Logical OR: `a or b` or `\/ a b` (TLA alias).
    Or(Box<Expr>, Box<Expr>),
    /// Logical NOT: `not a` or `~ a` (TLA alias).
    Not(Box<Expr>),
    /// A row's run or raised mark: `Door.in_run(Open)`, `Door.in_run(Open, 1)`,
    /// `Claim.raised(EvPaid)`. The parser reads it only as a rule's argument; the analysis
    /// accepts it only in a `.lemma()` rule.
    Mark(MarkCall),
}

/// `Entity.in_run(UseCase)`, `Entity.in_run(UseCase, k)`, or `Entity.raised(Event)`.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkCall {
    pub entity: QRef,
    pub mark: MarkKind,
    pub span: Span,
}

/// Which mark a `MarkCall` reads.
#[derive(Debug, Clone, PartialEq)]
pub enum MarkKind {
    /// `in_run(UseCase)`: some step of the split use case is in progress on the row;
    /// `in_run(UseCase, k)`: the row's run has done step `k` and not the next. `step` is the
    /// `k` as written.
    InRun {
        usecase: QRef,
        step: Option<std::string::String>,
    },
    /// `raised(Event)`: the row raised the event.
    Raised { event: QRef },
}

impl MarkCall {
    /// The method name as written: `in_run` or `raised`.
    pub fn method(&self) -> &'static str {
        match self.mark {
            MarkKind::InRun { .. } => "in_run",
            MarkKind::Raised { .. } => "raised",
        }
    }
}

/// The expression of a `@check(...)` or `@derived(...)` column annotation.
#[derive(Debug, Clone, PartialEq)]
pub enum ColumnExpr {
    Logical(Expr),
    /// One binary operation over a column or an integer, `total - discount`, or over a column and
    /// a length of time, `delivered_at + days(30)`.
    Arith(Arith),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arith {
    /// `Operand::Column` or `Operand::IntLit`; the parser admits nothing else.
    pub lhs: Operand,
    pub op: ArithOp,
    /// As `lhs`, or `Operand::Duration`.
    pub rhs: Operand,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArithOp {
    Add,
    Sub,
    Mul,
}

impl ArithOp {
    pub fn as_str(&self) -> &'static str {
        match self {
            ArithOp::Add => "+",
            ArithOp::Sub => "-",
            ArithOp::Mul => "*",
        }
    }
}

// ── Predicate call ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct PredicateCall {
    pub name: std::string::String,
    pub args: Vec<PredicateArg>,
    /// `.when(...).then(...)` のようなチェーン呼び出しリスト。
    pub chain: Vec<ChainCall>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PredicateArg {
    Ref(QRef),
    Lit(std::string::String),
    /// Comparison or logical expression (e.g. `stock < selling`, `status == cancelled`).
    Expr(Expr),
    /// State transition arms: `pending -> paid`, or `(pending, held) -> paid` for one arm
    /// per source. `from` holds one source per arm, as written, never empty.
    Transition {
        from: Vec<std::string::String>,
        to: std::string::String,
    },
    /// Cardinality literal: `N:1`, `1:N`, `1:1`, `N:M`.
    Card(std::string::String),
    /// A bare integer, as written: the `3` of `.at_most(3, ...)`, the `2` of `.counted(2)`.
    Int(std::string::String),
    /// `{A, B}`, the last argument of `.along(..)`: sibling entities, each joined from the
    /// entity before the brace. Never empty.
    Branches(Vec<QRef>),
}

// ── Chain call ────────────────────────────────────────────────────────────────

/// チェーン呼び出し: `predicate(E).method(args...)` の `.method(args...)` 部分。
/// `invariant(E).when(status == delivered).then(delivered_at == present)` のような
/// メソッドチェーン表現で使用する。
#[derive(Debug, Clone, PartialEq)]
pub struct ChainCall {
    pub name: std::string::String,
    pub args: Vec<PredicateArg>,
    pub span: Span,
}

// ── Temporal property declarations ───────────────────────────────────────────

/// A temporal formula used in `property` declarations.
#[derive(Debug, Clone, PartialEq)]
pub enum AstTemporalFormula {
    Always(Expr),
    Eventually(Expr),
    LeadsTo {
        antecedent: Expr,
        consequent: Expr,
    },
    /// `can_reach(p)`: from every reachable state with the instance present, some path that
    /// keeps it present reaches `p` (CTL `AG (present => E[present U (present /\ p)])`).
    CanReach(Expr),
    /// `stable(p)`: once `p` holds it keeps holding while the instance is present.
    Stable(Expr),
    /// `unchanged(E.col, ..)` and the `.when(p)` written directly after it: while `p` holds
    /// a step leaves the columns as they are. `None` without `.when`, which is `p` true.
    Unchanged {
        columns: Vec<Operand>,
        when: Option<Expr>,
    },
    /// `precedes(p, q)`: `q` holds only in a state where `p` holds or held before.
    Precedes {
        first: Expr,
        then: Expr,
    },
}

impl AstTemporalFormula {
    /// The state predicates of the formula, left to right.
    pub fn exprs(&self) -> Vec<&Expr> {
        match self {
            AstTemporalFormula::Always(e)
            | AstTemporalFormula::Eventually(e)
            | AstTemporalFormula::Stable(e)
            | AstTemporalFormula::CanReach(e) => vec![e],
            AstTemporalFormula::LeadsTo {
                antecedent: a,
                consequent: b,
            }
            | AstTemporalFormula::Precedes { first: a, then: b } => vec![a, b],
            AstTemporalFormula::Unchanged { when, .. } => when.iter().collect(),
        }
    }
}

/// A `property` declaration binding a temporal formula to an id/label.
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyDecl {
    pub id: std::string::String,
    /// Optional display label; omitted in `property Id <formula>`.
    pub label: Option<std::string::String>,
    pub formula: AstTemporalFormula,
    /// `.fair(UseCase, ...)`, `.along(A, B, ..)`, `.role(role)` and `.global()` after the
    /// formula; the semantic layer rejects any other method.
    pub chain: Vec<ChainCall>,
    pub span: Span,
}

// ── Top-level item ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum Item {
    Module(DottedName, Span),
    Import(ImportDecl),
    Instance(InstanceDecl),
    Predicate(PredicateCall),
    Property(PropertyDecl),
}

// ── Full AST ─────────────────────────────────────────────────────────────────

/// A `//` or `/* */` comment, in source order. The parser skips comments; the formatter
/// puts each one back next to the line it annotated.
#[derive(Debug, Clone, PartialEq)]
pub struct Comment {
    pub span: Span,
    /// Code precedes the comment on its line (`actor A "a" // note`).
    pub trailing: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ast {
    pub items: Vec<Item>,
    pub comments: Vec<Comment>,
    pub source: std::string::String,
}
