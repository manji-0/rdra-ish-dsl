# From Generated Code to a Production Service

<!-- derived-from ./codegen.md -->
<!-- constrained-by ./cli-reference.md#the-skeletons -->
<!-- constrained-by ./cli-reference.md#generated-stores -->

This guide is for a team that has generated a service from a model and wants to run it in
production. It says where each further requirement goes, which part of the code each kind of file
is for, and what still has to be tested by hand. [Code Generation](./codegen.md) describes the
output itself.

## Three owners

| Owner | Files | How they change |
|---|---|---|
| The model | `.rdra`, `rdra.toml` | You edit them, and `check` and `verify` judge the edit |
| `codegen` | `domain`, `harness`, `dto`, `stores`, the traces, the probe | `codegen --code` writes them again; `check --code` fails on a hand edit |
| The service | The files whose first line says `Written once`, and everything you add: handlers, jobs, wiring | You edit them; `codegen` never does |

Two rules follow:

- **Never edit a generated file.** Change the model, or use one of the places below. A copy that
  was edited can take no later change of the model.
- **State a rule once, as near to the model as it can go.** A rule in the model reaches the types, the
  checks, the database schema and the API specification. The same rule written by hand reaches one
  place, and no check compares it with the model.

## Where a requirement goes

Take the first line that fits.

| The requirement | Where it goes |
|---|---|
| A state, a transition, or a rule between columns or rows that must always hold | The model: `transitions`, `invariant`, `forbidden`, `holds`, `@unique` |
| A condition on one value or between the fields of a DTO that the model can state | The model: the column's type, `@check` on the DTO's field |
| Any other condition on a request that needs nothing but the request | A [validator](#validate-a-request) of the DTO |
| Who may run a use case at all | The model (`performs`), and the capability your authentication issues |
| Who may run it on this row; any other rule that needs a loaded row | [`allow`, or the values function](#decide-in-the-use-case) |
| A total, a price, a time, a generated id | [The values function](#decide-in-the-use-case) |
| A list or a search | [A declared read](./language-reference.md#query-shapes), or a query of your own on the same tables |
| A mail, a webhook, a call to another service | [After the commit](#act-outside-the-transaction) |
| Timing, logs, retries, isolation level, pool size | [`db`](#observe-and-tune), or the code that calls `execute<UseCase>` |
| Routes, sessions, rate limits, body size | Your handler, outside the generated code |

When a rule could go to the validator or to the model, prefer the model. When it could go to the
validator or to the use case, ask what it reads: a validator sees the request alone.

## Validate a request

<!-- derived-from ./design/api-dto-codecs.md#a-services-own-validators -->

The reader of a [DTO](./codegen.md#the-dtos-of-an-api) checks what the model says. For the rest, name
the DTO in `validate`, now or a year from now:

```toml
[code.ts]
domain = "../src/domain.ts"
dto = "../src/api/dto.ts"
validate = ["CreateOrderRequest"]
```

`codegen --code` then writes one file beside `dto`, once, with a function that refuses nothing. The
file is yours:

```ts
// src/api/create_order_request_validator.ts
export function validateCreateOrderRequest(value: CreateOrderRequest): readonly DtoIssue[] {
  return value.note?.includes("http") ? [{ path: ["note"], message: "holds a link" }] : [];
}
```

```rust
// src/api/create_order_request_validator.rs
pub(super) fn validate(value: &CreateOrderRequest) -> Result<(), DtoError> {
    match &value.note {
        Some(note) if note.contains("http") => Err(DtoError {
            field: "note".into(),
            reason: "holds a link",
        }),
        _ => Ok(()),
    }
}
```

```go
// api/create_order_request_validator.go
func validateCreateOrderRequest(value CreateOrderRequest) []DtoError {
	if value.Note != nil && strings.Contains(*value.Note, "http") {
		return []DtoError{{Field: "note", Reason: "holds a link"}}
	}
	return nil
}
```

- The generated reader calls it, so no handler can forget to: `parse`, `parseJson`, a framework that
  takes a Standard Schema, `serde`, and `encoding/json` all go through it.
- It runs last. Every field has its type, and each `@check` that the reader makes holds. `check` warns of one that
  no reader makes, such as a comparison with `now` (`DtoCheckNotRead`): that rule goes in the use case.
- An API with several request bodies takes the first DTO that accepts the value. A value one validator refuses can
  still be read as the next DTO, so name each DTO that the rule is for. When none accepts it, the error has the
  faults it has as the closest of them.
- It judges the value and does not change it. Trim or normalize text in the use case.
- It reads no database, no clock and no caller. A rule such as "this address is not taken" is out of date
  by the time the use case runs: put it in the model as `@unique`, or in the use case.
- A reason goes to the client and to logs. Never put a value in one. A marked field is a `Sensitive`, so
  reading it takes an `expose` that a review can find.
- Validate several DTOs by the same rule through a plain function that each validator calls.
- Writing a DTO does not call it.

To stop using one, remove its name from `validate` and delete the file. `check --code` warns of a file that is
left over (`CodeSkeletonLeftOver`), since nothing calls it any more.

## Decide in the use case

With [`skeletons`](./cli-reference.md#the-skeletons), `execute<UseCase>` loads the rows, runs the
transition function and commits. It asks you in one place, in the transaction and after the rows are
loaded:

- **The values function**, where the model leaves a value open. Return the values, or an error of your
  own to refuse the call.
- **`allow`**, where it leaves none. Pass it last to `execute<UseCase>`, which in Rust is
  `execute_<use_case>_if`.

Both see the rows as they are locked, so what you decide on is still true at the commit. A list that you read
yourself through the stores is another matter: the rows found are locked, and a call at the same time can add one. `check
--code` warns of it over PostgreSQL (`CodeReadUnlocked`). State such a rule as a condition of the model. A check in the
handler, before `execute<UseCase>`, reads another transaction's rows.

The comments of the generated code say what each has to keep to. In the values type, a value has the columns
it goes to and the conditions, ranges and formats that refuse the call for it. `execute<UseCase>` has the rules of
the transaction, and `Db` the isolation level.

- Keep the arithmetic in a pure function that the values function calls, and test that function. No run
  of `check --code` calls a values function: one that computes a wrong total passes.
- Cause no effect outside the database there. The transaction can still fail, and in TypeScript and Go
  `transaction` can run the function again after a deadlock.
- An error of your own reaches the handler, which has to map it to an answer. In TypeScript and Rust it is part of
  the call's error type. In Go the call returns an `error`, and no compiler shows a case that you forgot.

### What a lookup leaves out

The rows of a list, such as `holdRows` under `.none(Hold.status == active)`, are the ones a condition of the
model can depend on. The generated stores over a database leave out a row in a state that no condition reads
and from which no use case leads to one that it does, so a parent with many past rows costs no more than one
with none. The doc of the lookup in the domain module names those states.

- Count or read past rows with a statement of your own in the values function.
- Move no row back from such a state by SQL of your own. A call that runs beside it has not locked the row,
  and could commit on a condition that no longer holds.
- A store you wrote may return every row of the parent: the core reads the same answer from it.

## Act outside the transaction

`execute<UseCase>` returns after the commit. What follows depends on what a lost message costs:

- **It may be lost:** act when the result is ok. A crash between the commit and the call loses it.
- **It may not:** model the message as an entity that the use case creates in the same transaction, with
  a use case that a worker runs to mark it handled. The worker can send a message twice, so give the
  receiver an id to drop the second by. An event (`raises`, `triggers`) alone is no queue: the model
  keeps it raised for ever, while a real consumer takes the message once and can lose it.

## Observe and tune

In TypeScript and Go, `Db` is an interface with one method, `transaction`, so a wrapper adds to every use case at
once. A database that fails makes `transaction` throw (TypeScript) or return an error (Go), so count that too:

```ts
const timed = <E>(db: Db<E>, seen: (ms: number, ok: boolean) => void): Db<E> => ({
  transaction: async (body) => {
    const start = performance.now();
    let ok = false;
    try {
      const out = await db.transaction(body);
      ok = out.ok;
      return out;
    } finally {
      seen(performance.now() - start, ok);
    }
  },
});
```

- To name the use case in a log or a trace, wrap the call of `execute<UseCase>`: `Db` does not know
  which one runs. In Rust do this for timing as well: `Db` has only `begin`, which ends before the work starts.
- To add to one store, such as a line in an audit log, wrap the stores that `transaction` hands to its
  body: `body({ ...stores, order: { ...stores.order, update } })`. `stores` itself is generated. In Rust the
  transaction is the stores, so a wrapper is a `Tx` of its own that implements each store trait.
  In TypeScript a store with `.many()` may also have `insertMany` and `updateMany`, which a spread carries along
  and which do not call your `update`: replace them too, or take them out with
  `const { updateMany, ...order } = stores.order`.
- Search the generated code for `SQL cost:`. Each such line names a statement that grows with the table or runs once
  for each row, and that the generated code cannot avoid ([What a call costs](./codegen.md#what-a-call-costs)).
- A column the model does not have, such as `updated_at`, belongs to the database: give it a default or a
  trigger in your migration. The generated statements name their columns and leave it alone.
- An index or a constraint that the model cannot state goes in your migration too. A write that breaks
  it fails as `StoreFailed`, so map the ones a user can cause.
- In Rust a deadlock (`40P01`) comes back as an error: retry the call where you wrap it.

## Test it together

One command says whether the generated code and yours work together:

```sh
rdra-ish check model --code=run
```

It stops at the first of these that fails:

| Step | What it finds |
|---|---|
| The database of the tests | None is there. [`test_database`](./cli-reference.md#the-database-of-the-tests) in the table starts one in Docker |
| The generated files | One is older than the model, or was edited |
| The build | A use case the service lacks, a type that changed |
| The model's calls | A store or a query of yours that moves rows another way than the model does, or runs a call the model refuses |
| The same calls through your handlers, with [`http_test`](./cli-reference.md#the-http-check) in Rust and TypeScript | A handler that swaps or drops a value, calls another use case, answers another status or body, or lets anyone call |
| [The tests of your functions](./cli-reference.md#tests-of-the-values-functions) | A wrong total, time or copied value |

Work on one function at a time:

1. Write the function, with the parameters it needs.
2. Write the test beside it: change the numbers of its rows, make its call code, and say what the store
   must hold.
3. Run the command. For a shorter round, run that test alone with `cargo test`, `go test` or `node --test`.

The run ends with what it did not show: the functions with no test, and the range of numbers the model's calls
hold. What is outside the store is in the list below.

## Before production

`check --code=run` shows that the service moves its rows as the model does, within the bounds it prints.
The rest is yours. Go through this list, and keep what you find as tests of the service:

1. **Ceilings.** Set `[code.ceilings]`. Without it a counter stops at the top of the checked range, 5.
2. **Obligations.** Set `schema` under `[code]` to the file of `export --kind sql`: it and the
   generated stores own what they keep. Give each of the rest an owner, and check that the owner keeps it
   ([Obligations](./codegen.md#obligations)).
3. **Values functions and validators.** Test each with ordinary, boundary and refused input. Use
   unequal numbers and more than one row: with a quantity of 1 a wrong total looks right. The run names the
   functions with no test ([Test it together](#test-it-together)).
4. **The outside.** Start the service with its own entry point and migrations, and call it as a client
   does: a good request, one the DTO refuses, one the model refuses, one by the wrong caller.
5. **Reads.** Call each past its first page.
6. **Concurrency.** Run the calls that compete for a row at the same time, against the database of
   production. The traces run on one thread.
7. **Migrations.** `export --kind sql` writes the schema of the model as it is now. How to get there from
   the tables you have, and what to do with their rows, is yours. An old row that breaks a new rule is
   refused when it is loaded.
8. **Personal data.** Search for `expose` (`Expose` in Go), and for logs of a row (TypeScript prints its values).
9. **CI.** Run `check --code=run` on every change. Its database is `test_database`, or a service of the CI job
   that `TEST_DATABASE_URL` names.

## When the model changes

1. Edit the model, and run `check` and `verify`.
2. Run `codegen --code`. It rewrites the generated files, adds the missing files of yours, and leaves the
   others alone.
3. Build. What you wrote against a type that changed no longer compiles, and that is the list of what to
   change. A rule that moved into the model can now leave your validator.
4. Run `check --code=run`, and the tests you wrote elsewhere.
