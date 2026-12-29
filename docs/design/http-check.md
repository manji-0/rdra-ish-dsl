# HTTP check: the model's calls through the handlers of the service

<!-- derived-from ./api-dto-codecs.md -->
<!-- derived-from ./code-check.md -->
<!-- constrained-by ../codegen.md#the-conformance-port-harness-and-traces -->

Status: proposal (2026-12-29). A prototype ran against one service; nothing is implemented.

## Summary

`check --code=run` calls the functions of the use cases. It does not call the HTTP handlers in front of
them, and in a generated service these are most of the code written by hand. A handler that passes two
arguments the wrong way round, or answers 200 for a refused call, passes today.

The proposal is to send the calls of the traces through the handlers:

1. Seed the rows of a state of the traces, as today.
2. Send the request that carries the call, to the service's own router and in the test's process.
3. Compare the status, the rows stored and the body with what the model says.

The service writes one function, which gives a request to its router. The cases, the requests and the
expected answers are generated.

## What the prototype showed

The prototype is a script that read the traces of a ticket service (Rust, axum, sqlx, PostgreSQL; 8 of its 11
use cases that change rows have an API) and sent them to the running service.

| | |
|---|---|
| Different calls that have an API | 372: 243 that the model runs, 129 that it refuses |
| Time for all of them, one at a time | 2 s |
| Correct service reported as wrong | 0, once a value the DTO refuses is expected as 400 (10 calls) |

Ten mistakes were then planted in the handlers, one at a time:

| Mistake | Found by |
|---|---|
| The price and the stock change places | the rows |
| Closing the sales opens them | status and rows |
| The note of the request is dropped | the rows |
| A row that is not there is answered 500 | the status |
| Every error is answered 400 | the status |
| Paying cancels the order | the rows |
| An error of paying is answered 200 | the status |
| The response has a total of 0 | the body, by `maps_field` |
| An organizer's API takes a call of anyone | a call with no caller |
| The quantity of the request is read as 1 | **not found**: the traces order one ticket in every call |

The last two rows of checks, of the body and of the caller, were added after a first run missed those mistakes. The quantity needs
[values that differ](#values-that-differ), which the prototype did not try.

## Design

### In the process of the test

The generated test calls the router with a request and takes its response, without a socket: axum's
`Router` is a `tower` service, Go has `httptest`, and Hono has `app.request`. The router gets the test database that
the traces use, whose tables are temporary.

The alternative is a running server at a URL, as in the prototype. It covers a service in any language, but
it has to empty the tables of a database that somebody named, and it needs a second way to seed. It is left for
[later](#later-steps).

### What the service writes

`http_test = "../src/http_test.rs"` in the table, beside `dto` and `skeletons`, names a file that
`codegen --code` writes once. It has one function to fill in:

```rust
/// Gives a request of the model to the service's router. `caller` is the actor of the use case, or `None`
/// for a call that has to be refused; `rows` is what the store holds.
pub async fn send(db: &Database, request: HttpRequest, caller: Option<Actor>, rows: &StoreSnapshot) -> HttpResponse {
    todo!("build the router over db, add the headers of the caller, and call it")
}
```

`HttpRequest` is a method, a path and the text of a body, and `HttpResponse` a status and the text of a body, so the
generated code names no framework. `rows` is there for a caller who has to be somebody: the ticket service lets the
member who placed an order pay for it, and the model does not say so.

### From a call to a request

A call of a use case that exactly one API with a `method` and a `path` invokes becomes a request. Each input of the use case comes
from one of these:

| Input | Where it goes |
|---|---|
| A column that `maps_field` ties to a field of the request DTO | that field |
| A column or key tied to a parameter of the path | the path |
| `now` | nowhere: the service reads its clock, so the times of the seeded rows move by the time between the two |
| Any other: a new id, an amount the service computes | nowhere: it is the service's own |

The columns that the use case sets from a value of the service's own are compared by null or not null alone, and so are
the columns computed from them. A new row is found by not having been there before. A refused call whose refusal
depends on such a value is not sent. The coverage statement counts the calls that were not sent, by reason, and names each API
that has no call.

### What the answer has to be

| The model says | Status | And |
|---|---|---|
| It runs | 2xx | the rows are the model's; each field of the response that `maps_field` ties to a column equals the stored one |
| It refuses | the one of [the refusal](../codegen.md#the-dtos-of-an-api) | the rows are unchanged |
| The DTO refuses a value of the request | 400 | the rows are unchanged |
| It runs, sent with no caller, where an actor performs it | 401 or 403 | the rows are unchanged |

A service that answers with another status on purpose, such as 404 for an order that is somebody else's, says so in
the same file: a function from the `ApiRefusal` to the status, which returns the generated one unless it is edited.

### Values that differ

The traces use the smallest values that reach each pattern, so two fields often hold the same one, and a field that is
ignored goes unseen. The HTTP check needs, for each API, one call that runs in which every field of the request holds a value unlike
the default and unlike the other fields of its type. The model has to say what such a call does.
`codegen --replay` already follows a call with values of the caller's own through the model, and is the first
thing to try. Until this works, the statement of a run has to say that an ignored field can pass.

## What it does not show

- **Several rows in one request.** An order of three lines is one request but three calls of the model. The prototype sent orders of one line, so
  a handler that keeps the first line alone passes. Joining the calls into one request is a step of its own below.
- **Reads.** The model declares a list and its order, but no query parameters, so it cannot write the request for the second page.
- **Workers.** A use case with no API is still tested by its function alone.
- **Rules that the model does not have,** such as whose order it is.
- **What a socket adds:** limits of a body, timeouts, and calls at the same time. The test database has one
  connection, so a handler that holds two at once waits for ever; the test stops it after a time and says so.

## Relation to the stream of cases

[Conformance stream](./conformance-stream.md) ([#590](https://github.com/manji-0/rdra-ish-dsl/issues/590)) changes how cases reach the
harness, to lift the cap of the traces. This proposal changes what the harness calls. Neither needs the other. Both read the same records,
so a stream would feed the HTTP check as it is.

## Steps

Each step is a pull request that is useful by itself.

1. Rust: requests from the traces, the status and the rows. It finds 7 of the 10 mistakes.
2. The body and the call with no caller. It finds 9.
3. Values that differ. It should find the tenth.
4. Requests with several rows.
5. TypeScript and Go.

Each step plants its mistakes in a generated service in a test, and the ticket service has to pass.

## Later steps

- A running server at a URL, for a service that cannot be called in the test's process.
- Query parameters in the DSL, and with them the lists.
- Workers, called through a function as `send` is.

## Decisions for the owner

1. **In the process of the test, or a server at a URL?** Recommended: in the process. It empties temporary tables alone,
   and needs no server to be started.
2. **Off unless `http_test` is set?** Recommended: yes. The file holds a function that the service has to fill in, and a project without it keeps
   passing.
3. **Rust alone first?** Recommended: yes, to step 4, since the ticket service is there to try it on.
