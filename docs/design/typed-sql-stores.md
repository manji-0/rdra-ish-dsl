# Typed SQL stores and reads: sqlc, sqlx, and TypeScript 7.1 content mappers

<!-- derived-from ./codegen-skeletons.md -->
<!-- derived-from ../codegen.md#the-skeletons -->
<!-- constrained-by ./code-check.md -->
<!-- constrained-by ../compatibility.md -->

Status: implemented (2026-12-27) are the shared typed queries of Phase 1 (`sql/query.rs`,
`sql/reads.rs`, `skeleton/statements.rs`) and, of Phase 2, the Rust stores over `sqlx`,
the Go stores over `sqlc` and the TypeScript stores over `reylo`, each with the declared reads
(`skeleton/sqlx.rs`, `skeleton/sqlc.rs`, `skeleton/reylo.rs` and the modules below them). The rest of Phases 2 and 3 is not. The section "What exists
today" describes main at `6cd0b3ad`, before them.

## Summary

The generated database stores (`stores = "postgres"` and `"sqlite"` in
[codegen-skeletons.md](./codegen-skeletons.md)) pass every parameter and read every column as
text, cast inside the SQL statement, so all three languages share one SQL printer and one
driver function. That keeps the initial implementation small, but it leaves SQL unchecked until
run time, forces positional text decoding (including unsafe `as` casts in TypeScript), blocks
async Rust database stores, refuses `@derived` columns, and leaves `reads(...)` queries as
comments at the bottom of the exported DDL.

This design proposes a **hybrid typed-SQL architecture** covering both **Write (`<Entity>Store`
/ `RunStore`)** and **Read (`reads(...)`)** queries across Go, Rust, and TypeScript:

1. **One typed query IR (`TypedQuery`)** shared by Write statements (`statements.rs`) and Read
   queries (`sql/reads.rs`), emitting clean, static `.sql` query files alongside `schema.sql`
   and `store_schema.sql`.
2. **One shared Row Mapper boundary** between DB row types and the pure generated `domain`
   module, keeping `domain.{go,rs,ts}` free of database dependencies and eliminating unsafe type
   assertions and positional text round-trips.
3. **Language-native SQL typing backends** over the same `.sql` + schema contract:
   - **Go — `sqlc`**: annotated `queries.sql` + `sqlc.yaml` + thin mapper wrapper implementing
     `<Entity>Store`, `RunStore`, and `<Source>Reader`.
   - **Rust — `sqlx`**: `.sql` files + `stores_sqlx.rs` / `reads_sqlx.rs`, supporting both a
     **default non-macro `FromRow` mode** (no live DB or `.sqlx/` cache needed to build) and an
     **opt-in compile-time checked mode** (`sqlx::query_file_as!` with `DATABASE_URL` or
     `.sqlx/` offline metadata), while also unlocking `async = true` Rust database stores.
   - **TypeScript — TypeScript 7.1 Content Mappers** (`tsconfig.json` `"contentMappers"` +
     `tsc --runExternalCode`): plain `.sql` files imported directly into generated TypeScript
     mapper wrappers and type-checked against the SQL schema by a SQL content mapper (such as
     `reylo`, `sqlsure`, `ottersql`, or `d1-sql-mapper`, or a future `rdra-ish` content mapper),
     paired with a runtime `.sql` loader; with **Kysely** as an optional alternative backend for
     projects not on TypeScript 7.1 or already standardized on Kysely.

Existing `stores = "postgres"` and `stores = "sqlite"` remain untouched for backward
compatibility.

## What exists today

- **Schema DDL (`crates/rdra-ish-emit/src/sql.rs`)**: `export --kind sql --dialect postgres|sqlite`
  emits `CREATE TYPE ... AS ENUM`, `CREATE TABLE`, `PRIMARY KEY`, `UNIQUE`, `FOREIGN KEY`,
  `CHECK`, and `@index`.
- **Write stores (`crates/rdra-ish-emit/src/sql/stores.rs`,
  `crates/rdra-ish-emit/src/codegen/service/skeleton/statements.rs`,
  `crates/rdra-ish-emit/src/codegen/service/skeleton/database.rs`)**:
  - `StoreTables::new` describes every entity's table and per-column text-wire `read` / `write`
    casts (`{}::text::<bare>`, `to_char(...)`, `CASE WHEN ... THEN 'true'`). It rejects any
    entity with a `@derived` column because generated stores write every column.
  - `statements.rs` builds `Statements` (`load`, `read`, `hold`, `finders`, `all`, `insert`,
    `reused`, `next_id`, `update`, `delete`, `bury`) and `RunStatements` (`step`, `unmark`,
    `mark`, `marks`, `record`, `has`, `events`) plus `Own::tables()` (`rdra_deleted`,
    `rdra_run_mark`, `rdra_event`, and sequences) directly as SQL strings with positional
    `Param` lists.
  - `database.rs` prints `stores.{ts,rs,go}` over one `query(sql, text[]) -> text[][]` bridge.
    TypeScript decodes cells with `as` casts (`ts_value`); Go decodes positional `cells[i]`
    with `strconv` helpers (`go_value`); Rust decodes sequentially with `FromStr` (`Cells`).
  - `CodeTarget::problem` (`crates/rdra-ish-core/src/project.rs`) rejects `async = true` with
    `stores = "postgres" | "sqlite"` in Rust because the generated drivers (`postgres` and
    `rusqlite`) are synchronous.
- **Read queries (`crates/rdra-ish-emit/src/sql/reads.rs`)**: `Script::select` already lowers
  `reads(...).by(...).where(...).range(...).order(...).page(...).aggregate(...)` — including
  tenant filters, soft-delete `live_condition`, `Page::Cursor` keyset comparisons (tuple and
  mixed-direction disjuncts), `Page::Offset`, `Aggregate::Count | Sum`, and `selected()`
  projections — into SQL `SELECT` statements, but prints them only as `--` comments at the end
  of the DDL script.

## Design

### Layering and the pure-domain boundary

```
.rdra (SemanticModel)
  ├─ 1. Domain layer (domain.{go,rs,ts})            -- unchanged, zero external DB dependencies
  ├─ 2. Schema + Typed Query IR (sql::query   )     -- Write (Store + Run) + Read (reads(...))
  │      ├─ schema.sql                              -- entity tables, enums, constraints, indexes
  │      ├─ store_schema.sql                        -- rdra_deleted, rdra_run_mark, rdra_event, sequences
  │      └─ queries/*.sql (or queries.sql)          -- static SQL with typed params and result shapes
  └─ 3. Persistence layer (skeletons directory)
         ├─ Row / Data Mapper                       -- validated DbRow <-> domain Row/Projection
         ├─ Write store adapter (stores_*.{go,rs,ts}) -- implements <Entity>Store and RunStore
         └─ Read adapter (reads_*.{go,rs,ts})       -- implements typed <Source>Reader / query fns
```

The `domain` file must stay independent of any database crate, driver, or query tool. No
`sqlx::Type`, `pgtype`, `sql.NullString`, or Kysely helper is ever added to `domain.{go,rs,ts}`.
All database-specific row structs and type conversions live beside `stores` in the skeletons
directory.

### Shared Typed Query IR

Both `statements.rs` and `sql/reads.rs` currently lower straight into raw SQL text, discarding
parameter types, nullability, and result column schemas. Introducing an intermediate
representation (`TypedQuery`) in `rdra-ish-emit` lets every SQL backend emit from one source
of truth:

```rust
pub struct TypedQuery {
    pub name: String,             // `order_load`, `rdra_run_mark_step`, `list_orders_order_first`
    pub cardinality: Cardinality, // One | Optional | Many | Exec
    pub sql: String,
    pub params: Vec<QueryParam>,  // name, where the caller has the value, type, nullable
    pub result: Vec<ResultColumn>, // name, type, nullable; empty for Exec
}
```

A type names the model's column the value belongs to (`ValueType::Column { entity, column }`),
or says `Sum` of a column, `Count`, `Text`, `Int` or `Bool`, so each backend finds its own type
for it. `skeleton::store_queries` gives the stores' queries and their own tables, and
`sql::read_queries` the declared reads.

The same code writes each store statement in one of two forms. `Wire::Text` is what `stores =
"postgres"` and `"sqlite"` print: every value a text, cast in the statement. `Wire::Native` is
what a backend of Phase 2 takes, and what the properties below are about. The test
`typed_queries_have_the_types_the_databases_infer` prepares every native query of nine models on
PostgreSQL and SQLite: PostgreSQL infers the type the query declares for each parameter and
column. `sqlc` 1.32.0 generates code for all of them on PostgreSQL.

Key properties of `TypedQuery`:

- **Native SQL types on the wire**: Parameters bind as their declared SQL types (`BIGINT`,
  `TEXT`, `BOOLEAN`, `TIMESTAMPTZ`, `DATE`, `NUMERIC`, PostgreSQL `ENUM`), not `$1::text::<type>`.
  Columns are selected directly (with explicit column lists, never `SELECT *`) so SQL
  type-checkers infer exact column types and nullability from `schema.sql` and `store_schema.sql`.
- **Named parameters in IR, rendered per backend**: Each `QueryParam` carries a semantic name
  (`id`, `customer_id`, `from_status`, `after_created_at`, `limit`, `offset`). Backends render
  `$1` / `?` (PostgreSQL / SQLite), named `:param` (when a TS content mapper expects named
  placeholders), or `sqlc.arg(name)` where needed.
- **Explicit cardinality**: `One`, `Optional`, `Many`, and `Exec` map 1-to-1 to:
  - `sqlc`: `:one` / `:many` / `:exec` (`pgx.ErrNoRows` / `sql.ErrNoRows` -> `Optional`)
  - `sqlx`: `fetch_one` / `fetch_optional` / `fetch_all` / `execute`
  - TS 7.1 content mappers / Kysely: single-row / nullable-row / array / void helpers.

### The Row / Data Mapper boundary

Every backend generates a small, dedicated **Row Mapper** module (or section inside
`stores_*.{go,rs,ts}` and `reads_*.{go,rs,ts}`) that translates between DB row types and domain
types:

- **DB -> Domain (`<entity>FromDb`)**:
  - Validates every branded ID, enum/variation value, date/datetime representation, and
    non-null invariant using the domain module's own constructors/parsers (`OrderId.parse`,
    `OrderStatus.parse`, `FromStr`, Go `Valid()`).
  - Returns a structured `DbError` (`StoreFailed`) if a row from the database violates a domain
    scalar/enum representation, rather than silently zero-initializing or using TypeScript `as`
    casts.
- **Domain -> DB (`<entity>ToDb`)**:
  - Unwraps branded IDs, enum strings, timestamps, and nullable pointers/options into the exact
    parameter types the SQL backend expects.
- **Reusable by hand-written queries**: Because the mapper functions are exported from the
  service package/module, hand-written screen queries (complex joins or reporting SQL outside
  the `.rdra` model) can pass their typed DB rows through the same validated mappers to reach
  domain types.

### SQL rewrites for static-checker compatibility

Static SQL checkers (`sqlc`, `sqlx::query_file_as!`, and TS 7.1 SQL content mappers) parse SQL
against the DDL catalog and infer parameter and column types. Five constructs in
`statements.rs` looked likely to confuse type inference or to couple unrelated concerns. Phase 1
settled the first three:

1. **The optional state precondition (`e.unread`) is gone.** The stores could take no state for a
   row of an entity with states, and compared the parameter with null in the statement, which a
   checker types as non-null. No model reaches that case: a function that writes such a row takes
   it in one state, and a row a run mark names is only read. So `from` is always a state, and one
   `UPDATE` and one `DELETE` serve every call.
2. **The sequence advance stays inside `INSERT ... RETURNING`.** An `INSERT` of an integer key
   ends with `RETURNING (CASE WHEN "id" > COALESCE(pg_sequence_last_value(...), 0) THEN
   setval(...) END) IS NOT NULL AS moved`. A second statement would cost a round trip per insert
   and gain nothing: `sqlc` 1.32.0 generates code for the one statement, and no store reads the
   value. The condition matters. A `setval` on every insert (`GREATEST(id, last)`) moves the
   sequence back when another call takes an id between the read and the write: on PostgreSQL 16
   with 8 connections it gave 255 of 16,000 ids twice, and the conditional form none.
3. **`LOCK TABLE` is a query of its own**, `order_lock_table` (`Cardinality::Exec`), which the
   store runs before `all` and the finders that need it.
4. **Emit `store_schema.sql` alongside `schema.sql`** (Phase 2, with the `queries` directory it
   goes to). `skeleton::store_queries` gives its statements.
   - *Today*: `rdra_deleted`, `rdra_run_mark`, `rdra_event`, and sequences live inside
     `STORE_TABLES` string arrays in `stores.*`.
   - *Rewritten*: write `store_schema.sql` from `Own::tables()` so `sqlc`, `sqlx`, and TS 7.1
     SQL content mappers validate every query against both entity tables and internal store
     tables.
5. **Separate Read columns from Write columns to support `@derived`** (open). The conformance
   traces and the store check write rows with a derived column of any value, which a database that
   computes the column does not give back, so the harness has to compute it first.
   - *Today*: `StoreTables::new` refuses any entity with a `@derived` column.
   - *Rewritten*: `TypedQuery` excludes `derived_expr.is_some()` columns from `INSERT` and
     `UPDATE SET` lists while keeping them in `SELECT` column lists. Databases compute
     `GENERATED ALWAYS AS (...) STORED` columns on write, and `SELECT` reads them back into
     `DbRow`.

### First-class typed Read queries (`reads(...)`)

`crates/rdra-ish-emit/src/sql/reads.rs` already computes the exact `WHERE`, `ORDER BY`,
keyset cursor, offset pagination, soft-delete filter, projection, and aggregate for every
`reads(...)` declaration. Promoting it to `TypedQuery` generates a typed Read layer beside the
Write stores:

- **Input struct/interface (`<Source><Entity>Query`)**:
  - Tenant column (if the entity is tenant-scoped) and every `.by(...)` column, typed with the
    domain's branded ID / enum / scalar types.
  - `.range(col)` adds `from` and `to` bounds (`col >= from AND col < to`).
  - `Page::Cursor` adds `cursor: Option<Cursor>` (a struct holding every `order` column) and
    `limit: u32` / `i64`.
  - `Page::Offset` adds `limit` and `offset`.
- **Two static SQL queries for `Page::Cursor`**:
  - `<name>_first`: no keyset predicate (`WHERE <filters> ORDER BY <order> LIMIT $n`).
  - `<name>_after`: includes the keyset predicate from `keyset(&order, ...)` (`WHERE <filters>
    AND (<keyset>) ORDER BY <order> LIMIT $n`).
  - A parameter of `<name>_after` is null only where its sort column is `@null` and the last row
    holds a null there. The predicate then compares with `IS NOT DISTINCT FROM` (`IS` in SQLite)
    and puts nulls where the dialect's `ORDER BY` does. Where the first sort column is `@null`, no one range
    fits both a value and a null, so the page is a `UNION ALL` of three ranges with the page's `LIMIT` each.
  - Avoiding `($cursor IS NULL OR ...)` keeps every other SQL parameter non-null for `sqlc` / `sqlx`
    / content mappers and lets PostgreSQL pick the optimal index scan on both pages.
- **Output type**:
  - Full entity read (`selected()` empty, no aggregate): `Vec<domain::EntityRow>` (or
    `ReadonlyArray<EntityRow>` / `[]domain.EntityRow`).
  - Projected read (`selected()` non-empty): a dedicated `<Source><Entity>Item` record with
    only the selected columns (respecting `AS <field>` aliases), mapped through the same column
    validators as the Row Mapper.
  - `Aggregate::Count`: `i64` / `int64` / `number`.
  - `Aggregate::Sum(col)`: `Option<i64>` / `*int64` / `number | null` (or decimal string for
    `Money`/`Decimal`), matching SQL `SUM` returning `NULL` on zero rows. For `sqlc` the query
    says `sum(col)::numeric`: `sqlc` 1.32.0 types a bare `sum`, and `sum(col)::bigint`, as a
    non-null `int64`, and scanning a `NULL` or a fractional amount into it fails at run time. The
    cast gives `pgtype.Numeric`, which holds both, and the mapper turns it into the domain type.
- **Explicit column list instead of `SELECT *`**: When `selected()` is empty, emit the entity's
  ordered column names explicitly so schema evolution never silently shifts column positions and
  static SQL checkers always verify every column against the mapper.

### Per-language backend specifications

#### 1. Go — `sqlc`

**As built.** `stores = "sqlc"` differs from the plan below in these points:

- The files are `stores.go` and `reads.go`, `sqlc.yaml`, `sql/schema.sql`, `sql/queries/stores.sql` and
  `sql/queries/reads.sql`. The schema holds the stores' own tables too, and `sqlc` reads the directory
  `sql/queries`, so a project adds query files of its own there.
- `codegen` does not run `sqlc`, and `check --code` does not need it: it compares each statement of the
  query files with the raw string in `sqlcgen` (`code_check/sqlc.rs`). `sqlc diff` in `--code=build` would
  need the tool in every place that runs the check.
- `sqlc.yaml` overrides the type of a column where `domain` has one that the driver scans: ids and enums.
  `Money` and `Decimal` are `pgtype.Numeric` on PostgreSQL, and text on SQLite, where `database/sql` cannot
  scan a number into a named string type. The mappers in `stores.go` check each value.
- `sqlc` names its structs and fields itself, and two names of the model can give one of Go. `sqlc.yaml`
  has a `rename` for each that would clash, or that `sqlc` would spell in a way the stores cannot tell.
- `sqlc` 1.32.0 types every value of a row comparison `(a, b) > (x, y)` as the first column. A page by
  cursor compares column by column instead, with a bound on the first one so that an index still serves it.
- `sqlc` makes a parameter that goes to a column with nulls nullable, whether it is `sqlc.arg` or `sqlc.narg`.
- `redacted.go`, which `codegen` writes into `sqlcgen`, keeps a marked column out of what `fmt` prints of the
  structs of `sqlc`.

The plan was:

- **Generated files** (under `skeletons` and configured `queries` directory):
  - `sql/schema.sql` (from `export --kind sql`) and `sql/store_schema.sql` (from `Own::tables()`).
  - `sql/queries.sql` (or per-entity `sql/<entity>.sql` + `sql/reads.sql`) with standard `sqlc`
    headers:
    ```sql
    -- name: LoadOrder :one
    SELECT "id", "status", "total", "paid_at", "customer_id"
    FROM "order"
    WHERE "id" = $1
    FOR NO KEY UPDATE;
    ```
  - `sqlc.yaml` pointing `schema` to `["sql/schema.sql", "sql/store_schema.sql"]`, `queries` to
    `sql/queries.sql`, `engine` to `postgresql` or `sqlite`, and `gen.go.sql_package` to
    `pgx/v5` (default for Postgres) or `database/sql` (SQLite).
  - `stores_sqlc.go`: wraps `sqlcgen.New(tx)` to implement every `<Entity>Store` (including
    optional `Read` / `Hold` locking methods) and `RunStore`, plus exported `<entity>FromDb` /
    `<entity>ToDb` mapper functions.
  - `reads_sqlc.go`: implements `<Source>Reader` methods over `sqlcgen.Queries` (works on both
    pool/DB and `Tx`).
- **Transaction and retry handling**: `db.go` stays user-owned (written once, same retry loop
  on PostgreSQL `40001` / `40P01` at `READ COMMITTED` as today).
- **Special notes**:
  - `LOCK TABLE` (`order_lock_table`) is executed via `tx.Exec(ctx, ...)` in `stores_sqlc.go` if
    a target `sqlc` version rejects `LOCK TABLE` in query files.
  - `sqlc.yaml` keeps generated `sqlcgen` in a subpackage (`sqlcgen/`) so user code and
    `stores_sqlc.go` never collide with `sqlc` identifiers.

#### 2. Rust — `sqlx` (dual mode: default `FromRow` + opt-in `query_file_as!`)

**As built.** `stores = "sqlx"` writes the stores in mode 1. Where it differs from the plan below:

- The files are `stores.rs`, as of every other `stores`, and `reads.rs`. There is no `reads` key: a model
  that declares a read gets the file.
- A page by cursor returns its rows and `next`, the cursor of the page after it. A response may map none of
  the sort's columns, so the statement selects the missing ones too (`after_<column>`), and the caller
  never builds a cursor.
- The structs hold bare values, as a row does, and `Debug` redacts the marked ones.
- There is no `queries` key: the files are in `sql/` (`queries` and `reads`) beside `stores.rs`, where `include_str!` finds them.
  They carry no fingerprint, which would change each with every edit of the model; `check --code=fresh`
  compares their text and names one that is left over.
- `async = true` is required: `sqlx` has no synchronous calls.
- `Wire::Sqlx` passes numbers, truth values and texts as the database's own types. `Money`, `Decimal`,
  `Date`, `DateTime` and enums cross as text, cast in the statement. `domain` holds each of them as
  text, so a `chrono` or `bigdecimal` value would be parsed from it and printed back, and the project would
  need the features for them.
- `ORDER BY` names the table: a column read by an expression keeps its name, which `ORDER BY` takes for
  the expression, and an enum's text does not sort as the enum.

`sqlx_checked = true` writes mode 2, over the same statements. Where it differs from the plan below:

- The macros resolve a file from the crate's `Cargo.toml`, not from the source: the generated paths begin
  with `src/`.
- `query_file_scalar!` runs each statement that returns one column, and `query_file!` those that return none.
- The name of a result column is the only place where a macro takes an override, so the files of the two
  modes differ in the select lists alone. `checked.rs` rewrites those of the finished statements. A column
  that is read as it is keeps its bare name, and the macro compares its type and nullability with the
  struct's field. An expression, for which PostgreSQL and SQLite report no nullability, gets `!` or `?`, and in
  SQLite the type too.
- `sqlx` treats an `INTEGER` of a SQLite primary key as one that may be null, also with `NOT NULL`: those
  get `!`.
- The run marks and the events are read into structs in both modes, where mode 1 read them by position.
- Cargo follows neither `DATABASE_URL` nor the database, so `check --code` marks `stores.rs` and `reads.rs` as
  changed before it builds.

Rust supports two `sqlx` modes via configuration so teams can choose between zero-DB builds and
compile-time SQL verification without changing any store/mapper API:

- **Generated files**:
  - `sql/schema.sql`, `sql/store_schema.sql`, and one `.sql` file per query under
    `sql/queries/<query_name>.sql` (required by `sqlx::query_file_as!`, and equally clean for
    `include_str!` in runtime mode).
  - `stores_sqlx.rs`: defines internal `#[derive(sqlx::FromRow)] struct <Entity>DbRow`,
    validated `TryFrom<<Entity>DbRow> for domain::<Entity>Row` mappers, and `<Entity>Store` /
    `RunStore` implementations over `sqlx::Transaction<'_, DB>`.
  - `reads_sqlx.rs`: defines query input/item structs and async reader methods generic over
    `sqlx::Executor<'_, Database = DB>`.
- **Mode 1 — Default runtime-typed (`stores = "sqlx"`)**:
  - Uses `sqlx::query_as::<_, OrderDbRow>(include_str!("sql/queries/order_load.sql")).bind(...)`.
  - Compiles with no live database and no `.sqlx/` offline cache.
  - Still eliminates text-wire casting, uses native binary Postgres/SQLite decoding, validates
    every domain value in the mapper, and is verified end-to-end by `check --code=run`.
- **Mode 2 — Opt-in compile-time checked (`stores = "sqlx"`, `sqlx_checked = true`)**:
  - Uses `sqlx::query_file_as!(OrderDbRow, "sql/queries/order_load.sql", ...)` (and
    `sqlx::query_file!` for `Exec` / scalar queries).
  - Verified at `cargo check` time against `DATABASE_URL` or a committed `.sqlx/` offline cache
    produced by `cargo sqlx prepare`.
  - PostgreSQL `ENUM` columns use explicit type overrides (`as "status: String"` or
    `status::text AS "status!"`) in the SQL projection so `domain` enums need no `sqlx::Type`
    derive while still checking column existence and nullability at compile time.
- **Unlocks `async = true` Rust database stores**:
  - Because `sqlx` is natively async, `CodeTarget::problem` (`crates/rdra-ish-core/src/project.rs`)
    can allow `async = true` with `stores = "sqlx"` (both PostgreSQL and SQLite), closing a
    major gap in today's skeletons.

#### 3. TypeScript — TypeScript 7.1 Content Mappers (primary) and Kysely (alternative)

TypeScript 7.1 (released December 2026) introduced **Content Mappers**: a first-class compiler
plugin point configured in `tsconfig.json` under `"contentMappers"` and enabled on the CLI via
`tsc --runExternalCode`. A content mapper runs as a child process speaking JSON-RPC over STDIO
(`initialize`, `openProject`, `transform`, `closeProject`) and maps non-TypeScript files such
as `.sql` into virtual TypeScript modules for `tsc` and the editor language server.

**As built.** `stores = "reylo"` differs from the plan below in these points:

- The key names the tool, as `"sqlx"` and `"sqlc"` do, in place of `"sql-mapper"` with a profile for each
  mapper: they differ in placeholders, module shape and types. Of the four, `reylo` 0.13.0 alone runs on
  PostgreSQL and SQLite. Kysely and a mapper of our own are not built.
- The files are `stores.ts` and `reads.ts`, `sql/queries`, `sql/reads` and `sql/schema`. `reylo` takes one
  statement in a file, so each of the stores' own tables has its own.
- The types come from a development database, not from a schema file. A statement on a table that the
  database lacks fails the type check, reported as `CodeSqlUntyped`.
- `reylo` types a value by the column of a `VALUES` or a comparison. A value that may be null is written
  `:x::nullable(type)`, and in a `coalesce` where a `CHECK` of the model speaks of the column's null: `reylo`
  refuses a null for a column that a `CHECK` rules it out of, and the store leaves that to the database.
- Whether `run` returns a row, null or an array depends on the unique keys of the development database.
  `rows` in `stores.ts` takes any of them, so the stores compile over a database with other indexes.
- PostgreSQL gives a time with six digits after the second. `instant` drops the zeros at the end, as the other
  stores do, and a cursor keeps the text as the database gave it.
- On SQLite the reads run on a connection of their own. Those of the transactions would see their rows before
  the commit.

##### 3a. Primary TypeScript backend: TS 7.1 SQL Content Mappers (`stores = "sql-mapper"`)

- **Generated files**:
  - `sql/schema.sql`, `sql/store_schema.sql`, and one `.sql` file per query under
    `sql/queries/<query_name>.sql` (e.g. `order_load.sql`, `order_update.sql`,
    `view_orders_by_customer_first.sql`).
  - `stores_sql.ts` and `reads_sql.ts`: import each `.sql` file directly as a typed module,
    execute it over the transaction/driver, and pass every result row through validated
    `rowFromDb` mappers (calling `OrderId.parse`, `OrderStatus.parse`, etc. — zero `as` casts).
    ```ts
    import loadOrderSql from "./sql/queries/order_load.sql";
    ```
  - `tsconfig.rdra.json` (generated by `code_check/ts.rs`): preserves the project's
    `"contentMappers"` configuration and includes `sql/**/*.sql`, and `check --code=build`
    invokes `tsc --noEmit --runExternalCode -p tsconfig.rdra.json`.
- **Two ways to supply the Content Mapper**:
  1. **Ecosystem SQL Content Mappers** (`reylo`, `sqlsure`, `ottersql`, `d1-sql-mapper`):
     - Type-check `.sql` files directly against the schema (via in-process PostgreSQL / PGlite,
       in-memory SQLite, or a dev DB).
     - `rdra-ish` adapts parameter syntax (`$1` / `?` / `:name`) and the thin `runQuery` bridge
       in `db.ts` (written once, owned by the user) to the chosen mapper's runtime API.
  2. **Future first-party `rdra-ish` Content Mapper (`rdra-ish content-mapper`)**:
     - Because a TS 7.1 Content Mapper can be implemented in any language (invoked via
       `package.json` `typescript.contentMapper.exec`), a thin npm wrapper can spawn the
       `rdra-ish` binary itself.
     - With `dynamicConfig: true` and `watchedFiles` covering `rdra.toml` and `*.rdra`,
       `rdra-ish` can type-check `.sql` imports (or map `.sql` queries emitted from `TypedQuery`
       against the model's exact types) with **no live database or PGlite dependency**.
     - As a longer-term extension, the same protocol also lets editors and `tsc` inspect
       `.rdra` imports directly if desired, without altering the core `.sql` workflow.
- **Type-checking vs. runtime boundary (critical TS 7.1 constraint)**:
  - TS 7.1 Content Mappers handle **type-checking only**; `tsc` does not emit JavaScript for
    `.sql` files.
  - At run time, `.sql` imports require one of:
    - a Node `--import` loader hook (such as `reylo/register` or a small generated `.sql`-as-text
      loader), or
    - a bundler plugin (Vite / esbuild / webpack / Wrangler) that loads `.sql` files as text.
  - `db.ts` and `check --code=run` document and wire this preload flag explicitly so
    `node --import ... <probe>` works out of the box in CI.

##### 3b. Alternative TypeScript backend: Kysely (`stores = "kysely"`)

For TypeScript projects not yet on TypeScript 7.1, unable to pass `--runExternalCode`, or
already standardized on Kysely:

- `rdra-ish` generates `db_types.ts` (Kysely `DB` table/column interface derived directly from
  `StoreTables`, including `Generated<T>` for identity and `@derived` columns),
  `stores_kysely.ts`, and `reads_kysely.ts`.
- Uses the exact same validated Row Mapper layer (`rowFromDb` / `rowToDb`, zero `as` casts).
- Static checking happens inside plain `tsc --strict` with no external process or runtime
  loader needed.

### Configuration (`rdra.toml`) and `check --code` integration

Proposed additions to `[code.<lang>]` in `crates/rdra-ish-core/src/project.rs` (backward
compatible with existing `stores = "memory" | "postgres" | "sqlite"`):

```toml
# Go + sqlc
[code.go]
domain    = "domain/domain.go"
skeletons = "service"
stores    = "sqlc"          # new: "sqlc" | "sqlx" | "sql-mapper" | "kysely"
dialect   = "postgres"      # required for backend-named stores: "postgres" | "sqlite"
queries   = "service/sql"   # directory for schema.sql, store_schema.sql, queries
reads     = true            # generate typed Read queries from reads(...)

# Rust + sqlx
[code.rust]
domain       = "src/domain.rs"
skeletons    = "src/service"
async        = true         # allowed with stores = "sqlx"
stores       = "sqlx"
dialect      = "postgres"
queries      = "src/service/sql"
sqlx_checked = false        # false = FromRow + include_str! (default); true = query_file_as!
reads        = true

# TypeScript + TS 7.1 Content Mapper
[code.ts]
domain      = "src/domain.ts"
skeletons   = "src/service"
stores      = "sql-mapper"  # or "kysely"
dialect     = "postgres"
queries     = "src/service/sql"
sql_mapper  = "ottersql"    # adapter profile: "reylo" | "sqlsure" | "ottersql" | "d1-sql-mapper" | "rdra-ish"
reads       = true
```

How `check --code` verifies each stage:

| Stage | What is checked |
|---|---|
| `--code=fresh` | Fingerprint/hash freshness of every file `rdra-ish` writes directly (`domain.*`, `sql/schema.sql`, `sql/store_schema.sql`, `sql/queries*`, `sqlc.yaml` / `db_types.ts`, `stores_*`, `reads_*`). |
| `--code=build` | Go: the statements in `sqlcgen` against the query files, at every level + `go test -run '^$' ./...`. Rust: `cargo check --tests` (with `SQLX_OFFLINE=true` when `sqlx_checked = true` and `.sqlx/` is present). TypeScript: `tsc --noEmit --runExternalCode -p tsconfig.rdra.json` (when `stores = "sql-mapper"`). |
| `--code=run` | Runs the existing conformance traces, `checkStores` probe, PBT (if configured), PostgreSQL concurrency races (`races.rdra`), and new Read-query probes against the real database. |

## Alternatives considered

1. **External `.sql` tools only (no Kysely, no non-macro `sqlx` mode).**
   Rejected as the sole option because: (a) Rust teams often want CI/local builds without a
   running PostgreSQL instance or `.sqlx/` churn during rapid modeling, and (b) many TypeScript
   codebases have not yet upgraded to TS 7.1 or cannot enable `--runExternalCode` in restricted
   build environments. Supporting both non-macro and macro `sqlx`, and both TS 7.1 Content
   Mappers and Kysely, over one `TypedQuery` IR + Row Mapper costs little extra code and covers
   both workflows.
2. **Native driver codegen only (`rdra-ish` generates everything without `sqlc` / `sqlx` / Content Mappers).**
   Rejected as the sole option because it misses the biggest advantage of SQL-first tooling:
   independent verification of SQL syntax, schema columns, and nullability against the real
   dialect catalog, and seamless sharing of the same toolchain with hand-written reporting and
   screen queries.
3. **Deriving DB traits directly on `domain` types (`#[derive(sqlx::Type)]`, `pgtype` methods).**
   Rejected because `domain.{go,rs,ts}` is intentionally zero-dependency and reusable across
   stores, adapters, memory tests, and Verus proofs. Keeping a thin Row Mapper layer preserves
   strict separation between domain invariants and persistence encoding.

## Limits and open questions

- **TS 7.1 SQL Content Mapper ecosystem stability**: TS 7.1 shipped in December 2026 and SQL
  content mappers (`reylo`, `sqlsure`, `ottersql`, `d1-sql-mapper`) differ in placeholder syntax
  (`$1` vs `:name` vs `?`), runtime module shapes (`default` export `Query` vs `.run(db, params)`),
  and PostgreSQL `ENUM` typing. The key names `reylo`, and the tests pin its version and
  the compiler's. A thin built-in `rdra-ish content-mapper` subcommand would avoid third-party churn.
- **SQLite `Decimal` / `Money` precision**: SQLite stores numeric values with dynamic affinity;
  native typed bindings must keep `Money` / `Decimal` as text (or fixed-scale integer) to avoid
  IEEE-754 rounding drift between `domain` and the database.
- **Read-side conformance testing** (done): the conformance traces exercise the writes. `checkReads`
  in the probe calls each generated reader on rows made for it: first and later pages, the edges of
  a range, deleted rows, other tenants, nulls and ties, and no rows at all. The generator evaluates
  the read itself, in `codegen/service/reads_check.rs`, and prints the rows and the answers, so no
  language needs an evaluator of its own and the services gain no code. A test breaks the
  statements and shows that the probe fails.
- **`sqlc` and `LOCK TABLE` / `pg_sequence_last_value`**: `sqlc` 1.32.0 generates code for
  `LOCK TABLE`, `FOR NO KEY UPDATE`, and `pg_sequence_last_value` in a query file. An uncast
  parameter of `setval` or `GREATEST` becomes `any`, so those need a cast. CI should pin the
  `sqlc` version, as this is not documented behavior.

## Implementation plan

- **Phase 1 — Shared `TypedQuery` IR and SQL rewrites (done, but for `@derived`)**
  - `TypedQuery`, `QueryParam`, `ResultColumn` and `Cardinality`, built by `statements.rs` and
    `sql/reads.rs`; explicit columns and the first/after split of `Page::Cursor` in the reads.
  - `stores = "postgres" | "sqlite"` print the same statements as before.
  - Left: the `@derived` columns, and `store_schema.sql`, which Phase 2 writes.
- **Phase 2 — End-to-end PoC of one backend per language family**
  - **Milestone 2a (Rust `sqlx`; done)**: emit `sql/queries/*.sql`, `stores_sqlx.rs`, and
    `reads_sqlx.rs` in both default `FromRow` mode and `sqlx_checked = true` mode; lift the
    `async = true` restriction in `CodeTarget::problem`; pass `codegen_stores.rs` including
    `races.rdra` on PostgreSQL and SQLite.
  - **Milestone 2b (Go `sqlc`; done)**: emit `sql/schema.sql`, `sql/store_schema.sql`,
    `sql/queries.sql`, `sqlc.yaml`, `stores_sqlc.go`, and `reads_sqlc.go`; check `sqlcgen` in
    `check --code` and pass `codegen_stores.rs` + `races.rdra`.
  - **Milestone 2c (TypeScript TS 7.1 Content Mapper, by `reylo`; done. Kysely is not)**: emit `sql/queries/*.sql` +
    `stores_sql.ts` / `reads_sql.ts` with `--runExternalCode` support in `code_check/ts.rs`
    (plus evaluate `rdra-ish content-mapper`), and emit `db_types.ts` + `stores_kysely.ts` /
    `reads_kysely.ts` for Kysely users.
- **Phase 3 — Read-query probe (`checkReads`) and documentation (done)**
  - Evaluate `Query` at generation time, so that `check --code=run`
    verifies generated `reads(...)` implementations (filters, ranges, cursor/offset pagination,
    projections, aggregates, and soft-delete exclusion) alongside Write stores.
  - Update `docs/codegen.md`, `docs/cli-reference.md`, and `docs/design/codegen-skeletons.md`
    once the first backend lands.
