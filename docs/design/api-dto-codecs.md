# API-driven DTO codecs: Zod for TypeScript and Serde for Rust

<!-- derived-from ../language-reference.md#api-contracts -->
<!-- derived-from ../codegen.md#types -->
<!-- constrained-by ./code-check.md -->
<!-- constrained-by ../compatibility.md -->

Status: proposed (2026-12-27). The section "What exists today" describes `main` at `b08ab451`.

## Summary

Models already declare the HTTP API boundary: `api` (`method`, `path`, `idempotency`, `mode`,
`auth` / `auth_scheme`, `requires_permission`, `invokes`), `dto` (typed fields with `@null`,
`@personal`, `@secret`, `String(n)`, `Decimal(p, s)`, `DateTime(tz)`), `request` / `response` /
`error_response`, and `maps_field(Dto.field, Entity.column)`. Today `export --kind openapi` and
`export --kind json-schema` project these definitions, while `codegen` emits only disconnected
flat DTO record types inside `domain.{ts,rs,go}`.

As a result, services still hand-write HTTP boundary codecs (Zod schemas in TypeScript,
dedicated wire DTOs and `TryFrom` mappers in Rust) beside the generated domain code, losing
single-source-of-truth validation, `maps_field` ID typing, and `check --code` drift detection.

Following the same boundary architecture as [typed-sql-stores.md](./typed-sql-stores.md), this
design proposes **opt-in API-driven DTO codec generation** across TypeScript, Rust, and Go:

1. **Keep `domain.{ts,rs,go}` zero-dependency.** No `zod` import is ever added to `domain.ts`,
   and Rust crates can keep `domain.rs` free of `serde` while still getting generated `serde`
   boundary DTOs (existing `[code.rust] serde = true` stays supported unchanged).
2. **One shared API / DTO IR (`ApiBoundaryModel`)** in `rdra-ish-emit`, unifying `api`
   metadata, `{param}` path templates, `request` / `response` / `error_response` sets,
   `TypeDetail` constraints (`String(n)`, `Decimal(p, s)`, `DateTime(tz)`), `@personal` /
   `@secret` sensitivity, and `maps_field` column links.
3. **Language-native DTO boundary files** generated under `[code.<lang>]`:
   - **TypeScript (`dto_codec = "zod"`)**: `dto.ts` emitting Zod schemas for scalars, value
     sets, branded IDs, strict DTO objects, `Sensitive<T>` wrapping, `toDomain` / `fromDomain`
     mappers, and framework-agnostic `<Api>Contract` objects.
   - **Rust (`dto_codec = "serde"`)**: `dto.rs` emitting `#[serde(deny_unknown_fields)]` wire
     structs, redacted `Debug`, `<Api>PathParams`, `oneOf` response/error enums, const HTTP
     metadata, and validated `TryFrom` / `From` mappers into pure `domain.rs`.
   - **Go (`dto_codec = "json"`, follow-up)**: `dto.go` emitting API path-param structs, JSON
     structs with `Validate()`, and `ToDomain()` / `FromDomain()` mappers.
4. **Unified wire contract** across `export --kind openapi`, `export --kind json-schema`, and
   generated DTO codecs — explicitly resolving today's `Money` / `Decimal` and `@null`
   divergences.

## What exists today

- **Model & API declarations (`docs/language-reference.md`)**:
  - `api <Id> "<label>"` carries optional `method` (`GET`, `POST`, `PUT`, `DELETE`), `path`
    (with `{param}` segments), `idempotency`, `mode`, `auth` / `auth_scheme`,
    `requires_permission(Api, Permission)`, and `invokes(UseCase, Api)`.
  - `dto <Id> "<label>" { ... }` uses entity column syntax, including `TypeDetail` (`String(n)`,
    `Decimal(p, s)`, `DateTime(tz)`), `@null`, `@personal`, `@secret`, inline `Enum(...)`, and
    `variation` types.
  - `request(Api, Dto)`, `response(Api, Dto)`, `error_response(Api, Dto)` bind DTOs to an API.
  - `maps_field(Dto.field, Entity.column)` links a DTO field to an entity column (checked by
    `DuplicateFieldMapping` and `UnknownColumn`; types are not yet compared).
- **OpenAPI & JSON Schema exports (`crates/rdra-ish-emit/src/openapi.rs`, `json_schema.rs`)**:
  - `openapi.rs` turns every `api` with both `method` and `path` into an OpenAPI 3.0 operation,
    extracts `{param}` path parameters as required `in: path` strings, emits `components.schemas`
    per `dto`, and emits `oneOf` when an API has several `response` or `error_response` DTOs.
  - `json_schema.rs` exports `Dto.<id>` with `additionalProperties: false`, `maxLength` for
    `String(n)`, `x-rdra-ish-precision` / `x-rdra-ish-scale` / `x-rdra-ish-time-zone`,
    `x-rdra-ish-sensitivity`, and `x-rdra-ish-maps-to`.
- **Current `codegen` (`crates/rdra-ish-emit/src/codegen/`)**:
  - `ir.rs` / `mod.rs` lower each `dto` into `RecordDecl { kind: RecordKind::Dto, .. }`.
    `api` declarations, `request`/`response`/`error_response` bindings, `TypeDetail`, and
    `maps_field` are dropped (except that `slice.rs` follows `request`/`response`/`error_response`
    for `--usecase` / `--buc` JSON slicing, and `sql/reads.rs` uses `maps_field` to build
    `SELECT` projections).
  - **TypeScript (`ts.rs`)**: emits `export type <Dto> = Readonly<{...}>` and a dependency-free
    `parse<Dto>(raw: unknown): Result<<Dto>, InvalidValue>`. No Zod schema and no API contract
    object is emitted.
  - **Rust (`rust.rs`, `crates/rdra-ish-core/src/project.rs`)**: emits `pub struct <Dto>`. When
    `[code.rust] serde = true`, `::serde::Serialize` and `::serde::Deserialize` are derived
    directly onto `domain.rs` types (scalars via `#[serde(try_from = "String")]`, IDs via
    `#[serde(transparent)]`, enums via `#[serde(rename = ...)]`, sensitive records via
    `#[serde(from/into = "<Dto>Row")]`). There is no decoupled API wire layer, no
    `deny_unknown_fields`, no `String(n)` / `Decimal(p, s)` check, no path-param struct, and no
    API operation metadata.
  - **Go (`go.rs`)**: emits `type <Dto> struct` with `json:"..."` tags, without API-scoped
    wrappers or validation methods.
- **Two wire-contract divergences already present in `main`**:
  1. **`Money` / `Decimal` encoding**: `openapi.rs` (`column_schema`) and `json_schema.rs`
     emit `"type": "number"` (`"format": "double"`), whereas `codegen` (`ts.rs`, `rust.rs`,
     `go.rs`) represents `Money` and `Decimal` as decimal text (`"1200.50"`) to prevent
     IEEE-754 rounding loss.
  2. **`@null` key presence**: `openapi.rs` and `json_schema.rs` omit `@null` fields from
     `required` (allowing both missing keys and `null`), whereas `domain.ts`'s `parse<Dto>`
     treats `@null` as `T | null` (requiring `null` or value on an object property).

## Design

### Layering and the pure-domain boundary

```
.rdra (SemanticModel)
  ├─ 1. Domain layer (domain.{ts,rs,go})           -- unchanged; zero external codec deps by default
  ├─ 2. API / DTO IR (codegen::api_ir)             -- shared by codegen DTOs, --format json, and OpenAPI parity
  │      ├─ DtoDecl (fields, TypeDetail, sensitivity, maps_field targets)
  │      └─ ApiDecl (method, path, {param}s, request/response/error_response sets, auth, permissions)
  └─ 3. API boundary layer (opt-in file beside domain or in api/)
         ├─ TypeScript (dto.ts, dto_codec = "zod")   -- Zod schemas, branded transforms, <Api>Contract
         ├─ Rust (dto.rs, dto_codec = "serde")       -- Serde wire structs, PathParams, TryFrom/From mappers
         └─ Go (dto.go, dto_codec = "json")          -- JSON structs, Validate(), ToDomain/FromDomain
```

`domain.{ts,rs,go}` keeps its compatibility contract (`docs/compatibility.md`). Any project
that does not configure `dto` in `[code.<lang>]` sees **zero diff** in generated output.

### Shared API / DTO IR (`ApiBoundaryModel`)

```rust
pub struct ApiBoundaryModel {
    pub dtos: Vec<DtoDecl>,
    pub apis: Vec<ApiDecl>,
}

pub struct DtoDecl {
    pub id: String,
    pub name: String,
    pub doc: Vec<String>,
    pub fields: Vec<DtoField>,
    pub roles: DtoRoles, // used_as_request, used_as_response, used_as_error
}

pub struct DtoField {
    pub wire: String,
    pub ty: FieldType,
    pub nullable: bool,
    pub sensitivity: Option<Sensitivity>,
    pub detail: TypeDetail,              // length (String(n)), precision/scale, time_zone
    pub mapping: Option<FieldMapping>,   // maps_field(Dto.field, Entity.column)
    pub doc: Vec<String>,
}

pub struct FieldMapping {
    pub entity: String,
    pub column: String,
    pub id_type: Option<String>,         // e.g. Some("OrderId") when column is an entity PK/FK
}

pub struct ApiDecl {
    pub id: String,
    pub label: String,
    pub doc: Vec<String>,
    pub method: String,                  // "GET" | "POST" | "PUT" | "DELETE"
    pub path: String,                    // "/orders/{id}"
    pub path_params: Vec<PathParam>,     // ordered {param} names
    pub auth: Option<String>,
    pub idempotency: Option<String>,
    pub mode: Option<String>,
    pub permissions: Vec<String>,
    pub invoking_usecases: Vec<String>,
    pub request: DtoSet,                 // None | One(id) | Many(Vec<id>)
    pub response: DtoSet,                // None (204) | One(id) | Many(Vec<id>)
    pub error_response: DtoSet,          // None | One(id) | Many(Vec<id>)
}
```

Building `ApiBoundaryModel` from `SemanticModel` + `DomainModel` ensures that DTO type names,
inline enum names (`<Dto><Field>`), variation names, and `<Entity>Id` names match `domain.*`
identically, with no second name-claiming pass that could drift.

### Wire-contract rules

Every backend implements the same wire representation per column kind:

| Model construct | Wire JSON | TypeScript (`zod`) | Rust (`serde`) | Go (`json`) |
|---|---|---|---|---|
| `Int` | integer | `z.number().int().refine(Number.isSafeInteger)` | `i64` | `int64` |
| `String` | string | `z.string()` | `String` | `string` |
| `String(n)` | string, len ≤ `n` | `z.string().max(n)` | `String` + `chars().count() <= n` in `TryFrom` | `string` + `utf8.RuneCountInString <= n` in `Validate()` |
| `Bool` | boolean | `z.boolean()` | `bool` | `bool` |
| `Money` / `Decimal` | decimal string (`"1200.50"`) | `MoneySchema` / `DecimalSchema` (`.refine` + `.transform` via `domain.ts` parser) | `String` → `domain::Money::parse` / `Decimal::parse` in `TryFrom` | `string` → `domain.ParseMoney` / `ParseDecimal` |
| `Decimal(p, s)` | decimal string with ≤ `p` total digits, ≤ `s` fractional digits | `DecimalSchema.refine(hasPrecisionScale(p, s))` | precision/scale check in `TryFrom` | precision/scale check in `Validate()` |
| `Date` | ISO-8601 calendar date (`"2026-11-07"`) | `DateSchema` (delegating to `Date.parse` calendar check) | `String` → `domain::Date::parse` | `string` → `domain.ParseDate` |
| `DateTime` | RFC-3339 timestamp with offset | `DateTimeSchema` (delegating to `DateTime.parse`) | `String` → `domain::DateTime::parse` | `string` → `domain.ParseDateTime` |
| `Enum(...)` / `variation` | exact wire variant string | `z.enum([...])` | generated wire enum with `#[serde(rename = "...")]` → domain enum | `string` + `domain.Parse<Enum>` |
| `@null` | `null` (or absent — see Open Decision 5) | `.nullable()` (or `.nullish()` per decision) | `Option<T>` (with `#[serde(default)]` if optional) | `*T` |
| `maps_field` to PK/FK | underlying `Int` or `String` | `.transform` / `.pipe` to `<Entity>Id` | `TryFrom` produces `domain::<Entity>Id` | `ToDomain()` produces `domain.<Entity>Id` |
| `@personal` / `@secret` | bare value on wire, redacted in memory/logs | request wraps into `Sensitive.of(...)`; response unwraps via `Sensitive.expose(...)` | wire struct implements redacted `Debug`; `TryFrom` wraps in `domain::Sensitive<T>` | wire struct implements `fmt.Stringer` redaction; `ToDomain()` wraps `Sensitive` |
| Unknown fields on request | rejected | `z.object({ ... }).strict()` | `#[serde(deny_unknown_fields)]` | `json.Decoder.DisallowUnknownFields()` helper |
| Multiple DTOs (`response` / `error_response`) | `oneOf` | `z.union([A, B])` | `#[serde(untagged)] pub enum <Api>Response { A(AWire), B(BWire) }` | tagged wrapper / helper |

### Language outputs

#### 1. TypeScript — Zod (`dto_codec = "zod"`)

For the `CreateOrder` API in `docs/language-reference.md`:

```rdra
api CreateOrder "Create order"
  method POST
  path "/orders/{tenant_id}"
  idempotency "idempotent"
  mode sync
  auth bearer

dto CreateOrderRequest "Create order request" {
  customer_id: Int
  note: String(200) @null
}
dto OrderResponse "Order response" {
  order_id: Int
  customer_id: Int
}
maps_field(OrderResponse.order_id, Order.id)
maps_field(OrderResponse.customer_id, Order.customer_id)
request(CreateOrder, CreateOrderRequest)
response(CreateOrder, OrderResponse)
```

`codegen --code` writes `dto.ts` (imports only `zod` and `../domain.ts`):

```ts
// Generated by rdra-ish codegen (experimental): API DTO codecs (zod).
// rdra-ish codegen fingerprint: model=<hash> code=<hash>
import { z } from "zod";
import {
  Date as DomainDate,
  DateTime as DomainDateTime,
  Decimal as DomainDecimal,
  Money as DomainMoney,
  OrderId,
  CustomerId,
  type CreateOrderRequest,
  type OrderResponse,
} from "../domain.ts";

const safeIntSchema = z
  .number()
  .int()
  .refine((n) => globalThis.Number.isSafeInteger(n), "expected a safe integer");

export const OrderIdSchema = safeIntSchema.transform((v, ctx) => {
  const r = OrderId.parse(v);
  if (!r.ok) {
    ctx.addIssue({ code: "custom", message: r.error.reason });
    return z.NEVER;
  }
  return r.value;
});

export const CreateOrderRequestSchema = z
  .object({
    customer_id: safeIntSchema,
    note: z.string().max(200).nullable(),
  })
  .strict();

export type CreateOrderRequestWire = z.input<typeof CreateOrderRequestSchema>;
export type CreateOrderRequestParsed = z.output<typeof CreateOrderRequestSchema>;

export const OrderResponseSchema = z
  .object({
    order_id: OrderIdSchema,
    customer_id: CustomerIdSchema,
  })
  .strict();

export const CreateOrderPathParamsSchema = z
  .object({
    tenant_id: z.string().min(1),
  })
  .strict();

export const CreateOrderContract = {
  id: "CreateOrder",
  method: "POST",
  path: "/orders/{tenant_id}",
  auth: "bearer",
  idempotency: "idempotent",
  mode: "sync",
  permissions: [] as readonly string[],
  params: CreateOrderPathParamsSchema,
  request: CreateOrderRequestSchema,
  response: OrderResponseSchema,
  errorResponse: null,
} as const;
```

Design properties for TypeScript:
- **Zero `as` assertions and zero user-defined type guards**: all narrowing happens inside Zod
  parsers and `domain.ts`'s `Result`-returning `.parse(...)` functions, staying compliant with
  strict lint rules (such as repositories banning type assertions and `value is ...` guards).
- **Framework-agnostic**: `<Api>Contract` plugs directly into Hono (`@hono/zod-openapi`),
  Fastify (`fastify-type-provider-zod`), Express middleware, or plain `fetch` clients without
  coupling `rdra-ish` to any web framework.
- **Exact calendar / decimal parity**: `DateSchema`, `DateTimeSchema`, `MoneySchema`, and
  `DecimalSchema` delegate directly to `domain.ts` parsers so DTO validation never accepts a
  date like `"2026-02-29"` or `"2026-13-45"` that `domain.ts` rejects.

#### 2. Rust — Serde (`dto_codec = "serde"`)

For the same model, `codegen --code` writes `dto.rs` (when `[code.rust] dto = "src/api/dto.rs"`
and `dto_codec = "serde"`). `domain.rs` needs **no** `serde` dependency:

```rust
// Generated by rdra-ish codegen (experimental): API DTO codecs (serde).
// rdra-ish codegen fingerprint: model=<hash> code=<hash>
use crate::domain;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DtoError {
    pub field: &'static str,
    pub reason: String,
}

impl ::core::fmt::Display for DtoError { /* ... */ }
impl ::std::error::Error for DtoError {}

#[derive(Debug, Clone, PartialEq, Eq, ::serde::Serialize, ::serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateOrderRequestWire {
    pub customer_id: i64,
    pub note: Option<String>,
}

impl ::core::convert::TryFrom<CreateOrderRequestWire> for domain::CreateOrderRequest {
    type Error = DtoError;

    fn try_from(wire: CreateOrderRequestWire) -> Result<Self, Self::Error> {
        if let Some(ref note) = wire.note {
            if note.chars().count() > 200 {
                return Err(DtoError {
                    field: "note",
                    reason: "exceeds max length 200".to_string(),
                });
            }
        }
        Ok(Self {
            customer_id: wire.customer_id,
            note: wire.note,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, ::serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateOrderPathParams {
    pub tenant_id: String,
}

pub mod create_order {
    pub const ID: &str = "CreateOrder";
    pub const METHOD: &str = "POST";
    pub const PATH: &str = "/orders/{tenant_id}";
    pub const AUTH: Option<&str> = Some("bearer");
    pub const IDEMPOTENCY: Option<&str> = Some("idempotent");
    pub const MODE: Option<&str> = Some("sync");
    pub const PERMISSIONS: &[&str] = &[];
    pub type PathParams = super::CreateOrderPathParams;
    pub type Request = super::CreateOrderRequestWire;
    pub type Response = super::OrderResponseWire;
}
```

Design properties for Rust:
- **Decouples `serde` from `domain.rs`**: crates can keep `domain.rs` pure (for Verus proofs,
  no-std/minimal crates, or strict architectural layering) while still generating full `serde`
  HTTP DTOs in `dto.rs`.
- **Preserves `[code.rust] serde = true`**: projects that already derive `serde` directly on
  `domain.rs` continue to work unchanged. When both `serde = true` and `dto` are configured,
  `dto.rs` still adds `deny_unknown_fields`, `String(n)`/`Decimal(p, s)` validation, path
  params, `oneOf` unions, and `<api>` operation metadata.
- **Redacted `Debug` on sensitive DTOs**: any DTO wire struct with a `@personal` or `@secret`
  field gets a manual `Debug` impl printing `[REDACTED]`, matching `domain.rs`'s `redacted_debug`.
- **Framework-agnostic**: `create_order::{METHOD, PATH, PathParams, Request, Response}` plugs
  cleanly into `axum::extract::{Path, Json}`, `actix_web::web::{Path, Json}`, or `poem`
  without adding any HTTP framework dependency.

#### 3. Go — `encoding/json` (`dto_codec = "json"`, follow-up)

In `dto.go` (same package as the API layer, importing `domain`):
- `<Dto>Wire` structs with `json:"<wire>"` tags, a `Decode<Dto>(r io.Reader)` helper using
  `DisallowUnknownFields()`, a `Validate() error` method checking `String(n)`, `Decimal(p, s)`,
  `Date`/`DateTime`, and enums, and `ToDomain()` / `FromDomain()` mappers.
- `<Api>PathParams` and `const` metadata (`<Api>Method`, `<Api>Path`, etc.).

### Configuration (`rdra.toml`) and `check --code` integration

Proposed additions to `CodeTarget` in `crates/rdra-ish-core/src/project.rs` (all optional;
existing configs are unaffected):

```toml
[code.ts]
domain    = "../src/domain.ts"
dto       = "../src/api/dto.ts"
dto_codec = "zod"                # default when `dto` is set under [code.ts]: "zod"

[code.rust]
domain    = "../src/domain.rs"
dto       = "../src/api/dto.rs"
dto_codec = "serde"              # default when `dto` is set under [code.rust]: "serde"

[code.go]
domain    = "../src/go/api/dto.go"
dto_codec = "json"               # default when `dto` is set under [code.go]: "json"
```

Validation in `CodeTarget::problem`:
- `dto_codec` without `dto` is a configuration error.
- Invalid `(lang, dto_codec)` combinations (e.g., `dto_codec = "zod"` under `[code.rust]`)
  exit 1 with a clear message, matching the existing `serde` check in `codegen_cmd.rs`.
- `dto` with `adapter` is rejected until adapter-mode DTOs are explicitly designed.

How `check --code` verifies `dto`:

| Stage | What is checked |
|---|---|
| `--code=fresh` | Verifies `dto` exists and matches the regenerated content (via the `rdra-ish codegen fingerprint` line). |
| `--code=build` | Includes `dto` in `tsconfig.rdra.json` (TypeScript), `cargo check --tests` (Rust), or `go test -run '^$' ./...` (Go). Missing `zod` or `serde` dependencies emit a dedicated diagnostic (`CodeDtoLibraryMissing`), analogous to `CodePbtLibraryMissing`. |
| `--code=run` | Runs an optional generated round-trip check (or test suite in `rdra-ish-cli`) confirming valid DTO fixtures round-trip cleanly and invalid inputs (`String(n)` overflow, bad `Date`/`DateTime`, unknown fields, invalid enum) are rejected. |

## Alternatives considered

1. **Emit Zod schemas directly inside `domain.ts` (behind a `[code.ts] zod = true` flag).**
   Rejected as the primary design because `domain.ts` is intentionally zero-dependency and
   covered by `docs/compatibility.md`. Adding `import { z } from "zod"` to `domain.ts` breaks
   standalone `tsc` / Node execution when Zod is absent and conflates domain invariants with
   HTTP wire policy (strict unknown-field rejection, path parameters, HTTP methods).
2. **Rely solely on OpenAPI code generators (`openapi-typescript`, `progenitor`, `oapi-codegen`)
   reading `export --kind openapi`.**
   Rejected as the sole path because: (a) it introduces a second toolchain step outside
   `check --code=fresh|build`, (b) third-party OpenAPI generators cannot import `domain.{ts,rs,go}`
   branded IDs, `Sensitive<T>`, or `Date`/`DateTime`/`Decimal` value types, forcing manual glue
   mappers anyway, and (c) OpenAPI 3.0 loses `maps_field` and `Decimal(p, s)` precision unless
   paired with custom extensions. Both workflows coexist: `export --kind openapi` stays the
   external spec artifact while `dto.{ts,rs,go}` serves the service's own boundary.
3. **Target Standard Schema / Valibot instead of Zod for TypeScript.**
   Zod is the dominant TypeScript validation library (and Zod v3.24+ / v4 natively implements
   Standard Schema). Making `dto_codec` an explicit key (`"zod"`) leaves room for `"valibot"`
   or `"arktype"` later over the exact same `ApiBoundaryModel` IR.

## Decisions needed before implementing

1. **Zod version target (TypeScript)**:
   - **A (Recommended)**: Emit the common API subset (`z.object(...).strict()`, `z.enum(...)`,
     `z.string().max(n)`, `z.number().int()`, `.nullable()`, `.refine(...)`, `.transform(...)`)
     verified in CI against both Zod v3.24+ and Zod v4.
   - **B**: Target Zod v4 only (`zod/v4` idioms such as `z.strictObject`, `z.int()`).
2. **Wire encoding of `Money` / `Decimal` between `export --kind openapi` and `codegen`**:
   - **A (Recommended)**: Align `openapi.rs` and `json_schema.rs` with `codegen` by emitting
     `Money` / `Decimal` as decimal strings (`"type": "string"`,
     `"pattern": "^-?[0-9]+(\\.[0-9]+)?$"`, `"x-rdra-ish-format": "decimal"`), avoiding
     IEEE-754 precision loss across OpenAPI, Zod, and Serde. Note: this changes existing
     OpenAPI / JSON Schema snapshots and must be noted in `CHANGELOG.md`.
   - **B**: Keep `number` in OpenAPI / JSON Schema and string in `codegen` (leaves a
     permanent OpenAPI ↔ Zod/Serde mismatch).
3. **`maps_field` type tightening on DTO fields**:
   - **A (Recommended)**: When `maps_field(Dto.field, Entity.column)` maps to an entity PK/FK
     column, convert to `<Entity>Id` in the parsed DTO / `TryFrom` mapper, and add a `check`
     diagnostic (`DtoFieldMappingTypeMismatch`) when the DTO field's base type disagrees with
     the target column's base type (e.g. `String` mapped to `Int` PK).
   - **B**: Keep DTO fields purely as declared in `dto { ... }` and emit `maps_field` only as
     doc comments.
4. **Relationship with `[code.rust] serde = true`**:
   - **A (Recommended)**: Keep `[code.rust] serde = true` as-is for crates that want derives
     directly on `domain.rs`, and introduce `[code.rust] dto` + `dto_codec = "serde"` for
     decoupled API-boundary DTOs with `deny_unknown_fields`, `TypeDetail` checks, path params,
     and `TryFrom` mappers.
   - **B**: Deprecate `[code.rust] serde = true` in favor of `dto.rs`.
5. **`@null` key presence on JSON request DTOs**:
   - **A (Recommended)**: Align `openapi.rs` and generated DTOs explicitly — `@null` means
     nullable (`null` allowed, key required) unless a dedicated `@optional` modifier is added
     to the DSL.
   - **B**: Treat `@null` as both nullable and optional on input (`.nullish()` in Zod,
     `#[serde(default)]` in Serde, omitted from `required` in OpenAPI).

## Limits

- **HTTP status codes, query parameters, and headers**: the DSL currently models `method`,
  `path` (`{param}`), `auth`, `idempotency`, `mode`, `requires_permission`, and body DTOs
  (`request`, `response`, `error_response`). It does not yet model per-DTO HTTP status codes,
  query-string schemas, or custom headers; multiple `response` / `error_response` DTOs
  therefore emit unions (`z.union` / `#[serde(untagged)]`), matching `openapi.rs`'s `oneOf`.
- **Nested / array DTO fields**: DTO fields currently share entity column types (scalars,
  enums, variations). Nested DTOs or list fields (`Vec<ItemDto>`) would require a separate
  DSL syntax extension and are out of scope for Phase 1–3.
- **No HTTP router generation**: `dto.{ts,rs,go}` emits framework-agnostic schemas, structs,
  mappers, and metadata constants, not framework-specific route handlers or server boilerplate.

## Implementation plan

- **Phase 1 — Shared `ApiBoundaryModel` IR & wire-contract alignment**
  - Add `ApiBoundaryModel` (`ApiDecl`, `DtoDecl`, `DtoField`, `FieldMapping`, `DtoSet`) in
    `crates/rdra-ish-emit/src/codegen/api_ir.rs`.
  - Expose `apis` in `codegen --format json` (consistent with `types` and `usecases`).
  - Settle Decisions 2, 3, and 5 (`Money`/`Decimal` wire type, `maps_field` type check, and
    `@null` requiredness) and align `openapi.rs` / `json_schema.rs` accordingly.
- **Phase 2 — TypeScript Zod backend (`[code.ts] dto` + `dto_codec = "zod"`)**
  - Extend `CodeTarget` in `crates/rdra-ish-core/src/project.rs` with `dto` and `dto_codec`.
  - Implement `crates/rdra-ish-emit/src/codegen/dto/ts_zod.rs`.
  - Wire freshness, `tsconfig.rdra.json` inclusion, and `CodeDtoLibraryMissing` into
    `crates/rdra-ish-cli/src/code_check/`.
  - Add end-to-end build & round-trip tests (valid/invalid payloads, `String(n)`,
    `Decimal(p, s)`, calendar `Date`, `Sensitive<T>`, `maps_field` IDs, unknown keys) in
    `crates/rdra-ish-cli/tests/codegen_dto.rs`.
- **Phase 3 — Rust Serde backend (`[code.rust] dto` + `dto_codec = "serde"`)**
  - Implement `crates/rdra-ish-emit/src/codegen/dto/rust_serde.rs` (wire structs,
    `deny_unknown_fields`, redacted `Debug`, `PathParams`, `oneOf` enums, `TryFrom`/`From`
    mappers, operation metadata modules).
  - Verify `cargo check --tests` and round-trip tests on crates where `domain.rs` has
    `serde = false`, as well as crates with `serde = true`.
- **Phase 4 — Go parity & OpenAPI cross-check**
  - Implement `crates/rdra-ish-emit/src/codegen/dto/go_json.rs`.
  - Add a parity test across `samples/patterns/api-contract` and multi-API models verifying
    OpenAPI 3.0 schemas, JSON Schema, Zod schemas, and Serde wire structs agree on every field
    name, wire type, enum variant, and nullability rule.
  - Document `dto` / `dto_codec` in `docs/codegen.md` and `docs/cli-reference.md`.
