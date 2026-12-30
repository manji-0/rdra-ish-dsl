# HTTP check of the lists: the declared reads through the handlers

<!-- derived-from ./http-check.md -->
<!-- constrained-by ../language-reference.md#query-shapes -->

Status: accepted, with every recommendation of the [decisions](#decisions). All three [steps](#steps) are implemented, in Rust, TypeScript and Go:
[the HTTP check](../cli-reference.md#the-http-check) says how to use it, and [what step 1](#what-step-1-settled) and [step 2](#what-step-2-settled) settled what the design left open.

## Summary

The [HTTP check](./http-check.md) sent the calls of the use cases that change rows alone, and no `GET`. In the ticket service
it was tried on, 3 of the 11 APIs are lists, and a handler that forgot a filter, turned the order round or showed
the orders of another member passed.

The model already says what a list holds:

```rdra
reads(ListOrdersApi, Order).by(account_id).order(created_at.desc).page(cursor)
```

`check --code=run` already works out the answer of such a read, to test the generated function of `reads.rs`, `reads.go` or
`reads.ts`. The proposal is to ask the API for the same answer. It needs no change of the language. The second page needs one thing
that the model does not say, the names of the query parameters, and the service can write it in the file that has `send`.

## What the prototype showed

The prototype took the rows and the answers of the generated check of the reads, and sent a `GET` for each through the router of the ticket service
(Rust, axum, sqlx, PostgreSQL), in the process of a test. A person wrote the paths, the parents of the rows and the
function that asks for a page, and corrected the rows that the model forbids. It is not the generator. The `seed` of the harness and the stores in memory were not tried.

| | First page alone | Every page |
|---|---|---|
| Requests to the 3 lists | 9 | 33 |
| Time, with the database set up | under 0.1 s | under 0.1 s |
| Of 3 correct services, reported as wrong | 0 | 0 |
| Of 13 mistakes, found | 10 | 13 |

The mistakes were planted in the handlers one at a time:

| Mistake | First page alone | Every page |
|---|---|---|
| The filter is forgotten: a closed show is listed | found | found |
| The order is turned round | found | found |
| The list is sorted by id | found | found |
| The last item is left out | found | found |
| An empty list is answered 404 | found | found |
| Two fields of an item change places | found | found |
| The parameter of the path is ignored | found | found |
| The orders of another member are shown | found | found |
| A request with no caller is answered 200 | found | found |
| A field of an item is dropped | found | found |
| The answer never names a next page | **not found** | found |
| The place where the page starts is ignored | **not found** | found |
| The next page is said to start at another row | **not found** | found |

Three more results shape the design:

- **The parents have to be there.** One of the correct services looks up the show before it lists its ticket types. On
  the rows of the read alone it answered 404. With the shows stored too, it passed.
- **The rows have to be ones the model allows.** The check of the reads makes a `pending` order with a `paid_at`, which an invariant of the
  model forbids. SQL does not mind. Another of the correct services reads its orders into the states of the domain, whose conversion refuses such a row: it answered 500.
  With `paid_at` null on each order that is not paid, it passed.
- **Not every list takes a page.** The handler of the ticket types has no query parameter, though its read has `.page(cursor)`: it shows the
  first 100. It was checked on that page alone.

The samples say little here. A search of their text finds 7 APIs with `method GET`, none of which has a read with a shape. The ticket service is the
only one tried.

## Design

### Which APIs

An API with the method `GET` and a path gets requests where exactly one `reads` with a shape (`.by`, `.where`, `.order`, `.page`) belongs
to it: its own, or that of the one use case that it `invokes`. Any other is named with the reason, as today. `.range`,
`.count()` and `.sum(..)` are left for [later](#later-steps).

### The rows

They are made as those of the check of the reads are: one that meets everything, others that differ from it in one column, and ties in
the sort. Three things are new:

- A row that a rule of the model forbids is not made: one that the generated conversion of a row into its states refuses, or two that a unique
  rule keeps apart. The generator has both rules, the first to print that conversion and the second for the cases of today. Where a column of the sort then has fewer values, the statement of the run says so.
- Each row has its parents, so that a handler may join them or look one up.
- They are written as the rows of the other cases, and stored by the `seed` of the harness. So the check runs over the stores in memory too, which
  the check of the reads does not.

### The request

| Value | Where it comes from |
|---|---|
| A `.by` column that `maps_field` ties to a parameter of the path | the path |
| Any other `.by` column, such as the account of a session or a filter in the query | `request.left`, by the name of the column. `send` puts it where the service reads it |
| The size and the place of a page | `request.page`, [below](#pages) |

Each list is asked on no rows, by each value of `.by` that has rows and, where the API has an `auth`, with no caller.

### The answer

The status is 200 to 299. The items are the array of the body: the body itself, or the one member that is a list. A body with none or with
several is a fault that says so, unless the response DTO has a `List(..)` that names the member.

An item is compared in the fields that `maps_field` ties to a column, as a response is today. With `.order` the items have to come in that
order. Rows that sort alike have to come by their primary key where the read has a `.page`, since a page cannot start between
them otherwise; without one, in any order. Without `.order` the items are a set.

### Pages

The model has no query parameters. The file that `http_test` names gets one more function:

```rust
/// Whether `send` asks `api` for the page that `request.page` names. The list of any other is
/// checked on its first page alone, which has to hold all of up to 10 rows.
pub fn sends_pages(api: &str) -> bool {
    false
}
```

It is asked for each API, since one service has lists with pages and lists without. The statement of the run names those whose read has a `.page` and that are
checked on the first page alone.

`request.page` has `size`, and `last`, the body of the answer before, none for the first page. `send` makes the query of them:
`?limit=3&after_at=..&after_id=..`. It answers with no response where `last` says that there is no next page, which ends the list. An answer has at most
`size` items. The check asks by pages of one row and of three, so that a page starts at each tie, and stops with a fault where the pages go on
past the rows.

A list whose first page holds fewer than 10 rows by default needs the function to say `true`.

### What step 1 settled

- **The order of nulls and of enums.** Databases differ in it, and the check does not know which one the service has. A row that is listed
  has no null in the sort, and one value of an enum. The run names the sort that the rows do not tell.
- **Rows marked as deleted.** The stores hold none, so the check makes none, and names the condition.
- **A row that a rule forbids** gets another value in the columns of the rule that the read does not name, a null or a value in place of one first.
  The rules are `required`, `forbidden`, `exclusive`, `invariant` and `@check` on one row that read no clock.
- **The parents** have null where a column takes it, the `@default` of an enum, and values unlike each other in the rest. On no rows, the row that the
  request names is there still. A read whose rows have to belong to rows of their own entity gets no request.
- **Times** are of whole seconds, in January 2026. A page that begins between two parts of a second is left to the check of the generated reads.
- **At most 10 rows** are listed, so not every combination of a long sort is among them.

On the ticket service of the prototype the generated check finds the same 10 of the 13 mistakes, and reports none of the 3 correct services.

### What step 2 settled

- **The end of a list** is a value, `HttpResponse::end()`, and not the lack of one: `send` keeps its type, so the files that services have go on
  compiling. A page of no items ends a list too, which is all that a service with an offset and no word of a next page can say.
- **An offset.** `request.page` has `skip` beside `size` and `last`.
- **A file with no `sends_pages`** is one from before. `codegen --code` looks for the function in the file, and writes a probe that calls it only where it is there.
- **The page the service shows by itself** is still asked for first. It has to begin the list, and may be shorter where the further pages are asked for.

On the ticket service the generated check then finds each of the 13 mistakes, and reports none of the 3 correct services.

## What it does not show

- A query parameter with a value that the service has to refuse, such as a broken cursor or a size of -1.
- How the database sorts text. The names in the rows sort alike in every collation.
- A list whose filter the model does not declare. A `reads` with no shape says which entity is read, and not which rows.

## Steps

Each step is a pull request that is useful by itself, and plants its mistakes in a service in a test.

1. Done. Rust: the first page, the filter, the order, the fields and the caller. It finds 10 of the 13 mistakes.
2. Done. Rust: the pages, for the other three.
3. Done. TypeScript and Go, with the same cases and the same reports. A list ends with `httpEnd` in TypeScript, and with the error `ErrHttpEnd` in Go.

## Later steps

- `.range`, `.count()` and `.sum(..)`: the values go through `request.left`; the shape of the answer needs a declaration.
- One row by its key, `GET /orders/{id}`.
- Query parameters in the DSL, which would write the query of a page and check that a broken one is refused.

## Decisions

1. **Use the declared reads, with no new syntax?** Recommended: yes. The three lists of the ticket service were checked as they stand.
2. **Take the one array of the body as the list, or ask for a `List(..)` in the response DTO?** Recommended: take it, and prefer the `List(..)` where there
   is one. This guesses from the shape, where the HTTP check declined to guess from equal names. The guess is a smaller one: a body with one array has one candidate, and
   any other body is a fault that says what to declare. Asking is the stricter choice. It would also make the OpenAPI export right, which gives the DTO of
   one item as the body of such a list today, while the ticket service answers `{"items": [..], "next": ..}`. It leaves each list unchecked until its model changes.
3. **Let `send` write the query of a page, and not the DSL?** Recommended: yes. It costs a few lines in one file of the service. Syntax for
   query parameters is a larger design, and nothing here is in its way.
4. **Stop after the first page, or do every step?** Recommended: every step, in the order above. The first finds most mistakes, and the pages are
   where a cursor goes wrong without anybody seeing it.
