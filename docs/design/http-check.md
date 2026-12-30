# HTTP check: the model's calls through the handlers of the service

<!-- derived-from ./api-dto-codecs.md -->
<!-- derived-from ./code-check.md -->
<!-- constrained-by ../codegen.md#the-conformance-port-harness-and-traces -->

Status: implemented for Rust, TypeScript and Go ([The HTTP check](../cli-reference.md#the-http-check)). The owner
settled the four [decisions](#decisions) as recommended on 2026-12-29.

## Summary

`check --code=run` calls the functions of the use cases. It does not call the HTTP handlers in front of
them, which are about half of the code written by hand in the service this was tried on. A handler that passes two
arguments the wrong way round, or answers 200 for a refused call, passes today.

The proposal is to send the calls of the traces through the handlers:

1. Seed the rows of a state of the traces, as today.
2. Send the request that carries the call, to the service's own router and in the test's process.
3. Compare the status, the rows stored and the body with what the model says.

The service writes one function, which gives a request to its router. The cases, the requests and the
expected answers are generated.

## What the prototype showed

The prototype is a script that read the traces of a ticket service (Rust, axum, sqlx, PostgreSQL; 8 of its 11
use cases that change rows have an API) and sent them over a socket to the running service. It seeded the tables with SQL.

| | |
|---|---|
| Different calls that have an API | 372: 243 that the model runs, 129 that it refuses |
| Time for all of them, one at a time | 2 s |
| Correct service reported as wrong | 0 |

Ten mistakes were then planted in the handlers, one at a time:

| Mistake | First found by |
|---|---|
| The price and the stock change places | the rows |
| Closing the sales opens them | the status |
| The note of the request is dropped | the rows |
| A row that is not there is answered 500 | the status |
| Every error is answered 400 | the status |
| Paying cancels the order | the status of a refused call, the rows of one that runs |
| An error of paying is answered 200 | the status |
| The response has a total of 0 | the body, by `maps_field` |
| The organizer's APIs take a call of anyone | a call with no caller |
| The quantity of the request is read as 1 | **not found**: the traces order one ticket in every call |

The checks of the body and of the caller were added after a first run missed their mistakes. The quantity needs
[values that differ](#values-that-differ), which the prototype did not try.

A person wrote the requests of the prototype, one line for each use case. The rules [below](#from-a-call-to-a-request) make the same requests from
the model once it says more: the ticket model lacked four `maps_field` lines (such as `PlaceOrderRequest.note` to `Order.note`)
and the `auth` of its APIs. With them it passes `check`. The generator itself is not written.

A second experiment called the service's router in the process of a Rust test, over the test database that the traces use:
1,000 times `seed`, a payment through the router and `snapshot` took 2 s in a debug build, each with the right answer.

## Design

### In the process of the test

The generated test calls the router with a request and takes its response, without a socket: axum's
`Router` is a `tower` service, Go has `httptest`, and Hono has `app.request`. The router gets the test database that
the traces use, whose tables are temporary.

The alternative is a running server at a URL, as in the prototype. It covers a service in any language, but
it has to empty the tables of a database that somebody named, and it needs a second way to seed. It is left for
[later](#later-steps).

### What the service writes

`http_test = "../tests/support/http.rs"` in the table, beside `dto` and `skeletons`, names a file that
`codegen --code` writes once. It has one function to fill in:

```rust
/// Gives a request of the model to the service's router.
pub async fn send(db: &Database, request: HttpRequest) -> HttpResponse {
    unimplemented!("rdra-ish unimplemented port")
}
```

| `HttpRequest` has | For |
|---|---|
| `api`, `method`, `path`, `body` | the request, the body as text |
| `caller` | the actor of the use case; none for a call that has to be refused |
| `left` | the inputs of the use case that the request has no place for, by the name of the function's argument: `parent_account` of `PlaceOrder`, which the ticket service takes from the session |
| `rows` | what the store holds: the ticket service lets only the member who placed an order pay for it, which the model does not say |
| `now` | the time the model has, for a service with a clock that a test can set; the file then says `SETS_CLOCK` |

`HttpResponse` is a status and the text of a body, so the generated code names no framework.

### From a call to a request

A call of a use case that exactly one API with a `method` and a `path` invokes becomes a request. Each input of the use case comes
from one of these:

| Input | Where it goes |
|---|---|
| A column that `maps_field` ties to a field of the request DTO | that field |
| A column or key tied to a parameter of the path | the path |
| `now` | `now`, and the times of the seeded rows move by the time between the model's clock and the real one |
| A key of a row that exists, with no place in the request | `left` |
| Any other: a new id, an amount the service computes | nowhere: it is the service's own |

A field of a request DTO that no `maps_field` ties to a column has no value to send. Where it cannot be null, the API gets no
call, and the run prints the line to add, such as `maps_field(AddShowRequest.title, Show.title)`. It does not guess from equal names: a wrong
guess would report a correct service as wrong. A field that can be null is left out, and the run names it as not compared.

The columns that the use case sets from a value of the service's own are compared by null or not null alone, and so are
the columns computed from them. A new row is found by not having been there before.

Beside each row the call names, the store holds another of its entity where the rules allow one. The traces hold one row of an
entity in most states, and a handler that takes any row, or changes all, would pass them.

Two kinds of call are not sent:

- One that the model refuses for what no row shows, such as a new row with the id of a deleted one.
- One that has a time equal to `now` under `>=`, `<`, `==` or `!=`, unless the service sets its clock to `now`. Some milliseconds pass before the
  service reads its clock, and these comparisons change their answer then; `>` and `<=` keep it.

The coverage statement counts them by reason, and names each API that has no call.

A call whose answer depends on a value of the service's own, by a condition or a `@range` on it, has two right answers: a correct service
runs it, or refuses it for that condition. The case names those refusals, and the run counts the calls that got one.

### What the answer has to be

The first row that fits decides:

| The call | Status | And |
|---|---|---|
| The DTO refuses a value of the request | 400 | the rows are unchanged |
| It has no caller, and the API has an `auth` other than `none` | 401 or 403 | the rows are unchanged |
| The model refuses it with one kind | the one of [the refusal](../codegen.md#the-dtos-of-an-api) | the rows are unchanged |
| The model refuses it with any kind | 400 to 499 | the rows are unchanged |
| The model runs it | 200 to 299 | the rows are the model's; each field of the response that `maps_field` ties to a column equals the stored one |

What the DTO refuses is known from its type, its `@range`, length and `@format` and those of the column it maps to, which the
generator has for the readers. All ten such calls of the ticket service were predicted this way.

The `auth` of an API decides whether it needs a caller, not the actor of its use case: a member registers without being signed in.
An API with no `auth` is not tried without a caller, and the run names it.

A service that answers with another status on purpose, such as 404 for an order that is somebody else's, says so in
the same file: a function from the `ApiRefusal` to the status, which returns the generated one unless it is edited. A value the
DTO refuses has the code `request`, so a framework that answers it with 422 is one line there.

### Values that differ

The traces use the smallest values that reach each pattern, so two fields often hold the same one, and a field that is
ignored goes unseen. The HTTP check needs, for each API, a call that runs in which every field of the request holds a value unlike
the default and unlike the other fields of its type. The model has to say what such a call does.
The generated functions, run on whole rows, say it: `http/vary.rs` starts from a call of the traces that runs, and changes one
value after the other to one that the call still runs with. A second call starts from the last field, so two fields that have only two
values between them, such as those of an enum, differ in one of the calls. Where it finds none, the statement of the run says that an ignored
field can pass.

A stored number can leave no choice: the traces of a larger model stop at 1, and a stock of 1 has one quantity to order. So a third
call starts from a store with room. It makes the calls of the trace before it again, each number in them as large as they take, and keeps
the ones that leave the request more values: the ticket type is added with a stock of 59, and two lines order 3 and 1. The numbers of a row are not
changed in place, since a row that no call leaves could break a rule of the model. A number that no call before takes as an
input, such as a stock that starts at 0 and grows by 1, stays as the traces have it.

### Several rows in one request

An order of three lines is one request but three calls of the model: the one of the use case, and one of the step that
`creates(..).many()` adds for each further row. The traces take them one after the other. `http/lines.rs` makes the request: it runs a call,
then the step for each further item on the rows that the call before it left, and the answer is the one after the last. A refused item refuses
the request, and no row of it stays. The items are chosen as the varied values are, by trying which ones the functions run with: unlike
each other, equal, and for each reason of a refusal one that is refused last.

A service may write the items in another order, and is asked to where two calls could deadlock. The rows are compared as a set. An item
can break two rules, a repeated key and a limit on the total, and then the order decides which refusal comes first. So the generator runs
the items in every order, and sends only a request whose answer is the same in each. Of a list of four or more it runs the last item at
each place, and the list backwards.

## What it does not show

- **Reads.** The model declares a list and its order, but no query parameters, so it cannot write the request for the second page.
  [The check of the lists](./http-check-reads.md) asks for the lists, in Rust and TypeScript: the service writes the query of a page in `send`.
- **Workers.** A use case with no API is still tested by its function alone.
- **Rules that the model does not have,** such as whose order it is.
- **What a socket adds:** limits of a body, timeouts, and calls at the same time. The test database has one
  connection, so a handler that needs a second one while it holds the first fails when the pool's wait ends, in TypeScript and Go
  after 10 seconds.

## Relation to the stream of cases

[Conformance stream](./conformance-stream.md) ([#590](https://github.com/manji-0/rdra-ish-dsl/issues/590)) changes how cases reach the
harness, to lift the cap of the traces. This proposal changes what the harness calls. Neither needs the other. Both read the same records,
so a stream could feed the HTTP check too.

## Steps

Each step is a pull request that is useful by itself.

1. Rust: requests from the traces, the status and the rows. The prototype found 7 of the 10 mistakes with these.
   Done: the generated check finds 8 in the ticket service of its test, whose traces order two tickets in some calls.
2. The body and the call with no caller, which found two more. Done: with these the check finds all ten in the PostgreSQL service.
3. Values that differ, for the tenth. Done.
4. Requests with several rows. Done.
5. TypeScript and Go. Done: over the same cases, the generated check finds the same mistakes in the same service.

Each step plants its mistakes in a generated service in a test, and the ticket service has to pass.

## Later steps

- A running server at a URL, for a service that cannot be called in the test's process.
- Query parameters in the DSL, and with them the lists.
- Workers, called through a function as `send` is.

## Decisions

The owner took each as recommended (2026-12-29).

1. **In the process of the test, or a server at a URL?** Recommended: in the process. It empties temporary tables alone,
   needs no server to be started, and worked in the second experiment.
2. **Off unless `http_test` is set?** Recommended: yes. The file holds a function that the service has to fill in, and a project without it keeps
   passing.
3. **Ask for a `maps_field` line where a request field has none, or match equal names?** Recommended: ask. A project may have some lines to
   add before every API is tried, and the run prints each.
4. **Rust alone first?** Recommended: yes, to step 4, since the ticket service is there to try it on.
