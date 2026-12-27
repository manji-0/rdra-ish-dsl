//! The API boundary of a model: its DTOs with what the wire must check, and its HTTP
//! operations. The printers of the DTOs (`codegen::dto`) read it, so they
//! agree on every name and type (docs/design/api-dto-codecs.md).

use rdra_ish_core::model::{ColumnType, DtoKey, NodeRef, RelKind, TypeDetail};
use rdra_ish_core::SemanticModel;

use super::ir::{DomainModel, Field, FieldType, RecordKind, Scalar};
use super::type_ident;
use crate::openapi::{path_param_names, related_dtos, required_permissions};

/// Every DTO, and every API that has a `method` and a `path`, both in model order.
#[derive(Clone, Debug, Default)]
pub struct ApiBoundaryModel {
    pub dtos: Vec<DtoDecl>,
    pub apis: Vec<ApiDecl>,
}

#[derive(Clone, Debug)]
pub struct DtoDecl {
    /// The type name, the one the domain code gives the DTO's record.
    pub name: String,
    pub id: String,
    pub doc: Vec<String>,
    pub fields: Vec<DtoField>,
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
}

impl DtoField {
    /// The digits before and after the point a `Decimal(p, s)` leaves, as a database's
    /// `numeric(p, s)` does: `p - s` and `s`.
    pub fn digits(&self) -> Option<(u32, u32)> {
        let (p, s) = (self.detail.precision?, self.detail.scale?);
        Some((p.saturating_sub(s), s))
    }

    /// The most characters a `String(n)` holds.
    pub fn max_length(&self) -> Option<u32> {
        self.detail.length
    }

    pub fn marked(&self) -> bool {
        self.field.mark.is_some()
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
    pub path_params: Vec<String>,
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
            let fields = dto
                .fields
                .iter()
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
                })
                .collect();
            Some(DtoDecl {
                name: record.name.clone(),
                id: record.id.clone(),
                doc: record.doc.clone(),
                fields,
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
                path_params: path_param_names(&path)
                    .into_iter()
                    .map(str::to_string)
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
    ApiBoundaryModel { dtos, apis }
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
    let entity = &model.entities[mapping.entity].id;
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
    let FieldType::Id(name) = &columns.iter().find(|c| c.wire == mapping.column)?.ty else {
        return None;
    };
    let id = domain.ids.iter().find(|id| id.name == *name)?;
    (id.parts.is_empty() && field.ty == FieldType::Scalar(id.repr))
        .then(|| FieldType::Id(id.alias.clone().unwrap_or_else(|| name.clone())))
}
