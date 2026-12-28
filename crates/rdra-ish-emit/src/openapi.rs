use crate::{EmitError, Emitter, View};
use rdra_ish_core::model::{
    ApiKey, ColumnType, DtoKey, DtoList, NodeRef, Number, RelKind, SemanticModel, TextFormat,
};
use serde_json::{json, Map, Value};

pub struct OpenApiJsonEmitter;

impl Emitter for OpenApiJsonEmitter {
    fn emit(&self, model: &SemanticModel, _view: &View) -> Result<String, EmitError> {
        let doc = openapi_document(model);
        Ok(serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".to_string()) + "\n")
    }
}

fn openapi_document(model: &SemanticModel) -> Value {
    let mut paths = Map::new();
    let mut apis: Vec<_> = model.apis.iter().collect();
    apis.sort_by_key(|(_, api)| api.id.as_str());

    for (api_key, api) in apis {
        let (Some(method), Some(path)) = (&api.method, &api.path) else {
            continue;
        };
        let method = method.to_ascii_lowercase();
        let operation = openapi_operation(model, api_key);
        let path_entry = paths.entry(path.clone()).or_insert_with(|| json!({}));
        if let Some(obj) = path_entry.as_object_mut() {
            obj.insert(method, operation);
        }
    }

    let mut schemas = Map::new();
    let mut dtos: Vec<_> = model.dtos.iter().collect();
    dtos.sort_by_key(|(_, dto)| dto.id.as_str());
    for (key, dto) in dtos {
        schemas.insert(dto.id.clone(), dto_schema(model, key));
    }

    let mut components = Map::new();
    components.insert("schemas".to_string(), Value::Object(schemas));
    let security_schemes = security_schemes(model);
    if !security_schemes.is_empty() {
        components.insert(
            "securitySchemes".to_string(),
            Value::Object(security_schemes),
        );
    }

    json!({
        "openapi": "3.0.3",
        "info": {
            "title": "RDRA-ish API",
            "version": "0.1.0"
        },
        "paths": paths,
        "components": components
    })
}

fn openapi_operation(model: &SemanticModel, api: rdra_ish_core::model::ApiKey) -> Value {
    let api_model = &model.apis[api];
    let request = related_dtos(model, NodeRef::Api(api), RelKind::Request);
    let response = related_dtos(model, NodeRef::Api(api), RelKind::Response);
    let error_response = related_dtos(model, NodeRef::Api(api), RelKind::ErrorResponse);

    let mut operation = Map::new();
    operation.insert("operationId".to_string(), json!(api_model.id));
    operation.insert("summary".to_string(), json!(api_model.label));
    if let Some(description) = &api_model.description {
        operation.insert("description".to_string(), json!(description));
    }
    if let Some(idempotency) = &api_model.idempotency {
        operation.insert("x-rdra-ish-idempotency".to_string(), json!(idempotency));
    }
    if let Some(mode) = &api_model.mode {
        operation.insert("x-rdra-ish-mode".to_string(), json!(mode));
    }
    if let Some(auth) = &api_model.auth_scheme {
        let mut requirement = Map::new();
        requirement.insert(auth.clone(), json!([]));
        operation.insert(
            "security".to_string(),
            Value::Array(vec![Value::Object(requirement)]),
        );
    }

    let permissions = required_permissions(model, api);
    if !permissions.is_empty() {
        operation.insert(
            "x-rdra-ish-requires-permission".to_string(),
            json!(permissions),
        );
    }

    let params = path_parameters(model, api);
    if !params.is_empty() {
        operation.insert("parameters".to_string(), Value::Array(params));
    }

    if let Some(schema) = dto_content_schema(model, &request) {
        operation.insert(
            "requestBody".to_string(),
            json!({
                "required": true,
                "content": {
                    "application/json": {
                        "schema": schema
                    }
                }
            }),
        );
    }

    let mut responses = Map::new();
    if response.is_empty() {
        responses.insert("204".to_string(), json!({ "description": "No Content" }));
    } else if let Some(schema) = dto_content_schema(model, &response) {
        let mut body = json!({
            "description": "OK",
            "content": {
                "application/json": {
                    "schema": schema
                }
            }
        });
        if response.len() > 1 {
            body.as_object_mut().unwrap().insert(
                "x-rdra-ish-ambiguous-status".to_string(),
                json!("multiple response DTOs; status codes are not modeled — emitted as oneOf under 200"),
            );
        }
        responses.insert("200".to_string(), body);
    }
    if !error_response.is_empty() {
        if let Some(schema) = dto_content_schema(model, &error_response) {
            let mut body = json!({
                "description": "Error",
                "content": {
                    "application/json": {
                        "schema": schema
                    }
                }
            });
            if error_response.len() > 1 {
                body.as_object_mut().unwrap().insert(
                    "x-rdra-ish-ambiguous-status".to_string(),
                    json!("multiple error_response DTOs; status codes are not modeled — emitted as oneOf under default"),
                );
            }
            responses.insert("default".to_string(), body);
        }
    }
    operation.insert("responses".to_string(), Value::Object(responses));

    Value::Object(operation)
}

fn dto_content_schema(model: &SemanticModel, dtos: &[DtoKey]) -> Option<Value> {
    match dtos {
        [] => None,
        [dto] => Some(schema_ref(model.dtos[*dto].id.as_str())),
        many => {
            let one_of: Vec<Value> = many
                .iter()
                .map(|dto| schema_ref(model.dtos[*dto].id.as_str()))
                .collect();
            Some(json!({ "oneOf": one_of }))
        }
    }
}

/// The `{param}` segments of the API's path as required parameters, each of the type of the column
/// that `maps_field` ties it to, or a string.
fn path_parameters(model: &SemanticModel, api: ApiKey) -> Vec<Value> {
    (model.apis[api].path_params().into_iter())
        .map(|name| {
            let schema = match model.path_column(api, name) {
                Some(column) => column_schema(model, &column),
                None => json!({ "type": "string" }),
            };
            json!({ "name": name, "in": "path", "required": true, "schema": schema })
        })
        .collect()
}

pub(crate) fn required_permissions(
    model: &SemanticModel,
    api: rdra_ish_core::model::ApiKey,
) -> Vec<String> {
    let mut ids: Vec<String> = model
        .relations
        .iter()
        .filter(|rel| {
            rel.kind == RelKind::RequiresPermission
                && matches!(
                    (&rel.from, &rel.to),
                    (NodeRef::Api(a), NodeRef::Permission(_)) if *a == api
                )
        })
        .filter_map(|rel| match rel.to {
            NodeRef::Permission(p) => Some(model.permissions[p].id.clone()),
            _ => None,
        })
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

pub(crate) fn related_dtos(model: &SemanticModel, api: NodeRef, kind: RelKind) -> Vec<DtoKey> {
    let mut dtos: Vec<DtoKey> = model
        .relations
        .iter()
        .filter(|rel| rel.kind == kind && rel.from == api)
        .filter_map(|rel| match rel.to {
            NodeRef::Dto(dto) => Some(dto),
            _ => None,
        })
        .collect();
    dtos.sort_by_key(|dto| model.dtos[*dto].id.as_str());
    dtos.dedup();
    dtos
}

/// The array of `items` that `list` is.
pub(crate) fn list_schema(list: &DtoList, items: Value) -> Value {
    let mut schema = json!({ "type": "array", "items": items });
    if let Some(min) = list.min {
        schema["minItems"] = json!(min);
    }
    if let Some(max) = list.max {
        schema["maxItems"] = json!(max);
    }
    if let Some(label) = &list.label {
        schema["description"] = json!(label);
    }
    schema
}

fn dto_schema(model: &SemanticModel, dto: DtoKey) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for field in &model.dto_fields(dto) {
        properties.insert(field.name.clone(), column_schema(model, field));
        if !field.is_nullable {
            required.push(Value::String(field.name.clone()));
        }
    }
    for list in &model.dtos[dto].lists {
        let mut schema = list_schema(list, schema_ref(&model.dtos[list.of].id));
        if list.is_nullable {
            schema["nullable"] = json!(true);
        } else {
            required.push(Value::String(list.name.clone()));
        }
        properties.insert(list.name.clone(), schema);
    }

    let mut schema = Map::new();
    schema.insert("type".to_string(), json!("object"));
    schema.insert("properties".to_string(), Value::Object(properties));
    if !required.is_empty() {
        schema.insert("required".to_string(), Value::Array(required));
    }
    Value::Object(schema)
}

fn column_schema(model: &SemanticModel, col: &rdra_ish_core::model::ModelColumn) -> Value {
    let mut schema = match &col.col_type {
        ColumnType::Int => json!({ "type": "integer", "format": "int64" }),
        ColumnType::String => json!({ "type": "string" }),
        ColumnType::Money | ColumnType::Decimal => json!({
            "type": "string",
            "format": "decimal",
            "pattern": decimal_pattern(col)
        }),
        ColumnType::DateTime => json!({ "type": "string", "format": "date-time" }),
        ColumnType::Date => json!({ "type": "string", "format": "date" }),
        ColumnType::Bool => json!({ "type": "boolean" }),
        ColumnType::Enum(_) | ColumnType::Variation(_) => {
            json!({ "type": "string", "enum": model.column_values(col).unwrap_or_default() })
        }
    };
    if col.is_nullable {
        schema["nullable"] = json!(true);
    }
    for (name, value) in value_conditions(col) {
        schema[name] = value;
    }
    if !col.check_constraints.is_empty() {
        schema["x-rdra-ish-check-constraints"] = check_texts(col);
    }
    if let Some(label) = &col.label {
        schema["title"] = json!(label);
    }
    if let Some(kind) = col.sensitivity {
        schema["x-rdra-ish-sensitivity"] = json!(kind.as_str());
    }
    schema
}

/// A column's length, `@format` and `@range` as JSON Schema writes them. A `Money` or `Decimal` is text, on
/// which `minimum` says nothing, so its bounds are extensions, as decimal text.
pub(crate) fn value_conditions(
    col: &rdra_ish_core::model::ModelColumn,
) -> Vec<(&'static str, Value)> {
    let mut out = Vec::new();
    let mut add = |name, value: Option<Value>| out.extend(value.map(|v| (name, v)));
    add("minLength", col.detail.min_length.map(|n| json!(n)));
    add("maxLength", col.detail.length.map(|n| json!(n)));
    // The other names are no formats of JSON Schema, and a strict reader refuses one it does not know.
    match col.format {
        Some(format @ (TextFormat::Email | TextFormat::Uuid)) => {
            add("format", Some(json!(format.as_str())));
        }
        format => add("pattern", format.map(|format| json!(format.pattern()))),
    }
    if let Some(range) = &col.range {
        let bound = |n: &Option<Number>| {
            n.as_ref().map(|n| match n.as_i64() {
                Some(n) if col.col_type == ColumnType::Int => json!(n),
                _ => json!(n.to_string()),
            })
        };
        let names = match col.col_type {
            ColumnType::Int => ["minimum", "maximum"],
            _ => ["x-rdra-ish-minimum", "x-rdra-ish-maximum"],
        };
        add(names[0], bound(&range.min));
        add(names[1], bound(&range.max));
    }
    out
}

/// The `@check`s of a column as the model writes them.
pub(crate) fn check_texts(col: &rdra_ish_core::model::ModelColumn) -> Value {
    col.check_constraints
        .iter()
        .map(|c| Value::String(c.expr.display()))
        .collect()
}

/// The text of a `Money` or `Decimal`, `"1200.50"`, as the generated code reads and writes it: a
/// JSON number is a binary float to most readers. `Decimal(p, s)` leaves `p - s` digits before
/// the point and `s` after it.
pub(crate) fn decimal_pattern(col: &rdra_ish_core::model::ModelColumn) -> String {
    let (Some(p), Some(s)) = (col.detail.precision, col.detail.scale) else {
        return r"^-?\d+(\.\d+)?$".to_string();
    };
    let whole = match p.saturating_sub(s) {
        0 => "0+".to_string(),
        whole => format!(r"0*\d{{1,{whole}}}"),
    };
    let fraction = match s {
        0 => String::new(),
        s => format!(r"(\.\d{{1,{s}}})?"),
    };
    format!("^-?{whole}{fraction}$")
}

fn schema_ref(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

fn security_schemes(model: &SemanticModel) -> Map<String, Value> {
    let mut schemes = Map::new();
    let mut apis: Vec<_> = model.apis.iter().collect();
    apis.sort_by_key(|(_, api)| api.id.as_str());
    for (_, api) in apis {
        let Some(auth) = &api.auth_scheme else {
            continue;
        };
        schemes
            .entry(auth.clone())
            .or_insert_with(|| match auth.as_str() {
                "bearer" => json!({ "type": "http", "scheme": "bearer" }),
                "api_key" => json!({ "type": "apiKey", "in": "header", "name": "X-API-Key" }),
                other => json!({
                    "type": "apiKey",
                    "in": "header",
                    "name": "X-Auth",
                    "x-rdra-ish-auth-scheme": other
                }),
            });
    }
    schemes
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    fn model_from(src: &str) -> SemanticModel {
        let (ast, errors) = parse(src);
        assert!(errors.is_empty(), "parse errors: {:?}", errors);
        let (model, diags) = build_model(&ast);
        assert!(diags.is_empty(), "diagnostics: {:?}", diags);
        model
    }

    #[test]
    fn emits_openapi_paths_components_and_auth_from_api_contracts() {
        let model = model_from(
            r#"
api CreateOrder "Create order" method POST path "/orders" idempotency idempotent mode sync auth bearer
dto CreateOrderRequest "Create order request" {
  customer_id: Int
  note: String @null
}
dto OrderResponse "Order response" {
  order_id: Int
  status: Enum(accepted, rejected)
}
dto ErrorResponse "Error response" {
  code: String
}
request(CreateOrder, CreateOrderRequest)
response(CreateOrder, OrderResponse)
error_response(CreateOrder, ErrorResponse)
"#,
        );

        let json = OpenApiJsonEmitter.emit(&model, &View::whole()).unwrap();
        let doc: Value = serde_json::from_str(&json).unwrap();

        assert_eq!(doc["openapi"], "3.0.3");
        assert_eq!(
            doc["paths"]["/orders"]["post"]["operationId"],
            "CreateOrder"
        );
        assert_eq!(
            doc["paths"]["/orders"]["post"]["requestBody"]["content"]["application/json"]["schema"]
                ["$ref"],
            "#/components/schemas/CreateOrderRequest"
        );
        assert_eq!(
            doc["paths"]["/orders"]["post"]["responses"]["200"]["content"]["application/json"]
                ["schema"]["$ref"],
            "#/components/schemas/OrderResponse"
        );
        assert_eq!(
            doc["components"]["schemas"]["CreateOrderRequest"]["required"],
            json!(["customer_id"])
        );
        assert_eq!(
            doc["components"]["schemas"]["OrderResponse"]["properties"]["status"]["enum"],
            json!(["accepted", "rejected"])
        );
        assert_eq!(
            doc["paths"]["/orders"]["post"]["security"],
            json!([{ "bearer": [] }])
        );
        assert_eq!(
            doc["components"]["securitySchemes"]["bearer"],
            json!({ "type": "http", "scheme": "bearer" })
        );
    }

    #[test]
    fn emits_path_parameters_permissions_and_unknown_auth_extension() {
        let model = model_from(
            r#"
permission OrderRead "Order read"
api GetOrder "Get order" method GET path "/orders/{id}" auth oauth2
requires_permission(GetOrder, OrderRead)
"#,
        );

        let json = OpenApiJsonEmitter.emit(&model, &View::whole()).unwrap();
        let doc: Value = serde_json::from_str(&json).unwrap();

        assert_eq!(
            doc["paths"]["/orders/{id}"]["get"]["parameters"],
            json!([{
                "name": "id",
                "in": "path",
                "required": true,
                "schema": { "type": "string" }
            }])
        );
        assert_eq!(
            doc["paths"]["/orders/{id}"]["get"]["x-rdra-ish-requires-permission"],
            json!(["OrderRead"])
        );
        assert_eq!(
            doc["components"]["securitySchemes"]["oauth2"]["type"],
            "apiKey"
        );
        assert_eq!(
            doc["components"]["securitySchemes"]["oauth2"]["x-rdra-ish-auth-scheme"],
            "oauth2"
        );
    }

    #[test]
    fn value_conditions_reach_both_exports() {
        let model = model_from(
            r#"
entity E "E" {
  id: Int @pk
  name: String(1..50)
  qty: Int @range(1..100)
}
dto D "D" {
  name: String
  qty: Int @range(*..10)
  price: Money @range(0.50..*)
}
maps_field(D.name, E.name)
maps_field(D.qty, E.qty)
"#,
        );
        let openapi = &openapi_document(&model)["components"]["schemas"]["D"]["properties"];
        let json: Value = serde_json::from_str(
            &crate::json_schema::JsonSchemaEmitter
                .emit(&model, &View::whole())
                .unwrap(),
        )
        .unwrap();
        for d in [openapi, &json["$defs"]["Dto.D"]["properties"]] {
            assert_eq!(d["name"]["minLength"], json!(1));
            assert_eq!(d["name"]["maxLength"], json!(50));
            assert_eq!(d["qty"]["minimum"], json!(1));
            assert_eq!(d["qty"]["maximum"], json!(10));
            assert_eq!(d["price"]["x-rdra-ish-minimum"], json!("0.5"));
            assert_eq!(d["price"]["minimum"], Value::Null);
        }
        let qty = &json["$defs"]["Entity.E"]["properties"]["qty"];
        assert_eq!(qty["maximum"], json!(100));
    }

    #[test]
    fn path_parameters_extracts_multiple_segments() {
        let model =
            model_from(r#"api A "A" method GET path "/tenants/{tenant_id}/orders/{id}/{id}""#);
        let params = path_parameters(&model, model.apis.iter().next().unwrap().0);
        assert_eq!(params.len(), 2);
        assert_eq!(params[0]["name"], "tenant_id");
        assert_eq!(params[1]["name"], "id");
    }

    #[test]
    fn emits_oneof_for_multiple_response_dtos() {
        let model = model_from(
            r#"
api CreateOrder "Create order" method POST path "/orders"
dto AcceptedResponse "Accepted"
dto OrderResponse "Order"
response(CreateOrder, OrderResponse)
response(CreateOrder, AcceptedResponse)
"#,
        );
        let json = OpenApiJsonEmitter.emit(&model, &View::whole()).unwrap();
        let doc: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            doc["paths"]["/orders"]["post"]["responses"]["200"]["content"]["application/json"]
                ["schema"]["oneOf"],
            json!([
                { "$ref": "#/components/schemas/AcceptedResponse" },
                { "$ref": "#/components/schemas/OrderResponse" }
            ])
        );
        assert!(
            doc["paths"]["/orders"]["post"]["responses"]["200"]["x-rdra-ish-ambiguous-status"]
                .as_str()
                .unwrap_or("")
                .contains("oneOf")
        );
    }

    /// A reader refuses a `format` it does not know, so one that JSON Schema has none for is a
    /// `pattern`.
    #[test]
    fn a_text_format_is_a_format_or_a_pattern() {
        for format in TextFormat::ALL {
            let name = format.as_str();
            let model = model_from(&format!("entity E \"E\" {{ x: String @format({name}) }}\n"));
            let column = &model.entities.values().next().unwrap().columns[0];
            let want = match name {
                "email" | "uuid" => ("format", json!(name)),
                _ => ("pattern", json!(format.pattern())),
            };
            assert_eq!(value_conditions(column), [want]);
        }
    }

    #[test]
    fn a_dto_field_has_its_length_and_the_text_of_its_checks() {
        let model = model_from(
            "dto D \"D\" {\n  code: String(8) @format(email)\n  n: Int @check(n >= 1) @check(n <= 100)\n}\n",
        );
        let fields = &openapi_document(&model)["components"]["schemas"]["D"]["properties"];
        assert_eq!(fields["code"]["maxLength"], json!(8));
        assert_eq!(fields["code"]["format"], json!("email"));
        assert_eq!(
            fields["n"]["x-rdra-ish-check-constraints"],
            json!(["n >= 1", "n <= 100"])
        );
    }

    #[test]
    fn dto_field_typed_by_a_variation_lists_its_values_as_enum() {
        let model = model_from(
            r#"
variation Channel "Channel" {
  web
  phone
}
api Place "Place" method POST path "/orders"
dto PlaceRequest "Place request" {
  channel: Channel
}
request(Place, PlaceRequest)
"#,
        );
        let json = OpenApiJsonEmitter.emit(&model, &View::whole()).unwrap();
        let doc: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            doc["components"]["schemas"]["PlaceRequest"]["properties"]["channel"]["enum"],
            json!(["web", "phone"])
        );
    }

    #[test]
    fn a_list_and_a_mapped_path_parameter_have_their_types() {
        let model = model_from(
            r#"
entity Order "Order" {
  id: Int @pk @range(1..*)
}
dto Line "Line" {
  qty: Int
}
dto Place "Place" {
  note: String @null
  lines: List(Line, 1..50) @label("What is ordered")
  gifts: List(Line) @null
}
api Change "Change" method PUT path "/orders/{id}"
request(Change, Place)
maps_field(Change.id, Order.id)
"#,
        );
        let json = OpenApiJsonEmitter.emit(&model, &View::whole()).unwrap();
        let doc: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            doc["paths"]["/orders/{id}"]["put"]["parameters"][0]["schema"],
            json!({ "type": "integer", "format": "int64", "minimum": 1 })
        );
        let place = &doc["components"]["schemas"]["Place"];
        assert_eq!(place["required"], json!(["lines"]));
        let lines = &place["properties"]["lines"];
        assert_eq!(lines["type"], "array");
        assert_eq!(lines["items"]["$ref"], "#/components/schemas/Line");
        assert_eq!(
            (&lines["minItems"], &lines["maxItems"]),
            (&json!(1), &json!(50))
        );
        assert_eq!(place["properties"]["gifts"]["nullable"], true);

        let json = crate::json_schema::JsonSchemaEmitter
            .emit(&model, &View::whole())
            .unwrap();
        let doc: Value = serde_json::from_str(&json).unwrap();
        let lines = &doc["$defs"]["Dto.Place"]["properties"]["lines"];
        assert_eq!(lines["items"]["$ref"], "#/$defs/Dto.Line");
        assert_eq!(lines["minItems"], 1);
    }
}
