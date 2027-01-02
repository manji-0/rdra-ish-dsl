# Contracts

<!-- derived-from ../../../docs/cli-reference.md#the-code-tables -->
<!-- derived-from ../../../docs/cli-reference.md#codegen -->

What to put in `[code.<lang>]`, what `codegen` prints, and how a service implements a use
case against it.

## The table

Only `domain` is required. `probe` and `service` enable `build`, and `traces` adds the conformance
test that `run` runs. With `skeletons`, `service`, `new` and `module` have defaults: leave them out.
A service that writes its own service layer names them:

```toml
[code.ts]
domain = "../web/src/domain.ts"
traces = "../web/src/traces.txt"
probe = "../web/src/rdra_contract.ts"
service = "../web/src/order_service.ts#OrderService"

[code.rust]
domain = "../svc/src/domain.rs"
traces = "../svc/tests/traces.txt"
probe = "../svc/tests/rdra_contract.rs"
service = "svc::service::Service"
module = "svc::domain"
new = "svc::service::Service::new()"

[code.go]
domain = "../shop/domain/domain.go"
traces = "../shop/svc/traces.txt"
probe = "../shop/svc/rdra_contract_test.go"
service = "example.com/shop/svc.Service"
new = "svc.New()"
```

| Key | Meaning |
|---|---|
| `domain` | The generated domain code. Required, unless the table names `adapter`. |
| `traces` | The conformance traces; with it, `domain` also holds the conformance port and harness. |
| `harness` | A file for the part of `domain` that only tests run: the conformance port and harness. In TypeScript import those names from it, not from `domain`. Go: in the directory of `domain`, not a `_test.go`. |
| `probe` | The file stating that `service` implements each use case's contract: Rust, a file under the crate's `tests/`; TypeScript, a `.ts` file; Go, a `_test.go` in the service's package. |
| `service` | Rust: the type's path (`svc::service::Service`). TypeScript: its file and export (`path#Type`). Go: `<import path>.<Type>`. |
| `module` | Rust: the generated module's path (`svc::domain`). Go: `domain`'s import path. |
| `new` | An expression making a fresh service, for the conformance test. Required in Rust. |
| `package` | Go: the package name of `domain`. Default `domain`. |
| `seal` | TypeScript: `false` writes `domain` as `codegen --no-seal` does. Leave it out: by default a state built as an object literal, skipping the transition function, fails `build` (TS2741) instead of passing `run`. |
| `tsconfig` | TypeScript: the tsconfig the probe's `tsconfig.rdra.json` extends. |
| `async` | Rust: `true` makes the contracts async ([An async Rust service](#an-async-rust-service)). |
| `serde` | Rust: `true` derives `::serde::Serialize` and `::serde::Deserialize` on ids, scalars, value sets, rows, records, events and run marks, in the model's spelling; an entity with states goes over the wire as its row and comes back through `from_row`. The crate needs `serde` with `derive`. Default `false`. |
| `dto` | Experimental: a file for the DTOs of the model's APIs ([The DTOs of an API](#the-dtos-of-an-api)). Rust: a module of the same crate, which needs `serde` with `derive`. Go: in another directory than `domain`, with Go 1.27 or later in `go.mod`. |
| `validate` | The DTOs whose generated reader also calls a validator of the service's own, such as `["CreateOrderRequest"]`. `codegen --code` writes `<dto>_validator` beside the `dto` file once. Needs `dto`. |
| `http_test` | Experimental: the file with the function that gives a request to the service's router, written once. `check --code=run` then sends the model's calls through the handlers (`code-check.md`). Needs `dto`, `traces`, `probe` and `skeletons`. |
| `root` | Where the build runs. Default: the nearest directory above `domain` with `Cargo.toml`, `go.mod`, `package.json`, or `tsconfig.json`. |
| `build`, `run` | A command list replacing the language's default. |
| `conformance_states` | The states the BFS of each cone (the part of the model behind one or more use cases) explores at most. Default `262144`. |
| `pbt` | Experimental: the property test `codegen --code` writes and `check --code=run` runs (`code-check.md`). TypeScript, a `.ts` file; Rust, a `.rs` file under the crate's `tests/`; Go, a `_test.go` beside `probe`. Needs `domain`, `traces`, and `service`, so not with `adapter`; in Rust also `module` and `new`; in Go also `probe`. |
| `pbt_cases`, `pbt_seed` | The number of generated cases (default 200) and their seed (default 0). Need `pbt`. |
| `skeletons` | Experimental: a directory for the files you write once, a store per entity and the open values per use case; the rest of the service layer is generated ([The skeletons](#the-skeletons)). |
| `stores` | Experimental: `"memory"`, `"postgres"` or `"sqlite"`, or `"sqlx"` for async Rust, `"sqlc"` for Go and `"reylo"` for TypeScript, generates the stores and the database of `skeletons` too. |
| `test_database` | The image of the PostgreSQL server `check --code=run` starts in Docker for the tests: `"postgres:17"`. |
| `value_tests` | Experimental: `true` writes a test beside each values function of `skeletons`, for you to fill in. |
| `dialect` | The database of `stores = "sqlx"`, `"sqlc"` or `"reylo"`: `"postgres"` or `"sqlite"`. |
| `sqlx_checked` | Experimental: `true` checks the statements of `stores = "sqlx"` against a database when the crate compiles. Default `false`. |
| `adapter` | In place of `domain`, with `traces`: for a project that renamed or rewrote the domain code it took, a file of plain data with the `ModelAdapter` interface the service implements over its own code. `fresh` then leaves the domain code alone. |

`[code.typescript]` is another spelling of `[code.ts]`. An unknown key fails every loading
command with the line. TypeScript `run` needs Node 22.18 or later, the service's imports
name the `.ts` files, and the `package.json` sets `"type": "module"` (npm 11's `npm init -y`
writes `"commonjs"`: `build` then fails with `CodeCommonJs`, or `run` with a
`CodeConformance` that says so).

### The DTOs of an API

<!-- derived-from ../../../docs/codegen.md#the-dtos-of-an-api -->

With `dto` in the table, do not write a wire type or a schema for a request or response
body: read and write the DTO of the generated file. A value read has passed every check of the model,
its ids have their types, and its marked fields are wrapped.

| | TypeScript | Rust | Go |
|---|---|---|---|
| Read | `CreateOrderRequest.parseJson(text)`, or `.parse(json)` | `serde_json::from_str::<CreateOrderRequest>(text)` | `json.Unmarshal(data, &request)`, of `encoding/json/v2` |
| Write | `CreateOrderRequest.encode(value)` | `serde_json::to_string(&value)` | `json.Marshal(value.Wire())` |
| Path parameters | `CreateOrderPathParams.parse(params)` | `create_order::PathParams` | `ReadCreateOrderPathParams(r.PathValue)` |
| The routes | `apiRoutes(handlers)` | `api_routes(ApiHandlers { .. })` | `ApiRoutes(handlers)` |
| The answer to an error | `apiRefusal(result.error)` | `ApiFailure::from(error).refusal()` | `ApiRefusalOf(err)` |
| One of several bodies | `CreateOrderContract.response.parse(json)` | the enum `create_order::Response` | `ParseCreateOrderResponseBody(data)` |

- TypeScript: prefer `parseJson`, which refuses a field given twice. The DTO itself is a Standard
  Schema, so give it to a framework that takes one (Hono, tRPC). The tsconfig needs
  `allowImportingTsExtensions`.
- Go: always write `value.Wire()`. The DTO itself marshals its marked fields as `"[REDACTED]"`.
- Writing checks no length and no digits, so round an amount to its scale before you write it.
- A list of a DTO, `lines: List(OrderLineRequest, 1..50)`, reads into a list of values that are checked. Map each to
  the row of a `.many()` use case.
- A path parameter that `maps_field(ViewOrderApi.order_id, Order.id)` maps is an `OrderId`. Without it, it is text: add the line to the
  model rather than a parse to the handler.
- An amount is decimal text on the wire (`"1200.50"`), as in the OpenAPI export.

A rule on a request goes in the model where it can be said there (the type, `@check`). For one that cannot, and that
reads the request alone, add the DTO to `validate`, run `codegen --code`, and write the function in the new file. A
rule that needs a row or the caller goes in the values function or `allow`. Never put a value in a reason.

Make every route with `apiRoutes` (Rust `api_routes`, Go `ApiRoutes`), not from strings: its `ApiHandlers` has a
handler for each API of the model, so one you leave out does not compile. `check --code` warns
`CodeRoutesUnchecked` while no file calls it. A path writes a parameter as `{id}`; Hono and Express want `:id`.

### Personal data and secrets

<!-- derived-from ../../../docs/codegen.md#personal-data-and-secrets -->

A `@personal` or `@secret` column is `Sensitive<T>` (Go `Sensitive[T]`) in states, records and
inputs, and prints as `[REDACTED]`. Wrap what a request brings in as it enters
(`Sensitive.of(v)`, `Sensitive::new(v)`, `SensitiveOf(v)`) and call `expose()` only where the
value leaves: a hash comparison, a mail, an API response. Store `<Entity>Row` (`toRow`,
`into_row`, `MemoToRow`), which holds the values bare: the JSON of a state or record holds
`[REDACTED]`. In TypeScript do not log a row or a DTO, which print their values.

### Ceilings

<!-- derived-from ../../../docs/cli-reference.md#ceilings -->

A column a use case adds to (`sets(Again, Visit.count == Visit.count + 1)`) gets a ceiling
constant in the generated code, and an addition past it is `Rejected`
(`Ceiling_Visit_count`). So does an `Int`, `Money` or `Decimal` column that the model compares and the caller
passes a value for (`sets(Grant, Account.credit == present)`). Without a key the ceiling is the top of the Int range `check` ran
at, 5 by default: a bound of the check, not of the business. The conformance run expects that
refusal, so it passes with the wrong limit. Ask the user for the real one. A limit of the business
goes in the model as a `@range` on the column (`count: Int @range(0..99)`): the code then refuses a
value outside as `Range_Visit_count`, and the SQL and the DTOs hold it too. For a limit that is only
the implementation's, set the ceiling:

```toml
[code.ceilings]
default = 1000000
"Visit.count" = 99
```

`default` covers every such column that no other key names. A value below the
checked range is an error. On a column with a `@range` a key can only lower the range's top.

## What `codegen` prints

| | Rust | TypeScript | Go |
|---|---|---|---|
| State type | enum of structs, `kind()` | union of `Readonly` types told apart by `kind` | interface per state, `Kind()`, `<Entity>Visitor[R]` |
| Row and parse | `<Entity>Row`, `Order::from_row`, `into_row` | `<Entity>Row`, `Order.fromRow`, `Order.toRow`, `parseOrderRow(unknown)` | `<Entity>Row`, `OrderFromRow`, `OrderToRow` |
| Ids and scalars | `OrderId::from(7)`, `"12.50".parse::<Money>()` | `OrderId.parse(1)`, `Date.parse(..)`, each a `Result` | `ParseOrderId`, `ParseMoney(..)` |
| Dispatcher | `run_pay` | `runPay` | `RunPay` |
| Error | `Result<_, PayError>` | `Result<PayOutcome, PayError>` | `(result, error)`, `*PayError` with a `Kind` |
| Contract | trait `PayUseCase`: `prepare_pay`, `commit_pay` | type `PayUseCase`: `preparePay`, `commitPay`, each a `Promise` | interface `PayUseCase`: `PreparePay`, `CommitPay` |
| Conformance | `conform(\|\| Svc::new(), &traces)` | `await conform(() => newService(), traces)` | `Conform(func() ConformancePort {..}, traces)` |

- A state type exists only for an entity whose Enum column `transitions` drive. Only a
  transition function and `fromRow` make a state, so a call from a wrong state does not
  compile. A rule narrows a nullable column in a state (`invariant(..).when(status == paid)
  .then(paid_at == present)` makes `paid_at` present there).
- A use case gets one transition function per combination of its rows' source states; a
  row it only takes the id of, such as a parent, is taken in any state. It takes the rows, then one input per value the model leaves open (a `present`, a chosen
  variation, a created row's free column, a date the model gives as a number).
- A condition that compares a `Date` or `DateTime` column with `now` makes the function and its
  contract take the current time, `now`. Read the clock once per call, in the caller, and pass
  it. A `snapshot` returns a `DateTime` as the traces write it, in UTC with seconds and `Z`.
- `<UseCase>Error` is `NotEnabled` (the use case does not run from these states; its `conditions`
  name the conditions a row's state breaks, to tell a user why),
  `NotFound` (a row the call names does not exist), `Rejected` (a condition applied to it
  fails), `InvalidArgument` (a row breaks what the model keeps), or `StoreFailed` (the store
  failed; it carries the store's error as its cause). Every use case has `NotFound` and
  `StoreFailed`; only the service returns them, since the generated functions take rows
  already loaded. The generated code never panics or throws, except TypeScript's
  `assertNever`.
- An HTTP service maps the cases to statuses. With `dto`, take them from `apiRefusal` (Rust
  `ApiFailure::refusal`, Go `ApiRefusalOf`) instead of a table of your own: it returns the status, a
  code and a text with no value of a row. Look at the error first for an answer of the service's own, and log a
  `StoreFailed`, of which the answer says nothing. Answer a request that could not be read with a 400 before that: Go's
  `ApiRefusalOf` makes a 500 of any error it does not know. The file has it once an API has a `method` and a `path`:

  | Case | Status |
  |---|---|
  | `NotFound` | 404 |
  | `NotEnabled` | 409 |
  | `Rejected` | 422 |
  | `InvalidArgument` | 400 |
  | `StoreFailed` | 500 |
- A use case actors perform takes a caller first: `by: <UseCase>Caller`, made only from
  `<Actor>Capability::issue()` (Go `Issue<Actor>Capability()`). Whether the actor was
  authenticated is the service's job. In Go, refuse a call when `CallerValid(by)` is false.
- A use case split into transactions has one function per step, linked by run marks the
  service stores. An event a use case raises is a value the triggered use case takes.
- A use case outside the vocabulary the generator prints gets no function; the header says
  why, and the service writes it through its entry point (`run_<action>`).

- The doc comment of a contract says what the use case is for (its description), who performs
  it or what starts it, its screens and APIs, and the requirements its BUCs serve. Read it
  before you write the service's methods.

## A use case in the service

`prepare` reads and decides; `commit` writes.

1. `prepare`: load the rows by id, convert each with `fromRow`, call the dispatcher, and
   return its result. Write nothing. A row the call names that does not exist is `NotFound`
   (entity, id); a store that fails is `StoreFailed`, with the store's error as its cause.
   A missing run mark or event is `NotEnabled`: the row exists and is not in that run.
2. `commit`: in one transaction, write each row only where it still is what the result's
   `<row>_expected` names: `UPDATE .. WHERE id = ? AND status = ?`. A write that matches no
   row rolls back and is `NotEnabled`, also when the row was deleted meanwhile. A store error
   rolls back and is `StoreFailed`. Hold what `prepare` read until then (the
   `OneTransaction` obligation). The expected source per language:

   | | Created row | Row in a state | Record |
   |---|---|---|---|
   | Rust `ExpectedSource` | `Absent` | `In { column, value }` | `Present` |
   | TypeScript `ExpectedSource` | `{ kind: "absent" }` | `{ kind: "in", column, value }` | `{ kind: "present" }` |
   | Go `ExpectedSource` | `{Absent: true}` | `{Column: "status", Value: "paid"}` | `{}` |

3. `ConformancePort`: `seed` empties the store and stores a snapshot's rows; `snapshot`
   returns every row (state types as `<Entity>Row`), every pending run mark, and every
   raised event a triggered use case reads. Nothing consumes a raised event: it stays on its
   row. In Go both return an `error` for a store that fails; return it rather
   than panic. A seeded state can hold a child whose parent row is absent (`check` warns
   `PreExistingChildOfCreatedParent_*`), so a store that enforces `Ref_*` as a foreign key
   turns that check off while `seed` runs. The harness makes a port with `new` once per
   trace, so keep `new` cheap (one shared database that `seed` clears).

The harness runs each trace on a fresh service, compares the store with the model's state
after every call, and expects each call the model refuses to fail and change nothing. It
checks what is stored, not how. It checks the kind too: a call on a row that does not exist
must be `NotFound`, and a call from the wrong states `NotEnabled`, not the other way round.
For a triggered use case or a later step of a split use case, a call that breaks several
preconditions takes the kind of the first check it fails, in this order: the rows
(`NotFound`), the function (`NotEnabled`, `InvalidArgument`, `Rejected`), then the raise it
reads or the run mark it continues. Check the raise and the mark after the function
returns, not before: a call that no raise names and a condition refuses must be `Rejected`,
and a later step without its mark on a row in the wrong state must be `NotEnabled`.
A `StoreFailed` anywhere fails the run as a failure of the service.

To build before every use case is written, take the unimplemented port: embed
`domain.UnimplementedConformancePort` in the Go service struct, extend
`UnimplementedConformancePort` in TypeScript, or write `impl UnimplementedPayUseCase for
Service {}` in Rust for each contract not written yet. An entry point (`Run<Action>`) has no
stand-in: write it. Write the store (`seed`, `snapshot`) first: the run fails while those
reach the stand-in. `check --code=run` then passes with a
`CodeUnimplemented` warning listing the use cases still unwritten; `--deny-incomplete` fails on
it, so run with it before calling the service done.

```rust
impl PayUseCase for Service {
    fn prepare_pay(&mut self, order: OrderId, order_paid_at: DateTime) -> Result<PayOutcome, PayError> {
        run_pay(self.order(order, "Pay")?, order_paid_at)
    }

    fn commit_pay(&mut self, write: PayOutcome) -> Result<(), PayError> {
        let PayOutcome::Ran(r) = write;
        let id = *r.order.id();
        self.check("Pay", &[(id, r.order_expected)], &[])?;
        self.orders.insert(id.get(), Order::Paid(r.order).into_row());
        Ok(())
    }
}
```

`self.order` loads a row and converts it with `Order::from_row`; `self.check` is the
conditional write of step 2.

The output also lists what each result commits, so `commit` need not name a result's fields.
Implement `CommitStore` once, over every entity, run mark, and event: `write_row` writes a
`RowWrite` (a put or a delete, with its `expected`), `write_mark` stores or deletes a run mark where the
row's mark is at the step `from` names, or absent where `from` is empty, and `record_event` keeps a raised event. Then each `commit_*` is one call, made
inside the call's transaction, which rolls back on an error:

| Rust | TypeScript | Go |
|---|---|---|
| `commit_writes(&mut store, write)` | `commitWrites(store, PayOutcome.writes(write))` | `CommitWrites(ctx, store, write)` |

The helper stops with `NotEnabled` at the first row or mark that is no longer what the result
names, and with `StoreFailed` (the store's error as its cause) when the store fails. In Rust
its `CommitFailed` converts into every `<UseCase>Error`, so `commit_writes(..)?` returns the
use case's own error; the store's `Error` must convert into
`Box<dyn Error + Send + Sync>`. The last step of a split use case returns the marks it ends (`ended_<row>_mark`), and
the helper deletes them.

In Go every contract method, `CommitWrites` and the `CommitStore` methods take a
`context.Context` first (then the caller, where there is one): hand it to the store's client.

In TypeScript:

- A result holds states (`kind: "Paid"`), the store rows (`status: "paid"`). Answer an
  API's writes and reads in one shape: pass the result's states through `Order.toRow`.
- The scalar `Date` hides the global `Date` where it is imported by name. Import it
  renamed (`import { Date as IsoDate }`) or import the module as a namespace.
- The functions, the dispatchers and the contracts' `prepare*` and `run*` members take one
  object after the caller (`by`): `d.runPay({ order, orderPaidAt })`. Destructure it in the
  service, renaming where that reads better (`async ({ order: id, orderPaidAt }) => ..`).

## The skeletons

`skeletons = "../src/svc"` in the table (experimental) saves writing the loads, checks and
stores of the section above. The domain code then holds `execute<UseCase>` for each use case, and
`rdra-ish codegen model --code` writes these files once, never over an existing one:

- a file per use case that leaves a value open: return the values its comment lists, or an
  error of your own to refuse the call. Take what only the caller knows as a parameter.
- `<entity>_store`, and `run_store` for split use cases: each method's comment says what it
  does. Write only where the row is still in the state `from`, and return `false` otherwise.
- `db`: the transaction type, `transaction`, and a test database with `reset`.

Leave out `service`, `new` and `module`: they default to the port in `db`. In Go put `probe` in
the same directory. `skeletons` is not the directory of `domain`, and does not go with `adapter`.
A service calls `execute<UseCase>` for a use case with no file. Do not begin a transaction or
load the rows again in a values function: it runs inside `execute<UseCase>`, with the rows and
the stores in its arguments. Send no mail and call no other service from it: the rows stay locked
meanwhile, and after a conflict it runs again.

Refuse a call by a rule the model does not have, such as whose row it is, on the loaded rows: in the
values function, or, for a use case with no file, in the check `execute<UseCase>` takes as its last
argument (Rust `execute_<use_case>_if`). Its error rolls back and comes to the caller.

For a `.many()` use case whose lines each update a row of their own, such as a product's stock,
return the lines in the order of the ids of those rows, the first line included. Two calls that
lock the same rows in opposite orders deadlock.

For a use case with `updates(..).each(..)`, such as a cancellation that releases every held line, call
`execute<UseCase>` with the id of the order: it finds, locks and stores the lines. Do not choose the lines in the
service, and do not call it once for each line.

For a use case with `updates(..).role(..)`, such as a transfer between two accounts, call `execute<UseCase>` with the id of the
transfer: it reads the ids of both accounts from it and locks them in one order. Do not load or lock the accounts before the call.

A values function that reads a row for each further line, such as its price, reads them in one statement:
`stores.menuItem.readMany` or `loadMany` in TypeScript where the store has it, else a query of your own. The generated
part of the call takes the same number of statements for any number of lines.

Search the generated code for `SQL cost:` before a load test. Each line names a statement that grows with the table or
runs once for each row. Report it to the user with the change of the model that avoids it, such as a key that links the
rows of the condition; do not edit the generated file.

The model's traces call no values function, so a wrong total or sign passes them. `value_tests = true` in the
table writes a test beside each function, once: change its rows to unequal numbers, make the call in its comment
code with what your function takes, and replace its last line with what the call must store. `check --code=run` runs the written ones, and names the functions with none. Run the service too
(`code-check.md`, "Run the service"). Compare amounts and times by value: the operators in Rust,
`a.Compare(b)` in Go, `Money.compare(a, b)` in TypeScript, where `<` compares the text.

### Generated stores

<!-- derived-from ../../../docs/cli-reference.md#generated-stores -->

With `stores`, `codegen --code` generates every store and a complete `db`, so only the values
functions are left. Without it, it writes a file for each store to fill in.

| `stores` | For | Set up |
|---|---|---|
| `"memory"` | A prototype, before there is a database | Nothing; the rows go when the process ends |
| `"postgres"`, `"sqlite"` | TypeScript, Go, synchronous Rust | The driver `db` imports, and `storeTables` (`STORE_TABLES`, `StoreTables`) in the migration |
| `"sqlx"` with `dialect` | Rust with `async = true` | `sqlx` 0.9 with `derive`, `runtime-tokio` and the feature of the database, and `STORE_SCHEMA` in the migration |
| `"sqlc"` with `dialect` | Go | `sqlc` 1.31 or 1.32, `pgx/v5` or `modernc.org/sqlite`, and `StoreTables` in the migration |
| `"reylo"` with `dialect` | TypeScript 7.1 on Node 24 | `reylo` 0.13, `pg` on PostgreSQL, a development database, and `storeTables` in the migration |

- The tables themselves come from `export --kind sql` with the same `--dialect`. Keep its foreign keys:
  the locks of a condition that counts rows go through them.
- On PostgreSQL the tests need a server. Set `test_database = "postgres:17"` in the table, and
  `check --code=run` starts one in Docker and removes it, or set `TEST_DATABASE_URL` to one you have.
- With `"sqlx"` the statements are files in `sql/queries`. Read them there, and do not edit them.
- With `sqlx_checked = true`, a build needs a database: name the feature `macros` of `sqlx` in place of
  `derive`, make a development database from the exported schema and `sql/store_schema.sql`, name it in
  `DATABASE_URL`, and bring it up to date before `check --code` when the model changes. Commit what
  `cargo sqlx prepare` writes to `.sqlx/` for the builds that have no database. Set the key only where the user
  wants it, such as for a database with migrations of its own.
- With `"sqlc"`, run `sqlc generate` in the directory of `skeletons` after each `codegen --code` that
  asks for it, commit `sqlcgen`, and do not edit it. Put a query of your own in another file of
  `sql/queries`.
- With `"reylo"` the statements are typed `.sql` files. Use Node 24 and install `reylo@0.13`: on an older Node
  `npm install reylo` picks 0.0.0, which is empty. Add `"contentMappers": [{ "package": "reylo" }]` to
  `tsconfig.json`, and run the service with `node --import reylo/register`. Make the development database
  from the exported schema and the files of `sql/schema`, name it in `DATABASE_URL` or as `direct_url` in
  `.reylo.yaml`, and bring it up to date before `check --code` when the model changes.
- A transaction runs at `READ COMMITTED` with row locks. A values function that decides on rows it
  reads itself, beyond the model's conditions, needs `SERIALIZABLE` in `db` for the whole service.
  The comments of `Db` and `execute<UseCase>` in the domain module say so, and those of the values type
  name the conditions that check each value.
- To move from memory to a database, change the key, delete `db.*`, and run `codegen --code`.

### Declared reads

With `"sqlx"`, `"sqlc"` or `"reylo"`, each `reads` line with a method (`.by`, `.where`, `.range`, `.order`,
`.page`, `.count`, `.sum`) is a function in `reads.rs`, `reads.go` or `reads.ts`. Call it for a list screen
instead of writing the SQL, and declare the read in the model where it is missing.

```rust
let mut query = ListOrdersOrderQuery { customer_id, status: OrderStatus::Paid, after: None, limit: 20 };
let page = list_orders_order(&db.0, &query).await?;
query.after = page.next;
```

- A read by an API whose `response` maps columns returns those alone; a read by a use case returns the
  rows of `domain`.
- It takes no lock. A use case that decides on a row reads it through its store.
- `check --code=run` calls every one on rows made for it and compares the answer with the model's. It does
  not check who calls it, with what values.

## An async Rust service
<!-- derived-from ../../../docs/cli-reference.md#an-async-rust-service -->

On an async database crate (sqlx, tokio-postgres), set `async = true` in `[code.rust]`. The
contracts, `ConformancePort` and `CommitStore` are then async, and the service implements them
with `async fn` on `&self`:

```rust
static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

impl PayUseCase for Service {
    async fn prepare_pay(&self, order: OrderId, paid_at: DateTime) -> Result<PayOutcome, PayError> {
        // load the row, then the dispatcher
    }
    async fn commit_pay(&self, write: PayOutcome) -> Result<(), PayError> {
        // begin, `commit_writes(&mut tx, write).await`, commit
    }
}

impl ConformancePort for Service {
    async fn seed(&self, rows: StoreSnapshot) { /* ... */ }
    async fn snapshot(&self) -> StoreSnapshot { /* ... */ }
    fn block_on<F: Future>(&self, call: F) -> F::Output {
        RT.get_or_init(|| tokio::runtime::Runtime::new().expect("a runtime")).block_on(call)
    }
}
```

Override `block_on` for a service on tokio: the default polls without a runtime. Share the
runtime and the pool across the per-trace `new`. Without the key the contracts are synchronous
`&mut self`; do not wrap an async service in a mutex behind them for production, since that
serialises every request.

## Ownership and sharing in Rust
<!-- derived-from ../../../docs/codegen.md#ownership-and-sharing-in-rust -->

Hold values and pass borrows. `Arc` is for what several tasks share, `Box<dyn ..>` for an
implementation chosen at run time.

| When | Write |
|---|---|
| Handlers share an async service | `Arc<Service>`, with no `Mutex`: the contracts take `&self` |
| The service holds a pool | the pool itself (`PgPool`), not an `Arc` of it |
| The generated stores of `"postgres"` or `"sqlite"` | one `Database` per worker, called inside `spawn_blocking` from an async handler |
| The generated stores of `"sqlx"` | one `Database`, cloned: it holds a pool |
| An async method takes a `std::sync::Mutex` | drop the guard before the next `.await`, or the contract's `Send` future does not compile |
| Production and tests use different services | a generic, `S: PayUseCase + Send + Sync + 'static` |
| The service is chosen at run time | `Box<dyn PayUseCase>`; with `async = true`, a trait of your own whose methods return `Pin<Box<dyn Future<Output = T> + Send + '_>>`, held as `Arc<dyn ..>` |
| You pass a row or a state | move it; read the columns or `clone()` first if the old state is needed later |
| The store fails | `StoreFailed::new("Pay", e)` with the store's own error, never its text |
| You branch on a store's error | `failed.cause.downcast_ref::<T>()`; do not compare `StoreFailed` with `==` |
| A transaction met a conflict | run the whole `execute_<use_case>` call again; keep outside effects out of the values function, which runs again too |
| An enum of your own holds large rows | no `Box` below about 1 KB |

## The JSON contract

<!-- derived-from ../../../docs/cli-reference.md#the-json-contract -->

`codegen --format json` prints the contract as one object for a tool that generates another
language or checks code against the model. It is experimental. `--lang` does not change it.
`format` is `rdra-ish codegen json 1`. Refuse another value, and ignore a key you do not know.
`model_hash` is the whole model's fingerprint, 16 hexadecimal digits, the same value as
`model=<hash>` in a generated file's fingerprint line.

A scope flag slices the contract. Each flag is repeatable, they combine as a union, and an
unknown id is an error. They apply only with `--format json`.

| Flag | Selects |
|---|---|
| `--buc <BucId>` | The use cases reachable from the BUC |
| `--usecase <UcId>` | That use case, without following event triggers |
| `--entity <EntityId>` | The entity and the use cases that read or write it, through an invoked API too, without following event triggers |
| `--event <EventId>` | The use cases that raise the event, the use cases it triggers (every use case of a triggered BUC too), then the same for the events those raise |

A slice is sound against the whole model. `codegen` checks and builds the whole model before
it slices, so a state variant keeps the fields and nullability it has in the full contract,
and `check` and `model_hash` still describe the whole model. The slice keeps the selected
functions, the events they raise or read, the entities their contracts need, the DTOs of the
APIs they invoke, and the types those reference. It keeps the obligations about its entities
and run marks and, when it holds a function, the global ones. `scope` lists the requested ids
as `bucs`, `usecases`, `entities`, and `events`, and is `null` on a whole-model contract.

## Join the outputs on one model

Four commands describe one part of the model from four sides: `verify` judges it, `states`
shows what each screen offers, `codegen` gives the contracts, and `diagram` draws it. Run
them from one directory on the same input paths, and join them on the model hash and the
ids:

```sh
rdra-ish verify model --format json > verify.json
rdra-ish states model --screens --format json > screens.json
rdra-ish codegen model --format json --event EvPaymentAuthorized > contract.json
rdra-ish diagram model --kind sequence --event EvPaymentAuthorized -o payment-chain
jq -r .result verify.json
jq -r .model.hash verify.json
jq -r .model.hash screens.json
jq -r .model_hash contract.json
```

1. Build only on `verify`'s `result` of `ok`. On `counterexample`, read each entry of
   `violations` and fix the model first. `not_decided` exits 0 and is still open.
2. Compare `model.hash` in `verify.json` and `screens.json` with `model_hash` in
   `contract.json`. Equal values mean all three artifacts describe the same model `verify`
   judged. A generated file joins the same way through its `model=<hash>` line.
3. Pass the same event ids to `codegen --event` and `diagram --event`. Both follow the same
   chain, so the sequence diagram draws the use cases the slice holds, and its header reads
   `scope=event:EvPaymentAuthorized`.
4. Join `screens.json` to the contract by use case id: an action's `usecase_id` is a
   `usecases[].id` of the contract. A `state_mismatch` blocker is a call the contract refuses
   with `NotEnabled`, and a `condition_failed` blocker one it refuses with `Rejected`, or with a
   `NotEnabled` that names the condition where the state of a row breaks it.

The `.mmd` file carries no model hash. Make it in the same step as `verify.json`, so it
reads the model the hash names. `jq` is a JSON tool outside rdra-ish.
