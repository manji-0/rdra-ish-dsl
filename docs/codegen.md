# Code Generation

<!-- constrained-by ./cli-reference.md#codegen -->
<!-- constrained-by ./cli-reference.md#check---code -->

This guide is for developers who build a service from a model. It says what
`rdra-ish codegen` writes, what `check --code` checks against it, and what a passing check
does and does not show. [From Generated Code to a Production Service](./extending-generated-code.md)
says where the code you add goes. Every flag and every finding name is in
[cli-reference.md](./cli-reference.md#codegen); this page links there and does not repeat
the tables.

Most of the output is experimental. [compatibility.md](./compatibility.md#the-typescript-types-of-codegen)
covers one part: the types it prints for a model `check` passes, in TypeScript, Rust and Go. The
functions, the contracts, the harness, the model adapter, the JSON contract and the Verus
crate may change in any release.

## The commands

| Command | What it does | Reference |
|---|---|---|
| `codegen <INPUTS> --lang ts\|rust\|go` | Prints one file of domain code: types, transition functions, dispatchers, contracts. `-o` writes it to a file. | [`codegen`](./cli-reference.md#codegen) |
| `codegen ... --conformance <FILE>` | Also prints the conformance port and harness into the code, and writes the traces to `FILE`. `--conformance-states` caps the BFS of each use case's part of the model. | [`codegen`](./cli-reference.md#codegen) |
| `codegen ... --adapter` | With `--conformance`: prints the model adapter in place of the domain code. | [The model adapter](./cli-reference.md#the-model-adapter) |
| `codegen ... --lang rust --verus <DIR>` | Also writes a Verus crate to `DIR`. | [`codegen`](./cli-reference.md#codegen) |
| `codegen <INPUTS> --format json` | Prints the contract the code is generated from, as data. | [The JSON contract](./cli-reference.md#the-json-contract) |
| `codegen <INPUTS> --init <LANG>` | Writes a `[code.<lang>]` table to `rdra.toml` to start from, and prints what to run next. | [The code tables](./cli-reference.md#the-code-tables) |
| `codegen <INPUTS> --code` | Writes every file the `[code.<lang>]` tables of `rdra.toml` name: domain code (or adapter), traces, probe. `--probe` writes only the probes. | [The code tables](./cli-reference.md#the-code-tables) |
| `codegen ... --check <FILE>` | Generates again and compares the text with `FILE`, ignoring the fingerprint line, which names the cause of a difference. | [`codegen`](./cli-reference.md#codegen) |
| `check <INPUTS> --code[=fresh\|build\|run]` | Checks the service code the `[code]` tables name: the files are fresh, the probe compiles, the conformance test passes. `--deny-incomplete`, `--mutants` and `--mutant-seed` go with `run`. | [`check --code`](./cli-reference.md#check---code) |

`codegen` runs `check` first. On a model `check` rejects it exits 1, unless
`--allow-failing` is given. Then the state types narrow no column, no function is printed,
and each error becomes an obligation `NotMet_<error>`.

## What is generated

### Files

`codegen` writes one compilation unit per language: a TypeScript module, a Rust module file,
or a Go file in its own package (`--package`, default `domain`). The code opens with a header:
the bounds `check` passed at, the obligations, the use cases that got no function and why,
and the candidate rules. Line 2 is the fingerprint
(`// rdra-ish codegen fingerprint: model=<hash> code=<hash>`).

With `--code`, the `[code.<lang>]` table decides the paths, relative to `rdra.toml`:

| Key | File |
|---|---|
| `domain` (or `adapter`) | The domain code (or the model adapter). |
| `traces` | The conformance traces, a text file. With it, `domain` also holds the port and the harness. |
| `harness` | The port of the store, the harness and the tests of the service layer, taken out of `domain` into a file of their own. See [The harness in its own file](#the-harness-in-its-own-file). |
| `probe` | One line per use case that states `service` implements its contract, and the conformance test. Rust: a file under the crate's `tests/`. TypeScript: a `.ts` file, plus `tsconfig.rdra.json` in `root`. Go: a `_test.go` in the service's package. |

For example, this table:

```toml
[code.rust]
domain = "../svc/src/domain.rs"
traces = "../svc/tests/traces.txt"
probe = "../svc/tests/rdra_contract.rs"
service = "svc::Service"
module = "svc::domain"
new = "svc::Service::default()"
```

makes `codegen model --code` write three files:

```
wrote svc/src/domain.rs
wrote svc/tests/traces.txt: 4 patterns run and 4 refused in 9 traces, 12 calls, 6 refused calls, 5 interleaved commits
...
wrote svc/tests/rdra_contract.rs
```

The generated files are never edited by hand. Code that finishes the output goes in other
files.

The examples below come from this model:

```rdra
entity Order "Order" {
  id: Int @pk
  status: Enum(pending, paid, cancelled) @default(pending)
  paid_at: DateTime @null
}

usecase Place "Place an order"
usecase Pay "Pay for an order"
usecase Cancel "Cancel an order"
creates(Place, Order)
transitions(Pay, Order.status, pending -> paid)
sets(Pay, Order.paid_at == present)
transitions(Cancel, Order.status, (pending, paid) -> cancelled)
invariant(Order).when(status == paid).then(paid_at == present)
forbidden(Order, status == pending, paid_at == present)
```

For it, `--lang ts` prints 713 lines, `--lang rust` 1,483 and `--lang go` 1,151. With
`--conformance`, the Rust file has 1,852 lines and the traces 56.

### Types

- **Scalars.** `Money`, `Decimal`, `Date` and `DateTime` are opaque. They are made only by
  parsing text of the right shape; other text is `InvalidValue`. A `DateTime` has at most nine digits of
  a second. A project may replace them.
  [How they are compared](#comparing-amounts-and-times) differs by language.
- **Ids.** Each entity with a one-column primary key gets an id type (`OrderId`). A key
  column takes its parent's id type. A primary key over several columns gets an id type of
  them: `@pk(student_id, course_id)` on `Enrollment` gives `EnrollmentId`, a struct with
  `student_id: StudentId` and `course_id: CourseId` (`EnrollmentKey` when the model declares
  `EnrollmentId` itself). Contracts, events, run marks and `StoredId` name the row by it. In
  Rust and Go it is a map key as it is; in TypeScript, `EnrollmentId.key(id)` is its text for
  one, and takes a row too.
- **Value sets.** Each variation and inline `Enum` (`OrderStatus`).
- **Records.** Each entity without states, and each DTO.
- **Marked columns.** `Sensitive<T>` ([Personal data and secrets](#personal-data-and-secrets)).
- **Null.** A `@null` column is `T | null` (TypeScript), `Option<T>` (Rust) or `*T` (Go).

### State types

An entity whose tag column is an inline `Enum` that `transitions` drive gets one type per
value of the tag. A state type holds no tag column. It narrows a nullable column only where a
rule says so: here `paid_at` is `null` in `pending` and present in `paid`, by the two rules.

```ts
/** Order in the state `paid` of status. */
export type OrderPaid = Readonly<{
  kind: "Paid";
  /** Primary key. */
  id: OrderId;
  /** Present in this state by a rule (order.rdra:14:1). */
  paid_at: DateTime;
}>;
```

Rust has an enum of structs with private fields (`pub enum Order { Pending(OrderPending),
Paid(OrderPaid), Cancelled(OrderCancelled) }`). Go has one interface per state, implemented
by one unexported struct, and a visitor per entity:

```go
type OrderPaid interface {
	Order
	// Id returns id.
	Id() OrderId
	// PaidAt returns paid_at.
	PaidAt() DateTime
	isOrderPaid()
}
```

Each state type also has `<Entity>Row`, every column as stored. `fromRow` / `from_row` /
`OrderFromRow` turns a row into a state, or returns `InvalidRow` naming the column the state
rules out; `toRow` turns a state back into a row. Only a transition function and `from_row`
make a state.

### Personal data and secrets

A column marked [`@personal` or `@secret`](./language-reference.md#personal-data-and-secrets)
has the type `Sensitive<T>` (`Sensitive[T]` in Go) wherever the service computes with it: state
types, records, and the inputs and results of the use cases. A nullable one is `Sensitive<T> |
null`, `Option<Sensitive<T>>` or `*Sensitive[T]`, so whether it holds a value still shows. The
wrapper prints as `[REDACTED]`, and `expose` reads the value:

| | TypeScript | Rust | Go |
|---|---|---|---|
| Wrap | `Sensitive.of(v)` | `Sensitive::new(v)` | `SensitiveOf(v)` |
| Read | `s.expose()` | `s.expose()`, `s.into_exposed()` | `s.Expose()` |
| `[REDACTED]` in | template strings, `console.log`, `util.inspect`, `JSON.stringify` | `Debug`; there is no `Display` | every verb of `fmt`, `log/slog`, `encoding/json` |

A store and the wire need the value, so `<Entity>Row` holds it bare. An entity without states
that has a marked column gets a row type too, and `fromRow` / `toRow` (`from_row` / `into_row`,
`MemoFromRow` / `MemoToRow`), which cannot fail. Store the row, never the record or the state:
their JSON holds `[REDACTED]` in TypeScript and Go. In Rust with `serde`, both go over the wire
as their row, with the values. A DTO of `domain` holds its values bare, since it is what an API sends; one of the
[`dto` file](#the-dtos-of-an-api) wraps them until it is written.

In Rust and Go a row and a DTO still print `[REDACTED]` for their marked columns. Some
things the wrapper does not hide:

- In TypeScript a row and a DTO are plain objects, so `console.log(row)` prints the values.
- `JSON.stringify(row)`, and serializing a row in Rust or Go, gives the values: that is what it
  is for.
- Go's `log/slog` writes a row inside a slice, a map or a struct with `encoding/json`, so its JSON
  handler logs the values. So it does with what `Wire()` of a DTO gives. Log the row or the DTO itself.
- Go calls no method of a value in an unexported field, so `fmt` prints the value of a
  `Sensitive` kept in an unexported field of a struct of your own. The generated types print it
  redacted.
- Two wrappers in TypeScript compare by identity (`===`), and Node's `isDeepStrictEqual` calls
  any two of them equal. Compare what `expose()` returns.
- In Rust and Go the `InvalidValue` of a parser holds the text it refused: a mistyped
  `birth_date` is in the error of `Date`'s parser.
- An error of the database can hold the row it refused, as the `detail` of PostgreSQL does
  (`Key (email)=(..) already exists.`). In a model with a mark, a `StoreFailed` keeps it out of what is
  printed: the TypeScript stores of `stores = "postgres"` and `"reylo"` write `[REDACTED]` over `detail` and
  `where`; `Debug` in Rust, and `%#v` and `encoding/json` in Go, give the text of the error alone, and
  `source()` in Rust returns nothing (the text of a `postgres::Error` is `db error` alone). The `cause` field in Rust and Go still holds the whole error, so match
  on its code and do not log it. Stores you write in TypeScript have to redact their own errors.

A primary key and a state are never marked (`check` refuses it), so the other errors,
the events and the run marks hold no marked value. The conformance traces and the property tests
spell the values they make up. The Verus crate keeps plain types. A model with no mark gets no `Sensitive`.

### The DTOs of an API

<!-- derived-from ./design/api-dto-codecs.md -->

`[code.<lang>] dto` in `rdra.toml` names a file for the DTOs of the model's APIs, which
`codegen --code` writes and `check --code` keeps fresh. `check --code=build` builds it, also in a
table with no `probe`. It is experimental. A DTO read from JSON has passed
what the model says of each field: `String(1..50)`, `@range(1..100)`, `@format(email)` and `Decimal(p, s)`, the calendar
of a date, the values of an `Enum`, and the
[value condition](./language-reference.md#value-conditions) of the column that `maps_field` ties it to. Once every field is right, the value has to meet each `@check` on a field too:
`last_on: Date @check(last_on >= first_on)` refuses `last_on` with `must hold: last_on >= first_on`. A field the DTO lacks is refused, and so is text with a NUL character, which PostgreSQL cannot hold. A field that `maps_field` ties to a key has the id type of
the key, and a `@personal` or `@secret` field is `Sensitive`. No error holds the value of a marked field, and a
name that is no field is cut after 100 characters. A reader names the first ten such fields.

`lines: List(OrderLineRequest, 1..50)` reads into a list of the inner DTO, each item with the same checks. An error names the
item by its place: `lines[2].qty` in Rust and Go, the path `["lines", 2, "qty"]` in TypeScript. TypeScript and Go name the
faults of the first ten wrong items, Rust the first fault. The reader looks at the size after the whole
body is in memory, so limit the size of a body in the framework too.

A path parameter is text, unless `maps_field(ViewOrderApi.order_id, Order.id)` maps it to a column: it is an `OrderId`
then, and `/orders/abc` is refused where the parameters are read. An integer has one spelling in a path, so `007`, `7.0` and `+7` are
refused.

| | TypeScript | Rust | Go |
|---|---|---|---|
| Read | `CreateOrderRequest.parseJson(text)`, `CreateOrderRequest.parse(json)` | `serde_json::from_str::<CreateOrderRequest>(text)` | `json.Unmarshal(data, &request)` |
| Write | `CreateOrderRequest.encode(value)` | `serde_json::to_string(&value)` | `json.Marshal(value.Wire())` |
| An operation | `CreateOrderContract` | `create_order::{METHOD, PATH, Request, ..}` | `CreateOrderContract` |
| Path parameters | `CreateOrderPathParams.parse(params)` | `create_order::PathParams` | `ReadCreateOrderPathParams(r.PathValue)`, with an error |
| The routes | `apiRoutes(handlers)` | `api_routes(ApiHandlers { .. })` | `ApiRoutes(handlers)` |
| The answer to an error | `apiRefusal(result.error)` | `ApiFailure::from(error).refusal()` | `ApiRefusalOf(err)` |
| One of several bodies | `CreateOrderContract.response.parse(json)` | the enum `create_order::Response` | `ParseCreateOrderResponseBody(data)` |
| Needs | `allowImportingTsExtensions` in the tsconfig | `serde` with `derive` | Go 1.27, for `encoding/json/v2` |

A body that is none of several DTOs is refused with what is wrong with it as the closest one:
`not one of AcceptedResponse, OrderResponse; closest to OrderResponse`, and then the faults of `status`. The closest is the
DTO of which the body lacks the fewest fields and has the fewest others.

Make the routes of the service with the function in the table. It takes `ApiHandlers`, which has a handler for each
API that has a `method` and a `path`, so a service that leaves one out does not compile, nor does one that
serves an API the model dropped. A handler is what your framework takes: `apiRoutes` and `api_routes` are generic over it,
and in Go it is a method of `net/http`. They return each API with its handler, `/orders/open` before
`/orders/{id}`, for a router that takes the first match. Paths write a parameter as `{id}`, as axum 0.8 and
`net/http` do:

```ts
// Hono writes a parameter as :id.
for (const { api, handler } of apiRoutes<Handler>({ CreateOrder: createOrder, CancelOrder: cancelOrder })) {
  app.on(api.method, api.path.replace(/\{([^}]+)\}/g, ":$1"), handler);
}
```

```rust
// axum: H is a MethodRouter.
let handlers = ApiHandlers { create_order: post(create_order), cancel_order: delete(cancel_order) };
let app = api_routes(handlers).into_iter().fold(Router::new(), |app, r| app.route(r.path, r.handler));
```

```go
for _, route := range api.ApiRoutes(server) {
	mux.HandleFunc(route.Api.Method+" "+route.Api.Path, route.Handler)
}
```

`check --code` warns `CodeRoutesUnchecked` when no file of the service calls it.

The file also has the answer to the error of any use case: an `ApiRefusal` of a `status`, a `code` and a
`detail`, which you put in the body your API sends.

| Case | `status` | `code` | `detail` |
|---|---|---|---|
| `NotFound` | 404 | `NotFound` | `no Order has this id` |
| `NotEnabled` | 409 | `NotEnabled` | the labels of its `conditions`, or `not possible in the current state` |
| `Rejected` | 422 | the id of the condition | the label of the condition |
| `InvalidArgument` | 400 | `InvalidArgument` | `the arguments do not fit together` |
| `StoreFailed` | 500 | `StoreFailed` | empty |

The `detail` is of the model or fixed: it never holds the id of a row, or what the store said, which can be a marked value.
So log a `StoreFailed` yourself. For another answer, look at the error first. In Rust `ApiFailure` holds the error of any
use case, so one conversion lets every handler use `?`:

```rust
impl<E: Into<ApiFailure>> From<E> for Refused {
    fn from(e: E) -> Self {
        let failure = e.into();
        if let ApiFailure::StoreFailed(e) = &failure {
            if is_email_taken(e) {
                return Refused::new(409, "EmailTaken", "this email has an account".into());
            }
            log(e);
        }
        let ApiRefusal { status, code, detail } = failure.refusal();
        Refused::new(status, code, detail)
    }
}
```

`Refused`, `is_email_taken` and `log` are the service's. Keep this conversion in the crate of the `dto` file if
`Refused` converts from other errors too, such as `DtoError`: in another crate, a binary beside the library included, Rust refuses
the two together (`E0119`). There write one `From` for each use case error.

These answers are for the errors of use cases alone. Answer a request that could not be read, a `DtoError` or an error of
the JSON, with a 400 of your own. Rust and TypeScript do not compile otherwise, but Go's `ApiRefusalOf` takes any `error`,
and answers one it does not know with 500.

The file has none of this when no API of the model has both a `method` and a `path`, or no use case changes a row.

In TypeScript each DTO is a [Standard Schema](https://standardschema.dev), so a framework that takes one
(Hono, tRPC) takes the DTO itself. `encode` and its Rust and Go counterparts check nothing. Prefer `parseJson`: it
refuses a field given twice, of which `JSON.parse` keeps the last.

In Go write `value.Wire()`, never the DTO itself: its marked fields marshal as `"[REDACTED]"`, so that a log of
a list of DTOs shows no value.

`validate = ["CreateOrderRequest"]` beside `dto` adds a validator of the service's own to the reader of each
DTO it names. `codegen --code` writes `create_order_request_validator.ts` (`.rs`, `.go`) beside the `dto` file once, and
the reader calls it after the checks of the model
([Validate a request](./extending-generated-code.md#validate-a-request)).

`http_test` beside `dto` and `skeletons` has `check --code=run` send the model's calls through the handlers of
the service, and compare the status and the rows with the model ([The HTTP check](./cli-reference.md#the-http-check)).

### Transition functions, dispatchers and contracts

Each use case gets one function per combination of its rows' source states. A call from
another state does not compile. The function takes the rows it reads, then one input per
value the model leaves open. It returns the rows it writes and, per row, the source the row
must still have at commit:

```rust
pub fn pay(order: OrderPending, order_paid_at: DateTime) -> ::core::result::Result<PayResult, PayError> {
    ::core::result::Result::Ok(PayResult {
        order: OrderPaid {
            id: order.id,
            paid_at: order_paid_at,
        },
        order_expected: ExpectedSource::In { column: "status", value: "pending" },
    })
}
```

A row the use case only takes the id of, such as the parent of the row it creates, is taken in any
state: a function per state of it would differ in that type alone.

`Cancel` gets `cancel_from_pending` and `cancel_from_paid`. A dispatcher (`run_cancel`) takes
an `Order` in any state, calls the function of its state, or returns `NotEnabled`. A condition that
the state of one row breaks, such as `holds(ShopOpen, Shop.status == open)` for a closed shop, is
named in `conditions` of that `NotEnabled`: its id, label and site, as `Rejected` has them. The list
is empty where the use case has no such condition, and in the `NotEnabled` of a commit. Each
record and state type gets a rule check (`rule_violations`), which names the entity-local
rules a row breaks. Each result lists what its commit writes, and `commit_writes` writes that list
through a `CommitStore` the service implements.

An addition, `sets(UC, E.col == E.col + k)`, writes the row's value plus `k` and returns
`Rejected` when the sum would pass the column's ceiling (condition `Ceiling_<E>_<col>`). A
subtraction returns `Rejected` below 0 (`Floor_<E>_<col>`). An addition of a column,
`sets(UC, E.col == E.col - F.n)`, does the same with the value of `F.n`: the one the row holds, or
the one the caller gives the row it creates. So does `sets(UC, E.col == A.x - B.y)`, one column plus
or minus another. The ceiling is a constant of the
module, one per column. By default it is the top of the Int range `check` ran at, Int `0..5`:

```rust
/// The largest value Visit.count takes: a use case that would pass it is Rejected (condition Ceiling_Visit_count).
/// It is the top of the Int range the model was checked at (0..5), a bound of the check, not a business limit: set the project's own in rdra.toml, [code.ceilings] "Visit.count" = N.
pub const CEILING_VISIT_COUNT: i64 = 5;
```

TypeScript names it `CEILING_VISIT_COUNT` too, and Go `CeilingVisitCount`. A number the
caller passes for an `Int`, `Money` or `Decimal` column that the model compares (`chooses(UC,
E.col)` or `sets(UC, E.col == present)`) is `Rejected` below 0 or past the same ceiling. The top of the
checked range is a bound of the check, not a business limit. A project sets its own in
[`[code.ceilings]`](./cli-reference.md#ceilings) of `rdra.toml`, which every `codegen` reads, so
generating again keeps the value and `codegen --check` passes:

```toml
[code.ceilings]
default = 1000000         # every column with a ceiling
"Visit.count" = 99        # one column
```

The comment then says the value comes from `rdra.toml` and that the values past the checked
top are past what the check reached. A value below the checked top is refused: the code
would refuse values the model runs. On a raised column the conformance traces do not try
the calls the model refuses past its checked top, which the code runs; the coverage counts
them on a line of its own ("calls past a raised ceiling").

A column with a [`@range`, a length or a `@format`](./language-reference.md#value-conditions) has no ceiling:
the condition says which values it takes. Every write to it is held to the condition, and returns
`Rejected` outside (`Range_<E>_<col>`, `Length_<E>_<col>`, `Format_<E>_<col>`): a value the caller gives, an id among
them, a sum on the row's value, and a copy. The error names the condition and never the value. With
`quantity: Int @range(1..100)`, TypeScript has:

```ts
if (!(1 <= orderLineQuantity && orderLineQuantity <= 100)) {
  return { ok: false, error: { kind: "Rejected", condition: "Range_OrderLine_quantity", label: "OrderLine.quantity is from 1 to 100", site: null } };
}
```

A key of `[code.ceilings]` that names a column with a `@range` lowers the top of the range; it
cannot raise it, and `default` does not touch such a column. A foreign key is not checked, since it
holds an id its parent was given. A use case that writes a column whose range holds no number that
`check` explores gets no function: `check` explores the numbers of a range up to 2147483647. A row that a store read
is not checked either: a row written before the condition was added still loads. A write that would
leave its column outside is refused then too, so a sum on such a row holds both ends of the range
(`cart.qty + 2` in `1..100` is `-1 <= cart.qty && cart.qty <= 98`).

A condition that compares `given(Listing.price)` compares the parameter: a call that breaks it returns
`Rejected` with the name of the condition
([The value a caller gives](language-reference.md#the-value-a-caller-gives-given)).

A use case that lists the values the caller picks from (`chooses(RejectOrder, Order.reason, sold_out)`
and `chooses(RejectOrder, Order.reason, too_busy)`) returns `Rejected` for any other value of the type
(`Choice_<E>_<col>`). Where it lists one value, the function writes it and takes no input.

The traces and the property test give each input values that meet its conditions, one value past
each end, and text without the format, which the function must refuse. On a column whose range goes below 0 or past the checked
top, the calls the model refuses there and the code runs count as "calls past a raised ceiling".

The errors are values: no transition function or dispatcher throws or panics, and only
TypeScript's `assertNever` throws, on a value outside its type.
Every `<UseCase>Error` has `NotEnabled`, `NotFound` and `StoreFailed`, and `Rejected` and
`InvalidArgument` where the use case can give them.

Each use case that writes also gets a contract, which the service implements: `prepare*` loads the rows
by id and runs the function, writing nothing; `commit*` stores the result in one transaction.
It is a Rust trait, a Go interface, or a TypeScript type whose members return `Promise`s:

```ts
export type PayUseCase = {
  /** Runs Pay (the action Pay). */
  readonly preparePay: (args: Readonly<{ order: OrderId; orderPaidAt: DateTime }>) => Promise<Result<PayOutcome, PayError>>;
  readonly commitPay: (write: PayOutcome) => Promise<Result<void, PayError>>;
};
```

In TypeScript the functions, the dispatchers and the contracts' `prepare*` and `run*` members
take their arguments as one object, after the caller where there is one. A call names each, so
two of one type (`title: string`, `technicalField: string`) cannot trade places unseen:
`d.runPay({ order, orderPaidAt: now })`. An action with no argument takes no object.

In Go every method that reaches the store takes a `context.Context` first, before the caller:
`Prepare*`, `Commit*` and `Run*` of the contracts, the methods of `CommitStore`, `CommitWrites`,
and `Seed` and `Snapshot` of the conformance port. Pass the request's context to the store's
client. The functions and dispatchers read no store and take none.

The contract's doc comment holds the model's intent, so whoever writes the service reads it
there: the use case's `description`, its actors or the event or timer that starts it, its BUCs,
steps, screens and APIs, and the requirements its BUCs serve, each with its id and label.

Until a method exists, the service can take the unimplemented port, a stand-in whose methods
fail as "not implemented" (Go and TypeScript return an error, Rust panics); `check --code=run`
counts the calls that reach it ([The unimplemented port](./cli-reference.md#the-unimplemented-port)).

A use case that actors perform takes a caller first, made from the capabilities of those
actors. Split use cases get one function per step, linked by run marks. Events carry the id
of each row they mark. Choices, links, copies and `@derived` columns are in
[`codegen`](./cli-reference.md#codegen).

Some use cases get no function. The header lists each under `Use cases with no function`,
one `- <UseCase>: <reason>` line with the exact reason, and the contract gives it an entry
point (`run_<action>`) that the service writes whole. A use case gets no function when one of
its actions has:

- **The clock or a proposition.** It guards on or drives a comparison proposition, compares
  `now` with a `Date` and with a `DateTime`, or compares a date with a number. A condition
  that compares `now` with columns of one of the two types is printed
  ([The current time](#the-current-time)).
- **Events.** It raises or handles a counted event (`triggers(..).counted(k)`); two events
  order one step; an event guard has another form than an equality on a row the step takes;
  it raises an event without marking its row; or it raises an event or keeps a run mark on
  an entity with no primary key, on one whose key over several columns holds an `Enum`,
  `Bool` or `Int` column the system tracks, or on a created row whose id the call does not
  give.
- **Keys and links.** A foreign key over several columns, to a parent whose primary key is;
  a key between rows an earlier step wrote
  (their marks carry ids, not keys); a link guard on a column that is not a key, on a created
  row, or with no `links` line.
- **Writes.** A choice among some, not all, values of a number or a `Bool` column, or among null and
  some values of an enum, as guarded `sets` lines make; a passed value of something that is not a column; an assignment or a literal the types
  cannot hold; a transition on a column that is not an enum; a created row with no start
  state; a second lifecycle column on a created row, or one that is nullable; a copy
  between columns of different types, or from a column that
  may be null into one that may not.
- **Conditions.** A condition on what a later step of the use case writes, or on a second
  lifecycle column or a created row's own key after the use case; a comparison of columns
  of two types, such as an `Int` with a `Money`; a condition atom or a guard of a form the
  generator does not print.
- **Size.** More than 16 functions, one per combination of the source states that make a
  difference to it and that its conditions allow, or more than 16 choices among its arms.
- **No reachable source.** The verified model never runs it from any combination of source
  states.

The rest name a part of the model the generated types do not hold (an entity with no
generated type, a column with no field, a variable that is not a column); the header names
which.

### Derived columns

A function computes each `@derived` column of the row it writes, from the values it writes to the
columns the expression reads. The result is the one PostgreSQL computes:

- An amount is rounded half away from zero to the scale of its column. An amount the caller gives is
  rounded to the scale of its own column before the function calculates with it, since that is what the
  store writes.
- A date moved by a length of time is moved as a `sets` moves one. A `DateTime` keeps its offset and seconds,
  where PostgreSQL returns the same instant in its session's time zone.
- A null operand gives null, unless the other side of an `and` or an `or` decides it.
- A number the column does not hold gives `InvalidArgument`: more digits than `Money(10, 2)` has, or an
  `Int` past 64 bits (in TypeScript past `Number.MAX_SAFE_INTEGER`). A calculation with a number of more than 38
  digits gives it too.

The tables of `export --kind sql` for SQLite compute the same, but for an amount of a column without a
scale: SQLite rounds that one to 8 digits after the point.

A column the function cannot compute does not stop it. The column is an input, and the function's doc
says why: the expression reads `now`, compares a key with a number, a `Date` with a `DateTime`, or a
`DateTime(local)` with a `DateTime`, or is a comparison that a `drives(..)` sets. The same goes for a column without `@null` whose expression can be null.

### Comparing amounts and times

A condition may compare a column with another column of its type (`Job.attempts <
Job.max_attempts`), and a value the caller gives with a column or a number (`Transfer.amount <=
Account.balance`). The functions compare `Money`, `Decimal` and `DateTime` by value. `check` and
`verify` try whole numbers only. An amount with a fraction runs through the same comparisons,
but no check has tried a value between two neighbouring numbers of the model, such as 0.5
under a rule on 0 and on 1.

A `Money`, a `Decimal` and a `DateTime` hold text, and the order of the texts is not the order
of the values: `"9"` comes after `"10"`, and `09:00:00+09:00` is before `01:00:00Z`. Compare
them by value:

| Language | By value | By text |
|---|---|---|
| Rust | `<`, `==`, `sort`, `max`, and a map key | `a.as_str() == b.as_str()` |
| Go | `a.Compare(b) < 0`, `a.Compare(b) == 0`, `slices.SortFunc(prices, domain.Money.Compare)` | `<`, `==`, and a map key |
| TypeScript | `Money.compare(a, b) < 0`, `prices.sort(Money.compare)` | `<`, `===`, and a `Map` key |

`1.0` equals `1.00`, `-0` equals `0`, and two `DateTime`s are equal when they are one instant.
The text stays as it was given, whatever it equals. A `Date` is compared with the operators in
every language. The types do no arithmetic: convert the text to a decimal type of your own.

### The current time

A function reads no clock. When a condition of the use case compares a `Date` or `DateTime`
column with `now`, or a `sets` writes one from it (`sets(Read, Mail.read_at == now)`), the function and its contract take the current time as an input, `now`
(`current_time` where the model has another input of that name), in the column's type:

```ts
export function use({ coupon, now }: Readonly<{ coupon: CouponActive; now: DateTime }>): Result<UseResult, UseError> {
  if (!($compareDateTimes(coupon.expires_at, now) > 0)) {
```

Pass one reading of the clock per call. Two `DateTime`s compare as instants, whatever their
offsets and the digits of their fractions, and two `Date`s as calendar days: the service
chooses the time zone of today. A null column meets no comparison with `now` but `!=`.

A function works out a date that a `sets` line moves by a length of time, on the calendar and with no
library:

```ts
export function open({ ticketId, ticketPriority, now }: Readonly<{ .. }>): Result<OpenResult, OpenError> {
  const writtenTicketDueAt = (ticketPriority === "urgent") ? $moved(DateTime, now, 240) : $moved(DateTime, now, 480);
```

A `DateTime` keeps the offset and the seconds of the one it starts from. A date outside the years 1 to
9999 gives `InvalidArgument`. A row the use case creates gets the same `now` in a `@default(now())` column
that a rule reads; in one that no rule reads, the caller passes the value.

The model's clock counts marks, and a mark names no date. So a number the model writes to a
`Date` or `DateTime` column (`sets(Issue, Coupon.expires_at == 3)`) is an input of the function,
and the service passes the date, such as 30 days from now.

In the traces, mark 0 is `2026-01-01`, and a call passes the time the model's clock is at. Each tick is
one day, or the length that one mark stands for in a model that writes lengths of time
([Dates and lengths of time](./language-reference.md#dates-and-lengths-of-time)). Where the marks keep only the
order of the lengths, no calendar fits every move: 14 days after 14 days is not 30 days. The traces leave
those moves out, the coverage names their use cases (`left out (moves to a date ..)`), and the test of
`--pbt` runs them. The harness compares these columns by their text, so `snapshot` must return
a `DateTime` as the traces write it: in UTC, with seconds and `Z` (`2026-01-04T00:00:00Z`).

### Obligations

What `check` and `verify` assume of the data, and no type enforces, is listed in the header
as named obligations, each with its site: `OneTransaction`, `Ref_<Entity>_<columns>`,
`Unique_*`, `OnDelete_*`, `RunMarks_<UseCase>`, `Fair_<Property>` (what a liveness property
assumes the service keeps running), `Timer_<Timer>` (a scheduler the service has), and the others
[`codegen`](./cli-reference.md#codegen) lists. For the model above the only one is
`OneTransaction`: each function runs in one transaction, and writes a row only where it still
is what `<row>_expected` names (`UPDATE .. WHERE id = ? AND status = ?`).

### The conformance port, harness and traces

With `--conformance` (or `traces` in the table), the code also holds `ConformancePort`, which
is every contract plus `seed` (empty the store, store a state) and `snapshot` (return every
row, run mark and read raise). It also holds the harness, `conform` / `Conform`.

#### The harness in its own file

`harness = "<file>"` in the table moves that code out of `domain`: the conformance port and its
harness, the port that answers "not implemented" (`UnimplementedPort`), and, with `skeletons`,
`servicePort` and `checkStores`. The domain file then holds what the service runs, and the
harness file what only its tests run.

- **TypeScript**: `domain` no longer exports these names. Import them from the harness file, which
  exports everything of `domain` too. `domain` exports a few names the harness needs, each marked
  `For the harness.`
- **Rust**: `domain` declares the file as a module and re-exports it, so every path stays as it was.
- **Go**: the file is one more of `domain`'s package, so it must be in the same directory, and
  every name stays as it was.

#### The traces

The traces are a text file of calls on the model at `check`'s bounds, or at [fewer numbers](#what-it-rests-on) where those are too many. They run every *pattern*
of a use case that has a function: a call, the values it reads and writes as they were before,
and what it leaves. They also try every pattern the model refuses, with the kind of error it must
fail with. Two states that differ only in values the call does not touch are one pattern, so a
large model does not need a large file ([design](./design/conformance-patterns.md)). More
traces then vary the other rows around each call:

```
S 2
A Order 1 status=paid paid_at=+
T 0
G
X NotFound Pay 101 2026-01-01T00:00:00Z
X NotFound Cancel 101
C 1 Place 1
C 2 Pay 1 2026-01-01T00:00:00Z
X NotEnabled Pay 1 2026-01-01T00:00:00Z
...
```

`S`/`A` define a state and its rows, `T` starts a trace, `R` is a row its seed stores, `G`
ends the seed, `C` is a call and the state it reaches, `X` is a call that must be refused, and
`I <state> <call> | <call>` prepares the first call, makes the second (reaching `<state>`),
then commits the first, which must be refused (an interleaved commit). Where the caller gives a
new row's key (`chooses(Place, Order.id)`), one `X` call creates a second row under the key of a
row. Per trace, the harness
makes a fresh port, seeds it, makes each call, and compares the store with the state, cut
down to what the model tracks: an enum's value, null or present, an integer, a key's parent.

### The model adapter

A project that changed the domain code it took can bind its own code to the traces through
`codegen --adapter` (`adapter` in the table). The adapter file uses no type of the domain
code: `ModelState`, `Call`, and `ModelAdapter` (`reset`, `seed`, `observe`, `invoke`, and
optionally `prepare` and `commit`). It runs the same traces and reports differences in the
same words. See [The model adapter](./cli-reference.md#the-model-adapter).

`codegen --lang ts ... --pbt <FILE>` (experimental) writes, beside the domain code, a
property test for fast-check that runs the traces and then generated calls with several
rows per entity against a model port built from the core. The model port runs every
action: it keeps the run marks of a split use case, and passes a function's list of related
rows every present row of the entity, as the model's quantifier ranges over them. A case
starts on a trace's calls and prefers the actions it has not run yet, so it reaches states
past the traces' cap, and it creates rows with the ids the model gives them. It also makes calls
the model refuses, of each kind, and pairs of calls where the second changes what the first
read, whose late commit the service must refuse. At the end of a case, every column of every
row must hold the model port's value, also the columns the traces do not compare. A refusal has
the kind of the model's order of checks: the rows (`NotFound`), the core (`NotEnabled`,
`InvalidArgument`, `Rejected`), then the raise of a triggered use case and the run mark a
later step of a split use case continues, so a service that checks the raise or the mark
before it runs the core fails a call that no raise or mark names and the core refuses. When a generated case fails, it prints a `codegen <MODEL> --replay -` command that replays the case
through the model's own step relation and says whether the service or the generated core
is wrong ([`--replay`](./cli-reference.md#codegen)). In a project, `pbt` in `[code.ts]`
names a file that `codegen --code` writes with the test and a runner, and `check --code=run`
runs it after the traces (`pbt_cases` cases, default 200; `--no-pbt` skips it) and replays a
failing case itself
([The property test](./cli-reference.md#the-property-test---pbt)). `pbt` in `[code.go]`
does the same for the Go test, a `_test.go` file beside the probe behind the build tag
`rdra_pbt`. See [the design study](./design/pbt-conformance.md).

`codegen --lang rust ... --pbt <FILE>` (experimental) writes the same test for proptest and
proptest-state-machine, a dev-dependency of the service: the domain module stays free of
dependencies and does not change. The file is a module beside the domain module, which it
reads as `super::<stem of -o>`, so `-o` must name a Rust module (`domain.rs`, not
`my-domain.rs`); the service declares it under `#[cfg(test)]` and calls
`pbt::pbt(<new port>, <traces>, &pbt::PbtOptions::default())`. It prints the same model
port, actions, order of checks and traces lines as the TypeScript test, runs the domain
module's `conform`, and shrinks through proptest-state-machine. A case has at least one
step. In a project, `pbt` in `[code.rust]` names a test file under the crate's `tests/` that
`codegen --code` writes with the test and a runner, and `check --code=run` runs it with
`cargo test` ([The property test](./cli-reference.md#the-property-test---pbt)).

`codegen --lang go ... --pbt <FILE>` (experimental) writes the same test for
[`pgregory.net/rapid`](https://pkg.go.dev/pgregory.net/rapid): `FILE` is a `_test.go` file
under the `go.mod` that names the domain package's import path, in package `<pkg>_test`
beside the service. It dot-imports the domain package, so the domain package stays as it is
and does not import rapid; rapid is a test dependency of the service module. The file holds
`ModelPort`, `PbtRun`, `PbtCases` and `Pbt(t, newPort, traces, opts)`, which runs the traces
through `Conform`, then rapid's generated cases (200 by default, as in the other languages),
and on a failure prints the shrunk case and its `--replay -` command. A model port's checks, steps and case shapes are those of the
TypeScript test.

### The skeletons

A `[code.<lang>]` table with `skeletons` (experimental) adds the service layer to the domain
code: `execute<UseCase>` loads the rows, runs the transition function, and stores the result in
one transaction. What the model leaves open is yours, in files `codegen --code` writes once: a
function per use case that returns the open values, and a store per entity. A service refuses a
call on the rows it loaded there, or in the `allow` of a use case that leaves nothing open. See
[The skeletons](./cli-reference.md#the-skeletons), and
[the design](./design/codegen-skeletons.md) for the choices and limits.
`stores` generates the stores too, over the memory of the process, PostgreSQL or SQLite, so only the
open values are left to write ([Generated stores](./cli-reference.md#generated-stores)).

`creates(PlaceOrder, OrderLine).many()` gives the values of `PlaceOrder` a list of further rows.
`executePlaceOrder` stores the order and its first line, then each further one, and commits once; a
row the model refuses rolls the whole call back. The added row has a transition function of its
own (`placeOrderMoreOrderLine`) and a method on the conformance port, which the traces call, and
no `execute` of its own. That function reads no event or run mark of the parent: no other call can
raise or start one before the call that creates the parent commits.

With `sets(PlaceOrder, Order.total == Order.total + OrderLine.amount)` the order that
`executePlaceOrder` returns, and the one it stores, holds the total of all the lines. The first one adds to the
column's `@default` and each further one to the total so far. Where the use case can create the order in one of
several state types, the order returned is as the first line leaves it, and the stored one has the total.

The number of SQL statements does not grow with the lines. `executePlaceOrder` keeps the rows the call
reads and writes in memory, runs the function of each line over them, and stores what changed at the end:
one `INSERT` or `UPDATE` for each table. The rows the further lines name, such as their products, are
read by one statement, and the ids are numbered by one. An order that takes its lines from stock is
seven statements for 2 lines and for 20. This needs the
[members on several rows](./cli-reference.md#members-on-several-rows), which the generated PostgreSQL
stores have; a store without them runs one statement a row.

Where each line updates a row of its own, such as the stock of its product, give the lines in the
order of the ids of those rows, the first line included. The call locks the row of the first line
before it knows the others, and then the others: the generated PostgreSQL stores in the order of
their ids, and a store without `loadMany` in the order you give. Two orders that lock the same two
products in opposite orders deadlock. The database ends one of them with `40P01` after its
`deadlock_timeout`, 1 s by default, and the order has to run again.

#### A call on every matching row

[`updates(CancelOrder, OrderLine).each(Order)`](./language-reference.md#every-matching-row-in-one-call-each) is one
function for the whole call. It takes the order and the lines, and returns the order and the lines it changes:

```rust
pub fn cancel_order(order: OrderOpen, order_line_rows: &[OrderLineRow]) -> Result<CancelOrderResult, CancelOrderError>;

pub struct CancelOrderResult {
    pub order: OrderCancelled,
    pub order_expected: ExpectedSource,
    /// The lines the call changes, in the order given, each with what it must still be when it is written.
    pub order_line_rows: Vec<ChangedRow<OrderLineRow>>,
}
```

- **Which lines.** Pass the lines as the store holds them. The function picks the ones the model changes: those of the
  order that hold a `from` value. Lines of another order, and those already shipped, are neither changed nor returned.
  With no line to change, the order alone changes.
- **Conditions.** One line that fails a condition of the use case makes the call `Rejected`, and nothing is written.
- **Amounts.** Where the lines add to a row they name, as entries do to their account, the function takes those rows as
  a list too (`account_rows`) and returns each once, with the sum of its lines. A sum past the
  column's ceiling, or below 0, is `Rejected`.

`execute_cancel_order(db, order)` takes the id of the order alone. It reads the lines itself, calls the function and
stores what it returns in one transaction. It locks the order, then the lines in the order of their ids, then the rows
they name in the order of theirs, so two calls that share accounts wait for each other and do not deadlock. A change
to a line waits too, and is checked again after the call. The number of SQL statements does not grow with the lines
where the store has the [members on several rows](./cli-reference.md#members-on-several-rows).

The service writes the call itself, with the reason under "Use cases with no function" in the header, where the
caller gives each line a value (`sets(CancelOrder, OrderLine.reason == present)`), or where the handler of an event the
call raises runs on each line.

#### A call on rows by their role

A use case with [`updates(..).role(..)`](./language-reference.md#rows-by-their-role-role) is one function too. Each row
is an argument and a field of the result, named after its role. For the [transfer](./language-reference.md#rows-by-their-role-role):

```rust
pub fn settle(transfer: TransferRequested, debit: Account, credit: Account) -> Result<SettleResult, SettleError>;

pub struct SettleResult {
    pub transfer: TransferPosted,
    pub debit: Account,
    pub credit: Account,
    pub transfer_expected: ExpectedSource,
    pub debit_expected: ExpectedSource,
    pub credit_expected: ExpectedSource,
}
```

- **Which rows.** `execute_settle(db, transfer)` takes the id of the transfer alone and reads the accounts at its
  `debit_id` and `credit_id`. The function itself answers `InvalidArgument` for an account that the transfer does not name.
  It takes the id of a row only where no row it loads holds it: `execute_change_price(db, replaces)` takes that of the old price.
- **The same row twice.** A transfer from an account to itself is `NotEnabled`, and nothing is written. So is a row
  whose key to the role is null.
- **Locks.** It locks the transfer first, then both accounts in the order of their ids, so that two opposite transfers do not
  deadlock.
- **Values.** A value the caller gives to both rows is two inputs, each named after its role (`debit_note`, `credit_note`).

Where an account has a key over several columns, the service writes the call itself. Lock the accounts in the order of their keys there too.

#### A condition on a total

A use case whose condition reads a [`sum` or a `count`](./language-reference.md#totals-sum-and-count) takes the rows as a
list, as for `.none` and `.at_most`. For `holds(SeatLeft, count(Enrolment, Enrolment.status == active) < Course.capacity)`
on `Enrol`:

```rust
pub fn enrol(parent_course: Course, enrolment_id: EnrolmentId, enrolment_rows: &[EnrolmentRow]) -> Result<EnrolResult, EnrolError>;
```

- **Which rows.** Pass the rows as the store holds them. The function counts those of this course that match, so a row
  of another course, or a student who left, makes no difference. A row that is left out is not counted.
- **The result.** `Rejected` with the name of the condition (`SeatLeft`) where the total does not fit.
- **Numbers.** The sum is exact in each language, for an `Int` and for a `Money` or `Decimal`. It neither wraps nor rounds.
- **Locks.** `execute_enrol(db, parent_course, ..)` takes the id of the course. It locks the course, then reads its
  enrolments, in one transaction. Two calls for the last seat wait for each other, and the second is `Rejected`. A call
  that adds a row takes the same lock where a condition of its own reads the parent: a receipt that only a draft claim
  takes is not added while the claim is filed. Without such a condition the two calls end as if
  the one that read the total had come first.

The function reads every row of the parent. Where one parent has very many, keep the total in a column and compare that,
with a rule that holds the column to the rows.

#### What a call costs

Where the generated code cannot ask the database for less, the comment of `execute<UseCase>` says so in a
line that starts with `SQL cost:`. It names the rows and the column, so search for it before a load test:

| The line says | What to do |
|---|---|
| A call reads every row of a table | Link the rows of the condition to the call's own by a key, or keep the count on a parent row |
| Rows that another list names are loaded one by one | Keep the state the condition asks for nearer to the row the call loads |
| A store locks a table against every other write | As for the first line: a key gives the store one row to lock |
| Each further row looks up, loads or locks a row by itself | Take the condition off the line, or keep the calls short |

### The Verus crate

`--lang rust --verus <DIR>` writes, beside the ordinary Rust output, a crate checked with
`verus DIR/main.rs`. The ordinary output does not change. The header of each file names the
Verus release and Rust toolchain it was checked with (`0.2026.11.22.1ce6a59`, Rust
`1.100.0`).

The crate's files, and which one the user edits (`core.rs`), are listed in
[the Verus design note](./design/verus.md#the-crate).

When Verus reports no error, the model keeps its rules for any number of rows, the core
meets its contracts, and each port call moves the store as one step of the model or not at
all. What it trusts (the store, the printer, Verus itself) is in
[the Verus design note](./design/verus.md#the-trust-boundary).

The crate covers a model whose tracked columns are all `Enum`, `Bool` or keys, and whose use
cases are one step that creates, updates, transitions or deletes rows, guarded by conditions
on their rows and by quantifiers and counts over related rows. For any other model, `codegen`
writes the ordinary output, prints one line per reason, and exits 1. On the model above:

```
  Order.paid_at: nullable columns are not covered
  Order.paid_at: only Enum, Bool and key columns are covered
  Pay: the input order_paid_at is not covered (only ids of created rows and related rows are)
Error: --verus does not cover this model (3 reason(s) above); the ordinary output is unaffected
```

### Per language

| | TypeScript | Rust | Go |
|---|---|---|---|
| State type | union of `Readonly` types told apart by `kind` | enum of structs with private fields | interface per state, one unexported struct each, a visitor |
| Errors | `Result<T, E>` values | `Result<T, E>`, each error a `std::error::Error` | `(T, error)`, `*<UseCase>Error`, `errors.Is` / `errors.As` |
| Contracts | type of `readonly` members returning `Promise` | synchronous trait (`&mut self`) | interface |
| Sealing a state | a brand the module does not export: a literal fails with TS2741 (`--no-seal`, `seal = false` leave it out) | always: private fields | always: unexported struct |
| Serialization | `parse<Entity>Row` reads a row from `unknown` | `serde = true` derives serde on the data types | `json` tags on the rows |

The commands `check --code=build` and `--code=run` start per language are in
[`check --code`](./cli-reference.md#check---code).

## Ownership and sharing in Rust
<!-- constrained-by ./cli-reference.md#an-async-rust-service -->
<!-- constrained-by ./cli-reference.md#generated-stores -->

Hold values, and pass borrows. Use `Arc` only for what several tasks share, and `Box<dyn ..>`
only where the implementation is chosen at run time.

### In the service you write

**Sharing**

| When | Write | Why |
|---|---|---|
| The database crate is async (sqlx, tokio-postgres) | `async = true` in `[code.rust]` | The contracts take `&self`, so requests share one service |
| Several handlers use an async service that implements the contracts | `Arc<Service>` in the router's state | The methods take `&self`: no `Mutex` is needed |
| The service holds a connection pool | the pool itself (`PgPool`), not an `Arc` of it | A clone of [sqlx's `Pool`](https://docs.rs/sqlx/latest/sqlx/struct.Pool.html) is another handle to the same pool |
| A function needs the database | `&Database` (`&mut Database` without `async`) | It does not need to own it |
| A spawned task needs the generated in-memory `Database` of `async = true` | a `clone()`, moved into the task | The clones hold the same rows |
| The generated stores of `"postgres"` or `"sqlite"` | one `Database` per worker | `begin` takes `&mut self`: one connection runs one transaction |
| The generated stores of `"sqlx"` | one `Database`, cloned | It holds a pool |
| An async handler calls a synchronous service | the call inside `spawn_blocking` | Synchronous I/O would block the runtime's thread |

**Locks and transactions**

| When | Write | Why |
|---|---|---|
| An async method takes a `std::sync::Mutex` | drop the guard before the next `.await` | The contracts' futures are `Send`, so a guard held across an `.await` does not compile |
| You implement `CommitStore` | on the transaction's type | One call owns one transaction |
| An async service meets the synchronous contracts | `async = true`, not a `Mutex` around the service | A `Mutex` runs the requests one at a time |

**Choosing the implementation**

| When | Write | Why |
|---|---|---|
| Production and tests use different services | a generic, `S: PayUseCase + Send + Sync + 'static` | It works for the synchronous and the async contracts |
| The service is chosen at run time, without `async` | `Box<dyn PayUseCase>` | The synchronous contracts can be trait objects |
| The service is chosen at run time, with `async` | a trait of your own over the methods you need, held as `Arc<dyn Payments>` | The async contracts return `impl Future`, so there is no `dyn PayUseCase` |

The trait of the last row boxes the future of each call. Here `pay` is the function in the
skeleton file of the use case:

```rust
type Fut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

trait Payments: Send + Sync {
    fn pay(&self, id: OrderId) -> Fut<'_, Result<PayOutcome, PayError>>;
}

impl Payments for Database {
    fn pay(&self, id: OrderId) -> Fut<'_, Result<PayOutcome, PayError>> {
        Box::pin(pay(self, id))
    }
}
```

**Passing values**

| When | Write | Why |
|---|---|---|
| You call a transition function | move the row in | The state before the call can then not be used again by mistake |
| You need the state before the call later, as for an audit log | read the columns first, or `clone()` the row | A row is not shared through an `Arc` |
| You pass an id that is a number | the id | It is `Copy` |
| You pass an id that holds a `String` | `&id`, and `clone()` where the callee owns it | It is not `Copy` |

**Errors**

| When | Write | Why |
|---|---|---|
| The store fails | `StoreFailed::new("Pay", e)` with the store's own error | It does the wrapping. `e.to_string()` would lose the error's type |
| You branch on the cause, as for a retry | `failed.cause.downcast_ref::<T>()` | It finds the error's type, also where the error was passed as a `Box<dyn Error + Send + Sync>` |
| A test looks at a `StoreFailed` | `matches!` or `downcast_ref`, not `==` | Two are equal only when they share one cause |
| The service refuses a call by a rule of its own | an error enum with `From<CancelError>`, returned by the `allow` of `execute_cancel_if` | The transaction rolls back, and the caller gets that error |
| A transaction met a conflict | run the whole `execute_<use_case>` call again | It loads the rows again. The values function runs again too, so send no mail from it |

### In the generated code

The generator follows these rules, and a change to its Rust output keeps them.

| When | It prints | Why |
|---|---|---|
| State types, rows, results and writes | plain values, with no `Arc` and no `Box` | No type is recursive, and a row moves through one transaction |
| An enum over rows of different sizes (`RowWrite`, `StoredRow`) | `#[allow(clippy::large_enum_variant)]` with the reason, and no `Box` | At the sizes models reach, a `Box` costs more than the move |
| The store's error in `StoreFailed` | `Arc<dyn Error + Send + Sync>` | `<UseCase>Error` stays `Clone` |
| A contract's methods | `&mut self`, or `&self` and a `Send` future with `async` | A synchronous driver owns its connection, and an async one shares a pool |
| The function that gives the open values | `impl FnOnce`, or `impl AsyncFnOnce` with `async` | It is called once, so it needs no `Box<dyn Fn>` |

The largest enum in six samples (`clinic-ops`, `ec-site`, `food-permit-ops`,
`insurance-claim-ops`, `oidc-auth`, `patent-ops`) is 512 bytes, `IssueHybridFullResponseOutcome`
of `oidc-auth`. Three moves of a value took, on a 4-core cloud machine with rustc 1.100 `-O`:

| Size of the value | Moved as it is | In a `Box`, with its allocation |
|---|---|---|
| 256 bytes | 15 ns | 22 ns |
| 512 bytes | 17 ns | 23 ns |
| 1,024 bytes | 81 ns | 32 ns |
| 2,048 bytes | 107 ns | 51 ns |

A clone of six short `String`s took about 120 ns on the same machine. Consider a `Box` for a
variant only past about 1 KB.

## What the output guarantees

### What it rests on

The state types and functions rest on the rules `check` verified. That `check` explores at
one instance per entity, `Int 0..5`, with no state cap. A use case that needs two rows of an
entity, such as an approval by two people, never runs at one: give the entity more with
[`instances` under `[check]`](./cli-reference.md#per-entity-instance-counts), which the functions and
the traces use too. `memory` under
`[check]` is its hard memory limit (none by default; `codegen` takes no `--memory`). The candidate rules in the header
come from the states that exploration reached. The header prints these bounds. A rule `check` cannot see at those bounds
can still fail at larger ones: run [`verify`](./formal-verification.md) for those.

The traces come from more BFS runs, one for each group of use cases that read the same part of
the model (a cone). Each stops at `--conformance-states` states
(`conformance_states` in the table, default 262,144).
The `# bounds:` line of a traces file is `check`'s line, and a `# traces:` line follows where the traces take fewer numbers; the cap shows in the summary
`codegen` prints and in the `BFS:` line of a run. An entity with a key to itself
(`relate(Task, Task, N:1).optional()`) has two rows in the traces, so that a row's parent can be
another row. The `bound:` line of a run names such entities.

Where a BFS would stop at the cap, the traces take fewer numbers: the values of several `Int` columns
multiply, so an order with a price, a stock and a quantity can pass any cap at `0..5`. They
keep the largest range at which every BFS ends below the cap and every use case that ran before the stop still runs, up to about
2,000 patterns. The range goes one past each number the model writes, in a condition, a `sets` or a `@default`:
`stock <= 3` keeps `0..4`, where it can fail. Of a `@range` it holds one number at least. They give up the second row only when no such range is small enough. The `bound:` line
then says both ranges, such as `Int 0..1 (the model was checked at 0..5, where the BFS stops at its cap)`.
A complete run at fewer numbers tries every refused call, which a run stopped at its cap cannot. What
the service does with a larger number is for [tests of its own](./extending-generated-code.md#before-production).

### What the types enforce

- A transition function takes only rows in its source states, so a call from another state
  does not compile.
- A state holds only the columns its state allows, narrowed by the model's rules.
- Outside the generated module or package, code cannot build a state or change its fields:
  Rust fields are private, Go structs are unexported, and TypeScript states are sealed by a
  brand.

The types do not stop code that goes around them:

- In TypeScript a type assertion (`as unknown as`) forges a state, which skips the transition
  function and its rule checks (with `--no-seal`, an object literal does too), and also forges a caller capability.
- In Go, the zero value and a `nil` state or caller cannot be forbidden. The functions refuse
  a `nil` state with `InvalidArgument`; `Valid()` and `CallerValid(by)` report the rest.
- Whether the code that calls `issue` authenticated the actor is not checked.
- Rules over several rows, keys and uniqueness are obligations, not types.

### What `check --code` verifies

rdra-ish parses no service code. Each level includes the one before it.

- **`fresh`**: each generated file is what the model generates now. The code is compared by
  its text and the traces by hash. No compiler runs.
- **`build`**: the language's compiler builds the probe. Each compiler error maps back to a
  use case and its model location (`CodeMissingUseCase_<UseCase>`, `CodeIncomplete_*`,
  `CodeSignature_*`). A pass says nothing of a binary, a handler, or a file the probe does
  not reach.
- **`run`**: the probe's conformance test passes along the traces. Then a self-check runs the
  test again on mutant traces, each wrong at one row (`refused-call-runs`, `call-refused`,
  `wrong-state`, `absent-row`, `guard-removed`). A mutant that passes is
  `CodeMutantSurvived`. For a table that names a `pbt` file (experimental, TypeScript, Rust and Go), a
  model-based property test then runs generated cases at two rows per entity, and a failing case is replayed through
  the model to name the service or rdra-ish's generator as wrong.

At every level, each obligation needs an owner: a `rdra: obligation <name>` marker in the
service code, or an entry under `[code.obligations]`. Two files own theirs without being listed: the
SQL schema that `schema` under `[code]` names, which the check compares with the model, and the
generated stores ([the obligation ledger](./cli-reference.md#check---code)). The check says that an
obligation has an owner, never that it holds. Until the first owner exists, it prints a note and checks no
obligation.

### What a conformance run shows

A passing run is bounded conformance, not equivalence. Under five assumptions, the safety
rules the model verified hold for runs driven through the port, with at most one row created
per entity:

- H1: the service answers from the tracked columns and the call alone.
- H2: what a call does depends on the cells the model has it read and write.
- H3: `seed` and `snapshot` reach the real store.
- H4: every write goes through the port, one call one transaction.
- H5: the rules read tracked columns only.

The run prints these, and what it covers, after each table
([What a run covers](./cli-reference.md#what-a-run-covers)). The harness checks what is
stored, not how. A refused call must fail with its kind and change nothing. A commit
prepared before another call changed its row must be refused, which shows the guarded write
of `OneTransaction`.

### What is not checked

- **Code outside the port.** Writes that skip the port, migrations, data an earlier version
  stored, external effects, liveness.
- **Concurrency.** The harness is one thread. Held reads (`SELECT .. FOR UPDATE`) and races
  between real connections are not shown.
- **Columns the model does not track.** The harness compares only the tracked part of each
  row.
- **Combinations with unrelated rows.** The traces run a call once per pattern, not once per
  state of the whole model. They vary the rows a call does not touch, but not in every
  combination. A service whose answer depends on a row the model does not have the call read
  can pass.
- **Patterns past the cap.** When the BFS of a use case stops at `--conformance-states`, its
  patterns past the cap are not run, and none of its calls on an existing row is tried as
  refused. A service that runs a call the model refuses then passes. The run prints
  `warning[CodeCoverageIncomplete]` with the use cases, and
  still exits 0; `--deny-incomplete` makes it an error. The same holds for use cases the
  traces never run, refusals they leave untried (more than 64 bindings in one state), and
  calls that reached the unimplemented port (`CodeUnimplemented`).
- **What the harness does not compare.** A counted trigger, a comparison proposition, and the
  clock where no function takes the current time. The traces' header and the run's `not compared:` line name them.
- **Use cases with no function.** They are left out of the traces; the `left out` line names
  them.

No sample reaches the cap at the default. A model whose BFS stops there even at `Int 0..1` gets the
`CodeCoverageIncomplete` warning: raise `conformance_states` and run `codegen --code` again.

### Costs

Counts from `codegen --lang rust --conformance <FILE>` on rdra-ish 5.4.0:

| Sample | States of the largest cone | Patterns run / refused | Traces | Traces file | Rust code |
|---|---|---|---|---|---|
| `samples/ec-site` | 18 | 31 / 28 | 48 | 52,879 bytes | 187 KiB |
| `samples/clinic-ops` | 6,416 | 178 / 451 | 517 | 3,660,685 bytes | 1.5 MiB |
| `samples/oidc-auth` | 60,547 | 731 / 4,805 | 1,137 | 4,322,694 bytes | 1.1 MiB |

`codegen --check` and `check --code=fresh` compare a traces file by hash, reading it once
without holding it. The TypeScript harness reads the file as an `AsyncIterable` of lines.

The harness calls `new` once per trace and `seed` empties the store
each time. Make `new` cheap: share one database and let `seed` clear it.

## Known limitations

- The Verus crate does not check which error a function returns. A contract asks for `Err`
  exactly when the guards fail; `Rejected` and `InvalidArgument` are not told apart.
- The Verus crate covers no `Int` or nullable column, `now`, proposition, run mark, split use
  case, event, choice, entity no use case creates, optional key, deleted parent, nested
  quantifier, condition on a successor or created row, two rows of one entity in one action,
  ordering comparison, entity whose key is not one `Int` column, list argument, `.each`, `.role`, or input
  other than a row's id. Verus may also reject a model in scope: a rule that holds but
  is not inductive with the key lemmas alone fails its preservation lemma.
- Two shapes of [`updates(..).each(..)`](#a-call-on-every-matching-row) get no function: the trait or interface the
  service implements has one member for the whole call (`run_cancel_order`). Lock the rows that match in the order of
  their keys, check each, and write them all in one transaction. No trace of `--conformance` and no case of `--pbt`
  calls such a use case (the coverage lists it as left out), so test it in the service.
- The contracts and the conformance port need every entity to have a primary key. It is not
  one `Bool` column, a key over several columns does not hold the state column, and no use
  case writes a column of one. For another model the code has no contracts, its header says
  `No contracts: <why>`, and `--conformance` fails with `no conformance harness for this
  model`.
- `--conformance` fails too when one use case writes a number to a primary key
  (`sets(Open, Plan.id == 1)`) and another that creates the entity writes another number, or takes
  the key from the caller.
- The model adapter (`--adapter`) names a row by one value. It refuses a model with a primary
  key over several columns and names the entity.
- Where the traces hold one row of an entity, they do not create a row with a key over several
  columns after a row with that key was deleted. The model creates no row twice, but such a key
  names a fact that may hold again (a student enrolls, withdraws, and enrolls again). With
  more rows they do, but not while a run mark is on the deleted row, and they leave out a refusal that
  only a raise on it tells. The generated cases of `--pbt` create it again, unless a run mark or a
  raise still names the deleted row.
- In the service layer of `skeletons`, a later step of a split use case answers `NotFound` where an
  earlier step deleted a row it names.
- Use cases outside the printed vocabulary get no function (see
  [Transition functions](#transition-functions-dispatchers-and-contracts)).
- The Rust contracts are synchronous unless `[code.rust]` sets `async = true` ([An async Rust
  service](./cli-reference.md#an-async-rust-service)); `codegen` has no flag for it.
- The `fresh` check records the model and the file, not the table's settings, so a changed
  path or `service` in `rdra.toml` shows as `generator changed`.

## How the generator is tested

These tests under `crates/rdra-ish-cli/tests/` hold the generator to the transition system
that `check` and `verify` explore:

- `codegen_equivalence.rs`: the functions in the IR do what BFS does, forward and converse, on
  every sample `check` passes.
- `codegen_differential.rs`: the printed Rust and Go functions, run as printed, return what
  BFS reaches on every move. The printed TypeScript is not run on every move.
- `codegen_behaviour.rs`: a driver in each language runs the code for one fixture, and code
  outside the module cannot build a state.
- `codegen_builds.rs`: the output of every sample builds with `tsc --strict`,
  `clippy-driver -D warnings -D missing_docs`, `go vet` and `gofmt -l`.
- `codegen_conformance.rs`, `codegen_code_build.rs`, `codegen_code_build_ts.rs`,
  `codegen_code_check_go.rs`: a reference service passes, and planted faults fail the harness
  and `check --code`.
- `codegen_contract.rs`: a snapshot of the TypeScript declarations the compatibility contract
  covers.
- `codegen_pbt.rs` (experimental `--pbt`): the domain module is unchanged, the model port
  passes its traces (with run marks and lists of related rows on the commit fixture), and a
  fault `check --code=run` passes fails a generated case whose printed `--replay` command
  points at the service. A bug planted in the generated core replays to the core. Sampled
  generated cases replay to the service, also where a seed row refers to a row not created
  yet. On a fixture whose triggered use case has a condition, the model port passes its
  traces, and generated refusals of that use case have the model's kind; the same holds on
  a fixture whose later split step moves a row the core also refuses to move. On two fixtures
  with keys over several columns, a service that deletes by half a key passes the traces and
  fails a generated case. Through
  `check --code=run` on a table with `pbt`, `pbt_cases` and `pbt_seed`, the reference
  service passes at the table's count and seed, and at the flags' when given; the fault the
  traces miss passes with `--no-pbt` and fails without it as `CodePbtService`, with a
  `--replay` command that says `service`; without fast-check, the run fails as
  `CodePbtLibraryMissing`. Its Node part needs fast-check in
  `RDRA_FAST_CHECK`, which the flake's dev shell sets, and skips without it unless
  `RDRA_REQUIRE_FAST_CHECK=1`, which CI sets. The unit tests of `check --code` replay
  hand-written cases as `--pbt` does: each verdict is its own finding; and the flags
  override the table's `pbt_cases` and `pbt_seed`, which override 200 and 0.
- `codegen_pbt_rust.rs` (experimental `--lang rust --pbt`): the same for Rust. The domain
  module is unchanged; the model port passes its traces on the conformance and commit
  fixtures, ec-site and the edge fixtures of `codegen_pbt.rs`; the reference services pass;
  each fault of `pbt_faults.rs`, which the traces pass, fails a generated case whose
  shrunk counterexample still fails the service, and `--replay` puts one of them on the
  service; sampled cases replay to the service. Through `check --code=run`, the
  reference service passes, `cancel-by-customer` passes the traces and the mutant self-check
  but fails a generated case that replays to the service (`CodePbtService`), and a crate
  without proptest fails as `CodePbtLibraryMissing`. Its cargo part builds offline from the crates in `RDRA_PROPTEST`, which the
  flake's dev shell sets, and skips without them unless `RDRA_REQUIRE_PROPTEST=1`, which CI
  sets.
- `codegen_pbt_go.rs` (experimental `--pbt` for Go): the same checks on the Go test, against
  `go_service/service.go` and its planted faults (`go_service/pbt_faults_test.go`) and
  `commit_service_test.go`; a bug planted in the model port's store replays to the core. Its
  Go part needs a Go module proxy directory holding rapid in `RDRA_RAPID`, which the flake's
  dev shell sets, and skips without it unless `RDRA_REQUIRE_RAPID=1`, which CI sets.
- `codegen_replay.rs` (experimental `--replay`): hand-written cases on the conformance
  fixture, each a run of the model, an answer the model does not give, or a case outside
  the model, get their verdict and the line it names; on a fixture whose triggered use case
  has a condition, a call without its raise takes the functions' kind, and an event that
  names another row than the one loaded is `InvalidArgument`; a later split step without
  its run mark takes the functions' kind, and `NotFound` for a missing row. The traces
  `codegen --conformance` writes for several fixtures and samples replay to `service`.
- `codegen_verus.rs`: the Verus crates verify, reject a broken rule or core, and agree with
  BFS. It needs `verus` on `PATH`, and skips without it unless `RDRA_REQUIRE_VERUS=1`.

## Where it connects to verification

- What `check` and `verify` decide, and what a passing run proves:
  [formal-verification.md](./formal-verification.md).
- The guarantees, trust base and assumptions of the checker:
  [theory/README.md](./theory/README.md).
- The transition system all of them read: [state-derivation.md](./state-derivation.md).
