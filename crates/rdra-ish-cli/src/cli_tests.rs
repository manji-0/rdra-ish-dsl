use crate::cli::{ExportKind, ListFormat, ListKind};
use crate::export::{export_output, Export};
use crate::lifecycle_gate::Output;
use crate::list_output::{format_lint_issues, list_elements};
use crate::state_findings::{state_diag_message, state_findings};
use rdra_ish_core::lifecycle::{Bounds, Caps, Scope};
use rdra_ish_core::lifecycle::{InvText, ModelRef, Site, StateDiag, Trace};
use rdra_ish_core::{format_diagnostic_message, lint_issues, SemanticModel};
use rdra_ish_core::{load_project, Project};
use rdra_ish_emit::View;
use std::path::PathBuf;

fn export_artifact(
    model: &SemanticModel,
    kind: &ExportKind,
    view: &View,
) -> anyhow::Result<(String, &'static str)> {
    match export_output(kind, crate::cli::SqlDialect::Postgres) {
        Export::Artifact(Output::Declared(emitter), ext) => Ok((emitter.emit(model, view)?, ext)),
        _ => panic!("not a declared-model artifact"),
    }
}

#[test]
fn load_project_rejects_missing_input_paths() {
    let err = load_project(&[PathBuf::from("missing-input")], None).unwrap_err();

    assert!(
        err.to_string().contains("not found"),
        "expected missing-path error, got: {err}"
    );
}

fn errors_fixture(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join(path)
}

#[test]
fn check_command_includes_source_location() {
    let inputs = vec![errors_fixture("tests/fixtures/errors/type_mismatch.rdra")];
    let Project { program, diags, .. } = load_project(&inputs, None).expect("load model");
    let mismatch = diags
        .iter()
        .find(|d| matches!(&d.error, rdra_ish_core::RdraError::TypeMismatch { .. }))
        .expect("type mismatch diagnostic");
    assert!(
        mismatch.location.is_some(),
        "expected location on diagnostic: {:?}",
        diags
    );
    let message = format_diagnostic_message(
        Some(&program),
        mismatch.is_warning,
        mismatch.location.as_ref(),
        &mismatch.error.to_string(),
    );
    assert!(
        message.contains("type_mismatch.rdra"),
        "cli diagnostic should include file path: {message}"
    );
}

#[test]
fn table_list_reports_empty_api_result() {
    let model = SemanticModel::default();

    let output = list_elements(&model, &ListKind::Api, &ListFormat::Table).unwrap();

    assert_eq!(output, "No APIs found.\n");
}

#[test]
fn structured_empty_lists_stay_machine_readable() {
    let model = SemanticModel::default();

    let csv = list_elements(&model, &ListKind::Api, &ListFormat::Csv).unwrap();
    let json = list_elements(&model, &ListKind::Api, &ListFormat::Json).unwrap();

    assert_eq!(
        csv,
        "api_id,api_label,method,path,idempotency,mode,auth_scheme,request,responses,errors,permissions\n"
    );
    assert_eq!(json, "[]\n");
}

#[test]
fn a_markdown_list_is_a_table_even_when_empty() {
    let model = SemanticModel::default();

    let md = list_elements(&model, &ListKind::Api, &ListFormat::Markdown).unwrap();

    assert_eq!(
        md,
        "| api_id | api_label | method | path | idempotency | mode | auth_scheme | request | responses | errors | permissions |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n"
    );
}

#[test]
fn a_markdown_list_has_one_row_per_element() {
    let (ast, parse_errors) = rdra_ish_syntax::parse(
        r#"
requirement ReqA "A | B"
  priority "must"
"#,
    );
    assert!(parse_errors.is_empty(), "{parse_errors:?}");
    let (model, _) = rdra_ish_core::build_model(&ast);

    let md = list_elements(&model, &ListKind::Requirement, &ListFormat::Markdown).unwrap();

    assert!(md.starts_with("| id | label | priority |"), "{md}");
    assert!(md.contains("| ReqA | A \\| B | must |"), "{md}");
}

#[test]
fn list_api_includes_contract_metadata() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
api CreateOrder "Create order" method POST path "/orders" idempotency "idempotent" mode sync auth bearer
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let csv = list_elements(&model, &ListKind::Api, &ListFormat::Csv).unwrap();
    assert!(csv.contains("api_id,api_label,method,path,idempotency,mode,auth_scheme"));
    assert!(csv.contains("CreateOrder,Create order,POST,/orders,idempotent,sync,bearer"));
}

#[test]
fn lint_reports_coverage_readiness_and_review_findings() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
actor customer "Customer"
buc Checkout "Checkout"
flow CheckoutFlow "Checkout flow"
step ReviewCart "Review cart"
api CreateOrder "Create order" method POST
dto CreateOrderRequest "Create order request"
field ShippingAddress "Shipping address" access editable source actor
entity Order "Order" {
  Id: Int @pk
  total: Money
}
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let issues = lint_issues(&model, &diags);
    let csv = format_lint_issues(&issues, &ListFormat::Csv).unwrap();

    assert!(csv.contains("coverage-score"));
    assert!(csv.contains("stage-readiness"));
    assert!(csv.contains("naming-id"));
    assert!(csv.contains("api-contract-incomplete"));
    assert!(csv.contains("field-unmapped"));
    assert!(csv.contains("naming-column"));
    assert!(csv.contains("rdra-actor-no-buc"));
    assert!(csv.contains("rdra-entity-no-buc"));
    assert!(!csv.contains("orphan-node,actor"));
    let json = format_lint_issues(&issues, &ListFormat::Json).unwrap();
    assert!(json.contains("\"rdra-actor-no-buc\""));
}

#[test]
fn fmt_canonicalizes_source_and_preserves_parseability() {
    let src = r#"module shop.checkout
import shared.actors.{Customer as Buyer, Staff}
requirement ReqCheckout "Checkout reliable" priority "must" source "Interview"
adr AdrOutbox "Use outbox" adr_status accepted decision "Use transactional outbox." reason "Avoid synchronous callbacks."
api CreateOrder "Create order" method POST path "/orders" auth bearer
dto CreateOrderRequest "Create order request" {customer_id:Int note:String @null}
invariant(Order).when(status == paid).then(total > 0)
"#;

    let formatted = rdra_ish_syntax::format_source(src).unwrap();

    assert_eq!(
        formatted,
        r#"module shop.checkout

import shared.actors.{Customer as Buyer, Staff}

requirement ReqCheckout "Checkout reliable"
  priority "must"
  source "Interview"

adr AdrOutbox "Use outbox"
  adr_status accepted
  decision "Use transactional outbox."
  reason "Avoid synchronous callbacks."

api CreateOrder "Create order"
  method POST
  path "/orders"
  auth bearer

dto CreateOrderRequest "Create order request" {
  customer_id: Int
  note: String @null
}

invariant(Order).when(status == paid).then(total > 0)
"#
    );

    let (_ast, errors) = rdra_ish_syntax::parse(&formatted);
    assert!(
        errors.is_empty(),
        "formatted output should parse: {errors:?}"
    );
}

#[test]
fn list_requirement_outputs_metadata() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
requirement ReqCheckout "Checkout must be reliable"
  description "The checkout flow must preserve customer intent."
  priority "must"
  source "Customer interview"
  source "Support tickets"
  stakeholder "Store Operations"
  owner "Product Owner"
  acceptance_criteria "A payment timeout leaves the cart recoverable."
  status "proposed"
  risk "high"
  rationale "Checkout failures directly block revenue."
goal Reliable "Fewer failed checkouts"
achieves(ReqCheckout, Reliable)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let csv = list_elements(&model, &ListKind::Requirement, &ListFormat::Csv).unwrap();
    assert!(csv.contains(
        "id,label,priority,sources,stakeholders,owner,acceptance_criteria,status,risk,rationale,goals,bucs,description"
    ));
    assert!(csv.contains(
        "ReqCheckout,Checkout must be reliable,must,Customer interview|Support tickets,Store Operations,Product Owner,A payment timeout leaves the cart recoverable.,proposed,high,Checkout failures directly block revenue.,Reliable,,The checkout flow must preserve customer intent."
    ));
}

#[test]
fn list_goal_outputs_measures_and_the_requirements_that_achieve_it() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
goal ShortWait "Short wait"
  description "Patients leave when the wait is long."
  metric "median wait"
  baseline "45 min"
  target "30 min"
  window monthly
goal Bare "Bare goal"
requirement ReqB "B"
requirement ReqA "A"
achieves(ReqB, ShortWait)
achieves(ReqA, ShortWait)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let csv = list_elements(&model, &ListKind::Goal, &ListFormat::Csv).unwrap();
    assert_eq!(
        csv,
        "id,label,metric,baseline,target,window,description,requirements\n\
         Bare,Bare goal,,,,,,\n\
         ShortWait,Short wait,median wait,45 min,30 min,monthly,Patients leave when the wait is long.,ReqA|ReqB\n"
    );

    let markdown = list_elements(&model, &ListKind::Goal, &ListFormat::Markdown).unwrap();
    assert!(
        markdown.contains("| ShortWait | Short wait | median wait | 45 min | 30 min | monthly |"),
        "{markdown}"
    );
}

#[test]
fn list_adr_outputs_decisions_and_impacts() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
adr AdrOutbox "Use transactional outbox"
  description "Decision record for external event publication."
  adr_status accepted
  context "External subscribers need customer changes."
  decision "Publish customer changes through a transactional outbox."
  consequence "Delivery becomes eventually consistent."
  accepted "Transactional outbox"
  rejected "Synchronous callback"
  reason "Avoid coupling write latency to external subscribers."
system CustomerSystem "Customer System"
entity Customer "Customer" { id: Int @pk }
decides(AdrOutbox, CustomerSystem)
decides(AdrOutbox, Customer)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let adr_csv = list_elements(&model, &ListKind::Adr, &ListFormat::Csv).unwrap();
    assert!(adr_csv.contains(
        "id,label,status,context,decision,consequences,accepted_options,rejected_options,reasons,target_kinds,target_ids,description"
    ));
    assert!(adr_csv.contains("AdrOutbox,Use transactional outbox,accepted"));
    assert!(adr_csv.contains("entity|system"));
    assert!(adr_csv.contains("Customer|CustomerSystem"));

    let impact_csv = list_elements(&model, &ListKind::AdrImpact, &ListFormat::Csv).unwrap();
    assert!(impact_csv.contains("adr_id,adr_label,adr_status,target_kind,target_id,target_label"));
    assert!(
        impact_csv.contains("AdrOutbox,Use transactional outbox,accepted,entity,Customer,Customer")
    );
    assert!(impact_csv.contains(
        "AdrOutbox,Use transactional outbox,accepted,system,CustomerSystem,Customer System"
    ));
}

#[test]
fn list_usecase_outputs_conditions_and_alternatives() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
usecase CapturePayment "Capture payment"
  description "Captures authorized payment."
  precondition "Order is authorized."
  guard "Provider is available."
  postcondition "Payment is captured."
  alternative "Customer changes payment method."
  error "Authorization expires."
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let csv = list_elements(&model, &ListKind::Usecase, &ListFormat::Csv).unwrap();
    assert!(csv
        .contains("id,label,preconditions,guards,postconditions,alternatives,errors,description"));
    assert!(csv.contains(
        "CapturePayment,Capture payment,Order is authorized.,Provider is available.,Payment is captured.,Customer changes payment method.,Authorization expires.,Captures authorized payment."
    ));
}

#[test]
fn lists_carry_the_links_a_design_document_reads() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
actor Clerk "Clerk" description "Takes payments."
business Revenue "Revenue"
buc BucPay "Payment" description "Settles a visit."
usecase Settle "Settle" description "Settles at the window."
screen PayScreen "Pay screen"
api SettleApi "Settle API"
requirement ReqPay "Pay after the visit"
belongs(BucPay, Revenue)
contains(BucPay, Settle)
displays(Settle, PayScreen)
invokes(Settle, SettleApi)
motivates(ReqPay, BucPay)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, _) = build_model(&ast);

    let csv = |kind| list_elements(&model, &kind, &ListFormat::Csv).unwrap();
    assert_eq!(
        csv(ListKind::Actor),
        "id,label,description\nClerk,Clerk,Takes payments.\n"
    );
    assert_eq!(
        csv(ListKind::Buc),
        "id,label,business,usecases,description\nBucPay,Payment,Revenue,Settle,Settles a visit.\n"
    );
    assert!(
        csv(ListKind::Usecase).ends_with(",Settles at the window.,BucPay,PayScreen,SettleApi,,,\n")
    );
    assert!(csv(ListKind::Requirement).contains(",BucPay,"));
}

#[test]
fn export_openapi_projects_api_contracts() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
api CreateOrder "Create order" method POST path "/orders" auth bearer
dto CreateOrderRequest "Create order request" {
  customer_id: Int
}
dto OrderResponse "Order response" {
  order_id: Int
}
request(CreateOrder, CreateOrderRequest)
response(CreateOrder, OrderResponse)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let (json, ext) = export_artifact(&model, &ExportKind::Openapi, &View::whole()).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&json).unwrap();

    assert_eq!(ext, "openapi.json");
    assert_eq!(doc["openapi"], "3.0.3");
    assert_eq!(
        doc["paths"]["/orders"]["post"]["operationId"],
        "CreateOrder"
    );
    assert_eq!(
        doc["paths"]["/orders"]["post"]["security"],
        serde_json::json!([{ "bearer": [] }])
    );
    assert_eq!(
        doc["components"]["schemas"]["CreateOrderRequest"]["required"],
        serde_json::json!(["customer_id"])
    );
}

#[test]
fn export_dbml_projects_logical_data_model() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
entity Customer "Customer" { id: Int @pk }
entity Order "Order" { id: Int @pk  status: Enum(pending, paid) }
relate(Order, Customer, N:1).on_delete(cascade)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let (dbml, ext) = export_artifact(&model, &ExportKind::Dbml, &View::whole()).unwrap();

    assert_eq!(ext, "schema.dbml");
    assert!(dbml.contains("Table Customer"));
    assert!(dbml.contains("Enum Order_status"));
    assert!(dbml.contains("Ref: Order.customer_id > Customer.id [delete: cascade]"));
}

#[test]
fn export_asyncapi_projects_event_catalog() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
usecase SignEncounter "Sign encounter"
event EncounterSigned "Encounter signed"
raises(SignEncounter, EncounterSigned)
outbox(EncounterSigned)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let (json, ext) = export_artifact(&model, &ExportKind::Asyncapi, &View::whole()).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&json).unwrap();

    assert_eq!(ext, "asyncapi.json");
    assert_eq!(doc["asyncapi"], "3.1.0");
    assert_eq!(
        doc["operations"]["publishEncounterSigned"]["action"],
        "send"
    );
    assert_eq!(
        doc["components"]["messages"]["EncounterSigned"]["x-rdra-ish-outbox"],
        true
    );
}

#[test]
fn export_json_schema_projects_dtos_and_entities() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
dto CreateOrderRequest "Create order request" {
  customer_id: Int
  note: String @null
}
entity Order "Order" {
  id: Int @pk
  status: Enum(pending, paid)
}
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let (json, ext) = export_artifact(&model, &ExportKind::JsonSchema, &View::whole()).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&json).unwrap();

    assert_eq!(ext, "json-schema.json");
    assert_eq!(
        doc["$defs"]["Dto.CreateOrderRequest"]["x-rdra-ish-kind"],
        "dto"
    );
    assert_eq!(doc["$defs"]["Entity.Order"]["x-rdra-ish-kind"], "entity");
}

#[test]
fn export_mermaid_er_projects_logical_data_model() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
entity Customer "Customer" { id: Int @pk }
entity Order "Order" { id: Int @pk }
relate(Order, Customer, N:1)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let (mermaid, mermaid_ext) =
        export_artifact(&model, &ExportKind::MermaidEr, &View::whole()).unwrap();

    assert_eq!(mermaid_ext, "er.mmd");
    assert!(mermaid.contains("erDiagram"));
    assert!(mermaid.contains("Order }o--|| Customer"));
}

#[test]
fn list_dto_outputs_fields() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
dto CreateOrderRequest "Create order request" {
  customer_id: Int
  note: String @null
}
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let csv = list_elements(&model, &ListKind::Dto, &ListFormat::Csv).unwrap();
    assert!(csv.contains("dto_id,dto_label,field_name,field_type,required"));
    assert!(csv.contains("CreateOrderRequest,Create order request,customer_id,Int,true"));
    assert!(csv.contains("CreateOrderRequest,Create order request,note,String,false"));
}

#[test]
fn list_field_outputs_ui_metadata_and_entity_column_mapping() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
screen CheckoutScreen "Checkout screen"
field ShippingAddress "Shipping address" access editable required true source actor
entity Order "Order" {
  id: Int @pk
  shipping_address: String
}
contains(CheckoutScreen, ShippingAddress)
maps_field(ShippingAddress, Order.shipping_address)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let csv = list_elements(&model, &ListKind::Field, &ListFormat::Csv).unwrap();
    assert!(csv.contains("field_id,field_label,access,required,source,entity_id,column_name"));
    assert!(
        csv.contains("ShippingAddress,Shipping address,editable,true,actor,Order,shipping_address")
    );
}

#[test]
fn list_entity_outputs_data_modeling_metadata() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
entity Customer "Customer" { id: Int @pk }
entity Order "Order" {
  id: Int @pk
  tenant_id: Int @tenant
  total: Money @check(total >= 0)
  discount: Money
  deleted_at: DateTime @null @soft_delete
  valid_from: DateTime @history
  contact: String @personal
  net_total: Money @derived(total - discount)
}
relate(Order, Customer, N:1).optional().on_delete(set_null).on_update(cascade)
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let csv = list_elements(&model, &ListKind::Entity, &ListFormat::Csv).unwrap();
    assert!(csv.contains("fk_optional,fk_on_delete,fk_on_update"));
    assert!(csv.contains(
        "contact,String,false,false,false,false,,false,,,false,,,false,false,false,,personal"
    ));
    assert!(csv.contains("tenant_id,Int,false,false,false,false,,false,,,false,,"));
    assert!(csv.contains("total,Money,false,false,false,false,,false,,,false,,total >= 0"));
    assert!(csv.contains("deleted_at,DateTime,false,false,false,false,,false,,,true,,"));
    assert!(csv.contains("valid_from,DateTime,false,false,false,false,,false,,,false,,"));
    assert!(csv.contains("net_total,Money,false,false,false,false,,false,,,false,,"));
    assert!(
        csv.contains("customer_id,Int,false,false,false,true,Customer,true,set_null,cascade,true")
    );
    assert!(csv.contains("total - discount"));
}

#[test]
fn list_nfr_outputs_operational_metadata() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
nfr CheckoutLatency "Checkout latency"
  metric p95_latency_ms
  target "<=300"
  window "5m"
  slo "99.9%"
  availability multi_az
  resilience retryable
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let csv = list_elements(&model, &ListKind::Nfr, &ListFormat::Csv).unwrap();
    assert!(csv.contains("id,label,metric,target,window,slo"));
    assert!(csv.contains("CheckoutLatency,Checkout latency,p95_latency_ms,<=300,5m,99.9%"));
    assert!(csv.contains("multi_az,retryable"));
}

#[test]
fn list_constraint_outputs_audit_retention_privacy_metadata() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
constraint AuditRetention "Audit retention"
  audit enabled
  logging structured
  retention "7y"
  privacy restricted
"#;
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {:?}", parse_errors);
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let csv = list_elements(&model, &ListKind::Constraint, &ListFormat::Csv).unwrap();
    assert!(csv.contains("AuditRetention,Audit retention"));
    assert!(csv.contains("enabled,structured,7y,restricted"));
}

#[test]
fn table_list_reports_empty_entity_result() {
    let model = SemanticModel::default();

    let output = list_elements(&model, &ListKind::Entity, &ListFormat::Table).unwrap();

    assert_eq!(output, "No entities found.\n");
}

#[test]
fn table_list_permission_callables() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
usecase BookAppointment "Book Appointment"
api BookingApi "Booking API"
permission ScheduleWrite "Schedule Write"
requires_permission(BookAppointment, ScheduleWrite)
invokes(BookAppointment, BookingApi)
requires_permission(BookingApi, ScheduleWrite)
"#;
    let (ast, _) = parse(src);
    let (model, _) = build_model(&ast);

    let output = list_elements(&model, &ListKind::PermissionCallables, &ListFormat::Table).unwrap();

    assert!(output.contains("PERMISSION_ID"));
    assert!(output.contains("ScheduleWrite"));
    assert!(output.contains("BookAppointment"));
    assert!(output.contains("BookingApi"));
    assert!(output.contains("BookAppointment->BookingApi"));

    let json = list_elements(&model, &ListKind::PermissionCallables, &ListFormat::Json).unwrap();
    assert!(json.contains("\"usecase_api_paths\""));
    assert!(json.contains("BookAppointment->BookingApi"));
}

#[test]
fn table_list_reports_empty_permission_callables() {
    let model = SemanticModel::default();

    let output = list_elements(&model, &ListKind::PermissionCallables, &ListFormat::Table).unwrap();

    assert_eq!(output, "No permissions found.\n");
}

#[test]
fn table_list_actor_permission_audit() {
    use rdra_ish_core::build_model;
    use rdra_ish_syntax::parse;

    let src = r#"
actor Staff "Staff"
usecase BookAppointment "Book Appointment"
api BookingApi "Booking API"
permission ScheduleWrite "Schedule Write"
permission LegacyAdmin "Legacy Admin"
performs(Staff, BookAppointment)
has_permission(Staff, LegacyAdmin)
requires_permission(BookAppointment, ScheduleWrite)
invokes(BookAppointment, BookingApi)
requires_permission(BookingApi, ScheduleWrite)
"#;
    let (ast, _) = parse(src);
    let (model, _) = build_model(&ast);

    let output =
        list_elements(&model, &ListKind::ActorPermissionAudit, &ListFormat::Table).unwrap();

    assert!(output.contains("ACTOR_ID"));
    assert!(output.contains("LegacyAdmin"));
    assert!(output.contains("excess"));
    assert!(output.contains("ScheduleWrite"));
    assert!(output.contains("missing"));
    assert!(output.contains("BookAppointment->BookingApi"));
}

#[test]
fn consistency_warnings_include_permission_and_state_findings() {
    use rdra_ish_core::consistency_diagnostics;

    let src = r#"
actor Staff "Staff"
usecase BookAppointment "Book Appointment"
permission ScheduleWrite "Schedule Write"
entity Appointment "Appointment" {
  id: Int @pk
  status: Enum(draft, booked) @default(draft)
}
performs(Staff, BookAppointment)
requires_permission(BookAppointment, ScheduleWrite)
"#;
    let dir = std::env::temp_dir().join(format!("rdra-ish-cli-tests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("consistency.rdra");
    std::fs::write(&file, src).unwrap();
    let Project {
        program,
        model,
        diags,
        ..
    } = load_project(&[file], None).expect("load model");
    assert!(diags.iter().all(|diag| diag.is_warning));

    let warnings: Vec<_> = consistency_diagnostics(&model)
        .into_iter()
        .map(|d| d.error.to_string())
        .collect();
    let state_findings = state_findings(
        &program,
        &model,
        &Scope::ALL,
        Bounds::STATES,
        Caps::for_instances(1),
    )
    .findings;

    assert!(warnings
        .iter()
        .any(|warning| warning.contains("actor 'Staff' is missing permission 'ScheduleWrite'")));
    let printed: Vec<String> = state_findings.iter().map(ToString::to_string).collect();
    assert!(printed.iter().any(|line| line.starts_with(
        "info[NoCreationPath_Appointment]: state derivation for entity 'Appointment': no creates path"
    )));
    assert!(printed.iter().any(|line| line.starts_with(
        "warning[UnreachableEnumVariant_Appointment_status_booked]: state derivation for entity 'Appointment': enum variant 'status.booked' is unreachable"
    )));
}

#[test]
fn state_diag_message_formats_invariant_violation() {
    let message = state_diag_message(&StateDiag::ConstraintViolated {
        name: "Inv0".to_string(),
        text: InvText::Invariant {
            guards: "status=booked".to_string(),
            requireds: "booked_at=present".to_string(),
        },
        label: None,
        pattern_desc: "status=booked, booked_at=null".to_string(),
        site: Site::bare(ModelRef::EntityInvariant(0)),
        trace: Trace::default(),
    });

    assert_eq!(
        message,
        "invariant violated: when status=booked then booked_at=present is broken by status=booked, booked_at=null"
    );
}

#[test]
fn state_diag_message_formats_cross_invariant_violation() {
    let message = state_diag_message(&StateDiag::ConstraintViolated {
        name: "Cross0".to_string(),
        text: InvText::CrossInvariant {
            entities: "Order, Payment".to_string(),
            guards: "Order.status=paid".to_string(),
            requireds: "Payment.status=captured".to_string(),
        },
        label: None,
        pattern_desc: "Order(status=paid); Payment(status=pending)".to_string(),
        site: Site::bare(ModelRef::CrossInvariant(0)),
        trace: Trace::default(),
    });

    assert_eq!(
        message,
        "multi-entity invariant violated across [Order, Payment]: when Order.status=paid then Payment.status=captured is broken by Order(status=paid); Payment(status=pending)"
    );
}

#[test]
fn state_diag_message_formats_temporal_assertion_violation() {
    let message = state_diag_message(&StateDiag::AfterAssertViolated {
        name: "AfterAssert_ExecuteCertIssue_0".to_string(),
        anchor: "ExecuteCertIssue".to_string(),
        requireds: "CertificateOrder.status=executed".to_string(),
        label: None,
        actual: "CertificateOrder(status=pending)".to_string(),
        site: Site::bare(ModelRef::TemporalAssertion(0)),
        trace: Trace::default(),
    });

    assert_eq!(
        message,
        "temporal assertion violated after 'ExecuteCertIssue': expected CertificateOrder.status=executed, but found CertificateOrder(status=pending)"
    );
}

#[test]
fn state_diag_message_formats_quantifier_violation() {
    let message = state_diag_message(&StateDiag::ConstraintViolated {
        name: "Quant0".to_string(),
        text: InvText::Quantifier {
            anchor: "ClientCertificate".to_string(),
            related: "TerminalCertAssignment".to_string(),
            constraint: "ClientCertificate when (status=revoked) none TerminalCertAssignment where (status=active)".to_string(),
        },
        label: None,
        pattern_desc: "ClientCertificate(status=revoked); TerminalCertAssignment(status=active)"
            .to_string(),
        site: Site::bare(ModelRef::Quantifier(0)),
        trace: Trace::default(),
    });

    assert!(message.starts_with(
        "to-many quantifier constraint is violated from 'ClientCertificate' to 'TerminalCertAssignment'"
    ));
    assert!(message.ends_with(
        "witnessed by ClientCertificate(status=revoked); TerminalCertAssignment(status=active)"
    ));
}

#[test]
fn clinic_ops_attribute_columns_are_variations_not_unreachable_states() {
    let inputs = vec![errors_fixture("samples/clinic-ops")];
    let Project {
        program,
        model,
        diags,
        ..
    } = load_project(&inputs, None).expect("load clinic-ops");
    assert!(
        diags.iter().all(|d| d.is_warning),
        "clinic-ops must load without errors: {diags:?}"
    );

    let findings = state_findings(
        &program,
        &model,
        &Scope::ALL,
        Bounds::STATES,
        Caps::for_instances(1),
    )
    .findings;
    let unreachable_method: Vec<_> = findings
        .iter()
        .filter(|f| f.message.contains("'method'") && f.message.contains("unreachable"))
        .collect();
    assert!(
        unreachable_method.is_empty(),
        "PaymentTransaction.method is chosen by an actor: {unreachable_method:?}"
    );

    let lint = lint_issues(&model, &diags);
    let enum_attributes: Vec<_> = lint
        .iter()
        .filter(|issue| issue.rule == "enum-attribute")
        .map(|issue| issue.message.as_str())
        .collect();
    assert!(enum_attributes.is_empty(), "{enum_attributes:?}");
}

#[test]
fn clinic_ops_conditions_list_their_body_and_derived_links() {
    let inputs = vec![errors_fixture("samples/clinic-ops")];
    let Project { model, diags, .. } = load_project(&inputs, None).expect("load clinic-ops");
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");

    let csv = list_elements(&model, &ListKind::Condition, &ListFormat::Csv).unwrap();
    let mut lines = csv.lines();
    assert_eq!(
        lines.next(),
        Some("id,label,body,variations,state_models,applies_to")
    );
    let rows: Vec<&str> = lines.collect();
    assert_eq!(
        rows,
        vec![
            "AwaitingFollowUp,作成済みでまだ連絡していないケアプラン,(CarePlan.status == 作成済).none(FollowUpMessage),,CarePlan.status,SendFollowUpMessage",
            "BookedPatient,予約済みの患者,\"(Appointment.status == 予約済).along(InsurancePolicy, PatientAccount, Appointment)\",,Appointment.status,BatchVerifyEligibility",
            "ChargeOfSignedEncounter,署名済みの診療記録のコストだけ登録する,\"(Encounter.status in (署名済, 修正済)).along(Charge, Encounter)\",,Encounter.status,CreateCharge",
            "CopayCappedAtLimit,窓口負担は負担割合で計算し、限度額情報があれば限度額までとする,,BurdenRatio|LimitCategory,Appointment.status,CalculateVisitBill",
            "OrderConfirmedByPhysician,医師が確定したオーダ,\"ClinicalOrder.physician_confirmed == true, ClinicalOrder.status == オーダ済\",,ClinicalOrder.status,CollectSpecimen",
            "TransferNotPossible,振替・分割の対象外（負担割合の相違・公費）,,PayerChange,ClaimStatement.status,RecordClaimReturn",
            "UnreferredFirstVisit,紹介状なしの初診で、除外に当たらない,\"Charge.kind == 選定療養（自費）, Appointment.referral == 紹介状なし初診\",ChargeKind|ReferralCategory,,ApplySelectedTreatmentFee",
        ]
    );

    let lint = lint_issues(&model, &diags);
    let condition_findings: Vec<_> = lint
        .iter()
        .filter(|issue| issue.subject_kind == "condition")
        .map(|issue| (issue.rule, issue.subject_id.as_str()))
        .collect();
    assert!(condition_findings.is_empty(), "{condition_findings:?}");
}

#[test]
fn usecase_scope_errors_say_what_to_pass() {
    use crate::cli::DiagramKind;
    use crate::cli::{DiagramArgs, OutputFormat};
    use crate::diagram::run_diagram;
    let out = std::env::temp_dir().join("rdra_ish_usecase_scope_errors");
    let request = |kind: DiagramKind, buc: &[&str], usecase: &[&str]| DiagramArgs {
        inputs: vec![errors_fixture("samples/ec-site")],
        kind,
        format: OutputFormat::Mermaid,
        buc: buc.iter().map(|id| id.to_string()).collect(),
        event: Vec::new(),
        usecase: usecase.iter().map(|id| id.to_string()).collect(),
        entity: Vec::new(),
        all: false,
        actor: Vec::new(),
        title: false,
        legend: false,
        node_kind: Vec::new(),
        edge_kind: Vec::new(),
        out: Some(out.clone()),
    };
    for (request, message) in [
        (
            request(DiagramKind::Rdra, &[], &["Capture"]),
            "--usecase applies only to --kind usecase, robustness, or sequence",
        ),
        (
            request(DiagramKind::Usecase, &["BucPayment"], &["Capture"]),
            "--buc and --usecase cannot be combined; pass one of them",
        ),
        (
            request(DiagramKind::Sequence, &[], &[]),
            "--kind sequence needs exactly one --usecase <id>, --buc <id> for a BUC, or --event <id> for an event chain",
        ),
        (
            request(DiagramKind::Sequence, &[], &["Capture", "Refund"]),
            "--kind sequence needs exactly one --usecase <id>, --buc <id> for a BUC, or --event <id> for an event chain",
        ),
        (
            request(DiagramKind::Usecase, &[], &["NoSuchUc"]),
            "unknown usecase `NoSuchUc`",
        ),
    ] {
        let error = run_diagram(request).unwrap_err();
        assert_eq!(error.to_string(), message);
    }
}

#[test]
fn entity_scope_errors_say_what_to_pass() {
    use crate::cli::DiagramKind;
    use crate::cli::{DiagramArgs, OutputFormat};
    use crate::diagram::run_diagram;
    let out = std::env::temp_dir().join("rdra_ish_entity_scope_errors");
    let request = |kind: DiagramKind, buc: &[&str], entity: &[&str]| DiagramArgs {
        inputs: vec![errors_fixture("samples/ec-site")],
        kind,
        format: OutputFormat::Mermaid,
        buc: buc.iter().map(|id| id.to_string()).collect(),
        event: Vec::new(),
        usecase: Vec::new(),
        entity: entity.iter().map(|id| id.to_string()).collect(),
        all: false,
        actor: Vec::new(),
        title: false,
        legend: false,
        node_kind: Vec::new(),
        edge_kind: Vec::new(),
        out: Some(out.clone()),
    };
    for (request, message) in [
        (
            request(DiagramKind::Flow, &[], &["Order"]),
            "--entity applies only to --kind state (its state models), er and information (it and the entities it relates to), and usecase and robustness (the use cases that touch it)",
        ),
        (
            request(DiagramKind::State, &["BucPayment"], &["Order"]),
            "--buc and --entity cannot be combined; pass one of them",
        ),
        (
            request(DiagramKind::State, &[], &["NoSuchEntity"]),
            "unknown entity `NoSuchEntity`",
        ),
        (
            request(DiagramKind::State, &[], &["Product"]),
            "entity `Product` has no state model",
        ),
    ] {
        let error = run_diagram(request).unwrap_err();
        assert_eq!(error.to_string(), message);
    }
}

#[test]
fn a_deadlocked_model_still_draws_its_state_diagram_with_the_deadlock_coloured() {
    use crate::cli::DiagramKind;
    use crate::cli::{DiagramArgs, OutputFormat};
    use crate::diagram::run_diagram;
    let out = std::env::temp_dir().join("rdra_ish_deadlock_state_diagram");
    run_diagram(DiagramArgs {
        inputs: vec![errors_fixture("samples/formal-verification/deadlock.rdra")],
        kind: DiagramKind::State,
        format: OutputFormat::Mermaid,
        buc: Vec::new(),
        event: Vec::new(),
        usecase: Vec::new(),
        entity: vec!["Order".to_string()],
        all: false,
        actor: Vec::new(),
        title: false,
        legend: false,
        node_kind: Vec::new(),
        edge_kind: Vec::new(),
        out: Some(out.clone()),
    })
    .unwrap();
    let text = std::fs::read_to_string(out.with_extension("mmd")).unwrap();
    assert!(
        text.contains("class state__Order_paid statedeadlock"),
        "{text}"
    );
}

#[test]
fn every_stage_review_command_parses() {
    use crate::cli::Cli;
    use clap::Parser;
    use rdra_ish_core::refinement::{spec, stages};

    for id in stages() {
        for command in spec(id).review_commands("src", "BucOrder", &["Order"]) {
            let argv: Vec<&str> = command.split(' ').collect();
            Cli::try_parse_from(&argv)
                .unwrap_or_else(|e| panic!("{}: `{command}`: {e}", id.slug()));
        }
    }
}

const RULE_MODEL: &str = r#"
entity Appointment "予約" {
  id: Int @pk
  status: Enum(scheduled, checked_in)
  checked_in_at: DateTime @null
}
usecase CheckIn "受付"
transitions(CheckIn, Appointment.status, scheduled -> checked_in)
condition BookedPatient "予約済みの患者"
holds(BookedPatient, Appointment.status == scheduled)
applies_to(BookedPatient, CheckIn)
invariant(Appointment).when(status == checked_in).then(checked_in_at == present).label("受付済の予約には受付時刻がある")
forbidden(Appointment, status == scheduled, checked_in_at == present)
"#;

fn rule_model() -> SemanticModel {
    use rdra_ish_core::build_model;
    let (ast, parse_errors) = rdra_ish_syntax::parse(RULE_MODEL);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, diags) = build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    model
}

#[test]
fn list_rule_markdown_lists_a_labelled_invariant_and_a_condition() {
    let md = list_elements(&rule_model(), &ListKind::Rule, &ListFormat::Markdown).unwrap();

    assert!(
        md.contains("| kind | label | entities | rule | applies_to | site |"),
        "{md}"
    );
    assert!(
        md.contains("| invariant | 受付済の予約には受付時刻がある | Appointment | when Appointment.status == checked_in then Appointment.checked_in_at == present |"),
        "{md}"
    );
    assert!(
        md.contains("| condition | 予約済みの患者 | Appointment | Appointment.status == scheduled | CheckIn |"),
        "{md}"
    );
    assert!(md.contains("| forbidden |  | Appointment |"), "{md}");
}

#[test]
fn list_rule_json_carries_the_columns() {
    let json = list_elements(&rule_model(), &ListKind::Rule, &ListFormat::Json).unwrap();
    assert!(json.contains("\"kind\":\"invariant\""), "{json}");
    assert!(json.contains("\"applies_to\":\"CheckIn\""), "{json}");
}

#[test]
fn list_rule_prints_value_labels_for_every_operator() {
    use rdra_ish_core::build_model;
    let src = r#"
entity Doc "届出" {
  id: Int @pk
  status: Enum(open "受付中", paid "支払済", shipped "発送済", closed "終了")
  note: String @null
}
usecase Pay "支払"
transitions(Pay, Doc.status, open -> paid)
forbidden(Doc, status != open, note == present)
forbidden(Doc, status in (paid, shipped))
forbidden(Doc, status not in (open, closed))
invariant(Doc).when(status in (paid, shipped)).then(status != closed)
"#;
    let (ast, parse_errors) = rdra_ish_syntax::parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, diags) = build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    let csv = list_elements(&model, &ListKind::Rule, &ListFormat::Csv).unwrap();
    for rule in [
        "Doc.status != 受付中",
        "Doc.status in (支払済, 発送済)",
        "Doc.status not in (受付中, 終了)",
        "when Doc.status in (支払済, 発送済) then Doc.status != 終了",
    ] {
        assert!(csv.contains(rule), "missing `{rule}` in\n{csv}");
    }
    assert!(!csv.contains("paid"), "{csv}");
}

#[test]
fn list_rule_site_is_file_and_line_from_a_loaded_project() {
    let inputs = vec![errors_fixture("samples/clinic-ops")];
    let Project { program, model, .. } = load_project(&inputs, None).expect("load clinic-ops");
    let csv = crate::list_output::format_rules(&model, Some(&program), &ListFormat::Csv).unwrap();
    let mut lines = csv.lines();
    assert_eq!(
        lines.next(),
        Some("kind,label,entities,rule,applies_to,site")
    );
    for line in lines {
        let site = line.rsplit(',').next().unwrap();
        let (file, row) = site
            .rsplit_once(':')
            .unwrap_or_else(|| panic!("no site: {line}"));
        assert!(file.ends_with(".rdra"), "{line}");
        assert!(row.parse::<u32>().is_ok(), "{line}");
    }
}

const ROLES_MODEL: &str = r#"
actor Clerk "事務"
actor Idle "待機"
extsystem Gateway "決済"
extsystem Carrier "配送"
business Shop "販売"
business Logistics "物流"
buc BucPay "支払"
buc BucShip "出荷"
buc BucLoose "未分類"
usecase Capture "入金"
usecase Dispatch "発送"
event Authorized "承認"
event Shipped "出荷済"
belongs(BucPay, Shop)
belongs(BucShip, Logistics)
belongs(BucShip, Shop)
contains(BucPay, Capture)
contains(BucShip, Dispatch)
performs(Clerk, BucPay)
performs(Clerk, Dispatch)
raises(Gateway, Authorized)
triggers(Authorized, Capture)
raises(Dispatch, Shipped)
triggers(Shipped, Carrier)
triggers(Shipped, Gateway)
"#;

#[test]
fn list_buc_roles_markdown_has_a_column_per_buc_in_business_order() {
    let (ast, _) = rdra_ish_syntax::parse(ROLES_MODEL);
    let (model, _) = rdra_ish_core::build_model(&ast);
    let md = list_elements(&model, &ListKind::BucRoles, &ListFormat::Markdown).unwrap();
    assert_eq!(
        md,
        "\
| role | kind | 出荷 | 支払 | 未分類 |
| --- | --- | --- | --- | --- |
| 事務 | actor | 担当 | 担当 |  |
| 待機 | actor |  |  |  |
| 配送 | extsystem | イベント受信 |  |  |
| 決済 | extsystem | イベント受信 | イベント送信 |  |
"
    );
}

#[test]
fn list_buc_roles_writes_every_format() {
    let (ast, _) = rdra_ish_syntax::parse(ROLES_MODEL);
    let (model, _) = rdra_ish_core::build_model(&ast);
    let csv = list_elements(&model, &ListKind::BucRoles, &ListFormat::Csv).unwrap();
    assert_eq!(csv.lines().next(), Some("role,kind,出荷,支払,未分類"));
    assert_eq!(csv.lines().count(), 5, "{csv}");
    let json = list_elements(&model, &ListKind::BucRoles, &ListFormat::Json).unwrap();
    assert!(
        json.contains("{\"role\":\"決済\",\"kind\":\"extsystem\",\"出荷\":\"イベント受信\",\"支払\":\"イベント送信\",\"未分類\":\"\"}"),
        "{json}"
    );
    let table = list_elements(&model, &ListKind::BucRoles, &ListFormat::Table).unwrap();
    assert!(table.starts_with("ROLE"), "{table}");
    assert_eq!(table.lines().count(), 6, "{table}");
}

const TRANSITION_MODEL: &str = r#"
actor Clerk "受付係"
actor Nurse "看護師"
buc BucVisit "来院"
usecase CheckIn "受付する"
usecase Cancel "取り消す"
usecase Expire "期限切れにする"
timer Nightly "夜間バッチ"
entity Appointment "予約" {
  id: Int @pk
  status: Enum(booked "予約済", checkedin "受付済", cancelled) @default(booked)
  paid: Bool @default(false)
}
contains(BucVisit, CheckIn)
contains(BucVisit, Expire)
performs(Clerk, BucVisit)
performs(Nurse, Cancel)
triggers(Nightly, Expire)
transitions(Cancel, Appointment.status, booked -> cancelled)
transitions(CheckIn, Appointment.status, booked -> checkedin)
transitions(Expire, Appointment.status, booked -> cancelled)
condition Paid "支払済み"
holds(Paid, Appointment.paid == true)
applies_to(Paid, CheckIn)
condition Traced "追跡のみ"
applies_to(Traced, CheckIn)
"#;

fn transition_model() -> SemanticModel {
    let (ast, parse_errors) = rdra_ish_syntax::parse(TRANSITION_MODEL);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, diags) = rdra_ish_core::build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    model
}

#[test]
fn list_transition_markdown_has_a_row_per_transition_with_guards_and_actors() {
    let md = list_elements(
        &transition_model(),
        &ListKind::Transition,
        &ListFormat::Markdown,
    )
    .unwrap();
    // Rows follow the Enum order of `to`, then the use case id. CheckIn takes the BUC's
    // performer; the timer-started Expire takes no BUC performer; a condition without a
    // `holds` body guards nothing, as in the state diagram.
    assert_eq!(
        md,
        "\
| entity | column | from | to | usecase | guards | actors | site |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Appointment | status | 予約済 (booked) | 受付済 (checkedin) | 受付する (CheckIn) | 支払済み | 受付係 |  |
| Appointment | status | 予約済 (booked) | cancelled (cancelled) | 取り消す (Cancel) |  | 看護師 |  |
| Appointment | status | 予約済 (booked) | cancelled (cancelled) | 期限切れにする (Expire) |  |  |  |
"
    );
}

/// A condition that guards a `chooses` value combines the chosen variation and applies to the
/// value's use case, as one that guards a `transitions` arm combines its state model.
#[test]
fn list_condition_names_the_use_case_and_variation_of_a_value_guard() {
    let src = r#"
variation Scope "範囲" {
  limited "限定"
  free "自由"
}
usecase Draft "応答案の作成"
entity Notice "通知" {
  id: Int @pk
  final: Bool @default(false)
  amendment: Scope
}
updates(Draft, Notice)
condition NotFinal "最後の通知でない"
holds(NotFinal, Notice.final == false)
chooses(Draft, Notice.amendment, free).when(NotFinal)
chooses(Draft, Notice.amendment, limited)
"#;
    let (ast, parse_errors) = rdra_ish_syntax::parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, diags) = rdra_ish_core::build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    let csv = list_elements(&model, &ListKind::Condition, &ListFormat::Csv).unwrap();
    assert!(
        csv.contains("NotFinal,最後の通知でない,Notice.final == false,Scope,,Draft"),
        "{csv}"
    );
}

/// An arm's own `.when(Cond)` joins the guards column of that arm's row only.
#[test]
fn list_transition_guards_name_the_guard_of_one_arm() {
    let src = TRANSITION_MODEL.replace(
        "transitions(Expire, Appointment.status, booked -> cancelled)",
        "transitions(CheckIn, Appointment.status, booked -> cancelled).when(Late)\ncondition Late \"遅刻\"\nholds(Late, Appointment.paid == false)",
    );
    let (ast, parse_errors) = rdra_ish_syntax::parse(&src);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, diags) = rdra_ish_core::build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    let csv = list_elements(&model, &ListKind::Transition, &ListFormat::Csv).unwrap();
    let check_in: Vec<&str> = csv
        .lines()
        .filter(|row| row.contains("(CheckIn)"))
        .collect();
    assert!(
        check_in[0].contains(",受付済 (checkedin),受付する (CheckIn),支払済み,"),
        "{csv}"
    );
    assert!(
        check_in[1].contains(",cancelled (cancelled),受付する (CheckIn),支払済み|遅刻,"),
        "{csv}"
    );
}

/// The arms of a choice (one use case, one `from`) are a row each, so the list shows every
/// outcome the actor can pick.
#[test]
fn list_transition_has_a_row_per_arm_of_a_choice() {
    let src = TRANSITION_MODEL.replace(
        "transitions(Expire, Appointment.status, booked -> cancelled)",
        "transitions(CheckIn, Appointment.status, booked -> cancelled)",
    );
    let (ast, parse_errors) = rdra_ish_syntax::parse(&src);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, _) = rdra_ish_core::build_model(&ast);
    let csv = list_elements(&model, &ListKind::Transition, &ListFormat::Csv).unwrap();
    let check_in: Vec<&str> = csv
        .lines()
        .filter(|row| row.contains("(CheckIn)"))
        .collect();
    assert_eq!(check_in.len(), 2, "{csv}");
    assert!(
        check_in[0].contains(",予約済 (booked),受付済 (checkedin),"),
        "{csv}"
    );
    assert!(
        check_in[1].contains(",予約済 (booked),cancelled (cancelled),"),
        "{csv}"
    );
}

#[test]
fn list_transition_writes_every_format() {
    let model = transition_model();
    let csv = list_elements(&model, &ListKind::Transition, &ListFormat::Csv).unwrap();
    assert_eq!(
        csv.lines().next(),
        Some("entity,column,from,to,usecase,guards,actors,site")
    );
    assert_eq!(csv.lines().count(), 4, "{csv}");
    let json = list_elements(&model, &ListKind::Transition, &ListFormat::Json).unwrap();
    assert!(
        json.contains("{\"entity\":\"Appointment\",\"column\":\"status\",\"from\":\"予約済 (booked)\",\"to\":\"受付済 (checkedin)\",\"usecase\":\"受付する (CheckIn)\",\"guards\":\"支払済み\",\"actors\":\"受付係\",\"site\":\"\"}"),
        "{json}"
    );
    let table = list_elements(&model, &ListKind::Transition, &ListFormat::Table).unwrap();
    assert!(table.starts_with("ENTITY"), "{table}");
    assert_eq!(table.lines().count(), 5, "{table}");
}

#[test]
fn list_transition_site_is_file_and_line_from_a_loaded_project() {
    let inputs = vec![errors_fixture("samples/clinic-ops")];
    let Project { program, model, .. } = load_project(&inputs, None).expect("load clinic-ops");
    let csv =
        crate::list_output::format_transitions(&model, Some(&program), &ListFormat::Csv).unwrap();
    let rows: Vec<&str> = csv.lines().skip(1).collect();
    assert!(
        rows.iter()
            .any(|row| row.starts_with("Appointment,status,")),
        "{csv}"
    );
    for row in rows {
        let site = row.rsplit(',').next().unwrap();
        let (file, line) = site
            .rsplit_once(':')
            .unwrap_or_else(|| panic!("no site: {row}"));
        assert!(file.ends_with(".rdra"), "{row}");
        assert!(line.parse::<u32>().is_ok(), "{row}");
    }
}

const SCREEN_TRANSITION_MODEL: &str = r#"
buc BucShop "購入"
usecase Search "探す"
usecase Pay "支払う"
screen Top "トップ"
screen Cart "カート"
screen Done "完了"
contains(BucShop, Search)
contains(BucShop, Pay)
displays(Search, Top)
displays(Pay, Cart)
navigates(Top, Cart).via(Search)
navigates(Cart, Done).via(Pay)
navigates(Done, Top)
"#;

/// One row per declared `navigates`, in declaration order; the `.via` use case and its BUCs
/// are empty for one without `.via`, and the business order is not listed.
#[test]
fn list_screen_transition_has_a_row_per_navigates() {
    let (ast, parse_errors) = rdra_ish_syntax::parse(SCREEN_TRANSITION_MODEL);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, diags) = rdra_ish_core::build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    let csv = list_elements(&model, &ListKind::ScreenTransition, &ListFormat::Csv).unwrap();
    assert_eq!(
        csv,
        "\
from,to,usecase,usecase_label,bucs,site
Top,Cart,Search,探す,BucShop,
Cart,Done,Pay,支払う,BucShop,
Done,Top,,,,
"
    );
    let json = list_elements(&model, &ListKind::ScreenTransition, &ListFormat::Json).unwrap();
    let rows: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(
        rows[0],
        serde_json::json!({
            "from": "Top", "to": "Cart", "usecase": "Search",
            "usecase_label": "探す", "bucs": "BucShop", "site": ""
        })
    );
    assert_eq!(rows.as_array().unwrap().len(), 3);
}

#[test]
fn list_screen_transition_without_navigates_says_so() {
    let (ast, _) = rdra_ish_syntax::parse("screen Top \"トップ\"\n");
    let (model, _) = rdra_ish_core::build_model(&ast);
    let table = list_elements(&model, &ListKind::ScreenTransition, &ListFormat::Table).unwrap();
    assert_eq!(table, "No screen transitions found.\n");
}

const FACTS_MODEL: &str = r#"
actor Clerk "店員"
actor Manager "店長"
extsystem Gateway "決済代行"
buc BucShop "購入"
flow ShopFlow "購入の流れ"
step Order "注文"
step Settle "精算"
step Refuse "拒否"
step Loose "流れの外"
usecase Place "注文する"
usecase Capture "確定する"
usecase Sweep "掃除する"
event Placed "注文された"
timer Nightly "毎晩"
screen Cart "カート"
field NoteField "備考"
medium Terminal "端末"
permission Sell "販売"
variation Method "支払方法" {
  cash "現金"
  card "カード"
}
api PlaceApi "注文 API"
api SpareApi "未使用 API"
dto PlaceRequest "PlaceRequest" {
  note: String
}
dto PlaceResponse "PlaceResponse" {
  id: Int
}
dto PlaceError "PlaceError" {
  code: Int
}
entity Shop "店" {
  id: Int @pk
  open: Bool
}
entity Order "注文" {
  id: Int @pk
  status: Enum(open "受付", paid, void) @default(open)
  method: Method @default(card)
  total: Int
  paid_total: Int
  paid_at: DateTime @null
  stock: Int
  selling: Int
}
relate(Order, Shop, N:1).optional()
condition ShopOpen "開店中"
holds(ShopOpen, Shop.open == true)
performs(Clerk, Place)
performs(Manager, BucShop)
contains(BucShop, Place)
contains(BucShop, Capture)
contains(BucShop, ShopFlow)
contains(ShopFlow, Order)
contains(ShopFlow, Settle)
contains(ShopFlow, Refuse)
performs(Clerk, Order)
covers(Order, Place)
covers(Order, PlaceApi)
covers(Settle, Placed)
covers(Settle, Nightly)
precedes(Order, Settle)
precedes(Order, Refuse)
branches(Order, Refuse)
excepts(Settle, Refuse)
repeats(Refuse, Order)
displays(Place, Cart)
contains(Cart, NoteField)
invokes(Place, PlaceApi)
creates(PlaceApi, Order)
deletes(SpareApi, Shop)
updates(Capture, Order)
request(PlaceApi, PlaceRequest)
response(PlaceApi, PlaceResponse)
error_response(PlaceApi, PlaceError)
requires_permission(PlaceApi, Sell)
requires_permission(Place, Sell)
requires_medium(Place, Terminal)
transitions(Capture, Order.status, (open, void) -> paid).when(ShopOpen)
sets(Capture, Order.paid_at == present)
sets(Capture, Order.paid_total == Order.total)
sets(Capture, Order.total == Order.total + 1)
sets(Sweep, Order.paid_at == null).when(ShopOpen)
chooses(Place, Order.method, cash).when(ShopOpen)
chooses(Capture, Order.method)
drives(Sweep, Order.stock < selling, true)
unlinks(Sweep, Order, Shop)
raises(Place, Placed)
raises(Gateway, Placed)
triggers(Placed, Capture)
triggers(Placed, Gateway)
triggers(Nightly, BucShop)
"#;

fn facts_rows(kind: ListKind) -> Vec<Vec<String>> {
    let (ast, parse_errors) = rdra_ish_syntax::parse(FACTS_MODEL);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, diags) = rdra_ish_core::build_model(&ast);
    assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
    let csv = list_elements(&model, &kind, &ListFormat::Csv).unwrap();
    csv.lines()
        .map(|line| line.split(',').map(str::to_string).collect())
        .collect()
}

fn assert_rows(kind: ListKind, expected: &str) {
    let rows: Vec<String> = facts_rows(kind).iter().map(|r| r.join(",")).collect();
    assert_eq!(rows.join("\n"), expected.trim());
}

#[test]
fn list_effect_has_a_row_per_declared_write() {
    assert_rows(
        ListKind::Effect,
        r#"
usecase,op,entity,column,from,to,via,condition,site
Place,create,Order,,,,PlaceApi,,
,delete,Shop,,,,SpareApi,,
Capture,update,Order,,,,,,
Capture,transition,Order,status,open,paid,,Shop.open == true,
Capture,transition,Order,status,void,paid,,Shop.open == true,
Capture,set,Order,paid_at,,present,,,
Capture,set,Order,paid_total,,Order.total,,,
Capture,set,Order,total,,Order.total + 1,,,
Sweep,set,Order,paid_at,,null,,Shop.open == true,
Place,choose,Order,method,,cash,,Shop.open == true,
Capture,choose,Order,method,,,,,
Sweep,drive,Order,stock,,stock < selling is true,,,
Sweep,unlink,Order,shop_id,,Shop,,,
"#,
    );
}

#[test]
fn list_event_flow_has_a_row_per_raises_and_triggers() {
    assert_rows(
        ListKind::EventFlow,
        r#"
event,event_label,event_kind,direction,node_kind,node,bucs,site
Placed,注文された,event,raised_by,usecase,Place,BucShop,
Placed,注文された,event,raised_by,extsystem,Gateway,,
Placed,注文された,event,starts,usecase,Capture,BucShop,
Placed,注文された,event,starts,extsystem,Gateway,,
Nightly,毎晩,timer,starts,buc,BucShop,BucShop,
"#,
    );
}

#[test]
fn list_flow_step_has_a_row_per_step_with_its_edges() {
    assert_rows(
        ListKind::FlowStep,
        r#"
flow,flow_label,bucs,step,step_label,actors,usecases,apis,events,next,branches,exceptions,repeats,site
ShopFlow,購入の流れ,BucShop,Order,注文,Clerk,Place,PlaceApi,,Settle|Refuse,Refuse,,,
ShopFlow,購入の流れ,BucShop,Settle,精算,,,,Placed|Nightly,,,Refuse,,
ShopFlow,購入の流れ,BucShop,Refuse,拒否,,,,,,,,Order,
,,,Loose,流れの外,,,,,,,,,
"#,
    );
}

#[test]
fn list_value_has_a_row_per_enumerated_value() {
    assert_rows(
        ListKind::Value,
        r#"
entity,column,type,value,label,is_default,site
Order,status,,open,受付,true,
Order,status,,paid,,false,
Order,status,,void,,false,
Order,method,Method,cash,現金,false,
Order,method,Method,card,カード,true,
"#,
    );
}

/// The columns appended to `usecase`, `api` and `field`.
#[test]
fn list_usecase_api_and_field_end_with_their_links() {
    let tail = |kind, id: &str, n: usize| {
        let rows = facts_rows(kind);
        let cells = |row: &[String]| row[row.len() - n..].join(",");
        let row = rows.iter().find(|r| r[0] == id).unwrap();
        (cells(&rows[0]), cells(row))
    };
    assert_eq!(
        tail(ListKind::Usecase, "Place", 3),
        (
            "actors,permissions,media".into(),
            "Clerk|Manager,Sell,Terminal".into()
        )
    );
    assert_eq!(
        tail(ListKind::Api, "PlaceApi", 4),
        (
            "request,responses,errors,permissions".into(),
            "PlaceRequest,PlaceResponse,PlaceError,Sell".into()
        )
    );
    assert_eq!(
        tail(ListKind::Field, "NoteField", 1),
        ("screens".into(), "Cart".into())
    );
}

#[test]
fn list_fact_sites_are_file_and_line_from_a_loaded_project() {
    let session = crate::session::Session::load(&[errors_fixture("samples/clinic-ops")]).unwrap();
    for kind in ["effect", "event-flow", "flow-step", "value"] {
        let json = session.list(&["--kind", kind, "--format", "json"]).unwrap();
        let rows: Vec<std::collections::HashMap<String, String>> =
            serde_json::from_str(&json).unwrap();
        assert!(!rows.is_empty(), "{kind}");
        for row in rows {
            let (file, line) = row["site"].rsplit_once(':').expect(kind);
            assert!(file.ends_with(".rdra"), "{kind}: {file}");
            assert!(line.parse::<u32>().is_ok(), "{kind}: {line}");
        }
    }
}
