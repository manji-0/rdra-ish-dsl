use super::refs::ModelColumn;
pub use rdra_ish_syntax::ast::EnumValue;

/// 各要素（全て id: String, label: String を持つ最小構造）
#[derive(Debug, Clone)]
pub struct Actor {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct ExtSystem {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct System {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Requirement {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    pub priority: Option<std::string::String>,
    pub sources: Vec<std::string::String>,
    pub stakeholders: Vec<std::string::String>,
    pub owner: Option<std::string::String>,
    pub acceptance_criteria: Vec<std::string::String>,
    pub status: Option<std::string::String>,
    pub risk: Option<std::string::String>,
    pub rationale: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Adr {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    pub status: Option<std::string::String>,
    pub context: Vec<std::string::String>,
    pub decision: Option<std::string::String>,
    pub consequences: Vec<std::string::String>,
    pub accepted_options: Vec<std::string::String>,
    pub rejected_options: Vec<std::string::String>,
    pub reasons: Vec<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Goal {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    pub metric: Option<std::string::String>,
    pub baseline: Option<std::string::String>,
    pub target: Option<std::string::String>,
    pub window: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Nfr {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    pub metric: Option<std::string::String>,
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

#[derive(Debug, Clone)]
pub struct Quality {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Constraint {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    pub metric: Option<std::string::String>,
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

#[derive(Debug, Clone)]
pub struct Business {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Buc {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Flow {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Step {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct UseCase {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    pub preconditions: Vec<std::string::String>,
    pub postconditions: Vec<std::string::String>,
    pub guards: Vec<std::string::String>,
    pub alternatives: Vec<std::string::String>,
    pub errors: Vec<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Screen {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Field {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    pub access: Option<std::string::String>,
    pub required: Option<bool>,
    pub source: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Event {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Entity {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    pub columns: Vec<ModelColumn>,
    /// Primary key column names (single `@pk` or composite `@pk(a, b)`).
    pub primary_key: Vec<std::string::String>,
    pub unique_constraints: Vec<Vec<std::string::String>>,
    pub indexes: Vec<Vec<std::string::String>>,
    /// `table "orders"`: the physical table name; `None` is the entity id.
    pub table: Option<std::string::String>,
    /// `rows 1000000`: the rows the entity is expected to hold, which decides whether a
    /// read of it wants an index.
    pub rows: Option<u64>,
}

impl Entity {
    /// The name a schema gives the entity's table.
    pub fn table_name(&self) -> &str {
        self.table.as_deref().unwrap_or(&self.id)
    }
}

/// One value of one lifecycle column: a node `transitions` derives, never declared.
#[derive(Debug, Clone)]
pub struct State {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    pub entity: super::EntityKey,
    pub column: std::string::String,
    pub value: std::string::String,
}

#[derive(Debug, Clone)]
pub struct Api {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    pub method: Option<std::string::String>,
    pub path: Option<std::string::String>,
    pub idempotency: Option<std::string::String>,
    pub mode: Option<std::string::String>,
    pub auth_scheme: Option<std::string::String>,
}

impl Api {
    /// The names of the `{param}` segments of its path, in order, each once.
    pub fn path_params(&self) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        let mut rest = self.path.as_deref().unwrap_or_default();
        while let Some((_, after)) = rest.split_once('{') {
            let Some((name, tail)) = after.split_once('}') else {
                break;
            };
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
            rest = tail;
        }
        names
    }
}

/// A field that holds a list of another DTO: `lines: List(OrderLineRequest, 1..50)`.
#[derive(Debug, Clone)]
pub struct DtoList {
    pub name: std::string::String,
    /// Never a DTO that holds this one again.
    pub of: super::DtoKey,
    pub min: Option<u32>,
    pub max: Option<u32>,
    pub is_nullable: bool,
    pub label: Option<std::string::String>,
}

impl DtoList {
    /// `List(OrderLineRequest, 1..50)`.
    pub fn display(&self, model: &super::SemanticModel) -> std::string::String {
        let of = &model.dtos[self.of].id;
        match (self.min, self.max) {
            (None, None) => format!("List({of})"),
            (None, Some(max)) => format!("List({of}, {max})"),
            (Some(min), None) => format!("List({of}, {min}..*)"),
            (Some(min), Some(max)) => format!("List({of}, {min}..{max})"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Dto {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    pub fields: Vec<ModelColumn>,
    /// The fields that hold other DTOs, after `fields` wherever both are written.
    pub lists: Vec<DtoList>,
}

/// An RDRA 条件: a variation x state-model combination that selects a business rule.
#[derive(Debug, Clone)]
pub struct Condition {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    /// Set by `holds(Cond, cmp, ...)`. At most one per condition. `applies_to(Cond, UC)`
    /// compiles it to a guard on the use case's action.
    pub body: Option<HoldsBody>,
}

/// The comparisons of one `holds` predicate, an implicit conjunction, the `.has/.none`
/// quantifiers chained on it, and where it was written.
#[derive(Debug, Clone)]
pub struct HoldsBody {
    pub conds: Vec<crate::model::CrossEntityCondition>,
    pub quantifiers: Vec<crate::model::RelatedQuantifier>,
    /// `.role(role)` before any `.along`/`.has`/`.none`: the key that links an entity the body
    /// reads to another, where several could.
    pub by: Vec<String>,
    /// `.along(A, B, ..)`: the path whose keys join the body's rows to the rows the guarded
    /// use case binds, in place of the one-hop links. `GlobalProduct` when the body has none.
    pub along: crate::model::CrossConstraintScope,
    pub site: Option<crate::location::LocatedSpan>,
}

impl HoldsBody {
    /// Every condition the body reads: its comparisons, then those inside each quantifier.
    pub fn read_conditions(&self) -> impl Iterator<Item = &crate::model::CrossEntityCondition> {
        self.conds
            .iter()
            .chain(self.quantifiers.iter().flat_map(|q| q.conditions.iter()))
    }
}

#[derive(Debug, Clone)]
pub struct Timer {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}

/// A closed set of values an actor chooses from (RDRA バリエーション).
#[derive(Debug, Clone)]
pub struct Variation {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
    /// Values in declaration order, each with its optional label.
    pub values: Vec<EnumValue>,
}

impl Variation {
    /// The value names in declaration order.
    pub fn value_names(&self) -> Vec<std::string::String> {
        self.values.iter().map(|v| v.value.clone()).collect()
    }

    pub fn has_value(&self, name: &str) -> bool {
        self.values.iter().any(|v| v.value == name)
    }
}

#[derive(Debug, Clone)]
pub struct Medium {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}

#[derive(Debug, Clone)]
pub struct Permission {
    pub id: std::string::String,
    pub label: std::string::String,
    pub description: Option<std::string::String>,
}
