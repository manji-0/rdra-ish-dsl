//! The API boundary of a model: its DTOs with what the wire must check, and its HTTP
//! operations. The printers of the DTOs (`codegen::dto`) read it, so they
//! agree on every name and type (docs/design/api-dto-codecs.md).

use rdra_ish_core::model::{
    ApiKey, CheckExpr, CmpOpModel, CmpRhs, ColumnType, ComparisonProp, Dto, DtoKey, DtoOrder,
    EffectValue, EntityKey, NodeRef, RelKind, TextFormat, TypeDetail, ValueRange,
};
use rdra_ish_core::SemanticModel;

use super::ir::{DomainModel, Field, FieldType, ListDecl, RecordKind, Scalar, UseCaseErrorDecl};
use super::type_ident;
use crate::openapi::{related_dtos, required_permissions};

/// Every DTO, and every API that has a `method` and a `path`, both in model order.
#[derive(Clone, Debug, Default)]
pub struct ApiBoundaryModel {
    pub dtos: Vec<DtoDecl>,
    pub apis: Vec<ApiDecl>,
    /// The error of every use case the domain code prints one for.
    pub errors: Vec<UseCaseErrorDecl>,
}

#[derive(Clone, Debug)]
pub struct DtoDecl {
    /// The type name, the one the domain code gives the DTO's record.
    pub name: String,
    pub id: String,
    pub doc: Vec<String>,
    pub fields: Vec<DtoField>,
    /// The fields that hold lists of other DTOs, after `fields`.
    pub lists: Vec<ListDecl>,
    /// Its `@check`s, in field order.
    pub checks: Vec<DtoCheck>,
    /// The service has a validator of its own for it (`[code.<lang>] validate`).
    pub validated: bool,
}

impl DtoDecl {
    /// It has no field at all.
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.lists.is_empty()
    }

    /// Its fields as the wire names them, and whether a value can not leave one out.
    pub fn wire_fields(&self) -> Vec<(&str, bool)> {
        (self.fields.iter())
            .map(|f| (f.field.wire.as_str(), !f.field.nullable))
            .chain((self.lists.iter()).map(|l| (l.wire.as_str(), !l.nullable)))
            .collect()
    }

    /// Whether a value of it holds a marked one, in itself or in a DTO it holds.
    pub fn redacts(&self) -> bool {
        self.fields.iter().any(DtoField::marked) || self.lists.iter().any(|l| l.redacts)
    }
}

impl ApiBoundaryModel {
    /// Whether an API can answer with the error of a use case.
    pub fn refuses(&self) -> bool {
        !self.apis.is_empty() && !self.errors.is_empty()
    }

    /// Marks the DTOs of these ids as validated by the service too, or says which cannot be.
    pub fn validate(&mut self, ids: &[String]) -> Result<(), String> {
        for id in ids {
            match self.dtos.iter_mut().find(|dto| dto.id == *id) {
                None => return Err(format!("{id} is no DTO of the model")),
                Some(dto) if dto.is_empty() => {
                    return Err(format!(
                        "{id} has no field, so there is no value to validate"
                    ))
                }
                Some(dto) => dto.validated = true,
            }
        }
        Ok(())
    }
}

/// A `@check` of a field, which a value whose fields are each right has to meet as well.
#[derive(Clone, Debug)]
pub struct DtoCheck {
    /// The field it is written on.
    pub field: String,
    /// The expression as the model writes it.
    pub text: String,
    pub holds: Test,
}

impl DtoCheck {
    /// Why a value that breaks it is refused. It holds names and literals of the model alone.
    pub fn reason(&self) -> String {
        format!("must hold: {}", self.text)
    }
}

/// A condition on the fields of a DTO, by their place in [`DtoDecl::fields`].
#[derive(Clone, Debug, PartialEq)]
pub enum Test {
    /// Of no other `Not`.
    Not(Box<Test>),
    /// Two or more, none of them an `And`, each once.
    And(Vec<Test>),
    /// Two or more, none of them an `Or`, each once.
    Or(Vec<Test>),
    Null(usize),
    /// Two-valued, as every rule reads it: a null operand meets `!=` and nothing else.
    Compare {
        order: DtoOrder,
        left: usize,
        /// Neither `In` nor `NotIn`.
        op: CmpOpModel,
        right: Operand,
    },
}

impl Test {
    /// Whether every one of `tests` holds; a test given twice counts once.
    fn all(tests: impl IntoIterator<Item = Test>) -> Self {
        let mut flat = Vec::new();
        for test in tests {
            match test {
                Test::And(inner) => flat.extend(inner),
                test => flat.push(test),
            }
        }
        Self::one_or(flat, Test::And)
    }

    /// Whether one of `tests` holds; a test given twice counts once.
    fn any(tests: impl IntoIterator<Item = Test>) -> Self {
        let mut flat = Vec::new();
        for test in tests {
            match test {
                Test::Or(inner) => flat.extend(inner),
                test => flat.push(test),
            }
        }
        Self::one_or(flat, Test::Or)
    }

    fn one_or(tests: Vec<Test>, many: fn(Vec<Test>) -> Test) -> Self {
        let mut once: Vec<Test> = Vec::new();
        for test in tests {
            if !once.contains(&test) {
                once.push(test);
            }
        }
        match once.len() {
            1 => once.remove(0),
            _ => many(once),
        }
    }

    pub fn negated(self) -> Self {
        match self {
            Test::Not(inner) => *inner,
            test => Test::Not(Box::new(test)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    Field(usize),
    /// A value as the wire writes it, without the quotes of a text.
    Literal(String),
}

/// A field of a DTO.
#[derive(Clone, Debug)]
pub struct DtoField {
    /// Its name, optionality, mark and type. The type is the id type of the column the field
    /// maps to (`maps_field`) where both hold the same scalar.
    pub field: Field,
    /// What the wire holds: the scalar, or `String` for a value set.
    pub wire: Scalar,
    pub detail: TypeDetail,
    /// The numbers it holds beside null: its own `@range` and that of the column it maps to.
    pub range: Option<ValueRange>,
    /// What its text spells beside null: its own `@format`, or that of the column it maps to.
    pub format: Option<TextFormat>,
}

impl DtoField {
    /// The digits before and after the point a `Decimal(p, s)` leaves, as a database's
    /// `numeric(p, s)` does: `p - s` and `s`.
    pub fn digits(&self) -> Option<(u32, u32)> {
        let (p, s) = (self.detail.precision?, self.detail.scale?);
        Some((p.saturating_sub(s), s))
    }

    pub fn marked(&self) -> bool {
        self.field.mark.is_some()
    }
}

/// A `{name}` segment of an operation's path.
#[derive(Clone, Debug)]
pub struct PathParam {
    pub name: String,
    /// What its text has to spell, where `maps_field` ties it to a column: a field of the name
    /// `name` that is never null and has no mark. Any text does for another.
    pub typed: Option<DtoField>,
}

impl PathParam {
    /// Why text spells no value of `typed`, before its range, length and format.
    pub fn refusal(typed: &DtoField) -> String {
        match &typed.field.ty {
            FieldType::Scalar(Scalar::Int) => "not an integer".to_string(),
            _ => super::dto::refusal(typed),
        }
    }
}

/// An HTTP operation.
#[derive(Clone, Debug)]
pub struct ApiDecl {
    pub id: String,
    /// The id in PascalCase.
    pub name: String,
    pub doc: Vec<String>,
    pub method: String,
    pub path: String,
    /// The `{name}` segments of `path`, in order, each once.
    pub path_params: Vec<PathParam>,
    pub auth: Option<String>,
    pub idempotency: Option<String>,
    pub mode: Option<String>,
    pub permissions: Vec<String>,
    /// The use cases that invoke it, by id.
    pub usecases: Vec<String>,
    /// The type names of the DTOs of `request`, `response` and `error_response`, in the order
    /// `export --kind openapi` lists them. Several are alternatives.
    pub request: Vec<String>,
    pub response: Vec<String>,
    pub error_response: Vec<String>,
}

/// The API boundary of `model`, whose types `domain` already names.
pub fn build(model: &SemanticModel, domain: &DomainModel) -> ApiBoundaryModel {
    let dtos = domain
        .records
        .iter()
        .filter(|r| r.kind == RecordKind::Dto)
        .filter_map(|record| {
            let (key, dto) = model.dtos.iter().find(|(_, d)| d.id == record.id)?;
            let fields = (model.dto_fields(key).iter())
                .zip(&record.fields)
                .map(|(column, field)| DtoField {
                    field: Field {
                        ty: mapped_id(model, domain, key, field).unwrap_or(field.ty.clone()),
                        ..field.clone()
                    },
                    wire: match column.col_type {
                        ColumnType::Enum(_) | ColumnType::Variation(_) => Scalar::String,
                        _ => scalar_of(&field.ty),
                    },
                    detail: column.detail,
                    range: column.range.clone(),
                    format: column.format,
                })
                .collect();
            Some(DtoDecl {
                name: record.name.clone(),
                id: record.id.clone(),
                doc: record.doc.clone(),
                fields,
                lists: record.lists.clone(),
                checks: checks_of(model, dto),
                validated: false,
            })
        })
        .collect();
    let name_of = |keys: Vec<DtoKey>| -> Vec<String> {
        keys.into_iter()
            .map(|k| type_ident(&model.dtos[k].id))
            .collect()
    };
    let apis = model
        .apis
        .iter()
        .filter_map(|(key, api)| {
            let node = || NodeRef::Api(key);
            let dtos = |kind| name_of(related_dtos(model, node(), kind));
            let path = api.path.clone()?;
            let mut usecases: Vec<String> = model
                .relations
                .iter()
                .filter(|r| r.kind == RelKind::Invokes && r.to == node())
                .filter_map(|r| match r.from {
                    NodeRef::UseCase(uc) => Some(model.use_cases[uc].id.clone()),
                    _ => None,
                })
                .collect();
            usecases.sort();
            usecases.dedup();
            Some(ApiDecl {
                id: api.id.clone(),
                name: type_ident(&api.id),
                doc: super::doc_of(&api.label, api.description.as_deref()),
                method: api.method.clone()?.to_ascii_uppercase(),
                path_params: (api.path_params().into_iter())
                    .map(|name| PathParam {
                        name: name.to_string(),
                        typed: typed_param(model, domain, key, name),
                    })
                    .collect(),
                path,
                auth: api.auth_scheme.clone(),
                idempotency: api.idempotency.clone(),
                mode: api.mode.clone(),
                permissions: required_permissions(model, key),
                usecases,
                request: dtos(RelKind::Request),
                response: dtos(RelKind::Response),
                error_response: dtos(RelKind::ErrorResponse),
            })
        })
        .collect();
    ApiBoundaryModel {
        dtos,
        apis,
        errors: domain.errors.clone(),
    }
}

/// The `@check`s a reader can hold a value of `dto` to.
fn checks_of(model: &SemanticModel, dto: &Dto) -> Vec<DtoCheck> {
    (dto.fields.iter())
        .flat_map(|field| field.check_constraints.iter().map(move |c| (field, c)))
        .filter_map(|(field, check)| {
            Some(DtoCheck {
                field: field.name.clone(),
                text: check.expr.display(),
                holds: test_of(model, dto, &check.expr)?,
            })
        })
        .collect()
}

/// `None` for an expression no reader decides, of which `check` warns (`DtoCheckNotRead`).
fn test_of(model: &SemanticModel, dto: &Dto, expr: &CheckExpr) -> Option<Test> {
    let of = |expr| test_of(model, dto, expr);
    Some(match expr {
        CheckExpr::Cmp(prop) => compare_of(model, dto, prop)?,
        CheckExpr::Not(inner) => of(inner)?.negated(),
        CheckExpr::And(a, b) => Test::all([of(a)?, of(b)?]),
        CheckExpr::Or(a, b) => Test::any([of(a)?, of(b)?]),
    })
}

fn compare_of(model: &SemanticModel, dto: &Dto, prop: &ComparisonProp) -> Option<Test> {
    let order = model.dto_order(dto, prop).ok()?;
    let at = |name: &str| dto.fields.iter().position(|f| f.name == name);
    let left = at(&prop.lhs_column)?;
    let compare = |op, right| Test::Compare {
        order,
        left,
        op,
        right,
    };
    let equal = |value: &EffectValue| match value {
        EffectValue::Null => Test::Null(left),
        EffectValue::Present => Test::Null(left).negated(),
        value => compare(CmpOpModel::Eq, Operand::Literal(value.literal())),
    };
    Some(match (&prop.rhs, prop.op) {
        (CmpRhs::Column(name), op) => compare(op, Operand::Field(at(name)?)),
        (CmpRhs::IntLit(n), op) => compare(op, Operand::Literal(n.to_string())),
        (CmpRhs::Value(value), CmpOpModel::Ne) => equal(value).negated(),
        (CmpRhs::Value(value), _) => equal(value),
        (CmpRhs::Values(values), CmpOpModel::NotIn) => {
            Test::any(values.iter().map(equal)).negated()
        }
        (CmpRhs::Values(values), _) => Test::any(values.iter().map(equal)),
        (CmpRhs::Now, _) => return None,
    })
}

fn scalar_of(ty: &FieldType) -> Scalar {
    match ty {
        FieldType::Scalar(s) => *s,
        FieldType::Enum(_) | FieldType::Id(_) => Scalar::String,
    }
}

/// The id type of the column `field` of the DTO maps to, where it holds the scalar the field
/// does; `None` for a field with no `maps_field`, or one to a column that is no key.
fn mapped_id(
    model: &SemanticModel,
    domain: &DomainModel,
    dto: DtoKey,
    field: &Field,
) -> Option<FieldType> {
    let mapping = model
        .dto_mappings
        .iter()
        .find(|m| m.dto == dto && m.field == field.wire)?;
    let ty = &column_field(model, domain, mapping.entity, &mapping.column)?.ty;
    id_type(domain, ty)
        .filter(|(_, repr)| field.ty == FieldType::Scalar(*repr))
        .map(|(ty, _)| ty)
}

/// The id type `ty` is of one column, by the name the API gives it, and the scalar it holds.
fn id_type(domain: &DomainModel, ty: &FieldType) -> Option<(FieldType, Scalar)> {
    let FieldType::Id(name) = ty else {
        return None;
    };
    let id = domain.ids.iter().find(|id| id.name == *name)?;
    let name = id.alias.clone().unwrap_or_else(|| name.clone());
    id.parts
        .is_empty()
        .then_some((FieldType::Id(name), id.repr))
}

/// What the segment `name` of the API's path has to spell.
fn typed_param(
    model: &SemanticModel,
    domain: &DomainModel,
    api: ApiKey,
    name: &str,
) -> Option<DtoField> {
    let column = model.path_column(api, name)?;
    let mapping = (model.path_mappings.iter()).find(|m| m.api == api && m.param == name)?;
    let field = column_field(model, domain, mapping.entity, &mapping.column)?;
    let (ty, wire) = match id_type(domain, &field.ty) {
        Some(id) => id,
        None => (field.ty.clone(), scalar_of(&field.ty)),
    };
    Some(DtoField {
        field: Field {
            name: name.to_string(),
            wire: name.to_string(),
            ty,
            nullable: false,
            wrapped: false,
            mark: None,
            ..field.clone()
        },
        wire,
        detail: column.detail,
        range: column.range,
        format: column.format,
    })
}

/// The field the domain code gives the column of the entity.
fn column_field<'a>(
    model: &SemanticModel,
    domain: &'a DomainModel,
    entity: EntityKey,
    column: &str,
) -> Option<&'a Field> {
    let entity = &model.entities[entity].id;
    let columns = match domain.sums.iter().find(|s| s.entity == *entity) {
        Some(sum) => &sum.row_fields,
        None => {
            &domain
                .records
                .iter()
                .find(|r| r.kind == RecordKind::Entity && r.id == *entity)?
                .fields
        }
    };
    columns.iter().find(|c| c.wire == column)
}
