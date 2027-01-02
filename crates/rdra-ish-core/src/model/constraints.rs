use super::comparison::{CmpOpModel, CmpRhs, ComparisonProp};
use super::effects::EffectValue;
use super::foreign_key::FkId;
use super::keys::{EntityKey, EventKey, UseCaseKey};

/// One condition of a single-entity rule, on a column of the rule's entity.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EntityCondition {
    /// `column == value`.
    Equals {
        column: std::string::String,
        value: EffectValue,
    },
    /// A typed comparison such as `total > 0` or `status != paid`.
    Comparison(ComparisonProp),
}

impl EntityCondition {
    /// The compared column.
    pub fn column(&self) -> &str {
        match self {
            Self::Equals { column, .. } => column,
            Self::Comparison(prop) => &prop.lhs_column,
        }
    }

    /// The conditions as written, joined by commas: `status == open, total > 0`.
    pub fn display_all(conditions: &[Self]) -> std::string::String {
        let shown: Vec<_> = conditions
            .iter()
            .map(|c| match c {
                Self::Equals { column, value } => format!("{column} == {}", value.literal()),
                Self::Comparison(prop) => prop.display(),
            })
            .collect();
        shown.join(", ")
    }

    /// The `column == value` conditions of `conditions`, in order.
    pub fn equals(conditions: &[Self]) -> impl Iterator<Item = (&str, &EffectValue)> {
        conditions.iter().filter_map(|c| match c {
            Self::Equals { column, value } => Some((column.as_str(), value)),
            Self::Comparison(_) => None,
        })
    }

    /// The comparisons of `conditions`, in order.
    pub fn comparisons(conditions: &[Self]) -> impl Iterator<Item = &ComparisonProp> {
        conditions.iter().filter_map(|c| match c {
            Self::Comparison(prop) => Some(prop),
            Self::Equals { .. } => None,
        })
    }
}

/// A `forbidden`, `required` or `exclusive` rule on one entity. Which one it is follows from
/// the model list that holds it:
/// - `forbidden(Entity, ...)`: a reached state where every condition holds is a violation.
/// - `required(Entity, ...)`: a reached state where some condition fails is a violation.
/// - `exclusive(Entity, ...)`: a reached state where two or more conditions hold is a violation.
#[derive(Debug, Clone)]
pub struct EntityRule {
    pub entity: EntityKey,
    pub conditions: Vec<EntityCondition>,

    /// Source site of the predicate/declaration that produced this fact.
    pub site: Option<crate::location::LocatedSpan>,

    /// `.label("...")`: the rule in the author's words, for the rule table and violations.
    pub label: Option<std::string::String>,
}

impl EntityRule {
    /// The `column == value` conditions, in order.
    pub fn equals(&self) -> impl Iterator<Item = (&str, &EffectValue)> {
        EntityCondition::equals(&self.conditions)
    }

    /// The comparisons, in order.
    pub fn comparisons(&self) -> impl Iterator<Item = &ComparisonProp> {
        EntityCondition::comparisons(&self.conditions)
    }
}

/// `invariant(Entity).when(...).then(...)`: in a reached state where every guard holds, every
/// required condition holds too.
#[derive(Debug, Clone)]
pub struct EntityInvariant {
    pub entity: EntityKey,
    pub guards: Vec<EntityCondition>,
    pub requireds: Vec<EntityCondition>,

    /// Source site of the predicate/declaration that produced this fact.
    pub site: Option<crate::location::LocatedSpan>,

    /// `.label("...")`: the rule in the author's words, for the rule table and violations.
    pub label: Option<std::string::String>,
}

/// A column reference resolved to a concrete entity and one of its columns.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct QualifiedModelColumnRef {
    pub entity: EntityKey,
    pub column: std::string::String,
    /// Written `given(Entity.column)`: the value the caller gives the column in the call, not
    /// the one the row holds before it. Only a `holds` comparison writes it.
    pub given: bool,
}

impl QualifiedModelColumnRef {
    /// The reference as written: `Entity.column`, or `given(Entity.column)`.
    pub fn display(&self, model: &super::SemanticModel) -> std::string::String {
        let name = format!("{}.{}", model.entities[self.entity].id, self.column);
        match self.given {
            true => format!("given({name})"),
            false => name,
        }
    }
}

/// Right-hand side of a cross-entity comparison.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CrossCmpRhs {
    /// Column reference on the same or another entity.
    Column(QualifiedModelColumnRef),
    /// Integer literal.
    IntLit(i64),
    /// Built-in temporal reference `now`.
    Now,
    /// A value of the left-hand column's type (`Order.status != paid`).
    Value(EffectValue),
    /// The values of `in` / `not in` (`Order.status in (open, paid)`).
    Values(Vec<EffectValue>),
}

/// A comparison proposition that may reference columns on multiple entities.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CrossComparisonProp {
    pub lhs: QualifiedModelColumnRef,
    pub op: CmpOpModel,
    pub rhs: CrossCmpRhs,
}

/// One condition inside a cross-entity constraint.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CrossEntityCondition {
    /// `Entity.column == value`, written as `Entity.column == value`.
    Equals {
        column: QualifiedModelColumnRef,
        value: EffectValue,
    },
    /// A typed comparison expression such as `Order.total > Payment.amount`.
    Comparison(CrossComparisonProp),
    /// A row's run or raised mark (`Door.in_run(Open)`, `Claim.raised(EvPaid)`), which only a
    /// `.lemma()` rule reads.
    Mark { entity: EntityKey, mark: RowMark },
    /// A bare entity in a `holds` body (`holds(Free, Seat).none(..)`): the body reads a row of
    /// it and says nothing of the row's columns.
    Row { entity: EntityKey },
}

impl CrossEntityCondition {
    /// The columns the condition compares, the left one first.
    pub fn columns(&self) -> impl Iterator<Item = &QualifiedModelColumnRef> {
        let (left, right) = match self {
            CrossEntityCondition::Equals { column, .. } => (Some(column), None),
            CrossEntityCondition::Comparison(prop) => match &prop.rhs {
                CrossCmpRhs::Column(c) => (Some(&prop.lhs), Some(c)),
                _ => (Some(&prop.lhs), None),
            },
            CrossEntityCondition::Mark { .. } | CrossEntityCondition::Row { .. } => (None, None),
        };
        left.into_iter().chain(right)
    }

    /// The `@version` column that `E.version == given(E.version)` compares with the version the
    /// caller last saw. The caller may always give the one the row holds, so the comparison
    /// keeps no step from running: it only refuses a call that saw an older row.
    pub fn seen_version(&self, model: &super::SemanticModel) -> Option<&QualifiedModelColumnRef> {
        let CrossEntityCondition::Comparison(CrossComparisonProp {
            lhs,
            op: CmpOpModel::Eq,
            rhs: CrossCmpRhs::Column(rhs),
        }) = self
        else {
            return None;
        };
        let one = (lhs.entity, &lhs.column) == (rhs.entity, &rhs.column) && lhs.given != rhs.given;
        let mut columns = model.entities[lhs.entity].columns.iter();
        (one && columns.any(|c| c.is_version && c.name == lhs.column)).then_some(lhs)
    }

    /// The condition as a rule of `entity` alone reads it, or `None` when it names another
    /// entity, reads a mark, or reads what a caller gives.
    pub fn on_entity(&self, entity: EntityKey) -> Option<EntityCondition> {
        if self.columns().any(|c| c.given) {
            return None;
        }
        match self {
            CrossEntityCondition::Equals { column, value } if column.entity == entity => {
                Some(EntityCondition::Equals {
                    column: column.column.clone(),
                    value: value.clone(),
                })
            }
            CrossEntityCondition::Comparison(prop) if prop.lhs.entity == entity => {
                let rhs = match &prop.rhs {
                    CrossCmpRhs::Column(c) if c.entity == entity => {
                        CmpRhs::Column(c.column.clone())
                    }
                    CrossCmpRhs::Column(_) => return None,
                    CrossCmpRhs::IntLit(n) => CmpRhs::IntLit(*n),
                    CrossCmpRhs::Now => CmpRhs::Now,
                    CrossCmpRhs::Value(v) => CmpRhs::Value(v.clone()),
                    CrossCmpRhs::Values(vs) => CmpRhs::Values(vs.clone()),
                };
                Some(EntityCondition::Comparison(ComparisonProp {
                    lhs_column: prop.lhs.column.clone(),
                    op: prop.op,
                    rhs,
                }))
            }
            _ => None,
        }
    }
}

/// The mark a `CrossEntityCondition::Mark` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowMark {
    /// `in_run(UseCase)`: some step of the split use case is in progress on the row, its run
    /// mark not `none`; `in_run(UseCase, k)`: the mark is `k`, the row's run has done step
    /// `k` and not the next.
    InRun {
        usecase: UseCaseKey,
        step: Option<u8>,
    },
    /// `raised(Event)`: the row's latch for the event is set.
    Raised { event: EventKey },
}

impl RowMark {
    /// The mark as written on `entity`: `Door.in_run(Open)`, `Door.in_run(Open, 1)`,
    /// `Claim.raised(EvPaid)`.
    pub fn display(&self, model: &super::SemanticModel, entity: EntityKey) -> String {
        let e = &model.entities[entity].id;
        match self {
            RowMark::InRun { usecase, step } => {
                let uc = &model.use_cases[*usecase].id;
                match step {
                    Some(k) => format!("{e}.in_run({uc}, {k})"),
                    None => format!("{e}.in_run({uc})"),
                }
            }
            RowMark::Raised { event } => format!("{e}.raised({})", model.events[*event].id),
        }
    }
}

/// How a cross-entity constraint should choose entity combinations to evaluate.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CrossConstraintScope {
    /// Evaluate the cross-product of each participating entity's reached patterns.
    GlobalProduct,
    /// `.along(A, B, ..)`: only instances connected by the keys between neighbours.
    RelationPath {
        path: Vec<EntityKey>,
        /// `.along(A, B, {C, D})`, in a `holds` body only: the last `branches` entities of
        /// `path` are the braced siblings, each joined from the entity before the brace. 0 on
        /// a path with no brace or a brace of one entity; otherwise at least 2, after at
        /// least one entity.
        branches: usize,
        /// `.role(role)`: on a hop that two keys join, the one with this role.
        by: Vec<String>,
        /// The key of each hop of [`along_hops`], in its order. `None` when no key joins the
        /// hop's entities, or when the hop is ambiguous (reported as `AmbiguousOwnerLink`).
        links: Vec<Option<FkId>>,
    },
}

/// The hops of an `.along` path of `len` entities whose last `branches` are braced siblings:
/// for each entity after the first, the index of the entity it joins from (the one before it,
/// or for a sibling the one before the brace) and its own index. On a path with no brace,
/// `(i, i + 1)`.
pub fn along_hops(len: usize, branches: usize) -> impl Iterator<Item = (usize, usize)> {
    let fork = len.saturating_sub(branches + 1);
    (1..len).map(move |i| {
        (
            if branches > 0 && i > fork {
                fork
            } else {
                i - 1
            },
            i,
        )
    })
}

/// The entities from path entity `from` to path entity `to` of an `.along` path of `len`
/// entities whose last `branches` are braced siblings, both ends included, with the hop index
/// (into [`along_hops`] and `links`) of each step.
pub fn along_route(
    len: usize,
    branches: usize,
    from: usize,
    to: usize,
) -> (Vec<usize>, Vec<usize>) {
    let parent: Vec<usize> = std::iter::once(0)
        .chain(along_hops(len, branches).map(|(p, _)| p))
        .collect();
    let up = |mut i: usize| {
        let mut chain = vec![i];
        while i > 0 {
            i = parent[i];
            chain.push(i);
        }
        chain
    };
    let (mut a, mut b) = (up(from), up(to));
    while a.len() > 1 && b.len() > 1 && a[a.len() - 2] == b[b.len() - 2] {
        a.pop();
        b.pop();
    }
    // `a` and `b` now end at their lowest common entity; the route runs up `a` and down `b`.
    b.pop();
    let rows: Vec<usize> = a.iter().copied().chain(b.iter().rev().copied()).collect();
    let hops = rows.windows(2).map(|w| w[0].max(w[1]) - 1).collect();
    (rows, hops)
}

/// `forbidden(EntityA, EntityB, ...)`.
#[derive(Debug, Clone)]
pub struct CrossForbiddenConstraint {
    pub scope: Vec<EntityKey>,
    pub scope_semantics: CrossConstraintScope,
    /// `.global()`: the rule is meant for every combination of rows, though keys relate them.
    pub global: bool,
    pub conditions: Vec<CrossEntityCondition>,

    /// Source site of the predicate/declaration that produced this fact.
    pub site: Option<crate::location::LocatedSpan>,

    /// `.label("...")`: the rule in the author's words, for the rule table and violations.
    pub label: Option<std::string::String>,
}

/// `invariant(EntityA, EntityB).when(...).then(...)`.
#[derive(Debug, Clone)]
pub struct CrossEntityInvariant {
    pub scope: Vec<EntityKey>,
    pub scope_semantics: CrossConstraintScope,
    /// `.global()`: the rule is meant for every combination of rows, though keys relate them.
    pub global: bool,
    pub guards: Vec<CrossEntityCondition>,
    pub requireds: Vec<CrossEntityCondition>,

    /// Source site of the predicate/declaration that produced this fact.
    pub site: Option<crate::location::LocatedSpan>,

    /// `.label("...")`: the rule in the author's words, for the rule table and violations.
    pub label: Option<std::string::String>,
}

/// `after(UseCase).assert(...)` で宣言される時相アンカー制約。
#[derive(Debug, Clone)]
pub struct TemporalAssertion {
    pub anchor: UseCaseKey,
    pub scope: Vec<EntityKey>,
    pub requireds: Vec<CrossEntityCondition>,

    /// Source site of the predicate/declaration that produced this fact.
    pub site: Option<crate::location::LocatedSpan>,

    /// `.label("...")`: the rule in the author's words, for the rule table and violations.
    pub label: Option<std::string::String>,
}

/// to-many 関連先に対する量化制約。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuantifierKind {
    Has,
    None,
    /// `.at_most(n, ..)`, `.at_least(n, ..)`, `.exactly(n, ..)`: the linked rows that match,
    /// counted and compared with `n`. The analysis gives `at_most` and `exactly` an `n` of 1
    /// or more and `at_least` one of 2 or more; the other forms are `.has` or `.none`.
    Count {
        bound: CountBound,
        n: u8,
    },
    /// `sum(..)` or `count(..)` in a comparison: a total over the linked rows, compared.
    Tally(TallyCmp),
}

/// `rows op than`, with the tally on the left however it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TallyCmp {
    pub rows: TallyRows,
    pub op: super::CmpOpModel,
    pub than: TallyThan,
}

/// One `sum` or `count`. Its conditions are a run of the quantifier's `conditions`, so what
/// reads every condition of a quantifier reads those of its tallies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TallyRows {
    /// The column a `sum` adds up; `None` counts the rows.
    pub column: Option<std::string::String>,
    pub conditions: std::ops::Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TallyThan {
    /// Another total over rows of the same entity.
    Rows(TallyRows),
    Column(QualifiedModelColumnRef),
    Int(i64),
}

impl TallyCmp {
    pub fn sides(&self) -> impl Iterator<Item = &TallyRows> {
        let other = match &self.than {
            TallyThan::Rows(rows) => Some(rows),
            TallyThan::Column(_) | TallyThan::Int(_) => None,
        };
        std::iter::once(&self.rows).chain(other)
    }
}

impl TallyRows {
    pub fn word(&self) -> &'static str {
        match self.column {
            Some(_) => "sum",
            None => "count",
        }
    }
}

/// How a counted quantifier compares its count with `n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountBound {
    AtMost,
    AtLeast,
    Exactly,
}

impl QuantifierKind {
    /// The chain method that writes it: `has`, `none`, `at_most`, `at_least`, `exactly`.
    pub fn method(&self) -> &'static str {
        match self {
            QuantifierKind::Has => "has",
            QuantifierKind::None => "none",
            QuantifierKind::Count { bound, .. } => bound.method(),
            QuantifierKind::Tally(tally) => tally.rows.word(),
        }
    }

    /// The count argument a call writes before the related entity: `3, ` of
    /// `.at_most(3, Loan)`, and nothing for `.has` and `.none`.
    pub fn count_arg(&self) -> String {
        match self {
            QuantifierKind::Count { n, .. } => format!("{n}, "),
            QuantifierKind::Has | QuantifierKind::None | QuantifierKind::Tally(_) => String::new(),
        }
    }

    /// The chain method names of every quantifier.
    pub const METHODS: [&'static str; 5] = ["has", "none", "at_most", "at_least", "exactly"];
}

impl CountBound {
    pub fn method(self) -> &'static str {
        match self {
            CountBound::AtMost => "at_most",
            CountBound::AtLeast => "at_least",
            CountBound::Exactly => "exactly",
        }
    }

    pub fn of_method(method: &str) -> Option<CountBound> {
        Some(match method {
            "at_most" => CountBound::AtMost,
            "at_least" => CountBound::AtLeast,
            "exactly" => CountBound::Exactly,
            _ => return None,
        })
    }
}

/// How a counted row compares in a column with the body's own row of that entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerCmp {
    Same,
    Below,
    Above,
}

impl PeerCmp {
    /// Every chain call that compares the counted row with the body's own.
    pub const METHODS: &'static [&'static str] = &["same", "below", "above"];

    pub fn of(method: &str) -> Option<Self> {
        match method {
            "same" => Some(PeerCmp::Same),
            "below" => Some(PeerCmp::Below),
            "above" => Some(PeerCmp::Above),
            _ => None,
        }
    }

    pub fn method(self) -> &'static str {
        match self {
            PeerCmp::Same => "same",
            PeerCmp::Below => "below",
            PeerCmp::Above => "above",
        }
    }
}

/// One column of a `.same(col, ..)`, `.below(col)` or `.above(col)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerColumn {
    pub cmp: PeerCmp,
    pub column: String,
}

/// One `.has(...)` / `.none(...)` chain call: whether some, or no, row of `related` matches
/// `conditions`. The rows are the ones linked to the entity the chain hangs off. No
/// conditions (`.none(Related)`) asks whether any linked row exists.
#[derive(Debug, Clone)]
pub struct RelatedQuantifier {
    pub kind: QuantifierKind,
    pub related: EntityKey,
    pub conditions: Vec<CrossEntityCondition>,
    /// `.role(role)` after the call: the key a link to `related` follows where several could.
    pub by: Vec<String>,
    /// `.same(col, ..)`, `.below(col)` and `.above(col)` after the call: how the counted row,
    /// which is another row, compares in these columns with the row of `related` the body reads.
    pub peers: Vec<PeerColumn>,

    /// Source site of the chain call.
    pub site: Option<crate::location::LocatedSpan>,
}

/// `invariant(...).when(...).has/none(...)` で宣言される集計制約。
#[derive(Debug, Clone)]
pub struct QuantifierConstraint {
    pub anchor: EntityKey,
    pub guards: Vec<CrossEntityCondition>,
    pub quantifier: RelatedQuantifier,
    /// `.along(Anchor, .., Related)`: the path whose keys chain the counted rows to the
    /// anchor's, in place of the one-hop link. `GlobalProduct` when the rule has none.
    pub along: CrossConstraintScope,

    /// `.label("...")`: the rule in the author's words, for the rule table and violations.
    pub label: Option<std::string::String>,
}

/// Which rule a `.when(Cond)` or a `.lemma()` belongs to: an index into the model's list of
/// that kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleRef {
    Forbidden(usize),
    Invariant(usize),
    CrossForbidden(usize),
    CrossInvariant(usize),
    Quantifier(usize),
}

/// `.when(Cond)` on a `forbidden` or an `invariant`: the condition whose `holds` body joins
/// the rule's conditions, or its guards, once every predicate is read, since the body may
/// come later in the file than the rule (`analysis::constraint::resolve_rule_guards`).
#[derive(Debug, Clone)]
pub struct RuleGuard {
    pub rule: RuleRef,
    pub condition: super::ConditionKey,
    pub site: Option<crate::location::LocatedSpan>,
}

/// Atomic comparison over an entity column (equality or arithmetic).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporalAtom {
    /// The entity that owns `column`: the one written (`Order.status`), or the one entity
    /// with a column of that name.
    pub entity: EntityKey,
    pub column: std::string::String,
    pub op: super::comparison::CmpOpModel,
    pub rhs: TemporalRhs,
}

/// Right-hand side of a temporal atom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemporalRhs {
    /// Enum / Bool / null / present (and Int via EffectValue::Int).
    Value(EffectValue),
    /// The values of `in` / `not in` (`Order.status in (open, paid)`).
    Values(Vec<EffectValue>),
    /// Integer literal (`stock < 5`).
    IntLit(i64),
    /// Column reference (`stock < selling` or `Item.stock < Item.selling`).
    Column {
        entity: EntityKey,
        column: std::string::String,
    },
}

/// Boolean expression inside a temporal property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemporalExpr {
    Atom(TemporalAtom),
    Not(Box<TemporalExpr>),
    And(Box<TemporalExpr>, Box<TemporalExpr>),
    Or(Box<TemporalExpr>, Box<TemporalExpr>),
}

/// Path property mapped to TLA+ temporal operators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemporalFormula {
    /// `always(expr)` → `[]expr`
    Always(TemporalExpr),
    /// `eventually(expr)` → `<>expr`
    Eventually(TemporalExpr),
    /// `leads_to(p, q)` → `p ~> q`
    LeadsTo {
        antecedent: TemporalExpr,
        consequent: TemporalExpr,
    },
    /// `can_reach(expr)`: CTL `AG (present => E[present U (present /\ expr)])`, the path
    /// to `expr` keeping the instance present (D22), which no LTL formula states, so
    /// BFS decides it on the explored graph and the TLA+ export only names it.
    CanReach(TemporalExpr),
    /// `stable(p)` → `[][(present /\ p) => (present' => p')]_vars`
    Stable(TemporalExpr),
    /// `unchanged(E.col, ..).when(p)` → `[][(present /\ p) => (present' => col' = col)]_vars`;
    /// `when` is `None` without `.when`.
    Unchanged {
        columns: Vec<QualifiedModelColumnRef>,
        when: Option<TemporalExpr>,
    },
    /// `precedes(p, q)` → a latch `<P>_seen` set where `present /\ p` holds, and
    /// `[]((present /\ q) => <P>_seen)`
    Precedes {
        first: TemporalExpr,
        then: TemporalExpr,
    },
}

impl TemporalFormula {
    /// The state predicates of the formula, left to right.
    pub fn exprs(&self) -> Vec<&TemporalExpr> {
        match self {
            TemporalFormula::Always(e)
            | TemporalFormula::Eventually(e)
            | TemporalFormula::Stable(e)
            | TemporalFormula::CanReach(e) => vec![e],
            TemporalFormula::LeadsTo {
                antecedent: a,
                consequent: b,
            }
            | TemporalFormula::Precedes { first: a, then: b } => vec![a, b],
            TemporalFormula::Unchanged { when, .. } => when.iter().collect(),
        }
    }
}

/// `property Id "label"` with a temporal formula body.
#[derive(Debug, Clone)]
pub struct TemporalProperty {
    pub id: std::string::String,
    pub label: std::string::String,
    pub formula: TemporalFormula,
    /// The entities the formula's atoms read, in the order the atoms first read them.
    pub scope: Vec<EntityKey>,
    /// `.along(A, B, ..)`: the formula speaks only of rows its keys link, as on a
    /// multi-entity `invariant`. `GlobalProduct` without one.
    pub scope_semantics: CrossConstraintScope,
    /// `.global()`: the formula is meant for every combination of rows, though keys relate
    /// them.
    pub global: bool,
    /// `.fair(UC, ...)`: the use cases assumed weakly fair per instance they act on.
    pub fair: Vec<UseCaseKey>,
    /// `.present()` on `eventually` / `leads_to`: the goal holds only where every bound row
    /// is present, so deleting a row never meets it, whatever its base values.
    pub present_goal: bool,

    /// Source site of the predicate/declaration that produced this fact.
    pub site: Option<crate::location::LocatedSpan>,
}
