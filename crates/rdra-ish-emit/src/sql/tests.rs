use super::*;
use rdra_ish_core::build_model;
use rdra_ish_syntax::parse;

fn model_from(src: &str) -> SemanticModel {
    let (ast, errors) = parse(src);
    assert!(errors.is_empty(), "parse errors: {errors:?}");
    let (model, diags) = build_model(&ast);
    let errors: Vec<_> = diags.iter().filter(|d| !d.is_warning).collect();
    assert!(errors.is_empty(), "diagnostics: {errors:?}");
    model
}

fn sql(src: &str, dialect: Dialect) -> String {
    SqlEmitter { dialect }
        .emit(&model_from(src), &View::whole())
        .unwrap()
}

const SHOP: &str = r#"
entity Customer "Customer" {
  id: Int @pk
  email: String @unique
}
entity Order "Order" {
  id: Int @pk
  status: Enum(pending, paid, shipped) @default(pending)
  total: Money @check(total >= 0)
  discount: Money @default(0)
  paid_at: DateTime @null
  qty: Int @null @check(qty == null or qty >= 1)
  net_total: Money @derived(total - discount)
  method: PaymentMethod
}
variation PaymentMethod "Payment method" {
  card
  cash
}
relate(Order, Customer, N:1).on_delete(cascade)
forbidden(Order, status == shipped, paid_at == null).label("a shipped order is paid")
invariant(Order).when(status == paid).then(paid_at == present)
required(Order, total >= discount)
exclusive(Order, status == pending, paid_at == present)
"#;

#[test]
fn postgres_declares_enum_types_and_adds_foreign_keys_after_the_tables() {
    let out = sql(SHOP, Dialect::Postgres);
    assert!(out.contains("CREATE TYPE \"Order_status\" AS ENUM ('pending', 'paid', 'shipped');"));
    assert!(out.contains("CREATE TYPE \"PaymentMethod\" AS ENUM ('card', 'cash');"));
    assert!(out.contains("  \"status\" \"Order_status\" NOT NULL DEFAULT 'pending',"));
    assert!(out.contains("  \"method\" \"PaymentMethod\" NOT NULL,"));
    assert!(out.contains("  \"paid_at\" TIMESTAMPTZ,"));
    assert!(out.contains("  \"discount\" NUMERIC NOT NULL DEFAULT 0,"));
    assert!(out.contains("  UNIQUE (\"email\")"));
    let alter = "ALTER TABLE \"Order\" ADD CONSTRAINT \"Order_customer_id_fkey\" FOREIGN KEY (\"customer_id\") REFERENCES \"Customer\" (\"id\") ON DELETE CASCADE;";
    assert!(out.contains(alter), "{out}");
    let tables_end = out.rfind("CREATE TABLE").unwrap();
    assert!(out.find(alter).unwrap() > tables_end, "{out}");
}

#[test]
fn sqlite_checks_enum_values_and_declares_foreign_keys_inline() {
    let out = sql(SHOP, Dialect::Sqlite);
    assert!(!out.contains("CREATE TYPE"), "{out}");
    assert!(out.contains("  \"status\" TEXT NOT NULL DEFAULT 'pending',"));
    assert!(out.contains(
        "  CONSTRAINT \"Order_status_values\" CHECK (\"status\" IN ('pending', 'paid', 'shipped'))"
    ));
    assert!(out.contains("  CONSTRAINT \"Order_customer_id_fkey\" FOREIGN KEY (\"customer_id\") REFERENCES \"Customer\" (\"id\") ON DELETE CASCADE"));
    assert!(!out.contains("ALTER TABLE"), "{out}");
}

/// A rule reads a null operand as false except `!=`, so each comparison on a nullable
/// column says what a null means; a `NOT NULL` column needs no guard.
#[test]
fn entity_rules_become_two_valued_checks_with_the_names_check_reports() {
    let out = sql(SHOP, Dialect::Postgres);
    for line in [
        "CONSTRAINT \"Check_Order_total_0\" CHECK (\"total\" >= 0)",
        "CONSTRAINT \"Check_Order_qty_0\" CHECK ((\"qty\" IS NULL) OR ((\"qty\" IS NOT NULL AND \"qty\" >= 1)))",
        "CONSTRAINT \"Forbidden_Order_0\" CHECK (NOT (\"status\" = 'shipped' AND \"paid_at\" IS NULL))",
        "CONSTRAINT \"Inv_Order_0\" CHECK (NOT (\"status\" = 'paid') OR (\"paid_at\" IS NOT NULL))",
        "CONSTRAINT \"Required_Order_0\" CHECK (\"total\" >= \"discount\")",
        "CONSTRAINT \"Exclusive_Order_0\" CHECK ((CASE WHEN \"status\" = 'pending' THEN 1 ELSE 0 END) + (CASE WHEN \"paid_at\" IS NOT NULL THEN 1 ELSE 0 END) <= 1)",
    ] {
        assert!(out.contains(line), "missing {line}\n{out}");
    }
}

#[test]
fn a_derived_column_is_generated_and_the_foreign_key_is_indexed() {
    let out = sql(SHOP, Dialect::Postgres);
    assert!(
        out.contains("  \"net_total\" NUMERIC NOT NULL GENERATED ALWAYS AS (\"total\" - \"discount\") STORED /* derived: total - discount */,"),
        "{out}"
    );
    assert!(out.contains("CREATE INDEX \"Order_customer_id_idx\" ON \"Order\" (\"customer_id\");"));
    let sqlite = sql(SHOP, Dialect::Sqlite);
    assert!(sqlite.contains(
        "NUMERIC NOT NULL GENERATED ALWAYS AS (round(\"total\" - \"discount\", 8)) VIRTUAL"
    ));
}

/// PostgreSQL takes no time with a zone plus an interval in a generated column, since it depends
/// on the zone of the session; SQLite's functions drop the offset of a `DateTime`, so the
/// generated stores write that one.
#[test]
fn a_derived_date_is_generated_where_the_dialect_can_compute_it() {
    let model = r#"
entity Loan "Loan" {
  id: Int @pk
  lent_on: Date
  due_on: Date @derived(lent_on + days(14))
  warn_on: Date @derived(due_on - days(3))
  at: DateTime @null
  until: DateTime @null @derived(at + hours(36))
}
"#;
    let has = |dialect, line: &str| {
        let out = sql(model, dialect);
        assert!(out.contains(line), "{line}\n{out}");
    };
    has(
        Dialect::Postgres,
        "\"due_on\" DATE NOT NULL GENERATED ALWAYS AS (\"lent_on\" + 14) STORED",
    );
    has(
        Dialect::Postgres,
        "\"warn_on\" DATE NOT NULL GENERATED ALWAYS AS ((\"lent_on\" + 14) - 3) STORED",
    );
    has(
        Dialect::Postgres,
        "\"until\" TIMESTAMPTZ GENERATED ALWAYS AS ((\"at\" AT TIME ZONE 'UTC' + INTERVAL '36 hours') AT TIME ZONE 'UTC') STORED",
    );
    has(
        Dialect::Sqlite,
        "\"due_on\" TEXT NOT NULL GENERATED ALWAYS AS (date(\"lent_on\", '+14 days')) VIRTUAL",
    );
    has(
        Dialect::Sqlite,
        "\"until\" TEXT /* derived: at + hours(36) */",
    );
}

/// A logical `@derived` `in` is SQL's `IN`, null on a null operand, unless it lists `null` or
/// `present`: then it is the `or` of its equalities, which test `IS NULL` / `IS NOT NULL`
/// rather than `= NULL` (#374).
#[test]
fn a_derived_in_list_with_null_or_present_tests_null_itself() {
    let out = sql(
        r#"
entity Item "Item" {
  id: Int @pk
  qty: Int @null
  k: Enum(red, blue) @null
  dq: Bool @null @derived(qty in (1, 2))
  dz: Bool @null @derived(qty in (1, null))
  dp: Bool @null @derived(k not in (red, present))
}
"#,
        Dialect::Postgres,
    );
    for line in [
        "\"dq\" BOOLEAN GENERATED ALWAYS AS (\"qty\" IN (1, 2)) STORED",
        "\"dz\" BOOLEAN GENERATED ALWAYS AS ((\"qty\" = 1 OR \"qty\" IS NULL)) STORED",
        "\"dp\" BOOLEAN GENERATED ALWAYS AS (NOT (\"k\" = 'red' OR \"k\" IS NOT NULL)) STORED",
    ] {
        assert!(out.contains(line), "missing {line}\n{out}");
    }
}

/// A key that the primary key, a unique set, or an `@index` already leads needs no index of
/// its own.
#[test]
fn a_foreign_key_an_index_already_leads_gets_no_second_index() {
    let out = sql(
        r#"
entity Order "Order" { id: Int @pk }
entity Line "Line" {
  id: Int @pk
  no: Int @index(order_id, no)
}
entity Note "Note" { id: Int @pk }
relate(Line, Order, N:1)
relate(Note, Order, 1:1)
"#,
        Dialect::Postgres,
    );
    assert!(
        out.contains("CREATE INDEX \"Line_order_id_no_idx\" ON \"Line\" (\"order_id\", \"no\");")
    );
    assert!(!out.contains("\"Line_order_id_idx\""), "{out}");
    assert!(out.contains("UNIQUE (\"order_id\")"), "{out}");
    assert!(!out.contains("\"Note_order_id_idx\""), "{out}");
}

/// What a `CHECK` cannot say closes the script, by the name `check` reports.
#[test]
fn rules_the_schema_cannot_enforce_are_listed_as_obligations() {
    let out = sql(
        r#"
entity Order "Order" {
  id: Int @pk
  status: Enum(open, paid) @default(open)
  due_at: DateTime @null
}
entity Payment "Payment" {
  id: Int @pk
  status: Enum(pending, captured) @default(pending)
}
relate(Payment, Order, N:1)
relate(Line, Order, 1..*:1)
entity Line "Line" { id: Int @pk }
forbidden(Order, status == open, due_at < now)
forbidden(Order, Payment, Order.status == open, Payment.status == captured).along(Order, Payment)
condition Late "late"
holds(Late, Order.status == open)
forbidden(Order, status == paid).when(Late)
"#,
        Dialect::Postgres,
    );
    let tail = &out[out
        .find("-- Not enforced by this schema")
        .expect("an obligations block")..];
    for line in [
        "-- Forbidden_Order_0 (reads now): status == open, due_at < now",
        "-- Forbidden_Order_1 (guarded by a condition): status == paid",
        "-- MultiForbidden_Order_0 (several entities):",
        "-- MinCard_Line_Order (minimum cardinality):",
    ] {
        assert!(tail.contains(line), "missing {line}\n{tail}");
    }
    assert!(!out.contains("CONSTRAINT \"Forbidden_Order_0\""), "{out}");
}

const DETAILED: &str = r#"
entity Customer "Customer" {
  id: String @pk @generated(uuid)
  email: String(255) @unique
  created_at: DateTime(tz) @default(now())
  updated_at: DateTime(local) @default(now()) @on_update(now())
}
entity Order "Order" {
  id: Int @pk @generated(identity)
  total: Decimal(10, 2)
  ordered_on: Date @default(now())
}
relate(Order, Customer, N:1)
"#;

#[test]
fn type_detail_and_computed_defaults_reach_postgres() {
    let out = sql(DETAILED, Dialect::Postgres);
    for line in [
        "  \"id\" TEXT NOT NULL DEFAULT gen_random_uuid()::text,",
        "  \"email\" VARCHAR(255) NOT NULL,",
        "  \"created_at\" TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,",
        "  \"updated_at\" TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP /* on update: now() (trigger or application) */,",
        "  \"id\" BIGINT NOT NULL GENERATED BY DEFAULT AS IDENTITY,",
        "  \"total\" NUMERIC(10, 2) NOT NULL,",
        "  \"ordered_on\" DATE NOT NULL DEFAULT CURRENT_DATE,",
        // A key column stores what the parent's key stores.
        "  \"customer_id\" TEXT NOT NULL",
    ] {
        assert!(out.contains(line), "missing {line}\n{out}");
    }
}

/// SQLite numbers a single INTEGER primary key itself and has no UUID function.
#[test]
fn sqlite_leaves_identity_to_the_rowid_and_uuid_to_the_application() {
    let out = sql(DETAILED, Dialect::Sqlite);
    assert!(out.contains("  \"id\" INTEGER NOT NULL,"), "{out}");
    assert!(
        out.contains("  \"id\" TEXT NOT NULL /* uuid generated by the application */,"),
        "{out}"
    );
    assert!(out.contains("  \"email\" VARCHAR(255) NOT NULL,"), "{out}");
}

const CONDITIONS: &str = r#"
entity P "P" {
  code: String(2..4) @pk
  price: Decimal(8, 2) @range(0.01..9999.99)
  debt: Money @null @range(*..-0.5)
  memo: String(1..*) @null
  name: String(5)
}
entity L "L" { id: Int @pk }
relate(L, P, N:1)
"#;

/// A `@range` and a length are `CHECK`s where the type of the column does not hold them, and
/// not on a foreign key, whose parent is held to them.
#[test]
fn value_conditions_are_checks() {
    let shared = [
        "CONSTRAINT \"Range_P_price\" CHECK (\"price\" >= 0.01 AND \"price\" <= 9999.99)",
        "CONSTRAINT \"Range_P_debt\" CHECK (\"debt\" <= -0.5)",
    ];
    for (dialect, own) in [
        (
            Dialect::Postgres,
            vec![
                "CONSTRAINT \"Length_P_code\" CHECK (char_length(\"code\") >= 2)",
                "CONSTRAINT \"Length_P_memo\" CHECK (char_length(\"memo\") >= 1)",
            ],
        ),
        (
            Dialect::Sqlite,
            vec![
                "CONSTRAINT \"Length_P_code\" CHECK (length(\"code\") >= 2 AND length(\"code\") <= 4)",
                "CONSTRAINT \"Length_P_memo\" CHECK (length(\"memo\") >= 1)",
                "CONSTRAINT \"Length_P_name\" CHECK (length(\"name\") <= 5)",
                "CONSTRAINT \"P_debt_finite\" CHECK (\"debt\" BETWEEN -1e308 AND 1e308)",
                "CONSTRAINT \"P_price_finite\" CHECK (\"price\" BETWEEN -1e308 AND 1e308)",
            ],
        ),
    ] {
        let out = sql(CONDITIONS, dialect);
        for line in shared.iter().chain(&own) {
            assert!(out.contains(line), "missing {line}\n{out}");
        }
        assert_eq!(out.matches("CHECK (").count(), shared.len() + own.len(), "{out}");
    }
}

/// PostgreSQL checks an email address, quotes and all, and SQLite's script lists the rule.
#[test]
fn a_format_is_a_check_where_the_database_has_expressions() {
    let model = "entity P \"P\" { id: Int @pk  mail: String(254) @format(email) @null }\n";
    let postgres = sql(model, Dialect::Postgres);
    assert!(
        postgres.contains("CONSTRAINT \"Format_P_mail\" CHECK (\"mail\" ~ '^[a-zA-Z0-9.!#$%&''*+"),
        "{postgres}"
    );
    let sqlite = sql(model, Dialect::Sqlite);
    let (tables, listed) = sqlite.split_once("Not enforced by this schema").unwrap();
    assert!(!tables.contains("Format_"), "{sqlite}");
    assert!(
        listed.contains("Format_P_mail") && listed.contains("mail is an email address"),
        "{sqlite}"
    );
}

/// PostgreSQL cuts a name at 63 bytes, so two that differ after that would be one.
#[test]
fn long_made_names_stay_apart() {
    let column = "c".repeat(60);
    let model = format!(
        "entity P \"P\" {{\n  id: Int @pk\n  {column}a: Int @range(1..5) @index\n  {column}b: Int @range(1..5) @index\n}}\n"
    );
    let out = sql(&model, Dialect::Postgres);
    let mut names: Vec<&str> = (out.split('"').skip(1).step_by(2))
        .filter(|name| name.starts_with("Range_P_") || name.starts_with("P_c"))
        .collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 4, "{out}");
    assert!(names.iter().all(|name| name.len() == 63), "{names:?}");
}

/// The numbers of an identity start inside the range of the column.
#[test]
fn an_identity_starts_in_its_range() {
    for (range, clause) in [
        ("@range(100..*)", "IDENTITY (START WITH 100 MINVALUE 100),"),
        ("@range(-5..5)", "IDENTITY,"),
    ] {
        let model = format!("entity P \"P\" {{ id: Int @pk @generated(identity) {range} }}\n");
        let out = sql(&model, Dialect::Postgres);
        assert!(out.contains(clause), "{out}");
    }
}

const SCHEMA_NAMES: &str = r#"
entity Product "Product" table "products" {
  id: Int @pk
  sku: String(32) @unique
  code: String @unique
  tenant_id: Int @tenant
  name: String @unique(tenant_id, name)
  version: Int @version
  deleted_at: DateTime @null @soft_delete
}
entity Line "Line" table "order_lines" { id: Int @pk }
entity Note "Note" { id: Int @pk }
relate(Line, Product, N:1).references(sku)
relate(Note, Product, 1:1)
"#;

/// On an entity with a soft-delete marker a declared unique set holds among live rows; a
/// set a foreign key references stays a full constraint.
#[test]
fn soft_deleted_entities_keep_declared_uniques_among_live_rows() {
    let out = sql(SCHEMA_NAMES, Dialect::Postgres);
    for line in [
        "CREATE UNIQUE INDEX \"products_code_live_key\" ON \"products\" (\"code\") WHERE \"deleted_at\" IS NULL;",
        "CREATE UNIQUE INDEX \"products_tenant_id_name_live_key\" ON \"products\" (\"tenant_id\", \"name\") WHERE \"deleted_at\" IS NULL;",
        "  UNIQUE (\"sku\")",
    ] {
        assert!(out.contains(line), "missing {line}\n{out}");
    }
    assert!(!out.contains("\"products_sku_live_key\""), "{out}");
    assert!(!out.contains("  UNIQUE (\"code\")"), "{out}");
}

#[test]
fn physical_names_references_and_version_reach_the_schema() {
    let out = sql(SCHEMA_NAMES, Dialect::Postgres);
    for line in [
        "CREATE TABLE \"products\" (",
        "CREATE TABLE \"order_lines\" (",
        "  \"product_sku\" VARCHAR(32) NOT NULL,",
        "ALTER TABLE \"order_lines\" ADD CONSTRAINT \"order_lines_product_sku_fkey\" FOREIGN KEY (\"product_sku\") REFERENCES \"products\" (\"sku\");",
        "  \"version\" BIGINT NOT NULL DEFAULT 1 /* version: each update checks it and adds 1 */,",
    ] {
        assert!(out.contains(line), "missing {line}\n{out}");
    }
}

const READS: &str = r#"
entity Order "Order" table "orders" {
  id: Int @pk
  status: Enum(open, paid)
  amount: Money
  created_at: DateTime
  deleted_at: DateTime @null @soft_delete
}
usecase ListOrders "List orders"
usecase CountOrders "Count orders"
reads(ListOrders, Order).by(status).order(created_at.desc).page(cursor)
reads(ListOrders, Order).order(amount, created_at.desc).page(offset)
reads(CountOrders, Order).by(status).count()
"#;

/// The indexes the reads want close the script as comments, then each read as a `SELECT`
/// over live rows. A cursor takes two: its first page, and the page after a row.
#[test]
fn declared_reads_become_suggested_indexes_and_selects() {
    let out = sql(READS, Dialect::Postgres);
    for line in [
        "-- CREATE INDEX \"orders_status_created_at_id_idx\" ON \"orders\" (\"status\", \"created_at\" DESC, \"id\" DESC); -- ListOrders, CountOrders",
        "-- CREATE INDEX \"orders_amount_created_at_idx\" ON \"orders\" (\"amount\", \"created_at\" DESC); -- ListOrders",
        "-- ListOrders reads Order, the first page:\n--   SELECT \"id\", \"status\", \"amount\", \"created_at\", \"deleted_at\" FROM \"orders\" WHERE \"status\" = $1 AND \"deleted_at\" IS NULL ORDER BY \"created_at\" DESC, \"id\" DESC LIMIT $2;",
        "-- ListOrders reads Order, the page after a row:\n--   SELECT \"id\", \"status\", \"amount\", \"created_at\", \"deleted_at\" FROM \"orders\" WHERE \"status\" = $1 AND \"deleted_at\" IS NULL AND (\"created_at\", \"id\") < ($2, $3) ORDER BY \"created_at\" DESC, \"id\" DESC LIMIT $4;",
        "--   SELECT \"id\", \"status\", \"amount\", \"created_at\", \"deleted_at\" FROM \"orders\" WHERE \"deleted_at\" IS NULL ORDER BY \"amount\", \"created_at\" DESC, \"id\" DESC LIMIT $1 OFFSET $2;",
        "--   SELECT count(*) AS count FROM \"orders\" WHERE \"status\" = $1 AND \"deleted_at\" IS NULL;",
    ] {
        assert!(out.contains(line), "missing {line}\n{out}");
    }
    assert!(!sql(SHOP, Dialect::Postgres).contains("Reads the model declares"));
}

/// The declared reads as typed queries: a name each, the parameters in the order of their
/// placeholders, and the column of the model that each value belongs to.
#[test]
fn declared_reads_are_typed_queries() {
    let model = model_from(READS);
    let column = |c: &str| ValueType::column("Order", c);
    let params = |q: &TypedQuery| -> Vec<(String, ValueType)> {
        (q.params.iter())
            .map(|p| (p.name.clone(), p.ty.clone()))
            .collect()
    };
    let queries = read_queries(&model, Dialect::Postgres);
    let names: Vec<&str> = queries.iter().map(|q| q.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "list_orders_order_first",
            "list_orders_order_after",
            "list_orders_order_2",
            "count_orders_order"
        ]
    );
    let of = |name: &str, ty| (name.to_string(), ty);
    assert_eq!(
        params(&queries[1]),
        [
            of("status", column("status")),
            of("after_created_at", column("created_at")),
            of("after_id", column("id")),
            of("limit", ValueType::Count),
        ]
    );
    assert_eq!(queries[1].cardinality, Cardinality::Many);
    let deleted_at = queries[1].result.last().unwrap();
    assert_eq!(
        (&deleted_at.ty, deleted_at.nullable),
        (&column("deleted_at"), true)
    );
    assert_eq!(queries[3].cardinality, Cardinality::One);
    assert_eq!(queries[3].result[0].ty, ValueType::Count);
}

/// A sort column that `.by` compares is constant, so a cursor pages by what is left: the
/// primary key, or nothing when `.by` names that too and the read finds one row.
#[test]
fn a_cursor_sorted_by_a_compared_column_pages_by_the_primary_key() {
    let read = |by: &str| {
        sql(
            &format!(
                "entity Order \"Order\" {{\n  id: Int @pk\n  status: Enum(open, paid)\n}}\nusecase List \"list\"\nreads(List, Order).by({by}).order(status.desc).page(cursor)\n"
            ),
            Dialect::Postgres,
        )
    };
    let paged = read("status");
    for line in [
        "-- CREATE INDEX \"Order_status_id_idx\" ON \"Order\" (\"status\", \"id\" DESC); -- List",
        "--   SELECT \"id\", \"status\" FROM \"Order\" WHERE \"status\" = $1 AND \"id\" < $2 ORDER BY \"id\" DESC LIMIT $3;",
    ] {
        assert!(paged.contains(line), "missing {line}\n{paged}");
    }
    let one_row = read("status, id");
    assert!(
        one_row.contains(
            "--   SELECT \"id\", \"status\" FROM \"Order\" WHERE \"status\" = $1 AND \"id\" = $2 LIMIT $3;"
        ),
        "{one_row}"
    );
}

/// A timer's sweep with no declared read still gets its index comment, and a small
/// table says why a scan will do.
#[test]
fn a_timer_sweep_suggests_an_index_and_a_small_table_says_so() {
    let source = |rows: &str| {
        format!(
            "entity Ticket \"Ticket\"{rows} {{\n  id: Int @pk\n  state: Enum(open, closed)\n}}\ntimer Tick \"tick\"\nusecase Sweep \"sweep\"\ntriggers(Tick, Sweep)\ntransitions(Sweep, Ticket.state, open -> closed)\n"
        )
    };
    let out = sql(&source(""), Dialect::Postgres);
    assert!(
        out.contains("-- CREATE INDEX \"Ticket_state_idx\" ON \"Ticket\" (\"state\") WHERE \"state\" = 'open'; -- Sweep\n"),
        "{out}"
    );
    assert!(!out.contains("Reads the model declares"), "{out}");
    let small = sql(&source(" rows 500"), Dialect::Postgres);
    assert!(
        small.contains("-- Sweep, small table, 500 rows: a scan is cheap\n"),
        "{small}"
    );
}

/// A read by an API selects the columns its response fields map, under the field names.
#[test]
fn a_read_by_an_api_selects_its_mapped_response_fields() {
    let out = sql(
        r#"
entity Order "Order" {
  id: Int @pk
  total: Money
}
dto OrderView "Order view" {
  order_id: Int
  total: Money
}
api GetOrder "Get order"
response(GetOrder, OrderView)
maps_field(OrderView.order_id, Order.id)
maps_field(OrderView.total, Order.total)
reads(GetOrder, Order).by(id)
"#,
        Dialect::Postgres,
    );
    assert!(
        out.contains(
            "--   SELECT \"id\" AS \"order_id\", \"total\" FROM \"Order\" WHERE \"id\" = $1;"
        ),
        "{out}"
    );
}

const LABELLED: &str = r#"
variation Channel "Sales channel" {
  web "Web shop"
  store
}
entity Order "Order" {
  id: Int @pk
  status: Enum(open, paid, shipped, done) @default(open)
  channel: Channel
  note: Enum(a, b, c) @null
}
entity Payment "Payment" {
  id: Int @pk
  status: Enum(pending, captured) @default(pending)
}
relate(Payment, Order, N:1)
forbidden(Order, status in (shipped, done), note not in (a, b)).label("a shipped order has a note")
forbidden(Order, Payment, Order.status == open, Payment.status == captured).along(Order, Payment).label("no capture while open")
"#;

/// A list is `IN (...)`, with the null case of a nullable column spelled out; a labelled
/// rule carries its label, on one line, above its `CHECK` and beside its text in the
/// obligations; a variation's labels sit above its type.
#[test]
fn lists_labels_and_sections_read_as_the_model_writes_them() {
    let out = sql(LABELLED, Dialect::Postgres);
    for line in [
        "-- Types\n\n",
        "-- Channel (Sales channel): web = Web shop, store\nCREATE TYPE \"Channel\" AS ENUM ('web', 'store');",
        "-- Tables\n\n",
        "  -- a shipped order has a note\n  CONSTRAINT \"Forbidden_Order_0\" CHECK (NOT (\"status\" IN ('shipped', 'done') AND (\"note\" IS NULL OR \"note\" NOT IN ('a', 'b'))))",
        "-- Foreign keys\n\n",
        "-- MultiForbidden_Order_0 (several entities): \"no capture while open\": Order, Payment: ",
    ] {
        assert!(out.contains(line), "missing {line}\n{out}");
    }
    let sqlite = sql(LABELLED, Dialect::Sqlite);
    assert!(
        sqlite.contains("-- Channel (Sales channel): web = Web shop, store\n\n-- Tables\n"),
        "{sqlite}"
    );
    assert!(!sqlite.contains("-- Foreign keys"), "{sqlite}");
}

/// `.where` is written as literals, which a planner can match to the partial index suggested
/// with it, and `.range` as a half-open pair of parameters.
#[test]
fn a_read_with_a_condition_and_a_range_is_a_select_and_a_partial_index() {
    let out = sql(
        r#"
entity Order "Order" {
  id: Int @pk
  shop: String
  status: Enum(open, held, paid)
  total: Money
  paid_at: DateTime @null
  gone_at: DateTime @null @soft_delete
}
usecase Sales "sales"
usecase Open "open"
usecase Held "held"
reads(Sales, Order).by(shop).where(status == paid).range(paid_at).sum(total)
reads(Open, Order).where(status == open, gone_at == null).order(id).page(cursor)
reads(Held, Order).where(status == held).order(id)
"#,
        Dialect::Postgres,
    );
    for line in [
        "-- CREATE INDEX \"Order_shop_paid_at_where_status_idx\" ON \"Order\" (\"shop\", \"paid_at\") WHERE \"status\" = 'paid'; -- Sales",
        "-- CREATE INDEX \"Order_id_where_status_gone_at_idx\" ON \"Order\" (\"id\") WHERE \"status\" = 'open' AND \"gone_at\" IS NULL; -- Open",
        "--   SELECT sum(\"total\") AS sum FROM \"Order\" WHERE \"shop\" = $1 AND \"status\" = 'paid' AND \"paid_at\" >= $2 AND \"paid_at\" < $3 AND \"gone_at\" IS NULL;",
        "--   SELECT \"id\", \"shop\", \"status\", \"total\", \"paid_at\", \"gone_at\" FROM \"Order\" WHERE \"status\" = 'open' AND \"gone_at\" IS NULL AND \"id\" > $1 ORDER BY \"id\" LIMIT $2;",
    ] {
        assert!(out.contains(line), "missing {line}\n{out}");
    }
}

/// Entities and one rule for the `.at_most(1, ...)` tests.
fn one_live_plan(rule: &str) -> String {
    sql(
        &format!(
            r#"
entity Member "Member" {{ id: Int @pk  status: Enum(active, left) }}
entity Plan "Plan" {{
  id: Int @pk
  status: Enum(trial, paid, ended) @default(trial)
  ends_at: DateTime @null
}}
relate(Plan, Member, N:1)
{rule}
"#
        ),
        Dialect::Postgres,
    )
}

/// At most one child of a parent among the rows a condition on the child holds for is a
/// partial unique index under the rule's name, and no longer an obligation.
#[test]
fn at_most_one_child_is_a_partial_unique_index() {
    let out = one_live_plan(
        "invariant(Member).at_most(1, Plan.status in (trial, paid), Plan.ends_at == null).label(\"one live plan\")",
    );
    assert!(
        out.contains(
            "-- one live plan\nCREATE UNIQUE INDEX \"Quantifier_Member_0\" ON \"Plan\" (\"member_id\") WHERE \"ends_at\" IS NULL AND \"status\" IN ('trial', 'paid');"
        ),
        "{out}"
    );
    assert!(!out.contains("Not enforced"), "{out}");
    // The partial index does not hold every row, so the key keeps its own.
    assert!(out.contains("\"Plan_member_id_idx\""), "{out}");
}

/// What one index cannot say stays an obligation.
#[test]
fn a_count_no_index_states_stays_an_obligation() {
    for rule in [
        "invariant(Member).at_most(2, Plan.status == paid)",
        "invariant(Member).exactly(1, Plan.status == paid)",
        "invariant(Member).when(status == active).at_most(1, Plan.status == paid)",
        "invariant(Member).at_most(1, Plan.ends_at > now)",
        "relate(Plan, Member, N:1).optional().role(gifted_by)\ninvariant(Member).at_most(1, Plan.status == paid)",
    ] {
        let out = one_live_plan(rule);
        assert!(!out.contains("CREATE UNIQUE INDEX"), "{rule}\n{out}");
        assert!(out.contains("-- Quantifier_Member_0 (related rows)"), "{rule}\n{out}");
    }
}

/// With several keys to the parent, `.role` picks the indexed one.
#[test]
fn a_role_picks_the_key_an_at_most_one_index_is_over() {
    let out = one_live_plan(
        "relate(Plan, Member, N:1).optional().role(gifted_by)\ninvariant(Member).at_most(1, Plan.status == paid).role(gifted_by)",
    );
    assert!(
        out.contains("ON \"Plan\" (\"gifted_by_id\") WHERE \"status\" = 'paid';"),
        "{out}"
    );
}

/// `index(...)` and `unique(...).where(...)` are the indexes they say, and an index of every row
/// that starts with a foreign key stands in for the key's own.
#[test]
fn declared_indexes_have_their_direction_and_condition() {
    let out = one_live_plan(
        "index(Plan, member_id, ends_at.desc)\nindex(Plan, ends_at).where(status == paid)\nindex(Plan, ends_at).where(status == trial)\nunique(Plan, member_id).where(status in (trial, paid))",
    );
    for want in [
        "CREATE INDEX \"Plan_member_id_ends_at_desc_idx\" ON \"Plan\" (\"member_id\", \"ends_at\" DESC);",
        "CREATE INDEX \"Plan_ends_at_where_status_idx\" ON \"Plan\" (\"ends_at\") WHERE \"status\" = 'paid';",
        "CREATE INDEX \"Plan_ends_at_where_status_2_idx\" ON \"Plan\" (\"ends_at\") WHERE \"status\" = 'trial';",
        "CREATE UNIQUE INDEX \"Unique_Plan_member_id_where_status\" ON \"Plan\" (\"member_id\") WHERE \"status\" IN ('trial', 'paid');",
    ] {
        assert!(out.contains(want), "{want}\n{out}");
    }
    assert!(!out.contains("\"Plan_member_id_idx\""), "{out}");
}

/// The unique index of a soft-deleted entity leaves the deleted rows out, once.
#[test]
fn a_filtered_unique_index_keeps_to_live_rows() {
    let index = |filter: &str| {
        let out = sql(
            &format!(
                "entity Member \"Member\" {{ id: Int @pk  email: String  rank: Int  gone_at: DateTime @null @soft_delete }}\nunique(Member, email).where({filter})"
            ),
            Dialect::Postgres,
        );
        let at = out.find("CREATE UNIQUE INDEX").expect("a unique index");
        out[at..].lines().next().unwrap_or_default().to_string()
    };
    assert!(index("rank > 0").ends_with("WHERE \"rank\" > 0 AND \"gone_at\" IS NULL;"));
    assert!(index("gone_at == null").ends_with("WHERE \"gone_at\" IS NULL;"));
}

/// `no_overlap(...)` is an exclusion constraint in PostgreSQL and an obligation in SQLite.
#[test]
fn ranges_that_stay_apart_are_an_exclusion_constraint() {
    let slot = |marker: &str, rules: &str| {
        format!(
            "entity Slot \"Slot\" {{ id: Int @pk  room: Enum(a, b)  open: Bool  start_at: DateTime  end_at: DateTime  first: Int  last: Int  day: Date  until: Date  low: Money  high: Decimal {marker} }}\n{rules}"
        )
    };
    let src = slot(
        "",
        "no_overlap(Slot, start_at, end_at).by(room).where(open == true)",
    );
    let pg = sql(&src, Dialect::Postgres);
    assert!(
        pg.contains("CREATE EXTENSION IF NOT EXISTS btree_gist;"),
        "{pg}"
    );
    assert!(pg.contains("ALTER TABLE \"Slot\" ADD CONSTRAINT \"NoOverlap_Slot_start_at_end_at\" EXCLUDE USING gist (\"room\" WITH =, tstzrange(\"start_at\", \"end_at\") WITH &&) WHERE (\"open\" = TRUE);"), "{pg}");
    assert!(!pg.contains("Not enforced"), "{pg}");
    let lite = sql(&src, Dialect::Sqlite);
    assert!(
        !lite.contains("EXCLUDE") && !lite.contains("EXTENSION"),
        "{lite}"
    );
    assert!(lite.contains("-- NoOverlap_Slot_start_at_end_at (SQLite has no exclusion constraint): Slot: [start_at, end_at) of two rows never overlap by (room) where open == true"), "{lite}");

    let pg = sql(
        &slot(
            "gone: Bool @soft_delete",
            "no_overlap(Slot, first, last)\nno_overlap(Slot, first, last).where(open == true)\nno_overlap(Slot, day, until)\nno_overlap(Slot, low, high)",
        ),
        Dialect::Postgres,
    );
    assert!(!pg.contains("EXTENSION"), "{pg}");
    for want in [
        "\"NoOverlap_Slot_first_last\" EXCLUDE USING gist (int8range(\"first\", \"last\") WITH &&) WHERE (\"gone\"",
        "\"NoOverlap_Slot_first_last_2\" EXCLUDE",
        "daterange(\"day\", \"until\")",
        "numrange(\"low\", \"high\")",
    ] {
        assert!(pg.contains(want), "{want}\n{pg}");
    }
}

/// Parameters within one typed query never share a name, even when an entity column carries a
/// synthetic parameter name such as `limit`, `offset`, `after_<col>`, `<range>_from`, `id_1`, or
/// `from_<tag>`.
#[test]
fn typed_query_parameters_disambiguate_colliding_names() {
    use std::collections::BTreeSet;

    let src = r#"
entity Item "Item" {
  id_1: Int @pk
  status: Enum(open, closed) @default(open)
  from_status: String
  limit: Int
  offset: Int
  after_id_1: Int
  sold_at_from: DateTime
  sold_at: DateTime
}
usecase Add "add"
usecase Close "close"
usecase Drop "drop"
usecase Browse "browse"
creates(Add, Item)
transitions(Close, Item.status, open -> closed)
deletes(Drop, Item)
reads(Browse, Item).by(limit, offset).order(id_1).page(offset)
reads(Browse, Item).by(after_id_1, sold_at_from, limit).range(sold_at).order(id_1).page(cursor)
"#;
    let model = model_from(src);

    let reads = read_queries(&model, Dialect::Postgres);
    let offset_read = &reads[0];
    let offset_names: Vec<&str> = offset_read.params.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(offset_names, ["limit", "offset", "limit_2", "offset_2"]);

    let cursor_after = &reads[2];
    let cursor_names: Vec<&str> = cursor_after
        .params
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(
        cursor_names,
        [
            "after_id_1",
            "sold_at_from",
            "limit",
            "sold_at_from_2",
            "sold_at_to",
            "after_id_1_2",
            "limit_2",
        ]
    );

    let domain = crate::codegen::build_with(
        &model,
        Some(&rdra_ish_core::lifecycle::CheckRun::DEFAULT),
        true,
        &|_| None,
    )
    .unwrap();
    let tables = StoreTables::new(&model, Dialect::Postgres).unwrap();
    let (_, store) = crate::codegen::skeleton::store_queries(&domain, &tables, Wire::Native);
    for q in &store {
        let unique: BTreeSet<&str> = q.params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            unique.len(),
            q.params.len(),
            "{}: duplicate params {:?}",
            q.name,
            q.params
        );
    }
    let insert = store.iter().find(|q| q.name == "item_insert").unwrap();
    let insert_names: Vec<&str> = insert.params.iter().map(|p| p.name.as_str()).collect();
    assert!(insert_names.contains(&"id_1") && insert_names.contains(&"id_1_2"));
    let update = store.iter().find(|q| q.name == "item_update").unwrap();
    let update_names: Vec<&str> = update.params.iter().map(|p| p.name.as_str()).collect();
    assert!(update_names.contains(&"from_status") && update_names.contains(&"from_status_2"));
}

/// The first column of a sort can be null: the rows after a value, those after a null, and the ones
/// of the other kind are each a range of an index. A null has not the same place in the two
/// dialects, and its parameter can be null.
#[test]
fn a_cursor_compares_a_nullable_column_with_its_nulls() {
    let src = "entity Task \"Task\" {\n  id: Int @pk\n  due: Date @null\n}\nusecase U \"u\"\nreads(U, Task).order(due.desc).page(cursor)\n";
    for (dialect, want) in [
        (
            Dialect::Postgres,
            "SELECT \"id\", \"due\" FROM ((SELECT \"id\", \"due\" FROM \"Task\" WHERE \"Task\".\"due\" <= $1 AND (\"Task\".\"due\" < $1 OR \"Task\".\"due\" = $1 AND \"Task\".\"id\" < $2) ORDER BY \"due\" DESC, \"id\" DESC LIMIT $3) UNION ALL (SELECT \"id\", \"due\" FROM \"Task\" WHERE $1 IS NULL AND \"Task\".\"due\" IS NULL AND \"Task\".\"id\" < $2 ORDER BY \"due\" DESC, \"id\" DESC LIMIT $3) UNION ALL (SELECT \"id\", \"due\" FROM \"Task\" WHERE $1 IS NULL AND \"Task\".\"due\" IS NOT NULL ORDER BY \"due\" DESC, \"id\" DESC LIMIT $3)) AS \"Task\" ORDER BY \"due\" DESC, \"id\" DESC LIMIT $3",
        ),
        (
            Dialect::Sqlite,
            "UNION ALL SELECT \"id\", \"due\" FROM (SELECT \"id\", \"due\" FROM \"Task\" WHERE ?1 IS NOT NULL AND \"Task\".\"due\" IS NULL ORDER BY \"due\" DESC, \"id\" DESC LIMIT ?3) AS part_2) AS \"Task\" ORDER BY",
        ),
    ] {
        let after = &read_queries(&model_from(src), dialect)[1];
        assert!(after.sql.contains(want), "{}", after.sql);
        let nullable: Vec<bool> = after.params.iter().map(|p| p.nullable).collect();
        assert_eq!(nullable, [true, false, false]);
    }
}

/// A sort that runs both ways over columns without nulls keeps the range an index scan starts at.
#[test]
fn a_cursor_of_a_mixed_sort_has_a_range_of_the_first_column() {
    let src = "entity Post \"p\" {\n  id: Int @pk\n  views: Int\n  at: Int @null\n}\nusecase U \"u\"\nreads(U, Post).order(views.desc, at).page(cursor)\n";
    let after = &read_queries(&model_from(src), Dialect::Postgres)[1];
    let want = "FROM \"Post\" WHERE \"views\" <= $1 AND (\"views\" < $1 OR ";
    assert!(after.sql.contains(want), "{}", after.sql);
}

/// A response may name one column as another: the sort is still by the model's column, and the
/// statement gives the columns the next page starts after.
#[test]
fn a_sort_is_by_the_column_and_not_by_a_field_of_its_name() {
    let src = r#"
entity Sale "s" {
  id: Int @pk
  total: Int
  items: Int
}
dto View "v" {
  total: Int
}
api A "a"
response(A, View)
maps_field(View.total, Sale.items)
reads(A, Sale).order(total).page(cursor)
"#;
    let model = model_from(src);
    let first = &read_queries(&model, Dialect::Postgres)[0];
    assert_eq!(
        first.sql,
        "SELECT \"items\" AS \"total\", \"total\" AS \"after_total\", \"id\" AS \"after_id\" FROM \"Sale\" ORDER BY \"Sale\".\"total\", \"Sale\".\"id\" LIMIT $1"
    );
    // The schema's comment shows what the read asks for.
    let sql = SqlEmitter {
        dialect: Dialect::Postgres,
    };
    let sql = sql.emit(&model, &View::whole()).unwrap();
    assert!(
        sql.contains("--   SELECT \"items\" AS \"total\" FROM \"Sale\" ORDER BY"),
        "{sql}"
    );
}

/// An entity whose name reads like a table of the stores' own shares no query name with it.
#[test]
fn an_entity_named_like_the_event_table_keeps_the_query_names_apart() {
    let src = r#"
entity RdraEvent "e" {
  id: Int @pk
  st: Enum(open, done) @default(open)
}
event Opened "opened"
usecase Add "add"
usecase Finish "finish"
creates(Add, RdraEvent)
raises(Add, Opened)
triggers(Opened, Finish)
transitions(Finish, RdraEvent.st, open -> done)
"#;
    let model = model_from(src);
    let check = rdra_ish_core::lifecycle::CheckRun::DEFAULT;
    let domain = crate::codegen::build_with(&model, Some(&check), true, &|_| None).unwrap();
    let tables = StoreTables::new(&model, Dialect::Postgres).unwrap();
    let (_, store) = crate::codegen::skeleton::store_queries(&domain, &tables, Wire::Native);
    let mut names: Vec<&str> = store.iter().map(|q| q.name.as_str()).collect();
    assert!(names.contains(&"rdra_event_insert") && names.contains(&"rdra_event_insert_2"));
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), store.len());
}

/// A condition over the children of a row reads the ones it can depend on, now or after another
/// use case: a hold that is over for good is left out, and a trip that can go on is not. A column
/// that a `sets` moves is no state, so every row is read.
#[test]
fn a_finder_leaves_out_the_rows_no_condition_can_depend_on() {
    let src = include_str!("../../../rdra-ish-cli/tests/fixtures/codegen/past_rows.rdra");
    let of = |src: &str, name: &str| {
        let model = model_from(src);
        let check = rdra_ish_core::lifecycle::CheckRun::DEFAULT;
        let domain = crate::codegen::build_with(&model, Some(&check), true, &|_| None).unwrap();
        let tables = StoreTables::new(&model, Dialect::Postgres).unwrap();
        let (_, store) = crate::codegen::skeleton::store_queries(&domain, &tables, Wire::Native);
        let q = store.into_iter().find(|q| q.name == name).unwrap();
        let (_, conds) = q.sql.split_once(" WHERE ").unwrap();
        conds.split_once(" ORDER").unwrap().0.to_string()
    };
    let by_room = r#""room_id" = $1"#;
    let active = format!("{by_room} AND \"status\" = 'active'");
    assert_eq!(of(src, "hold_by_room_id"), active);
    let trips = format!("{by_room} AND \"status\" IN ('active', 'paused')");
    assert_eq!(of(src, "trip_by_room_id"), trips);
    assert_eq!(of(src, "pass_by_room_id"), by_room);
    // Two conditions share the finder: what one of them reads, stays.
    let both = src.replace(
        "applies_to(OnePass, GivePass)",
        "applies_to(OnePass, GivePass)\ncondition Kept \"no hold expired\"\nholds(Kept, Room.status == open).none(Hold.status == expired)\napplies_to(Kept, GivePass)",
    );
    let both_states = format!("{by_room} AND \"status\" IN ('active', 'expired')");
    assert_eq!(of(&both, "hold_by_room_id"), both_states);
    // The lookups below each row of a list: a token that is gone counts nowhere, and one below a
    // grant that is gone does.
    let below = include_str!("../../../rdra-ish-cli/tests/fixtures/codegen/lookups.rdra");
    let live = |name: &str| of(below, name).contains("\"status\" = 'live'");
    assert!(live("token_by_grant_id") && live("token_by_grant_id_many"));
    assert!(!live("grant_by_session_id") && !live("grant_by_session_id_many"));
}

/// Under `Wire::Text`, every parameter and result column of the store queries crosses the driver
/// as `ValueType::Text`, matching the casts in the SQL; under `Wire::Native`, entity values carry
/// their column types.
#[test]
fn store_queries_report_wire_types_for_text_and_native() {
    let src = r#"
entity Order "Order" {
  id: Int @pk @generated(identity)
  status: Enum(open, paid) @default(open)
  total: Int
}
usecase Place "place"
usecase Pay "pay"
creates(Place, Order)
transitions(Pay, Order.status, open -> paid)
"#;
    let model = model_from(src);
    let domain = crate::codegen::build_with(
        &model,
        Some(&rdra_ish_core::lifecycle::CheckRun::DEFAULT),
        true,
        &|_| None,
    )
    .unwrap();
    let tables = StoreTables::new(&model, Dialect::Postgres).unwrap();

    let (_, text_queries) = crate::codegen::skeleton::store_queries(&domain, &tables, Wire::Text);
    assert!(!text_queries.is_empty());
    for q in &text_queries {
        assert!(
            q.params.iter().all(|p| p.ty == ValueType::Text),
            "{}: non-text param under Wire::Text: {:?}",
            q.name,
            q.params
        );
        assert!(
            q.result.iter().all(|c| c.ty == ValueType::Text),
            "{}: non-text result under Wire::Text: {:?}",
            q.name,
            q.result
        );
    }

    let (_, native_queries) =
        crate::codegen::skeleton::store_queries(&domain, &tables, Wire::Native);
    let load = native_queries
        .iter()
        .find(|q| q.name == "order_load")
        .unwrap();
    assert_eq!(load.params[0].ty, ValueType::column("Order", "id"));
    assert_eq!(load.result[0].ty, ValueType::column("Order", "id"));
    let insert = native_queries
        .iter()
        .find(|q| q.name == "order_insert")
        .unwrap();
    assert_eq!(insert.result[0].ty, ValueType::Bool);
}

const COMPUTED: &str = r#"
entity Bill "Bill" {
  id: Int @pk
  due: Date
  total: Money
  discount: Money
  qty: Int @null
  net: Money @derived(total - discount)
  bulk: Bool @null @derived(qty >= 3)
  big: Bool @null @derived(bulk == true)
  late: Bool @derived(due < now)
  small: Bool @derived(qty == null or qty < 3)
}
"#;

/// PostgreSQL refuses a generated column that reads another one.
#[test]
fn a_generated_column_reads_the_expression_of_another() {
    let out = sql(COMPUTED, Dialect::Postgres);
    let line = "\"big\" BOOLEAN GENERATED ALWAYS AS ((\"qty\" >= 3) = TRUE) STORED";
    assert!(out.contains(line), "{out}");
    let out = sql(COMPUTED, Dialect::Sqlite);
    let line = "\"big\" BOOLEAN GENERATED ALWAYS AS (\"bulk\" = TRUE) VIRTUAL";
    assert!(out.contains(line), "{out}");
}

/// A `@derived` column without `@null` is `NOT NULL`, but not one that a null operand makes null.
#[test]
fn a_derived_column_that_is_never_null_says_so() {
    let source = COMPUTED.replace("bulk: Bool @null", "bulk: Bool");
    for dialect in [Dialect::Postgres, Dialect::Sqlite] {
        let out = sql(&source, dialect);
        let declared = |column: &str| {
            let name = format!("  \"{column}\" ");
            let line = out.lines().find(|l| l.starts_with(&name));
            line.expect("a column").contains(" NOT NULL")
        };
        assert!(
            declared("net") && declared("late") && declared("small"),
            "{out}"
        );
        assert!(!declared("bulk") && !declared("big"), "{out}");
    }
}

/// The null of a column that reads `now` is the null of one that reads it.
#[test]
fn a_derived_column_that_reads_a_stored_null_does_not_refuse_it() {
    let model = "entity Doc \"Doc\" {\n  id: Int @pk\n  due: DateTime @null\n  was: Bool @derived(due > now)\n  x: Bool @derived(was == true)\n}\n";
    let out = sql(model, Dialect::Postgres);
    for column in ["was", "x"] {
        let name = format!("  \"{column}\" ");
        let line = out
            .lines()
            .find(|l| l.starts_with(&name))
            .expect("a column");
        assert!(!line.contains("NOT NULL"), "{line}");
    }
}

/// The database computes a `@derived` column but one that reads `now`. A column that would hold
/// a null its type has no room for is refused, and one whose expression has an answer for a null
/// is not.
#[test]
fn a_store_leaves_computed_columns_to_the_database() {
    let model = model_from(COMPUTED);
    let tables = StoreTables::new(&model, Dialect::Postgres).unwrap();
    let computed: Vec<&str> = (tables.tables["Bill"].columns.iter())
        .filter(|(_, c)| c.computed.is_some())
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(computed, ["big", "bulk", "net", "small"]);

    for (column, null) in [
        ("x: Bool @derived(qty >= 3)", true),
        ("x: Int @derived(id + qty)", true),
        ("x: Bool @derived(bulk == false)", true),
        ("x: Bool @derived(qty != null and qty >= 3)", false),
        ("x: Bool @derived(bulk == present)", false),
        ("x: Bool @derived(qty in (1, null))", false),
        ("x: Bool @derived(qty in (1, present))", true),
        ("x: Bool @derived(qty not in (1, 2))", true),
        ("x: Bool @derived(not (id > 1 or qty == present))", false),
        ("x: Bool @derived(small == true or qty > 3)", false),
        ("x: Bool @derived(small == false or qty > 3)", true),
    ] {
        let source = COMPUTED.replace("  small:", &format!("  {column}\n  small:"));
        let refused = StoreTables::new(&model_from(&source), Dialect::Postgres).err();
        assert_eq!(refused.is_some(), null, "{column}: {refused:?}");
        if let Some(why) = refused {
            assert!(why.contains("Bill.x is @derived from qty"), "{why}");
        }
    }

    // The database stores a column that reads `now`, whose null is its own.
    let due = "entity Doc \"Doc\" {\n  id: Int @pk\n  due: DateTime @null\n  was: Bool OF @derived(due > now)\n  x: Bool @derived(was == true)\n}\n";
    let refused =
        |of: &str| StoreTables::new(&model_from(&due.replace("OF", of)), Dialect::Postgres).err();
    assert_eq!(refused(""), None);
    assert!(refused("@null")
        .unwrap()
        .contains("Doc.x is @derived from was"));
}

/// A calculated amount is rounded as its column says before another expression reads it.
#[test]
fn a_calculated_amount_is_rounded_as_its_column_says() {
    let source = r#"
entity Sale "Sale" {
  id: Int @pk
  qty: Int
  price: Money(10, 2)
  rate: Decimal(3, 2)
  paid: Money
  tax: Money(10, 2) @derived(price * rate)
  both: Money(10, 2) @derived(tax * 2)
  even: Bool @derived(tax == price)
  left: Money @derived(price - paid)
  more: Int @derived(qty + 1)
}
"#;
    let lines = |dialect: Dialect, lines: &[&str]| {
        let out = sql(source, dialect);
        for line in lines {
            assert!(out.contains(line), "{line}\n{out}");
        }
    };
    lines(
        Dialect::Postgres,
        &[
            r#"AS ("price" * "rate") STORED"#,
            r#"AS (CAST("price" * "rate" AS NUMERIC(10, 2)) * 2) STORED"#,
            r#"AS (CAST("price" * "rate" AS NUMERIC(10, 2)) = "price") STORED"#,
        ],
    );
    lines(
        Dialect::Sqlite,
        &[
            r#"AS (round(CAST((CAST(round("price" * 100) AS INTEGER) * CAST(round("rate" * 100) AS INTEGER) + sign("price" * "rate") * 50) / 100 AS INTEGER) / 100.0, 2)) VIRTUAL"#,
            r#"AS (round("tax" * 2, 2)) VIRTUAL"#,
            r#"AS ("tax" = "price") VIRTUAL"#,
            r#"AS (round("price" - "paid", 8)) VIRTUAL"#,
            r#"AS ("qty" + 1) VIRTUAL"#,
        ],
    );
}

/// An expression a database does not compute, or not as another one does, is refused by name.
#[test]
fn an_expression_no_database_computes_is_refused() {
    let entity = |columns: &str| format!("entity Doc \"Doc\" {{\n  id: Int @pk\n{columns}}}\n");
    let refused = |columns: &str, dialect: Dialect| {
        StoreTables::new(&model_from(&entity(columns)), dialect).err()
    };
    let times = "  due: Date\n  back: DateTime\n  late: Bool @derived(back > due)\n";
    let enums = "  was: Enum(low, high)\n  is_now: Enum(low, high)\n  kept: Bool @derived(was == Doc.is_now)\n";
    let zones = "  here: DateTime(local)\n  there: DateTime\n  late: Bool @derived(here > there)\n";
    let chain: String = (1..=12)
        .map(|i| format!("  c{i}: Int @derived(c{0} + c{0})\n", i - 1))
        .collect();
    let chain = format!("  c0: Int\n{chain}");
    for (columns, dialect, why) in [
        (times, Dialect::Postgres, "give back and due one type"),
        (times, Dialect::Sqlite, "give back and due one type"),
        (enums, Dialect::Postgres, "give both one variation"),
        (zones, Dialect::Postgres, "declare both (local), or neither"),
        (
            &chain,
            Dialect::Postgres,
            "the expression of c10 in its place",
        ),
    ] {
        let reason = refused(columns, dialect);
        assert!(
            reason.as_ref().is_some_and(|r| r.contains(why)),
            "{reason:?}"
        );
    }
    assert_eq!(refused(enums, Dialect::Sqlite), None);
    assert_eq!(refused(&chain, Dialect::Sqlite), None);
}

/// SQLite holds a number past its floats as `Inf`, so its tables refuse one; PostgreSQL's
/// `NUMERIC` holds or refuses it by itself.
#[test]
fn sqlite_refuses_an_amount_past_its_floats() {
    let src = "entity P \"P\" { id: Int @pk\n cost: Money @null\n rate: Decimal\n n: Int }";
    let out = sql(src, Dialect::Sqlite);
    for column in ["cost", "rate"] {
        let line = format!(
            "CONSTRAINT \"P_{column}_finite\" CHECK (\"{column}\" BETWEEN -1e308 AND 1e308)"
        );
        assert!(out.contains(&line), "missing {line}\n{out}");
    }
    assert_eq!(out.matches("CHECK (").count(), 2, "{out}");
    assert!(!sql(src, Dialect::Postgres).contains("CHECK ("));
}

/// An obligation is the schema's only where a constraint of it, or a column the database computes,
/// keeps the rule; a schema file that lacks such a line is told from one that has more.
#[test]
fn the_schema_keeps_the_obligations_it_has_a_constraint_for() {
    let model = model_from(
        &(SHOP.replace(
            "@derived(total - discount)",
            "@derived(total - discount)\n  late: Bool @derived(paid_at > now)",
        ) + "forbidden(Customer, Order, Order.status == paid).label(\"r\")\n"
            + "invariant(Customer).at_most(1, Order.status == pending).label(\"q\")\n"),
    );
    let obligation = |name: &str, kind: &'static str, entity: &str, column: &str| Obligation {
        name: name.to_string(),
        checked: true,
        text: String::new(),
        site: None,
        subject: crate::codegen::ir::ObligationSubject {
            entity: Some(entity.to_string()),
            columns: vec![column.to_string()],
            ..crate::codegen::ir::ObligationSubject::of(kind)
        },
    };
    let obligations = [
        obligation("Ref_Order_customer_id", "reference", "Order", "customer_id"),
        obligation("Unique_Customer_email", "unique", "Customer", "email"),
        obligation("Forbidden_Order_0", "invariant", "Order", ""),
        obligation("MultiForbidden_Customer_0", "invariant", "Customer", ""),
        obligation("Quantifier_Customer_0", "invariant", "Customer", ""),
        obligation("Derived_Order_net_total", "derived", "Order", "net_total"),
        obligation("Derived_Order_late", "derived", "Order", "late"),
        obligation("OneTransaction", "transaction", "", ""),
    ];
    for dialect in [Dialect::Postgres, Dialect::Sqlite] {
        assert_eq!(
            kept_obligations(&model, dialect, &obligations),
            [
                "Ref_Order_customer_id",
                "Unique_Customer_email",
                "Forbidden_Order_0",
                "Quantifier_Customer_0",
                "Derived_Order_net_total",
            ],
        );
        let schema = Script::new(&model, dialect).document();
        let own = format!("CREATE TABLE audit (at TEXT);\n{schema}\nCREATE INDEX a ON audit (at);");
        assert_eq!(missing_lines(&model, dialect, &own), [""; 0]);
        let unique = "  UNIQUE (\"email\")";
        assert!(schema.contains(unique), "{schema}");
        assert_eq!(
            missing_lines(&model, dialect, &schema.replace(unique, "")),
            ["CREATE TABLE \"Customer\" ( UNIQUE (\"email\")"]
        );
    }
}
