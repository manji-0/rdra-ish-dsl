# Changelog

## Unreleased

### Added

- **One call can change every matching row of a parent.** `updates(CancelOrder, OrderLine).each(Order)` makes the use
  case one step on the order and on all its lines that the `transitions` apply to, so a rule such as "no line of a
  cancelled order is held" is no longer broken between two lines. Conditions are asked of each line, an
  amount of each can be added to a row they name, and `check`, `verify` and its proof, and TLC read the same step.
  What it cannot do yet is the error `UnsupportedEach`
  ([Every matching row in one call](docs/language-reference.md#every-matching-row-in-one-call-each)). `codegen` writes it in
  Rust, TypeScript and Go as one function over the lines; `execute_cancel_order` takes the order's id, locks the lines and
  stores them in one transaction, and the traces and the property tests call it
  ([A call on every matching row](docs/codegen.md#a-call-on-every-matching-row)).

- **One call can change two rows of one entity, each by its role.** `updates(Settle, Account).role(debit)` beside
  `updates(Settle, Account).role(credit)` moves an amount between two accounts in one step, and
  `updates(ChangePrice, Price).role(replaces)` ends the old price as the new one is made. The role is that of a `relate`
  key, and goes on each `sets` and `transitions` of the row. Two roles never name one row. What it cannot do yet is the
  error `UnsupportedRole` ([Rows by their role](docs/language-reference.md#rows-by-their-role-role)). `codegen` writes it in
  Rust, TypeScript and Go as one function with an argument for each row; `execute_settle` takes the transfer's id, reads both
  accounts' ids from it, and locks the accounts in the order of their ids
  ([A call on rows by their role](docs/codegen.md#a-call-on-rows-by-their-role)).

- **A rule can add up and count rows.** `required(Order, total == sum(OrderLine.amount))` holds a stored total to its
  lines, and `required(Course, count(Enrolment, status == active) <= capacity)` compares a count with a column.
  `holds` takes them too, so `PostEntry` can ask that the debits equal the credits. `check`, `verify` and TLC decide them,
  and `verify` proves one for any number of rows where each call changes the total by the rows it writes.
  `codegen` writes such a condition in Rust, TypeScript and Go over a list of the rows; `execute_enrol` locks the course
  before it counts, so two calls for the last seat do not both pass
  ([Totals](docs/language-reference.md#totals-sum-and-count), [A condition on a total](docs/codegen.md#a-condition-on-a-total)).

### Fixed

- **The HTTP check no longer fails a correct service whose model writes `now`.** A request after a call that wrote a time
  (`sets(Close, Ticket.closed_at == now)`) started from a row with `+` in place of that time, and the run ended with
  `"+" is no value of DateTime`. The row now holds the time of the traces, told from the time of the request, and calls
  that a condition on that time decides are sent too. Run `codegen --code` again to write the cases.

## v7.0.0 - 2027-01-01

This is a major release. A run explores the numbers a model names, so a rule about 500 is checked at 499, 500
and 501, and it warns where it may have missed one. Conditions and `sets` read calculated numbers and dates, and a `@version`
column can refuse an update made from an old screen. `codegen` also writes the DTO readers and the routes of the APIs,
stores over `sqlx`, `sqlc` and `reylo`, and a test that sends the model's traces through the HTTP handlers of a service
(all experimental). Some models that loaded or passed now fail; the upgrade guide lists what to change.

### Upgrading from v6.0.0

Of the 49 v6.0.0 samples, 47 keep the verdict of their `// expect` headers. clinic-ops has two use cases that create and
update one entity, and partial_scope expected an error that is gone.

**Models that no longer load**

| Model | Now | Fix |
|---|---|---|
| A use case, or an API, that `creates` and `updates` one entity, or `updates` and `deletes` it | `ConflictingEffects` (the update was dropped) | Drop the `updates` where the lines mean one row; split the use case where they mean two |
| A comparison of a column with itself on one row: `holds(Same, OrgUnit.structure_id == OrgUnit.structure_id)` | `UnsupportedComparison` (it guarded nothing) | Compare two rows by their roles |

**Verdicts that can change**

| Change | Affects | Migrate |
|---|---|---|
| The numbers a model names, their neighbours and what the steps make of them are explored | A rule that passed because no run held a number past `0..5` can fail, with the steps that break it | Guard the use case, or correct the rule |
| A rule that holds where the run lacks a number that may break it is the warning `AtBound_<name>` | `verify --deny-undecided` fails; the exit code is 0 without it | Put a number below 5 in place of the constant to see what the rule does. A rule `verify` proves gets no warning ([Constants of the model](docs/state-derivation.md#constants-of-the-model)) |
| A use case that writes one entity through two APIs works on one row | A model that means two rows, such as a transfer | One use case for each row |
| A created row is no longer linked back from the parent it updates | A model that relied on the link | `links(Place, Listing, Bid).role(top)` |
| `deletes` of an entity with a `@soft_delete` column marks the row; it removes it where the use case writes the mark itself | `DanglingKey_*` can be new | [Deleting a parent](docs/language-reference.md#deleting-a-parent) |

**Exports and databases**

| Change | Migrate |
|---|---|
| PostgreSQL has `BIGINT` for an `Int` | `ALTER TABLE "<Table>" ALTER COLUMN "<column>" TYPE BIGINT`, together with the new `sqlx` stores |
| A `Money` or `Decimal` is a `string` in OpenAPI and JSON Schema | Generate the clients again |
| Among the rows of an entity with `@soft_delete`, keys and `.at_most(1, ..)` hold for the live ones | Replace the constraints in a database you have |

**Generated code**

Run `codegen --code` again. `check --code=build` then names each use case of the service still to change.

| Language | Change | Migrate |
|---|---|---|
| All | A function calculates the `@derived` columns it took from its caller | Drop the argument, or the field of the values function |
| All | `Date` and `DateTime` refuse the year 0000, times outside the years 1 to 9999 in UTC, and offsets of 16 hours or more | None, unless a service passes one |
| All | A lookup of a row's children leaves out those no condition can depend on | Count past rows with a statement of your own |
| Rust | `NotEnabled` has a field `conditions` | `NotEnabled::new("Place")` |
| Rust | `source()` of `StoreFailed` is `None` in a model with a `@personal` or `@secret` column | Read the `cause` field |
| All | A store may not refuse a key over several columns for good once its row was deleted | Drop that check from `insert`, unless the entity has a `@soft_delete` column |

### Breaking

- A run explores the numbers the model names beside `0..5`. `fee >= 500` or `sets(UC, E.fee == 500)`, which was the error
  `IntLiteralOutOfBounds`, gives the column 499, 500 and 501; a `@default` past the range gives itself, and a
  `@range(10..30)` 10, 11 and 30 in place of the numbers 0 to 5 it can never hold. Columns that a copy, a comparison or a sum
  joins share them, and so do a `@derived` column and the ones it is worked out from; the constants of any other column take no room from them ([Constants of the model](docs/state-derivation.md#constants-of-the-model)). Columns that are compared
  with each other have more numbers beside a constant, so that `second > 500, top > second` has a 501 and a 502. What the
  steps make of the numbers written is held too, up to 64 of them: 300 + 250 is a 550, and `+ 1` from 0 reaches a 20. The numbers print as `Int 0..5, 499..501`.
  A model that names a 5, the top of the range, gets a 6 too, so a rule `qty > 5` that passed can now
  fail, with the step that breaks it. A model whose numbers are all below 5 gives what it gave. The error stays for
  a number below 0, one past 2147483647, and one an arithmetic `@derived` column cannot be.
- A finding that something is never reached is the warning `at the bound` where a count stops before a
  constant: `+ 1` from 0 does not reach a 500 in `0..5`. It names the column and the
  `--int-range-max` that decides it.
- A rule, an assertion or a property that holds where the run lacks a number that may break it is the warning `AtBound_<name>`: a sum
  such as a total of chosen amounts against 500, columns of several rows compared past a constant, or a model that names more numbers than a run holds
  with the ones beside each. The exit status stays 0; `verify --deny-undecided` fails, and `verify --format json` gives the check an `at_bound`.
- `proved:` lines say `every --int-range-max from 1` where they said from the greatest literal, since each range holds the literals.
- `check`, the generators and the language server no longer stop at `--max-patterns`: they list no rows, so the error
  `PatternCapReached` of an entity is gone, and `check --max-patterns` is accepted and does nothing. `states` ends the list
  there with the warning `RowsCut`, marks it `truncated` as before, and says of the model what `check` says; it exits 0
  where only the list was cut.
- `check --code=run` fails on a store written by hand that refuses a key over several columns for good once its row was deleted. It asked
  for that refusal. Drop the check for deleted ids from `insert` of such an entity, unless it has a `@soft_delete` column.
- A use case that updates or deletes one entity through two APIs works on one row: the later API goes on with
  the row the earlier one wrote, and the use case's `sets`, `transitions` and `chooses` apply to it once. `verify` took
  another row for the later API, so at one instance it warned that the step can never run, and the
  generated code ran a line in both steps. The results of such a model change. A model that means
  two rows, such as a transfer between two accounts, needs one use case for each
  ([Runs of a split use case](docs/state-derivation.md#runs)).
- A use case that `creates` and `updates` one entity, or `updates` and `deletes` it, is the error
  `ConflictingEffects`, as one that creates and deletes it already was; so is an API with two such
  lines. `check` and `verify` kept the create, or the delete, and dropped the update without a
  word, so a use case meant to end one row and open another never touched the first. Drop the
  `updates` where the lines mean one row (a `sets` on a created row needs none), or split the use
  case where they mean two.
- A rule, condition or property that compares a column with itself on one row
  (`holds(SameStructure, OrgUnit.structure_id == OrgUnit.structure_id)`) is the error
  `UnsupportedComparison`. `==` held on every row and `!=` on none, so a condition meant to
  compare two rows guarded nothing and `check` passed.
- `export --kind openapi` and `json-schema` write a `Money` or a `Decimal` as a `string` of `format`
  `decimal` with a `pattern`, such as `"1200.50"`, and its default as text. They said `number`, which
  most readers take as a binary float, while the generated code reads and writes text. A client
  generated from the export gets a string where it had a number.
- `export --kind sql` writes an `Int` as `BIGINT` for PostgreSQL. It was `INTEGER`, 32 bits, while the
  generated code and OpenAPI take 64, so an id past 2147483647 in a request ended as an error of the
  database. The generated stores read and write 64 bits, and `no_overlap` uses `int8range`. Move a
  database you have with `ALTER TABLE "<Table>" ALTER COLUMN "<column>" TYPE BIGINT` for each `Int`
  column and each key to one. Drop a `@derived` column that reads one first, and add it again after.
  The `sqlx` stores read a column of their own width alone, so move the database and deploy the new
  stores together.
- A generated domain function computes the `@derived` columns it took from its caller: an arithmetic one
  (`@derived(total - discount)`), and one that reads an input, two columns, a column with `@null` or another derived
  column. It rounds an amount and reads a null as a database does, and returns `InvalidArgument` for a number the
  column does not hold ([Derived columns](docs/codegen.md#derived-columns)). The function has one parameter less for
  each such column, and a values function of `skeletons` one field less: drop the argument, or the field, where your
  code gives it.
- `export --kind sql` writes `NOT NULL` on a `@derived` column without `@null` whose expression is never null, as on
  any other column. A tool that reads the types of the database, such as `sqlx` or `reylo`, took it for one that can
  be null. One that reads `now`, which the database does not compute, has it too, so an `INSERT` has to
  give it. A table you have works as it is; `ALTER TABLE "<Table>" ALTER COLUMN "<column>" SET NOT NULL` gives it the
  same declaration in PostgreSQL.
- The `Date` and `DateTime` of the generated code refuse the year 0000, and `DateTime` an offset of 16
  hours or more. PostgreSQL refuses both. `DateTime` also refuses a time that is outside the years 1 to
  9999 in UTC, such as `9999-12-31T23:59:59-05:00`: a store could write its row and not read it again.
  It takes at most nine digits of a second. PostgreSQL refused a longer text, so a request with 200 digits
  passed the reader of its body and ended as `StoreFailed`.
- `deletes` of an entity with a `@soft_delete` column marks the row in the generated stores, as the language
  reference says: it sets a `Bool` to true, and a nullable `Date` or `DateTime` to the time of the database. They ran
  `DELETE`, so the row was lost, or a child that named it failed the call with `StoreFailed`, and nothing in
  `check` or `verify` said so. A marked row is not there for any store method. A 1:1 key, a junction pair and an
  `.at_most(1, ..)` rule hold among the live rows of such an entity in `export --kind sql`, so a new row can take the
  key: replace the constraint in a database you have. Rows deleted before stay deleted.
- Where a use case writes the `@soft_delete` column itself (`sets(Trash, Draft.trashed_at == present)`), or the
  column can hold no mark, `deletes` removes the row, as the stores did. `verify` now holds such a delete back while
  a child names the row, and checks `DanglingKey_*`, as for any other delete that a key can reject
  ([Deleting a parent](docs/language-reference.md#deleting-a-parent)).
- `stores` over PostgreSQL refuses two columns of an entity that agree in their first 63 bytes, and `sqlx`, `sqlc`
  and `reylo` any column over 63 bytes. PostgreSQL cuts the name there: the Rust stores failed on each read,
  and `sqlc generate` or the Go build failed.
- A use case that creates a row and updates its parent no longer links the parent back to the new row, where the
  parent has a key of its own to that entity. With `Bid` to `Listing` and `Listing` to its winning
  `Bid`, the first bid became the winning one with no `links` line, no second bid could be made, and `verify`
  passed a rule that a listing has at most one bid. A model that relied on it writes
  `links(Place, Listing, Bid).role(top)` ([Relinking](docs/state-derivation.md#actions)).
- In a model with a `@personal` or `@secret` column, `source()` of the Rust `StoreFailed` returns `None`, since the error
  below it can print the row. Read the `cause` field where your code looks for the database's error.
- In Rust the `NotEnabled` of the generated code has a field `conditions`, so `NotEnabled { usecase: "Place" }` in
  a service you write does not compile. Write `NotEnabled::new("Place")`. The field is optional in TypeScript, and
  empty in Go where a literal names only `UseCase`.

- The generated stores over a database leave out of a lookup of a row's children the ones no condition of the
  model can depend on: those in a state that no condition reads and from which no use case leads to one that it
  does, such as the `released` holds of a room under `.none(Hold.status == active)`. Each call read and locked every
  past row of the parent: with 100,000 of them a call took about 120 ms and wrote 7 MB of WAL. `values` and `allow` get
  the shorter list, so count past rows with a statement of your own. SQL of your own must not take a row back from
  such a state. A store you wrote may go on returning every row
  ([What a lookup leaves out](docs/extending-generated-code.md#what-a-lookup-leaves-out)).

### Added

- A condition can refuse an update made from an older version of a row: `holds(Fresh, Doc.version == given(Doc.version))`
  on a `@version` column. The generated function takes the version its caller last saw as an argument, beside the
  row's id (`rename(db, { doc, docVersion })`), and returns `Rejected` when the row has another. Pass the version the
  request carries: that of a row read again for the call always fits, which the generated comments say. The conformance traces call the service with an old version too, and
  `codegen --replay` counts the versions. `lint` names the use cases that update such a row without
  it (`version-unchecked`). Where the use case creates the row or `chooses` its version, or the condition picks an arm or a
  value, it is an error (`SeenVersionMisused`).
- Rules, conditions and properties read an arithmetic `@derived` column. With
  `amount: Int @derived(qty * price)`, `forbidden(Order, amount > 24)` and
  `holds(Within, Order.amount <= Customer.limit)` are checked by the native checker, TLC and z3, and
  the generated functions check the condition on the row's column. The value is the true one past
  `--int-range-max`, and null while an operand is
  ([Derived numbers](docs/language-reference.md#derived-numbers)). These reads were the error
  `DerivedColumnRead`, which is left for an expression that reads a key, whose value can pass
  2147483647, or that holds more than 64 operations.
- `sets` reads an arithmetic `@derived` column: `sets(PlaceOrder, OrderLine.charged == OrderLine.amount)` keeps
  the number, and `sets(PlaceOrder, Account.balance == Account.balance - OrderLine.amount)` moves a column by it, for
  each row of a `.many()` too. The use case does not run where the column written cannot hold the result. The generated
  functions of all three languages calculate the number once and refuse such a call. Both lines were the errors
  `SetsCopyMismatch` and `SetsOffsetUnsupported`, which are left for an expression that can be null where the
  target is not, and one that reads no column
  ([Derived numbers](docs/language-reference.md#derived-numbers)).
- `sets` writes the current time, and a date moved by a length of time: `sets(Open, Ticket.due_at == now + hours(4))`,
  `sets(Renew, Subscription.ends_on == Subscription.ends_on + days(30))`,
  `sets(Bill, Invoice.due_on == Subscription.ends_on - days(14))`. The lengths are `days(n)`, `hours(n)` and
  `minutes(n)`, and `.when(Cond)` picks one per row. The generated functions of all three languages take the current
  time and calculate the date themselves. `check` and `verify` turn the lengths of the dates that rules read into marks of their clock, and
  `verify` prints which: `clock: 4 hours = 1 mark, 8 hours = 2 marks`. Two warnings say where the clock says less than the
  model: `ClockTooShort`, and `MovedDateOrderOnly` where the lengths lie too far apart to keep their ratio
  ([Dates and lengths of time](docs/language-reference.md#dates-and-lengths-of-time)).
- `@derived` gives a `Date` or `DateTime` column another date moved by a length of time:
  `return_by: DateTime @derived(delivered_at + days(30))`. Rules, conditions and `sets` read it, the generated functions
  calculate it, and PostgreSQL has it as a generated column. SQLite has a `Date` so, and stores the `DateTime` that the
  function writes ([Derived dates](docs/language-reference.md#derived-dates)).
- The generated functions compare `now` with a date the function itself computes, such as `due_at == now + hours(4)` on
  a new row under a condition on `due_at`. Such a use case had no function.
- A use case gets its function where a sum on the row it creates reads another sum (`total == net + tax` beside
  `grand == total + fee`), and where a condition reads a `@derived` number of a row it creates or
  changes. They were checked, and the output named the use case under `Use cases with no function`.
- `http_test = "../tests/support/http.rs"` in `[code.rust]`, `http.ts` in `[code.ts]`, or `../service/http_test.go` in `[code.go]`: `check --code=run` sends the calls of the model's traces
  through the HTTP handlers of the service, in the process of the test, and compares the status, the rows and the body
  with the model. It tries each API that has an `auth` without a caller too. The traces called the functions of the use cases alone, so a handler that swapped two values, dropped one or
  answered 200 for a refused call passed. A use case with `creates(..).many()` gets requests with several items in their list, whose quantities differ. `codegen --code` writes the file once, with the function that gives a request to
  the router, and names the `maps_field` lines an API lacks to be called
  ([The HTTP check](docs/cli-reference.md#the-http-check)). A service that refuses every call the model runs
  of an API, or every one with several items, gets the warning `CodeHttpNeverRan`. The check asks a `GET` API with a
  [declared read](docs/language-reference.md#query-shapes) for its list too, so one that forgets a filter, sorts the other way or shows the orders of
  another member fails. It asks for the further pages where `sends_pages` (`sendsPages`, `httpSendsPages`) in the file says that `send` puts `request.page` in the query; the first page of any other has to hold 10 rows. `request.left` has the columns of `.by` that the path does
  not, by their own names: have `send` put them in the request.
- `check --code=run` runs the tests of your values functions (`value_tests`) after the model's traces, so one
  command tests the generated code with your values functions. A wrong total is the error `CodeServiceTest`; the
  traces, which hold the values themselves, passed it. The coverage statement names the functions with no test,
  also where the tests of a file are skipped or never name the function.
- The `dto` file has the answer to the error of any use case, a status, a code and a text: `apiRefusal` in TypeScript,
  `ApiFailure::refusal` in Rust and `ApiRefusalOf` in Go. A service wrote that table by hand, in Rust once for each use
  case, whose errors are types of their own; `ApiFailure` takes them all by `?`. The text never holds the id of a row or
  what the store said ([The DTOs of an API](docs/codegen.md#the-dtos-of-an-api)). `codegen` refuses a DTO with a name the file
  takes now: `ApiRefusal`, `ApiFailure` in TypeScript and Rust, `ApiRefusalOf` in Go.
- `test_database = "postgres:17"` in a `[code.<lang>]` table: `check --code=run` starts that server in Docker for
  the tests and removes it, also after Ctrl-C. Without it and without `TEST_DATABASE_URL`, the check ends with `CodeTestDatabase` in
  seconds; it was a panic after the traces and the build.
- The comments of generated code say what the functions you write have to keep to. Each open value names the
  conditions, ranges and formats that refuse the call for it (`Checked by UnderMost (At most what the house takes)`).
  `execute<UseCase>` says what a values function or an `allow` must not do, and `Db` and the PostgreSQL `db` file
  when `READ COMMITTED` is enough and when the service needs `SERIALIZABLE`. The skeleton of a store
  says when it needs `hold`: where a condition depends on rows that are not there, and a member of it takes a weaker lock
  than `FOR UPDATE`. Run `codegen --code` for the comments of the
  domain module; files written once stay as they are.
- `check --code` warns of a list that a values function or an `allow` reads by itself and that no lock keeps new rows
  out of (`CodeReadUnlocked`), with generated stores over PostgreSQL. What the model's conditions read is locked, and a list
  read beside them was not: two calls at the same time could both decide on a row the other was adding.
- A DTO field can hold a list of another DTO: `lines: List(OrderLineRequest, 1..50)`. The OpenAPI and JSON Schema
  exports write an `array`, and the readers of `dto` in TypeScript, Rust and Go check the number of items and each
  item. An error says which one is wrong (`lines[2].qty`). `DtoIssue.path` in TypeScript can hold a number, and `DtoError.field` in Rust is a
  `Cow<'static, str>`, so a validator writes `field: "note".into()`. A request with lines could not be modelled
  ([API contracts](docs/language-reference.md#api-contracts)).
- `maps_field(ViewOrderApi.order_id, Order.id)` gives the `{order_id}` of an API's path the type of a column:
  `integer` in the OpenAPI export, and `OrderId` in the path parameters `dto` generates, which refuse `/orders/abc`.
  They were text.
- The `dto` file has the routes of the model's APIs: `apiRoutes` in TypeScript, `api_routes` in Rust and
  `ApiRoutes` in Go take `ApiHandlers`, one handler for each API with a `method` and a `path`, and return each with
  its method and path. A service that leaves an API out does not compile. `check --code` warns
  `CodeRoutesUnchecked` when the service does not call the function. A DTO or API named `ApiHandlers`,
  `ApiRoute` or `ApiRoutes` now collides with them.
- `check --code`: generated files own the obligations they keep, so `[code.obligations]` lists only the
  rest. `schema` under `[code]` names the file of `export --kind sql` the database is made from. It owns
  every key, unique constraint, `CHECK` and computed column in it, and the check fails with
  `CodeSchemaStale` when the model asks for a line it lacks. The generated stores own
  `OneTransaction`, `CompleteRows_*`, and, where every use case has a generated function,
  `RuleChecks` and the `[checked]` rules.
- A condition that follows keys down through several tables (`.along(Member, Session, Grant)`) runs at most two SQL
  statements a table in the generated service over PostgreSQL. It ran two for each row found: a lookup below it and a
  lock. A member with 20 sessions, a grant and a token in each, took 84 and takes 8. The store types have optional
  members for it, `by<Column>Many` and `holdMany`; a store of your own without them works as before
  ([members on several rows](docs/cli-reference.md#members-on-several-rows)).
- The comment of a generated `execute<UseCase>` says in a line that starts with `SQL cost:` where the call reads or locks
  a whole table, or runs a statement for each row of a list, and names the rows and the column
  ([What a call costs](docs/codegen.md#what-a-call-costs)).
- `check --code=build` with `stores = "reylo"` reports `CodeReyloEmpty` where npm installed `reylo` 0.0.0, a
  placeholder that it picks on a Node older than 24. The type check said only that its `package.json`
  declares no content mapper. The setup steps now name the version to install.
- A dispatcher's `NotEnabled` names the conditions that the states of the rows break: `conditions` holds a `Rejected`
  (`condition`, `label`, `site`) for each. An order from a closed shop and one of an unverified customer were refused
  alike, with no reason. The kind stays `NotEnabled`, so traces and HTTP statuses do not change
  ([The dispatchers](docs/codegen.md#transition-functions-dispatchers-and-contracts)).
- `.below(col)` and `.above(col)` after `.has`, `.none` or a count in `holds` count the other rows of the entity with a
  lower or a higher value: `holds(First, Entry.status == waiting).none(Entry.status == waiting).same(queue_id).below(ticket)`
  lets a call take only the first in its queue. "No other row is lower" had no form. They take an `Int`,
  `Money`, `Decimal`, `Date` or `DateTime` column, and `check`, `verify`, TLA+, z3 and the generated TypeScript, Rust
  and Go read them ([Conditions](docs/language-reference.md#conditions)).
- `sets(PlaceOrder, Order.total == Order.total + OrderLine.amount)` works on an order the use case creates, where
  `total` has a `@default` to start from. It was the error `OffsetOnCreatedRow`, so an order could not hold the
  total of its lines. With `creates(PlaceOrder, OrderLine).many()` each line adds its own, a condition such as
  `Order.total <= Customer.credit` refuses the whole call at the line that passes it, and `executePlaceOrder` returns
  the order with the last total. `check`, `verify`, TLA+, z3 and the generated TypeScript, Rust and Go read it
  ([Adding to a column](docs/language-reference.md#adding-to-a-column)).
- `given(Entity.column)` in a comparison of `holds` is the value the caller gives a column that the use case
  updates: `holds(Higher, given(Listing.price) > Listing.price)`. A condition reads such a row as it was before
  the step, so nothing could limit a price, a quantity or a time given on an update. `check`, `verify`, TLA+ and z3
  read it, and the generated TypeScript, Rust and Go return `Rejected` for a value outside
  ([The value a caller gives](docs/language-reference.md#the-value-a-caller-gives-given)).
- The `rdra-ish-review` skill can have a second agent try to refute the findings that no command
  printed, by running a copy of the model. It does so when the user asks, or when a wrong rule would
  cost money, open access, or expose or lose personal data.
- `sets(IssueInvoice, Invoice.total == Invoice.net + Invoice.tax)`: one `Int` column plus or minus
  another, left in a third, also on a row the use case creates. It was the error
  `SetsOffsetUnsupported`. Each column is read as a copy's source is: an existing row before the step, a
  created one as the step leaves it. `verify`, TLA+, z3 and the generated TypeScript, Rust and Go
  read it, and the use case does not run where the result leaves the Int range
  ([Adding to a column](docs/language-reference.md#adding-to-a-column)).
- `value_tests = true` in `[code.<lang>]` writes a test beside each values function of `skeletons`, once: the rows and
  the calls of a trace, up to what the call must store, which you write. `check --code=run` calls no values
  function, so one that computes a wrong total passes it
  ([Tests of the values functions](docs/cli-reference.md#tests-of-the-values-functions)). Experimental.
- `@range(1..100)` on an `Int`, `Money` or `Decimal`, and `String(1..50)` beside `String(50)`, say which values a
  column or a DTO field holds ([Value conditions](docs/language-reference.md#value-conditions)). The generated DTO
  readers refuse a value outside, the SQL export writes a `CHECK`, and `openapi` and `json-schema` write `minimum`,
  `maximum`, `minLength` and `maxLength`. A DTO field that `maps_field` ties to a column takes the column's
  condition, `String(n)` included.
  Generated stores and `@generated(identity)` number new rows from the first number of the range. A default the
  condition refuses is an error, such as `String(20) @default(uuid())`. `check` and `verify` keep a number column in
  its range, and a generated domain function returns `Rejected` (`Range_<E>_<col>`, `Length_<E>_<col>`) for a write
  outside; such a column needs no key in `[code.ceilings]`.
- `@format(email)` on a `String` says that a column or a DTO field holds an email address, as `<input type="email">`
  takes it. The generated DTO readers and domain functions (`Format_<E>_<col>`) refuse other text, PostgreSQL holds it
  with a `CHECK`, and `openapi` and `json-schema` write `format: email`. A DTO field takes the format of the column it
  maps to.
- `@format(uuid)`, `@format(guid)`, `@format(ulid)` and `@format(base64)`, held as `@format(email)` is
  ([Text formats](docs/language-reference.md#text-formats)). The generated checks read the text once, with no library. The
  generated stores give a new row a UUID or a ULID where its key has the format or is `@generated(uuid)` or
  `@generated(ulid)`; a `@generated(ulid)` key got a UUID, or a number. The Go check of an email address no longer runs a
  regular expression.
- A `sets` that copies between two columns whose ranges, lengths or formats no value meets together, such as
  `String(4..8)` to `String(12..*)`, is the error `CopyOutsideCondition`.
- The SQL export ends the name of a constraint or an index longer than 63 bytes in a hash. PostgreSQL cut two such
  names to one, and refused the table.
- The SQL export for SQLite holds a `String(n)` to its length with a `CHECK`; SQLite ignores the `n` of `VARCHAR(n)`.
- `validate = ["CreateOrderRequest"]` beside `dto` in `[code.<lang>]` lets a service add a validator of its own
  to the reader of a DTO, in a file that `codegen --code` writes once. A new guide,
  [From Generated Code to a Production Service](docs/extending-generated-code.md), says where such code and the
  rest of a service goes. Experimental.
- A `@check` on a DTO field is held by the readers `dto` generates in TypeScript, Rust and Go: a request that
  breaks `last_on: Date @check(last_on >= first_on)` is refused, naming `last_on`. It loaded and did nothing. The
  warning `DtoCheckNotRead` names one no reader can decide, such as a comparison with `now`.
- `export --kind openapi` writes `maxLength` for a `String(n)`, as `json-schema` does, and the text of a
  `@check` in `x-rdra-ish-check-constraints`.
- `dto = "<file>"` in `[code.ts]`, `[code.rust]` and `[code.go]` generates what reads and writes the
  DTOs of the model's APIs as JSON, and each operation's method, path and DTOs
  ([The DTOs of an API](docs/codegen.md#the-dtos-of-an-api)). A value read has passed `String(n)`,
  `Decimal(p, s)`, dates and value sets, has the id types `maps_field` gives, and wraps its marked
  fields. TypeScript needs no library and is a Standard Schema, Rust needs `serde`, and Go needs
  1.27 for `encoding/json/v2`. Experimental.
- `stores = "sqlx"` with `dialect = "postgres"` or `"sqlite"` in `[code.rust]` generates the stores of an
  `async = true` service over a database, which `stores` had only in memory. Each statement is a file in
  `sql/queries`, and a row is read into a struct that is checked before it becomes the row of `domain`
  ([Generated stores](docs/cli-reference.md#generated-stores)). Experimental, as `stores` is.
- `stores` of `[code.<lang>]` generates the stores of an entity with a `@derived` column over
  PostgreSQL and SQLite, which it refused. The database computes the column
  ([Generated stores](docs/cli-reference.md#generated-stores)).
- With `stores = "sqlx"`, `codegen --code` writes `reads.rs`: an async function for each declared read
  (`reads(ListOrders, Order).by(customer_id).order(created_at.desc).page(cursor)`), with a struct of what it
  reads by and the rows of `domain`, or the columns an API's response maps. A page by cursor says where the
  next one begins ([Generated stores](docs/cli-reference.md#generated-stores)).
- `stores = "sqlc"` with `dialect = "postgres"` or `"sqlite"` in `[code.go]` generates the stores and the
  declared reads (`reads.go`) over the Go code [`sqlc`](https://sqlc.dev) makes. `codegen --code` writes
  the schema, the queries and `sqlc.yaml`; run `sqlc generate` beside them. `check --code` reports a
  statement whose Go code is missing or of an older text as `CodeSqlcStale`
  ([Generated stores](docs/cli-reference.md#generated-stores)). Experimental, as `stores` is.
- `stores = "reylo"` with `dialect = "postgres"` or `"sqlite"` in `[code.ts]` generates the stores and the
  declared reads (`reads.ts`) over `.sql` files that TypeScript 7.1 imports by the content mapper
  [`reylo`](https://reylo.dev), with the types a development database gives them. `check --code` reports the
  statements it refuses as `CodeSqlUntyped`
  ([Generated stores](docs/cli-reference.md#generated-stores)). Experimental, as `stores` is.
- `sqlx_checked = true` beside `stores = "sqlx"` has the macros of `sqlx` compare each statement with a
  database when the crate compiles, so a table that drifted from the model stops the build. `check --code`
  reports it as `CodeSqlUntyped`
  ([Check the statements when the crate compiles](docs/cli-reference.md#check-the-statements-when-the-crate-compiles)).
  Experimental, as `stores` is.
- `check --code=run` calls the functions of the declared reads (`reads.rs`, `reads.go`, `reads.ts`) in the test
  database, on rows made for each, and compares the answers with the model's: conditions, sort, pages,
  counts and sums, and rows that are deleted or of another tenant
  ([Generated stores](docs/cli-reference.md#generated-stores)).
- `holds(NotFollowing, Follow).none(Follow).same(follower_id, followee_id)`: no other row of the
  entity holds the same values in these columns. It is the guard of `@unique(follower_id,
  followee_id)`, which no condition could state when both keys name one entity. `.has` and the
  counts take `.same` too ([Conditions](docs/language-reference.md#conditions)). The sample
  `samples/patterns/follow_graph.rdra` shows it.
- `codegen` prints a function for a use case that creates a row and `links` it to a parent. It left
  the use case to the service before.
- `sets(PlaceOrder, Product.stock == Product.stock - OrderLine.qty)`: the amount added to a column,
  or taken from it, can be an `Int` column of another row, also one the use case creates. `verify`,
  TLA+, z3 and the generated TypeScript, Rust and Go read it. The use case does not run where the
  result leaves the Int range, and the generated function returns `Rejected`
  ([Adding to a column](docs/language-reference.md#adding-to-a-column)).
- `creates(PlaceOrder, OrderLine).many()` beside `updates(PlaceOrder, Product)`: each line updates
  the product it has a key to. It was the error `UnsupportedMany`. A line that is refused, such as
  one the stock does not cover, refuses the whole call. In `verify` another use case can write the
  product between two lines, so a finding can be a state no call in one transaction gives; no
  state is missed ([Calls of several rows](docs/state-derivation.md#several-rows)). The sample
  `samples/formal-verification/order_stock.rdra` shows both.
- `codegen --pbt` and `codegen --replay` cover a model whose entity has a primary key over several
  columns, as a junction table's, in TypeScript, Rust and Go. They refused the model before. The
  generated cases name such a row by every column of its key, and create a key again after its row
  is deleted. The model adapter (`--adapter`) still refuses the model.
- `codegen --lang go` and `--lang ts`: `Compare` on `Money`, `Decimal` and `DateTime`, and
  `compare` on their TypeScript companions. The operators of both languages compare the text.
- `codegen` warns of a column that holds one value in every row because no use case writes it,
  such as a `Bool` without `@default` that is always false.
- `codegen` prints a function for a use case whose condition compares two columns
  (`Job.attempts < Job.max_attempts`), a value the caller gives with a column or a number
  (`Transfer.amount <= Account.balance`), or a `Money` or `Decimal` column with a number. It left
  these use cases to the service before (`run_<action>`): generate again, and move your code to the
  function's `prepare`/`commit` pair. `Money`, `Decimal` and `DateTime` compare by value.
- `codegen` prints a function for a use case that takes an amount from the caller for a `Money` or
  `Decimal` column the model compares. An amount below 0 or past the column's ceiling is
  `Rejected`, as for an `Int`.
- The rule checks (`rule_violations`) cover the rules that compare a `Money` or `Decimal` column
  with a number, such as `@check(total >= 0)`.
- A rule, a condition and a property compare two keys to one parent, or a key with the parent
  column it names: `Request.approver_id == Request.requester_id`, `User.id !=
  Request.requester_id`. It was `UnsupportedComparison`, so a model could not say that a
  requester does not approve their own request, or that a user acts in their own tenant.
  `check`, `verify`, TLC, the proof and the generated code read it.
- `holds(Free, Seat).none(Reservation)`: a bare entity in a condition reads its row without a
  comparison. A model had to compare some column of it before.
- `check --code=run` names the hand-written values functions (`skeletons`) that its traces do
  not run. A wrong one passes, so the service has to test them.
- `samples/patterns`: a small verified model for each of 22 service patterns, such as a saga, an
  outbox, an idempotency key and a job queue, with the construct that keeps each right
  ([list](samples/patterns/README.md)).

### Changed

- `verify`, `check` and the generators explore one number for each class of numbers that the guards and checks treat alike:
  with `fee < 4` as the one condition on a fee, two fees and not six. A copy such as
  `sets(Ask, Ride.fee == Zone.fee)` joins the two columns, for enums too. The verdicts are the same; the counts `verify` prints
  are smaller, and a counterexample can show another number of the class
  ([value classes](docs/cli-reference.md#value-classes)).
- `check`, and so `codegen`, decides each entity's cone as `verify` does: reduced, and with the symbolic engine where it
  can. A model whose rows or states were too many for `check` passes or fails on its own merits: one with a column
  per deadline went from six cap errors to a pass in 1 s. A counterexample may take another path of the same kind.
- The symbolic engine tells why a use case never runs, so a cone with one no longer needs an explicit run.
- `verify` prints a kept result also after an edit was undone, and for a model named by another path or from another
  directory (not under `--format json`, whose report names the inputs). Each model had one kept result. The 200 results used
  last are kept, not the 200 newest.
- Near the `--memory` limit `verify`, `check` and `states` search a cone for deadlocks in a way that takes less memory and
  more time, so some runs that ended at the limit now finish. Without a limit nothing changes.
- `verify` holds less while it reduces a cone and while it looks for lemmas.
- The test that `value_tests` writes for a values function starts from rows you can edit, in place of the calls that
  lead to them, and has the call of your function as a comment. Such a test stopped compiling once the function took a
  parameter of its own, and in Rust and Go it took every other test with it. `codegen` does not change the tests you
  have: delete one that nobody has written, and `codegen --code` writes it again.
- `codegen --init` sets `value_tests = true`.
- The conformance traces hold a trace for each use case that starts with it, so their counts grow by a few.
- The conformance traces of a model with several `Int` columns no longer stop at their state cap. They take fewer
  numbers in place of a part of the calls: the largest range at which the search ends and every use case it had
  reached still runs, which the `bound:` line of the coverage statement names. Such a run now tries every call the model refuses.
  For a ticket service with six entities, `codegen --code` went from 68 s to 5 s, its traces from 23 MB to
  155 KB, and the conformance run over PostgreSQL from 18 minutes to seconds. Run `codegen --code` again: the
  traces of such a model change.
- A body that is none of the several DTOs an API takes or returns is refused with what is wrong with it as the closest
  DTO. The error said that it was none of them, and no field.
- The generated DTO readers in Rust and Go name the first ten fields that are not of the DTO, as the one in TypeScript
  does. They named the first alone. Go names the other wrong fields beside them too.
- The generated DTO readers are faster, and take and refuse what they did. For a request of 13 fields on one
  machine, `parse` in TypeScript reads 1.7 times as many a second and `parseJson` 1.5 times, and Rust takes 0.39 µs
  in place of 0.57, with 9 allocations in place of 20. Most of it is the check of a `Date` and a `DateTime`, which the domain code uses too.
- A call of a `.many()` use case takes the same number of SQL statements for any number of rows. An order that lowers the
  stock of each line's product was 2 + 4n statements for n lines, and is 7 for two or more. `execute<UseCase>` keeps the
  rows of the call in memory and stores them at its end, one `INSERT` or `UPDATE` for each table. The generated
  PostgreSQL stores (`postgres`, `sqlx`, `sqlc`, `reylo`) have members on several rows for it, such as `insertMany`, and
  `checkStores` tries them. A store of your own works as it is, with a statement for each row, until it has them. In
  TypeScript a wrapper that spreads a generated store and replaces `insert` or `update` has to replace or drop
  `insertMany` and `updateMany` too ([Observe and tune](docs/extending-generated-code.md#observe-and-tune)).
- The reads at the end of `export --kind sql` name every column instead of `SELECT *`, and a read
  with `.page(cursor)` is two statements, the first page and the page after a row, instead of one
  whose parameters the first page could not give. Over a sort column that is `@null`, the next
  page goes on after a row that holds a null; it left out every row still to come.
- Generated TypeScript (`codegen --lang ts`) reduces user-defined type guards and tightens
  immutability without changing the v6 covered-types contract:
  - Row parsers (`parse<Entity>Row`) use built-in TypeScript narrowing (`typeof value !== "object" || value === null` and `"col" in value ? value["col"] : undefined`) instead of a `$isObject` type-predicate helper.
  - `$written` calls `type.parse` instead of requiring a `value is T` type predicate, and `1:1` shared-PK ID aliases reuse the parent companion's `is` (`is: ParentId.is`) instead of declaring a duplicate type guard.
  - `UnimplementedConformancePort` and `ModelPort` declare `readonly` members, `PbtCoverage` is `Readonly<{ ran: readonly string[]; never: readonly string[]; ... }>`, and the conformance harness builds initial snapshots immutably with `StoreSnapshot` instead of a mutable `$ConfStore`.
- Generated TypeScript (`domain.ts` with `skeletons`, memory/SQLite/PostgreSQL `stores.ts` and
  `db.ts`, and `--pbt` property tests) avoids non-`as const` type assertions: `$commit` parses
  expected state tags via `<TagEnum>.parse`, `$checkStore` is generic over its state type,
  generated stores decode cells and auto-numbered IDs via runtime helpers and `.parse`,
  `openTestDb` carries `Promise<Pool>` without `as Pool`, and `ModelPort` implements
  `ConformancePort` directly over typed entity/event/run-mark tables and closure-typed prepared
  commits.
- `codegen`, `next`, the language server and the lifecycle gate of the other outputs read `instances`
  under `[check]` in `rdra.toml`, as `check` does. They always ran at one row per entity, so
  `codegen` refused a model that needs two, such as an approval by two people. A project with
  the table generates again: its traces run at those counts.
- A deadlock whose way out only the Int range closes is a `deadlock at the bound` warning, as one
  that lacks only a free slot is. A counter such as `sets(Acquire, Lock.token == Lock.token + 1)`,
  or a comparison with `now`, failed `check` and `verify` once it reached the top of `0..5`.
  So is a deadlock that one more row would clear, which a use case creates and has no slot
  for: a request whose only user of the tenant is the requester waits for `SignUp`.
- The warning `UnwrittenConstrainedVar` on a primary key says how to write a condition on the row
  alone (`holds(C, Seat)`), which `Seat.id >= 0` stood in for.
- `check` warns (`CountAboveBound_*`) of a condition that counts more rows of an entity than the
  bounds give (`.at_least(2, ..)` at one row). Its use case only showed as one that never runs.
- The generated PostgreSQL stores (`stores = "postgres"`) keep the model's conditions at
  `READ COMMITTED`, and a new `db` begins its transactions so instead of `SERIALIZABLE`. Calls on the same
  rows wait for each other and no longer fail with `40001`. The stores lock rows `FOR NO KEY UPDATE`
  where the use case may write them, `FOR SHARE` where it only reads them, and `FOR UPDATE` where a
  condition says that a row has no such child, or at most so many. Calls that only read the same parent
  no longer wait for each other. A `db` you have is yours and stays `SERIALIZABLE`, which is still
  right. To move it, run `codegen --code` first and then change the level in it.
- `execute<UseCase>` loads its rows in the same order in every use case, so two that lock the same rows
  do not deadlock over them.
- The store of an entity that some use case only reads may have a method `read` (`read_<entity>`,
  `Read`), which loads the row without the lock of a write. A store written by hand needs no change:
  without it, `load` runs.
- The store of an entity may have a method `hold` (`hold_<entity>`, `Hold`), which keeps rows from
  being added below a row while a condition counts on their number. A store written by hand needs it
  only where its transactions run below `SERIALIZABLE`.

- `verify` proves the parts of a model that share no entity in separate z3 contexts. Five samples
  copied side by side into one model take about 20 s of CPU instead of 33 s, with the same output.
  The verdicts do not change. A model of several parts may print fewer `lemma:` lines, because the
  lemmas held back until a rule needs them now join only for that rule's part. The first run
  proves each model again, since older stored proofs do not match (#992).
- The closure check in `verify` picks up threads that other runs give back while it works. It used
  to stay on the threads it found when it started (#993).
- `verify` gives up sooner on a reduction that costs more than the cone it is for, and decides that
  cone unreduced. Over 16 models it runs a third fewer instructions: 10 run 15 to 92% fewer, 4 are
  unchanged, and 2 run 30 to 36% more. The verdicts do not change. The `Cone_` line of such a cone
  prints the count of the unreduced cone, a counterexample may take other steps, and the closure of
  a cone of more than 1,048,576 states is not checked.
- `check` is faster on a model with a cone of millions of states, with the same output. The symbolic
  engine now tries such a cone after its first 300,000 states, in place of 8,000,000, where the cone is not
  reduced; cones that come to one system share the engine's run; and whether a temporal property can
  apply at all is read off the first states that show it. A `check` of 8.6 s took about 3.5 s.
- `verify` is faster on models where many states are stuck, and in the proof. It asked in every stuck
  state whether a wider bound would free it, and read every state for lemmas. It now asks once for
  the states that agree on the cells the answer reads. Over 186 models it runs a fifth fewer
  instructions, and a model of 3 instances that took 1190 G takes 65 G. The output does not change.
- `verify` waits less for memory on large models. The state search asks for a large table's cache
  lines before it needs them, and the reduction reads one array where it read two. A model of 3
  instances takes about 6% fewer cycles on one thread, a small one the same or up to 2% fewer. The output
  does not change.
- `codegen` and `check --code` explore a model once where they explored it twice, and not at all when
  neither the model nor its settings changed since the run before: they read the states and the
  conformance traces of that run from the user's cache directory. On a ride dispatch
  model, generation goes from 47 s to 33 s, and to under 1 s when repeated. The output does not change. `RDRA_ISH_NO_EXPLORATION_CACHE=1` turns the reading off
  ([Lifecycle errors](docs/cli-reference.md#lifecycle-errors)).
- `codegen --code` explores the parts of a model its conformance traces need side by side, on up to `RDRA_JOBS`
  threads. On the same model a first generation goes from 32 s to 20 s, with 7% more memory. The output does not change.

### Fixed

- `check` and `states` say under `not checked:` when the cone of a temporal property stopped before they knew whether its premise
  is ever met. They said nothing, and printed `OK`.
- A `@version` column counts the updates of its row, as the language reference says: the generated functions start it at
  1, or its `@default`, and add 1 on each update. They asked the caller for its first value and never changed it.
  The function that creates such a row, and its values function, have one argument less: drop it, and generate the code
  again.
- A condition on each row of a `creates(..).many()` call is asked for every row. One that reached another row over
  a join (`holds(ActiveAccount, Account.active == true).along(Line, Balance, Account)`), or counted rows, was asked for the
  first row alone, in `verify` and in the generated code: a call with the closed account on its second line was stored,
  and `check` said nothing. Generate the code again. Such a condition that also looks through the rows of the
  parent's entity is now the error `UnsupportedMany`.
  So is a value of each row added to a row above the parent (`Customer.spent + OrderLine.amount` beside `Order`), of which
  only the first row's was added.
- A condition over the key that `links` or `relinks` moves reads the new parent, also beside a new row with a key to the same entity, as the language reference says
  (`holds(OpenPlan, Plan.open == true).along(Sub, Price, Plan)` beside `relinks(Change, Sub, Price)`). It compared the
  old key with the new parent, so `verify` let the child move only to the parent it had, and the generated
  code refused every real move.
- `verify` checks a model with a `refines(...)` block again when only the model the block names has changed. It printed the
  kept result, with what the refinement decided before the change.
- `fmt --write` leaves a file as it was when it cannot write all of the new text, on a full disk for example. It left
  the file cut short. `codegen --init` does the same for an `rdra.toml` it adds to.
- `verify` prints the violations it found also when z3 fails, then the error of z3. It printed the error alone;
  `--format json` already had both.
- Output to a reader that closes early (`rdra-ish fmt model | head`) ends the run quietly with exit code 141. It was
  reported as a tool bug with exit code 101, and under `--with-tlc` the run went on until TLC ended.
- A `verify --with-tlc` that gets SIGTERM, SIGHUP or SIGINT, or passes `--memory`, ends its TLC runs and removes its
  temporary directory. After a signal to it alone, TLC ran on with about a gigabyte.
- A rename in the editor edits the files as they are now. Right after a change, or when a file had changed on disk
  unseen, it edited the wrong places. A quick fix asked for from an older text is refused, and the editor asks again.
- The language server ends on `exit`, with exit code 0 after `shutdown` and 1 without. It ran on until its input closed.
- The language server takes the last of several texts in one change notification. It took the first.
- `check --code=build` and `--code=run` pass on a model with nothing to call yet, such as one of entities alone, and say so.
  With `probe` or `skeletons` in the table, `codegen --code` wrote no service, or a probe that named one that was not there, and
  the check failed with an error of the compiler about a missing file.
- The generated stores store a row again under a key over several columns whose row was deleted: a student who withdrew can enroll
  again. They refused it for good, as they do an id of one column, and failed their own `check --code=run` where the traces held two
  rows. Generate the code again; `rdra_deleted` keeps its columns. Under `@soft_delete` the key stays taken.
- The traces no longer ask a service to refuse a call on such a new row for what only the deleted one had done, such as the next step
  of a split use case: both rows have one key, so no service could tell. They create no such row while a run mark is on the deleted one.
- A row a use case creates holds the time of its creation in a `@default(now())` column that a rule reads as a date.
  `check` and `verify` gave it the clock's first mark whatever the time, so `forbidden(Ticket, opened_at < due_at)`
  and the like got a wrong verdict. The generated function writes the current time there, and takes it as an argument.
- The Rust and Go code of a use case with `creates(X, Row).many()` that adds up a total on its parent row compiles
  when the call runs from one state of a row it reads, as an order on a show that is on sale. The use case wrote
  the total onto the outcome and not onto the case inside it.
- Such a use case no longer asks for the values of the parent row (`order_note`, `order_expires_at`) again with each
  further row: the call gives them once, when it creates the parent. A values function you have that fills them per
  row does not compile until you drop those fields.
- The error of a generated DTO reader is no longer as long as the request makes it. A megabyte in the name of an
  unknown field, or in Rust in a value of another JSON type, came back whole in the error. A name is cut after 100
  characters, and the text of `serde` after 150, before what it expected.
- `codegen` prints a function for a use case whose condition compares two `Enum`, variation or `Bool` columns
  (`Order.channel == Customer.channel`). It listed the use case under "Use cases with no function".
- A page after a row (`.page(cursor)`) reads a range of the index at any depth where the first column of
  the sort can be null, or the sort runs both ways. It read every row before the page: 28,302 buffers near
  the end of a million rows, against 12 to 27 now.
- `check --code` with `stores = "sqlc"` no longer reports `CodeSqlcStale` for good where a table or a column has a
  backtick in its name.
- `codegen` prints a function for a use case that copies a value from a row it creates, such as a bid
  that sets the price of its listing (`sets(PlaceBid, Listing.price == Bid.amount)`), and for one whose
  `chooses` lines offer some of a column's values. It left both to the service.
- A generated function takes only the values that `chooses(UC, E.column, value)` lines list, also on a
  column no rule reads, and returns `Rejected` (`Choice_<E>_<column>`) for others. It took every value of
  the type there. Where one value is listed the function writes it and has no parameter for it: drop the
  argument where your code gives it.
- `codegen` prints the function of a use case that links a key which a rule keeps null in the state it leaves, such as
  `forbidden(Loan, status == applied, approver_id == present)`. It left the use case out with "a key on a column
  with no field".
- A deadlock is the warning "at the bound" also where one more row opens the way out through a number of its
  parent, such as a contract signed once its lines add up. It was an error at every `--instance-count`.
- A timer's use case that moves two entities on columns of one name gets an index for each, by its own states.
  `query-index-missing` and the index `export --kind sql` suggests mixed the states of both on one entity and
  left the other out.
- A column or a value named with a keyword, such as `goal`, `step` or `event`, can be written wherever one is
  expected: `chooses(Draft, Campaign.goal)`, `.by(goal)`, `@index(goal)`, `draft -> field`. The declaration
  passed and these were syntax errors.
- A `StoreFailed` that is logged holds no `@personal` or `@secret` value. PostgreSQL puts the row it refused in the
  `detail` of its error, so `console.log` in TypeScript, `{:?}` in Rust and `encoding/json` in Go wrote an email or an
  address to the log. The code, the constraint and the message are still there, and a model with no mark keeps the
  whole error ([Personal data and secrets](docs/codegen.md#personal-data-and-secrets)).
- The conformance traces seed a row whose `@derived` columns hold what their expressions give. A column no state
  tracks held any value, such as `passed = false` beside `score = 3` under `@derived(score >= 3)`. A database computes
  the column, so the property test of `pbt` failed a correct service over the PostgreSQL and SQLite stores
  (`CodePbtService`), and passed it in memory. Write the traces again.
- `verify` with z3 ran out of memory on a use case that leaves the caller three `Int` columns or more, such as
  `chooses` of a length, a width and a height that rules read: a check of the system it builds for the proof listed
  256^3 steps. The explorer also makes a step with columns pinned to others, by a copy or a sum, in the time of its
  free columns alone.
- `verify` no longer ends with an internal error on some models where an entity waits for a value of
  another and no check of the cone reads that entity. It happened when the value changed or could
  start at several, and the message was "a reduced state holds a representative" or "a T step's rise
  is a rise of the extended sub-lifecycle".
- `Deadlock_*` names the same bound for a way out whichever engine finds the deadlock. Where the
  states an instance is stuck in lack different bounds, the reason was that of the first state
  listed, and the two engines list them in different orders. It is now the first that applies of a
  free slot for the way out itself, the Int range, and a free slot for an action before it.
  A state that lacks two of them counts only where no state lacks one alone.
- `check --code=run` runs a model whose primary key is a `Date`, a `DateTime` or a decimal with few digits
  before the point, such as `Decimal(3, 2)`, over any store. The traces and the property test of `pbt`
  gave each row a number such as `101` as its key. No `Date` or `DateTime` is one, so those runs always
  failed, and a table of the exported schema refused it for such a decimal.
- `mod.rs` in the `skeletons` directory of `[code.rust]` declares the `dto` file that is beside the skeletons. It
  left the file out, so the DTOs were never compiled and `check --code` passed. The `domain` file declares a `dto` or `skeletons`
  in its own directory of modules, such as `src/domain/dto.rs`. `codegen --code` and `check --code` also refuse a
  table that gives two generated files one path, such as `dto = "../src/svc/db.rs"`, which was written over.
- The generated stores round alike what has more digits than a column holds. `stores = "sqlite"` kept an
  amount finer than its scale and cut a time to six digits of a second, and `stores = "memory"` kept both as
  given, where PostgreSQL rounds.
- The check of the stores passes a correct store whose column has a `@range` that ends in more digits than the
  column holds, such as `Decimal(4, 3) @range(0.0005..)`. It wrote that end, which every store rounds.
- The property test that `codegen --lang go --pbt` writes compiles for a model with a step the generator
  leaves out, such as one on an entity with a `Bool` in its key.
- The property test that `codegen --lang ts --pbt` writes has no unused declaration, so it passes
  `noUnusedLocals` and `noUnusedParameters` whatever the keys of the model are.
- The TypeScript that compares amounts and times takes time in proportion to their length. A fraction of 100,000
  zeros and a last `1` in a request held the process for 6 seconds, where a `Decimal` has no scale or a `@range`,
  a `@check` or a condition compares it.
- A commit of the generated code writes a new row before the rows whose foreign keys may name it, and deletes a
  row after them. It took the rows in the order of their entities' names, so a use case that creates an `Order`
  and its `Item` failed on a foreign key of the tables `export --kind sql` writes, at every call.
- `export --kind sql --dialect sqlite` writes a `CHECK` that a `Money` or a `Decimal` is within 1e308. SQLite holds
  a larger number as `Inf`, and after one such row the generated store could read no row of the table. A table you
  have gets the `CHECK` only when you make it again.
- The Go code of `codegen` compiles for a model with an entity that has no `@pk`, that of `--conformance` for one
  whose use cases all get no function, and the test of `--pbt` for one where some do, or where an entity has the
  name of a list of run marks.
- The check of the stores at `check --code=run` fails a store that drops the cents of an amount or the
  time of a `DateTime`, or that takes a column for another of its type. Its rows held whole numbers
  and one number in every column, so both passed.
- `check --code=run` no longer fails correct SQLite stores where a primary key is a `Money` or
  `Decimal` with a scale. The traces compared keys as text, and SQLite gives `1` back as `1.00`.
- The generated SQL stores find a `Money`, `Decimal` or `DateTime` key by its value in what they keep of
  deleted rows, unfinished runs and raised events. The id of a deleted row could be used again, and the next
  step of a use case was refused. The functions of `domain` and the stores in memory of TypeScript and Go
  compare such keys by value too, as the Rust ones did.
- The stores over SQLite of `stores = "sqlite"` write a `DateTime` in UTC with six digits of a second
  (`2026-11-07T00:00:00.000000Z`), as those of `sqlx` do, and read it back as `2026-11-07T00:00:00Z`. SQLite
  compares times as text, so two texts of one instant were two keys. A database that has times in another form
  needs them rewritten where one is a key or is compared.
- `check --code=run` passes the `sqlx` stores over SQLite of a model whose condition reads a `DateTime`. The
  row had `2026-01-01T00:00:00.000000Z` where the traces have `2026-01-01T00:00:00Z`.
- The check of the stores no longer fails a correct store whose key has few values, such as
  `String(2)` or an `Enum` beside a `Bool`: two of its rows had one key.
- Two columns whose inputs had one name, such as `line_id` of `Order` and `id` of `OrderLine`, are
  two inputs of the function (`order_line_id` and `order_line_id_2`). They were one, or did not compile.
- The Rust `DateTime` takes a time without seconds (`2026-11-07T09:00Z`), as the TypeScript and Go
  ones do.
- Generated code compiles for an entity named `SvcRun`, `RunMarks`, `RaisedEvents`, `S`,
  `ParseMoney`, `OrderFromRow` or as other names the code derives, and for a column `id_` whose value
  the caller gives. A helper whose name a model has gets `_` at its end. So does the function of a use
  case named as a private function (`AssertNever`), and events may be named `D`, `F` or `Out`.
- The generated service compiles for a model whose split use case is on an entity with a `Bool` or `Enum` in
  its key. The generator leaves those steps out, and the test port still read their run marks.
- The generated TypeScript compiles for an entity whose key is that of an entity declared after it.
- `stores = "sqlx"` compiles for a primary key that is a `Money`, `Decimal`, `Date` or `DateTime`.
- `export --kind sql` for PostgreSQL writes a `@derived` column that reads another one with that one's
  expression. PostgreSQL refuses a generated column that reads a generated column.
- `export --kind sql` for SQLite rounds a calculated `@derived` amount to the scale of its column, or to 8
  digits, half a unit away from zero as PostgreSQL does. It kept `0.09 - 0.1` as `-0.010000000000000009`,
  which is not equal to `-0.01`.
- The generated SQLite stores failed on a `Money` or `Decimal` without a scale that is below 0.0001 or has
  more than 17 digits before the point: SQLite writes it with an exponent, which the generated code refuses.
- The read with `.page(offset)` in `export --kind sql` sorts by the primary key last. Rows that sort alike
  could come in another order on each page, so that one was on two pages and another on none.
- A read by an API in `export --kind sql` sorts by the column the model names where the response gives that
  name to another column.
- The generated stores of an entity named `Tx`, `DbError`, `Vec` or `Option`, or in Rust `Result` or
  `FromStr`, compile: `stores.*` had those names for something else. So does the Rust code of an entity
  with states that has a column `from` or `try_from`.
- Generated code compiles for an entity named `Event`, `Events`, `Run` or `Marks` in a model that
  keeps raised events or run marks, in Go for `Number`, `Writes` and a name with capitals in a row
  (`BTreeMap`), and in TypeScript for `JSON` and `String_`.
- The check of the stores in Rust sees a `@personal` or `@secret` column that comes back with another
  value. It compared the rows as `Debug` prints them, which hides these values.
- `check --code=run` no longer fails correct SQLite stores where a `Money` or `Decimal` column has a
  scale. The check of the stores compared rows as text, and SQLite gives `1` back as `1.00`.
- `codegen` Rust output uses checked arithmetic (`i64::checked_add` / `i64::checked_sub`) in
  amount guards and saturating arithmetic (`i64::saturating_add` / `i64::saturating_sub`) in
  counter and amount updates so extreme or negative `i64` values reject cleanly instead of
  panicking on debug overflow; makes `conf_seed_row` pure, scopes `conf_catch`'s panic-hook
  suppression with a thread-local guard, keeps `ModelPort::gone` private, recovers poisoned
  mutexes with `PoisonError::into_inner` in the PBT harness, and avoids lossy `as u64` casting
  in the default PBT seed.
- `codegen --lang go` now keeps enum `Valid()` pure by switching on the generated enum constants
  instead of iterating the exported mutable `<Enum>Values` slice, and defensively copies nullable
  pointer inputs and flat-record fields with `copyOf` inside transition functions so returned
  sealed states and entities never alias caller-owned pointers.
- `codegen` conformance traces, `replay`, and action lowering handle one-column `1:1` shared
  primary keys (including chained `1:1` entities and children created in the same step as a `1:1`
  parent). Previously, traces numbered `1:1` rows from the child's own id band instead of the
  parent's key, causing `check --code=run` to disagree with generated stores on every created `1:1`
  row, and creating a `1:1` parent together with a child emitted an unlinked caller id input.
- `codegen` code of an entity whose one-column primary key is its parent's (`1:1`) compiles under
  `tsc --strict`: the child's id type is an alias of the parent's in TypeScript, Rust and Go. The
  two brands did not match before.
- `codegen` gives a created child that reads its created parent's chosen key one parameter for
  that key. It declared the parameter twice, which TypeScript refuses (`TS2300`).
- `codegen` prints a condition that two rows of one entity differ (`!=` between two roles). It
  left the use case to the service although `check` accepted the model.
- `codegen` names the real cause when a copy from a row the same step creates is left out. It
  reported a nullable mismatch.
- A use case that writes nothing and only raises events is listed under "Use cases with no
  function". It was left out of the output without a word.
- A `@null` column typed by a `variation` holds null, as a `@null` `Enum` column does. `check`
  and `verify` gave it the variation's values alone: `sets(Make, Doc.kind == null)` left the
  first value, so `after(Make).assert(Doc.kind == null)` failed, and a rule that reads the
  column missed the rows where it is null. A created row that leaves the column unset, and a row
  that exists from the start, may now hold null too: a rule that breaks on it is a new finding.
  Set the column in the use case that creates the row, or drop `@null`.
- The ER diagram marks a column that is both a primary key and a foreign key, as a junction table's
  are, `PK, FK`. It showed `PK` alone.
- Rust and TypeScript code that writes a number to a primary key (`sets(Open, Ledger.id == 1)`)
  compiles. It wrote the number itself where the type is the entity's id.
- The conformance run and `--pbt` name a row by the number the model writes to its primary key.
  They called it by a number of their own, so a correct service failed unless the two were equal.
  `codegen --conformance` refuses a model whose use cases give one key differently, and names two
  of them.
- TypeScript code of a model with a column whose name starts as a helper of the module does
  (`interest`, `string_id`) compiles under `noUnusedLocals`. It printed a helper nothing used.
- Rust code of a use case that copies a column from a row it also updates compiles. The function
  moved the value twice when its type is not `Copy`, such as a `DateTime`.
- TypeScript and Go code that writes a number to a `Money` or `Decimal` column (`@default(0)`,
  `sets(UC, E.total == 0)`) compiles. It wrote the number itself where the type is text.
- The traces of `codegen --conformance` no longer ask a service to refuse a commit that creates a
  row because another call created a row with a different key over several columns. A correct
  service failed the harness there, for example when one use case adds a regular line and another
  a gift line with the kind in the key. Write the traces again.
- In the traces of a model with `.many()`, a raise or a run mark on a deleted row with a key over
  several columns keeps the key the row had. The traces named the row of another parent, and a
  correct service failed the harness.
- `codegen --replay` no longer puts a case on the core when its seed is a state in which the only
  row of an entity was deleted, and the case creates another.
- `codegen` prints the function of a `.many()` row, and `execute<UseCase>` stores it, where a use case
  raises an event on the parent or runs on it in several transactions. It used to list the action
  under "Use cases with no function" (`a condition on a comparison proposition`), so an order that
  raises `OrderPlaced` could not store its lines. The traces no longer try a further row on a parent
  that only an event or a run mark shows to be older than the call.
- `codegen --lang rust`: `<`, `==`, sorting and hashing of `Money`, `Decimal` and `DateTime` go
  by value. They went by text, so 9 was more than 10, `1.0` differed from `1.00`, and two
  offsets of one instant differed. The text a value prints is unchanged. Code that relied on
  the text compares `as_str()`
  ([Comparing amounts and times](docs/codegen.md#comparing-amounts-and-times)).
- The traces of `codegen --conformance` call a use case with a taken key with values that pass its
  conditions. They gave two times the same value under `Lease.from < Lease.until`, so a correct
  service answered `Rejected` where the traces expect `NotEnabled`. Write the traces again.
- The generated parsers of `Date` and `DateTime` (`Date.parse`, `TryFrom<String>`, `ParseDate`)
  refuse a day the calendar lacks, such as `2026-02-29` or `2026-13-45`, and a time or an offset
  of 24:00 or more. They took any digits in the shape of a date.
- `check --code=build` and `--code=run` type-check every file of `skeletons` in TypeScript.
  `tsconfig.rdra.json` held only the probe, so a `<use case>.ts` written for an older model
  passed although its call of the generated code no longer compiles. Run `codegen --code` once
  to write the file again.

## v6.0.0 - 2026-12-26

This is a major release. It completes domain code generation in TypeScript, Rust and Go. The
compatibility contract now covers the Rust and Go types as it covers the TypeScript ones, and
`codegen` can also print the service layer and its stores (`skeletons`, `stores`, both
experimental). In TypeScript the state types are sealed by default, and the generated functions
take their inputs as one object. `verify` checks uniqueness rules it used to leave out, so some
models that passed now fail. `--memory` is a hard limit, and there is none by default. New in the
language are `index`, `unique` and `no_overlap`, `.many()`, conditions on `reads`, and the marks
`@personal` and `@secret`. The upgrade guide lists what to change.

### Upgrading from v5.4.0

**Models that no longer load**

No v5.4.0 sample or corpus model is affected.

| Model | Now | Fix |
|---|---|---|
| A quantifier rule (`.has`, `.none`, `.at_most`, `.at_least`, `.exactly`) whose `.when` or whose own conditions compare an entity the rule reads no row of: `invariant(Order).when(Single.status == on).at_most(1, Line)` | `QuantifierConditionScope`, or `UnbindableCondition` in a `holds` body (the comparison read as false, so the rule was never checked) | Write the rule the hint names, such as `invariant(Single).when(...).at_most(...).along(Single, Order, Line)` |

**Verdicts that can change**

Every v5.4.0 sample keeps its verdict at the flags of its `// expect` headers.

| Change | Affects | Migrate |
|---|---|---|
| A primary key made of foreign key, Enum, Bool or variation columns is checked | A model whose use cases can create two rows with one key fails with `Unique_<Entity>_<columns>` | Guard each use case that writes the key, such as with `.none(Booking.slot == am)` on the parent, or relate the row `1:1` when its key is its parent's |
| A primary key with a number or a date that every creating use case sets to a literal is checked | `sets(Open, Ledger.id == 1)` fails when `Open` can run twice | `@generated(identity)` on the key, or a guard |
| A `@unique` set on an entity with a `@soft_delete` column is checked among the live rows, and so is a `@unique` variation column | A model that can hold two such rows fails | Guard each use case that writes the set |
| A created row is no longer its own parent on a key from an entity to itself | Rules over such a key, `1..*:1` and `1:1` keys to itself, and `links` and `relinks`, which bind any present row | Write `.optional()` on the key: with a mandatory one, no use case can create the first row (`Runs_*`) |
| A `@unique` number or date without `@default` that a creating use case does not set, and a `@unique` set that no use case writes on an entity none creates, give no rule | A counterexample that no guard could prevent is gone | None |

**`--memory` is a hard limit, and none by default**

- `check`, `states` and `refines` ran within `6GiB` and `verify` within `20GiB`. They now run
  without a limit, so a model too large for the machine can be killed by the operating system.
  In CI, give `--memory`, or `memory` under `[check]` and `[verify]` in `rdra.toml`.
- A run that passes a limit you give ends with an error, exit code 1 and no result. It used to
  leave the large cones `not decided` and go on. To stop one large cone and keep the rest, use
  `--max-states`.
- The `bounds:` line no longer names the memory. A script that reads it from there needs a change.

**Generated code**

Generate the code, the traces and the probe again with `codegen --code`. `check --code=build`
then names each use case of the service still to change.

| Language | Change | Migrate |
|---|---|---|
| TypeScript | State types are sealed (#461): a state written as an object literal, or spread into a new state, fails with TS2741 | Make states with `fromRow` and the transition functions, or set `seal = false` under `[code.ts]` (`--no-seal`). Drop `seal` from a table with `adapter`, where it is now an error |
| TypeScript | Transition functions, `run*` and `prepare*` take one object after `by` (#461) | `d.runPay(order, paidAt)` becomes `d.runPay({ order, orderPaidAt: paidAt })`. The property names are the old parameter names |
| Go | Each method that reaches the store takes a `context.Context` first | Add the parameter to `Prepare*`, `Commit*`, `Run*`, the `CommitStore` methods, `Seed` and `Snapshot` |
| All | A use case that only takes the id of a row has one function for all its states | `registerCardFromActive` and `registerCardFromSuspended` become `registerCard` |
| All | A column of a foreign key over several columns has the type of the parent's column | Pass a `StudentId` where a number or a string went |
| All | `MarkWrite` says in `from` (Go: `From`) which step the row's mark must be at | In a `CommitStore` of your own, `write_mark` compares the row's mark with `from`, for a put and a delete |
| All | `codegen` lists the obligations `Fair_<Property>` and `Timer_<Timer>` (#338) | In a project that keeps the obligation ledger, name an owner for each, or `check --code` reports `CodeObligationUnowned_<name>` |
| All | `--pbt` (experimental) also makes refused calls and interleaved pairs, and compares every column | Fix the faults it finds in a service that passed. In Rust and Go `PbtOptions.weights` holds four numbers. TypeScript needs fast-check 4.11 or later |

### Breaking

- `codegen --lang ts` seals the state types by default, and its functions and contracts take
  their inputs as one object (#461).
- A column of a foreign key over several columns has the type of the parent's column, in the three
  languages.
- In the experimental part of `codegen`: `context.Context` in Go, one function for the states of
  a row a use case only takes the id of, `from` in `MarkWrite`, and the obligations
  `Fair_<Property>` and `Timer_<Timer>` (#338).
- `verify` checks primary keys and `@unique` sets it left out, and a created row is no longer its
  own parent, so verdicts can change.
- `QuantifierConditionScope`, and `UnbindableCondition` in a `holds` body, refuse a rule that was
  never checked.
- `--memory` ends the run when it is passed, and has no default (#237).

### Added

- `no_overlap(Slot, start_at, end_at).by(provider_id).where(blocked == false)` says that the
  ranges of two rows never overlap. `export --kind sql` writes a PostgreSQL exclusion constraint,
  and lists the rule under `Not enforced` for SQLite. `verify` does not check it and says so under
  `left to the database:`; `codegen` lists it as an obligation of kind `no-overlap`.
- `index(Order, customer_id, created_at.desc).where(status == pending)` declares an index with
  sort directions, over some of the rows, or both, and `unique(Member, email).where(status ==
  active)` a unique set among some rows. `export --kind sql` writes them, `verify` checks a
  `unique` as `Unique_<Entity>_<columns>_where_<columns>`, and `lint` `query-index-missing` counts
  an `index` and suggests one where `@index` cannot say it. An `unchecked_sets` entry of `verify
  --format json` has `filter` for such a set.
- `reads(...)` takes `.where(status == paid)`, conditions that are the same at every call, and
  `.range(paid_at)`, a number or date column between two values of the call. `export --kind sql`
  writes both in the `SELECT`, and suggests a partial index for a `.where`. `lint`
  `query-index-missing` counts them.
- `export --kind sql` writes `invariant(Parent).at_most(1, Child...)` as a unique index over the
  child's key, partial when the rule compares columns, so the database holds the rule under
  concurrent writes. The rule leaves the `Not enforced` list, and `verify` no longer marks it
  `[not enforced by the SQL schema]`. The index fails to build on a table that already breaks
  the rule.
- `export --kind sql` limits the index it suggests for a timer's sweep to the states the sweep
  moves off (`WHERE "status" = 'pending'`). That index and the one `lint` `query-index-missing`
  names no longer lead with the `@tenant` column; an `@index` that does still serves the sweep.
- `@personal` and `@secret` mark an entity or DTO column that holds personal data or a
  credential (#365). `list` and `csv` print a `sensitivity` column last for `entity` (`list`
  for `dto` too), JSON Schema and OpenAPI write `x-rdra-ish-sensitivity`, and SQL and DBML a
  note. `check` refuses a mark on a primary key, on a key to an unmarked column
  (`SensitiveKeyColumn`) and on a column `transitions` moves (`SensitiveStateColumn`), and warns
  where a marked value reaches an unmarked column (`SensitiveValueUnmarked`). A model
  without one gives the same output but for the new column.
- `codegen` gives a `@personal` or `@secret` column the type `Sensitive<T>` (Go `Sensitive[T]`)
  in the state types, records and use case inputs, in TypeScript, Rust and Go (#365). It prints
  as `[REDACTED]` in logs, debug output and JSON, and `expose()` reads the value.
  `<Entity>Row` and the DTOs hold it bare, and in Rust and Go print it redacted. An entity
  without states that has a marked column gets an `<Entity>Row` with `fromRow` and `toRow`.
  `--format json` has `sensitivity` on the field. A model without a mark gives the same code.
- `codegen` covers an entity whose primary key is over several columns, as a link entity's
  `@pk(student_id, course_id)` is. It gets an id type of the key's columns (`EnrollmentId`), in
  TypeScript, Rust and Go, and the contracts, events, run marks and conformance traces name its
  rows by it. One such entity used to leave the whole model with `No contracts` and no
  `--conformance`. `--adapter`, `--pbt` and `--replay` still refuse the model, now by name.
- `async = true` in `[code.rust]` makes the generated Rust contracts, `ConformancePort` and
  `CommitStore` async, on `&self` with `Send` futures, so a service on sqlx or tokio-postgres
  implements them directly. The harness and the property test run such a service through
  `ConformancePort::block_on`, which a service on tokio overrides with its runtime's. Without
  the key the output is as before.
- `codegen` prints a function for more use cases, in each language: one that writes `== present`
  to a nullable `Enum`, `Bool` or compared `Int` column, which takes the value as an input that
  may not be null (a number is `Rejected` below 0 or past the column's ceiling, which
  `[code.ceilings]` sets); one whose condition compares a nullable `Int`, where a null meets no
  `==` and no ordering, and every `!=`; and one whose conditions leave at most 16 combinations of
  source states, where all the combinations used to count.
- `codegen` prints a function for a use case whose conditions compare a `Date` or `DateTime`
  column with `now`, such as a deadline, in each language. The function and its contract take the
  current time as an input, `now`; `DateTime`s compare as instants, whatever their offsets. The
  conformance traces, `--pbt` and `--replay` run such calls before, at and after the deadline.
  These use cases used to be listed under `Use cases with no function`.
- `chooses(UseCase, Entity.column)` takes a column of any type but an inline `Enum` or a key: the
  caller gives the value. An update had no way to say so, and the code `codegen` printed for an
  `UpdateProfile` wrote the row back unchanged and returned ok. The checks try every value the
  column can hold, and `codegen` makes it an input of the function, in TypeScript, Rust and Go.
- `codegen` warns on stderr of each use case that `updates` an entity and changes no column of it.
- `execute<UseCase>` of the service layer that `skeletons` prints takes a check of the service's
  own for a use case that leaves no value open: `allow` runs in the transaction on the rows as
  loaded, and an error it returns rolls back. In TypeScript and Go it is an optional last argument;
  Rust has `execute_<use_case>_if`.
- A values function of the service layer that `skeletons` prints may leave out the id of a row the
  use case creates: the entity's store numbers it (`nextId`), in the same transaction. In Go the
  id is a pointer field that `New<UseCase>Values` does not take. A use case that leaves only ids open
  gets a file that is complete as written.
- The state type of an entity reads the columns every state has without telling the states apart:
  `order.account_id()` in Rust and `order.AccountId()` in Go, as TypeScript's union does.
- `codegen <INPUTS> --init <ts|rust|go>` writes the `[code.<lang>]` table to `rdra.toml`, or a new
  `rdra.toml` with its `[model]`, and prints the commands to run next. The service's directory is the
  nearest one with a `package.json`, `Cargo.toml` or `go.mod`, or `--into <DIR>`.
- `harness = "<file>"` in a `[code.<lang>]` table writes the conformance port, its harness and the
  tests of the service layer to a file of their own, in TypeScript, Rust and Go, so the domain file
  holds what the service runs. Without the key the output is as before.
- `creates(PlaceOrder, OrderLine).many()` says one call creates one row or more under the parent it
  also creates. `check` and `verify` reach the states calls of several rows leave, in every
  engine, and the service layer that `skeletons` prints takes the further rows as a list and stores
  them in the same transaction. Two rows of one call differ on a unique set that names the
  parent. `UnsupportedMany` says why a `.many()` cannot be read. A model without one gives the same
  results and the same code.
- `skeletons = "<dir>"` in a `[code.<lang>]` table (experimental) prints the service layer into the
  domain code, in TypeScript, Rust and Go: `execute<UseCase>` runs the transaction, loads the
  rows, calls the transition function and stores the result. `codegen --code` writes the files
  left to you once and never overwrites them: a function per use case that returns the values the
  model leaves open, a store per entity, and `db`. `check --code` names the files that are missing
  (`CodeSkeletonMissing`), not written yet (`CodeSkeletonUnwritten`) or left over
  (`CodeSkeletonLeftOver`), and at `run` also tries each store by itself.
- `stores` beside `skeletons` (experimental) generates the stores and a complete `db` in TypeScript,
  Rust and Go: over the memory of the process with `"memory"`, which `codegen --init` sets, or over the
  tables of `export --kind sql` with `"postgres"` or `"sqlite"`. The service passes
  `check --code=run` as written, and only the values the model leaves open are left to you.
- The doc comment of each contract `codegen` prints says what the model has the use case for: its
  description, its actors or the event or timer that starts it, its BUCs, steps, screens and APIs,
  and the requirements its BUCs serve. Each transition function names the use case's declaration
  (#339).
- The [compatibility contract](docs/compatibility.md#the-rust-and-go-types-of-codegen) covers
  the types `codegen` prints in Rust and Go: scalars, ids, value sets, state types and rows, as
  it covered them in TypeScript. The functions and contracts stay experimental.
- `verify` lists the `@unique` sets and primary keys it does not check, with the reason, under
  `left to the database:` and in `--format json` as `unchecked_sets`: one with a `String` column,
  or `id: Int @pk`, used to go without a word. No verdict and no exit code changes.
- Two pairs of samples where the choice between a soft and a hard delete breaks a rule:
  `retire_room_soft_delete` and `retire_room_hard_delete`, `cancel_trial_hard_delete` and
  `cancel_trial_soft_delete`, in `samples/formal-verification/`.

### Changed

- **Breaking for a rule that was never checked.** `invariant(Order).when(Single.status ==
  on).at_most(1, Line)`, a quantifier rule (`.has`, `.none`, `.at_most`, `.at_least`,
  `.exactly`) whose `.when` or whose own conditions compare an entity the rule reads no row of,
  is now the error `QuantifierConditionScope`. `verify` read that comparison as false, so such a
  `.when` made the rule `ok` whatever the rows. The hint writes the rule that says the same,
  `invariant(Single).when(...).at_most(...).along(Single, Order, Line)`, where there is one. The
  same comparison in a quantifier of a `holds` body is `UnbindableCondition`.
- `codegen --conformance` covers every pattern of each use case: the call, the values it reads
  and writes, and what it leaves, or that the model refuses it. Each use case is explored on
  the part of the model that decides it, not on the whole model, so no sample reaches the state
  cap any more, and the traces of clinic-ops go from 1.6 million calls (237 MB, 9 s) to 7,095
  (3.7 MB, 0.8 s). Refused calls on existing rows are tried on every sample; the large ones had
  none. States that differ only in rows a call does not touch are one pattern, so a service
  that wrongly depends on such a row can pass more easily than before; extra traces vary those
  rows. `--conformance-states` and `conformance_states` now cap each use case's exploration,
  and default to 262,144. The coverage statement counts patterns in place of moves, and its
  assumption H2 is reworded. The traces format is as it was, so a harness generated before
  still reads them.
  ([docs/design/conformance-patterns.md](docs/design/conformance-patterns.md))
- **Breaking:** `--memory`, and `memory` in `rdra.toml`, is now a hard limit on the process, and
  there is none by default (#237). `check`, `states` and `refines` used to run within `6GiB` and
  `verify` within `20GiB`, counted over the stored states: a cone past it stopped and left its
  findings `not decided` (or `MemoryCapReached` in `check`) while the run went on, and the
  process could hold up to about twice the limit. Now a run goes as if it had no limit, and once
  the process holds more than a limit you give, it ends with an error, exit code 1 and no result.
  The `bounds:` line no longer names the memory. To stop one large cone and keep the rest, use
  `--max-states`. With no limit, a model too large for the machine can be killed by the operating
  system with no message.
- **Breaking for a service that calls the function of a use case by its state.** `codegen` prints one
  function for the states of a row that the use case only takes the id of, such as the parent of the
  row it creates: `registerCardFromActive`, `registerCardFromSuspended` and so on, which did the same,
  are now `registerCard`, which takes a `UserAccount` in any state. Where no other row has states that
  matter there is no `runRegisterCard` either, and the contract's result is `RegisterCardResult`.
  `samples/personal-info` goes from 72 functions to 15. A use case of more than 16 combinations
  that this brings to 16 or fewer now gets its functions.
- **Breaking.** `codegen --lang ts` seals the state types by default (#461): code outside the
  module that writes a state as an object literal, or spreads one into a new state, fails with
  TS2741. Make states with `fromRow` and the transition functions, or set `seal = false` under
  `[code.ts]` (`--no-seal` on the command line) for the output as it was. `seal` in a table with
  `adapter`, which has no state types, was ignored and is now an error.
- **Breaking.** In TypeScript the transition functions, the `run*` dispatchers, and the
  `prepare*` and `run*` members of the contracts take their arguments as one object, after the
  caller (`by`) where there is one (#461): `d.runPay(order, paidAt)` is now
  `d.runPay({ order, orderPaidAt: paidAt })`, and a service declares
  `preparePay: async ({ order, orderPaidAt }) => ..`. The property names are the parameter
  names of before, and `check --code=build` names each use case still to change. Positional
  arguments of one type could be swapped with no error from tsc or the conformance run. The
  traces, the probe and `tsconfig.rdra.json` are as they were.
- **Breaking.** In Go every generated method that reaches the store takes a `context.Context`
  first: `Prepare*`, `Commit*` and `Run*` of the contracts, `CommitWrites` and the methods of
  `CommitStore`, and `Seed` and `Snapshot` of the conformance port. A service adds the
  parameter to each method and passes it to its store's client. The transition functions and
  dispatchers are as they were. A local name the generator derives as `ctx` or `by` is now
  `ctx_` or `by_`.
- **Breaking for a service with a `CommitStore` and a split use case.** `MarkWrite` names in `from`
  (Go: `From`) the step the row's run mark must be at; empty (`None`, `null`, 0) means no mark. A
  store used to work the step out from the mark's own, as its comment said, and so refused a step
  after the first that writes a row for the first time, such as one that creates it. `write_mark`
  now compares the row's mark with `from`, for a put and a delete alike. In Rust the cases are
  `Put { mark, from }` and `Delete { mark, from }`.
- **Breaking for a model with a foreign key over several columns.** A column of such a key now
  has the type the parent's column has: where `Grade(student, course)` names `Enrollment`, whose
  own key names `Student` and `Course`, they are a `StudentId` and a `CourseId`, not a number
  and a string, in the three languages. A column two keys share has the id of its own parent,
  whichever `relate` comes first.
- **Breaking for a project that keeps the obligation ledger.** `codegen` lists two more kinds of
  obligation: `Fair_<Property>` for each `eventually` and `leads_to` property, whose verdict
  assumes that the use cases it names are run in the end, and `Timer_<Timer>` for each timer that
  starts a use case that writes, which the service's scheduler runs (#338). Where one obligation
  has an owner, `check --code` reports `CodeObligationUnowned_<name>` for each of these until it
  has one: add `rdra: obligation Timer_<Timer>` beside the scheduler, or list it under
  `[code.obligations]`. `--format json` gives their use cases in `usecases`.
- `verify` checks that no two rows share a primary key made of foreign key, Enum, Bool, or
  variation columns, on an entity some use case creates: `@pk(student_id, course_id)` is the rule
  `Unique_Enrollment_student_id_course_id`, as `@unique(student_id, course_id)` already was, and
  `order_id: Int @pk` on an `N:1` key is `Unique_Line_order_id`. It used to be left out without a
  word (`nothing to check`). A model whose use cases can create two rows with one key now fails;
  guard each use case that writes the key, such as with `.none(Booking.slot == am)` on the parent
  it binds, or relate the row `1:1` when its key is its parent's. A key with a
  `String`, or a number other than below, is still left to the database.
- `verify` checks a primary key with a number or a date that every use case that creates the row
  sets to a literal, and names a set with a `@generated` column as `issued by @generated, taken as
  unique:` (`"reason": "issued"` in `unchecked_sets`). `sets(Open, Ledger.id == 1)` used to print
  `ok` though each run of `Open` makes a row with the key 1: such a model now fails; let the
  database issue the key with `@generated(identity)`, or guard the use case.
- `chooses(Register, Product.sku)` on a use case that creates the row says that its caller gives
  the key; it was the error `ChoosesKey`, and still is on an update and for a foreign key. The
  service refuses a key that a row has. `verify` names such a key, and a `@unique` number, date or
  `String` that every creating use case `chooses`, as `given by the caller, refused when a row has
  it:` (`"reason": "given"` in `unchecked_sets`), and `codegen --conformance` adds to the traces a
  call that creates a second row under the same key.
- A `@unique` number or date that has no `@default` and that some use case creates a row without
  setting gives no rule, and is listed under `left to the database:`. When another rule read the
  column, every new row counted as 0, and `verify` reported a clash that no guard could prevent.
- `verify` checks a `@unique` set on an entity with a `@soft_delete` column among the live rows,
  as the partial index of the SQL export does, and a `@unique` variation column that no rule
  names. Both used to be left out without a word, so a model that can hold two such rows now
  fails; guard each use case that writes the set. A `@unique` set that no use case writes, on an
  entity that no use case creates, gives no rule any more: it used to fail before any step.
- `verify` checks the certificate of the symbolic engine's set of a sub-lifecycle too, before it
  reduces a cone by it, as it did of a cone's set. A set that fails, a bug of the engine, leaves
  the sub-lifecycle to explicit exploration (#873).
- Every command loads a model faster: parsing takes under a third of the CPU time. A `diagram` of
  a sample, which mostly loads the model, takes about a quarter less time.
- `diagram --kind state` and `export --kind tla` explore the lifecycle once for a model
  that does not change. The next run on unchanged files reads what the run before found, kept under the user's
  cache directory, in place of exploring again
  ([Lifecycle errors](./docs/cli-reference.md#lifecycle-errors)). The output and the errors that
  refuse a diagram do not change.
- `verify` decides a large lifecycle once where it used to decide it twice in a row: when the
  engine takes a cone unreduced, the entity checks, the rules and an `eventually` or `leads_to` that
  holds now use the answer that chose it. The output is unchanged.
- `verify` prints the result of an earlier run when the source files, the options, `rdra-ish`, and
  z3 are those of that run, with a `note: (cached)` line on stderr; stdout and the exit code are
  that run's. A result with anything undecided is not kept, and `--no-cache` checks again
  ([Repeated runs](./docs/cli-reference.md#repeated-runs), #210).
- `codegen --pbt` (experimental) finds more faults in TypeScript, Rust and Go. A case also makes
  calls the model refuses for a business condition, and pairs of calls where the second changes
  what the first read, so an update lost on a second row shows. At its end every column of every
  row is compared, also the columns the traces leave out, so a wrong name or amount shows. A free
  text takes a value with a quote and non-ASCII letters. The `pbt:` line of `check --code=run`
  counts the actions run, the refusals and the refused late commits, and names the actions no
  case ran. The TypeScript test is about 3 times faster on ec-site and clinic-ops. A service that
  passed may now fail; `PbtOptions.weights` has `refused` beside the other steps, so in Rust and Go it
  holds four numbers.
- `verify` no longer repeats work of the symbolic engine that ended at its work budget. It gave
  a sub-lifecycle's first variable order the same rounds twice, and tried a sub-lifecycle again
  for each cone that reduces by it. The output is unchanged.

### Fixed

- `export --kind sql` no longer panics on a `.page(cursor)` read whose sort column `.by` also
  compares (`.by(status).order(status).page(cursor)`). Such a read pages by the primary key,
  and `query-index-missing` names the index with it.
- `check`, `states`, `verify` and the TLA+ export took a created row as its own parent on a key
  from an entity to itself (`relate(Folder, Folder, N:1).optional()`), and let `links` join a row
  only to itself. So `1..*:1` and a `1:1` self key held in every model. A created row now starts
  unlinked, or belongs to the row an earlier step of its run wrote, `links` and `relinks` bind
  any present row, and an update needs no row that is its own parent. On a mandatory self key no
  use case can create the first row, which the `Runs_*` warning says: write `.optional()`.
- `codegen --pbt` compiles in TypeScript and Go for a model with an entity named as a generated
  commit type is (`Writes`, `MarkWrite`, `StoredRow`, `Committable`). The domain code already gave
  its own type another name (`Writes_`), and the property test still used the first one.
- `codegen` compiles for an entity whose key to itself adopts a column declared before the primary
  key (`.key(alias_of)`). The stores took that column for the row's id.
- The conformance traces of a model that relates an entity to itself now have two rows of that
  entity, so they link a row to another. They had one, whose parent could only be itself, so a
  service that wrote a row's own id as its parent passed.
- `codegen` output compiles for a model whose names the output uses itself. In Go, a parameter
  named after an entity `Error`, `Context` or `Db` hid what the function names, and so did a column
  `row`. In TypeScript, columns `int` and `string` hid the parsers' helpers. A TypeScript type
  named `Map`, `Set`, `Object`, `Boolean`, `Record`, `Readonly`, `Promise` or `E`, or a Rust one
  named `E`, is now refused by name, as `Result` is. A label with `*/` or `+build` no longer
  ends a comment or starts a build constraint.
- `codegen`: from the third transaction of a split use case on, the run mark a step takes names the
  step before it (`CheckoutCartMark2`), where it named the step that wrote the row, so the step
  deleted a mark the row no longer had.
- `codegen --lang rust` passes clippy's `large_enum_variant` on a model with a wide entity.
- `codegen` printed the number itself where `sets` writes a mark of the clock to a `Date` or
  `DateTime` column (`sets(Issue, Coupon.expires_at == 3)`), and the output did not compile. The
  function now takes the date as an input.
- `codegen --replay` (experimental) says `service` where it said `core` for a case that creates a
  row and rows under it in one call (each `.many()` creation), and for a call whose run mark names
  another row than the one it loads. The first call of an interleaving with a date the model does
  not write there is `outside`, as the same call alone is.
- The TypeScript property test of `codegen --pbt` (experimental) loads and runs with fast-check 5,
  which `npm install fast-check` installs since 2026-12-16 (#944). It now needs fast-check 4.11 or
  later in place of any 4.x; with one before 4.10 `check --code=run` fails as
  `CodePbtLibraryMissing` and names the version to install.

## v5.4.0 - 2026-12-25

A minor release. `verify` ends on more models at larger bounds and runs fewer instructions
where guards use quantifiers. No model that loaded fails to load. Check these before you upgrade:

- Where reducing a check's cone costs too much, `verify` prints the state count of the
  unreduced cone, in the text and in `--format json`. That count is larger than v5.3.0's.
- A check that ended `not decided` or ran out of time at your bounds can now end `ok` or
  `counterexample`.
- A counterexample can be another valid trace.

### Changed

- `verify` is faster on a cone whose rows are alike in every action, where the symbolic engine's
  cell order held every combination of their values. The engine now changes to another order on
  the way when that is far lighter. `order.rdra` at 8 rows takes 0.35 s in place of 4.8 s, and at
  9 rows 2.0 s in place of 28 s (#938). Counts and verdicts do not change; a counterexample may
  be another valid one.
- `verify` decides more models at larger bounds. Where reducing a check's cone costs more than
  about a second, the symbolic engine first tries the cone unreduced, and the reduction runs only
  when that fails (#938). At 3 instances food-permit-ops, insurance-claim-ops and clinic-ops end
  in 7, 28 and 62 s; none ended in 100 s before. Such a check prints the state count of its
  unreduced cone, which is larger, and may show another valid counterexample. Verdicts do not
  change. A run that writes modules (`-o`, `--with-tlc`) is as before.
- `verify` runs fewer instructions where explicit search evaluates many guards and rules. It
  compiles them to lookup tables before the search in place of walking each expression in every
  state (#938). microblog-oidc runs 32% fewer instructions, insurance-claim-ops 2.5% fewer.
  Output does not change.
- The Nix package and the dev shell provide z3 5.4.1 in place of 5.1.0, and the proof's budgets
  are measured on both, so neither prints the `note:` about an unmeasured z3. Every sample and
  corpus case proves the same rules with the same lemmas. A rule left `unproved` can show another
  CTI, or `z3 gave up` in place of one; on 2 of 110 generated models the search for one takes
  about 10 s longer.

## v5.3.0 - 2026-12-24

A minor release. `verify` is faster on most models, in the search and in the proof, and the
symbolic engine now also decides `always`, `can_reach`, `eventually` and `leads_to` checks whose
cones explicit BFS cannot finish. No model that loaded fails to load. Check these before you upgrade:

- A run that ended `ok` can now end `counterexample`: `verify` finds counterexamples of unproved
  rules at more instances than the `bounds:` line prints that it missed before. `--no-prove`
  gives the verdict of the printed bounds alone.
- A `.has`, `.none` or counted quantifier on a `holds` body counted the wrong rows where a use
  case binds a row its condition does not compare. The fix can change the verdict of such a
  model, either way (#911).
- A cone past the symbolic engine's work budget can end `not decided` where explicit BFS ran it
  to its end before, which exits 1 under `--deny-undecided`. Raise `--work` for it.
- The state counts in the text and in `--format json` can be smaller, marked
  `after value classes`, and a counterexample can show another trace or other values.
- `verify --symmetry` and `symmetry` in `rdra.toml`, which were experimental, are removed and
  are errors now.
- On Linux and Windows a small model takes about 55 MB of memory in place of 20 MB.

### Added

- `verify` decides an `eventually` or a `leads_to` on the symbolic engine's set where explicit
  BFS cannot finish its cone, which it left `not decided` before. Two `leads_to` on a cone of
  9,663,774,721 states take 0.1 s. A property that fails prints a lasso that replays, which
  need not be the shortest. A cone explicit BFS can finish needs no explicit run either: `verify --no-prove` of patent-ops at 3 instances takes
  22 s and 1.2 GiB in place of 160 s and 10.3 GiB. The run with `WF_vars(Next)` on a reduced
  cone is decided on the set too, so a reduced cone explicit BFS cannot finish no longer needs
  the unreduced one when the property holds there
  ([liveness on sets](docs/design/symbolic-engine.md#liveness-on-sets)).
- The whole-model run of a property its cone leaves undecided is decided on the engine's set too,
  so a model BFS cannot finish in `--temporal-budget` can get a verdict. patent-ops without the
  `.fair` of `GrantEnds` gets its counterexample in 0.9 s, where BFS had none after 400 s. The
  engine runs before BFS, on a million units of work for each second of the budget, so a run
  neither decides takes longer than before
  ([liveness on sets](docs/design/symbolic-engine.md#liveness-on-sets)).
- `verify --work <UNITS>`, and `work` under `[verify]` in `rdra.toml`, set the symbolic
  engine's work budget, which only the test variable
  `RDRA_ISH_SYMBOLIC_WORK` set before ([work budget](docs/cli-reference.md#work-budget)). A
  cone left `not decided` after the engine stopped at the budget now says so and names both
  settings, in the text, the warning, `--deny-undecided`'s error and the `undecided` lines of
  `--format json`; it named the memory limit alone, which more memory seldom fixes (#894).
- `list --kind screen-transition` writes the screen moves `navigates` declares, one row per
  `navigates`: `from, to, usecase, usecase_label, bucs, site`, so a consumer can read a
  model's screen transitions as data (`--format json` included).
- `list --kind effect`, `event-flow`, `flow-step` and `value` write what a use case's
  implementation reads from the model and no `list` kind carried: each declared write
  (`creates` to `unlinks`, through APIs too), each `raises` and `triggers`, each flow step
  with its actors, covered elements and edges, and each value of each `Enum` or variation
  column.
- `list --kind usecase` ends with `actors,permissions,media`, `api` with
  `request,responses,errors,permissions`, and `field` with `screens`.

### Fixed

- A `.has`, `.none` or counted quantifier on a `holds` body counts the rows linked to the rows
  that body compares or its `.along` path names, as the language reference says. It also asked
  for a link to every other row the use case binds, such as a second parent of a row it creates
  or a row another condition compares, so a `.none` guard let through what it should stop, and
  a `.has` guard stopped what it should let through. A model whose use case binds such a row can
  change verdict (#911).
- `verify --temporal-budget` bounds the search for a counterexample in a whole-model run that
  stopped, which had no limit: each `eventually` and `leads_to` gets the same seconds again, and
  the line of a property whose search ran out says so. At 3 instances of patent-ops the search ran for
  longer than the run.
- A cone of more than 18,446,744,073,709,551,615 states (2^64 - 1) that the symbolic engine
  counted ended as one past the state cap, with no `--max-states` given. It is decided now, and
  its whole count is printed.
- `verify` no longer panics on an `eventually` or a `leads_to` whose cone or whole-model run holds
  more than 2^64 - 1 states, and prints the whole count of a safety cone past them, which
  it printed modulo 2^64.
- The symbolic engine's order of a cone's cells takes under a second on a cone of thousands of
  cells, where it took minutes before anything else ran: a model of 34 columns at 255
  instances is decided in 1.6 s and had not ended after 10 minutes.
- BFS no longer slows to a near stop on some cones of more than about 60 million states. Its
  table of states placed them by a hash bit that every state of such a cone could share, so
  half the table stayed empty and each look-up scanned the full half. A panel of 27 flags
  and a status that had not ended after 1,500 s now ends in 316 s. No output changes.
- A cone the symbolic engine leaves to explicit BFS no longer ends `not decided` when that
  run stops at `--memory`: the engine decides it as a cone explicit BFS cannot finish,
  with the same output. This covers a cone a later pass reads (`fallback=shared`),
  one with a vacuous rule, a state no state holds or an arm never taken
  (`fallback=found_<reader>`), and one the cost guard stopped whose capped explicit run
  stops at the limit. A guarded panel of 9,440,257 states at `--memory 1GiB` ended
  `not decided`; it now ends `ok`
  ([where explicit BFS can finish](docs/design/symbolic-engine.md#where-explicit-bfs-can-finish)).

### Changed

- **`verify` can now fail on a counterexample it missed at more instances than the `bounds:` line
  prints.** The proof's escalation of an unproved rule to one and two instances more gave each run
  twenty times the memory the rule's cone took at the run's bounds, a few KB on a small cone, so
  many ended `not decided`. Such a run is now tried again within 16 MiB. On 41 models with an unproved
  rule, 9 rules end undecided in place of 31, and 10 more get a counterexample, for up to 7 s more
  per model. `--no-prove` gives the verdict of the printed bounds alone, as before
  ([proofs](docs/formal-verification.md#proofs-for-any-number-of-rows)).
- `verify` is faster on most models, with the same output. It searches the bindings of an
  `eventually` or a `leads_to` side by side. It lifts a counterexample over the states the
  reduction left, where it explored the sub-lifecycle again. It looks up in a flat table the
  class an input change moves a sub-lifecycle to. It allocates with
  mimalloc, but on macOS. On 4 cores of a Linux machine, `verify --no-prove` takes 9 to 50% less time on 13 models that ran for half a second or more,
  8 of them models no speedup was tuned on: a hotel model at two instances takes 0.7 s in
  place of 1.4 s, and insurance-claim-ops 5.5 s in place of 7.1 s. A small model takes about
  55 MB in place of 20 MB, which mimalloc reserves.
- The proof asks for the counterexample to induction (CTI) of each unproved rule in a z3 session
  that starts over, and side by side for several rules. z3 no longer gives up on a rule because of
  the rules it was asked about before, so a rule reported `z3 gave up` can now show its CTI, and
  a CTI printed before can show other values. On 4 cores with no cached proof, two random
  models on which z3 spent its whole budget take under 1 s in place of 32 s and 1.2 s in place of
  14 s, and two of the hand-written ones 0.95 s in place of 1.8 s and 0.7 s in place of 1.0 s. A
  model whose rules are all proved takes as long as before.
- `verify` with neither `-o` nor `--with-tlc` no longer prints the text of TLA+ modules nothing
  reads. It still checks the modules' names, and reads the class tables of a reduced cone back
  only on a run that prints them, as `export --kind tla` does.
- Lifting a counterexample of a reduced cone no longer explores and partitions the
  sub-lifecycle again for each trace: the lift reads the classes the reduction found. A model
  whose rules fail on a sub-lifecycle of 2.8 million states takes 5 s in place of 20 s. The
  traces are the same.
- The proof `verify` runs by default asks z3 far less. A check z3 answered stands until a lemma
  its answer used falls, where every fall made it ask all of them again, and a mined lemma
  that follows from a wider one is neither asserted nor asked. A run whose proof is reused from
  the cache asks about up to sixteen lemmas at once. On 4 cores with no cached proof, `verify` of
  oidc-auth takes 9.7 s in place of 17.6 s (2.8 s in place of 7.8 s at one instance), of insurance-claim-ops 9.9 s
  in place of 14.5 s, and of clinic-ops 6.1 s in place of 9.2 s, with the same output
  ([what a pass leaves out](docs/theory/z3.md#what-a-pass-leaves-out)).
- **The state counts `verify` prints can be smaller.** `verify` explores each cone with one value
  for each class of values no guard and no check tells apart, in a column use cases fill by choice
  (`chooses`, or a creation that leaves a variation column open). The line of such a cone reads
  `ok (13 states, after value classes)`, where it read `ok (133 states)`, and `states` in
  `--format json` is the same count. Verdicts and findings do not change; a trace may show another
  value of the same class. `verify --no-prove` of `samples/insurance-claim-ops` takes 16 s of
  CPU time in place of 24 s, and models without such columns take the same. The cone of an `eventually` or `leads_to` keeps every value of a
  column a use case changes on a row it neither creates nor deletes, since weak fairness tells
  such a step from none. `-o` and `--with-tlc` run every cone whole, with the counts as before
  ([value classes](docs/cli-reference.md#value-classes)).
- `verify` counts a cone with the symbolic engine only once explicit BFS holds 300,000 states of
  it, where it counted each cone its cost guard stopped before BFS began. Most of those cones
  end sooner, so models of ordinary size take 6% less CPU time on average, and up to a quarter less.
- `verify` no longer explores a sub-lifecycle the symbolic engine has already counted past what
  fits in `--memory`. Such a run could not end.
- `verify` reads the inputs of a reduced sub-lifecycle from tables in place of working them out
  again on every state.
- `verify` reduces an equal sub-lifecycle once where it reduced it again because the two calls
  differed only in the budget on TLA+ table cells, when no reduction on the way passes that budget,
  or in the ids their actions had before the cone was cut out. `verify --no-prove` of
  `samples/microblog-oidc` takes 11.6 s in place of 15.4 s on 4 cores, with the same output.
- `verify` decides a cone from the symbolic engine's set wherever the engine computed it within
  its cost guard. A cone a later pass reads, one with a violated property and one with a finding
  no trace shows ran explicitly again where BFS could finish them. `verify --no-prove` of
  patent-ops takes 0.4 s in place of 3.9 s, and of clinic-ops 2.8 s in place of 6.5 s (4 cores).
  Verdicts and counts are the same. A counterexample on such a cone may be another one, and
  that of a rule or an `after` may be longer than the shortest
  ([owner decision 11](docs/design/symbolic-engine.md#owner-decisions)).
- The engine's searches for a counterexample's path and for a fair cycle step by one merged
  relation a level: a path took about a sixth of the time, with traces of the same length
  ([traces](docs/design/symbolic-engine.md#stage-4-traces)).
- The symbolic engine closes a large set in one pass that learns the moves as it goes, in place
  of rounds that each built every relation and saturated the whole set again; it tries up to
  four orders of the cells in turns, within one work budget; and it reads deadlocks and checks
  its certificate in one walk each. insurance-claim-ops' `Investigation` at three instances
  (6.04 × 10^12 states) takes 18 s in place of 106 s, and at four (1.24 × 10^18 states) it is
  decided in 51 s, where it ended `not decided` after 690 s (`--memory 5GiB`, 4 cores). A cone
  within the cost guard runs as before
  ([one pass past the guard](docs/design/symbolic-engine.md#one-pass-past-the-guard)).
- The symbolic engine decides large cones about ten times faster than that again, in about an
  eighth of the memory. It searches for the order of the cells on a small part of the model, asks
  small groups of moves ahead, and stops explicit BFS early where it counts too many states for it.
  insurance-claim-ops' `Investigation` takes 1.5 s in place of 20 s at three instances, 5.5 s in
  place of 61 s at four, and at five (5.03 × 10^23 states) 95 s and 1.2 GB; oidc-auth's
  `Interaction` at three instances 7.9 s in place of 80 s. A model with cones the cost guard
  stops and BFS finishes can take up to a tenth longer
  ([variable order](docs/design/symbolic-engine.md#variable-order)).
- The work budget of the sub-lifecycle a reduction reads now bounds the merging of its states
  into classes too, 2 units a map node; before, only `--memory` did. A stop there leaves the
  cone unreduced ([work budget](docs/cli-reference.md#work-budget)).
- `verify` decides a `can_reach` on the symbolic engine's set, as it does the entity cones, so a
  cone BFS cannot finish no longer ends `not decided`. `can_reach_met.rdra` at 6 instances,
  17,895,697 states, takes 0.03 s in place of 25 s, and at 7, 286,331,153 states, is decided
  where it stopped at 4 GiB. A violation in a cone BFS can finish is still BFS's, so no
  output of such a cone changes.
- `verify` decides `always`, `stable`, `unchanged` and `precedes` on the engine's set too, with
  the same rule for a violation. BFS explored the cone of a `stable`, `unchanged` or
  `precedes` twice, once for its verdict and once for its unmet premise; one run now gives
  both. `order_stability.rdra` at 6 instances takes 16 s in place of 47 s, and at 7 its six
  properties are decided in 18 s, where two were after 60 s.
  One left `not decided` after the engine stopped at `--work` now names that budget.
- The symbolic engine's work budget on a cone is 500,000,000 units by default, up from
  100,000,000; the sub-lifecycle a reduction reads keeps 100,000,000. `--work` still sets
  both. oidc-auth's `Interaction` at three instances is now decided, in 440 s, where it ended
  `not decided` after 544 s. A cone the engine cannot decide takes longer to say so:
  clinic-ops' `Charge` at four instances 436 s, up from 184 s
  ([work budget](docs/cli-reference.md#work-budget)).
- After the symbolic engine stops at `--memory` on a cone, `verify` runs BFS on it up to
  100,000,000 states only, still reports the violations it meets, and says that the cone
  stopped at the memory limit. BFS ran on to the limit itself before
  ([where explicit BFS can finish](docs/design/symbolic-engine.md#where-explicit-bfs-can-finish)).
- `verify` no longer runs BFS to the memory limit on a cone the symbolic engine left at its
  work budget when BFS cannot finish it: BFS stops at 8,000,000 states or half of `--memory`,
  still reports the violations it meets, and the cone is `not decided` with the budget as the
  reason. A cone too large for those caps that BFS could still hold in `--memory` ran to its end
  before; raise `--work` for it ([work budget](docs/cli-reference.md#work-budget)) (#894).
- `--memory` now bounds what the symbolic engine's S partition holds as it refines: its
  tries, the memos of its operations on maps, the walks that read the class moves and the
  tables the classes are read into are charged to the pool before they grow, as its stores
  were, and the readers' projection diagrams too. On clinic-ops' `Charge` at three instances
  the engine's charge peaks at 2,648 MiB against 2,765 MiB the allocator held at most; it
  peaked at 1,786 MiB against 2,662 MiB, and through the refinement it held on average
  less than half of what the allocator held. A run with less room than the refinement needs
  now stops it for memory, and the cone runs as it does when the engine gives up.
- `RDRA_ISH_SYMBOLIC_STATS`: `held_mib` counts only what the pool covered, and a new
  `refused_mib` tells what the structures would have held with the growth the pool refused,
  so `held_mib` never passes `--memory`; the S partition's line adds `refinement_mib` and
  `classes_mib`. A projection's rows are held in a vector of exactly their count, not the
  next power of two, which the charge counted in full: on a cone whose projection has
  16,777,217 rows the engine held 2,848 MiB by its count against 2,355 MiB in use, and now
  2,464 MiB. A row that moves into the projections asked leaves the rows' charge, which
  counted it twice until the next check.
- The symbolic engine's resources are bounded by `--memory` and one work budget, in place of
  a budget of 10,000,000 projections a cone (5,000,000 an S) and caps of 4,000,000 nodes a
  diagram and 8,000,000 a map store of the S partition held. The budget counts, not times,
  the cost guard's units with two per node made: 2 × projections + relation cells / 40 +
  2 × nodes. The pool alone bounds what the diagrams and the stores hold; a run with no pool, which
  only the tests and `export`'s reduced cones make, keeps the two node caps. An S whose engine
  or refinement a pool the cone filled alone stops past 4,294,967,295 states reduces nothing,
  as one past the node caps did. A cone that passed the
  projection budget ran explicitly: one of 33,554,433 states at `--memory 4GiB` stopped at the
  limit after 34 s, `not decided`, and the engine now decides it in 7.9 s within 2.4 GB. A cone
  the nodes take past the budget gives up with `gave_up_nodes` and runs again in the other
  order of the cells, as one past the node cap did. `RDRA_ISH_SYMBOLIC_WORK` sets another
  budget, for tests, and `RDRA_ISH_SYMBOLIC_STATS` prints the work a set took (`work=`)
  ([the work budget](docs/design/symbolic-engine.md#the-work-budget)).
- One rule decides where explicit BFS gets a cone or an S and where the symbolic engine takes
  it, in place of the BFS cap (100,000,000 states) and the cap of an S the cost guard stopped
  (4,000,000 states): explicit BFS gets a run only where it can finish it, with at most
  100,000,000 states and a store, as the explicit run counts it, within half the room
  `--memory` leaves it. The route reads counts only, so it depends on `--memory` but not on
  the machine. Where the engine finished the set it reads the moves off it, and a cone whose
  store would not fit goes to the engine at once: a guarded panel of 9,440,257 states at
  `--memory 1GiB` is now decided at once, where it ran explicitly for 7 s first. A run the
  cost guard stopped, whose count is not known, runs explicitly up to the cost cap
  (8,000,000 states), or less where its store would not fit, and past that the engine takes
  it without the guard; an S the guard stopped now takes the same cap, where it ran to
  4,000,000 states. Every sample at its `// expect` flags routes as before, and clinic-ops'
  `Charge` and insurance-claim-ops' `Investigation` at three instances take the time and
  memory they took. `RDRA_ISH_SYMBOLIC_BFS_CAP` sets the most states and the new
  `RDRA_ISH_SYMBOLIC_BFS_BYTES` the store, for tests; `RDRA_ISH_SYMBOLIC_STATS` prints a
  `capped` line in place of `cost_cap`
  ([where explicit BFS can finish](docs/design/symbolic-engine.md#where-explicit-bfs-can-finish)).

- The symbolic engine's cost guard weighs a state of explicit BFS by its moves: 1 up to 15
  moves a state, as before, and 0.25 + 0.05 × moves past that, read off 64 states of the set
  so far. The engine now decides cones of many moves a state that it left to a slower explicit
  run: a panel of 4,194,305 states with 42 moves each takes 2.1 s, where it took 5.0 s, and
  clinic-ops' `Charge` at three instances takes 7% fewer instructions. Every sample at its
  `// expect` flags routes as before, and the work budget keeps its units
  ([the cost guard](docs/design/symbolic-engine.md#the-cost-guard)).

### Removed

- `verify --symmetry` and `symmetry` in `rdra.toml`, which were experimental. Passing the flag,
  or keeping the key, is an error that says to drop it; runs without them do not change. The
  symbolic engine decides the large cones the mode was for: of the samples, the test corpus and
  models written to favour the mode, none was found that only `--symmetry always` decided
  within the same memory limit, and the larger ones took longer with it.

## v5.2.0 - 2026-12-21

A minor release. The symbolic engine decides more cones itself: it leaves a cone to explicit
BFS only up to 100,000,000 states, stops at its cost guard rather than after a fixed number of
projections, bounds a reader's rows by `--memory`, and prints the counterexamples, vacuous
rules and arms never taken it finds on a run a later pass reads. Cones that ran for minutes or
hours explicitly are now decided in seconds, with the same counts, verdicts and warnings. The
GitHub release no longer ships an Intel macOS binary.

### Changed

- A reader of the symbolic engine's set no longer gives up past 1,048,576 rows of a
  projection: under `--memory` the rows and the states it fills them into are charged to the
  pool, which alone bounds them, as it bounds the engine's other structures. Such a cone ran
  explicitly: one of 25,165,825 states whose arms reader reads about 3.1 M rows took 88.7 s,
  and is now decided in 2.0 s. A run with no memory pool keeps the row cap
  ([the engine's own memory](docs/design/symbolic-engine.md#the-engines-own-memory)).

- The symbolic engine no longer gives up on a cone after 50,000 projections of the move
  generator. It asks up to 10,000,000, and its cost guard, which compares its work with what
  explicit BFS would spend on the set so far, stops the cones it would lose on, as before. An
  action that reads many cells asks one projection per value of them, and such a cone, which
  the guard finds cheap, ran explicitly: a cone of 67,108,865 states took explicit BFS 212 s
  and 4.2 GB, and the engine now decides it in 0.86 s. The engine still stops once its set
  passes the state cap (`--max-states`), where the cone falls back whatever it finds
  ([the work budget](docs/design/symbolic-engine.md#the-work-budget)).

- The symbolic engine leaves a cone it could decide to explicit BFS only up to 100,000,000
  states, not 4,294,967,295: a cone a later pass reads (`verify`'s entity cone shared with a
  safety cone, and a safety cone the safety pass runs alone), and a cone with a vacuous rule,
  a state no state holds or an arm never taken. Explicit BFS took about 4 µs a state on a
  4-core, 16 GB machine, the size of a GitHub runner, so the old limit let a cone run for
  hours; 100,000,000 states take it about 400 s. Past that count the engine decides such a
  cone with the same count, verdicts and warnings, and its cost guard no longer applies.
  `RDRA_ISH_SYMBOLIC_BFS_CAP` sets another count, for tests
  ([where explicit BFS can finish](docs/design/symbolic-engine.md#where-explicit-bfs-can-finish)).

- The symbolic engine also prints the counterexamples it finds on a run a later pass reads:
  `verify`'s entity cone, and a safety cone it shares or that runs alone. The engine reads
  such a run only past the 4,294,967,295 states explicit BFS numbers, where explicit BFS
  stopped at the memory limit and left the checks that hold undecided. Now the cone ends
  `counterexample` at the full count, with the rules that hold decided, and the later pass
  reads the traced violations as those of a complete run. A cone within that count runs
  explicitly as before.

- Past those 4,294,967,295 states, the symbolic engine also prints a vacuous rule or assert,
  a state no reachable state holds and a `.when` arm never taken, which it reads whole on its
  set. Such a cone ran explicitly and did not end: a cone of 9,663,774,721 states with a
  vacuous rule had not ended after 2 h 44 min. Now it is decided in under a second, with the
  warning a complete run prints. An action that never runs still sends the cone to explicit
  BFS, as does any of these findings within that count.

- A GitHub release no longer has an `x86_64-apple-darwin` (Intel macOS) binary; the
  macOS binary is for Apple silicon. The PyPI package never had an Intel macOS wheel. On
  an Intel Mac, install with Cargo or Nix, which build from source.

## v5.1.0 - 2026-12-19

A minor release. The symbolic engine prints the counterexamples it finds itself, and five
soundness fixes close routes by which `verify` ended `ok` on a model that fails. Those fixes
change verdicts: a run that ended `ok` can now end `not decided` (a capped run that cannot
vouch for a check) or `counterexample` (a deadlock a warning hid). A check whose new verdict
is `not decided` exits 0 as before, and 1 under `--deny-undecided`. No model that loaded
fails to load, and no sample, skill or corpus model changes its verdict.

### Changed

- The symbolic engine prints the counterexample of a violated rule, a violated `after`
  assertion and a deadlock it finds, with a trace it finds on its set, instead of running the
  cone again with explicit BFS (docs/design/symbolic-engine.md, stage 4). The trace is any
  valid one, replayed and lifted as before; a deadlock's is a shortest one to a state where that value is stuck,
  and a rule's may be longer than explicit BFS's. `RDRA_ISH_SYMBOLIC=0` prints explicit BFS's.
  A run a later pass reads, and a run that stops once every check fails with every check
  broken, still run explicitly.

### Fixed

- A value-class retry keeps exact every column the final step of an asserted `after` action
  writes. It lumped values that step could change, so a real change could match a self-loop
  and the assertion was never checked: a capped `verify` ended `ok`, sometimes with a false
  vacuity warning, on an `after` assertion that fails without the cap. Such a run now ends
  `not decided`, in explicit BFS and in the symbolic engine.
- A deadlock is a `deadlock at the bound` warning only when the move generator takes the
  way out once free slots are added. A way out whose pre- or post-guards contradict each
  other passed as blocked only by the instance bound, so a deadlock no slot clears was a
  warning and the run ended `ok`. And when a value could be stuck both at the bound and
  for good, the first stuck state found decided which was reported, so renaming a use case
  could hide the error; the permanent deadlock is now reported. Plain BFS, orbit BFS and the
  symbolic reader agree. Such a model now ends `counterexample`.
- A value-class retry rechecks each event candidate on the original system before its result
  is accepted. When the retry found a real violation, a candidate missing an event raiser was
  marked `ok` in JSON; it is now `not decided` when the recheck is capped. A complete retry
  graph no longer passes an unchecked candidate.
- A `LiftFault` or closure fault inside a value-class retry is a `tool_error`. The cone
  printed `tool_error` while the run ended `result: ok` and exited 0; it now ends
  `result: tool_error` and exits 1, in text and JSON.
- Bound escalation under `--prove` reads the verdict of the event recheck at each bound, not
  the completion of the original cone. A second rule that held could keep that cone complete
  while the recheck stopped at a cap, and the run printed `ok at N instances`; it now prints
  `not decided at N instances` and stops escalating, leaving the result at the requested
  bound as it was. A trace or lift fault at a larger bound is a `tool_error`, not a
  counterexample.
- A `.when` warning reads the row the move bound. `ValueNeverChosen` and `ArmNeverTaken`
  were judged on whichever row changed, so a self-loop or a self-transition on the bound row
  could hide the warning, and choosing the current value looked like a missed choice when
  another entity changed in the same step. Explicit, orbit and symbolic runs now pass the
  binding; for an imported graph with action labels alone, only bindings that reproduce the
  edge count.

### Internal

- CI runs the `shadow` and `formal-verify` jobs as two-part matrices on two runners each,
  which cuts a pull request's longest path from about 50 minutes to under 30.

## v5.0.1 - 2026-12-17

A patch release of soundness fixes found by auditing the theory documents against the code.
One model shape that loaded before now fails to load: a use case or API that both creates and
deletes one entity is `ConflictingEffects`, as it has been for any other write beside a delete
of the same row since v5.0.0; write the two steps as two use cases. No sample, skill or corpus
model is affected.

### Fixed

- A use case or API that both `creates` and `deletes` one entity is `ConflictingEffects`,
  sited at both lines. The build kept the create and dropped the delete without a word, so
  the step only created.
- A delete no longer waits on a child the same step `relinks` to the deleted parent. Every
  child whose key the step writes is exempt from the delete guard, as semantics.md D9 says;
  `DanglingKey_*` reports a child left naming the deleted row. The step never ran at one
  instance before.
- The exact cone of an entity keeps the event handlers that write a column one of its kept
  actions reads. It left such a handler's raised mark out, fell back to the whole system with
  `leaves a raised mark out` (a debug or `shadow` build panicked), and with slots could leave a
  created entity uncounted.
- Under `--entity`, the proof's Int range holds a bound only when its build defers the same
  errors as the run. A deferred `IntLiteralOutOfBounds` made the proof report a fault and the
  run end `tool_error` (a debug or `shadow` build panicked); it now proves over the bounds that
  build the run's system.
- Under `--with-tlc`, a violation that a safety cone's multi-worker TLC run printed, in a run
  that ended, stands when the native count passes the cone limit during the one-worker rerun
  for the shortest trace. The line read `not decided`, depending on timing; it now keeps the
  first run's counterexample with a note that the rerun was stopped.
- `refines` with an invariant established with z3 transfers a state rule of the refined model
  that z3 proves for any number of rows when the refined model's search stopped at a cap. It
  passed every rule that search did not find holding to the proof as refuted, an undecided one
  included, and printed `not transferred: <name>: undecided on the refined model`.

## v5.0.0 - 2026-12-15

This is a major release. `verify` runs a symbolic engine by default, which decides from a
reachable set the cones explicit BFS cannot finish, past 4,294,967,295 states, and a safety
cone every other route leaves undecided gets one more try on its value classes.
`check --code=run` runs a model-based property test of the service in TypeScript, Rust and Go
(experimental). A model can state that it refines another (`refines(...)`, `rdra-ish
refines`), and an overlay writes a protocol layer over an app model, with bounded retry by
`.retries(n)`. `sets` can add a constant to a column. Several soundness fixes change
verdicts: a key column compared with `null` or named in `unchanged`, a scoped run that leaves
out an event's raiser, the latch of a raise, an `after` atom on an unbound entity, and a
`.lemma()` nothing decided. Arguments the analysis used to ignore, and writes beside a delete
of the same row, now fail to load. The upgrade guide lists what to change.

### Upgrading from v4.0.0

**A lemma nothing decided is `not decided`**

- A `.lemma()` rule gets no cone of its own. When no safety cone of a selected rule holds it
  and the proof did not prove it (unproved, out of scope, or no proof ran: `--no-prove`, or no
  z3), `verify` used to end `result: ok`, false lemma or not. It now prints `lemma <name>: not
  decided (...)` with a `note:` on how to check it, a `warning: ... undecided` line, and
  `result: not decided`.
- The exit code stays 0. A CI job that must fail on anything left undecided passes
  `--deny-undecided`, which makes such a run exit 1. To decide the lemma instead, run
  `check`, drop `.lemma()` to give the rule a cone, or add the lemma the proof needs.

**`verify` runs the symbolic engine**

- A cone whose reachable set the engine computes within its budget, with every check
  holding, is decided from that set without explicit BFS. The output of a cone explicit BFS
  decided does not change. `RDRA_ISH_SYMBOLIC=0` turns the engine off.
- The engine's memory counts toward `--memory`. A cone the engine decides past 4,294,967,295
  states prints its whole count, and `--max-states` above that number bounds those cones.
- The default memory limits rise: `check`, `states` and the generators run within `6GiB`
  (was `4GiB`), `verify` within `20GiB` (was `16GiB`; BFS takes `10GiB` of it under
  `--with-tlc`). On a machine with less memory, set `--memory` or `memory` under `[check]` or
  `[verify]` in `rdra.toml`.

**Models that no longer load**

No sample, skill or corpus model is affected.

| Model | Now | Fix |
|---|---|---|
| `.global(...)` with an argument, on a property or a rule | `GlobalRequiresNoArguments` (the argument was ignored) | Write `.global()` |
| `.lemma(...)` on a `forbidden` or `invariant`, `.apart(...)` on a `creates`, `updates` or `deletes`, `.optional(...)` on a `relate`, with an argument | `LemmaRequiresNoArguments`, `ApartRequiresNoArguments`, `OptionalRequiresNoArguments` (the argument was ignored) | Drop the argument |
| A `relate`'s `.role`, `.on_delete` or `.on_update` with other than one name, or `.key` or `.references` with no name or with an expression (`.role(r, X)`, `.on_delete(cascade, X)`, `.key(X.s == b)`) | `RelateOptionArguments` (the first argument, or the bare names, were read alone) | One name in `.role`, `.on_delete` and `.on_update`; names alone in `.key` and `.references` |
| A `.role(...)` that picks a key, on any statement but a `relate`, given an expression or nothing (`.role(X.s == b)`, `.role()`) | `RoleArguments` (the `.role` was dropped) | Name the key's role, `.role(ship_to)`, or its parent id when it has none |
| A bare name or a string where a condition goes: the trailing `X` of `forbidden(E, E.s == b, X)`, `required` or `exclusive`; an `X` in `.when(...)`, `.then(...)`, a quantifier or `.assert(...)`; one after the pair in `invariant(E).when(s, b, X)`. An expression in `belongs(Buc, Business).by(...)` | `TypeMismatch` (it was left out of the rule) | Write the condition, or drop the name |
| A use case that deletes a row and also writes a column of it: a `sets` (a value, `present`, a guarded value, an addition or a copy), a `transitions` arm, a `chooses` of a column something reads, or a `drives` of a comparison on it | `ConflictingEffects` (the delete resets the row, so the write had no effect; a `transitions` arm acted only as a guard on its source state) | Drop the write. To delete only from some state, guard the use case: `holds(C, Item.st == closed)`, `applies_to(C, UC)` |
| A key column (one a relate's `.key(..)` adopts) compared with a value (`== 3`, `in (1, 2)`), or compared with `null` or named in `unchanged` when its parent has no lifecycle state | `UnsupportedComparison` (the comparison read a constant; `unchanged` left the column out) | Compare the key with `null` only; the lifecycle holds only whether it links |
| A property that compares a column of a published entity (`exposes(System, E)`), or names one in `unchanged` | `UnsupportedComparison` (`check`, `verify` and `states` stopped with a tool error) | Drop it: the lifecycle tracks no column of a published entity |
| A property that compares a column the lifecycle holds no value of (a `String` without `@null`, or a number column without `@null` that nothing writes or compares as a number), or names one in `unchanged` that a `drives` comparison reads | `UnsupportedComparison` (`check` and `verify` stopped with a tool error) | Compare a column the lifecycle tracks, or make the column `@null` |
| An `after(UC).assert(...)` atom on an entity that two `holds(...).along(...)` guards of `UC` reach through different keys | `AmbiguousAfterRead` | Keep one guard path to the entity |
| An empty `in ()` in the arguments of a property's chain call | A parse error, as everywhere else | Drop it |

Some models now load. `unchanged(E.col)` of a column the lifecycle holds no value of, which
stopped `check` and `verify` with a tool error, holds unless a `drives` comparison reads the
column. A number column without `@null` whose `@default` is `null`, on which the build's probe
failed, starts at 0. `unchanged(E.x).when(p,)`, which `check` rejected, reads the trailing
comma as part of the `when` clause.

**Verdicts that can change**

No sample changes verdict at the flags of its `// expect` headers.

| Change | Affects | Migrate |
|---|---|---|
| A `.lemma()` that no cone holds and the proof did not prove is `not decided` (#846, #847) | `result: ok` becomes `result: not decided`; the exit code stays 0 | `--deny-undecided` to fail the run; see above |
| A key column compared with `null` reads the relate's owner (#837) | It read a constant: `forbidden(Line, Line.order_ref != null)` was violated by a Line no use case links, and `== null` never was. It is now null exactly where an optional key is unlinked | None |
| `unchanged(E.col)` of a key column reads the relate's owner (#843) | It was left out of the formula: `ok` where a `relinks` moved the row to another parent, now a counterexample | None |
| A scope that leaves out every raiser of an event (`--without-usecase`, `--without-buc`, `--actor`, `--buc`) keeps the event tracked | Its handlers ran with no raise, so the run could print a counterexample no run of the model has. They now never run (`Runs_<UseCase>`), and the rule holds natively and by proof | None |
| A raise sets its latch, and a counted edge's counter, on the step's own rows, never on a `Triggered` row (#844) | A use case whose only step is a handler's first step with a `Triggered` row and the last step of another tracked event's raiser on that entity: the verdict depended on the order of event and use case ids, and can change where the handler came after the raiser | None |
| An `after(UC).assert(...)` atom on an entity no step binds reads the row a `holds(...).along(...)` guard of `UC` joins (#687) | It read every present row: it held when no row was present and failed on any unjoined row. It now fails when the path joins no row and ignores unjoined rows | None. Without such a guard the atom reads every row, as before, with `UnboundAfterRead` |
| The symbolic engine and the value-classes retry decide cones that stopped at the state cap or the memory limit | A cone that printed `not decided` can print `ok (<n> states)`, or, decided on its value classes, `ok` or a counterexample (exit 1) | `RDRA_ISH_SYMBOLIC=0` leaves cones to explicit BFS; the value-classes retry has no switch |

**Exit codes and output**

- The lines a script may match: a cone decided on its value classes prints `ok (13 states,
  133 before value classes)` or `ok (13 states, after value classes)`; an undecided lemma
  prints `lemma <name>: not decided (...)`.
- A cone that stops at 4,294,967,295 states, the most one explicit BFS run numbers, says so:
  `StateCapReached` and the undecided lines name that limit and advise `--instances`,
  `--entity` or `--buc` instead of `--max-states`.
- Under `--with-tlc`, a cone the native checker counted past 4,294,967,295 states gets no
  TLC run: `tlc: <module> [<checks>]: not decided (not run: ...)`.
- A `system` with no API is a party: its `owns` no longer warn
  `OwnedEntityWithoutApiOperation`, a `relate` with it no longer warns
  `CrossSystemEntityRelation`, and a use case that writes the entities of two parties
  without `coordinates` warns `UseCaseWritesAcrossParties`. The exit code does not change.
- `states --format csv` prints each view's diagnostics on stderr.

**Generated code and `check --code`** (experimental)

- Generate the code, the traces and the probe again: each generated file names the version
  that wrote it, so `check --code=fresh` reports `generator changed` until `codegen --code`
  writes them. The traces stay format 5. The domain code gains ceiling constants and checks
  only for a column a `sets` adds to, which no v4.0.0 model has.
- `codegen --format json` keeps format `rdra-ish codegen json 1` and adds keys: `scope`
  (`null` for the whole model), `model_hash`, an `id` on each `events` entry, and in `types`
  the `event`, `mark`, `result`, `error` and `expected-source` entries of the whole contract.
  A reader that switches on a `types` entry's `kind` must skip the kinds it does not know.
- A `[code.*]` table without `pbt` runs as before. One with `pbt` runs the property test after
  the traces; `--no-pbt` skips it.

### Breaking

- A `.lemma()` that no cone holds and the proof did not prove leaves the run `not decided`
  (exit 0; 1 under `--deny-undecided`) where it was `ok` (#846, #847).
- Verdicts change for a key column compared with `null` (#837) or named in `unchanged`
  (#843), a scope that leaves out an event's raisers (#807), a raise from a handler's first
  step with a `Triggered` row (#844), and an `after` atom on an entity a guard's path joins
  (#687). The symbolic engine and the value-classes retry decide cones that were `not
  decided`.
- Models fail to load that passed with an argument or a write ignored:
  `GlobalRequiresNoArguments`, `LemmaRequiresNoArguments`, `ApartRequiresNoArguments`,
  `OptionalRequiresNoArguments`, `RelateOptionArguments`, `RoleArguments`, `TypeMismatch`
  in a condition slot (#807, #854, #855), `ConflictingEffects` on a write beside a delete of
  its row (#817, #835), `UnsupportedComparison` on a key column, a published column or a
  column with no value (#815, #836, #837, #839, #843), and `AmbiguousAfterRead` (#687).
- The default memory limits rise to `6GiB` and `20GiB` (#728).

### Added

- `sets(UC, E.col == E.col + k)` and `- k` add a constant to a column of the row the use
  case updates ([Adding to a column](docs/language-reference.md#adding-to-a-column)), on
  `Int`, `Money` and `Decimal` columns without `@null`. A step whose result would leave the
  Int range does not run: no wrap, no saturation. BFS, TLC, the symbolic engine and the
  semantic reference read the arms the build expands at the bound; z3 reads `col + k` with no
  top and keeps the floor of `- k`, so a rule only the top keeps is unproved. TLA+ writes
  `col[p] + k` under the guard. Generated TypeScript, Rust and Go write the sum and refuse what
  the model refuses: `Rejected` below 0 (`Floor_<Entity>_<column>`) and past the column's
  ceiling (`Ceiling_<Entity>_<column>`), a named constant per column set to the top of the
  Int range the model was checked at unless
  [`[code.ceilings]`](docs/cli-reference.md#ceilings) in `rdra.toml` sets it (`default`, or
  `"Entity.column" = N`; a value below the checked top is refused); the conformance traces try
  those refusals, except past a raised ceiling. Another column or
  row as the base, `.when`, `@null` and `@derived` are `SetsOffsetUnsupported`; an addition on
  a created row is `OffsetOnCreatedRow`; beside another write of the column it is
  `ConflictingEffects`. Corpus case: `z3_offset_at_the_top`.
- `check --code=run` (experimental, TypeScript; Rust below) runs the model-based property test of a
  table that names a `pbt` file, after the traces and the self-check pass: `pbt_cases`
  generated cases (default 200) at two rows per entity, at the seed `pbt_seed` (default 0),
  printed on a `pbt:` line of the statement. `--pbt=N` and `--pbt-seed` override the keys,
  `--no-pbt` skips the test, and `--pbt` requires one in every table. `pbt = "<file>"` in
  `[code.ts]` names the file, which `codegen --code` writes with a runner and
  `check --code=fresh` compares. A failing case is replayed through the model's step
  relation in the same process, printed on stderr with the `codegen --replay -` command that
  reproduces it, and fails the run as `CodePbtService` (the service is wrong), `CodePbtCore`
  or `CodePbtOutside` (a bug of rdra-ish's generator). A project without fast-check fails
  with `CodePbtLibraryMissing`. A table without `pbt` runs its traces alone, as before
  ([The property test](docs/cli-reference.md#the-property-test---pbt),
  [In `check --code=run`](docs/design/pbt-conformance.md#in-check---coderun)).
- `check --code=run` runs the Rust property test too: `pbt = "<file>"` in
  `[code.rust]`, a `.rs` file under the crate's `tests/`, has `codegen --code` write the test
  of `--lang rust --pbt` beside the domain module `module` names, with a test `rdra_pbt` that
  makes the service with `new`; `check` runs it with `cargo test` and attributes a failing case
  as for TypeScript. A crate without proptest and proptest-state-machine as dev-dependencies
  fails as `CodePbtLibraryMissing`. The Rust test's `enabled` step takes the newest calls
  first, one action at a time, as the TypeScript one does: on clinic-ops all 90 actions run in
  each seed of 300 cases ([design](docs/design/pbt-conformance.md#the-rust-port)). The four
  faults the traces miss pass Rust's `check --code=run --no-pbt`, mutant self-check
  included, and the property test finds each.
- The Go `--pbt` test runs 200 cases by default (`PbtOptions{}`, without `RDRA_PBT_RUNS`),
  as the TypeScript and Rust tests do, not rapid's own 100.
- `check --code=run` runs the Go property test too: `pbt = "<file>_test.go"` in
  `[code.go]`, beside the probe, names the file `codegen --code` writes, the Go `--pbt` test
  bound to the service as the probe is, behind the build tag `rdra_pbt` so that the probe's
  build and run need no rapid. `check` runs it with `go test -tags rdra_pbt` (200 cases by
  default, as in TypeScript and Rust); a module
  without `pgregory.net/rapid` fails with `CodePbtLibraryMissing`, whose fix names `go get
  pgregory.net/rapid@v1.3.0`. The four faults of the reference service that `--code=run` and
  its mutant self-check pass (with `--no-pbt`) each fail the property as `CodePbtService`
  ([design](docs/design/pbt-conformance.md#in-check---coderun-for-go)).
- The `enabled` step of the experimental TypeScript `--pbt` test takes, among the calls of the actions a
  case has run least, the calls enabled last, and picks an action before one of its calls. On
  clinic-ops, cases now run all 90 actions over seeds 11 to 16, against 87: they reach
  `CounselMedication`, `HandOverMedication` and `NotifyCriticalResult`, which sit 40 to 50
  calls deep. 200 cases still take about 5 s
  ([Reaching deep states](docs/design/pbt-conformance.md#reaching-deep-states)).
- `codegen <MODEL> --replay <CASE>` (experimental) replays a case in the traces format, such
  as the counterexample of the `--pbt` property test, through the model's own step relation at
  as many rows per entity as the case names: one step check per call, then
  `TransitionSystem::replay` of the path. It prints `verdict: service` when the model agrees
  with every step (a service that fails the case is wrong), `verdict: core` with the first
  step it disagrees with (the generated core or the model port's store is wrong), or
  `verdict: outside`. The `--pbt` file prints the `--replay -` command with the case when a
  generated case fails, and its report carries it as `replay`
  ([Attributing a failure](docs/design/pbt-conformance.md#attributing-a-failure-service-or-core)).

- The experimental `--pbt <FILE>` takes `--lang rust`: a property test for proptest with
  proptest-state-machine, a module the service declares under `#[cfg(test)]` that reads the
  domain module as `super::<stem of -o>` (so `-o` must name a Rust module). It is the
  TypeScript test printed in Rust: the same model port, actions, order of checks and traces
  lines, run by the domain module's `conform`, shrunk by proptest-state-machine, with the
  `--replay -` command printed on a failure. The domain module does not change and keeps no
  dependency. On the conformance fixture's Rust reference service it finds the Rust twins of the
  four faults `check --code=run` passes in TypeScript, which the traces pass, in every one
  of 50 seeds, within 11 cases
  ([design](docs/design/pbt-conformance.md#the-rust-port)). The flake vendors the crates
  `nix/proptest/Cargo.lock` pins as `RDRA_PROPTEST`, and CI sets `RDRA_REQUIRE_PROPTEST=1`.
- The experimental `codegen --lang ts --conformance <TRACES> -o <FILE> --pbt <FILE>` writes a
  fast-check property test whose model port now runs every action
  ([design](docs/design/pbt-conformance.md#lists-of-related-rows-and-run-marks)). This
  includes the steps of a use case split into transactions, whose run marks the model port
  keeps and checks as a store must, and functions that take a list of related rows, which
  get every present row of the entity, as the model's quantifier ranges over them. Before,
  these were left out with a warning: 5 of 90 actions in clinic-ops.
- Cases of the experimental `--pbt` test create rows with the ids the model gives them (the
  lowest unused id of the entity), so a seed row that refers to a row not created yet names
  the first one created. On clinic-ops (`--conformance-states 4096`), `--replay` put 133 of
  300 sampled cases outside the model before, and puts none of 1,800 now. Cases also start on
  a trace's calls, the `enabled` step picks among the actions the case has run least and
  varies the values it held at their first, and a case takes up to 64 steps (enabled weight
  8). In 1,800 clinic-ops cases, 87 of 90 actions run, against 23 before, among them all five
  that take run marks or related rows. 200 cases take 4.9 to 5.2 s, against 8.0 to 8.6 s,
  since the `enabled` step commits on a copy only the calls it prepared
  ([design](docs/design/pbt-conformance.md#reaching-deep-states)).
- The experimental `--pbt` takes `--lang go`: `codegen --lang go --conformance <TRACES> -o
  <FILE> --pbt <FILE>_test.go` writes the same property test for `pgregory.net/rapid`, in a
  `<pkg>_test` package under the `go.mod` that names the domain package. It dot-imports the
  domain package, which stays byte-identical and does not import rapid; rapid (v1.3.0, Go
  1.25 or later) is a test dependency of the service module. The model port, the check order,
  the case shapes (the newest-first, by-action pick among them) and the `--replay -` command
  are the TypeScript test's, and `Pbt` prints the `rdra-ish pbt:` lines. On the conformance fixture's reference service it finds each of the four
  faults `check --code=run` passes in 50 of 50 seeds, within 12 cases at most, and shrinks
  each to 4 to 8 calls; 200 clinic-ops cases run 88 of its 90 actions and replay to
  `service` ([design](docs/design/pbt-conformance.md#the-go-port)).
- `verify`'s symbolic engine learns each T action of a reduced cone whose steps can move the
  class on its own reads, and reads the class part of its moves off the reduction's rise
  table ([the recanon split](docs/design/symbolic-engine.md#the-recanon-split)). It asks far
  fewer projections of the move generator, with the same set and output. On food-permit-ops
  at `--entity PermitApplication --instance-count 3` it decides the reduced cone of
  166,571,283 states that its call budget used to send to explicit BFS: at `RDRA_JOBS=1` the
  run takes 85 s at 3.3 GB peak, where it took 460 s at 17.7 GB. `RDRA_ISH_SYMBOLIC_SPLIT=0`
  learns each such action whole, on its reads plus the class key, as before.
- Overlays with requests and bounded retry (second milestone of [layered
  lifecycles](docs/design/layered-lifecycles.md#milestone-2-requests-and-bounded-retry)): a
  request is an entity of the layer keyed to the app model's row, so a row can have several
  requests in flight and a duplicate after a retry. `.retries(n)` after an `.implements(U)...commit(C)`
  sends at most `n + 1` per row: the lower model gains a counter `<u>_tries` on the row and,
  unless the block writes one, a variant derived from it and from the order of the request's
  states, which `rdra-ish refines` checks on every stutter step and then uses to transfer the app
  model's `eventually` and `leads_to` properties. A malformed `.retries` is `OverlayForm`; one
  with no request to count is `OverlayRetry`. Sample:
  `samples/formal-verification/refines_order_retry.rdra`.
- `verify` decides a safety cone that every other route left undecided at the state cap or the
  memory limit on its [value classes](docs/cli-reference.md#value-classes). It lumps the values
  of a column that only literal atoms read and only unguarded choices and literal writes set.
  The verdict is the cone's, and each counterexample is a run of the cone (`Lump.bisim` and `Lump.sub` in
  `proofs/lean/RdraIsh/Lump.lean`). The line prints both counts, `ok (13 states, 133 before
  value classes)`, or `(13 states, after value classes)` when the engine cannot count the
  cone. A cone that decided before prints the count it printed before. The TLA+ module stays
  the cone's.
- Overlays (#724, first milestone of [layered lifecycles](docs/design/layered-lifecycles.md)):
  `overlays("app.rdra").implements(U).by(S, ...).commit(C)` writes a protocol layer as a delta
  over an app model, without restating it and without editing it. The file holds delta columns
  (an `entity` with the name of an app entity adds columns to it), delta use cases, guards
  and effects on what it adds, and which use cases of the app model its steps implement; the
  tool reads the app model beside it, builds the whole lower model (`U` is replaced by its
  commit step `C`, which inherits `U`'s effects and none of its guards), derives the refinement
  mapping, and `rdra-ish refines` decides it as it decides any pair, transferring the app
  model's `after` assertions, rules and properties. `check` and `verify` load the lower model.
  `refines` also reports a commit step that never runs (`RefinesNeverRuns`) and a reached state
  that no step leaves where the app model can move (`RefinesStuck`), since a refinement of a
  model that does not run holds of nothing. `rdra-ish refines --print-elaborated` prints the
  lower model and the whole mapping as plain `.rdra`. Each fault is an error at the overlay's
  file (`OverlayForm`, `OverlayUpper`, `OverlayUnknownUpper`, `OverlayStep`, `OverlayHidden`,
  `OverlayRedeclared`, `OverlayExtension`, `OverlayEffect`, `OverlayUnsupported`). The app
  model may have modules and imports: the layer's files and the app model's see each other's
  declarations whatever they import, and an alias is read for what it stands for. The refinement
  reports a stuck state or a commit step that never runs only on a complete search.
  `samples/formal-verification/refines_order_overlay.rdra` is the order protocol written this
  way, with the verdict of `refines_order_protocol.rdra`.

- `verify` on a model with a `refines(...)` block leaves to the refinement its checks that are
  the refined model's read through the mapping (#683): a `forbidden`, `invariant`, `required`
  or `exclusive` rule of one entity, or a temporal property without `.fair(...)`, equal as built
  to the refined model's with each column, key and entity replaced by the one the mapping reads
  it from. When the refinement holds at `verify`'s bounds (by the search, or by the block's
  invariant) and the refined model's own search finds the check holding there (an `eventually`
  or `leads_to` under the variant's R15′), the check is not explored: the plan's `refines:`
  line says what the block decided, and the check prints `transferred: <name>: ok (by
  refinement: <check> on <model>, R2)` (`R3`, `R4a`, `R15′`). No cone, TLA+ module or TLC
  run reads it; the proof still tries a rule for any number of rows. `--no-refines-skip` checks
  every check here, as for a model without the block, whose output is unchanged. Lean:
  `Deep/RefinesSkip.lean` proves the renamed check reads at a state what the original reads at
  its image (`ruleHolds_ren` and the property lemmas) and composes it with the transfer
  (`skip_rule`, `skip_prop`); `scripts/check-lean-refines.sh` recomputes the equivalence on
  every dumped pair and decides each check left to the refinement on the low-level model, and a
  core test holds every such check to the low-level model's own search. The protocol sample
  states the use-case level's rule and `leads_to` itself, and `// expect verify` lines may name
  `; transferred:`, which `scripts/verify-samples.sh` reads.

- A refinement by an inductive invariant (#683, Theorem R6): `refines(..).invariant(r,
  ...).when(g, ...)` declares, as the rule `invariant(E).when(g...).then(r...)` reads, an
  invariant of the refining model. `rdra-ish refines` proves it inductive with z3 and checks
  the refinement action by action on its states, for any number of rows (Definition P per use
  case, the refined model's step lifted onto the refining model's encoding), instead of on a
  search; without z3, or with `--bounded`, on its states at the bounds. Failures name the use
  case and the condition with a state from the solver's model (`RefinesInvariant`,
  `RefinesInvariantInit`, `RefinesLocalStep`, `RefinesLocalStutter`). The lifted conditions
  are held to the native moves from every state of the invariant at the bounds, and the search
  still runs and must agree. A `refinement:` line names how the refinement was established;
  with the invariant and z3, a rule of the refined model z3 proves transfers for any number of
  rows. Lean: `Deep.Refines.checkInv` and its soundness, `checkInv_reach` and `checkInv_rule`,
  and `Refinement.holds_map_family` and `Refinement.Proj.holds_proj_family` for the composition
  at every bound; `scripts/check-lean-refines.sh` holds Rust's bounded check by the invariant to
  Lean's on every dumped pair with one, and z3's verdict to Lean's search. The protocol sample
  declares that a placed order waits for confirmation only once paid, and its `// expect
  refines` lines name `refinement=` and `; for any rows:`, which `scripts/verify-samples.sh`
  now reads.

- Temporal properties in the Lean deep embedding, and their transfer by `rdra-ish refines`
  (#683, fourth step). `Model.props` holds a model's `always`, `eventually`, `leads_to`,
  `stable`, `unchanged`, `precedes` and `can_reach` properties, with their `.along` links and
  `.present()`; `Deep/Temporal.lean` gives each its meaning per binding (D18 to D22, the
  liveness forms under `WF_vars(Next)`) and a decision on an explored graph
  (`proofs/lean/RdraIsh/GraphCheck.lean`), proved sound (`Property.decide_sound`).
  `scripts/check-lean-deep.sh` holds the engine's verdicts on every dumped model's properties
  to Lean's (450 properties, among them those of a new generator of property models), and
  plants a flipped verdict and three misread bindings. `refines` now transfers the refined
  model's `always` (R2), `stable` and `unchanged` (R3, on every step, the stutters included)
  and `precedes` (R4a, on every trace) properties that hold there, with the refinement alone;
  `Deep.Refines.check_always`, `::check_stepProp` and `::check_precedes` prove it. Lean decides
  the refined model's liveness verdicts itself: `Deep.Refines.check_prop_leadsTo` no longer
  takes them as a hypothesis, and `scripts/check-lean-refines.sh` compares them with Rust's.
  The order sample's refined model gains a `stable` and a `precedes`, which transfer.

- `entity X "…" @per(Parent) { … }` (#689): each `Parent` row has exactly one `X` row from the
  start, joined 1:1, at the status `none "Not issued"`, which use cases leave by a
  `transitions` arm instead of `creates`. It is sugar for the explicit encoding (`none` first
  and `@default(none)` on `status`, or `status: Enum(none, issued)` when none is declared, and
  `relate(X, Parent, 1:1)`), so the transition system is unchanged: random models and
  `samples/microblog-oidc`, whose code and tokens are now `@per(Grant)`, build the system of
  their explicit form (`ts_dump`). `check` rejects a `creates`, `deletes`, `links`, `relinks`
  or `unlinks` of `X`, an `updates` of `X` beside a `creates` of its parent, a repeated
  `relate`, a `status` that cannot start at `none`, and a `@per` of itself or in a cycle.
  `Deep.per_one_child` (`proofs/lean/RdraIsh/Deep/Per.lean`) proves that in every reachable
  state each parent slot has exactly one present `X` row naming it. Claim F5 of
  docs/theory/frontend.md.
- A bare name that declarations of several kinds share resolves by the kind of the slot it is
  written in (#689): an actor and an entity may both be `Member`, since `performs` takes the
  actor and `reads`, `relate`, `Member.status` and `.along` the entity. It is an ambiguity
  error only where the slot takes more than one of the kinds; `kind::Name` still picks one.
  The language server's go to definition, references, rename, hover, inlay hints and code
  lenses read each name as the analysis resolved it. Claim F6.
- `refines(..).variant(cond, ...)` and the transfer of liveness (#683, third step): the
  variant is the number of present rows that meet each condition, summed, and `rdra-ish
  refines` checks on its search that every stutter step that changes the state lowers it
  (`RefinesVariant`, with the trace, otherwise), that every mapped step that changes the state
  changes the image, and where the model stops while its image can move. It then decides the
  refined model's `eventually` and `leads_to` properties under `WF_vars(Next)` alone and prints
  `transferred: <name>` for each that holds there: it holds of the refining model read through
  the map under its `WF_vars(Next)` (R15′), or, when the model can stop where the refined one
  moves, on its behaviours that never stop (R14′). A property the refined model holds only
  under its `.fair(...)` does not transfer (R13). R14′ and R15′
  (`Refinement.lean::leadsTo_map_ch`, `::leadsTo_map_wfNext_ch`) ask the variant and the change
  of the image only of the steps that change the state; `Deep/Refines.lean` proves Lean's
  checks of them sound (`Refines.check_leadsTo`), and `scripts/check-lean-refines.sh` holds
  `refines` to them on every dumped pair. The order sample's two liveness properties transfer
  to its protocol model.
- `rdra-ish refines` transfers the refined model's verdicts (#683, second step): after a
  passing check it decides the refined model's state rules and `after` assertions by that
  model's own search at the same bounds and prints `transferred: <name>` for each that holds
  there, which then holds of the refining model read through the map (R2 for a state rule;
  R3a for an `after`, on the steps mapped to its use case that change the image), at those
  bounds. A check the refined model breaks, and its temporal properties and `can_reach` goals,
  print `not transferred: <name>` with the reason; `--no-transfer` skips the step.
  `Deep.Refines.check_rule` and `Deep.Refines.check_after` prove the two transfers for the
  Lean checker, and `scripts/check-lean-refines.sh` holds the report to Lean's own on every
  dumped pair. `samples/formal-verification/refines_order.rdra` gains `paid`, `Pay` and a
  rule that transfers, and a `// expect refines` line may name the checks
  (`ok; transferred: A B; not transferred: C`). Claim N19 of docs/theory/claims.md.
- `refines(...)` and `rdra-ish refines` (#683, first step): a model can state that it
  refines another one, mapping each entity and state column of the other model to one of its
  own and each of its use cases to a use case of the other model or to a stutter
  (`refines("order.rdra").maps(Order.status, Order.status).maps(RecvAck, Place).stutter(SendReq)`).
  `rdra-ish refines` builds both at the same bounds and checks, on a search of the refining
  model, that every initial state maps to an initial state of the other, and every step to a
  step of its use case there or, for a stutter, to no change (docs/theory/refinement.md,
  Theorems P1, R6a). A stutter whose writes touch no mapped column is not compared (Lemma P2).
  A failure prints the trace to the step, its image in the other model, and the step it
  should have been (R4). The Lean checker of `proofs/lean/RdraIsh/Deep/Refines.lean`, proved
  sound (`Refines.check_sound`), is held to it on about 400 model pairs with planted faults
  (`scripts/check-lean-refines.sh`, in CI's `formal-verify`). `scripts/verify-samples.sh`
  reads `// expect refines` lines; `samples/formal-verification/refines_order_protocol.rdra`
  refines `refines_order.rdra`. `fmt` prints a `refines` block one map per line. The other
  model's verdicts are not carried over yet.
- `verify --havoc-split` (#682, experimental, off by default): each invariant and after-assert
  of a safety cone is decided first on a havoc split of the cone, which keeps the side the
  check reads whole (grown from one party's entities or one variable it reads) and the rest
  only as its writes to what that side reads. A pass there is a pass on the cone (Theorem A29
  of docs/theory/cones.md, with a Lean proof in `proofs/lean/RdraIsh/Havoc.lean`); a
  violation refines the split up to four times, then the cone runs as before. Every split
  passes a run-time check of its definition (`havoc_faults`) before a verdict reads it. At
  `RDRA_JOBS=1`, the safety pass takes 0.59 s in place of 1.65 s on clinic-ops (a cone of
  85,154 states decided on one of 21), 6 ms in place of 187 ms on patent-ops (47,593 states on
  five systems of 2,689 together), and 1.03 s in place of 1.51 s on microblog-oidc, where
  three of five cones are decided on the split; the entity cones, which the split does not
  touch, take most of each run. `RDRA_ISH_HAVOC_STATS=1` prints each cone's cuts.
- `samples/microblog-oidc`: a microblog on top of OpenID Connect sign-in. The RP's session
  and the OP's code, access token and refresh token guard each other and cycle, the case
  #682 measures; the posts and likes see the protocol only through one sign-in guard.
- Parties (#686): a `system` that contains no API is a party. Its `owns` declare which side
  owns which entities without adding an API, so no transaction group or step changes. A
  party's `owns` no longer warns `OwnedEntityWithoutApiOperation`; a `relate` with a party on
  either side no longer warns `CrossSystemEntityRelation`; `coordinates` needs no API on a
  party's side. The new warning `UseCaseWritesAcrossParties` reports a use case that writes
  entities of two parties without `coordinates`. `entity_parties` and `usecase_parties` in
  rdra-ish-core map each entity and use case to its party, for #682's split.
  `samples/microblog-oidc` declares `OpenIdProvider` and `RelyingParty`; its `verify` output
  is unchanged.
- A branching `.along` path (#688): `holds(..).along(A, B, {C, D})` follows `A` to `B` once
  and joins `C` and `D` each from that `B` row, so one condition reads two siblings of one
  parent. Only a `holds` body takes a brace, as the last element of its path. A brace of one
  entity is the path without it. New errors: `AlongBranchOutsideHolds`,
  `AlongBranchWithoutStem`, `AlongBranchRepeated` (a braced entity named twice or already on
  the path: the guard reads one row per entity, so the branch could only rejoin that row), and
  `AlongBranchCounted` (a quantifier counting an entity on a branching path). An `after`
  atom on a braced entity reads the row the guard joins. `fmt`, the LSP (rename, highlighting)
  and the grammar in `docs/theory/syntax.md` know the brace. The reference interpreter now
  reads `holds` bodies with `.along`, plain or branching (without `.role` or a quantifier),
  and agrees with the builder on them. The Lean deep embedding has no place for a path read
  yet, so `to_deep_json` refuses such a model with its reason.
  `samples/microblog-oidc` guards `StartRefresh` with `CanRefresh`, which reads the session's
  access token and refresh token on one grant.
- `verify --format json` (#822) prints the run as one JSON object on stdout: the bounds, the
  `result:` and `tlc_result:` verdicts, the proof, one entry per check with its cone, states
  and verdict, the undecided findings, and the violations with their traces. A native trace
  also has structured `steps`, as `states --format json` prints a witness. A check that
  escalation fails at more instances gets a second `violated` entry with
  `escalated_instances` (#827) ([JSON output](docs/cli-reference.md#json-output)).
- `diagram --event <ID>` (#819) draws the causal chain that starts at the named events: the
  use cases that raise them and the use cases they trigger, transitively. Every kind takes
  it, one scope flag at a time.
- `states --screen <ID>` and `--screens` (#820) project the lifecycle onto screens: per
  screen, the state patterns of the entities it shows, which use cases are enabled there, and
  where it navigates, as a table, CSV or JSON (`rdra-ish screen-states json 1`)
  ([Screen states and actions](docs/cli-reference.md#screen-states-and-actions)).
- `codegen --format json` gains `model_hash`, the whole model's fingerprint that generated code
  carries, and slices the contract by `--buc`, `--usecase`, `--entity` and `--event` (#821,
  #828). The slice keeps the entries of the full contract it needs, unchanged and in order, and
  names what was asked for under `scope`
  ([The JSON contract](docs/cli-reference.md#the-json-contract)).

### Changed

- `verify` no longer ends `result: ok` when a `.lemma()` rule was decided by nothing: no
  safety cone of a selected rule holds it (a cone holds a rule when its vars include every var
  the rule reads), and the proof left it unproved (or out of scope) or did not run
  (`--no-prove`, or no z3; the line then ends `the proof did not run`, and the note says to
  let the proof try it). Such a lemma prints
  `lemma <name>: not decided (...)` with a `note:` that says how to check it (`check`, drop
  `.lemma()` to give it a cone, or add the lemma the proof needs), the run ends `result: not
  decided` with a `warning: ... undecided` line (exit 0; 1 under `--deny-undecided`), and
  `--format json` lists it under `checks` (`verdict: not_decided`, `cone: null`), `undecided`
  and `proof.unchecked_lemmas` (with `proof: null` in `checks` and no `proof` object when no
  proof ran). Before, such a lemma, false or not, left `result: ok`. A
  violation elsewhere still makes the run `counterexample`; a lemma the proof proves or a cone
  checks changes nothing ([`.lemma()`](docs/language-reference.md#cross-entity-constraints)).
- A use case that deletes a row and also writes a column of that row, by a `sets` (a value,
  `present`, a guarded value, an addition or a copy), a `transitions` arm, a `chooses` (of a column
  something reads), or a `drives` of a comparison on it, is `ConflictingEffects`. The delete resets every column of
  the row to base, so the write had no effect, and a `transitions` arm beside the delete
  acted only as a guard on the source state. To delete only from some state, guard the use
  case with a condition (`holds(C, Item.st == closed)`, `applies_to(C, UC)`)
  ([Deleting a parent](docs/language-reference.md#deleting-a-parent)).
- Under `--with-tlc`, a safety cone the native checker counts past 4,294,967,295 states
  (`u32::MAX`, the most one explicit BFS run numbers), which only the symbolic engine decides,
  gets no TLC run: its line reads `tlc: <module> [<checks>]: not decided (not run: the native
  checker counted <n> states, over TLC's limit of 4294967295 for a cone)`, and `tlc_result:`
  is that of the runs TLC made. TLC, at about 10^5 states a second, never ended on such a cone,
  so `verify --with-tlc` did not finish on the model. A TLC run that started before the count
  came is stopped once it comes; a violation TLC printed by then still counts. A cone checked
  in such a cone does not run either, and says so: `not decided (not run: checked in
  <module>, whose <n> states the native checker counted are over TLC's limit of 4294967295
  for a cone)`.

- `verify` runs [the symbolic engine](docs/design/symbolic-engine.md) by default: a cone, plain
  or reduced, whose reachable set it computes within its call budget and cost guard, and whose
  checks it reads with no finding, is decided from that set without explicit BFS. The output
  does not change; on the samples `verify` takes as long or less (food-permit-ops 42% less,
  clinic-ops 23%) and up to 21% less peak memory. `RDRA_ISH_SYMBOLIC=0` turns the engine off
  and leaves every cone to explicit BFS. The engine keeps every decision it certifies, at any
  `--memory`: a cone that stops at the limit with the engine off may get its verdict with it
  on. A decided cone holds no store, so the cones after it have more room and may finish too.

- `verify`'s symbolic engine decides a cone past 4294967295 states (`u32::MAX`), the most one
  explicit BFS run numbers, and prints its whole count under `RDRA_ISH_SYMBOLIC_STATS`. Such a
  cone stopped at that limit or at `--memory` before; with the engine off it still does. A
  `--max-states` above `u32::MAX` now bounds the cones the engine decides, and one under a
  cone's count leaves that cone to explicit BFS, which stops there as before.

- More cones past 4294967295 states get a verdict from `verify`'s symbolic engine. A safety
  cone whose system an entity cone shares, which explicit BFS ran in the entity pass for both,
  is decided from the engine's set: oidc-auth's `Cone_Forbidden_Interaction_1` at
  `--entity Interaction --instance-count 2` now prints `ok (17054689965 states)` in about
  13 s, where it printed nothing in 150 s. The engine's call budget grows with the states it
  has counted, from 50,000 calls to one per 5,000 states, up to 10 M, so that a cone too large
  for explicit BFS can finish; the cost guard still sends a smaller cone to explicit BFS when
  that is faster. A cone the cost guard stops whose explicit run passes 8,000,000 states goes
  back to the engine without the guard: clinic-ops' `--entity Room --instance-count 3` now
  prints `result: ok` in 14 s, where it printed nothing in 95 s. The same cap applies to a
  safety cone the safety pass runs alone, which the engine then decides at any count, and to
  the rewritten cone of the value-classes retry. clinic-ops' `--entity Encounter --instance-count 3` now prints `result: ok` in 68 s, where it
  printed nothing in 300 s, and `--entity Appointment` prints the same lines in 33 s instead
  of 68 s. A reduction whose sub-lifecycle the engine counts past that limit without
  classifying it leaves the cone unreduced at once, instead of running the sub-lifecycle
  explicitly until it stops there. A cone up to that count prints what it printed before.
- `verify`'s symbolic engine counts its own memory in `--memory`, in the pool explicit BFS
  charges its stores to: the set's diagram, saturation's memos, the projections it asked,
  the moves it learned, its relations, and an S partition's map, set and tuple stores. Where
  the limit refuses them, the engine gives up (`fallback=gave_up_memory` under
  `RDRA_ISH_SYMBOLIC_STATS`) and the cone runs explicitly, as with the engine off. Before,
  the engine's memory was outside the limit: oidc-auth's Interaction cone at three instances
  under `--memory 256MiB` peaked at 2.6 GB, and peaks at 1.9 GB now (1.6 GB with the engine
  off). At the default limits nothing the samples print changes.

- `verify`'s symbolic engine chooses its variable order per system. Besides FORCE's order over
  the cells each action reads and writes, it computes FORCE's order over the cells each
  binding of an action reads and writes, and keeps the one under which the actions' reads and
  writes span fewer levels. A cone, or an S partition, that passes the node cap or `--memory`
  in the bindings' order runs again in the actions' order, so a cone the engine decided
  before is still decided, with the same count. At `--instance-count 3` food-permit-ops' reduced cone of
  119,235,450,105 states now fits the node cap (1.9 M nodes at its peak where it needed
  13.3 M) and is decided in about 10 s instead of falling back to explicit BFS, which does not
  end. The samples at their `// expect` flags print the same and retire 0.4% fewer
  instructions in all. `RDRA_ISH_SYMBOLIC_ORDER=actions` keeps the actions' order everywhere.

- `verify`'s safety pass also decides from the symbolic engine's set a safety cone that no
  entity cone shares, once the engine counts it past 4294967295 states, with every check
  holding and none vacuous. Such a cone printed `not decided` at the memory limit and now
  prints `ok (<count> states)`. A cone that may run up to instance symmetry or has a havoc
  split runs as before, and a cone up to that count prints what it printed before.

- The default memory limits rise: `check`, `states` and the generators run within `6GiB`
  (was `4GiB`), and `verify` within `20GiB` (was `16GiB`; BFS takes `10GiB` of it under
  `--with-tlc`). `memory` under `[check]` or `[verify]` in `rdra.toml`, and `--memory`, still
  set the limit.
- `verify` generates fewer moves from scratch, with the same output (#709). Each thread that
  expands states keeps, per action, a cache of the action's moves keyed by the bytes of the
  cells a step of it reads (`step_reads`: what its guards read by `pred_reads`, its
  transitions' vars, the clock, and the existence of the entities its params bind), as LTSmin's
  `--cache` does on its read matrix. A hit compares the whole key, never only a hash, and hands
  on the state with the writes the moves recorded, in the order the generator would. A probe
  run first found that 99.6% to 100% of an action's look-ups on the five default samples read
  values it had read before, with keys of 1 to 22 bytes; the cache as built hits 89.6%
  (insurance-claim-ops) to 99.9% (clinic-ops) of them. A key is up to four
  8-byte windows of the state, the bytes outside the action's cells zeroed; an action whose
  cells need more windows (3.1% of food-permit-ops' look-ups, 8.5% of insurance-claim-ops',
  1.4% of oidc-auth's) or whose first 1,024 look-ups hit less than half the time is generated
  uncached. Per thread and run the tables take 512 entries per action and at most 16 MiB of
  moves; they are not charged to `--memory`, whose stop must not depend on the thread count
  (docs/cli-reference.md, "Memory limit"). The closure check never reads a cache. At
  `RDRA_JOBS=1` with `--no-prove`, callgrind counts 9.5% fewer instructions on patent-ops
  (39.6 to 35.8 billion), 13.8% on clinic-ops (125.5 to 108.2), 12.2% on food-permit-ops
  (199.1 to 174.7), 4.2% on insurance-claim-ops (411.9 to 394.4) and 13.0% on oidc-auth at
  one instance (49.8 to 43.3), at the same peak RSS. User CPU moves less than the instructions, within
  this machine's run-to-run noise: over five runs each, the median is 3.8% lower on
  patent-ops, 4.1% on food-permit-ops and 6.1% on oidc-auth, 0.6% on insurance-claim-ops, and
  5.8% higher on clinic-ops (1.1% at the minimum). A debug or `shadow` build recomputes every hit
  uncached and compares the moves (`step_cache`); about 5% more time on a `shadow` verify of
  clinic-ops. A `perf` build prints the look-ups as a `perf-steps` line, which
  `scripts/perf-tables.py` reads.
- `verify` evaluates fewer state rules during the search, with the same output (#710). When the
  BFS admits a state reached by a move, it skips each rule that reads no cell the move changed
  (the rule's binders' existence and every slot of each var it reads, so a rule that
  quantifies or counts reads every slot of that entity), compared on the packed rows of the
  state and its parent: the parent already satisfied the rule. The closure check still
  evaluates every rule on every stored state. At `RDRA_JOBS=1` with `--no-prove`, callgrind
  counts 7.5% fewer instructions on patent-ops (43.6 to 40.4 billion) and 0.1% fewer on
  clinic-ops, whose cones read few rules; patent-ops takes about 7% less user CPU, at the same
  peak RSS. Under the `shadow` feature every skipped rule is evaluated anyway and must hold,
  and the rules found violated are held to an evaluation of every rule (`rule_skip`). The
  incremental hashing #710 also proposed was not made: a packed state is 8 to 10 bytes, so the
  whole hash costs about 0.15% of the instructions, less than a per-cell update would.
- `verify` spends a little less per state generating moves, with the same output (#713). Each
  param's candidate slots and the row tests they must pass are worked out once per system as a
  test that every action's param with the same test shares, and a state's mask for each such
  test is computed once, when the first action reads it, rather than once per action. At
  `RDRA_JOBS=1` with `--no-prove`, callgrind counts 2.3% fewer instructions on patent-ops
  (43.6 to 42.6 billion) and 2.9% fewer on clinic-ops (128.9 to 125.1); user CPU moves within
  noise. Under the `shadow` feature the shared masks are held to each action's own
  (`each_planned`, now in `explore/moves/reference.rs`), counted as `enable_mask`.

- `verify` is faster with the same output: entity cones that differ but reduce to one system
  are explored once (#296). The entity pass plans each cone (its reduced system, its caps and
  the checks it evaluates) before it explores any, and a cone whose plan equals an earlier
  cone's takes that cone's run, compared with `==` on the whole plan; a run that stopped is not
  shared. insurance-claim-ops explored one 4.58-million-state system twice, and oidc-auth at
  `--instance-count 1` two systems three times each. Under the `shadow` feature each shared
  run is held to a fresh run of the cone's own plan (`shared_cone`).

- `verify` generates successors with less copying and allocation, with the same output (#296).
  Each param's candidate slots are one bit mask, so an action that cannot run costs a few
  byte compares and no cleared array; a reduced step copies a state's key, input bytes and
  class representative a run of adjacent vars at a time and writes a class move's successor
  where the move list holds it; a step's open choices are made in place in one state rather
  than cloned per combination; a chunk of 128 states is expanded into the buffers of the
  chunk read before it; a quantifier's binders, a short packed word and a hash's tail no
  longer allocate or call `memcpy`. At `RDRA_JOBS=1` patent-ops retires 18% fewer
  instructions (62.3 to 51.2 billion, callgrind), the five runs of `scripts/perf-tables.py`
  take 17% to 26% less user CPU (91 s to 74 s together), and food-permit-ops's entity pass
  allocates 2.6 GB where it allocated 20.4 GB. Under the `shadow` feature the masks are held
  to the `each_enabled` twin as before, and each new fast path to a twin of its own:
  `reduction_runs`, `fork` and `recycled`.

- `verify` spends less after each search, with the same output (#296). The deadlock pass reads
  a column's and a slot's cells of every stored state once, into a byte per state, rather than
  two packed cells per edge and per state, and keeps no per-column vector past the slot it
  decides; it and `can_reach` build a graph's predecessors alone, and its successors only to
  walk from a finding they report. The closure check of a run writes each stored state's moves
  into buffers it keeps from one state to the next, and on an unreduced system walks the
  bindings in their order rather than listing them. At `RDRA_JOBS=1` with `--no-prove`,
  callgrind counts 15% fewer instructions on patent-ops (51.2 to 43.6 billion) and
  insurance-claim-ops (513.2 to 432.9), 12% fewer on clinic-ops and on oidc-auth at
  `--instance-count 1`, and 9% fewer on food-permit-ops; the five runs of
  `scripts/perf-tables.py` take 3% to 20% less user CPU (75 s to 66 s together), and peak RSS
  falls from 164 to 136 MB on patent-ops and from 756 to 619 MB on food-permit-ops.
  Under the `shadow` feature the deadlock scan is held to the scan it replaces
  (`first_stuck`), the closure check's moves to the moves it read before (`closure_moves`),
  and the predecessors built alone to the whole adjacency (`backward_adjacency`).

- `verify` computes the quotient of a sub-lifecycle in less time, with the same output (#296).
  The partition refinement splits blocks by the rises in the same worklist passes as by the
  silent edges, rather than alternating a whole stuttering refinement with a signature pass
  per round; where a block holds a silent cycle, the cycles inside blocks are contracted to
  one node first. Each state's label is read off the packed rows cell by cell into one word
  rather than projected into a state of its own and hashed, and a rise's source is told to
  be its class's representative by its index rather than by unpacking it. At `RDRA_JOBS=1`
  with `--no-prove`, callgrind counts 8.5% fewer instructions on food-permit-ops (218.9 to
  200.2 billion) and 12.3% fewer on oidc-auth at `--instance-count 1` (58.1 to 51.0); the
  partition itself retires 48% and 51% fewer. Under the `shadow` feature the partition is
  held to the sweeps as before (`quotient_blocks`), the labels to the projections they
  replace (`initial_labels`), and the representative's index to its bytes (`rep_index`).

- An `after(UC).assert(...)` atom on an entity no step of the run binds reads the row a guard
  of the use case joins to the run's rows (#687): a `holds(...).along(...)` applied to `UC`
  whose path reaches the entity from an entity the last step binds. The assertion holds when
  some row the path joins satisfies it after the run, the guard's own reading of its path.
  Before, such an atom read every present row and warned `UnboundAfterRead`, which it still
  does when no guard path reaches the entity. Two guard paths that reach it through
  different keys are the new error `AmbiguousAfterRead`. `samples/microblog-oidc` states its
  sign-in rules as `after` assertions, and `check --guards` lists `AuthorSignedIn` and
  `LikerSignedIn` as protecting them. A verdict can change: such an atom used to hold
  vacuously when no row was present and to fail on any unjoined row; it now fails when the
  path joins no row and ignores unjoined rows.

### Fixed

- A use case whose only step is both a handler's first step, with an extra `Triggered` row
  (`needs: an existing <E> its event was raised on`), and the last step of a raiser of another
  tracked event on `<E>` set that event's latch on the `Triggered` row too, or not, by the ids
  of the events and use cases: renaming an event could change a verdict, and a cone that
  kept the second latch and left out the first panicked in `restrict.rs` (a tool error with
  no verdict). A raise now sets the latch, and a counted edge's counter, on the step's own
  rows alone, never on a `Triggered` one, and a counted edge counts those rows alone when it
  decides `UncountedTrigger`. A model where the raised event's handler came after the raiser
  in that order (by event id, then use case id) can change verdict.
- `unchanged(E.col)` of a key column (one a relate's `.key(..)` adopts) was left out of the
  formula, so `verify` reported `ok` where a `relinks` step moved the row to another parent.
  It now reads the relate's owner, in BFS and in the TLA+ emission (`Case_owner_Handler'[b0] =
  Case_owner_Handler[b0]`); a key to a parent with no lifecycle state is
  `UnsupportedComparison`. The semantic reference's deep model leaves such a property out, as
  Lean's `unchanged` names columns only.
- A rule, a condition or a property that compared a key column (one a relate's `.key(..)`
  adopts) with `null` read a constant: `== null` was false and `!= null` true, with
  no diagnostic, so `forbidden(Line, Line.order_ref != null)` was violated by a Line no use
  case links and `forbidden(Line, Line.order_ref == null)` never was. The key's null is now
  read through the relate's owner, null exactly where an optional key is unlinked. A
  comparison of a key column with a value (`== 3`, `in (1, 2)`) is the build error
  `UnsupportedComparison`, since the lifecycle holds only whether the key links.
- A property that compares a column of a published entity (`exposes(System, E)`), or names
  one in `unchanged`, stopped `check`, `verify` and `states` with a tool error. It is the build
  error `UnsupportedComparison`, as the semantics promise: the lifecycle tracks no column of a
  published entity.
- `unchanged(E.col)` of a column the lifecycle holds no value of (a `String` without `@null`,
  or a number column without `@null` that nothing writes or compares as a number) stopped `check` and `verify` with a tool error. No effect writes such a
  column, so `unchanged` of it holds; with `.when`, the condition and the other columns are
  checked as before. A `drives` of a comparison over the column moves its value with no
  variable to show it, so there it is the build error `UnsupportedComparison`, as a property
  that compares such a column is. The semantic reference reads it the same way.
- A scope that left out every raiser of an event (`--without-usecase`, `--without-buc`,
  `--actor`, `--buc`) built the event as free, so its handlers ran with no raise: `verify
  --without-usecase Exec` printed a counterexample `Req; Handle` on a model where only `Exec`
  raises the event that starts `Handle`, and no use case that never runs. Whether an event is
  tracked is now read on the whole model, and its mark entities with it: a left-out raiser sets
  no mark, so such a handler never runs (`Runs_Handle`), and the rule holds natively and by
  proof. A counterexample of a scoped run is now always one of the whole model.
- `.global(...)` with an argument, on a property or a rule, is the error
  `GlobalRequiresNoArguments`. The argument was ignored, so `property P
  eventually(E.s == b).global(Zq9.s == b)` passed `check` with a name nothing declares.
- `.lemma(...)` on a `forbidden` or `invariant`, `.apart(...)` on a `creates`, `updates` or
  `deletes`, and `.optional(...)` on a `relate` with an argument are the errors
  `LemmaRequiresNoArguments`, `ApartRequiresNoArguments` and `OptionalRequiresNoArguments`.
  The argument was ignored, so `forbidden(E, s == b).lemma(Nope)`, `creates(U, E).apart(Nope)`
  and `relate(A, B, N:1).optional(Nope)` passed `check` with a name nothing declares.
- An argument the analysis did not read is an error, so a name nothing declares there no longer
  passes `check`. A `relate`'s `.role`, `.on_delete` and `.on_update` take exactly one name and
  its `.key` and `.references` one or more (`RelateOptionArguments`): `.role(r, X)`,
  `.on_delete(cascade, X)` and `.key(X.s == b)` read the first argument or the bare names
  alone. A `.role(...)` that picks a key takes names (`RoleArguments`): `.role(X.s == b)` and
  `.role()` were dropped. A name or a string where a condition goes is `TypeMismatch`: a
  rule's trailing `X` in `forbidden(E, E.s == b, X)`, `required` or `exclusive`, an `X` in
  `.when(...)`, `.then(...)`, a quantifier or `.assert(...)`, and one after the pair in
  `invariant(E).when(s, b, X)` were left out of the rule. An expression in
  `belongs(Buc, Business).by(...)`, which takes media and quoted strings, is `TypeMismatch`.
- An error in the conditions of a `.has(...)`, `.none(...)` or count that names its entity
  in them (`.none(Loan.status == open, Loan.nope == open)`) is reported once, not twice.
- An `offset` (`E.n == E.n + 1`) or an empty `in ()` in the arguments of a property's chain
  call, such as `.global(...)`, is a parse error, as it is everywhere else outside `sets`.
- A property that compares a column the lifecycle holds no value of, such as
  `always(Item.title != code)` over two String columns without `@null`, stopped `check` and
  `verify` with a tool error (#815). It is the build error `UnsupportedComparison`, as the same
  comparison in a rule is.
- `unchanged(E.x).when(E.x == 1,)`, with a trailing comma, read the `.when(...)` as a chain
  call of its own, which `check` rejected, while `fmt` printed it without the comma as the
  `when` clause (#850). The clause takes an optional trailing comma, as every argument list does.
- The semantic reference read a number column without `@null` whose `@default` is `null` as
  null, where the builder starts it at its unset value, so the build's probe failed on every
  whole-scope build of such a model (#841). It now starts the column at 0.
- A build error that `--entity` defers outside the selected cones, such as `DomainTooLarge`
  on a column a selected rule reads, no longer panics (#812).
- `states` prints the build error of an entity with no state axes; it exited 1 with no error
  line. `--format csv` prints each view's diagnostics on stderr and keeps stdout CSV (#811).
- The experimental `--pbt` test no longer writes an interleaving (`I`) whose first call the
  model refuses even alone, such as a create of an id in use; it writes that call's refusal.
  Its model port checked a triggered use case's raise before the core, while the traces and
  `--replay` take the functions' kind. On a model whose triggered use case has a condition,
  the model port failed its own traces and `pbt()` ran no case. The model port now checks in
  the model's order: the rows, the core (with the event's ids), then the raise, whose
  refusal alone has any kind (`-`), as in the traces. Generated refusals of a call that
  names an event have the model's kind again, and `--replay` gives an event that names
  another row than the one loaded `InvalidArgument`, as the core does
  ([order of checks](docs/design/pbt-conformance.md#refusal-kinds)). A service that checks
  the raise before the core already failed the traces on such a call. One case is new to
  `--pbt`: a call that names an event and a missing row is `NotFound`, which the traces do
  not try. The reference services of the tests now check the raise last. The traces and the
  domain code do not change.
- The experimental `--pbt` model port checked the run mark a later step of a split use case
  continues before it loaded the step's rows, with any kind, while the traces and `--replay`
  take the functions' kind. On a model whose later step moves a row the core also refuses to
  move, the model port failed its own traces and `pbt()` ran no case. It now checks the mark
  in the same place as a raise: after the rows and the core. Generated refusals of such a
  step have the model's kind, and a missing row is `NotFound`, which `--replay` now requires
  too where it took any kind. The reference services of the tests check the mark last. The
  traces and the domain code do not change.
- `--memory` bounds the memos the loop marks of a symbolic S partition keep across their
  rounds. They were held outside the pool: 1.5 GiB of tables on clinic-ops at `--entity
  Charge --instance-count 3`. They are now charged as the partition's stores are, and where
  the pool refuses them the S partition stops for memory as it does when its maps do not fit:
  S runs explicitly, or the cone runs again alone in a crowded pool.
- An S partition read off the symbolic engine's set no longer loses loop marks when its map
  store fills up while the marks are read. The marks make maps after the refinement ends,
  and a map past the node cap or refused by `--memory` came back empty, so a class that loops
  could be marked as one that does not. The route now stops there as the refinement does,
  and S runs explicitly. In a pool of the most the refinement held, a Panel of nine or twelve
  toggled columns read no looping block where one loops.
- The deadlock check on a finished cone charges the predecessor lists it builds to
  `--memory`, four bytes per move. Where the pool has less left, it sweeps the cone's own
  moves instead and builds no list; the findings are the same. It used to build them outside
  the pool: on food-permit-ops at `--entity PermitApplication --instance-count 3
  --memory 16GiB`, a reduced cone of 166,571,283 states and 2,192,776,461 moves took 8.4 GiB
  more after BFS, and the process peaked at 26.6 GiB. It now peaks at 16.5 GiB, the most BFS
  holds, with the same output. The check after BFS takes about 49 s (three columns and
  slots of two sweeps, 16 s each) where the lists took about 24 s. A sweep follows a path to a
  state found earlier only in the next sweep, so a cone whose ways out go back to earlier
  states takes more sweeps; the lists took one pass. A deadlock's trace no longer builds the
  successor lists either.
- The symbolic engine stops saturating once its diagram passes its node cap or the pool
  refuses it. Since the engine's memory was charged to `--memory`, saturation stored nothing
  in its memos past that point but walked on, in time exponential in the levels: oidc-auth's
  `verify --no-prove --entity Interaction --instance-count 3 --max-states 100` with
  `RDRA_ISH_SYMBOLIC_PARTITION_ABOVE=0` ran for hours on an S past the cap. It ends in 17 s.
- The walk that numbers the first labels of an S partition read off the symbolic engine's set
  now stops at the first label past the block limit and at the map store's stop, and its
  tables are charged to `--memory` (`labels_mib` under `RDRA_ISH_SYMBOLIC_STATS`). It used to
  run to its end before the labels were compared with the limit, outside the pool: on
  oidc-auth at two instances, `--entity AuthorizationRequest` passed 24 GiB under
  `--memory 16GiB` in 30 s, and the whole model reached 61.5 GB in 240 s. That S now ends
  `TooLarge` in 1.3 s holding 102 MiB. The whole model holds what it holds with the engine off
  (21.9 GiB at 540 s, against 20.7 GiB with `RDRA_ISH_SYMBOLIC=0`); the rest past
  `--memory` is explicit BFS's memory outside its stores (#237).
- `verify` no longer panics with "edges fit in u32" when one BFS run passes 2^32 moves
  (#699). A run keeps each state's first edge, its parent edge and its orbit self-edges as
  `u32` until an edge number passes `u32::MAX`, then widens them to `u64`, a buffer segment at
  a time; the adjacency lists the temporal, reduction and orbit passes build over the edges
  hold their row starts the same way. A run below 2^32 moves keeps the bytes it took before.
  One past it takes 8 more bytes per state, which `--memory` counts. The state count stays
  capped at `u32::MAX`, as before.
- A cone that stops at 4294967295 states (`u32::MAX`), the most one run numbers, now says so:
  `StateCapReached` and the undecided lines name that limit, and the advice is `--instances`,
  `--entity` or `--buc` (or `.fair(...)` for a whole-model property) instead of
  `--max-states`, which cannot raise it (#699).

### Known issues

- Under `--with-tlc`, a TLC cone run still has no state cap where the native checker gives it
  no count before TLC's cone runs end: a cone decided on its value classes after its explicit
  run stopped at 4,294,967,295 states, a cone whose explicit run stopped at `--memory`, a
  property cone, and a `stable`, `unchanged` or `precedes` run. On such a model `verify
  --with-tlc` may not finish. Leave out `--with-tlc` there, or name the other cones with
  `--entity`.

## v4.0.0 - 2026-11-30

This is a major release. `verify` now proves the state rules with z3 for any number of rows
by default, and a verdict is checked on the run's own data before it prints: every trace
replays through the step relation, a complete safety run passes a closure check, the cone,
reduction, symmetry and proof steps carry run-time certificates, and a reference
interpreter that reads the model without the builder probes every build in its subset.
Several verdicts change where the checker read a model wrongly (null through derived
chains, two Int columns in a property, cones that ran an event's handler without the
event, proofs that read the Int range's top as a cap). Some models that crashed the tool,
or loaded with a declaration silently lost, now fail to load with an error. The
experimental generated code gains `NotFound` and `StoreFailed` errors and a new traces
format. The upgrade guide lists what to change.

### Upgrading from v3.0.0

**`verify` proves by default**

- `verify` runs the z3 proof that `--prove` ran: it prints `proof (...)`, `proved:` and
  `lemma:` lines, and the `OK:` line gains `; N of M rules proved ...`. On the 43 runs of
  `scripts/verify-samples.sh` the time goes from about 40 s to 85 s with an empty proof
  cache (59 s with a warm one), at `RDRA_JOBS=1`; each z3 process takes 29 to 63 MB, outside
  `--memory`.
- A rule the proof leaves unproved is checked again by BFS at one and two instances more per
  entity. A counterexample there fails the run (exit 1), so a plain `verify` that passed
  before can now fail. Pass `--no-prove` to keep the old run: no proof, no escalation, no z3
  lookup.
- Without z3 (`--z3` or `RDRA_Z3` naming no file, or no `z3` on `PATH`) the run prints
  `note: z3 not found ...: the proof was skipped` and otherwise prints and exits as before.
  `--prove` (kept) and `--deny-unproved` make a missing z3 an error (exit 1). `--no-prove`
  with `--prove`, `--deny-unproved` or `--z3` is a usage error (exit 2).
- The proof keeps a certificate under the user's cache directory
  (`$XDG_CACHE_HOME/rdra-ish/proofs`, else `~/Library/Caches` on macOS and `~/.cache`
  elsewhere); `RDRA_ISH_NO_PROOF_CACHE=1` turns it off. `check` and the editor run no proof.
- A line that says a rule is proved states the bounds and scope it holds in: `proved: R (for
  any number of rows and every --int-range-max from 4 to 254, in the whole model)`, or `in
  the selected scope: --without-usecase Open`. A cone the proof decides reads `decided by
  proof: z3 proved every check ...`. A script that matched the old text needs the new one.

**`--backend tlc` is removed**

- `verify --backend tlc`, deprecated in v3.0.0, is a usage error (exit 2) that names its
  replacement. Write `--with-tlc`, which runs TLC beside the native checker.

**Models that no longer load**

No sample, skill or corpus model is affected.

| Model | Now | Fix |
|---|---|---|
| `@derived` columns that read each other, or a column that reads itself | `DerivedColumnCycle` (it overflowed the stack, exit 134) | Break the cycle |
| A `@derived` column whose expression, with every derived column it reads substituted, holds more than 64 comparisons | `DerivedChainTooLarge` | Shorten the chain or inline a stored column |
| A logical expression, or its parentheses inside parentheses, nested more than 256 levels | a syntax error at the expression (about 7,000 `and`s overflowed the stack) | Split the expression |
| A nullable Int column at `--int-range-max 255`, a nullable Enum of 256 values, an Enum of 257 | `DomainTooLarge` (the top values wrapped onto the first ones) | `--int-range-max 254` at most with a nullable Int; fewer values |
| A composite `@pk(..)`, `@unique(..)` or `@index(..)` naming a missing column | `UnknownColumn` (the set was dropped without a word) | Fix the name; after renaming a parent, its key column is `<parent>_id` |
| A property comparison whose bare right-hand name is no column | `UnknownColumn` (it read false) | Fix the name |
| A system whose packed state passes `u32::MAX` bits | `StateTooWide` (the explorer panicked) | Lower the bounds |
| A guarded `sets(UC, E.col == v).when(C)` on the lifecycle column of a row `UC` creates, beside a `transitions` of `UC` (#485) | `ConflictingEffects` (the native checker and TLC stepped it differently) | Write the column once |
| Two params of one entity that can bind one row and write one column with values that can differ (#600) | `ConflictingEffects` | Write the column once; the same literal written by both still loads |

A block comment now ends at its first `*/`. A comment written `/** note **/` used to run on
to the next `*/` and drop the declarations between; they now load, and may draw findings.
`/***/` is a comment as well.

**Verdicts that can change**

No sample changes verdict.

| Change | Affects | Migrate |
|---|---|---|
| A logical `@derived` column that reads another is null wherever that one is (#632) | `forbidden(E, d1 == null)` passed beside a reachable null `d0`; `forbidden(E, d1 == false)` failed there. BFS, TLC and z3 agreed on the wrong verdict | None: the new verdict is the one SQL gives |
| A property comparing two Int columns with `==` or `!=` reads both (F3) | `always(Item.qty != lim)` was violated where it holds, and `always(not (Item.qty == lim))` held where it is violated | None |
| A counterexample on a cone that leaves a raised mark out is a candidate (P1, P32) | `check` and `verify` decide the check again on a cone with the event's raisers; the old counterexample may become `ok` or `not decided`, and an entity's `NoWitness`, `Deadlock` or `NeverRuns` may appear | None |
| Escalation counts every slot a trace creates (P11) | `counterexample at k instances` for a trace that needs more rows of an uncounted entity is decided again on the exact cone | None |
| The proof reads a listed Int set and a guarded `present` write without the range's top (#425, #481) | A rule that only held up to `--int-range-max` is no longer `proved`; BFS and TLC verdicts do not change | Raise `--int-range-max` to see the counterexample |
| `== present` on a `@null` variation column, whose domain has no null (#641) | It read false on every row; it now holds | None |
| Reduction, packing and proof fixes (P50, P55, P66, P67; #479, #544, #547) | A cone could print a wrong `ok`, or the proof a wrong `proved:` | None |
| `verify --entity` defers a build error only outside every selected rule's exact cone (#523) | A run that printed `proved:` behind such an error exits 1 | Fix the error |
| A native property run stopped at a cap beside a TLC counterexample is `not decided` (P21, #469) | `verify --with-tlc` exits 0 with the warning where it was `tool_error` | None |
| A cone stopped at the memory limit is decided by proof only when every formula the proof keeps was read on some explored state (#649) | Such a cone that printed `ok (..., decided by proof: ...)` can now read `not decided by proof: ...`, with a `note:` from the proof | Raise `--memory` |
| A trace that does not replay (`TraceFault`, `LiftFault`, `LassoFault`) is a tool error | `result:` is `tool_error`, not `counterexample` | Report it as a tool bug |
| A split use case runs its API transactions in `invokes` order | A split use case whose `invokes` lines put an API writing one entity before an API writing two or more, or that also has direct writes keys connect, ran the one-write API's step after them. Its steps renumber, and with them which step carries the use case's `applies_to` guards and which rows a later step binds | None. Between APIs, reordering the `invokes` lines restores the old steps |

**Exit codes and output**

- A panic prints a first line `tool error: rdra-ish <version> panicked at <file:line:col> (a
  tool bug, not a finding about the model); please report it at ...`, then Rust's panic text
  with the backtrace `RUST_BACKTRACE` asks for; only a run's first panic prints. The exit
  code stays 101, now documented. Release builds, the PyPI wheels and the nix package
  compile with overflow checks, so an integer overflow is such a panic instead of a wrong
  verdict; `verify` takes about 10% longer.
- `DeleteLeavesChildren` (a use case deletes the parent of an `.on_delete(cascade)` key and
  not the child, which the SQL export's `ON DELETE CASCADE` removes and the verified model
  keeps) is a warning, no longer an info (P63), and `check` counts it among
  its warnings; the exit code does not change. It is no longer drawn for a `@soft_delete`
  parent.
- Escalation and `refuted:` name each entity's instances when they differ, as
  `counterexample at Loan=4 Member=3 instances` (P11, #532). The native `WF_vars(Next)` run
  on a reduced cone prints `(native only)` and is paired with no TLC run (P23, #503).
- An `after` assertion whose use case runs its last step only as a step that changes nothing
  is reported vacuous (`Vacuous_AfterAssert_*`; P22, P51, #494). food-permit-ops now warns
  on `ExtendPermitTerm`.
- Release builds no longer read `RDRA_ISH_G_T_STATS`, `RDRA_ISH_S_UP_TO_H_STATS`,
  `RDRA_ISH_QUOTIENT_STATS` and `RDRA_ISH_DIVERGENCE_STATS`; build with `--features perf`.
- `diagram --kind sequence` draws more screens and notes (see Fixed, **Diagrams**). A
  script that reads the Mermaid text can meet `screen ->> screen` messages, an `opt other
  navigation` block, and `Note over <control>: transaction <i> of <UC> (<i> of <k>)`. A use
  case's first message can go to another screen than before, so the numbered `Note over`
  of `sequence --buc` can sit over that screen, and `done` can come before more messages.

**Generated code and `check --code`** (experimental)

- Generate the code, the traces and the probe again. The traces file is format 5 (`#
  rdra-ish conformance traces 5`); `check --code=fresh` reports an older one stale, and
  reports `generator changed` on a probe an earlier version wrote.
- Every `<UseCase>Error` gains `NotFound` and `StoreFailed`. Add an arm for each to every
  exhaustive `match` in Rust, every `switch` on `kind` ending in `assertNever` in
  TypeScript, and every `switch` on `Kind` in Go that should not fall to its default; map
  them to 404 and 500. Return `NotFound` where `prepare` finds no row for an id it was given
  (it returned `NotEnabled`, which the harness no longer accepts), and `StoreFailed` where
  the store fails.
- Rust: `CommitFailed` loses its type parameter, and `CommitFailed::Store(e)` becomes
  `CommitFailed::StoreFailed(e)`, or write `commit_writes(store, result)?`; the store's
  `Error` must convert into `Box<dyn Error + Send + Sync>`. `ConformanceReport` is no
  longer `Copy`. Go: `CommitWrites` returns `*StoreFailed`, which unwraps to the store's
  error (use `errors.Is` / `errors.As`); `ConformancePort.Seed` returns an `error` and
  `Snapshot` returns `(StoreSnapshot, error)` (add `return nil` / `, nil` to an in-memory
  service; a failure ends `Conform` with `the service's Seed failed: ...`). Go adds the
  `Kind`s `<UseCase>ErrorNotFound` and `<UseCase>ErrorStoreFailed`. TypeScript:
  `commitWrites` returns `NotEnabled | StoreFailed`. Model adapters map their errors to the
  new refusal kinds (Go `Outcome` constants; TypeScript `"notFound"`, `"storeFailed"`).
- A model type named `NotFound` or `StoreFailed` (in Go also `ErrNotFound` or
  `ErrStoreFailed`) is a `NameCollision`, as `NotEnabled` is. The output claims the names
  `UnimplementedConformancePort`, `ErrUnimplemented`, `Unimplemented` and
  `Unimplemented<Contract>`. A model type named like a new commit type (`RowWrite`,
  `Writes`, ...) keeps its name and the new type takes a trailing `_`.
- **Action needed** for a `[code.<lang>]` table whose `run` replaces the default command:
  after a passing `--code=run` the self-check runs that command again with `RDRA_ISH_TRACES`
  set to each mutant traces file. A command that does not run the probe's conformance test
  with that variable passes the mutants and fails with `CodeMutantSurvived`. Pass the
  variable through, or `--mutants 0` to turn the self-check off.
- `check --code=run` warns `CodeCoverageIncomplete` for untried refusals and use cases never
  run, and `CodeUnimplemented` for calls that reached the unimplemented port; each is an
  error under the new `--deny-incomplete`.
- A TypeScript package must be ES modules (`"type": "module"`); `"type": "commonjs"`, which
  npm 11's `npm init -y` writes, is the finding `CodeCommonJs`.

### Breaking

- `verify` runs the z3 proof by default, and an unproved rule's escalation can fail the run
  (#604, #433). `--no-prove` keeps the v3.0.0 run.
- `verify --backend tlc` is removed; write `--with-tlc`.
- Verdicts change for a derived column that reads another (#632), two Int columns in a
  property (F3), `== present` on a `@null` variation column (#641), cones that leave a
  raised mark out (P1, P32), escalation past an uncounted entity (P11), and proofs that read
  the Int range's top (#425, #481, #544). A trace that does not replay is `tool_error`.
- Models fail to load that crashed the tool or lost a declaration: `DerivedColumnCycle`,
  `DerivedChainTooLarge`, an expression nested past 256 levels, `DomainTooLarge`,
  `UnknownColumn` in a composite key set or a property comparison, `StateTooWide`, and
  `ConflictingEffects` on an action that writes one slot twice (#485, #600). A block
  comment ends at its first `*/`.
- The experimental generated code: `NotFound` and `StoreFailed` in every `<UseCase>Error`,
  traces format 5, Go's `Seed` and `Snapshot` return errors, and a custom `run` command must
  pass `RDRA_ISH_TRACES` through (#474, #439).

### Added

**Positive verdicts and run-time checks**

- `verify` checks a safety `ok` on its stored states (#647): every complete run of a safety
  cone, plain or reduced and not up to `--symmetry`, of at most 2^20 states and 2^24 moves
  is held to a closure check. Every initial state and every successor of every stored
  state, computed again, must be stored, no state twice, and no stored state or move may
  break a rule or `after` assertion the run passed. A fault prints `error[ClosureFault]` and
  makes the cone a tool error; a run past the cap says `closure not checked` on its cone
  line. On patent-ops (`--no-prove`) it checks 7 of 8 safety cones and adds about 0.15 to
  0.4 s to a 2 s run ([design](docs/design/positive-verdicts.md)).
- Every proof holds what it keeps, each proved rule and each kept lemma, to the states it
  explored (#649): natively on the states the lemma miner's runs stored, and as z3 reads it
  on every state the one-instance check of the encoding reaches. A state that breaks one is
  a fault: the proof proves nothing and `verify` ends `tool_error`. On the samples the
  checks cost 65 to 280 ms and 80 to 190 ms beside 0.8 to 1.9 s of mining, and hold 3 to 11
  MB of the miner's states; `RDRA_ISH_KEPT_STATS=1` prints what they read.
- Every proof that proves a rule or keeps a lemma also holds the set it keeps to the native
  step at one instance per entity on every state where that set holds, reached or not, without
  z3: per action, the states that differ in what the action and the formulas it may write
  read are enumerated, each move is taken, and a successor that leaves the set by a step the
  encoding admits is a fault, so the proof proves nothing and `verify` ends `tool_error`. A
  true rule kept without a lemma it needs, which no explored state shows, is now caught. The
  check runs up to 2^24 partial assignments. Measured without z3 on an upper bound of the
  kept set, it takes 1 to 240 ms on the samples beside 0.8 to 4.9 s of mining, and finishes
  every slice of every sample but clinic-ops (940 of 943). `RDRA_ISH_KEPT_STATS=1` prints what it read (#655; docs/theory B16, residual risk 2;
  docs/design/positive-verdicts.md, stage 4 (b)).
- A reference interpreter, which reads a subset of the language from the model without the
  builder, is part of the binary (#623, #627). Every build of a model in its subset, at the
  whole scope and without `now`, probes the built system against it: the initial states and
  the steps from them and from up to 64 of their successors must be the reference's, or the
  build is a tool error. Every trace and lasso a run prints of an unreduced system in the
  subset is held to it too. The subset takes Enum, Bool and Int columns, variation columns
  and `chooses`, copies, split use cases, `relate` keys of shape N:1, 1:N and 1:1 with
  `.optional()` and `.on_delete`, a child and its parent written in one step, guards with
  `.has`, `.none`, `.at_most`, `.at_least` and `.exactly`, and quantifier rules (#639,
  #641, #642); docs/theory/claims.md, I1, lists what it refuses. A model with more than
  1,024 initial states is not probed. Outside the subset the probe costs one refused read
  of the model; inside, a few million instructions a run, and stdout does not change.
- `verify --certify` compares the whole system and each exact cone of at most 20,000 states
  with the reference's graph (initial states, states, labelled edges, rule names, violated
  rules), prints a `certify:` line, and ends `tool_error` on a difference,
  `error[ReferenceFault]`, before any check runs. It costs ×1.1 to ×5.7 of the run on the
  samples it compares.
- Every printed trace replays before it prints (P20, #518, #522, #524): state-rule and
  `after` counterexamples, `always`, `stable`, `unchanged`, `precedes` and `can_reach`
  traces, deadlock traces and `states` witnesses replay from an initial state through the
  run's step relation, and a lifted trace is checked step by step against the cone. A trace
  that fails is a tool error, `error[LiftFault_<check>]` for a rule, `LassoFault` for a
  property and `TraceFault_<finding>` for a deadlock, a `can_reach` failure or a witness,
  counted on `verify`'s tool-error line.
- The checker checks its own intermediate results on every run, in every build: facts the
  soundness arguments took from reading the code now carry run-time certificates
  ([plan](docs/design/certificate-plan.md); docs/theory/README.md, "What every run
  checks"). None fires on the samples, and their output does not change. Each costs about 1%
  of instructions or less, the encoding's step check up to 1.9% on oidc-auth (#614).
  - **Falls back, with a `warning:`.** The reduction against Lemma 5, the counted rule and
    each input's write graph (#575, #601, #622); the extended sub-lifecycle against Lemma
    6's syntactic hypotheses, its initial states, and a param left on a stub (#559, #601);
    each small `Param` fold's bit (#611); the rise table, stages, loop marks and inner split
    (#581). A fault decides the cone unreduced. A cone that fails its closure or exactness
    check is decided on the whole system (#599, #600). Under `--symmetry`, a canonical form
    whose permutation is not in the group is stored as itself, and a group that breaks
    (G1) to (G6) moves no class (#608, #624).
  - **Stops as `tool_error`.** A step that writes outside its action's writes (#605), a cone
    restriction or a build outside the slot syntax (#600), a state table that loses an index
    (#626), a liveness search whose witness of no counterexample fails its certificate,
    plain or up to symmetry (`error[LassoFault]`, #603, #612), and an exact-cone
    counterexample that is not vouched for (`TraceFault`, #599).
  - **Every proof.** The encoding's comparisons, the builds behind the printed Int range,
    and its declarations, initial states and steps on the native one-instance system (up to
    20,000 moves) are checked; a fault proves nothing, prints `fault:`, and the run is
    `tool_error` (#598, #614). Each z3 answer must pair with its own check, or the session
    ends as `z3 failed` (#626). With an inconsistent premise (a canary `false` that survives
    initiation) no rule is proved (P3, #482).
  - **Every printed TLA+ module.** Its names must be total and injective, and a reduced
    cone's class tables must read back from the text; a module that fails is
    `error[TlaPrintFault]`, ends `tool_error` and is not run, and `export --kind tla` writes
    nothing (#607, #610). Under `--with-tlc`, TLC's distinct-state count on each state-model
    module must equal BFS's, and every TLC counterexample must replay through BFS's step
    relation; either failure is `error[EngineDisagreement]` (P12, #471, #607).

**The language**

- `.present()` on an `eventually` or `leads_to` property asks its goal for a present row
  (#495): `leads_to(p, q).present()` is `(present /\ link /\ p) ~> (present /\ q)`. Without
  it a goal reads a deleted row's base values, as before (P6, P64). On another property it
  is `PresentOnNonGoalProperty`; with arguments or twice, `PresentRequiresNoArguments`.
  `check` and `verify` print the hint `info[GoalMetByDelete_*]` for a plain goal a deleted
  row's base values satisfy on an entity some use case deletes
  ([language reference](./docs/language-reference.md#goals-on-present-rows-present)).
- A `.lemma()` rule can read a row's marks (#428): `E.in_run(UC)`, `E.in_run(UC, k)` and
  `E.raised(Ev)`, among a `forbidden`'s conditions or in an `invariant`'s `.when(...)` and
  `.then(...)`. Any other rule that reads a mark fails to load (`MarkOutsideLemma`), and a
  mark the lifecycle has no var for is `NoSuchMark`. `fmt`, the TLA+ export and the language
  server handle them.
- The lint warning `negated-order-admits-null` (P62): a `not` over `<`, `<=`, `>` or `>=`
  with a `@null` column holds while the column is null, so `not (qty < 1)` is not
  `qty >= 1`. An expression that names the column's null (`qty == null or ...`) is not
  flagged, nor a logical `@derived` (three-valued), nor `!=` / `not in` on a nullable
  column. No sample or corpus model draws it. `check` prints it
  without failing; the editor's diagnostics carry every lint finding's rule id as their
  code. The language reference (§ Null) gains a truth table of every comparison over null,
  which a test checks against the evaluator.
- The warning `DeleteLeavesChildKeys` (P63): a use case deletes the parent of an
  `.on_delete(set_null)` or `.on_delete(set_default)` key, which verification does not
  execute while the SQL export writes `ON DELETE SET NULL` / `SET DEFAULT`, so the children
  keep naming the deleted row. It is not drawn when the same use case deletes the child or
  moves its key (`unlinks`, `relinks`), or for a `@soft_delete` parent; the corpus case
  `safety_delete_set_null` draws it. The language reference states that verification and the
  generated code execute no referential action.
- `rdra.toml` accepts `[code.typescript]` as another spelling of `[code.ts]`; naming both is
  an error.

**Editor and agents**

- A Claude Code plugin (#462, #463). The repository is a plugin marketplace
  (`.claude-plugin/marketplace.json`), and its `rdra-ish` plugin brings the agent skills and
  the language server: `/plugin marketplace add manji-0/rdra-ish-dsl`, then `/plugin install
  rdra-ish@rdra-ish`; `--sparse .claude-plugin plugins` clones about 1.3 MB instead of the
  whole repository. The server runs `rdra-ish lsp` from `PATH`, which the plugin does not
  install.
- `rdra-ish lsp` runs the language server over stdin and stdout, so the PyPI install has it.
  The release binary grows by about a fifth.
- The language server shows lifecycle findings (#214, #397). After each analysis of a model
  that loads, it runs `check`'s exploration in the background at one instance per entity,
  within 2 s and 512 MiB: a violated rule, a `Vacuous_` warning, a use case that never runs
  or a deadlock is a diagnostic with source `rdra-ish check (1 instance)`, and each rule
  gets a code lens (`ok`, `violated` or `not decided`). `lifecycleCheck` in the
  initialization options or the settings (`rdra-ish.lifecycleCheck.*` in VS Code) sets
  `enabled`, `timeBudgetMs`, `memory` and `quietMs`
  ([design](docs/design/lsp-lifecycle-check.md)).

**The proof**

- The proof finds lemmas from a rule's counterexample to induction, in the manner of IC3
  (#450), printed as `lemma: from the CTI of <rule>: <text>` with `.lemma()` source to copy.
  It also mines ∀∃ lemmas between rows no key links (#448), count lemmas from the model's
  count guards (#446), and lemmas over one child column and two parent columns (#440). Each
  joins the proof only when a rule stays unproved without it. insurance-claim-ops now
  proves all 22 rules without its `.lemma()`.
- A rule the proof leaves unproved and BFS passes is checked again on its own cone at one
  and two instances more per entity (#433): `escalated: <rule>: ok at 3 instances,
  counterexample at 4 instances (BFS on its cone; ok at 2)`. A counterexample there is an
  error with its trace and fails the run; a run a cap or the memory limit stops decides
  nothing. Each such run may hold ten times the store the cone held, within the memory BFS
  has left: insurance-claim-ops with its lemma dropped stops at 3 instances after about
  40 s, at 340 MB. No sample has such a rule.
- A state rule BFS violated in the same run is left out of the proof and prints `refuted:
  <rule> (BFS counterexample at <n> instances)` (#423); `--deny-unproved` does not count it.
- The proof certificate cache (#430): a rerun on the same encoding re-checks the kept set in
  one round and skips the Houdini rounds, 25 to 54% less wall time on the domain samples.
- `note: z3 <version> is not a version the proof's resource limits were measured on
  (5.1.0); ...` on stderr when z3 is another version or its version line cannot be read
  (#427).

**TLC**

- Each `tlc:` run line ends with what its launches cost, as `(31 states, 0.3 s, -Xmx1g, 8
  workers)` (#384).
- The TLC runs are scheduled by cores as well as memory: one worker per 50,000 states BFS
  counted, from 1 to 8, the largest runs first. `--tlc-jobs` / `RDRA_TLC_JOBS` and
  `--tlc-workers` / `RDRA_TLC_WORKERS` set the runs at once and their workers
  ([design](./docs/design/tlc-scheduling.md), #395). The cone runs may hold all of
  `--memory` once BFS ends, but a heap is still sized by the half, so no verdict depends on
  when a run starts. While the proof runs, each z3 process holds one of the cores the TLC
  runs are scheduled on.
- `RDRA_TLC_HEAP=states` sizes a cone run's heap at 640 bytes per state BFS counted
  (experimental), and `verify --with-tlc --plan <FILE> -o <DIR>` writes the TLC launches
  `verify` would start as JSON and starts none (experimental; #384).

**`codegen` and `check --code`** (experimental)

- `codegen` prints the 19 sample use cases that had no function (#335, #396): `links` /
  `relinks` / `unlinks`, copies from another row, a created row's optional key left null, a
  condition on what the step writes, and a guard comparing a nullable Enum or Bool with a
  value (#359). A later step of a split use case reads the row an earlier step wrote, and a
  choice among arms of a second lifecycle column is one function per target.
- An unimplemented port, so the domain code builds before every method exists (#460): Go and
  TypeScript `UnimplementedConformancePort`, Rust a marker trait `Unimplemented<Contract>`
  per contract whose blanket impl panics with `unimplemented!`. It stands in for `prepare`
  and `commit`, and with `--conformance` in Go and TypeScript for `Seed` and `Snapshot`. The
  harness counts each call that reached it; one the model runs stops its trace, and a
  refused one is no refusal. `check --code=run` adds `unimplemented: <n> use cases (...)` to
  its statement (or `unimplemented: not reported` when a custom `run` hides it) and warns
  `CodeUnimplemented`; `check --code=build` reports nothing of it. Every Go, Rust and
  TypeScript output with contracts grows by 3 to 10%, and the default `run` command shows
  the test's output (Go `-v`, Rust `--nocapture`).
- What each result commits, as data (#458): `RowWrite`, `RunMark`, `MarkWrite`,
  `RaisedEvent` and `Writes` (Rust and Go also `StoredRow`, `StoredId`), an accessor on
  every result (`IntoWrites`, `Writes()` / `Committable`, `<Type>.writes(r)`), and
  `commit_writes` / `CommitWrites` / `commitWrites` over a `CommitStore`. A split step's
  result carries each run mark it ends. About 15% more output.
- `codegen --adapter` (with `--conformance`) prints a black-box model adapter in place of
  the domain code (#439, #449): plain `ModelState` and `Call` data, the `ModelAdapter`
  interface (`reset`, `seed`, `observe`, `invoke`, optional `prepare` and `commit`), and a
  harness over the same traces. `adapter = "<file>"` in a `[code.<lang>]` table names it in
  place of `domain` and needs `traces`: `codegen --code` writes it and an adapter probe,
  `check --code=fresh` compares only it, the traces and the probe, and `--code=run` runs it,
  adds a `ran:` line with what the adapter ran, and runs the self-check through it. See
  docs/cli-reference.md, "The model adapter".
- `codegen --lang rust --verus <DIR>` also writes a Verus crate in which a modified core is
  checked against the verified model for any number of rows (#444, docs/design/verus.md).
  It covers `Enum`, `Bool` and key columns, quantified and counting conditions, creates and
  deletes; on another model it says why and exits 1. Checked with Verus
  `0.2026.11.22.1ce6a59` on Rust 1.100.0.
- `serde = true` in `[code.rust]` derives `::serde::Serialize` and `::serde::Deserialize` on
  the generated data types (#455). Off by default; under `[code.go]`, `[code.ts]` or with
  `adapter` it makes `--code` exit 1. The CLI reference says how a service on an async
  database crate keeps the synchronous contracts.
- The conformance traces try every refusal of the model and check its kind (#439, #452): an
  `X` row names the kind (`NotEnabled`, `Rejected`, `InvalidArgument`, `NotFound`, or `-`
  for any), each use case over one row is tried once with an id no row has, up to 16 reached
  states are seeded directly, and each entity's ids have a band of their own (`Order 101`,
  `Shipment 201`). A model adapter with `prepare` and `commit` runs the traces again through
  them. On insurance-claim-ops the traces take 16 s and 109 MB, against 4 s and 15 MB.
- `check --code=run` states what the traces cover, one statement per table before the `OK:
  code` / `FAIL: code` line (#439, #441): the bound, whether the BFS behind the traces
  completed, the moves run and left out, the refused calls by kind, `untried refusals:`,
  `seeded at a reached state:`, `never run:`, `never refused:`, the assumptions H1 to H5 and
  what no test can show. A pass is called bounded conformance. `codegen --conformance` and
  `codegen --code` print the same statement on stderr.
- `check --code=run` checks the check (#439, #443): after a pass it runs the command again
  on mutant traces of four kinds (`refused-call-runs`, `call-refused`, `wrong-state`,
  `absent-row`) and one `guard-removed` mutant per rejecting condition. A mutant that passes
  is `CodeMutantSurvived` (exit 1). `--mutants <N>` and `--mutant-seed` set them; `0` turns
  the self-check off. Picking them takes under half a second on the largest traces (#459).
- `codegen --format json` adds `events`, per-use-case `actors`, `primary_key` and `unique`
  on entity fields, and each obligation's `kind`, `entity`, `columns` and `parent`, under
  format 1.
- The probe's conformance test reads its traces from `RDRA_ISH_TRACES` when it is set.
- A model whose conformance port cannot be built gets the header line `No contracts: <why>.`

### Changed

- `verify` proves by default; see the upgrade guide. The proof is cheaper than under
  `--prove` in v3.0.0: each rule and lemma is asserted once per solver behind an activation
  literal (#434; the SMT-LIB text falls to about an eighth, 27 to 36% less wall time), the
  Houdini rounds run without MBQI (#421; 68 s instead of 150 s over the samples on one
  solver), and the proof runs on its own thread beside the property and whole-model passes
  (#424).
- A logical expression nests at most 256 levels (docs/theory S2); see the upgrade guide.
- Every command prints a `tool error:` line on a panic, and release builds check for
  integer overflow (#606, #609); see the upgrade guide. `rdra-ish lsp` answers a request
  whose handler panicked with an internal error and goes on.
- `DeleteLeavesChildren` is a warning (P63).
- `verify` finishes the largest cone sooner on several threads (#296): once a cone's BFS
  ends, its deadlock findings build the graph's two directions and check each column side
  by side. At 8 jobs: food-permit-ops 2.10 s to 1.81 s, insurance-claim-ops 4.23 s to
  3.52 s. Output does not change.
- `check --code` says more of what failed (#453, #456): the compiler's whole output prints
  before the findings, `CodeUnmapped` lists each unmapped error, a call of a dispatcher or
  transition function and an argument-count error map to their use case, a probe that cannot
  resolve the service is one `CodeServiceNotFound` pointing at `service` in rdra.toml and
  `codegen --probe`, a failed run keeps the harness's `model only:` and `store only:` rows
  and says where the service panicked. Rust and TypeScript count a use case's missing
  members across messages, as Go does (`CodeMissingUseCase_*`, #408). The docs and the
  implement skill say what a pass does not show, and recommend `seal = true` in `[code.ts]`.
- TypeScript: the probe reads the traces line by line, so traces past about 512 MB load;
  `conform` takes the text or a function returning an `AsyncIterable<string>`.
- The `unproved:` line of a counterexample to induction says the state before is one where
  the rule, every proved rule and every kept lemma hold, not necessarily reachable (P5,
  #525).
- `codegen` text drops plan words: the header says `Use cases with no function`, skip
  reasons drop `(phase 5)`, and the `--verus` error says `does not cover this model`.

### Fixed

**Wrong verdicts**

- A logical `@derived` column that reads another is null wherever that one is (#632, #633),
  and the lifecycle names the stored columns of a chain in any declaration order. A
  comparison of a derived column with values is read through the expression of the column
  it reads, and `DerivedChainTooLarge` counts a column as often as the lifecycle reads it,
  so a chain that asks each link for null counts 1, 3, 7, ..., 63 comparisons and a
  seventh link is refused (it took 112 s at 20 links). The corpus case
  `safety_null_derived_chain` holds the engines to it.
- A property comparing two Int columns reads both (F3); a read of a column with no variable
  now stops the build as a tool error (F4).
- A counterexample that runs a use case without its event having been raised is a candidate
  only (P1, #477, #509): the check is decided again on a cone refined with the event's
  raisers, up to the exact cone, and its `note:` says so. A property on such a cone counts
  only its `ok` and is decided again on the whole model. Escalation refines the same way,
  and the proof no longer marks such a rule `refuted`.
- An entity's state-model findings are read on a cone holding every raiser of the events
  its use cases wait for (P32), so a real `NoWitness`, `Deadlock` or `NeverRuns` is no
  longer missed.
- Escalation and `refuted:` name each entity's instances, and decide again on the exact
  cone a trace that needs more rows of an uncounted entity (P11, #532).
- The proof no longer proves a rule that lists every Int value up to the range's top
  (#425), or one a guarded `present` write to an Int column breaks past the range (#481).
  BFS and TLC verdicts do not change, but a cone that reads such a set now holds the Int
  column, so it may count more states.
- A column with more than the 256 values a state cell holds is `DomainTooLarge` (#470): its
  top values wrapped onto its first ones, so a broken rule printed `ok`, and `proved`.
- `== present` on a `@null` variation column holds on every row; the builder read it as
  false (#641).
- A packed state past bit 65,535 no longer merges cells, edge numbers no longer wrap past
  2^32, and a run that would number a state `u32::MAX` stops as `not decided` (P50, P55,
  #479). A reduced cone no longer drops a step whose action has a param on a stub parent
  (P67, #547). The proof encodes a choice that lists a value below its numbers, so a guarded
  `sets(.., c == null)` beside a guarded `present` no longer gives a wrong `proved:` (P66,
  #544).
- Under `--entity`, a build error is deferred only outside every selected rule's exact cone
  (#523): before, an error in a raiser the plain cone left out could stand behind a wrong
  `proved:`.
- `verify --with-tlc` reads a native property run stopped at `--max-states`, the memory
  limit or the budget as `not decided`, not as a disagreement with TLC's counterexample
  (P21, #469). A TLC invariant that fails in an initial state prints its decoded trace
  (#471).
- A safety or property run that met the memory limit beside other cones reruns alone with
  the whole room, so what it prints no longer depends on `RDRA_JOBS` (P53, #484).
- Instance symmetry leaves out the class of a parent whose key a guard reads on the row the
  step creates (P30, `AbsentOwner`). No sample or corpus cone fires it.
- The reduction by an independent sub-lifecycle certifies its partition on every run
  (P7, #480): a partition that fails is a tool bug, and the run warns and uses the sweeps'
  partition.
- A use case the lifecycle splits into transactions runs them in the order of its `invokes`
  lines (docs/state-derivation.md). An API that wrote one entity ran after every API that
  wrote two or more, and after the key groups of the direct writes, whatever its `invokes`
  line said. `check`, `verify`, `states` and `diagram --kind sequence` read the same order.
  No sample or corpus model has such a use case. `SeparateTxInferred` names the
  transaction's place, `writes 'E' in its own transaction, transaction 2 of X (2 of 3)`; it
  said "after the FK-grouped writes", which a one-write API's transaction no longer is.

**Crashes**

- `@derived` columns that read each other overflowed the stack (exit 134); they are now
  `DerivedColumnCycle`, and a long chain `DerivedChainTooLarge`.
- A chain of about 7,000 `and`s overflowed the stack of `check`; it is now a syntax error.
- On Windows, `check` overflowed the 1 MiB stack of the process's first thread on an
  expression at the 256-level limit, and on a chain past it. The CLI and the language
  server now run on a thread with 64 MiB of reserved stack, as do the workers of
  exploration, `verify` and the proof, whatever the OS gives the first thread. A debug build
  takes about 1.1 MiB at the limit (docs/theory S2). Exit codes, output and the `tool error:`
  line of a panic are unchanged.
- A packed state past `u32::MAX` bits panicked; it is now `StateTooWide` (P50).
- The lifts of a counterexample no longer panic on a path they cannot follow (P20): each
  such path is a fault of the tool.
- The proof's escalation no longer panics when the rule's cone splits off a sub-lifecycle
  (#421).
- `verify` no longer panics building the reduction of a cone whose fold key, or a rise
  guard's created row, the extended sub-lifecycle drops (#569).
- A time budget on the entity cones `check` explores leaves their findings undecided
  instead of panicking.

**Parsing and formatting**

- A block comment ends at its first `*/` (S1).
- A side condition followed by more of the file reports its own message: a bare `actor`,
  `system` or number in a chain call, `@end()`, `Enum()`, and a quoted `@check` or
  `@derived` (S5).
- The TLA+ export's comment for a `can_reach` gives the form the checker decides (#498).
- `fmt` no longer writes a comment into a multi-line string, which changed its value (S4),
  and keeps the quoting of equal metadata values.
- A bare right-hand name of a property comparison that names no column, and a composite
  `@pk(..)`, `@unique(..)` or `@index(..)` naming a missing column, are `UnknownColumn`
  (F1).

**Diagrams**

- `diagram --kind sequence` walks the screens a use case moves through with `navigates(A,
  B).via(UC)`, one `A ->> B` message per edge; it drew only the first screen the use case
  displays. The walk starts at the screen no edge enters and takes the first declared edge
  not yet taken. The first displayed screen calls the use case on its last visit. Edges the
  walk leaves out sit in `opt other navigation`. A use case without `navigates` draws as
  before (docs/cli-reference.md).
- `diagram --kind sequence` draws a use case that the lifecycle splits into transactions
  (`<UC>_1`, `<UC>_2`, ...) one transaction after another, in the order the lifecycle runs
  them, each under `Note over <control>: transaction <i> of <UC> (<i> of <k>)`. Before, the
  calls of two one-write APIs had no note and sat side by side in the guard's `alt`, so the
  diagram did not show that other use cases can run between them. The samples'
  `CheckInPatient` and `OpenSettlement` change.

**Generated code** (experimental)

- The conformance traces run the moves of a use case that chooses the target of a lifecycle
  column other than the state column (#451); on insurance-claim-ops 15 of 59 actions never
  ran. A move whose use case has functions but none that makes it fails `codegen`.
- Go: the probes sort their imports by path, so `gofmt -l` passes, and the domain code
  passes staticcheck's default checks with its `Code generated` line removed (#454).
- `codegen` output builds for a model with only entry points (G15, #420).
- `check --code=fresh` counts one error per stale file, and the obligation ledger reads no
  marker inside a string literal.
- Docs: a seeded state can hold a child whose parent row is absent; a store that enforces
  `Ref_*` as a foreign key turns that check off while `Seed` runs.

### Removed

- `verify --backend tlc`, deprecated in v3.0.0 (#168). Use `--with-tlc`; `--backend` with
  any value is a usage error (exit 2) that names it.
- The measurement switches `RDRA_ISH_G_T_STATS`, `RDRA_ISH_S_UP_TO_H_STATS`,
  `RDRA_ISH_QUOTIENT_STATS` and `RDRA_ISH_DIVERGENCE_STATS` in release builds (#414); they
  work in a `perf` build, documented in `crates/rdra-ish-core/src/perf.rs`. The
  `RDRA_ISH_WF_REDUCED_STATS` line no longer fills its divergence columns there.

### Internal

- The release test `proof_equivalence` fails on a z3 check that runs out of its limit, and
  on a check that keeps a rule or lemma past a tenth of it (#435, #442).
- A BFS run can keep its reached states in a table its workers read while it grows (#382),
  off in release builds; a growing table files its states again in store order (#388).
- Lean proofs under `proofs/lean/` check the code's partitions, Lemma 5 sets and syntax
  certificates, and hold the builder to a deep embedding of the semantics (#561 to #648);
  Kani harnesses cover the domain encoding, the fold bit and a choice's z3 encoding; CI
  replays the prover's z3 queries with cvc5 (#613) and checks the encoding against 1,000,000
  native moves (#614, #615). The slow tests are sharded (#640, #645, #646).

### Known issues

- Phases 4 and 5 of the native temporal plan are still open (#168). A temporal property
  whose cone leaves it open, such as patent-ops' `GrantEnds`, still ends as `not decided`
  where the whole model is too large. A minor release may decide such a property, as
  [compatibility](docs/compatibility.md) allows.
- `--memory` bounds what the state stores hold, not the whole process (#237, #242, #243);
  z3's memory is outside it too. Set `--memory` to about half the memory you can spare. See
  [Memory limit](docs/cli-reference.md#memory-limit).
- TLC 1.7.x on JDK 21 or later fails reading traces back (#314). Use the flake's TLC 1.8.0,
  or run TLC 1.7.x on JDK 17.

## v3.0.0 - 2026-11-26

This is a major release. `verify` decides every check with its own checker and needs no JVM;
TLC (`--with-tlc`) and z3 (`--prove`) check it from outside. `codegen` prints domain code in
the Kamae style for TypeScript, Rust and Go, and `check --code` holds service code to the
model. Some verdicts change where the lifecycle used to disagree with SQL. The upgrade guide
lists what to change.

**Release gate** ([plan](docs/design/native-temporal-verification.md#decisions)). Phases 4
and 5 are moved out of this release, and items 3 and 7 are waived. The other items held:

- 2 and 5: the `formal-verify` job of the `main` CI at this commit checks every sample
  header natively and the TLC roots with `--with-tlc`, with no disagreement and no
  tool-bug line.
- 4: no open issue reports a wrong native verdict; #374 is fixed here.
- 6: no sample check went from decided under TLC to `not decided`, and each sample's native
  `verify` beats its TLC run (wall time / peak RSS, release build, default bounds):
  patent-ops 1.0 s / 187 MB against 33.3 s / 795 MB, food-permit-ops 2.7 s / 681 MB against
  24.0 s / 1.61 GB, insurance-claim-ops 5.9 s / 867 MB against 127.0 s / 2.10 GB, and the
  five small samples under 0.01 s / 10 MB against 3.7-7.1 s / 122-152 MB.
- 8: the docs, compatibility page and skills were rewritten for this release (#375-#379).

*Erratum (2026-11-28).* Item 2 as written asks for `verify --with-tlc` on every root of
`samples.txt`. The run recorded above ran TLC beside the native checker on the five roots of
`scripts/tlc-roots.txt` and on the header lines with flags, not on every root. The other roots
were compared with TLC through `engine_equivalence`, by state graph at 1 and 2 instances, except
the 24 cones `VERIFY_FALLBACK` lists, which it compares at 1 instance only; oidc-auth's 13 of
those meet TLC at 2 instances nowhere. So item 2 held on that narrower check, not as written.
Item 5 held on the same runs. docs/design/native-temporal-verification.md, "What the gate
checked for v3.0.0", records the gate as it ran.

### Upgrading from v2.3.0

**Scripts that run `verify`**

- `verify` no longer needs `tlc`. Read the `result:` line (`ok`, `not decided`,
  `counterexample` or `tool_error`) in place of `tlc_result:`, which prints only under
  `--with-tlc`.
- Replace `--backend tlc` with `--with-tlc`, or drop it. `--backend tlc` still works and
  prints a deprecation warning; the next major release removes it.
- In a sample's `// expect verify:` header, write `ok` for `tlc=ok` and `fail <Names>` for
  `tlc=counterexample fail <Names>`. `tlc=` is allowed only on a line whose flags hold
  `--with-tlc`.
- Without `-o` and `--with-tlc`, `verify` writes no TLA+ spec and prints no `specs:` line.
  `--tlc-jar`, `RDRA_TLC_JAR` and `RDRA_TLC_HEAP` apply only with `--with-tlc`.
- A counterexample is the native checker's shortest trace. TLC's trace, its `violated:` line
  and the raw trace print only under `--with-tlc`.
- To keep a result reproducible, pass the bounds as flags. The defaults of `--max-states` and
  `--max-patterns` changed, and `--memory` now counts fewer bytes per state, so a run that
  stopped at the limit can now finish.

**TypeScript types**

- `export --kind typescript-states` and `states --format typescript` are removed. Each is a
  usage error (exit 2) that names the rewrite:

  | Before | After |
  |---|---|
  | `rdra-ish export <INPUTS> --kind typescript-states -o x` | `rdra-ish codegen <INPUTS> --lang ts -o x.ts` |
  | `rdra-ish states <INPUTS> --format typescript` | `rdra-ish codegen <INPUTS> --lang ts` (to stdout) |

  `codegen` gives one state type per value of the tag column, reached or not, and every
  column with its declared type. It narrows a `@null` column only where a rule says so. Only
  an entity whose tag column is an inline `Enum` that `transitions` drives is a state type.
  `codegen` refuses a model that `check` rejects, and has no `--buc` or `--entity`.
- `codegen --lang ts` now prints the Kamae shapes, and the
  [compatibility contract](docs/compatibility.md#the-typescript-types-of-codegen) covers its
  types. Generate the module again and change the code that uses it:

  | Before | After |
  |---|---|
  | `export interface OrderPaid { status: "paid"; ... }` | `export type OrderPaid = Readonly<{ kind: "Paid"; ... }>`: no tag column in a state |
  | `order.status === "paid"` | `order.kind === "Paid"`; end a `switch` with `default: return assertNever(order)` |
  | a column named `kind` of a state type | `kind_` in the states; `<Entity>Row` keeps `kind` |
  | `orderFromRow(row): Order \| InvalidRow` | `Order.fromRow(row): Result<Order, InvalidRow>` |
  | `orderToRow(state)` | `Order.toRow(state)` |
  | `InvalidRow { invalid, column, reason }` | `InvalidRow { kind: "InvalidRow", entity, column, reason }` |
  | `1 as OrderId`, `"2026-01-01" as Date` | `OrderId.parse(1)`, `Date.parse("2026-01-01")`, each a `Result`; `OrderId.is(x)` narrows |
  | `MethodValues` | `Method.values`, `Method.parse(text)` |
  | a row typed by hand | `parseOrderRow(value: unknown): Result<OrderRow, InvalidRow>` |

  The module imports nothing and needs TypeScript 4.9 or later. Transition functions and
  dispatchers (experimental) return `Result<..., <UseCase>Error>` and throw nothing but
  `assertNever`. A model type named `Result`, `assertNever` or `Symbol` is a
  `NameCollision`.

**Rust and Go code** (experimental)

- Generate the code again. Rust and Go take the Kamae shapes too: a state has `kind()` /
  `Kind()` in place of the tag column, its fields are private, and only the generated code
  builds one (#331). Every transition function and dispatcher returns a `<UseCase>Error`
  (`NotEnabled`, `Rejected`, `InvalidArgument`) and nothing panics. Go states are interfaces,
  and functions return `(<Result>, error)`.
- Obligations have names (`Unique_Order_note`, `Ref_<Entity>_<columns>`, ...) in place of
  `O1`, `O2`. The `--conformance` traces file is format 3; generate it again.

**`rdra.toml`**

- An unknown table or key is an error (exit 1, naming the line): a misspelled `[verfiy]`, an
  unknown key under `[model]`, or one under `[code]`. Fix the spelling. `[dependencies]`
  stays free-form.

**Models that no longer load**

| Model | Now | Fix |
|---|---|---|
| `@default` on an `Enum` column that is not one of its values, or on a `Bool` other than `true` / `false` (#187) | `InvalidEnumVariant`, `InvalidBoolValue` | Write a declared value, spelled as declared |
| `@default(null)` on an `Enum` or `Bool` column, `@null` or not (#187) | `InvalidEnumVariant`, `InvalidBoolValue` | Drop it |
| An integer `@default` outside `0..--int-range-max` on a column a rule reads (#180) | `IntLiteralOutOfBounds_<E>_<value>` | Raise `--int-range-max` or lower the default |

A `property` atom whose column no single entity owns is now the model error
`UnresolvedPropertyColumn`, which the LSP shows too. It was the lifecycle error
`UnresolvedPropertyAtom`; a script that matches the name needs the new one (#160).

**Models whose verdict can change**

No sample changes verdict.

| Change | Affects | Migrate |
|---|---|---|
| An `Enum` or `Bool` column marked `@null` holds null (#359) | A created row without a default starts null, not at the first value; `col == null` and `col == present` now ask about null | Add `@default(<value>)` to keep the old start |
| Two null columns are not equal (#355) | `col == other` holds only when both are present and equal; `col != other` holds when either is null | Write `qty == lim or (qty == null and lim == null)` where two nulls should match |
| A derived `in` over a null column is null (#374) | `@derived(qty in (1, 2))` is neither true nor false while `qty` is null, where it was false (`not in`: true) | Write `qty == present and qty in (1, 2)` or `qty == null or qty not in (1, 2)` to keep the old value |
| A delete waits for the children (#199) | `deletes(UC, Parent)` is disabled while a child names the row and the key's `.on_delete` is `restrict`, `no_action` or unset | Delete or unlink the children first |
| Unique column sets are checked (#222) | `@unique`, `@unique(a, b)` and N:M junction keys become `Unique_<Entity>_<columns>` | Add a guard that keeps the set free, such as `.none(Booking.slot == am)` |
| A deleted row keeps its keys (#212) | A later step of a split use case that reads the deleted row's key reads its old parent | None |
| A `can_reach` whose cone stops at a cap is `not decided` (#246) | It used to pass; it now fails `--deny-undecided` | Raise the cap or `--memory` |

**`verify --prove`** (experimental)

- A cone that BFS stopped at the memory limit is decided when z3 proves every rule it checks
  (#232). Its line reads `ok (..., decided by proof: ...)` where it read `not decided`, and
  it no longer counts toward `--deny-undecided`. No action needed.
- Each z3 check gets a budget in z3 resource units, not seconds, so whether a rule is proved
  no longer depends on the machine, its load or `RDRA_JOBS`. No flag sets the budget. No
  action needed.

### Breaking

- `verify` decides every check with its native checker. `tlc_result:` prints only under
  `--with-tlc`, `--backend tlc` is deprecated, and `// expect verify:` lines read `ok` or
  `fail <Names>` (#176 to #179, plan in #168).
- Verdicts change for nullable `Enum` and `Bool` columns (#359), comparisons of two nullable
  columns (#355), restrict-family deletes (#199), unique column sets (#222), the keys of a
  deleted row (#212), and a `can_reach` whose cone stops at a cap (#246).
- `in` and `not in` in a logical `@derived` are null while the column is, as `==` is; a list
  with `null` holds there (#374). Rules and guards still read a null as in no list.
- `verify --prove` (experimental) budgets z3 by resource units, and decides a cone stopped
  at the memory limit when z3 proves every rule it checks (#232).
- Invalid `Enum` and `Bool` defaults (#187) and out-of-range Int defaults (#180) fail to
  load. `UnresolvedPropertyAtom` is renamed `UnresolvedPropertyColumn` (#160).
- `export --kind typescript-states` and `states --format typescript` are removed. Unknown
  `rdra.toml` tables and keys are errors.
- `codegen` prints TypeScript, Rust and Go in the Kamae shapes, names its obligations, and
  writes traces in format 3 (#363).

### Added

**verify and the native checker**

- `verify` checks every invariant, `after` assertion and property, `always`, `eventually`
  and `leads_to` included, on the graph BFS explores, under each property's fairness (#176
  to #179).
- `--with-tlc` runs TLC on the same cones and fails the run with `error[EngineDisagreement]`
  when the two disagree. It also cross-checks `stable`, `unchanged`, `precedes` and the
  state models of entity cones up to 100,000 states (#201).
- New `property` forms: `stable(p)`, `unchanged(E.col, ..).when(p)` and `precedes(p, q)`
  (#166), and `can_reach(p)`, which finds an instance that can never finish (#167). A
  property over several entities takes `.along(..)` and `.global()` (#165).
- `--max-states`, `--max-patterns` and `--temporal-budget` on `verify`. Without
  `--max-states`, `verify` has no state cap; `--memory` stops a run.
- `--memory` on `check`, `states` and `verify`, and `memory` under `[check]` / `[verify]`
  in `rdra.toml`: 4GiB for `check` and `states`, 16GiB for `verify` (#174).
  `MemoryCapReached` estimates the states the cone holds and the `--memory` that finishes it.
- `Vacuous_<rule>` warns when a rule holds only because nothing it reads exists or its
  trigger never holds, in `check` and `verify` (#170, #173).
- `verify --prove` (experimental) proves state rules for any number of rows, any Int value
  and any time with z3, as inductive invariants. It mines helper lemmas, takes user lemmas
  marked `.lemma()`, prints a counterexample to induction for an unproved rule, and marks the
  rules the SQL schema does not enforce. `--deny-unproved` and `--z3` (or `RDRA_Z3`) go with
  it (#141, #147). See [Proofs](docs/formal-verification.md#proofs-for-any-number-of-rows).
- `triggers(Event, UseCase).counted(k)` runs a handler once per raise, up to `k` pending, and
  reports `EventOverflow_<E>_<Ev>_<UC>` past it (#220).
- `--instances <Entity>=<n>` and `instances = { Loan = 4 }` give one entity its own slot
  count (#216).
- `.at_most(n, ..)`, `.at_least(n, ..)` and `.exactly(n, ..)` count related rows, and a
  card's child side takes a maximum (`0..3:1`), checked as `MaxCard_<Child>_<role>` (#216).
- A delete that a restrict-family key blocks adds the invariant `DanglingKey_<Child>_<role>`
  (#199).
- `check --guards` prints the rules each guard protects, and the guards no rule needs (#198).
- New diagnostics: `CountedTriggerInvalid` and `UncountedTrigger` (`.counted`),
  `QuantifierCountSpelling` and `CountAboveBound` (counted quantifiers),
  `FairOnSafetyProperty`, `FairOnReachProperty`, `GlobalWithAlong` and `UnbindableScope`
  (properties), `IdentityStartSlots` (`--instances`), `InvalidRowEstimate` (`rows`),
  `DeleteLeavesChildren` (info on a `cascade` delete), and `LassoFault` (a checker bug).

**Instance symmetry** (experimental, #212)

- `verify --symmetry never|always`, or `symmetry` under `[verify]`, explores a cone up to
  instance symmetry: one stored state per orbit of states that differ only in which slot
  holds which row. It covers safety cones, reduced cones and their sub-lifecycles,
  `always`, `eventually` and `leads_to` properties, and the state models of an entity cone
  that stops at the memory limit. A counterexample is lifted to concrete states and replayed
  before it prints. The default is `never`. See
  [Instance symmetry](docs/design/instance-symmetry.md).

**`check --code` and codegen** (experimental, #363)

- `check --code[=fresh|build|run]` asks whether the service code has what the model
  requires. `[code.rust]`, `[code.go]` and `[code.ts]` in `rdra.toml` name the files, and
  `codegen --code` writes them. `fresh` regenerates and compares, `build` compiles a probe
  and maps each compiler error to a use case (`CodeMissingUseCase_*`, `CodeIncomplete_*`,
  `CodeSignature_*`), and `run` runs the conformance test. An obligation ledger requires an
  owner for each obligation (`rdra: obligation <name> [file]` or `[code.obligations]`). See
  [`check --code`](docs/cli-reference.md#check---code) and the
  [design](docs/design/code-check.md).
- The generated code has a contract per use case. `codegen --conformance <FILE>` adds a
  conformance port and a harness, and writes the traces the harness drives a service along,
  in all three languages (#330). An action with no printed function gets an entry point
  `run_<action>` in its contract (#335). Each function runs in one transaction, and each result names what the
  written rows must still be at commit (#332). See
  [The conformance harness](docs/design/algebraic-codegen.md#conformance). `codegen --probe`
  writes only the probe `check --code=build` compiles.
- `codegen --check <FILE>` exits 1 when the file is not what the model generates, and says
  whether the file, the model or the generator changed (#333).
- `codegen --format json` prints the contract as data.
- `codegen --lang ts --seal` (or `seal = true`) stops code outside the module from building a
  state from an object literal.
- Actor capabilities in the contracts: a use case's entry points take a capability of an
  actor that performs it, so a call by another actor does not compile (#337).

**Model and lint**

- An entity takes a `rows` estimate (`rows 5000`). `lint` `query-index-missing` and the SQL
  export's index comments cover timer sweeps, large quantifiers, and guards that read an
  entity across the table (#140, #142).

**Samples, skills and developer builds**

- `samples/oidc-auth` models an OpenID Provider with every OpenID Connect authentication
  scenario.
- The `rdra-ish-diagram` skill gives the structure of a PRD and a design document built from
  the model ([guide](skills/rdra-ish-diagram/references/documents.md)). The sample design
  documents open each BUC with its sequence diagram (#139).
- Cargo features for development: `perf` prints time and memory per pass and run under
  `RDRA_PERF=1`, and `shadow` checks each fast path against its reference twin (#275, #296).

### Changed

**Memory and speed** (#296)

- A run keeps fewer bytes per state: states packed into the bits their domains need,
  compact edges, and segmented buffers (#207, #255). `--memory` counts those bytes, so a run
  that stopped at the limit now stops later or finishes. The stop point is still the same on
  every machine.
- `verify` is faster with the same output. BFS runs on several threads and cones that
  reduce to the same system share one run (#163, #209, #372). Reduced cones share their
  quotients (#252, #289), one cone at a time, so the result under a tight limit no longer
  depends on the thread count (#244). BFS pre-filters guards and evaluates only the checks
  a cone reads (#251, #253).
- Without `RDRA_JOBS`, one BFS run uses a third of the cores, 4 to 12 (#371).
- A safety cone stops once every check on it has a counterexample (#213), and an entity cone
  that stops at the memory limit frees its room for the next cone (#284). The `(N states)` of
  a failing cone line can differ from earlier releases.
- `verify` reduces cones whose TLA+ tables print up to 530,000 cells (#284), and decides a
  property on the reduced cone first (`Cone_<P>_WF: ok on the reduced cone`).
- Only a run that builds an entity view gathers view patterns, so the pattern cap stops no
  run of `verify` (#251).

**check, states and the generators**

- `check` and `states` have no state cap by default; `--memory` stops a cone. The default
  `--max-patterns` follows `--instance-count`: 1,024 at one instance, 2^18 at two.
  `codegen`, `next` and the lifecycle gate run at `check`'s caps.
- `diagram`, `list`, `csv` and `export` explore the lifecycle only for the state diagram
  and the TLA+ export (#285). The stderr note about lifecycle errors on the other outputs is
  gone; run `check` for them.
- `check` notes the temporal properties it does not check: `note: <n> temporal properties
  were not model-checked by check; use verify`.

**TLC**

- The flake's `tlc` runs TLC 1.8.0 on JDK 25, with a class-data-sharing archive, and a
  `tlc-batch` launcher runs small jobs in one JVM (#309, #310, #314).
- `verify --with-tlc` sizes each TLC heap by its module, reruns once at twice the heap after
  an out-of-memory error, and runs as many TLC jobs at once as `--memory` holds (#309).
  `RDRA_TLC_HEAP` and an `-Xmx` in `JAVA_TOOL_OPTIONS` still set every heap.

**CI and release**

- A `v*` tag push now also publishes to PyPI: `release.yml` dispatches
  `publish-pypi.yml` once the GitHub release is out. Both check that the tag,
  `Cargo.toml` and `pyproject.toml` name one version (#362).
- `nix profile install github:manji-0/rdra-ish-dsl` installs `rdra-ish` and `rdra-ish-lsp`
  with the `tlc` and `z3` that `verify` runs.

### Fixed

**Language server**

- Results use the paths the editor opened, so a workspace opened through a symlink shows its
  diagnostics.
- Diagnostics of a deleted, renamed or moved file are withdrawn.
- No crash on hover, signature help or completion after a multi-byte character (#356).
- Formatting gives the same text as `rdra-ish fmt`; format on save no longer adds a blank
  line (#357).
- Analysis runs off the message loop and publishes only the latest result (#157).
- An unfinished declaration at the end of a file no longer empties the file's outline and
  symbols.

**codegen**

- A logical `@derived` column is computed in the transition functions, not copied from the
  row read.
- A name that is a keyword of the target language is escaped (`r#return`, `return_`)
  (#265).
- Output compiles for an entity whose state column is `@null`; the Go probe imports the
  domain package under `[code.go] package` (#363).
- On Windows, each `site` is relative to the project and uses `/`, as on Linux and macOS,
  and `check --code=build` reads `go vet`'s `vet.exe:` lines, so it names a missing method
  instead of a failed build (#393).

**verify**

- `verify --prove` above one instance also offers the lemma candidates mined at one
  instance (#231).
- `verify --with-tlc` names the cause when TLC 1.7.x fails reading a trace back on JDK 21
  or later (#314).

**export**

- `export --kind sql`: a `@derived` `in` list with `null` or `present` tests `IS NULL` /
  `IS NOT NULL`, not `= NULL` (#374).

**Model, diagrams and lint**

- A use case a BUC holds through a flow step counts as the BUC's for permissions, actor
  inputs, the `VIA` column of `states`, and the `TimerTriggeredUseCaseUnreachable` and
  `TriggeredUseCaseUnreachable` warnings (#161).
- A BUC whose id another kind also uses reaches its use cases (#158).
- `invokes(UseCase, Entity)` with the wrong kinds adds no relation, so it draws no
  follow-on diagnostics (#159).
- Warnings print in id order (#152); ER relations sort by entity id (#153); a duplicate
  definition leaves no ghost node (#154); a copied enum key column keeps its labels (#155).
- `diagram --all` fails on an emitter error (#156), and `diagram --help` describes `--all`
  and `--kind sequence` as they run (#247).

### Known issues

- Phases 4 and 5 of the native temporal plan are not in this release (#168). A temporal
  property whose cone leaves it open, such as patent-ops' `GrantEnds`, still ends as
  `not decided` where the whole model is too large, and a counterexample on a reduced cone
  is repeated on the unreduced one. A minor release may decide such a property, as
  [compatibility](docs/compatibility.md) allows.
- `--memory` bounds what the state stores hold, not the whole process (#237, #242, #243).
  A run that stops at the limit has been measured at up to 1.85 times it. Set `--memory` to about half
  the memory you can spare. See [Memory limit](docs/cli-reference.md#memory-limit).
- TLC 1.7.x on JDK 21 or later fails reading traces back (#314). Use the flake's TLC 1.8.0,
  or run TLC 1.7.x on JDK 17.

## v2.3.0 - 2026-11-18

Upgrading from v2.2.0 needs no change: a model that passed `check` and `verify` still
passes with the same findings, and every new form is opt-in. The release adds
`export --kind sql` for PostgreSQL and SQLite, with entity-local rules as named `CHECK`
constraints, and the data-model detail a schema needs: column type arguments, generated
keys and computed defaults, `.references(...)`, `table` names, `@version`, and partial
unique indexes on soft-deleted entities. A `reads` can declare how it finds its rows, which
gives `lint` `query-index-missing` and the indexes and `SELECT`s the SQL export writes, and
`maps_field` now maps a DTO field to a column. `fmt` keeps an unquoted `@default(0)` as
written, the skills now match the language, the TLA+ export is about a third the size on a
large model with the same checks, the SQL and DBML exports carry rule labels and, in DBML,
the rules, `verify` explores its cones on several cores, and `diagram` can be scoped by
actor or entity and written as a set.

### Added

- `diagram` narrows and writes by use: `--actor` draws the use cases an actor performs and
  `--entity` the ones that touch an entity (`usecase`, `robustness`); `--entity` on `er` and
  `information` draws the entity and the ones it relates to; `sequence --buc` plays a BUC's
  use cases in order in one diagram; `--all -o <dir>` writes the review set, one file per
  diagram; and `--title` and `--legend` put on the rendered image what the `%%` header says
  to a reader of the text. A diagram past Mermaid's default limits (50,000 characters, 500
  edges) now draws a warning that names how to narrow it, and one with nothing to draw a
  note ([CLI reference](./docs/cli-reference.md#diagram)).

- `maps_field(Dto.field, Entity.column)` maps a DTO field to the column it carries, a
  generated key column included (`DuplicateFieldMapping` for a second mapping of one
  field). JSON Schema marks the field `x-rdra-ish-maps-to`, and the SQL export selects the
  mapped columns for a read by an API, under the response field names
  ([language reference](./docs/language-reference.md#mapping-dto-fields-to-columns)).

- Query shapes on `reads`: `.by(columns)`, `.order(column.desc, ...)`, `.page(cursor | offset)`,
  `.count()`, and `.sum(column)` say how a read finds its rows (`InvalidQueryShape` when they
  do not fit). `lint` `query-index-missing` warns at a read no key or `@index` serves and
  names the index it wants, with the `@tenant` column first and the primary key closing a
  cursor page. `export --kind sql` writes those indexes and each read's `SELECT`, keyset
  page included, as comments
  ([language reference](./docs/language-reference.md#query-shapes)).

- Schema details for the SQL export: `relate(...).references(sku)` points a key at a parent
  unique set other than the primary key (`ReferencesNotUnique` otherwise); an entity's
  `table "order_lines"` clause names its table in SQL and DBML; `@version` marks an `Int`
  optimistic-lock column. On an entity with a `@soft_delete` column, the SQL export makes
  each declared unique set a partial unique index over live rows
  ([language reference](./docs/language-reference.md#relate-and-fk-generation),
  [CLI reference](./docs/cli-reference.md#sql-export)).

- Column types take arguments for what the schema stores: `String(255)`, `Decimal(10, 2)`,
  `Money(12, 2)`, `DateTime(tz)` / `DateTime(local)`. `@generated(identity | uuid | ulid)`
  says how a key's value is made, `@default(now())` / `@default(uuid())` a default the
  database computes, and `@on_update(now())` the value each update writes. The SQL, DBML,
  and JSON Schema exports print them; `check` and `verify` do not read them, except that a
  `@null` column with a computed default starts present. A foreign key column copies its
  parent's detail. Wrong arguments are `InvalidTypeArgs`, a function on the wrong column
  `InvalidColumnFunction` ([language reference](./docs/language-reference.md#column-types)).

- `export --kind sql [--dialect postgres|sqlite]` writes SQL DDL from the logical data model:
  tables, primary and unique keys, foreign keys with their actions, an index per `@index` and
  per foreign key, Enum and variation types, `@default`, and `@derived` as a generated
  column. Every entity-local rule (`@check`, `forbidden`, `invariant`, `required`,
  `exclusive`) is a `CHECK` constraint named as `check` names it, written so that a null
  operand means what it means in the model. Rules the schema cannot enforce close the script
  as a comment, by name ([CLI reference](./docs/cli-reference.md#sql-export)).

### Changed

- `verify` is faster on a large model, with the same result. Most of its time was the
  exploration `rdra-ish` does itself before any TLC run, on one core: the cones are now
  explored side by side (`RDRA_JOBS` sets how many, the machine's cores up to 8 by
  default), and an action's parameter choices are walked without allocating each one.
  clinic-ops goes from 73 s to 28 s on 4 cores; a model one large cone dominates gains
  about 15%. `check` and `states` explore the same way.

- The SQL and DBML exports say more of what the model says. In SQL, `col in (a, b)` is
  `IN ('a', 'b')` instead of a chain of `OR`, a rule's `.label` is a comment above its
  `CHECK` and beside the rule in the list of what the schema does not enforce (which showed
  the label in place of the rule), a variation's label and its values' labels are a comment
  above its type, and comments head the types, the tables, and the foreign keys. In DBML,
  a table lists its rules in its `Note`, by the names `check` gives them; they were absent.

- The TLA+ export is shorter to read; what it checks is unchanged. An action's `UNCHANGED`
  names an entity it leaves alone by the tuple `<E>_vars` instead of listing its variables
  (the clinic-ops module goes from 419 KB to 147 KB), `VARIABLES` has a line per entity, a
  `transitions` whose arms all move to one state writes `col' = [col EXCEPT ![p] = "to"]`
  in place of a `CASE` with an unreachable `OTHER` arm, and a comment before each action
  says what its parameters range over (`\* p0: Order (new), p1: Customer (read)`).

- The skills match the current language: the predicate tables of `rdra-ish-write` and
  `rdra-ish-review` drop the removed `sets(UC, Entity, col == v)`, `drives(UC, Entity, ...)`,
  and top-level `when(...)` forms, and list `.references`, `.global()`, the query shape on
  `reads`, `.apart()`, and the DTO form of `maps_field`. The skills cover the SQL export,
  the new annotations, `UnjoinedWrite`, `multi-rule-unscoped`, `end-redundant`, and
  `check --actor` / `--without-buc` / `--without-usecase`, and every `rdra` block is written
  as `fmt` prints it. `scripts/check-skill-snippets.py` now runs `fmt --check` on each block.

### Fixed

- `fmt` kept a `@default` value as written only when it was an identifier: `@default(0)`
  became `@default("0")`. It now keeps a bare value bare and a quoted one quoted.

## v2.2.0 - 2026-11-16

Upgrading from v2.1.0 needs no change: a model that passed `check` and `verify` still
passes with the same errors. The release adds `@end(...)` for states a row may stay at,
two checks that one instance per entity cannot show (the `UnjoinedWrite` warning and the
`multi-rule-unscoped` lint, each with a way to say the broad form is meant), runs that
leave out the use cases of other actors or BUCs and still decide deadlocks, a `FAIL:`
line at the end of a failed `check`, `--version`, and `verify --tlc-jar`. A model may now
draw the new warnings; they do not change the exit status. It also fixes a panic in the
BFS of a reduced cone.

### Added

- `rdra-ish --version` prints the version.
- A failed `check` ends with a summary line on stdout, as a clean run ends with its `OK:`
  line: `FAIL: 1 error, 0 warnings within 1 instance per entity, Int 0..5`, or
  `FAIL: <E> errors, <W> warnings; the model did not load, so nothing was explored` when a
  load error stops it ([CLI reference](./docs/cli-reference.md#check)).
- `@end(v, ...)` on an `Enum` or variation column declares states a row may stay at for good,
  such as a stock row waiting at `free`. Staying at one is no `Deadlock`, and the state
  diagram draws it as an end state. An unknown value is `UnknownEndValue`, `@end` on a
  column without values is `EndOnNonEnumColumn`, and `lint` `end-redundant` warns on a
  value no `transitions` arm leaves ([language reference](./docs/language-reference.md#column-annotations)).
- `check` warns `UnjoinedWrite_<UseCase>_<A>_<B>` when a use case writes two entities that a
  key path relates only through entities it does not write, such as `Account` and `Store`
  through `Device`: one run may write rows of different `Device` rows, which `check` at one
  instance cannot show. The warning names the `updates(UseCase, Between)` that joins them;
  `.apart()` on `creates`, `updates`, or `deletes` marks a write meant as a row of its own
  ([language reference](./docs/language-reference.md#chain-methods)).
- `lint` `multi-rule-unscoped` warns on a `forbidden` or `invariant` over several entities
  with no `.along(...)` when keys relate them: it holds over every combination of rows, and
  `check` at one instance sees one only. The hint names the `.along(...)` of the shortest key
  path. `.global()` marks a rule meant for every combination; with `.along(...)` it is
  `GlobalWithAlong` ([language reference](./docs/language-reference.md#chain-methods)).
- `check`, `states`, and `verify` take `--without-usecase <UC>`, `--without-buc <BUC>`, and
  `--actor <Actor>`, which assume the other use cases never run and leave them out. Unlike
  `--buc`, the run still decides deadlocks, witnesses, and use cases that never run, so a
  state one actor cannot leave by their own use cases is an error even when another
  actor's use case leaves every state. The `scope:` line lists the use cases left out
  ([CLI reference](./docs/cli-reference.md#partial-runs)).
- `verify --tlc-jar <path>` and `RDRA_TLC_JAR` run TLC as `java -cp <path> tlc2.TLC` from
  `tla2tools.jar`. The error for a missing TLC lists the ways to get it, and the CLI
  reference has a [Getting TLC](./docs/cli-reference.md#getting-tlc) section.

### Changed

- The clinic-ops sample joins the rows its use cases write: an appointment takes a slot of
  a `ProviderSchedule`, a payment posts to an `AccountBalance`, and a new `FollowUpMessage`
  (one per care plan, sent while it is open) carries the follow-up the care coordinator
  reviews. `PatientMessage` keeps the one-way notices.

### Fixed

- The BFS of a reduced cone no longer panics (`index out of bounds` in `explore/bfs.rs`)
  on a class move of an S action whose T params the extended sub-lifecycle dropped, such
  as a use case that updates a row of the sub-lifecycle and a related row outside it. A
  class move now carries its params in the cone action's numbering, and a lifted trace
  takes the cone's step for such an action.

## v2.1.0 - 2026-11-08

Upgrading from v2.0.0 needs no change: no model, command, or verdict changes. The release
adds `rdra-ish codegen`, an experimental subcommand that prints a model as TypeScript, Rust,
or Go domain code for an agent to finish: data and state types, a transition function per
use case read from the transition system `check` and `verify` explore, rule checks, row
conversions, and dispatchers, with the obligations the verification assumes in its header.
The subcommand and its output are outside the [compatibility](./docs/compatibility.md)
contract. It also fixes the types `typescript-states` prints for Int and present columns.

### Added

- `rdra-ish codegen <inputs> --lang ts|rust|go` (experimental, outside the compatibility
  contract) prints the model's data layer as one compilation unit for an agent to finish:
  value sets, id types, entity and DTO records whose key columns take the parent's id type,
  and the numbered obligations `check` and `verify` assume of the data
  ([CLI reference](./docs/cli-reference.md#codegen),
  [design](./docs/design/algebraic-codegen.md)). Every sample's output builds under
  `tsc --strict`, `rustc -D warnings`, and `go vet` (`tests/codegen_builds.rs`); the dev
  shell gains TypeScript and Go.
- `codegen` prints an entity with a lifecycle column as a state type: one variant per value
  of its tag column, the union in TypeScript, an enum of structs in Rust, a sealed interface
  in Go. A variant narrows a nullable column only where an `invariant`, `forbidden`, or
  `required` rule on that state says so. `codegen` runs `check` first and refuses a model it
  rejects, unless `--allow-failing`.
- `codegen` prints a transition function per use case of one transaction and per
  combination of the source states of its rows, from the transition system `check` and
  `verify` explore: source states as argument types, conditions as `Rejected`, effects
  written by the body, open values as inputs, raised events in the result. A use case it
  cannot print yet is listed in the header with the reason. `tests/codegen_equivalence.rs`
  checks every move BFS makes on the samples against the functions, and that a function
  over one row allows no move BFS lacks.
- `codegen` prints a rule check per record and state type: the names of the entity-local
  rules (`forbidden`, `invariant`, `required`, `exclusive`, `@check`) a row breaks, read
  from the invariants `check` and `verify` check. A rule over several rows stays an
  obligation. `tests/codegen_equivalence.rs` checks that no row of a state BFS reaches
  fails its check.
- `codegen` prints a flat row type per state type with conversions both ways (a row its
  state rules out is an `InvalidRow` naming the column), and a dispatcher per use case that
  runs the transition function of the rows' states or reports `NotEnabled`.
  `tests/codegen_behaviour.rs` runs the printed TypeScript, Rust, and Go on a fixture model
  and checks the conversions, the dispatch, `Rejected`, and the rule checks.
- `codegen` lists candidate rules in its header: a nullable column every reachable row of
  a state holds present or null with no rule saying so, as the rule that would narrow the
  type, and a column null in every reachable state as one no use case writes.
- `codegen` prints a use case split into transactions as one function per step, linked by
  run marks: a step returns the mark of each row it leaves for the next step, and the next
  step takes it as an argument. The header lists what storing the marks requires.
  `tests/codegen_equivalence.rs` now covers the steps, the marks they leave, and every key
  a function sets.
- `codegen` prints the use cases events trigger: an event carries the id of each row its raise
  marks, and a triggered use case takes the event and checks that its row is the event's.
  `tests/codegen_equivalence.rs` checks that each raise marks the row the event names.
- `codegen` prints a choice among arms as one function per target state, guarded by the
  `.when` conditions of its arm, with the target as a dispatcher argument, and a second
  lifecycle column as a branch on its value.
- `codegen` prints a `.has` / `.none` condition over a list of the related entity's rows,
  an input, filtered by key; the conformance test evaluates it over every present row.

### Fixed

- `export --kind typescript-states` and `states --format typescript` type an Int axis as
  `number`, not as the bounded values the check explored (`stock: 1`), and a present value
  of a column with no `present:<type>` by the column's declared type, not `unknown`. Patterns
  that then print the same object print it once.

## v2.0.0 - 2026-11-06

Upgrading from v1.2.0 needs no change to a model's syntax: every model that loads on 1.2.0
loads on 2.0.0. Two changes break what a script or a model's results rely on. The rule names
`CrossForbidden_<E>_<n>` and `CrossInv_<E>_<n>` are `MultiForbidden_<E>_<n>` and
`MultiInv_<E>_<n>` (#111): replace the prefixes in `// expect` headers and hand-written
`.cfg` files. A use case triggered by an event runs only after the event (#112): on a model
with `raises` and `triggers` between use cases, a false counterexample that ran the handler
first goes away, and a handler whose event never comes is a new deadlock or `Runs_` finding.
A use case that also starts without its event needs a second event raised where it starts.
Each entry below names what moves and how to migrate.

### Breaking

- A rule over more than one entity is named `Multi*`, not `Cross*` (#111). The names in
  `check`, `verify`, `export --kind tla` and the `.cfg` files follow; `<E>` and `<n>` are
  decided as before, so every `<n>` and every other rule name stays as it was.

  | Before | Now |
  | --- | --- |
  | `CrossForbidden_<E>_<n>` | `MultiForbidden_<E>_<n>` |
  | `CrossInv_<E>_<n>` | `MultiInv_<E>_<n>` |

  To migrate, replace the two prefixes in the `// expect` headers and in a hand-written
  `.cfg` or script that names a rule. A model needs no change.
- A use case that a use case's event triggers runs only after its event (#112). `raises(UC, Ev)`
  and `triggers(Ev, UC2)` order the two: the last step of each raiser sets a latched mark
  `<E>._raised_<Ev>` (`<E>_raised_<Ev>` in TLA+) on its rows of the entities the raisers
  share, and the first step of `UC2` runs only on a row that carries it, as its own row, its
  parent through the raiser's key, or an extra `Triggered` row joined by the one direct key
  between the entities. Nothing clears the mark, so after the first raise the handler runs as
  often as its states allow, and a raiser never waits for a handler. A timer and an event an
  external system raises stay free. The rules are in `docs/state-derivation.md`, "Triggers",
  and the design in `docs/design/event-order.md`. The `bounds:` line is unchanged, so this
  changes verdicts within the same bounds, which `docs/compatibility.md` names as breaking:
  - A handler whose event never comes on its rows is a new `Deadlock` of the row that
    waited for it, with `guard: event <Ev> was raised on the bound row (triggers)` among
    what blocks it, or `Runs_<UC>` when the event's effect contradicts the handler's guard.
  - A use case several events trigger has one action per event, `<UC>_by_<Ev>`, which
    traces and the TLA+ module name; `check` and `verify` judge the variants as one use case
    (`Runs_<UC>`, `Arm_<UC>_<from>_<to>` under the use case's name), and
    `after(UC).assert` is checked after each variant. An assert atom on the entity a
    handler binds only through a `Triggered` row now reads that row, the row of the run,
    where before it read every present row of the entity (`UnboundAfterRead`), so the
    assertion's rows change.
  - Three new infos: `UnanchoredTrigger_<E>_<Ev>_<UC>` (the raisers bind no entity in common,
    so the trigger stays free), `UnjoinedTrigger_<E>_<Ev>_<UC>` (no key joins the handler's rows
    to a raised row, so any raised row lets it run), and `TriggerNeverRuns_<E>_<UC>_<Ev>` (one
    variant never fires while another does, on a cone that ran to the end). A variant that
    did not fire only on cones that stopped at the cap is `whether <UC>_by_<Ev> can run is
    not decided` under `not checked:`, which `--deny-undecided` fails.
  - The info `triggered-usecase-unguarded` now says that the use case runs in every state
    after its start, as often as it is enabled, where it said that it ran before the event.
  - A cone of an invariant, an assert, or a property that does not hold every raiser leaves
    the mark out and runs the handler unordered there, as 1.x did; its counterexample then
    carries `note: ... runs <UC> without <Ev> having been raised`. An entity view keeps
    its own use cases' marks, so a deadlock or `Runs_` of the entity is judged with the order.

  The #30 model, `samples/formal-verification/event_order.rdra`, now passes `check` and
  `verify` without a guard: its `after(IssueCert).assert` holds because `IssueCert` runs only
  on the executed order. To migrate, a guard that only restated the order (the state the
  raise left the row in) may be removed; the samples keep theirs, since they document the
  precondition the handler relies on. A use case that in the domain also starts without the
  event needs a second event raised where it starts, since `triggers` has no opt-out:
  insurance-claim-ops' `ReportSurvey` now raises `EvSurveyReported`, which triggers
  `AssessDamage` beside the two settlement events. insurance-claim-ops' `verify` at 2
  instances now reports `Deadlock_ClaimCase_status_assessed`, which its `// expect verify`
  header names: both claim slots can be filed under one case, so the other case has no claim
  whose event closes it (the sample's README, Known verification gaps).

### Changed

- `verify` reduces more cones (#112): a sub-lifecycle may read target-side vars that only
  rise, as inputs whose reads fold into one bit per row where they can, and a reduced cone
  whose TLA+ tables would pass 200,000 cells falls back to the split without inputs, or to
  the unreduced cone (`docs/formal-verification.md`, "Reduction by an independent
  sub-lifecycle"). State counts change, and a cone that stopped at the cap may now decide
  its findings; a decided verdict stays as it was.

## v1.2.0 - 2026-11-05

Upgrading from v1.1.0 needs no change to a model: every model that loads on 1.1.0 loads with
the same verdict, errors and `// expect` results, and `check` and `states` print the same state
counts. `verify` explores a cone reduced by its independent sub-lifecycle (#74), so the state
counts it prints shrink and a counterexample can name a use case of the sub-lifecycle; state
counts are outside `docs/compatibility.md`. A generated name changes only where two names
collided (#103), which 1.1 got wrong. New forms (`sets(..).when(Condition)`) and the
`StateModel_<E>` specs of `export --kind tla` are additive.

### Fixed

- A generated action name, `<UC>_<n>` for a step of a split use case or `Tick` for the
  clock, that is a use case's id takes the first free `<name>_<k>` from `_2` (`Go_1_2`,
  `Tick_2`), so two actions never share a name. A model with a use case `Go_1` beside a
  split use case `Go` merged the two in every output named by action: `check` reported
  `whether Go_1 can run is not decided` while both ran, and a step's label read its
  transaction number off the name. The run findings of a cone aggregate by the action's
  identity, and a step's label prints its transaction number from its origin. A model whose
  generated names collide with nothing keeps every name and every output.
- The `Succ_<A>` table of a reduced cone's TLA+ module is one tuple with a cell per class,
  not a chain of `@@` entries, which TLC evaluated one nested call per entry: a
  sub-lifecycle of about a thousand classes overflowed the JVM's stack, and `verify`
  reported `tool_error` on a cone that 1.1 decided. The module no longer extends `TLC`.
- Generated names that a model's ids spell no longer collide (#103). Each takes the first
  free `<name>_<k>` from `_2` only on a collision, so a model whose names collide with
  nothing keeps every name and every output.
  - A rule name: entity, column and role ids may hold `_`, so `Cart.Line_qty`'s check and
    `Cart_Line.qty`'s were both `Check_Cart_Line_qty_0` (and `MinCard_A_B_C` both `A_B`'s key
    to `C` and `A`'s to `B_C`), and `verify` listed one name as `ok` and as a counterexample.
    A rule name that a temporal property is named takes `_2` too, so the property keeps its
    declared name: it printed as `Forbidden_Job_0_2`.
  - In the TLA+ module, a rule or a temporal property keeps the name `check` prints beside
    a var, an action, or an `<E>_Ids` set of that spelling, which takes `_2` instead. A
    property `Job_status` beside the column `Job.status` was `Job_status_2` in `verify`,
    and an entity `Forbidden` with a column `Job_0` left `INVARIANT Forbidden_Job_0_2` in
    the cfg under the finding `error[Forbidden_Job_0]`. A suffix skips a name another item
    asks for, so a renamed `Start` beside a use case `Start_2` becomes `Start_3`.
  - The `Rep_<var>` and `Succ_<action>` tables of a reduced cone: a use case named
    `Succ_Swing` or `Rep_Gate_status` defined the name twice, and SANY failed the cone with
    `tool_error`.
  - The files `verify` writes: a property `P_WF` or `P_Full` beside a property `P` shared
    `Cone_P_WF` or `Cone_P_Full` with `P`'s second run, which then read the other spec
    (`tool_error`, or `not decided` on a violated `P`); a property `X_rest1` shared its cfg
    with the rerun of the cone `Cone_X`; and `-o Cone.tla` named `P`'s whole-model run
    `Cone_P`, over `P`'s cone. The whole-model module keeps the name `-o` gives it, each
    check's own `Cone_<name>` comes next, and the `_Full`, `_WF`, `_rest<n>` and
    whole-model run names take `_2`. File names are kept apart ignoring case: properties
    `Ready` and `ready` wrote `Cone_Ready.tla` and `Cone_ready.tla`, one file on macOS and
    Windows, and ended in `tool_error`; the second is now `Cone_ready_2.tla`.

### Added

- `export --kind tla` writes the deadlocks and missing witnesses for TLC alone (#97). Beside
  `RdraSpec.tla` and `RdraSpec.cfg`, which do not change, it writes per entity cone with a
  state model `StateModel_<E>.tla`, the cone as `verify`'s BFS explores it, with one
  `Witness_<E>_<col>_<s>` invariant per state and one `Deadlock_<E>_<col>_<s>` invariant per
  state with a way out, named as `check` names the findings. `StateModel_<E>.cfg` checks the
  `Deadlock_` invariants: TLC reports one violated in a state with an instance at `s` and no
  step left that changes the column's cone, so a column another use case toggles does not
  hide the deadlock. A pass does not prove that there is none: a cycle anywhere in the
  column's cone, such as another column a guard reads that moves back and forth, hides it,
  and `check` and `verify` still decide the deadlocks. `StateModel_<E>_witnesses.cfg`
  checks the `Witness_` invariants, each violated where its state is reached: one TLC does
  not report is a missing witness. On every sample TLC alone finds what the BFS finds, which
  `engine_equivalence` checks, and the test pins one model whose deadlock TLC misses. The
  docs warn that `-continue` prints a trace for each violating state, and that `export`
  leaves the `StateModel_` files of an earlier export in place. The note on
  lifecycle errors names the new specs in place of saying that TLC alone checks no deadlock
  or witness. `verify`, `check`, and their output do not change.
- `sets(UC, E.col == value).when(Condition)` (#98): the use case leaves the value only while
  the condition's `holds` body holds, read as a `chooses(..).when(Cond)` value guard reads it,
  on a created row after the step and on an updated row before it. The lines of one column
  are one choice, and a use case none of whose lines is enabled does not run. The columns
  the guard's body reads are state, as an arm guard's are, also where no other rule reads
  them (#110). A deadline can so follow the row's reason:
  `sets(Extend, Extension.due_on == 3).when(ExpertInquiry)`, and
  the timer's use case waits for it with `holds(Due, Extension.due_on <= now)`. A timer
  needs no parameter for this: it is about the rows its use case writes, and that use
  case's guards read them. An unguarded `sets` or a copy of the same column beside a guarded
  line is `ConflictingEffects`, `.when` on a copy is the new error `SetsWhenOnCopy`, and a
  guarded value never left is the `ValueNeverChosen` warning. `check`, `states`, the TLA+
  export and `verify` read the lines as they read guarded `chooses` values; the sequence
  diagram writes the guard in `[...]` after the value. Every model that loads on 1.1.0 loads
  with the same verdict, errors, state counts and rule names: `.when` on `sets` was an
  `UnknownChainMethod` error.

### Changed

- `verify` explores and checks each cone reduced by its independent sub-lifecycle (#74): the
  entities of the cone that its targets' actions never write are explored on their own and
  quotiented by stuttering equivalence with respect to what the rest of the cone reads of
  them, and the reduced cone decides what the cone decides (the argument is in
  `docs/formal-verification.md`, "Reduction by an independent sub-lifecycle"). Verdicts,
  error names and `// expect` headers do not change; the printed state counts shrink, which
  `docs/compatibility.md` does not cover. A counterexample trace is lifted to a path of the
  cone before it is printed, so it can be longer than the reduced one and name a use case of
  the sub-lifecycle on a step; a temporal counterexample on the reduced cone is repeated on
  the unreduced cone (`Cone_<P>_Full`), whose lasso the trace reads, and the property's line
  names that run beside the first. On clinic-ops `verify --deny-undecided` takes about 40 s
  and 1.4 GB (2.5 minutes and 3.7 GB before): the `Charge` cone goes from over 8,388,608
  states to 38,533, `Prescription` from 4,266,635 to 1,690; on patent-ops `OfficeAction`
  from 4,818,909 to 1,341,705. `engine_equivalence` compares the reduced cones with TLC as
  well, and `VERIFY_FALLBACK` holds 13 cones (19 before). `check` and `states` explore the
  cone unreduced.
- A cone whose sub-lifecycle quotients to itself (every state of it a class of its own, and
  no reduction inside it) is not reduced (#101): the quotient would remove no state, and the
  reduced module carried `S_class`, a `Rep_<var>` table per observed var and a `Succ_<A>`
  table per action for nothing (249 KB for one cone of 1,294 classes), and a counterexample
  to a property ran a second time as `Cone_<P>_Full`. Such a cone's module has none of them,
  and it keeps the checks the reduced cone handed to other cones. Verdicts, error names and
  the state counts of runs that finish do not change. Of the 89 sample targets whose cone `verify` reduced, 49 had
  such a cone (`lifecycle_measure` at `verify`'s bounds and 200,000 states).
- `scripts/reduction-diff.py` runs `verify` reduced and unreduced on random models and
  compares the verdicts (#102): models with three to five entities, timers, `now`
  comparisons, `chooses`, split use cases and `.along` rules, at 2 or 3 instances. A
  diverging model is written out and can be minimized; a seed past the timeout is listed.
  CI runs a fixed set of seeds in the formal-verify job.
- patent-ops states the filing guard it left out: `FileApplication` runs only on
  approved drafts (`DraftsApproved`), the application requires its drafting order, and the
  filing moves the order to `filed`, so one order cannot back two applications (the receipt
  no longer moves it). Re-measured under the reduction of #74, `verify --deny-undecided`
  decides every check in about 30 s and 0.75 GB; the largest cone, `OfficeAction`, is
  1,341,707 states reduced (over 8,388,608 unreduced, 4,818,909 before). The cones of
  `PatentApplication` and `Patent` (293,833 and 202,569 reduced) join `VERIFY_FALLBACK`,
  which holds 16 cones.
- `engine_equivalence` compares cones of up to 300,000 states at 2 instances (200,000
  before), which takes the cones of `PatentApplication`, `Patent` and `Forbidden_Patent_4`
  in patent-ops and of `Inspection` and its two invariants in food-permit-ops off
  `VERIFY_FALLBACK`; it holds 10 cones. `docs/formal-verification.md` gives each listed
  cone's size and what keeps the reduction from shrinking it, and `lifecycle_measure` with
  `RDRA_CONE_VARS=1` prints the vars of a cone's sub-lifecycle.
- insurance-claim-ops states the settlement guard and the rule it left out: `CompleteClaim`
  runs on a first-party claim or once the case's settlement is agreed
  (`.when(ClaimFirstParty)`, `.when(SettlementSigned)`), and a liability claim is not
  completed before (`賠償の請求は示談書がそろってから完了する`). `verify --deny-undecided` decides
  every check in about 60 s; the claim's cones, 754,247 states reduced, join
  `VERIFY_FALLBACK`.


## v1.1.0 - 2026-11-04

Upgrading from v1.0.0 needs no change to a model: every model that loads on 1.0.0 loads with
the same verdict, errors, state counts and rule names. New forms (`links`, `relinks`,
`unlinks`, `transitions` with a list of sources, `.when(Condition)` on a rule, `sets` on a
Date column) and new warnings, infos and lint rules are additive. One exit status changes as a
fix (#94): `csv` and `list` write on lifecycle errors with a note and exit 0, where they exited
1; a script that relied on `csv` or `list` to fail on a lifecycle error runs `check` instead.

### Added

- `--instance-count` and `--int-range-max` on `check` and `states` (#95), with the names,
  meaning and validation of `verify`'s. The defaults stay the bounds they always ran at, 1
  instance per entity and Int `0..5`, so a run without the flags prints what it did before;
  the `bounds:` and `OK:` lines print the values used. A larger value makes more states per
  cone, so `--max-states` is reached sooner. `docs/compatibility.md`'s advice to pass the
  bounds as flags now holds for `check`.
- `sets(UC, E.date == N)` on a `Date` or `DateTime` column (#89): the number is a point on
  the clock `now` ticks through, as an Int literal is on an Int column, so a rule that reads
  `expires_at < now` has a deadline the use case sets instead of a column no use case
  writes. The `EffectOnNonStateColumn` message now lists every column type a `sets` value
  fits.
- `transitions(UC, E.col, (a, b) -> z)` (#89): one arm per listed source, the same as
  one line per source, with a `.when(Cond)` after the list guarding each arm. `fmt` keeps
  the list as written. There is no `* -> z`: whether "every state" includes the target
  and the end states has no one answer, so the sources are written out.
- `.when(Condition)` on an `invariant` and on a `forbidden` (#89): the rule reads the
  comparisons of the condition's `holds` body as if they were written in place, on an
  entity-local rule, a multi-entity one, and a quantifier, so a business rule stated once
  as a condition guards use cases and names states alike. The `holds` may follow the rule.
  A condition with no body is `WhenConditionWithoutBody`; a body with `.has/.none`,
  `.along` or `.role`, or one that compares an entity an entity-local rule does not read,
  is `RuleWhenConditionScope` with the rule to write; `.when(X)` on a rule where `X` is
  not a condition is `RuleWhenArg`. Before, a condition id in an invariant's `.when` was
  reported as `InvariantWithoutWhen`, which said nothing about the condition. `lint` does
  not flag such a condition as `condition-no-rdra-anchor`.
- `links(UC, Child, Parent)` (#89): the use case links an existing child row to an existing
  parent row through the `.optional()` key from the child to the parent, named with
  `.role(role)` where several join them. The use case writes the child, binds the parent
  it writes, the one an earlier step of its run wrote, or else any present parent, and
  links the child while it is unlinked; a linked child waits, so no `links` moves a child.
  `check`, `states`, the TLA+ export and `verify` read the link as they read a key a
  creation sets. No key is `LinkWithoutKey`, a mandatory one `LinkOnMandatoryKey`, several
  with no `.role` naming one `AmbiguousOwnerLink`.
- `relinks(UC, Child, Parent)` and `unlinks(UC, Child, Parent)` (#92), beside `links` with
  the same key rule and `.role`: `relinks` moves a linked child to the parent the use case
  binds, the same one included, so a reassignment at one instance per entity still runs,
  and takes a mandatory key too, since such a child always has a parent to move from;
  `unlinks` leaves a linked child unlinked on an `.optional()` key, the child under the
  parent the use case writes when it writes one. One use case states one of the three per
  key; a second is `ConflictingLinks`. `check` names the guard of each form.
- The warning `GuardReadsLaterStep` (#89): a `holds` body applied to a split use case compares
  an entity that only a later transaction group creates. The guard is read before the first
  group, when the run has no row of it yet, so it reads rows that are not the run's and often
  never holds. The message names `applies_to(Cond, Api)` for the API of that group, and the
  `guard:` row of the first group's `Runs_` warning ends in `read before the transaction that
  creates <Entity> (GuardReadsLaterStep)`.
- The warning `DrivenComparisonColumnWritten` (#89): a use case `sets` a column that a driven
  comparison reads and does not drive the comparison, so the comparison keeps the truth its
  last `drives` gave. The message names the `drives` to add.
- The info `DefaultOnVariationIgnored` (#89): a variation column has a `@default`, and some row
  starts at any value of the variation, since `@default` does not pick a variation column's
  start. It is not raised when every use case that creates the entity sets the column. Of the
  samples, clinic-ops (`Appointment.referral`, `Charge.kind`, `InsurancePolicy.limit_category`)
  and patent-ops (`OfficeAction.amendment`) draw it; each value is the actor's choice there.
- Four `lint` rules (#89), none of them an error. The warnings
  `comparison-unsatisfiable-in-range` and `comparison-trivial-in-range` mark a comparison of
  an Int, Money, or Decimal column with a literal that no value, or every value, in `0..5`
  satisfies (`qty > 5`, `qty >= 0`), in a rule or a `holds` body; a `@null` column is never
  trivial, since null fails an order comparison. The info `triggered-usecase-unguarded` marks
  a use case only an event or a timer starts that writes something and has no condition
  guard and no `transitions` from-state, so `check` runs it before the event too. The info
  `condition-applied-without-body` marks a condition with no `holds` body and no `combines`
  that `applies_to` a use case or an API, which guards nothing; one that `combines` is an RDRA
  trace link and is not marked. Of the samples, only clinic-ops draws one:
  `triggered-usecase-unguarded` on `CreateCharge`, which `EvEncounterSigned` starts and which
  `check` runs before any encounter is signed.
- A deadlock error of `check` at one instance per entity, where a way out needs a row of an
  entity some use case creates, ends with a row that says the deadlock may clear at
  `--instance-count 2`, which `verify` runs (#89). The error keeps its name and severity.

### Changed

- Four load and check messages say what to write (#89). No error or warning is added or
  removed, and no verdict changes.
  - `holds(C).none(...)` or `holds(C).has(...)` with no comparison is still `WrongArity`; the
    hint says that a comparison on an entity the guarded use case writes comes before the
    `.none` or `.has`, as in `holds(C, Order.status == pending).none(Line)`.
  - `UnbindableCondition` on a use case that writes nothing names the ways to give it a step:
    write what it records, such as `sets(UC, Entity.reminded == true)`, or raise an event and
    guard the use case it triggers.
  - `undefined symbol: X` in a file that imports, where one loaded module the file does not
    import declares `X`, adds a hint that names `M` and the line to add, `import M`. Each
    file gets the hint once per module.
  - The circular import warning names the import that closes the cycle and points at it:
    walking the imports in load order from the first-loaded file of the cycle, the first one
    back to a file still on the walk.
  - `invariant(E).when(C)` where `C` is a condition says that a rule's `.when(...)` takes
    comparisons, not a condition id, instead of saying the rule has no `.when(...)`.
- The language reference and the skills say what the tools do (#89). `@default` on a variation
  column does not pick its start, as state-derivation.md said and the language reference did
  not. The predicate table no longer lists the removed top-level `when`, and the Review Spine
  and the Lifecycle overview list `chooses`. The prose calls `forbidden`, `invariant`,
  `required`, and `exclusive` rules, as `list --kind rule` does, and keeps `constraint` for the
  NFR kind. Skill `rdra-ish-write` puts a condition or property that names a use case in that
  use case's BUC file, since in `shared/rules.rdra` it closes a circular import, and says that
  `fmt` rewrites files only with `--write`, that `csv` writes `out.<kind>.csv` and prints no
  rows, and that a one-instance deadlock may clear in `verify`.
- `csv` and `list` write on lifecycle errors, with one note, and exit 0 instead of 1 (#94).
  They print no reachability result, so by the 2026-10-28 rule only a model error stops
  them. The kinds that change are `csv --kind actor`, `matrix`, `api`, `api-matrix`,
  `screen-constraints`, `permission-callables`, `actor-permission-audit`, and
  `business-inputs`, and every `list` kind: `actor`, `entity`, `requirement`, `adr`,
  `adr-impact`, `goal`, `nfr`, `quality`, `constraint`, `buc`, `flow`, `step`, `usecase`,
  `field`, `system`, `api`, `dto`, `variation`, `screen`, `event`, `timer`, `condition`,
  `rule`, `permission-callables`, `actor-permission-audit`, `business-inputs`,
  `buc-roles`, `transition`, and `surface`. `csv --kind entity` already wrote.

### Fixed

- Whether a lifecycle error stops an output was decided by lists written in three places,
  and the docs disagreed with them (#94): they had the sequence diagram refuse, which it
  never did, and `states` refuse, where it prints its report with the `[error]` rows and
  exits 1. One exhaustive classification of every `--kind` by what it reads now decides
  it, and a test runs every kind of `list`, `csv`, `diagram`, and `export` against the
  table in the CLI reference's [Lifecycle errors](docs/cli-reference.md#lifecycle-errors).
- `export --kind tla` printed no note when `check` finds lifecycle errors, so a TLC run by
  hand passed a model with a deadlock or a state with no witness: the `.cfg` sets
  `CHECK_DEADLOCK FALSE`, and witnesses come only from the BFS (#93). The export now
  prints the note the other data exports print, with the error count, and says that TLC
  alone checks neither, so run `verify`. It still writes the pair and exits 0.

## v1.0.0 - 2026-11-03

From this release on, rdra-ish follows semantic versioning, and docs/compatibility.md lists
what a minor or patch release keeps: a model that loads keeps loading, and `check` and
`verify` give it the same verdict within the same printed bounds.

Upgrading from v0.4.0: run `python3 scripts/migrate-syntax-v3.py <model dir>` to rewrite
`sets(UC, E, col == v)` as `sets(UC, E.col == v)`, `drives(UC, E, cmp, b)` and the
four-argument `sets` as `drives(UC, E.col op rhs, b)`, a rule with no leading entity as one
that names its entities first, and a `.by(role)` that picks a key as `.role(role)`. Each old
form fails to load with the line to write. Verdicts change where the old reading was wrong:
a `@check` no longer passes on null, an `after(UC).assert` on a use case through several
APIs is read once after the run, a `.has`/`.none` with `.along` counts along the path, and
the transaction groups of one use case run in order under the use case's guard.

### Added

- The info `DeleteLeavesChildren` (#85): a use case `deletes` the parent of a key with
  `.on_delete(cascade)`, which the lifecycle does not read, so the children stay present
  after the parent is gone and every rule still sees them. It names the use case, the
  parent, and the child, and says to `deletes` the child too. The language reference and
  state-derivation.md say that `.on_delete` and `.on_update` do not reach `states`,
  `check`, or `verify`, and that a `deletes` removes one row.
- `lint` `field-column-unwritten` warns on a screen field mapped (`maps_field`) to a `@null`
  column that no `sets` and no `chooses` gives a value (#79). In `samples/insurance-claim-ops`,
  `Claim.completed_on` (the field 請求完了日) stayed an axis at `null` in `states` until
  `CompleteClaim` set it, and neither `check` nor `lint` said so. `samples/clinic-ops` had the
  same gap on `Prescription.refill_limit`; `IssueRefillPrescription` now sets it.
- `holds` takes `.along(A, B, C)` (#77): the guard reads the instances of the path entities
  that the keys between neighbours join to the rows the guarded use case binds, as the
  `.along` of a `forbidden` or `invariant` binds a rule, and only the hops link. A `.role(role)`
  after the `.along` picks the key of a hop that two keys join. One meaning in `check`,
  `states`, the TLA+ export and `verify`: the path's keys are resolved by
  `SemanticModel::join_key` with the rules' paths, and the lifecycle builds its links with the
  same code as a rule's. `holds(SettlementSigned, Settlement.status == agreed).along(Claim,
  ClaimCase, Settlement)` reads the settlement of the claim's own case.
- The `UnjoinedGuardRead` warning (#77): a `holds` body applied to a use case compares an
  entity that no key joins, directly or along its path, to a row the use case binds, so any
  row of it anywhere satisfies the guard. It names the condition, the use case, the entity,
  and the fix: the `.along(...)` of the shortest key path, or writing the entity in the use
  case. Of the samples, only clinic-ops drew it, on a real modeling error (below).

- `.role(role)` names the key a join follows wherever two keys join the same two entities
  (#73): after `.has(...)` or `.none(...)` (on an `invariant` or a `holds`), after a `holds`
  body (the link from an entity it compares to the entities the guarded use case binds),
  after a copy `sets(UC, E.col == F.col)`, and after `.along(...)` as before. One resolver,
  `SemanticModel::join_key`, decides every join for `check`, `states`, the TLA+ export and
  `verify`: one key is the join and needs no selector; among several, the one `.role` names (its
  role, or its parent id when it has no `.role`); otherwise `AmbiguousOwnerLink`, an error
  naming the candidate roles and the statement with `.role(<first role>)` added. A `.role` naming
  no key of the join is `UnknownOwnerRole`. In LSP a role is a symbol: definition, references
  and rename cover `relate(..).role(x)` and each `.role(x)`.
- `.has(Related)` and `.none(Related)` ask for some, or no, linked row of `Related` and read
  only the link (#73). `.none(Child)` builds the same cones as `.none(Child.status in (<every
  value>))`, which stays valid; the samples use the direct form.
- A `holds` guard on a use case that creates the child of an `.optional()` key, and compares
  a column of the parent through that key, links the new child to a present parent the guard
  holds for, as a mandatory key does (#73). Before, the child was created unlinked and the
  guard never held. `samples/food-permit-ops` uses it to tie a renewal to the permit it renews
  (`relate(PermitApplication, BusinessPermit, N:1).optional().role(renews)`) and restores the
  guard `失効後の更新はできない` on `ApplyRenewal` and `RenewPermit`; at 2 instances the view of
  `PermitApplication` grows from 127,165 to 2,094,157 states, under the `verify` cap, and
  `verify` decides every check.

- `list --kind screen`, `event`, and `timer` list the declared screens, events, and timers
  as `id,label`, sorted by id, in every `--format` (#70), as `flow`, `step`, and `system`
  do. Before, `--kind` rejected them.

- A set that lists every value of its column (`Child.status in (<every value>)`) is true,
  and its `not in` false, when the lifecycle builds its system (#71). `.none(Child.status in
  (<every value>))` therefore says "no child row" and reads only the link, so a creator
  guarded that way pulls no column of the child into the cones that keep it. The cone of
  `samples/food-permit-ops`'s `Disposition` with such a guard on `RegisterPermit` falls from
  248,032 states to 23,156 at 2 instances, and the sample now registers one permit per
  application (`relate(BusinessPermit, PermitApplication, 1:1)` with the guard
  `NoPermitYet`). The fixtures `none_any_child` and `none_any_child_bypassed` cover it.
  `lifecycle_measure` takes a project path in place of a `samples.txt` line and prints each
  cone's variables under `RDRA_CONE_VARS=1`.

- `verify` warns on stderr when it leaves a finding undecided, a temporal property past
  `--temporal-budget` or a finding a BFS cone left at its state cap: `warning: 2 temporal
  properties the budget left undecided; the OK line holds only for what was decided
  (--deny-undecided fails the run)`. `verify --deny-undecided` makes that an error
  (`verification incomplete: ...`, exit 1). Findings a `--buc` or `--entity` scope leaves
  open do not count.
- `sets(UseCase, Entity.column == Source.column)` copies a value from another row (#69).
  The use case leaves in the column the value the source column holds in the row the step
  binds, read as a `holds` atom on that entity reads it: a row the use case writes in the
  same transaction group (before the step on an update, as the step leaves it on a
  creation), or the target's parent through a `relate` (the parent a child is created
  under, or the one an updated child's foreign key names; the use case waits while an
  `.optional()` key is unlinked). Any other source is `UnboundCopySource`, an error: an
  entity the step does not write that is not the parent, a child of the target, an entity of
  another transaction group, or the parent of a child created unlinked. The two columns must
  hold one set of values (one Enum, one variation, Bool, Int-typed, Date-typed, or nullable
  Strings; a nullable source needs a nullable target), else `SetsCopyMismatch`. A copy and a
  literal `sets` of one column are `ConflictingEffects`, and a copy with `chooses` is
  `ChoosesAndSets`, and a copy into a lifecycle column is `DoubleModeledEnum`. `check`,
  `states`, the TLA+ export, and `verify` read it the same way: a choice of the column's
  value pinned by the guard `col'[p] = source[q]`, which a cone reads only when it holds the
  copied column. The sequence diagram and `list --kind surface` show the source, and the LSP
  renames it. Before, such a `sets` was `SetsNoEffect`.
  `samples/food-permit-ops` registers each permit under its application
  (`relate(BusinessPermit, PermitApplication, N:1)`), copies the application's
  `business_type`, and checks that the two agree.

- An entity may have several lifecycle columns (#68). Each Enum column that `transitions`
  names is its own state model in `check`, `states`, `lint`, the TLA+ export, `verify`, and
  the state diagram (one block per column under `--entity`); guards, constraints, and
  `after(UC).assert` read any of them. Before, `transitions` on a second column reported
  `entity 'E' already has transitions on column ...` and the diagrams merged the states of
  a value two columns share. The warning (`MultipleLifecycleColumns`) is removed. An entity
  with several lifecycle columns names each state by its column,
  `{Entity}_{column}_{value}` (`state__{Entity}_{column}_{value}` in diagrams); an entity
  with one keeps `{Entity}_{value}`. `export --kind typescript` tags such an entity's
  union by `status`, else a `*_status` column, else the first lifecycle column by name.

- `verify` checks each temporal property on a cone of its own, and on the whole model only
  when the cone does not decide it (#67). The cone holds what the property reads and every
  action of the use cases its `.fair` lists, whole (their guards, bound instances, transition
  sources, created slots, and writes), closed under the reads of the actions that write into
  it, so weak fairness on those actions restricted to the cone is weak fairness on them in
  the whole model and every other action stutters for the cone. The whole model's
  `WF_vars(Next)` does not restrict to a cone, so an `eventually` or `leads_to` gets up to
  two cone runs: `Cone_<P>` without `WF_vars(Next)`, whose `ok` is the verdict, and
  `Cone_<P>_WF` with it, whose counterexample is the verdict and whose `ok` decides only
  when the cone holds every written var. Otherwise, or when the cone frees an entity's slots
  and finds a counterexample, the property runs on the whole model as `RdraSpec_<P>`, which
  now prints TLC's progress and stops at `--temporal-budget` seconds (default 300) or
  2,097,152 distinct states, reporting the property as `not decided` under `not checked:`
  instead of running on. The `temporal properties:` line says `each checked on its cone, and
  on the whole model only when the cone does not decide it (budget N s)`, and a scoped run
  says `not checked: a scoped run checks none`. `docs/formal-verification.md` states the
  condition under "Temporal properties on a cone", and
  `a_property_cone_decides_what_the_whole_model_decides` in `engine_equivalence` compares
  the cone verdict with the whole-model verdict on the temporal samples and on fixtures for
  an entity looping outside the cone, a fair use case whose guard reads another entity, a
  guard that toggles forever, a cone that frees slots, and a cone that holds every written
  var. food-permit-ops gets back `HygieneManagerEventuallyAppointed`, checked on a 257-state
  cone (its whole model found 6.9 million states in 300 s without finishing), and patent-ops
  gains `GrantEnds`, checked on a 4,105-state cone (its whole model explored 14 million
  states in 11 minutes without finishing). `lifecycle_measure` lists property cones too.

- `drives(UseCase, Entity.column op rhs, true | false)` drives a comparison proposition true
  or false (#51, condition 4). It is what the four-argument `sets` did: `sets` assigned a value
  with three arguments and drove a comparison with four, two meanings told apart by arity.
  Now `sets` only assigns, and `drives` only drives. A `drives` records the same proposition
  effect, so `states`, `check`, and the TLA+ export are unchanged. A value equality driven
  true (`drives(Pay, Order.status == paid, true)`) still sets the value; driven false it is
  `DrivesFalseOnEquals` (was `SetsFalseOnEquals`). A `drives` with a second argument that is
  not a comparison, or a third that is not `true` or `false`, is `DrivesNoEffect`. A `sets`
  with a comparison is `SetsNoEffect`, whose hint now names `drives`. A set membership in
  either is `EffectMembership` (was `SetsMembership`), naming the predicate.

- A deprecation stage for legacy syntax (#51, condition 2). A deprecated form still loads: the
  parser rewrites it to the current form and the load reports a `DeprecatedSyntax` warning
  naming the rewritten line, the version that deprecated it, and the version that removes it
  (`write <new form> (deprecated since X, removed in Y; ...)`). `lint` lists
  it under the rule `deprecated-syntax`; `check` exits as before unless `--deny-deprecated`
  makes it an error; `fmt` prints the current form, so `fmt --write` is the migration. A form
  is deprecated in a minor release and removed no earlier than the next major one.
  `LEGACY_FORMS` in `crates/rdra-ish-syntax/src/removed.rs` lists every legacy form with its
  status; the forms removed in 0.3.0 and 0.4.0 stay load errors. No form is deprecated in
  this release: the four-argument `sets`, deprecated while this release was in development, is
  removed (see Removed).
  `language-reference.md` "Removed forms" is now "Deprecated and removed forms".

- `.fair(UseCase, ...)` on an `eventually` / `leads_to` property assumes each listed use case is
  weakly fair per instance it acts on (#59). `WF_vars(Next)` alone holds on a run where one
  instance loops forever, so `leads_to(granted, registered or dismissed)` failed while another
  application amended its filing endlessly. The TLA+ export adds `Fair_<P>`, one
  `\A p0 \in E_Ids : WF_vars(UC(p0))` per action of each listed use case (a created slot bound
  inside with `\E`, each action of a split use case), and prints the property as
  `Fair_<P> => (...)`, which `Spec` satisfies exactly when `Spec /\ Fair_<P>` satisfies the
  property; `Spec`, the `.cfg`, and properties without `.fair` are unchanged. Per instance
  rather than per use case, because `WF_vars(\E p : UC(p))` is met by the use case running on
  any instance; weak fairness only; no model-wide switch, which would change every property's
  verdict. `verify` prints `<P> assumes weak fairness per instance on ...`; `check` and `states`
  evaluate no temporal property, with or without `.fair`. `.fair` on `always` is
  `FairOnSafetyProperty`; an empty `.fair`, a non-use-case argument, a duplicate, or a second
  `.fair` is `FairRequiresUseCases`; any other method is `UnknownChainMethod`; a listed use
  case with no effect is `FairOnInertUseCase`. `rule_audit` covers the property forms, and
  `samples/formal-verification/temporal_fair.rdra` checks the same `leads_to` with and without
  `.fair`. patent-ops declares no temporal property: a whole-model run at two instances
  explored 14 million states in 11 minutes without finishing.

- `chooses(UseCase, Entity.column)` lets the actor pick a variation column's value again on an
  update (#54). After the use case the column holds any value of the variation, one run per
  value, as on a creation: `states`, `check`, the TLA+ export (`\E v \in {..} : col' = [col
  EXCEPT ![p] = v]` on the existing row), and `verify` share it, two `chooses` in one use case
  choose independently, and a counterexample step cites the `chooses` line (a
  `sets(.., col == present)` step now cites its `sets` too). A `chooses` counts as a write of
  the entity, as a `sets` does; on the creating use case it is the creation's own choice. It is
  a predicate of its own rather than `sets(.., col == any)`, since a variation may name a value
  `any` and `sets` fixes one value. Only a variation-typed column is chosen: an inline `Enum` or
  `Bool` is `ChoosesNotVariation`, whose hint names `transitions` arms or `sets`; a second
  argument that is not `Entity.column` is `InvalidChoosesColumnRef`; `chooses` and `sets` of one
  column in one use case is `ChoosesAndSets`. The sequence diagram writes the choice as
  `col in (A, B)`. `rule_audit` covers every form, and `engine_equivalence` compares a fixture
  of choices with TLC.
- A guard per chosen value (#65): `chooses(UseCase, Entity.column, value)` lines list the
  values the actor may pick, and `.when(Cond)` on a line offers that value only while the
  condition's `holds` body holds, read as a `transitions(..).when(Cond)` arm guard reads it
  (the state the use case starts from; a created instance after the step). The value-less
  `chooses(UC, E.col)` still offers every value; both forms for one use case and column are
  `ChoosesMixedForms`, a value outside the variation is `InvalidVariationValue` listing the
  values, and `.when` on the value-less form is `ChoosesWhenWithoutValue`. A value listed
  twice is enabled by either line, as a repeated arm is. The guard is built as an arm guard
  is, `\/ (col' = v /\ body)` over the listed values, so `states`, `check`, the TLA+ export,
  and `verify` share it: a use case with no enabled value does not run (`NeverRuns` names the
  value guard), and a guarded value never chosen while its use case runs is the new
  `ValueNeverChosen` warning (`Choice_<UseCase>_<Entity>_<column>_<value>`; under a cap or
  `--buc`, `not checked:`). `.when` takes the condition `transitions` takes
  (`WhenRequiresCondition`, `WhenConditionWithoutBody`); the condition `combines` the chosen
  variation and applies to the use case in `list --kind condition`. The sequence diagram writes
  each guard after its value,
  `amendment in (限定のない補正 [最初の拒絶理由通知である], 削除・減縮・誤記の訂正・釈明に限る補正)`,
  and a counterexample step cites the line of the value it picked. `rule_audit` and `transition_audit` cover every form, and
  `engine_equivalence` compares a fixture of value guards with TLC. A `.when` condition body,
  on an arm or a value, now names the columns it reads, so they become variables: an arm guard
  on a variation column nothing else read never held before. `samples/patent-ops` merges
  `DraftResponse` and `DraftLimitedResponse` into one `DraftResponse` that chooses
  `amendment`, `free` only on a first notice (特許法17条の2), and
  `Forbidden_OfficeAction_3` holds. Its `Exclusive_OfficeAction_0` now shares the cone of
  `Forbidden_OfficeAction_3` (1,034 states at 1 instance), so `verify` runs 11 cones, not 12.
- A guard per `transitions` arm (#62):
  `transitions(UC, Entity.col, from -> to).when(Cond)` takes the arm only while the `holds`
  body of the condition holds on the state the use case starts from. The use case runs when
  some arm is enabled (and its `applies_to` guards hold), and the choice among the enabled
  arms stays free. Unlike `applies_to`, which guards every step of the use case, `.when`
  guards one arm: the use case still takes its other arms while the condition fails.
  `.when` takes one condition, once; anything else is `WhenRequiresCondition`, an undefined
  name is `UndefinedSymbol`, and a condition with no `holds` body (a `combines`-only trace
  link) is `WhenConditionWithoutBody`. `states`, `check`, the TLA+ export, and `verify` share
  the semantics: a column with a guarded arm gets one guard on the pre-state and the
  successor, `\/ (col = a /\ col' = b /\ body)` over its arms, which the explorer applies to
  the forked choice and TLC reads after the assignment. A guarded arm that is never taken
  while its use case runs and its `from` state is reached is the new `ArmNeverTaken`
  warning (`Arm_<UseCase>_<from>_<to>`; under a cap or `--buc` it is listed under
  `not checked:` instead), and a use case whose every arm is blocked is
  `NeverRuns` naming the arm guard. The state diagram writes the arm's guard in `[...]`
  after the use case's own, the sequence diagram heads the arm's `alt` branch (or the
  single write) with it, `list --kind transition` adds it to `guards`, and the condition
  `combines` the arm's state model (`derived ... from when`), so the condition reaches its
  BUC and `list --kind condition` and `list --kind rule` name the use case it guards.
  `rule_audit` and `transition_audit` cover every `.when` form, and `engine_equivalence`
  compares a fixture of arm guards (one on another entity, one that never holds) with TLC.
  `samples/patent-ops` merges `DecideToFile` and `DecideNotToFile` into one `DecideFiling`
  (出願可否の決定) with three arms from `searched`; only `decided_file` is guarded, by
  `RightsAcquired`, and the rule 「会社が特許を受ける権利を取得していない発明は出願を決めない」
  still holds (it breaks when the `.when` is removed). Its largest cone at 1 instance stays at
  1,034 states.
- Set membership in comparisons: `status in (paid, shipped)` holds when the column is one of
  the values (`==` on any), and `status not in (draft, cancelled)` when it is none (`!=` on
  each). It is accepted wherever a comparison is: `forbidden`, `required`, `exclusive`,
  `invariant` with `.when/.then/.has/.none` (one entity or several, `Entity.col in (...)`),
  `holds`, `after(...).assert`, `@check`, `@derived`, and `property`. Each value is read by the
  left-hand column's type as a bare right-hand side of `==` is; the column is Enum,
  variation-typed, Bool, or `@null`, and an Int, Money, or Decimal column takes integer
  literals (`qty in (1, 2)`). A value of another type is `SetValueNotAValue`, which lists the
  column's values, a repeated value is `DuplicateSetValue`, any other column type is
  `SetColumnNotEnumerable`, and `in ()` is a parse error. `sets` leaves one value, so `sets`
  with `in` in either form is `SetsMembership`. `states`, `check`, and TLC read the same
  disjunction, and the TLA+ export writes `\in {"a", "b"}` and `\notin`. `list --kind rule`,
  `list --kind condition`, the sequence diagram's guards, and violations print the set as
  written. `in` is a keyword only before its `(`, so a column may still be named `in`; the
  VS Code grammar highlights `in` / `not in` there. The long `!=` chains of patent-ops
  (`StillPending`, `PriorityBasePending`, `DivisionPossible`, and the rule
  「審査請求のない出願は審査されない」) are rewritten with `in` / `not in`, and the guard of
  `DeemPriorityBaseWithdrawn` now names the states in which the earlier application is no
  longer pending (#53).

- `samples/patent-ops`, a second domain written without changing the language (#51): the
  patent application work of a Japanese company's IP department with an outside patent firm
  and the 特許庁 as an external system, from the invention disclosure through filing, the
  formality check, the examination request, office actions, registration, and annuities, to
  the inventor's reward. 9 BUCs, 65 use cases, 14 timers for the statutory periods, 11 labelled
  rules, and a `//` citation of the primary source for each rule, period, and fee. It is in
  `samples.txt` (`check: ok`, `verify: tlc=ok`) and its diagrams, tables, `design-doc.md`, and
  `prd.md` are in `scripts/sample-artifacts.tsv`. `scripts/gen-clinic-ops-docs.py` takes the
  sample as a second argument (`clinic-ops` by default; its output is unchanged).
- `samples/food-permit-ops`, the second soak of #51 condition 3, written without changing the
  grammar, the parser, the core, or the emitters: the food business permit work of a Japanese
  保健所, from the consultation and the classification of the business (permit, notification, or
  neither) through the application on paper or through the 食品衛生申請等システム, the facility
  inspection, the permit or its refusal, the term and its renewal, the change, succession, and
  closure notices, and the business notification, to the monitoring plan, site visits, and the
  adverse dispositions with their hearing or explanation and the publication of violations.
  8 BUCs, 52 use cases, 11 entities, 10 state models, 6 timers, 12 labelled rules, and 236
  `//` citations of primary sources. It is in `samples.txt` (`check: ok`, `verify: tlc=ok`), its
  artifacts, `design-doc.md`, and `prd.md` are in `scripts/sample-artifacts.tsv`, and its README
  lists the soak findings. It states no temporal property: the one it was written with reads a
  421-state entity but runs on the whole model, which TLC did not finish.
- `samples/insurance-claim-ops`, the third soak of #51 condition 3, written without changing
  the grammar, the parser, the core, or the emitters: the motor claim work of a Japanese
  non-life insurer's 損害サービス部門, from the accident report and the initial response through
  the damage survey and the liability decision, the repair approval, the settlement the insurer
  negotiates for the insured, and the 自賠責 survey by the 損保料率機構, to the claim and its payment
  period, the decision with the senior approval of a suspected claim and the explained denial,
  the payment with late interest, the subrogation, and the complaint and the そんぽADRセンター
  procedures. 9 BUCs, 54 use cases, 9 entities, 11 state models, 3 timers, 17 labelled rules,
  2 after-asserts, 2 temporal properties with `.fair` checked on their cones, and about 270 `//`
  citations of primary sources. It is in `samples.txt` (`check: ok`, `verify: tlc=ok`; the
  largest cone is 60,193 states at 2 instances), its artifacts, `design-doc.md`, and `prd.md`
  are in `scripts/sample-artifacts.tsv`, and its README lists the soak findings.
- `check --max-states <n>` and `states --max-states <n>` set the joint-state cap of each
  target cone, which the `bounds:` line prints (#60). `check` also takes `--max-patterns`,
  as `states` does. A cone past the cap is still the `StateCapReached` error, and its
  message now names what the cone's reached states vary in: each variable with the values
  it reached out of its domain (`Int 0..5` for an Int column, `clock` for `now`), and the
  use cases that first reached the most states. A column of another entity in that list
  is one a guard pulled into the cone.

### Changed

- `.role(role)` picks the key of a join, as `relate(..).role(role)` declares it (#87): after a
  `holds` body, `.has(...)`, `.none(...)`, `.along(...)`, and a copy
  `sets(UC, E.col == F.col)`. `.by` had two meanings: `belongs(...).by(Medium)` names a medium,
  and `.by` after those calls picked a key. `belongs(...).by(Medium)` keeps `.by`. A `.by(...)`
  that picks a key, `.along(A, B).by(role)` of 0.4.0 included, fails to load with the line to
  write: ``write `holds(RenewsValidPermit, BusinessPermit.status == valid).role(renews)` ``.
  `ByWithoutAlong` is `RoleWithoutJoin`; `AmbiguousOwnerLink` and `UnknownOwnerRole` print
  `.role(...)`, and `list --kind rule`, the condition diagram, and the sequence diagram print
  a guard's or rule's selector as `.role(...)`. In LSP, definition, references, and rename of a role cover each
  `.role(x)` that picks it. `scripts/migrate-syntax-v3.py` rewrites `.by` after `holds`,
  `sets`, `forbidden`, and `invariant` and leaves `belongs` alone; it rewrote the 3 lines of
  `samples/food-permit-ops` that use it, and the generated diagrams and documents of that
  sample print `.role(...)`.

- `@check` reads a comparison as every other rule does: two-valued, where null satisfies
  no comparison but `!=` (#84). It had SQL semantics, under which a comparison over a null
  operand was unknown and passed, so `qty: Int @null @check(qty >= 1)` held while `qty` was
  null and `invariant(Item).when(status == done).then(qty >= 1)` on the same row failed. A
  `@check` that admits null now says so: `@check(qty == null or qty >= 1)`. A `@null`
  column with no `@default` under a `@check` that does not admit null fails at creation. A
  logical `@derived` column keeps SQL semantics, since it is a value, not a rule. The
  language reference's comparison section has the null semantics of every rule form. No
  sample has a `@check` on a `@null` column.
- `Caps::VERIFY`, the `verify` BFS cap per cone, rises from 2,097,152 (2^21) to 8,388,608
  (2^23), and the `bounds:` line says `8388608 states per BFS cone`. Since the guard of a use
  case holds for every transaction group (#80), the views of `Prescription` (4,266,635 states
  at 2 instances) and `Charge` (6,629,659) in clinic-ops passed the old cap, so `verify`
  left six of its stuck-state findings under `not checked:`; `verify --deny-undecided` now
  exits 0 on every sample, patent-ops's four `OfficeAction` checks included. The cost is
  time and memory on the largest cones: `verify samples/clinic-ops` takes about 2.5 minutes
  and 3.5 GB (it took 2 minutes and 2 GB with those findings undecided). The whole-model
  temporal run keeps its own stop at 2,097,152 distinct states (`WHOLE_MODEL_STATE_CAP` in
  `verify.rs`), and `--temporal-budget` still bounds its time. CI's `formal-verify` job
  gets longer timeouts for the extra minutes.

- The transaction groups of one use case run in order, as one run on one run's rows (#80).
  A use case whose writes span k groups (two APIs, for example) is k actions, `<UC>_1` to
  `<UC>_k`, and one run of the use case is `<UC>_1`, then `<UC>_2`, up to `<UC>_k`, each on
  the rows the earlier steps bound: the settlement is created under the case the first step
  moved, once. Before, the k actions had no order, so `OpenSettlement_2` created a settlement
  without `OpenSettlement_1` and again on a case that already had one
  (`Unique_Settlement_ClaimCase` and `Deadlock_ClaimCase_status_negotiating` at 2 instances).
  Every entity a step before the last writes gets a run mark, `<E>._run_<UC>` (TLA+
  `<E>_run_<UC>`), valued `none` or the last step of the pending run; a later step binds each
  such row as an `Earlier` parameter matched by its mark, links it to the rows it writes
  through their keys, and reads it in its `holds` atoms, copies and `after` asserts. Any other
  use case runs between two steps of a run, another run of the same use case on other rows
  included; a step whose guard fails when its turn comes waits, since the earlier transactions
  are committed, and the stuck row shows as a `Deadlock` or a use case that never runs with the
  run guard among what blocks it. The mark is not a `states` axis and survives a delete.
  The groups follow the use case's `invokes` lines, then the FK groups, then the isolated
  writes; before, API groups were sorted by API id. A `holds` body applied to the use case is
  the precondition of the run and guards the first step only, and a body applied to an API
  guards that API's step (#78 put every body on every group because the groups had no order);
  a body on an entity a later step creates reads an existing row at the first step, so apply
  it to that step's API to constrain the creation. A copy from an entity an earlier step wrote
  reads the run's row (`UnboundCopySource` now names a later group). The marks are ordinary
  variables, so cones stay exact. `cross_order_payment_split` invokes the capture first, so
  `Cancel` still runs between `Pay_1` and `Pay_2`; `split_run_order` is the repro, and passes.
  `samples/insurance-claim-ops` moves `OpenSettlement` to the case API and the settlement
  API, as the business reads it, and `verify --deny-undecided` passes at 2 instances. In
  `samples/clinic-ops`, `CheckInPatient` checks the appointment in through one API and
  creates the eligibility check through another, so every cone that reads
  `Appointment.status` carries its two run marks and has 2.3 to 2.6 times the states at 2
  instances; `CarePlan` and `PatientMessage` join the cones `engine_equivalence` compares
  with TLC at 1 instance only. An `after` assert on a split use case read a dropped
  parameter's index in a cone (TLC: `Unknown operator: p1`); the cone renumbers it.
- The state diagram labels an edge of a use case that moves two lifecycle columns of one
  entity with the other column, `請求の取下げ (Claim.status と同時)` (#79). Each column has its
  own block, so `out/state/Claim.mmd` drew `WithdrawClaim` as two unrelated edges. The
  `%% transition` line, the node ids, and the header are unchanged.
- The hint for a temporal property whose whole-model run stopped names the cause (#79). At the
  state cap it says `--temporal-budget` does not lift the cap; at the time budget it offers the
  budget. Both suggest `.fair(UseCase, ...)` naming the use cases the property relies on, so
  the cone decides it. Before, a run that stopped at the cap 143 s into a 300 s budget said
  `raise --temporal-budget or shrink the model`.
- The language reference and the lifecycle skill document two things the
  `samples/insurance-claim-ops` soak found (#79). A use case that moves two lifecycle columns
  of one entity runs only where both columns have an arm (Several lifecycle columns on one
  entity). A deadline that depends on a reason is one timer per period, each triggering its
  own use case guarded by a `condition` on the reason (Timers); the snippet is checked.
- A use case's guard holds for every transaction group of the use case (#78). A use case
  whose writes span k groups (two APIs, for example) is k actions, `<UC>_1` to `<UC>_k`, and
  each now carries every `applies_to` body of the use case, read on the state before that
  step. Before, only the first group that wrote an entity the body read carried it, and the
  other groups ran unguarded: an `OpenSettlement` that moves the case through the case API and
  creates the settlement through a settlement API created a settlement under a vehicle case.
  A group's step reads the guard on the rows it binds, a parent it creates a child under
  included, and on an existing instance otherwise. A `.when` on a `transitions` arm or a
  `chooses` value still guards only the group that writes its column. `check`, `states`, the
  TLA+ export and `verify` read the same guards. The groups still run in any order, so a
  guard does not make one group wait for another.

- A `.role(role)` belongs to the `.along(...)`, `.has(...)` or `.none(...)` before it (#73). On
  a `forbidden` or `invariant`, a `.role` written before `.along(...)`, which `.along` used to
  take, is now `ByWithoutAlong`; move it after the `.along`.

- The incremental modeling stages put screens before data (#72). The interaction boundary
  stage is split in two: Screens (`screen`, `displays`, `navigates`, `field`) comes right
  after the BUC skeleton, and API and access boundary (`api`, `invokes`, `dto`, `system`,
  `permission`, `medium`, `has_permission`, `requires_*`) comes after data touchpoints,
  which now also adds `shows` and `maps_field`. The RDRA screen sits with the use case on
  the system boundary, nearest the actor, so what the actor sees is settled before the data
  it touches. `displays` stays with the screens, not with the data: it is what ties a use
  case to its screen. Stage numbers, slugs, and anchors move:

  | Before | After |
  |---|---|
  | 2 Data touchpoints (`data-touchpoints`) | 3 Data touchpoints (`data-touchpoints`) |
  | 3 Interaction boundary (`interaction-boundary`) | 2 Screens (`screens`) and 4 API and access boundary (`api-access-boundary`) |
  | 4 Entity structure | 5 Entity structure |
  | 5 Lifecycle | 6 Lifecycle |
  | 6A / 6B / 6C rules | 7A / 7B / 7C rules |

  The Screens gate asks that every use case `displays` a screen or be started by an event
  or timer; an `invokes` no longer stands in for a screen, so a BUC whose actor-performed
  use case has only an API now stops at stage 1 and is asked for the screen. The API and
  access boundary gate asks that every API a use case invokes belong to a `system`, and
  keeps the permission and medium review note; a BUC with no API passes it as it stands.
  Data touchpoints adds a review note for a displayed screen with no `shows`. In
  `rdra-ish next --format json`, the `slug` values stay the stable ids; `interaction-boundary`
  is gone, `screens` and `api-access-boundary` are new, every `stage` number from 2 on
  shifts, and a gap or note `kind` can now be `screen` or `api`. The `rdra-ish-write` step
  files are renumbered to match (`02-screens.md` to `07-rules.md`), and the
  `incremental-order` sample gains `step-2-screens` and renumbers the later steps.
- `diagram` without `-o` prints the Mermaid text to stdout instead of writing `./out.mmd`
  (#70). `-o <path>` still writes `<path>.mmd` and prints `wrote <path>.mmd`. A script that
  relied on the default `out.mmd` passes `-o out`.
- A quoted value of an Enum or a variation is `QuotedValue`, after #48's rule that a token
  is bare and a quoted string is free text: `chooses(Pay, Order.kind, "a")` recorded `a`, and
  `@default("open")` on an Enum or variation column loaded as `@default(open)`. The hint names
  the bare rewrite (`write chooses(Pay, Order.kind, a)`). Every other place a value is
  written (`transitions` endpoints, comparisons, `in` lists, `sets`, `Enum(...)`, `variation`
  values) already took no quoted value; `rule_audit` now covers the quoted forms. A quoted
  `@default` of an Int or String column is unchanged.
- A deadlock at the bound and a `NeverRuns` warning name the API when a use case creates the
  entity it needs a free slot for only through an API it invokes (#55): `deadlock at the
  bound: ... ResubmitDisclosure needs a free InventionDisclosure slot within the instance
  bound; ResubmitDisclosure creates InventionDisclosure via api 'DisclosureApi'`, and
  `... no free slot for an instance it creates; it creates InventionDisclosure via api
  'DisclosureApi'`; the `needs:` row ends in `(created via api 'DisclosureApi')`. A direct
  `creates` prints as before. `Blocked::NoInstance`, `Apart`, and `Crowded` now hold a
  `Need { entity, role, via_api }`, and a lifecycle `Param` carries the API it is created
  through.

- A use case a timer or an event starts, with no `performs(Actor, UseCase)`, is the system's
  work for the permission check too (#58): its own and its APIs' `requires_permission` no
  longer report `UseCasePermissionNoActor` or `ApiPermissionNoActor`, as for a use case
  exposed with `.caller(system)`. `actors_for_usecase` already left such a use case out of its
  BUC's actors. A started use case that an actor performs is checked as before, and the two
  hints now say to start a system-run use case with `triggers` instead of removing the
  requirement. patent-ops' timer-started use cases that wrote rows directly to avoid the
  warning go through the API the actors' use cases use: `DeemWithdrawnNoRequest` through
  `ApplicationDocketApi`, `FinalizeRejection` through `DecisionApi`, and
  `RollOverAnnuityYear`, `EnterGracePeriod`, `LapseUnpaidPatent`, and `ExpirePatentTerm`
  through `AnnuityApi`; their sequence, use case, and robustness diagrams show the API, and
  their `states` and `verify` results are unchanged.
- `performs(Actor, Buc)` keeps meaning the actor performs every use case of the BUC (#58).
  Taking part in a BUC is already written `performs(Actor, UseCase)` or
  `performs(Actor, Step)`, which `list --kind buc-roles` and the context diagram read, so no
  `participates` predicate is added. When a permission is missing only because of a
  `performs(Actor, Buc)`, `ActorPermissionMissing`'s hint now names the BUC and those forms:
  "`performs(Clerk, BucFees)` makes Clerk perform every use case of BucFees: to say Clerk
  only takes part in BucFees, write `performs(Clerk, UseCase)` for the use cases it runs or
  `performs(Clerk, Step)` for its steps instead".

- An `import` resolves by the `module` a loaded file declares, whatever the file is called
  (#56). `buc/buc_registration.rdra` with `module buc.registration` now answers
  `import buc.registration.{FeePaymentScreen}`; it was `IO error reading
  'buc/registration.rdra': module file not found in include paths`. A file not loaded yet is
  still found at `<a>/<b>.rdra` under the include paths, and the import graph (and its
  `CircularImport` check) follows module-resolved imports too. An import no loaded file
  declares is now one error, `UnknownImportModule`, instead of that IO error plus
  `UnknownImportModule`; its hint lists the loaded files that declare a similar module
  (`similar modules: buc.registration (buc/buc_registration.rdra)`). The CLI and the LSP share
  the resolver. patent-ops links three screens across BUCs with `navigates`
  (`DecisionScreen` to `FeePaymentScreen`, `ApplicationDocketScreen` to
  `ExaminationRequestScreen`, `FeePaymentScreen` to `RewardScreen`), which clears its three
  `screen-no-transition` infos.

- `lint` `condition-no-rdra-anchor` no longer flags a `holds` body that guards a use case
  (#57): one that `applies_to` a use case or an API, or that a `transitions` arm or a `chooses`
  value names in `.when`. A guard can be written only as a condition, so a guard that reads
  only `Bool` or nullable columns had to compare the state its use case already moves from to
  silence the warning. A body that guards nothing (none, or only `applies_to` a system) and
  names neither a variation column nor a lifecycle column is still flagged; the message says
  so and the hint names `applies_to`. patent-ops drops six such comparisons
  (`FirstFeesPaid`, `FirstFeesUnpaid`, `NotExtendedWithinTerm`, `YearUnpaid`, `KeptRight`,
  `InventorChecked`), each the only source state of the one use case its condition applies
  to; its `check`, `states`, and `verify` results are unchanged, and its condition diagrams
  lose the link those comparisons drew to the state model.

- The default joint-state cap of a cone in `check`, `states`, and the generators is 65,536,
  up from 4,096 (#60). It no longer follows `--max-patterns` (it was 16 states per allowed
  pattern). A capped cone of 65,536 states costs about 0.1 s and 24 MB on a release build
  and about 1.4 s on a debug build; no sample's cone comes near it, so their results and
  run times are unchanged. `derive_states`, `derive_states_built`, `BoundsLine::states`,
  `collect_entity_state_variants`, and the state-pattern and TypeScript emitters take a
  `Caps` (`Caps::STATES` by default) where they took a pattern count.
- Several `transitions` of one use case from one state on one column are a choice: one run
  of the use case takes exactly one arm, the actor's decision (#52). Every arm carries the
  use case's other effects (`sets`, creations, deletions, other transitions); two choice
  columns in one use case choose independently, one run per pair of arms; a condition
  applied to the use case guards every arm; `after(UC).assert` must hold after every arm.
  `states`, `check`, the TLA+ export (`\E v \in (CASE col = a -> {b, c} ...)`), and `verify`
  share this semantics, and `engine_equivalence` compares a fixture with choices against TLC.
  A model with such arms now reaches the states the later arms enter, and may report new
  findings there; no sample had them, so every sample's `states` and `verify` counts are
  unchanged. A `sets` stays deterministic: two values for one column in one use case are
  still the `ConflictingEffects` error, whose message now says to keep one value or split
  the use case.
- The sequence diagram names each transitioned column's source states once
  (`alt Patent.status in (存続中, 追納期間中)` where it printed `Patent.status == 存続中 and
  Patent.status == 追納期間中`) and draws a choice as an `alt` with one branch per arm after
  the write.
- `samples/patent-ops` folds `DecideToKeepSecret` and `DecideNotToFile` into one
  `DecideNotToFile` (出願しない決定) whose two arms from `searched` are the committee's choice,
  and, once `.when` guards one arm (#62), folds `DecideToFile` in too as `DecideFiling`.
- `samples/patent-ops` restores two guards it dropped to fit the old 4,096-state cap of `check`
  (#60): an office action arrives only for an application under examination
  (`UnderExamination`, citing 特許法48条の2), and the docket of an answered office action closes
  only after the examination is over (`ExaminationOver`). Its largest cone at 1 instance grows
  from 131 to 1,034 states. At the 2 instances of `verify` the `OfficeAction` cone reaches
  4,818,909 states: TLC checks its invariants (`verify` takes about 75 s, up from 4 s), but the
  BFS cap of 2,097,152 leaves its four stuck-state checks under `not checked:`, and
  `engine_equivalence` compares three of its cones at 1 instance only (`VERIFY_FALLBACK`). The
  third guard, that the filing checks the drafts were approved, stays out: it needs a required
  link from the application to its drafting order, which takes three cones past 10,000,000
  states at 2 instances. The README names both as known verification gaps (#51, condition 5).

### Removed

- `sets` and `drives` name their column as `Entity.column`, as every other predicate does
  (#82, #88): `sets(UseCase, Entity.column == value)`, the copy `sets(UseCase, Entity.column
  == Source.column)`, and `drives(UseCase, Entity.column op rhs, true | false)`. Before,
  `sets(Pay, Order.paid_at == present)` loaded, passed `check`, `lint`, and `fmt`, and set
  nothing; now it is the form, and a `sets` or `drives` whose column names no entity
  (`sets(Pay, paid_at == present)`) is `SetsNoEffect` or `DrivesNoEffect`. The forms that name
  the entity apart from the column fail to load with the line to write: `sets(UC, E, col ==
  v)` gives ``write `sets(UC, E.col == v)` ``, `drives(UC, E, cmp, b)` gives ``write
  `drives(UC, E.col op rhs, b)` ``, and the four-argument `sets(UC, E, cmp, b)`, deprecated
  during this release's development, gives the same `drives`; a `.by(...)` after a copy
  becomes `.role(...)` (see Changed). There is no deprecation period before 1.0 (docs/compatibility.md). Migrate with
  `python3 scripts/migrate-syntax-v3.py <workspace>`, which rewrites the three forms in
  `.rdra` files and in any file named on the command line, spans lines, and is safe to run
  twice. It rewrote 154 lines of the samples (the skill samples share their files), 5 of
  `tests/fixtures`, and the docs, skills, and tests; every sample derives the same states,
  findings, rule names, and TLA+ export as before. `fmt --write` cannot migrate them, since
  `fmt` refuses a file that fails to load.
- A rule names the entities it ranges over first (#86). `forbidden`, `required` and
  `exclusive` whose first argument is a condition, and `invariant()` with no entity, fail to
  load. Leaving the entity out renamed the rule: `forbidden(Order.status == paid)` was
  `CrossForbidden_Order_0` and `forbidden(Order, status == paid)` `Forbidden_Order_0`, and the
  invariant names are part of the compatibility promise. `required(Order.total >= 0)` and
  `exclusive(...)` without their entity loaded and recorded nothing. The error gives the line
  with the entities the conditions name in front, those of each `.when(...)` before those of
  each `.then(...)`, the order in which the scope was inferred, so a rule over several
  entities keeps its name: ``write `forbidden(Order, Ticket, Order.status == paid,
  Ticket.status == pending)` ``. A rule over one entity becomes that entity's rule
  (`Forbidden_<E>_<n>`, `Inv_<E>_<n>`). Every multi-entity rule already had this form, so
  nothing is lost. `scripts/migrate-syntax-v3.py` rewrites them; no sample used them.
  `QuantifierScopeUnknown` is gone with `invariant()`, the only rule that could have no
  entity.

### Fixed

- A `.has`/`.none` on an `invariant` with `.along` counts along the path (#90). The analysis
  read the `.along` only with `.then`, so `invariant(Member).when(status ==
  withdrawn).none(Loan.status == open).along(Member, Card, Loan)` kept no path and the
  lifecycle joined the loans to the member by one key, which does not exist, so it counted
  every loan in the system. The path is now kept on the rule, its hops' keys resolved as a
  `forbidden`'s are, and the lifecycle binds the counted entity and the entities between it
  and the anchor inside the quantifier with the hops' links, the same code a `holds` path
  uses (#81): `.none` holds when no chain from the anchor's row reaches a matching row,
  `.has` when some chain does, and nothing on the path has to exist. A path that does not
  run from the anchor to the counted entity, each entity once, is `QuantifierAlongShape`,
  with the shortest key path as the rewrite; a hop no key joins is `UnbindableScope`.
  `list --kind rule` prints the path. BFS and TLC read the same predicate; the engine
  equivalence suite has a three-entity case where the one-hop reading and the path give
  different verdicts. No sample writes this form, so their verdicts and state counts are
  unchanged.
- `after(UC).assert` on a use case whose writes span several transaction groups is read
  once per run, after the last step, on the run's rows (#83). It was read after every step,
  so `after(Pay).assert(Order.status == paid, Payment.status == captured)` on a `Pay` that
  captures the payment through one API and marks the order through another failed after
  the first step, where the order is still pending, and with the APIs the other way round
  `verify` read a refunded payment of another order. An entity an earlier step wrote is the
  last step's `Earlier` row. An atom on an entity no step of the run binds is read on every
  present row, as before, and now draws the `UnboundAfterRead` warning, the `after` twin
  of `UnjoinedGuardRead`. The four `after`s of the samples are on single-transaction use
  cases and keep their verdicts.
- A `.has`/`.none` on a `holds` with `.along` counts along the path (#81). The path entities
  were each a witness that had to exist, so `holds(NoOpenLoan, Member.status ==
  active).none(Loan.status == open).along(Member, Loan)` read "some loan of the member exists
  and none is open", and `verify` reported a member with no loan stuck at `active` as a
  `Deadlock`. The quantified entity, and the path entities between it and the nearest
  earlier one the use case binds or the body compares, are now bound inside the quantifier
  with the hops' links: `.none` holds when no chain reaches a matching row, `.has` when some
  chain does. An entity the body compares stays a witness. A path that names the counted
  entity before any anchor, goes on past it, or joins a compared entity through it is
  `UnbindableCondition` with the rewrite. BFS and TLC read the same predicate; the engine
  equivalence suite has the case.
- `states --entity`, `check --entity` and `verify --entity` print the use cases no selected
  cone keeps as one `not checked:` line that counts them and names three, not one line each
  (#79). `states --entity Claim` on `samples/insurance-claim-ops` printed 39 lines before its
  table.
- A `variation` value, an `Enum` variant, and a column in an expression may be any kind
  keyword (#79). `variation V "V" { a "A"  field "B" }` failed with ``a `variation` needs a
  body listing at least one value`` at the `variation` line, and `Enum(a, field)` with
  ``unexpected `field`; expected `)` ``; neither named the reserved word. They take the same
  words a path segment does, as a column may already be named `goal`.
- A use case that writes a parent no longer puts it on every key of a child it writes (#76).
  With two keys from the child to the parent (`ship_to` and `bill_to` from `Order` to
  `Address`), a created child started with both keys on the written row and an updated child
  had to have both on it, so a use case that checks the billing address could only ship an
  order billed and shipped to one address, and `verify` missed every violation that needs the
  two apart. The written row now takes the one key from the child to the parent, or, among
  several, the keys a `.role` of the use case names (of a `holds` guard on it, after the body or
  an `.along` hop, or of a copy in it), so `.role` names the written row as it names any other.
  Every other key is bound as if the use case did not write the parent: a created child takes
  a parent row of its own on it, and an updated child keeps its row. Several keys and no `.role`
  of the use case naming any of them is `AmbiguousOwnerLink`, as for any other join (#73): the
  error names the use case's `holds` body that compares the parent, or its copy from the
  parent, with `.role(<first role>)` added, or, with neither, says a `holds` guard applied to the
  use case or a copy in it must name the key. `MinCardNeedsCreate` counts a child only when the
  step links it to the new parent. No sample has two keys from one child to one parent; no
  sample's output changes.

- `samples/clinic-ops`: `BookedPatient` on `BatchVerifyEligibility` (一括照会 of the patients
  booked ahead) read any scheduled appointment, so one booked patient let the batch check
  every patient's eligibility. It now reads the appointment of the policy's patient,
  `.along(InsurancePolicy, PatientAccount, Appointment)` (#77). The `EligibilityCheck` cone
  grows from 223,901 to 895,604 states at 2 instances; it was already compared at 1 instance
  only, and no other cone changes.
- `samples/insurance-claim-ops` still leaves out the guard and the rule that a liability claim
  is completed only when its case's settlement is agreed (#77). With `.along` they say it, but
  they join the claim's cone to the case's: at 2 instances the views of `Claim`, `Payment` and
  `Subrogation` pass 3,000,000 states and the TLC runs on them had not finished after 20
  minutes (#74). The README's soak findings and known gaps give the numbers.

- A condition or quantifier between two entities that two keys join no longer follows the
  first key silently (#73); it is `AmbiguousOwnerLink` until `.role(role)` names one. A copy's
  source follows the same rule.
- An action never relinks a parent parameter, a row it only reads (#73). With a second key
  from the parent's entity back to the created child's, `RegisterPermit` in a model with
  `renews` linked the application it read as renewing the permit it created.
- Two keys from one child to one parent no longer point at the same row when a use case
  creates the child without writing the parent (#75). The keys (`ship_to` and `bill_to` from
  `Order` to `Address`) shared one parent parameter, so the child always started with both on
  one row, and `check` and `verify` missed every violation that needs two rows. Each key now
  has its own parent parameter, an `.optional()` key included when a guard links it, in the
  lifecycle builder that the explorer, the TLA+ export and `verify` read. No sample has two
  such keys, and no sample's cone changes size.
- A `holds` comparison or a copy source on a parent the use case binds follows `.role` (#75).
  Before, it read the bound parameter whatever `.role` named. It now reads the parent parameter
  of the key `.role` names, or an existing row through that key when the use case binds none
  for it; with two parent parameters of the entity and no `.role` naming one it is
  `AmbiguousOwnerLink`. An `after(UC).assert` reads an entity the step binds through two
  parent parameters on every row.

- `verify` decides a model whose condition on a creating use case reads a column the
  creation does not assign (#67 review). The TLA+ printed the guard on the successor
  (`E_status'[p0] = "a"`) before `UNCHANGED E_status`, so TLC could not evaluate it and
  every run holding the column, the whole model and its cones, ended `tool_error`. Every
  assignment and the `UNCHANGED` now come before a guard that reads the successor.
- A whole-model property run that the time budget or the state cap stops after TLC printed
  its verdict reports that verdict, not `not decided`.
- TLC reporting `Invariant TypeOK is violated` is a tool error, not a counterexample:
  `TypeOK` checks the generated TLA+, not a rule of the model.
- The `Runs_<UseCase>` warning of a use case that creates a child under an `.optional()`
  `relate` and guards on the parent it does not write says why (#70): `note: it creates App
  without writing Permit, so the App is unlinked and no Permit is its parent for a guard to
  read; write Permit in the use case (`updates`), or drop `.optional()` from the `relate``.
  Before, it said only that its guards hold in no reachable state. `StateDiag::NeverRuns`
  gains an `unlinked` field.
- `diagram --kind state --entity <Entity>` names only that entity's columns in the
  `omitted:` and `set-only:` header lines (#70). It also listed the Enum columns of every
  other entity in scope, such as `%% set-only: Disposition.publication` under
  `--entity BusinessPermit`.
- `list --kind rule` prints the values of `!=`, `in (...)`, and `not in (...)` in a
  `forbidden`, `invariant`, `required`, or `exclusive` by their labels, as it did for `==`
  and as `list --kind condition` does (#70). `Doc.status in (paid, shipped)` reads
  `Doc.status in (支払済, 発送済)` when the Enum carries those labels.
- `states` `VIA` no longer lists a use case that only touches the entity without changing it
  on every row (#70). A use case that reaches the entity through an API that `updates` it,
  with no `transitions`, `sets`, or `chooses` on its columns, led into no row, yet each row
  after the entity's first carried it. `VIA` lists the use cases that create or move
  an instance into a row, those that lead into a row that reaches it, and those that delete
  an instance in it. `samples/personal-info` `CreditCard` loses `SetPrimaryCard`, for
  example, and the JSON `via` and the CSV `via` column follow.
- A multi-entity `==` or `!=` between two Int-typed or two Date-typed columns
  (`Permit.fee != Application.fee`) left both columns without an Int variable, so the rule
  was `UnsupportedComparison`. They are Int variables now, as in an order comparison.

- A use case with several `transitions` from one state explored only the first arm and
  dropped the others with no diagnostic; their targets were reported as
  `UnreachableEnumVariant`, and a trace step cited the first arm whatever arm it took (#52).
  An audit test checks that every declared arm is an edge of the derived system, or that a
  `NeverRuns`, `UnreachableEnumVariant` of its source, or a `Deadlock` naming it says why.
- A `.has(...)` or `.none(...)` read the wrong instance when its related entity was already
  bound (#63). On a `holds` guard applied to a use case that creates the related entity, it
  read the instance being created instead of the existing rows: `states` and `check` let the
  use case run whatever the existing rows were, and the TLA+ export read the new instance
  primed (`Parcel_state'[p1]`) before the action defined it, so TLC stopped with
  `Parcel_state is undefined` at two instances. On a use case that updates the related entity
  it read that one row, and on an `invariant` whose related entity is the anchor's own it read
  the anchor row. The quantifier now always reads its own instance, over the rows present
  before the step. A model may report findings it did not before (a rule on the anchor's own
  entity), or lose findings that came from the guard not holding.
- `verify` missed a rule that fails only in states (or steps) where another rule of the same
  cone also fails (#64). TLC with `-continue` reports one violated check per state or step,
  the first in the cfg, so the later rule never printed, while `check` and `states` (BFS)
  reported both. A cone run with a violation is now rerun without the checks it has
  reported until a rerun reports no new one, and the engine-equivalence test does the same.
  `verify` may now report findings it did not before.
- The `rdra`, `usecase`, and `condition` diagrams lost the condition-to-use-case edge of a
  `.when(Cond)` guard on a `transitions` arm or a `chooses` value (#62, #65 made it a derived
  relation, which the diagrams skipped). It is drawn again as a dashed `-.->|when|` edge,
  followed by `%% derived <condition> -> <usecase> via transitions <Entity>.<column>
  <from>-><to>` or `via chooses <Entity>.<column> <value>`. A condition to a use case is now
  two relations in those diagrams (`EDGE_RELATIONS`), so `applies_to` to a use case is
  labelled there too, `-.->|applies_to|`; to an API or a system it stays unlabelled.
- Small display faults (#61). A violated rule printed each comparison with `=true` after it,
  `then status != oa=true AND status != granted=true`; it now prints it as written, `then
  status != oa AND status != granted`, and the same for `<`, `in (...)`, and `not in (...)`
  (#53), in a single-entity and a multi-entity rule. The robustness diagram labelled each
  timer-to-control edge with the timer's own label, which the timer node already shows; a
  timer to a control is one relation (`triggers`), so per #43 the edge is unlabelled,
  `timer__X -.-> usecase__Y`. The state diagram listed an Enum column that a `sets` writes,
  such as patent-ops' `OfficeAction.kind` and `Patent.last_payment`, as `omitted: ... (Enum
  without transitions)`, though `check` and `states` read it as a state axis. It is named on
  its own header line, `%% set-only: <Entity>.<column> ...`, and `omitted:` keeps the Enum
  columns nothing moves. It is still no state model: without `transitions` it has no states
  to draw, as `information` and `condition` already treat it.
- The LSP treats a reference in a chain-method argument like one in a predicate argument
  (#66). With the cursor on `Cond` in `.when(Cond)` (#62, #65), on a use case in
  `.via(UseCase)` or `.fair(UseCase, ...)` (#59), on an entity in `.via(Junction)` or
  `.along(E, ...)`, on a medium in `.by(medium)`, or on the entity of an `Entity.column` in
  `.when`, `.then`, `.has`, `.none`, or `.assert`, rename, references, go-to-definition,
  hover, and linked editing found no symbol. A property was not read at all, so renaming a
  use case or an entity left its name unchanged in `.fair(...)` and in the property's
  formula. The features now read one list of the references in a file, and a test renames
  a symbol inside every chain method that `predicate_chain_methods` lists, so a new method
  must be added to the test before it passes.

## v0.4.0 - 2026-11-01

Upgrading from v0.3.0: run `python3 scripts/migrate-syntax-v2.py <model dir>` to rewrite
`transitions`, `maps_field`, `writes`, and `acceptance criteria`, then rewrite each top-level
`when(...)` rule as the load error says. A model whose rules loaded but recorded nothing now
fails to load. `writes` is gone, so `csv --kind matrix` and `api-matrix` print `U` where they
printed `W`, the business-inputs operation `write` is `update`, and `--edge-kind writes` is
an error. The Mermaid flowchart contract changed: each kind has its own node shape, and an
edge whose ends imply its relation has no label. `engine_equivalence` still compares 8
clinic-ops cones with TLC at 1 instance only (`VERIFY_FALLBACK`).

### Breaking

- A rule over related rows has one form, `invariant(...).when(...).none/has(...)`; a
  guard stays `holds(C, ...).none/has(...)`. The top-level `when(...)` rule is removed:
  `when(Entity, conditions...).none(...)` and `when(Entity.col == v).none(...)` fail to
  load with a message that gives the rewrite, as in ``write
  `invariant(Cert).when(status == revoked).none(Assign.status == active)` ``. Its entity
  is the leading argument, or else the entity of the first qualified column, and the rest
  of the chain, `.label(...)` included, carries over as written. The rewritten rule
  checks the same thing under the same name, `Quantifier_<Entity>_<n>`, as before. The
  `quantifier_none` and `quantifier_guard` samples, the docs, and the skills use the
  `invariant` form (#47).
- Every predicate takes the use case first and names a column as `Entity.column`.
  `transitions(UseCase, Entity.column, from -> to)` replaces `transitions(Entity.column,
  UseCase, from -> to)`, and `maps_field(Field, Entity.column)` replaces the three-argument
  `maps_field(Field, Entity, "column")` (also written `column` or `Entity.column`). The old
  forms fail to parse with a message that gives the rewritten line, for example ``
  `transitions` takes the use case first; write `transitions(Pay, Order.status, pending ->
  paid)` ``. `maps_field` now reports an unknown entity (`UndefinedSymbol`), an unknown
  column (`UnknownColumn`), and an argument that is not `Entity.column` (`TypeMismatch`).
  `scripts/migrate-syntax-v2.py <workspace>` rewrites `.rdra` files in place, prints each
  edit, and changes nothing on a second run; it takes any single file too, such as a
  Markdown page, for review. The samples, test fixtures, docs, and skills are migrated
  (#48).
- `writes(UseCase | Api, Entity)` is removed. It was `updates` under another name, so it
  fails to parse with ``use `updates` (or `creates`/`deletes`)``, and
  `scripts/migrate-syntax-v2.py` rewrites it to `updates`. Two outputs differ for a model
  that used it: the `csv --kind matrix` and `api-matrix` cell reads `U` where it read `W`,
  and the `operation` column of `csv --kind business-inputs` and `list --kind
  business-inputs` reads `update` where it read `write`. `--edge-kind writes` is an
  unknown edge kind. State derivation, transactions, and
  the publication checks already treated it as `updates` (#48).
- The two-word `acceptance criteria "..."` (and `acceptance "..."`) is removed. Write
  `acceptance_criteria "..."`; the old spelling fails to parse with a message that gives
  the rewrite, and `rdra-ish fmt` writes `acceptance_criteria` (#48).

- The left-hand column's type decides what a bare right-hand side of `col == x` or
  `col != x` is. On an Enum, variation, or Bool column, `x` is a value of the column, also
  when the entity has a column named `x`; before, such an `x` was the column. A rule that
  compared two of these columns bare now reads the value when `x` is one, and otherwise
  fails to load with `ComparisonRhsNotAValue`, whose hint gives the qualified spelling:
  ``'previous' is not a value of column 'status' (pending, paid, cancelled), and a bare
  right-hand side of 'status' is a value`` / ``hint: write `Order.previous` to compare
  columns``. Write the column as `Entity.column`. On a single-entity rule the bare form
  already failed `check` and `states` with `UnsupportedComparison`; on a cross-entity rule
  over two columns with one set of values it compared the columns (#46).

### Added

- `navigates(Screen, Screen)` declares a screen transition, with an optional
  `.via(UseCase)` naming the use case whose operation causes it. A `.via` that names
  anything but one use case, or a second `.via`, is `NavigatesViaRequiresUseCase`.
  `diagram --kind screen` draws the 画面遷移図: every screen, a solid edge per `navigates`
  labelled with its use case (`%% via` gives the use case id), and where no `navigates` is
  declared a dashed `業務上の順番` edge, derived from two consecutive steps of a flow
  (`precedes`, `branches`, `excepts`) in one actor's lane whose use cases display the two
  screens, with a `%% derived ... via <flow and step ids>` line. `--buc` keeps the screens
  the BUC's use cases display. `lint` adds the `info` rule `screen-no-transition` for a
  screen neither kind of edge reaches. `rdra_ish_core::screen_navigations` and
  `business_order` give the derivation. clinic-ops declares the transitions of 受付, 診察,
  and 会計, ships `out/screen.mmd` and one per BUC under `out/buc/`, and the design document
  shows each BUC's screen transitions (#44).
- `list --kind transition` writes the state-transition table behind `diagram --kind
  state`: one row per transition with `entity, column, from, to, usecase, guards, actors,
  site`. `from` and `to` read `label (value)` and `usecase` reads `label (id)`. `guards` are
  the labels of the conditions whose `holds` body guards the use case (what the diagram
  writes in `[...]`), and `actors` are the use case's performers, where an event- or
  timer-started use case takes only its explicit `performs`. `site` is the `transitions`
  line as `file:line`. Every `--format` works. `rdra_ish_core::state_models`,
  `state_label`, and `rdra_ish_core::analysis::guard_labels` give the derivation the diagram
  and the table share (#42).
- `list --kind buc-roles` writes who takes part in which BUC: a row per actor, then per
  external system, and a column per BUC, ordered by business. A cell says `担当` (an actor
  performs the BUC, a use case in it, or a step in it), `イベント送信` (an external system
  raises an event that starts the BUC's use cases), or `イベント受信` (an event a use case in
  the BUC raises reaches the external system), joined with `、` when both. Every `--format`
  works, so `--format markdown` pastes into a PRD or a design document. The columns are
  the BUC labels, so the table has as many columns as the model has BUCs.
  `rdra_ish_core::buc_handoffs` and `buc_participants` give the derivation.
- `diagram --kind state --entity <Entity>` (repeatable, not with `--buc`) draws only that
  entity's state models, every lifecycle column, whole. An unknown entity, or one with no
  state model, is an error. clinic-ops ships one per entity under `out/state/`.
- A full state diagram colours its states by what the lifecycle check found: `classDef`s
  `stateunreachable` (a declared value no reachable state holds, drawn with no transition),
  `statedeadlock` (a state an instance cannot leave although it has a way out), and
  `stateend` (no transition out), with a `%% legend:` comment. `diagram --kind state` no
  longer refuses a model whose only errors are deadlocks; it colours them.
- `list --kind actor` and `list --kind buc` write each element's description, `buc` also
  the business it belongs to and the use cases it contains (`id,label,business,usecases,description`).
  `list --kind usecase` ends with `bucs,screens,apis`, and `list --kind requirement` gains a
  `bucs` column with the BUCs the requirement motivates, so a document generator reads the
  model through the CLI instead of parsing `.rdra`.
- A `goal` element holds the outcome the requirements serve: its description states the
  problem, and `metric`, `baseline`, `target`, and `window` say how it is measured.
  `achieves(Requirement, Goal)` links a requirement to a goal; a non-goal is a requirement
  with `status "out-of-scope"` and a `rationale`. `list --kind goal` writes the goals with
  the requirements that achieve each, `list --kind requirement` gains a `goals` column, and
  `diagram --kind requirement` draws goals with their `achieves` edges. `lint` adds the
  `info` rules `requirement-no-goal` and `goal-unmeasured`. clinic-ops has three goals,
  with numbers the model assumes. `goal` is now a keyword, so it no longer names an element;
  a column may still be named `goal`, and so may one named `condition` or `variation`, and
  a comparison now reads such a column (`goal == present`, `CarePlan.goal == present`),
  which was a syntax error for `condition` and `variation` before.
- `diagram --kind sequence --usecase <id>` writes a Mermaid `sequenceDiagram` of one use case,
  the second step of the design reading after the robustness diagram: the starter, the screen, each control, the guards as an `alt` with a `rejected` branch, each
  transaction's reads and writes with the `sets` values and the lifecycle move, and the
  events it raises. It needs exactly one `--usecase`. The kind is no longer in the removed
  list; clinic-ops ships three under `out/uc/`.
- `diagram --kind robustness` draws the use cases as an ICONIX robustness diagram:
  actors reach the screens they use, a screen reaches the API its use case invokes (or the
  use case itself when it has no API or writes entities directly), and a control reaches
  the entities it reads and writes, labelled `CRUD`. External systems and timers sit at the
  boundary, and an event that joins two controls is a dotted edge. The grammar leaves out
  an actor-to-control and a boundary-to-entity edge, so a BUC reads in about half the
  edges of its UC複合図 (clinic-ops billing: 46 against 88). `--buc` and `--usecase` scope it; clinic-ops ships one
  per BUC.
- A business rule can carry a label: `.label("...")` on `forbidden`, `invariant` (with
  `.then(...)` or `.has/.none(...)`), `required`, `exclusive`, and `after(...).assert(...)`, as in
  `invariant(Appointment).when(status == checkedin).then(checked_in_at == present).label("受付済の予約には受付時刻がある")`.
  `list --kind rule` writes every rule and condition as one table with the columns
  `kind,label,entities,rule,applies_to,site` (any `--format`), so a PdM can take the
  acceptance criteria of a PRD from the model. A violation of a labelled rule opens with
  `「label」: `, and the invariant names, which the TLA+ export shares, do not change.
  `lint` adds the `info` rule `rule-unlabeled` for a rule without a label. clinic-ops
  labels each of its rules in Japanese.
- `list --format markdown`, `lint --format markdown`, and `csv --format markdown` write a
  Markdown table with the CSV columns, so a requirement list, a CRUD matrix, or a permission
  audit pastes into a design doc or a PRD as it is. `rdra_ish_emit::markdown` renders the
  table for every command.
- A condition guard may say that no related row, or some related row, matches:
  `holds(NoActiveAssignment, ClientCertificate.status == active).none(TerminalCertAssignment.status == active)`
  allows `Revoke` only while no linked assignment is active, and `.has(...)` requires one.
  The rows are the ones a `relate` links to the guarded instance; without a relate the
  guard ranges over every row. `states`, `check`, and the TLA+ export read it as a universal
  or existential over the related ids, `fmt` keeps the chain, and a lifecycle column named
  in it links the condition to the state model. See `quantifier_guard.rdra`.
- An inline `Enum` value may carry a label, as a variation value does:
  `status: Enum(pending "受付前", paid "支払済")`. The UC複合図, the state diagram, and the
  RDRA diagram draw a state by its label, `states --format table` adds a `labels:` line
  under `axes:`, and `fmt` keeps the labels. clinic-ops labels every lifecycle value in
  Japanese.
- An owner model publishes what other models may reference. `exposes(System, UseCase)`
  with `.caller(actor | system | any)`, `exposes(System, Event)`, and
  `exposes(System, Entity).append() | .upsert()` publish a use case, an event, and a
  projection entity; `shares(System, Entity)` lets other models name an internal entity at
  the cost of a `SharedInternalEntity` warning. `check` enforces the published-entity
  rules (`PublishedEntityMutated`, `PublishedEntityReadByOwner`,
  `PublishedEntityKeysInternal`, `PublishedNotInSourceTx`, `InternalEntityExposed`,
  `PublishedEntityNeverWritten`, `DuplicateExposure`, `SharedEntityAlsoExposed`,
  `ExposesChainInvalid`, `ExposesCallerInvalid`). A direct write to a published entity
  joins the use case's one internal transaction, so the lifecycle and the TLA+ export run
  it in the same action as the internal change (one `Login`, not `Login_1` and `Login_2`),
  and `SeparateTxInferred` never fires for it; a write through an API stays in that API's
  transaction. Published entities leave the owner's
  lifecycle, and a use case exposed with `.caller(system)` or `.caller(any)` is not
  reported as having no actor. `rdra-ish list <model> --kind surface` prints the
  published surface as canonical text, sorted by kind and id. A model without `exposes`
  keeps every output unchanged; the one grammar change is that `.caller(actor)` and
  `.caller(system)` parse, where `actor` and `system` were keywords only.
- One project loader in `rdra-ish-core` (`load_project`) now serves the CLI, the LSP, and the
  tests. It looks for an `rdra.toml` manifest above the inputs and parses it, but nothing
  reads it yet. The CLI loads and prints a model without a manifest as before. A malformed
  manifest, or one without `[model] name`, fails the load and names the file and line,
  whatever the order of the inputs. The search is documented under "Project manifest" in the
  CLI reference.
- `rdra-ish next` places each BUC on the incremental modeling stage map and prints the
  next stage: its main question, the elements that fail its gate (such as a use case with
  no CRUD or an entity with only its key), the review notes, the `check` findings the
  stage owns, the questions to ask, and the commands that review it. A gate clause is
  blocking or advisory: a failed advisory clause (a use case with no touchpoint once
  another has one, a use case with no `requires_*` when the model declares permissions or
  media, a touched entity with no `relate`, a `sets` on a non-Enum column) is a note that
  never holds a BUC back. A stage whose clauses pass but which owns a `check` error (a
  `Witness_`, `Deadlock_`, or violated rule on an entity the BUC touches) reads `[!]`
  blocked. The rule stages 6A to 6C are optional: a BUC with a lifecycle is complete, and
  `next` offers them. An event-started BUC (`triggers(Event, Buc)`, no use case yet)
  passes the skeleton and is asked for its entry use case; a rule counts for a BUC through
  a column the BUC moves and belongs to exactly one tier, so a comparison `forbidden` is an
  advanced rule only. `--buc` narrows it to some BUCs; `--format json` adds a stable `slug`
  per stage, `required_complete`, `verdict`, `notes`, and `findings`, and `next.kind` is
  `required` or `optional`.
- The Stage Map, the "Ask the user" and "Validation" of each stage in
  `docs/incremental-modeling.md`, the gate table of the CLI reference, and the stage
  tables of the `rdra-ish-write`, `rdra-ish-buc-create`, and `rdra-ish-buc-update` skills
  are generated from one stage spec in `rdra-ish-core`; a test fails when they drift, and
  `RDRA_ISH_BLESS=1 cargo test -p rdra-ish-core stage_docs` rewrites them. The texts are
  reconciled: `belongs` is a stage-0 addition, stage 5 asks whether the Enum variants are
  the states to see, and lifecycle and rule review runs `check src/` and
  `states src/ --entity <Entity>` instead of `states --buc`, which leaves `Witness_`,
  `Deadlock_`, and `Runs_` undecided. The 6C section is titled "Advanced Rules"
  (anchor `#stage-6c-advanced-rules`).

### Changed

- `rdra-ish fmt` keeps a model's layout readable. Consecutive `import` lines print as one
  block. A declaration whose only clause is `description` stays on one line while the line
  is at most 120 display columns wide (a wide character such as Japanese counts as two);
  a longer one, or one with several clauses, puts each clause on its own indented line. A
  declaration that prints on several lines is set off by blank lines; between one-line
  declarations, `fmt` keeps the author's blank lines (several become one) and adds none,
  so a `//` citation above a declaration stays attached to it. Ids are not aligned. An
  entity or variation whose only clause is `description` no longer prints the clause
  inside its braces, where it failed to parse. Every `.rdra` file under `samples/` and
  `skills/` is formatted, and `scripts/check-sample-artifacts.sh`, which CI runs, fails
  when `fmt --check samples skills` does. Line sites quoted from
  `cross_order_payment_split.rdra` move down by one (#50).
- Every construct that takes a comparison reads its bare right-hand side by one rule:
  `forbidden`, `required`, `exclusive`, `invariant` (`.when`, `.then`, `.has`, `.none`),
  `holds`, `after(...).assert(...)`, `sets`, `property`, `@check`, and `@derived`. A
  value of an Enum, variation, or Bool column, and `null` or `present` of a `@null`
  column, is a value; any other bare name is a column. So `forbidden(E, status == paid,
  paid == false)` reads the value `paid`, where `check` failed with ``status == paid:
  status is not an Int-typed column``, and Enum values need no prefix to keep apart from
  column names. `!=` takes a value too (`forbidden(Order, status != paid)`, `holds(C,
  Order.status != cancelled)`), and two Enum, variation, or Bool columns of one entity
  compare with `==` / `!=` as `status != Order.previous` (#46).
- The clinic-ops sample names its Enum values without the per-column prefix they needed to
  stay apart from column names: `apptawaitingcalc` is `awaiting_calc`, `stmtpaid` is
  `paid`, and `payposted` and `chargeposted` are both `posted`, a value being unique only
  within its column. The 61 values of 13 columns keep their labels, so `check` and
  `states` print the same, and the diagrams, `design-doc.md`, and `prd.md` change only
  where they print a value id (#46).

- The flowchart encoding contract changes: a node is no longer always `id["label"]`, and an
  edge no longer always `|label|`. Every flowchart kind (`rdra`, `context`, `requirement`,
  `business`, `usecase`, `robustness`, `event`, `flow`, `information`, `condition`,
  `screen`) draws a node as `<kind>__<Id><open>"<label>"<close>:::<kind>` in its kind's
  Mermaid shape, so kinds tell apart in black and white and without colour vision:
  `actor` `([..])`, `usecase` `(..)`, `api` `{{..}}`, `entity` `[(..)]`, `extsystem` and
  `statemodel` `[[..]]`, `event` `>..]`, `timer` `((..))`, `state` `(((..)))`,
  `condition` `{..}`, `goal` `[/../]`, `requirement` `[/..\]`, `nfr`, `constraint`, and
  `variation` `[\..\]`, `business` `[\../]`, and every other kind (`screen`, `buc`,
  `step`, `system`, `value`, ...) `[..]` as before. Ids, `:::<kind>` tags, quoting, and
  `classDef` colours are unchanged, and a subgraph keeps `subgraph <id>["<label>"]`. An
  edge is written `<from> <arrow> <to>`, without a label, when in that kind the two end
  kinds have exactly one relation and the label would only name it; the relation is read
  back from the ends. Gone are `performs`, `invokes`, `displays`, `shows`, `navigates`
  (in `rdra`), `raises`, `triggers`, `contains`, `covers`, `belongs`, `compensates`,
  `motivates`, `achieves`, `applies_to`, `combines`, `owns`, `qualifies`, `constrains`,
  `maps_field`, `has_permission`, `requires_permission`, `requires_medium`, and `decides`
  in `rdra` and wherever else they are drawn; `achieved_by` in `requirement`; `uses`
  (actor to screen) in `robustness`; every label of `event` and `condition`; `statemodel`
  in `information`. Labels that say more than the ends stay: the CRUD verb, `request` / `response` / `error_response`, a step order, a
  relate's cardinality, a transition, the robustness use case, CRUD letters, and events,
  the BUCs of a `context` actor edge (a `performs`, its relation still read from the
  ends), the events of a `context` external-system edge and a `business` hand-off,
  `variation <column>`, and every `screen` edge. `rdra_ish_emit::NODE_SHAPES` /
  `node_shape` and `EDGE_RELATIONS` / `implied_relation` are the tables, and the contract
  test reads both. clinic-ops: the `rdra` diagram of `BucClinicalEncounter` keeps 159 of
  its 584 labels, the robustness diagram 19 of 24, the context diagram all 21, and the
  UC複合図 of the BUC 17 of 35 (#43).
- Every metadata clause takes a quoted string or a bare token: `description`, the
  requirement, ADR, goal, NFR, and constraint clauses, the API and field clauses, and the
  use case review clauses. `priority must`, `target 300`, and `slo 99.9` parse, where
  `priority` and `target` took only a string before. `rdra-ish fmt` writes each value the
  way it was written, so `metric "p95"` is no longer rewritten to `metric p95`. A clause
  may follow any other clause, and `source` on a `field` is the field's source whether
  quoted or bare (a quoted `source "..."` on a field was read as requirement metadata)
  (#48).
- `diagram --kind business` is a business flow. Each business is a subgraph holding its BUCs,
  and an edge `BUC -->|<event label>| BUC` is a hand-off: a use case contained in the first
  BUC raises an event that triggers a use case contained in the second, or
  `triggers(Event, Buc)`. It is drawn once per `(from, to, event)` with a `%% derived ... via
  event__<Id>` line, and a hand-off with no event has no edge. The actor and external-system
  nodes and the `performs`, `raises`, and `triggers` edges are gone (see `list --kind
  buc-roles`), as are the layer subgraphs and the `%% layers:` header line. A BUC of several
  businesses sits in the first by id with `belongs` edges to the others. `--buc` draws the
  named BUCs, the BUCs they hand off to or from, and their businesses. clinic-ops: 31 nodes (with the businesses) and
  37 edges become 14 nodes and 8 hand-offs.
- `diagram --kind requirement` is a value tree, left to right: goals, the requirements that
  achieve them, and the BUCs those requirements motivate. A goal's label adds a second line
  with its metric and `baseline → target`. A requirement with `status "out-of-scope"` sits in
  `subgraph group_out_of_scope["やらないこと"]` with dashed edges. `achieves` is drawn from the
  goal as `achieved_by`, with a `%% derived` line, so the goal sits left of the requirement.
  NFRs, constraints, qualities, entities, and systems leave the diagram, and the `omitted:`
  line names them; `list --kind nfr` and `list --kind constraint` give the tables. The
  `%% layers:` header line is gone. `--buc` keeps the BUCs, the requirements that motivate
  them, and their goals. clinic-ops: 39 nodes and 36 edges become 27 and 27.
- `diagram --kind context` draws the system boundary and nothing else. An actor has one
  edge to the system, labelled with the labels of the BUCs it performs (`、`-joined), where
  it had a `performs` edge. An external system has one edge per direction, labelled with the
  labels of the events exchanged, where it had one edge per event labelled `raises <Id>` or
  `triggers <Id>`. The RDRA layer subgraphs and the `%% layers:` header line are gone. Node
  ids, `%% kinds:`, `%% omitted:`, `%% derived` (now `via` the BUC or event ids behind the
  label), and the synthesized `system__Model` stay. clinic-ops: 28 edges become 21.
- `diagram --kind state` without a scope is an index: each state model is a composite state
  holding one note, `<n> 状態 / <m> 遷移 (--entity <Entity>)`, with no states or transitions
  and so no `usecase` kind in the header. Read a model with `--entity`, or `--buc`, which
  still draws full models.
- `samples/clinic-ops/design-sample.md`, which followed RDRA's four layers, is replaced by
  two documents for two readers. `design-doc.md` (engineers) reads structure, processing,
  then specification: the system context, a robustness diagram, use case table, and folded
  sequence diagrams per BUC, then a state diagram per entity, data, rules, CRUD and
  permissions, non-functional requirements, and events, with the UC複合図 in an appendix.
  `prd.md` (PdM) holds the goals and metrics, the users and the BUCs each takes part in
  (`list --kind buc-roles`), the requirement value tree and the requirements by goal with
  the BUCs they motivate, the non-goals, the business flow and each BUC's flow, and the
  rules. `scripts/gen-clinic-ops-docs.py` builds both from `list`/`csv` output and the
  committed diagrams, so it no longer parses `.rdra`; clinic-ops commits a sequence diagram
  for each of its 96 use cases, its whole ER diagram, the Prescription state table, and its
  AsyncAPI export.
- A rule or a condition body shows an `Enum` or variation value by its label when it has
  one: `ClinicalOrder.status == オーダ済` (was `== clordered`). This holds for the `rule`
  column of `list --kind rule`, the `body` column of `list --kind condition`, the guards of
  `diagram --kind sequence`, and the `%% holds` lines of `diagram --kind condition`. A
  sequence diagram's state guard now names the entity by id (`Appointment.status == 会計待ち`,
  was `予約・受診.status == 会計待ち`), as the other guards do.
- `diagram --kind state` labels each transition with the use case's label, then `[...]`
  with the label of each condition whose `holds` body guards it: `採血 [医師が確定したオーダ]`
  (was `usecase__CollectSpecimen`). The use case's id moves to a `%% transition <id>` line
  before the arrow, so a tool that read the id from the label reads that line instead.
  `rdra_ish_core::analysis::applied_bodies` gives the guarding bodies to the lifecycle and
  the diagram alike.
- Every flowchart diagram gives each RDRA element family its own light fill in its
  `classDef` lines (was `stroke:#333` for every kind), so actors, BUCs, use cases,
  screens, events, information, and conditions tell apart when Mermaid renders the `.mmd`
  as it is. Node shapes, edge styles, and the `:::<kind>` tags do not change, and the
  colour carries no meaning beyond the tag.
- The UC複合図 (`diagram --kind usecase`) no longer draws an actor of a BUC or a step
  performing a use case that an event or a timer starts. Such a use case is the system's
  work, and only a `performs(Actor, UseCase)` draws who performs it. In clinic-ops,
  `CreateCharge` loses the レセプト担当 it never had, the received eligibility results lose
  the receptionist of their step, and the kiosk settlement, which the payment gateway's
  event records, keeps the patient only in its flow lane. In ec-site, `Capture` loses the
  customer of its BUC.
- `csv --kind actor-permission-audit`, `csv --kind screen-constraints`, and the permission
  diagnostics follow the same rule: a use case an event or a timer starts is performed only
  by the actors `performs(Actor, UseCase)` names, not by every actor of its BUC. The rule
  lives in `rdra_ish_core::triggered_use_cases`, which the UC複合図 also reads. A model in
  which a person does the work of such a use case declares that performer; clinic-ops now
  names the レセプト担当 on the monthly claim, resend, and result use cases.
- The LSP loads a workspace through the CLI's rules, so the editor now agrees with `check`.
  It no longer adds the workspace roots as include paths, so a deep import such as
  `import m.a.shared` from `m/a/b/c.rdra` reports "module file not found in include paths"
  where it reported nothing before. It now also loads `.rdra` files reached through
  symlinks, so opening `samples/formal-verification` as a workspace shows the
  duplicate-definition errors the CLI already shows. A malformed `rdra.toml` clears the
  workspace's diagnostics and shows an error that names the file and line.
- The `lint` `stage-readiness` row gives the stage of each BUC and the stage after it,
  from the same gates as `next` (`BucOrder stage 2 (next 3)`; `required stages complete`
  once stage 5 is met), instead of which of six layers have any element. `coverage-score`
  calls those six layers and still subtracts 8 for each one with no element; its message
  says `missing layers` (was `missing stages`).
- `lint` reports `buc-empty` as `info`, not `warning`, on a BUC that has not passed the
  skeleton stage, with `expected before stage 1 BUC skeleton` in its hint; the LSP no
  longer publishes it, so a correct stage-0 model has no editor warning.

### Fixed

- A `sets` that records no effect is `SetsNoEffect`, an error. `sets(UC, E, status != paid)`,
  `sets(UC, E, total < 3)` without `true` or `false`, a fourth argument other than `true` or
  `false`, and a `sets` with no comparison all loaded without a diagnostic and changed
  nothing, so the use case they describe left the column as it was.
- `@check` and `@derived` take an Enum value: `@check(status == open or closed_at ==
  present)` loads, where `open` was read as a column and failed with `right-hand side
  column 'open' not found`. A `property` atom `Entity.qty == limit` over two Int columns
  compares the columns; before, `==` read any bare name as a value, and the atom compared
  `qty` with no value at all and was false in every state (#46).

- `check` and `verify` evaluate `after(UC).assert(...)` on a step that writes only entities
  the assertion does not read. The assertion's cone kept the use case but dropped what it
  writes, so in the cone the step changed nothing, and neither the BFS nor TLC's
  `[][A]_vars` checks a step that changes nothing: the assertion passed without being
  read. The TLA+ cone also named a param the cone had removed (`p1'`), so TLC stopped with
  a semantic error. Such a model can now fail where it passed. A violation now also shows
  a parent the assertion reads.
- A multi-entity `forbidden` or `invariant` whose `.along(...)` path passes through entities
  the rule does not name, as in `forbidden(AccessSession, ClientCertificate, ...)
  .along(AccessSession, Terminal, TerminalCertAssignment, ClientCertificate)`, is checked
  over the pairs that some middle instances connect. It was `UnbindableScope` ("names an
  entity outside the scope"), although the language reference already allowed a junction
  entity there.
- A rule that the model records nothing for is an error. Such rules loaded without a
  diagnostic, were never checked, and were missing from `list --kind rule`, so a model with
  one now fails to load where it passed (#45):
  - `invariant(Order).when(status == paid)`, with neither `.then(...)` nor
    `.has/.none(...)`, is `InvariantWithoutConsequence`, and `invariant(...).then(...)`
    without `.when(...)` is `InvariantWithoutWhen`.
  - `forbidden(Order)` and `required(Order)` with no condition are
    `RuleWithoutCondition`, `exclusive(...)` with fewer than two conditions is
    `ExclusiveNeedsTwo`, and `after(UC)` without `.assert(...)` is `AfterWithoutAssert`.
  - A `.has(...)` or `.none(...)` on `invariant` or `holds` that names no condition on a
    related entity, as `.none()` or `.none(Ticket)`, is `QuantifierWithoutCondition`, and
    `invariant().none(...)` with no entity in its scope or its `.when(...)` is
    `QuantifierScopeUnknown`.
  - `maps_field(F, Order.nosuch)` is `UnknownColumn` and `maps_field(F, Nosuch.status)`
    is `UndefinedSymbol`; a qualified column was not read at all (#48 then made
    `maps_field(Field, Entity.column)` the only form).
- `invariant(Order).when(status == paid).none(Ticket.status == pending)` is checked. A
  one-entity `invariant` takes the related entity of `.has/.none(...)` from its qualified
  columns, as `invariant(Order, Ticket)` does, and prints the same rule and TLA+ spec; it
  was dropped. `invariant().when(Order.status == paid).none(...)` takes its entity from the
  `.when(...)` columns; it was dropped as well.

## v0.3.0 - 2026-10-30

### Breaking

The `diagram` command was redesigned around the RDRA 3.0 diagrams. It writes Mermaid
text only, for a reader (a person, or a tool that draws SVG) that redraws it, so each
diagram carries the RDRA meaning in text: a `%%` header, `<kind>__<DSL id>` node ids
shared by every kind, `:::<kind>` tags, Japanese RDRA layer names, DSL predicate
names as edge labels, and `%% derived` / `%% desc` comment lines. The first eight
entries below are that redesign; the new kinds are under Added.

- `diagram` writes Mermaid text (`.mmd`) only, and `--format` defaults to `mermaid` (was
  `puml`). `--format puml`, `--format svg`, and `--format png` are removed and fail with
  a message that names `--format mermaid`; a `diagram` command without `--format` now
  writes `<out>.mmd` instead of `<out>.puml`. To get an image, render the `.mmd` with
  Mermaid CLI (`mmdc`) or another Mermaid-aware tool. `export --kind plantuml-er` is
  removed and fails with a message that names `--kind mermaid-er`. The `rdra-ish-render`
  crate, the `rdra_ish_emit::plantuml` module, `DiffPlantUmlEmitter`, the
  `plantuml.jar` lookup, and `PLANTUML_JAR` are gone, as are the 15 `samples/*/out/*.puml`
  artifacts. The dev shell no longer provides PlantUML or OpenSSL.
- `diagram --kind rdra` writes the diagram encoding contract (`docs/cli-reference.md`,
  "Encoding contract"), so anything that parsed the old `.mmd` breaks. The file opens with
  `%%` header lines (`rdra-ish diagram=rdra scope=... model=...`, `layers:`, `kinds:`,
  `omitted:`); node ids are `<kind>__<DSL id>` (`usecase__Capture`, was `Capture`); labels
  are the DSL labels without the emoji prefix, and every node is `["..."]` tagged
  `:::<kind>`, with one `classDef` per kind at the end; the layers are
  `subgraph layer_value["システム価値"]` and so on, without `direction TB`. Edge labels stay
  the DSL predicate names, but the line style now follows the RDRAGraph relation kind:
  `performs` is `-.->` (was `-->`), and `belongs` and the flow order `precedes`,
  `branches`, and `repeats` are `-->` (were `-.->`). A fact declared twice is drawn once.
  Use cases now draw `transitions <Entity>.<column> <from>-><to>` edges to the state they
  enter, and a `--buc` scope holds those states. A `combines` edge derived from a
  condition's `holds` is followed by a `%% derived` line.
- `diagram --kind state` writes the encoding contract. It opens with the `%%` header
  (`omitted:` names the `Enum` columns no `transitions` drive), and draws one composite
  state per state model, `state "Order.status" as statemodel__Order_status { ... }`,
  instead of every state at the top level. State ids are `state__<Entity>_<variant>`
  (was `<Entity>_<variant>`), the same as in `rdra`, and follow the `Enum` order; labels
  are the variant without the emoji prefix. A transition is labelled with the use case id
  (`usecase__Capture`, was `✅ Capture Payment`), and `<state> --> [*]` marks each end
  state, one with no transition to another state. `--buc` now draws each state model one
  of the BUC's use cases moves; it drew an empty diagram before.
- `diagram --kind event-flow` is renamed `--kind event` and fails with a message that
  names it. The diagram writes the encoding contract: the `%%` header, node ids
  `event__`, `usecase__`, `buc__`, `extsystem__`, and `timer__` (were `ev__`, `uc__`,
  `buc__`, `xs__`, and `tm__`), DSL labels without emoji, every node `["..."]` tagged
  `:::<kind>`, and one `classDef` per kind. An event delivered to an external system is
  labelled `triggers`, its DSL predicate (was `delivers`). The state nodes and the
  state-to-state edges labelled with the event are gone; `--kind state` draws the
  transitions, and `%% omitted: state transitions` says a drawn use case drives one. An
  event's raiser outside a `--buc` scope is no longer declared as a node without an edge.
  `rdra_ish_emit::mermaid::EventFlowMermaidEmitter` is now `EventMermaidEmitter`. The
  artifact keeps its name, `samples/clinic-ops/out/event_flow.mmd`.
- `diagram --kind er` and `export --kind mermaid-er` open with the encoding contract's
  `%%` header (`%% rdra-ish diagram=er scope=... model=...`, `%% kinds: entity`,
  `%% omitted: (none)`; the export's header has no `model=`). The `erDiagram` body is
  unchanged, entity names included.
- `diagram --kind boundaryless-graph`, `--kind business-area`, and `--kind technical-area`
  are removed, and each fails with a message that names its replacement.
  `boundaryless-graph` drew the `rdra` graph without its layers and API nodes; use
  `--kind rdra`, narrowed with `--node-kind` / `--edge-kind`. `business-area` drew the
  rows of `csv --kind business-inputs`, and `technical-area` the API x entity CRUD of
  `csv --kind api-matrix`; use those tables. In `rdra_ish_emit::mermaid`,
  `RdraMermaidEmitter` is now the `rdra` emitter (it was `ObjectGraphMermaidEmitter`);
  the old boundaryless `RdraMermaidEmitter`, `BusinessAreaMermaidEmitter`, and
  `TechnicalAreaMermaidEmitter` are gone.
- `diagram --kind sequence` and `diagram --kind diff` are removed, and each fails with a
  message that names its replacement. The transaction, API, and system-boundary warnings
  that `sequence` printed are `check`'s, which still prints them; `csv --kind
  api-matrix` lists the entities each API writes. For a model diff, write `--kind rdra`
  for both models and compare the two `.mmd` files with `diff` or `git diff`. The
  `--diff-base` option goes with them (clap now rejects it as an unknown argument),
  `--usecase` applies to `--kind usecase` only, and `--node-kind` and `--edge-kind` apply
  to `rdra` only.
  The 109 sequence artifacts (`samples/clinic-ops/out/uc/`, the `sequence_*.mmd` files
  under `samples/*/out/`) and the sequence sections of
  `samples/clinic-ops/design-sample.md` are gone, as are `rdra_ish_emit::diff` and
  `SequenceMermaidEmitter`.
- `diagram --show-description` and `--view-preset` are removed (clap rejects them as
  unexpected arguments). `rdra` always writes each description as a
  `%% desc <id>: <text>` line after its node, instead of a linked note node; narrow a
  diagram with `--node-kind` and `--edge-kind`. `View::with_descriptions` and
  `View::show_descriptions` are replaced by `View::with_model_path` and
  `View::model_path`, the input paths the header prints.
- `verify` checks each temporal property in its own TLC run, because TLC does not name the
  property a temporal counterexample violates. The runs use the module
  `<whole>_<Property>` (`RdraSpec_NeverShipped`), the same module text and fairness as the
  whole-model module, and a `.cfg` with that one `PROPERTY`; they start after the cone runs,
  at most two at a time. Stdout prints one `RdraSpec_<Property> [<Property>]: <result>`
  line per property instead of one `RdraSpec [<P1>, <P2>]: <result>` line, and its
  `temporal properties:` line now says `each checked in its own run on the whole model`.
  `cones.txt` lists the property modules instead of `RdraSpec`. `-o` still writes the
  whole-model `RdraSpec.tla` / `.cfg` (or `X.tla` / `X.cfg` for `-o X.tla`) with every
  `PROPERTY`, which `verify` no longer runs; `export --kind tla` is unchanged.
- A violated temporal property now prints in model terms, as
  `error[<Property>]: property <Property> is violated: ...`, before TLC's raw trace: the
  instance it fails for, the step that shows it, the lasso's steps with their use cases,
  bound instances, changes, and sites, then `then loops back to step K` or `then nothing
  changes forever`. Before, it printed only TLC's raw trace, and the name of the violated
  property appeared nowhere. A lasso that does not replay or does not violate the property
  prints the engine-disagreement line. The raw trace now also prints TLC's
  `Back to state K: <action>` line, which it dropped before. New sample
  `temporal_unmet.rdra` (`verify: tlc=counterexample fail NeverShipped
  PendingLeadsToDelivered`).
- Every lifecycle finding now prints its stable name after the severity:
  `error[Deadlock_Order_status_paid]: deadlock: ...` instead of `error: deadlock: ...`, and
  `warning[...]:` and `info[...]:` likewise, in `check`, `states`, `verify` (its BFS
  findings and its rendering of each TLC counterexample), `export --kind tla`, and the
  generator gates. The `deferred` lines under `not checked:` gain the same `[<Name>]`, and
  `states --format table|json` print `[error][<Name>] ...` instead of `[error] ...`. The
  message after the prefix is unchanged. Load and consistency diagnostics keep the unnamed
  `error: ...` and `warning: ...`. A script that matches `^error: ` on lifecycle findings
  must match `^error\[`.
- In the `// expect` header grammar of `scripts/verify-samples.sh`, `fail` now needs at
  least one name, and the script reads each name from `error[<Name>]:` instead of from the
  message. An unnamed `error: ...` line in a run is a mismatch. `partial_scope.rdra` and the
  `check` header of `after_assert_unmet.rdra` now name their errors
  (`DerivedColumnRead_Audit_score`, `AfterAssert_DeliverOrder_0`).
- `states --entity` derives only the named entities' views, each on its own cone, with the
  invariants and after-asserts that read them; before, it filtered the whole run's stdout.
  The stdout of a run is unchanged. The exit status now counts only the selected targets
  and the build errors their cones read, so an error on another entity no longer fails it,
  and the stderr note that counted those errors is gone. `--entity` is now repeatable.
- The `note:` lines for a state, a deadlock, or a use case a run did not decide are now one
  `not checked:` block, in `check` and `states` on stderr and in `verify` on stdout. A
  whole run prints it only when a cap left something undecided; no sample does.
- `verify` ends a passing run with `OK: no errors within 2 instances per entity, Int 0..5`
  instead of `TLC: OK`, and `check` ends with `OK: no errors within 1 instance per entity,
  Int 0..5` instead of `OK: no errors`. A script that matches `TLC: OK` must match
  `OK: no errors within` or, better, `tlc_result: ok`, which is unchanged. The `OK: no errors`
  prefix of `check` still matches. The repo's own scripts and workflows match neither.
- One `bounds:` line, from one type, now heads `check` (stderr), `states` (stderr), and
  `verify` (stdout). `states` no longer names `--max-patterns` in it, only the state cap
  (`4096 states per cone`). `verify` no longer prints `bounds: InstanceCount=2 IntRange=0..5`;
  the line now reads `bounds: 2 instances per entity, Int 0..5 (TLA+ InstanceCount=2,
  IntRange=0..5); entities a check does not read are unbounded`.
- A state of a state model that no reachable state holds is now `NoWitness`, an error in
  `check`, `states`, `verify`, and the generator gates. A state of a state model is a
  `transitions` endpoint or a value a creating use case sets, on a lifecycle column that is
  not a `variation`. Before, it was the `UnreachableEnumVariant` warning. No sample has
  one; a model with a `from` state that nothing enters now fails. Every other unheld Enum
  variant keeps the warning.
- `verify` runs BFS on every entity's cone before TLC, at the same bounds and at most
  2,097,152 states per cone, and a `NoWitness` there fails the run even when TLC passes
  (`tlc_result: ok`, no `OK:` line, exit 1). Its `bounds:` line gains `2097152 states per
  BFS cone`. On clinic-ops the pass adds about 11 s.
- An instance at a state of a state model that has a way out, from which no path moves it
  (no edge changes its column or deletes it), is now `Deadlock`, an error in `check`,
  `states`, `verify`, and the generator gates. An end state is one with no `transitions`
  arm to another state; a deletion leaves every state. The check is per instance, so a use
  case that keeps running elsewhere does not hide a stuck instance. When a way out lacks
  only a free slot of an entity it creates, it is a `deadlock at the bound` warning. Each
  state is reported once, with each way out and what blocks it, and a shortest path into
  the first stuck state. A capped cone or a `--buc` run leaves it undecided under
  `not checked:`. `verify`'s summary line gains `D deadlocks` before the use cases that never
  run. TLC's `CHECK_DEADLOCK` stays `FALSE`. On the samples: `cross_order_payment` left
  a cancelled Order's Payment pending forever, so its Cancel now deletes the Payment (the
  split variant keeps it, so its counterexample stays); `unwitnessed_state` also fails on
  `Deadlock_Order_status_shipped`. clinic-ops has none.

- `@check` and `@derived` take an unquoted, typed expression: `@check(qty >= 1)`,
  `@derived(total - discount)` or `@derived(qty >= 3)`. The quoted form is a parse
  error whose message is the rewrite. The expression must name the entity's own
  columns. Each `@check` is the invariant `Check_<Entity>_<column>_<n>` that `check`
  and `verify` test; a `@derived` column is no state var, and a `sets` on it is an
  error.
- A generated key column takes the parent key column's name: `{role}_{parent key column}`
  instead of `{parent}_id`. The default role is the parent id in lowercase, and every
  sample's parent key is `id`, so no sample output moves. A model whose parent key is
  not `id` gets different column names.
- Two relates from one child to one parent with the same role are `DuplicateRelateRole`
  at the relate. Before, the second key was silently dropped as an `FkConflict`. `FkConflict` now means a column the entity declares collides with a generated
  one, and its hint names `.role(...)` and `.key(...)`.
- A `.along(A, B)` over two keys between the same pair is `AmbiguousOwnerLink` unless
  `.by(role)` names one. Before, the lifecycle followed the first owner between the pair
  without a message. `.by` that names no key on the path is `UnknownOwnerRole`, and `.by`
  without `.along` is `ByWithoutAlong`.
- `.role(...)` or `.key(...)` on an N:M relate is `KeyOptionOnManyToMany`. An unknown
  `.on_delete(...)` or `.on_update(...)` action is `UnknownRefAction`.
- `CompositePkFkUnsupported` is gone. A relate to a composite `@pk` generates one key
  column per parent key column.
- A 1:1 relate now has a key column on its left entity. It appears in DBML, JSON Schema,
  the entity CSV, `list --kind entity`, and the ER diagrams on `ec-site`, `clinic-ops`,
  and `personal-info`, and DBML prints the ref as `Ref: Child.col - Parent.id`.
- Every 1:1 key is the invariant `Unique_<Child>_<role>`, and every key with a minimum
  of one child is `MinCard_<Child>_<role>`. Both fail `check` and `verify` where a model
  breaks them, so a model that passed can now fail.
- The `ec-site`, `personal-info`, and `clinic-ops` state models change, because
  `Unique_*` found a use case that ran twice and linked two children to one parent.
  `ec-site`: `InputPaymentInfo` moves the Order `pending -> awaiting_capture`, `Capture`
  leaves from `awaiting_capture`, and `Cancel` also takes `awaiting_capture -> cancelled`.
  `personal-info`: an account starts `provisioned`, `SetInitialPassword` moves it to
  `active`, and `SuspendAccount` and `DeleteAccount` leave from `active`. `clinic-ops`:
  `OpenEncounter` moves the Appointment `apptcheckedin -> apptinconsult`,
  `CompleteAppointment` leaves from `apptinconsult`, `CollectCopay` runs at check-in
  before any encounter, and `PaymentTransaction -> Claim` is `.optional()` like
  `Charge -> Claim`.
- `SeparateTxInferred` reads: `usecase 'X' writes 'E' in its own transaction after the
  FK-grouped writes`. The sequence diagrams and the lifecycle read the same transaction
  groups (`UsecaseTx::groups()`), so a `writes(..)` edge, and an entity a use case only
  `sets` or transitions, now draw as an update. The `rdra-ish-core` items
  `tx_groups`, `infer_lifecycle_transactions`, and `has_writes` are gone.
- `timing` is now `timer`, an RDRA タイマー that starts a use case through
  `triggers(Timer, UseCase | Buc)`. `belongs(...).when(...)` is removed (an unknown chain
  method whose hint names `timer`); `.by(...)` stays. `uses(Actor, ExtSystem)` is
  removed. An external system now meets use cases through events: `raises(ExtSystem,
  Event)` inbound and `triggers(Event, ExtSystem)` outbound, and an event delivered to
  an external system counts as consumed. `raises`, `triggers`, `covers`, and `performs`
  widen to take these kinds (`performs` also takes a `Step`); `triggers(Timer,
  ExtSystem)` is a `TypeMismatch`. `extsystem` moves to the system-value layer of the
  RDRA diagram, and `timer` stays in the external-environment layer. `export --kind
  asyncapi` lists raising and receiving external systems as the channel's `x-publisher`
  and `x-subscriber`, and the event-flow diagrams draw timers, external systems, and a
  `delivers` edge. `scripts/migrate-phase3.py` renames `timing`, drops
  `belongs(...).when(...)`, and deletes `uses` lines, printing the external systems
  that lost their only link. The removed words `timing` and `uses` fail to parse with a
  hint.
- `transitions(Entity.col, UseCase, from -> to)` names the use case that drives the
  edge, as the 遷移UC column of an RDRA state sheet does; `sets` takes a use case origin
  only. The event forms `transitions(E.col, Ev, a -> b)` and `sets(event::Ev, ...)` are a
  `TypeMismatch` whose hint names `scripts/migrate-phase3.py`. That script rewrites each
  event form into one line per use case that raises the event, deletes events left with
  no consumer together with their `raises`, keeps the events passed to `--keep`, and
  prints the transitions it cannot migrate because no use case raises their event.
  TLA actions are named `{Entity}_{UseCase}_{from}_to_{to}` (was
  `{Entity}_{Event}_{from}_to_{to}`), and one event raised by two use cases now yields
  one action per use case. State diagrams label edges by use case. An event whose raiser
  drives a transition but that nothing triggers now draws `EventNeverConsumed`.
- `variation` is a keyword again (it was a removed word), and a bare identifier in
  column type position now names a variation instead of failing to parse. An inline
  `Enum` that no `transitions` and no `sets` moves draws the `enum-attribute` warning.
- `condition` is a keyword again (it was a removed word). It stays usable as a column
  name and a module path segment.
- Unknown chain methods on predicates are an error (`unknown chain method '.x' on
  predicate 'p'`). Previously they were silently ignored, so a typo such as
  `belongs(U, B).wehn(T)` or the removed `belongs(...).where(...)` loaded with
  `OK: no errors`. The accepted methods per predicate are listed in the language
  reference under Chain methods.
- `PatternCapReached` (pattern truncation via `--max-patterns`) is `[error]` /
  fail-closed: constraints checked on a truncated set are not sound.
- `rdra-ish check` uses the same state-diagnostic severity as `states` (a reachable
  forbidden state or truncation → `error:` and exit 1). Previously those were printed
  as `warning:` before `OK: no errors`.
- `states --format csv` / `type-script` exit non-zero on Error-severity state
  diagnostics (exit no longer depends on scanning `[error]` in rendered text).
- Outputs that print the lifecycle refuse to emit when state diagnostics are Error
  severity: `states`, `list`, `diagram` of every kind except `er`, `csv` of every kind
  except `entity`, and `export --kind typescript-states`. `export --kind tla` and
  `verify` refuse on the Error diagnostics of the transition system they print. The data
  exports no longer refuse: `export` of `dbml`, `json-schema`, `openapi`, `asyncapi`,
  `mermaid-er`, and `plantuml-er`, `diagram --kind er`, and `csv --kind entity` read no
  reachability result, so they gate on model errors only and print one stderr note when
  the lifecycle has errors. The six verification samples with lifecycle errors now
  export DBML, JSON Schema, and the entity CSV.
- `ConflictingEffects` (same-origin dual assigns, including Int `sets`) is
  `[error]` / fail-closed (was warning with last-wins).
- Junction composite unique uses the N:M endpoint FK pair only (extra FKs on the
  junction are excluded). Sharing one `.via` across multiple N:M pairs is an error
  (`SharedJunctionVia`).
- `actors_for_usecase` unions BUC-level and direct `performs` (direct no longer
  hides BUC performers in permission analysis).
- Removed the kinds no review output consumed. A model that still uses one now
  fails to parse with a message naming the keyword and the replacement:
  - `usagescene`: use a `timer` with `triggers(Timer, UseCase)` for Business-BUC
    context.
  - `location` and the `.where(...)` clause of `belongs`: no output consumed
    them. Delete the declaration and the clause; keep `medium` / `.by(...)`.
  - `state`: states are the variants of the lifecycle Enum column. Delete the
    declaration; the analyzer still derives `{Entity}_{variant}` state nodes from
    `transitions` for the state diagram.
  - `concept`, `domain_object`, `aggregate`, `value_object` (alias
    `valueobject`): conceptual-model kinds were removed; model persistent
    structure with `entity` (and `dto` for payloads).
  - `maps_to` predicate: removed with the conceptual-model kinds.
  - `contains(Aggregate, DomainObject | ValueObject | Concept)` and the
    Concept / DomainObject / Aggregate / ValueObject targets of `decides` are
    gone; `decides` keeps its other targets.
  - `rdra-ish list --kind` no longer accepts `concept`, `domain-object`,
    `aggregate`, or `value-object`; `diagram --node-kind` / `--edge-kind` no
    longer accept the matching node kinds or `maps-to`. The `domain-object` and
    `value-object` lint orphan-node kinds and the `ReservedKind` diagnostic are
    gone, as are the `rdra-ish-core` types `Concept`, `DomainObject`,
    `Aggregate`, `ValueObject`, `UsageScene`, `Condition`,
    `ConceptualRef`, and `ConceptMapping`.
- `states`, `check`, `export --kind tla`, `verify`, the TypeScript state unions, and the
  state diagrams read one transition system (`rdra_ish_core::lifecycle`). The crate root no
  longer re-exports the state-pattern types of `state_pattern.rs`, which is deleted.
  `StateDiag` loses `CrossConstraintNotEvaluated`, `UndrivenComparisonProp`,
  `TemporalAssertionNotEvaluated`, and `QuantifierConstraintNotEvaluated`: those
  constraints now get real verdicts, so a model that failed `check` only on them can
  pass, and a model that passed can now fail on a violation they hid.
- `--allow-tla-only` is removed from `check`, `states`, `diagram`, `csv`, `list`, and
  `export`. No state diagnostic is TLA-only any more. (The flag was added earlier in this
  release and never shipped.)
- The TLA+ text changes shape. Every per-instance variable is a function over
  `<E>_Ids`, with an `<E>_exists` variable (`absent`, `present`, `deleted`) and
  `<Child>_owner_<Parent>` owner links. Each use case is one operator `<UC>(p0, ...)`,
  or `<UC>_1..k` for k transaction groups, in place of `{Entity}_{UseCase}_{from}_to_{to}`
  and `Entity_uc_X`. The clock action is `Tick` (was `TickNow`). The `.cfg` has one
  `INVARIANT` per constraint, named `<Kind>_<Entity>_<n>` (`Forbidden_Order_0`), and no
  `Safety`, and `after(UC).assert` is `PROPERTY AfterAssert_<UC>_<n>`. The synthetic
  `Assign_*` actions and the `[TLA_FATAL:…]` tags are gone: `export --kind tla` and
  `verify` fail on the Error diagnostics of the system (`IntLiteralOutOfBounds` replaces
  `int_literal_out_of_range`).
- `verify` checks each invariant and `after` assertion on its cone of influence, and the
  temporal properties on the whole model. `-o DIR` gets one `Cone_<check>.tla` / `.cfg`
  pair per cone and `cones.txt`, and the whole-model `RdraSpec` pair only when the model
  declares temporal properties.
- `DoubleModeledEnum` is an error (was a warning). A use case that does not create the
  entity and `sets` a column that `transitions` drive is refused instead of ignored.
- `ContradictoryDrivenComparison` is an error: a use case drives a comparison to one
  truth while its own Int `sets` make it the other. `UnbindableCondition` is an error: a `holds` body applied to a use case that writes
  nothing has no action to guard. `UnbindableScope`, `IntLiteralOutOfBounds`,
  `AssertOnInertUseCase`, and `UnsupportedComparison` are errors that every command
  reports from the same diagnostic stream.
- The `cross_order_payment` verdict flips from counterexample to `ok`: `Pay` is one atomic
  action over the linked Order and Payment, so `Cancel` cannot run between the two writes.
  `int_stock` now passes `check` (both engines evaluate `stock < selling` over `0..5`).
  CI expects both.
- A `relate` foreign key column is the owner variable, so it is no longer an axis of
  `states`. An `.optional()` relate lets the child exist unlinked.
- `states` output changes. An Int column that something names is an axis and prints its
  values (`stock[0..5]`, JSON domain `"0".."5"`). `TERMINAL` means a use case deletes the
  instance or no enabled use case moves it, and `VIA` is the least set of use cases on
  some path to the pattern. The pattern order changes for `ec-site` Order and Payment and
  `clinic-ops` Appointment. A constraint violation no longer carries the global-product
  or flow-order hint. `states` prints a `bounds:` line on stderr, and diagnostics that name
  no entity go to stderr as `warning:` or `error:`. `--max-patterns` caps each entity view
  within one target cone, and an entity that a target does not read has no slot limit.
- A `@default` on a column typed by a variation no longer pins the value. A created instance
  takes any value of the variation unless its use case sets it, and a pre-existing
  instance starts at any value. `@default` still sets the DBML default. In `clinic-ops`,
  `PaymentTransaction.method` is now chosen by `PostPayment`, and `CollectCopay` creates
  an insurance payment only.
- An entity that no use case creates starts present at its column defaults
  (`NoCreationPath`, info). The order of `raises` and `triggers` between use cases no longer
  guards a use case.

### Added

- `diagram --kind context` draws the RDRA system context under the encoding contract:
  the system with each actor that performs one of its BUCs, use cases, or steps, and
  each external system that raises an event one of its use cases consumes or receives
  one they raise. Every edge is derived (`%% derived ... via`). With several systems an
  edge ends at the system containing an API the use cases behind it invoke; with none,
  or none traceable, at a synthesized `system__Model`. ec-site, clinic-ops, and
  incremental-order step 6 (two systems) gain `out/context.mmd`.

- `diagram --kind requirement` draws the RDRA requirement model under the encoding
  contract: requirements with the BUCs they `motivate`, NFRs with what they `apply_to`,
  constraints with what they `constrain`, and the qualities both `qualify` for.
  clinic-ops gains `out/requirement.mmd`.

- `diagram --kind business` draws the RDRA business context and business use cases
  under the encoding contract: each business as `subgraph business__<id>` in the
  システム外部環境 layer holding its BUCs, and the actors and external systems of the
  システム価値 layer each BUC involves. `performs(Actor, Buc)` is drawn as declared;
  an actor performing one of the BUC's use cases or steps, an external system raising an
  event that starts the BUC or one of its use cases (`raises <Event>`), and an event a
  use case of the BUC raises to an external system (`triggers <Event>`) are derived,
  each followed by `%% derived ... via <node>`. `--buc` narrows it to the RDRA BUC
  diagram. ec-site, clinic-ops, personal-info, and incremental-order step 6 gain
  `out/business.mmd`.

- `diagram --kind flow` draws the RDRA business flow under the encoding contract, as
  `flowchart TD`: each flow as `subgraph flow__<id>` holding its steps, the declared
  `precedes`, `branches`, `excepts`, and `repeats` edges between steps, and `covers`
  edges from a step to the use cases, APIs, events, and timers it covers. A step one
  actor performs sits in a `subgraph lane__<Flow>__<Actor>` swimlane; a step several
  actors perform has a `performs` edge from each. clinic-ops gains
  `out/buc/flow_<buc>.mmd` for its four BUCs with a flow.

- `diagram --kind usecase` draws the RDRA UC複合図 under the encoding contract: each use
  case with the actors who perform it, the screens it displays and the entities they show,
  the entities it reads and writes, the events it raises or that trigger it with their
  external systems, the timers that trigger it, the conditions that apply to it, and the
  states it moves, in the `rdra` layers and with the `rdra` ids. An invoked API's CRUD is
  drawn from the use case and an actor of the use case's BUC or step performs it, each
  followed by `%% derived ... via <node>`. `--buc` keeps the use cases a BUC contains
  (directly or through a flow's steps), and `--usecase <id>` (repeatable, not with
  `--buc`) keeps the named ones; `--usecase` on another kind and an unknown id are
  errors. The BUC sections of `samples/clinic-ops/design-sample.md` embed it:
  `samples/clinic-ops/out/buc/usecase_*.mmd` replace the `rdra --buc` artifacts
  `out/buc/object_graph_*.mmd`, and ec-site gains `out/usecase_buc_*.mmd` and
  `out/usecase_capture.mmd`. The error for the removed `--kind sequence` now names
  `--kind usecase` first.

- `diagram --kind information` draws the RDRA information model under the encoding
  contract: every entity of the scope, each `relate` as `---|<card>|` from its left
  end (the relates `--kind er` draws), each state model (a column that `transitions`
  drive) as `statemodel__<Entity>_<column>` linked `-.->|statemodel|`, and each
  variation a column takes linked `-.->|variation <column>|`. Columns are left to `er`.
  ec-site, clinic-ops, personal-info, and incremental-order step 6 gain
  `out/information.mmd`.

- `diagram --kind condition` draws the RDRA variations and conditions under the
  encoding contract: each condition with an `-.->|combines|` edge to each variation and
  state model (`statemodel__<Entity>_<column>`) it combines, a `%% holds` line for its
  body, and `%% derived ... from holds` after a link read from that body; its
  `applies_to` edges to use cases, APIs, and systems; and each variation as
  `subgraph variation__<id>` holding its values as `variation__<Variation>__<value>`
  nodes tagged `:::value`. The whole model draws every variation. clinic-ops and
  ec-site gain `out/condition.mmd`.

- Traceable verification (phase 6). Every constraint is its own named invariant, a state
  of a state model with no reachability witness and an instance that can never leave its
  state are errors, a use case that never runs is a warning, and a counterexample prints as
  use cases with their bound instances and source locations, from BFS and from TLC alike.
  `--buc` and `--entity` check part of a model, every result opens with its `bounds:` line,
  and CI checks and verifies every sample against the `// expect` header it carries.
- `rdra-ish files <INPUTS...>` prints the `.rdra` files the inputs load, one per line, in
  load order (each directory's entries sorted by file name).
- `scripts/verify-samples.sh <binary>` runs `check` and `verify` on every `samples.txt`
  root and compares each run with the `// expect` header of the root's first file: the
  exit status, the `tlc_result:` line, and the exact set of error names
  (`CrossForbidden_Order_0`, `AfterAssert_DeliverOrder_0`, `Witness_*`, `Deadlock_*`).
  `// expect verify --entity Order: tlc=ok` adds a run with flags. It prints the wall time
  and maximum RSS of each run. The nine counterexample samples now carry headers, which
  moves their source lines down by two (`cross_order_payment_split.rdra:41:1` is now
  `:43:1`). The grammar is in `docs/formal-verification.md` ("Sample expectations").
- `check`, `states`, and `verify` take `--buc <id>` and `--entity <id>`, both repeatable,
  to check part of a model. `--buc` keeps only the use cases reachable from the BUCs, so
  witnesses, deadlocks, and use cases that never run are not decided. `--entity` selects
  the entity's view and the invariants and after-asserts that read it; each runs on its
  exact cone, and a use case no selected cone keeps is not decided. A build error whose
  entities no selected cone reads is deferred: it is listed under `not checked:` and does
  not fail the run, while the whole run still fails on it. An error raised while a use
  case's guards or effects were built also involves the entities that use case writes, so
  a selection whose cones read that use case still fails on it. A scoped run prints a
  `scope:` line after `bounds:`, skips temporal properties in `verify`, and ends with `OK:
  no errors in the selected scope, within ...`. New sample `partial_scope.rdra`: its whole
  run fails on a `DerivedColumnRead` on Audit, and `verify --entity Order` passes with
  the error deferred.
- New sample `deadlock.rdra`: an Order stays `paid` forever because Ship's packing
  condition holds only while `pending`. `check` and `verify` fail on
  `Deadlock_Order_status_paid`, and TLC passes.
- Use cases that never run. An action (a use case, or one transaction group of a split use
  case such as `Pay_2`) that no edge of any entity cone that keeps it carries is the
  `NeverRuns` warning in `check`, `states`, and `verify`; a self-loop counts as running.
  It prints once per action, with the use case's site and only what blocks it: an instance
  no reachable state has (`needs:`), the instances never present at once, each guard that
  holds in no reachable state (`guard:` with its site), or a first line saying the guards
  each hold somewhere but never together. A capped cone or a `--buc` run leaves it
  undecided under `not checked:`. `verify` adds `state models (BFS on N entity cones): M state
  models, K states witnessed, J use cases that never run` to stdout. On the samples, Refund
  in `unwitnessed_state` warns (its guards never hold together), and AddLine in
  `min_card_met` warns in `check` only: at one instance an Order exists only with its one
  OrderLine slot taken. clinic-ops CollectCopay runs.
- Reachability witnesses. `states --format json` gives each pattern a `witness`: a
  shortest path from the start to the first state that holds the pattern, with each
  step's use case, bound instances, changes, and sites. `check` prints a `NoWitness` once,
  with each `transitions` arm or creation that would enter the state and its site. A cone
  that stops at a cap, or a `--buc` run, leaves its unwitnessed states undecided and
  lists them under `not checked:` with the cap or the scope. The witness logic is
  `state_model_findings`, a pure function of the system and a cone's `Graph`. New sample
  `unwitnessed_state.rdra`: `check` and `verify` fail on `Order.status = refunded`, and
  TLC passes.
- Logical data layer (phase 5). One `ForeignKey` fact per key-side `relate` feeds DBML,
  JSON Schema, the entity CSV, `list --kind entity`, the ER diagrams, the transaction
  graph, and the lifecycle owner variables. New relate syntax: `.role(x)` names a key,
  `.key(cols)` adopts columns the child declares, and a composite parent `@pk` yields a
  multi-column key (`Ref: Stock.(bin_site, bin_shelf) > Bin.(site, shelf)`).
  `.along(A, B).by(role)` picks the key a constraint follows. A child-side range
  (`1..*:1`, `1..1:1`) states a minimum, and `fmt` prints the card as written. New
  diagnostics: `DuplicateRelateRole`, `AmbiguousOwnerLink`, `UnknownOwnerRole`,
  `ByWithoutAlong`, `KeyArity`, `KeyColumnUndefined`, `KeyTypeMismatch`,
  `KeyColumnShared`, `KeyOptionOnManyToMany`, `UnknownRefAction`, `MinCardOutOfRange`,
  `MinCardOnParentSide`, `MinCardOnManyToMany`. See the `relate` section of the
  [language reference](docs/language-reference.md#relate-and-fk-generation).
- The lifecycle checks the new keys: `Unique_<Child>_<role>` for a 1:1,
  `MinCard_<Child>_<role>` for a minimum of one child, and `Check_<Entity>_<column>_<n>`
  for each `@check`, in BFS and in the TLA+ export. A pre-existing child's owner starts
  linked (`Any` under an N:1 key, `Identity` under a 1:1 or a `1..*` key). New state
  diagnostics: `PreExistingChildOfCreatedParent` (warning), `MinCardOfPreExistingParent`
  (warning), `MinCardNeedsCreate` (info), `DerivedColumnRead` (error). JSON Schema and
  the ER diagrams show a minimum of one child: `x-rdra-ish-fk-min-children`, and a
  one-or-more child end.
- Formal-verification samples `one_to_one_shared`, `min_card_unmet`, `min_card_met`,
  `check_unmet`, and `check_met`. CI expects a TLC counterexample for `one_to_one_shared`,
  `min_card_unmet`, and `check_unmet`, and a pass for `min_card_met` and `check_met`.
- The test `key_facts` walks every `samples.txt` root: each key-side `relate` yields one
  fact, no DBML ref is unresolved, DBML, JSON Schema, CSV, ER, transaction edges, and
  owner variables agree, DBML and JSON Schema export, and each `@check` has one `Check_*`
  invariant.
- `scripts/sample-artifacts.tsv` lists every committed `out/` file of `ec-site`,
  `clinic-ops`, `personal-info`, `step-6-business-rules`, and `api-contract` with the
  command that writes it, and `scripts/check-sample-artifacts.sh` regenerates all of
  them. `scripts/data-diff.sh LABEL` snapshots the DBML, JSON Schema, and entity CSV of
  every sample so two builds compare with `diff -r`.
- The 15 不整合 columns of the RDRA definition sheet are lint rules, held as one table
  (`RDRA_RULES` in `rdra_rules.rs`) with a witness model per row. The four "unconnected"
  columns are new `lint` warnings: `rdra-actor-no-buc`, `rdra-extsystem-no-buc`,
  `rdra-entity-no-buc`, `rdra-condition-no-buc`. rdra-ish adds `rdra-variation-no-buc`,
  `rdra-timer-no-buc`, and `rdra-transition-uc-no-buc` (a use case that `transitions` names
  must be in a BUC). The 11 "undefined" columns stay `check` errors and the table names the
  diagnostic for each. `orphan-node` no longer reports the kinds a rule owns, so one
  element draws one finding. `docs/rdra-ish-interpretation.md` maps each column to its rule
  id. The `ec-site` sample connects `ShippingSvc` through a new `EvOrderShipped` event, and every sample passes every rule.
- `condition Id "Label"` is an RDRA 条件, the combination of variations and a state
  model. `combines(Condition, Variation | Entity.column)` links it for traceability (the
  column must be a lifecycle column some `transitions` moves). `holds(Condition, cmp,
  ...)` gives it a body, an implicit conjunction of entity-qualified comparisons; the
  links are then derived from the columns the body names, and `combines` on the same
  condition is an error. `applies_to` now takes a condition as well as an `nfr`. New
  diagnostics: `ConditionCombinesWithBody`, `ConditionSecondBody`,
  `ConditionCombinesAttribute`, `AmbiguousCombinesTarget`; body values report
  `InvalidVariationValue` / `InvalidEnumVariant`. New lint `condition-no-rdra-anchor`.
  `list --kind condition` shows the body and the derived links, the RDRA diagram draws
  conditions in the system layer with edges to their variation, state model, and use
  cases (a `--buc` view includes the conditions applied to its use cases). A body
  guards the use cases it applies to (see the lifecycle layer below). The
  clinic-ops sample gains `CopayDue` (traceability only) and `InsuredVisit` (with a body).
- The `rdra` diagram now lists `variation` nodes, which it already placed in
  the system layer but never drew.
- `variation Id "Label" { value "Label"? ... }` declares the values an actor chooses
  from (RDRA バリエーション). A column typed by its id (`method: PaymentMethod`) is an
  attribute, not a lifecycle: `states` gives it no axis and no unreachable-variant
  warnings, `transitions` rejects it, and `export --kind dbml` emits one `Enum` per
  variation shared by every column typed by it. JSON Schema and OpenAPI list its values
  as `enum`; ER diagrams and `csv` / `list --kind entity` show the variation id as the
  column type. `list --kind variation` lists them. The TLA+ export gives a variation
  column a variable only when a `sets`, constraint, `after` assertion, or `property`
  names it, with a free-choice `Init` over every value. New diagnostics:
  `UnknownColumnType`, `InvalidVariationValue` (`@default` and `sets` values).
- Lint `enum-attribute` warns on an inline `Enum` column that no `transitions` and no
  `sets` moves; the hint is to type it by a variation. The clinic-ops, ec-site and
  personal-info samples now type their attribute columns by variations
  (`PaymentMethod`, `ConsentType`, `OrderType`, `MessageChannel`, `AuditSeverity`,
  `CardBrand`), so `states` no longer reports their unchosen values unreachable.
- `export --kind tla` / `verify --backend tlc` accept `--instance-count` (default
  2) and `--int-range-max` (default 5). The `.tla` header comment and the `verify`
  output state the bounds. `--int-range-max 0` is rejected;
  `--instance-count 1` warns that singleton ids cannot distinguish instances.
- `relate(A, B, N:M).via(Junction)` — many-to-many with an explicit junction
  entity; auto-generates both FK columns on the junction and a composite unique
  on the FK pair when missing. Bare `N:M` is an error. Also synthesizes `N:1`
  edges `Junction→A` / `Junction→B` so TLA owner links, ER, and `.along(A,
  Junction, B)` see the path. Self N:M and `.via` equal to an endpoint are
  errors; unresolved `.via` does not also emit bare-`N:M` `NMRelation`.
- OpenAPI export: `{path}` parameters, unknown `auth` as `apiKey` +
  `x-rdra-ish-auth-scheme`, and `x-rdra-ish-requires-permission` from
  `requires_permission(Api, Permission)`.
- Lint `flow-cycle` for `precedes`/`branches` cycles; empty models score
  `coverage-score` 0 with missing-stage penalties (−8 each).
- `states --format typescript` accepts alias `type-script`; `--entity` prints a
  stderr note when other entities still have Error-severity diagnostics.
- TLA owner links keep every `(child, parent)` pair (junction with two parents
  uses `{Child}_{Parent}_owner`); owner-only entities still get `*_Ids`.
- Multi-hop `.along` adds binders for intermediate entities and warns instead of
  silently dropping the link filter.
- Import scopes keep same-id bindings of different kinds (e.g. `event Capture` +
  `usecase Capture`); `kind::Id` resolves across modules. CI runs `check` on
  sample models including `samples/ec-site`.
- Date / DateTime column-vs-column comparisons are Int arithmetic in `states` and in
  the TLA+ export.
- `check --strict` promotes permission/access gaps to errors; `check` always
  notes outstanding temporal properties.
- OpenAPI emits `oneOf` (+ `x-rdra-ish-ambiguous-status`) for multiple
  `response` / `error_response` DTOs.
- The lifecycle layer, `crates/rdra-ish-core/src/lifecycle/`: existence states (`absent`,
  `present`, `deleted`), one atomic action per use case per transaction group, owner
  links from `relate`, a clock for `now`, and constraints as invariants over the present
  instances. [docs/state-derivation.md](docs/state-derivation.md) describes it.
- Each `states` view and each constraint verdict is explored on its exact cone of influence,
  the smallest set of variables the target reads. The cone's reachable states equal the
  whole system's projected onto it, which a test checks on `ec-site`, `personal-info`, and
  the formal-verification samples. `verify` runs TLC per cone in parallel, so clinic-ops
  finishes where a whole-model run did not.
- The test `engine_equivalence` compares BFS and TLC on every cone of every sample, at 1
  and 2 instances: the reached and initial states, the edge sets `(from, to, use case)`
  from TLC's `-dump dot,actionlabels`, the witness, never-runs, and deadlock findings by
  name, and the verdict of each invariant and `after` assertion; every TLC violation trace
  must replay through the BFS step relation. A cone over 200,000 BFS states at 2 instances
  is compared at 1 instance only and must be listed in `VERIFY_FALLBACK` (8 clinic-ops
  cones). The CI `formal-verify` job runs it in release with `RDRA_REQUIRE_TLC=1`. `scripts/engine-diff.sh` snapshots
  `states`, the TLA text, and `verify` per sample.
- `.optional()` on a `relate` is honoured: the owner may stay `null`, and creating the
  child leaves it unlinked.
- `applies_to(Condition, UseCase)` with a `holds` body, or `applies_to(Condition, Api)` for
  each use case that invokes the API, is a guard in `states`, `check`, `export --kind tla`,
  and `verify`. A comparison on a created entity constrains the creation. The `verify`
  notice `body stored, not yet checked` is gone.
- A use case whose writes form k > 1 transaction groups is k actions `<UC>_1..k` that
  interleave freely, and `after(UC).assert` holds after each step. No existing sample
  splits; `cross_order_payment_split.rdra` (`Pay` through two APIs) is the counterexample
  that CI expects.

### Fixed

- On Windows, every diagnostic site, `check` counterexample step, and import cycle named
  the file by its verbatim path (`\\?\C:\...\order.rdra`), because the canonical path came
  from `std::fs::canonicalize`. Paths are now resolved with `dunce`, so Windows users see
  `C:\...\order.rdra`; Linux and macOS output is unchanged. A clippy `disallowed-methods`
  rule keeps `std::fs::canonicalize` out of the workspace, and
  `cargo test --workspace` passes on Windows.
- `fmt` deleted every `//` and `/* */` comment, and `fmt --write` wrote the file back
  without them, because the lexer skipped comments before the formatter saw the source.
  The lexer now keeps each comment with its span, and `fmt` prints it where it was: a
  comment after code stays at the end of that line, and a comment on its own line stays
  above the item, column, or variation value that follows it, with a blank line after it
  kept between items. A comment between the metadata lines of an element or inside a
  wrapped predicate call moves to its own line above that element. A second `fmt` changes
  nothing. All 437 comments in the `.rdra` files under `samples/` and `skills/` survive.
- A use case that never runs because, once its guards hold, the instance bound leaves no
  free slot for an entity it creates now says so (`needs: a free Payment slot within the
  instance bound`). Before, it listed a guard that failed only in the states where a slot
  was still free.
- 91 of the 126 committed `out/` files under `ec-site`, `clinic-ops`, and `personal-info`
  no longer matched what the generator prints, because no CI step regenerated them. They
  are regenerated, and `check-sample-artifacts.sh` now covers them.
- `check` dropped the verdicts of the constraints that an entity without state columns
  binds, because its view returned before they were added. It now reports them.
- `MinCardNeedsCreate` fired for a use case that creates a parent and updates an existing
  child, although the action links that child and the minimum holds.
- A use case that creates a parent no longer takes an already-linked child from its
  parent when the key is `.optional()`. The action links the child only while it is
  unlinked. A mandatory key still moves the child.
- `diagram --kind er` refused on lifecycle errors while `export --kind mermaid-er` did
  not. Both now draw the data layer.
- A bad equality value in a multi-entity constraint (`forbidden(A, B, A.status == gone,
  ...)`) reported the same mistake two or three times, once of them as a missing entity
  qualifier on the value. It now reports it once.
- `export --kind tla` works on `samples/api-contract` (the generated `TypeOK` referred to
  an undefined name) and on `samples/clinic-ops` (it ended in `TLA_FATAL:init_pending_fallback`).
- `clinic-ops` Charge and Claim no longer form a creation cycle: a charge's claim is
  `.optional()`, because `GenerateClaimApi` creates the claim after the charges exist.
- State diagrams draw the `[*]` start edges from the creation status of the transition
  system. `clinic-ops` Appointment and `personal-info` UserAccount gain start edges they lacked.
- `verify -o <relative dir>` no longer breaks TLC's temporary directory.
- `verify` without `-o` deleted its spec dir before it printed the paths into it. A failed
  run now keeps the dir and ends with `specs: <dir> (kept because a check failed)`; a
  passing run still deletes it. With `-o`, a failed run ends with `specs: <dir>`.

### Changed

- `diagram` of every kind but `state` draws a model whose lifecycle has errors, with one
  stderr note, as `--kind er` already did; before, `rdra` and `event` refused to write.
  Those kinds draw declared facts only. `--kind state` reads each state model's start states from the
  lifecycle and still refuses. The note now ends `this output does not read the
  lifecycle` (was `the data layer does not depend on them`) for every output that prints
  it.
- `scripts/check-sample-artifacts.sh` also checks the documents that embed the
  artifacts. Every `samples/incremental-order` step artifact is in
  `scripts/sample-artifacts.tsv`; `scripts/embed-sample-artifacts.py` copies each into the
  block under its `<!-- embed: <path> -->` line in the step `design.md` files and
  `docs/diagram-sample-review.md`, and fails when a command those documents print is not
  the manifest row for its `--out`. The script then runs
  `scripts/gen-clinic-ops-design-sample.py`, and a diff in any of these documents fails
  it. The step 0-5 `sequence_buc_store_restock.mmd` files are gone.
- CI checks and verifies every `samples.txt` root, clinic-ops included, in one
  `formal-verify` step that runs `scripts/verify-samples.sh` on the release binary
  (`timeout-minutes: 5`, job `timeout-minutes: 15`). It replaces the `check` job's sample
  loop and the five per-sample `verify` steps (the pass list, the counterexample loop, and
  the `unwitnessed_state`, `deadlock`, and `partial_scope` steps). `engine_equivalence`
  runs with `cargo test --release`: the debug build took 315 s on the runner, over its
  300 s budget. The Linux dev shell adds GNU `time` for the script.
- `samples/clinic-ops` now models Japanese hospital outpatient operations, each business
  rule cited to a primary source in a `//` comment. Payment moves after the consultation into
  a new `BucVisitPayment` (会計計算入力, 呼出, 窓口 or 自動精算機, 領収証), so `CollectCopay`,
  `CopayDue`, and `InsuredVisit` are gone. `Claim` becomes `ClaimStatement` (レセプト) with
  返戻, 査定, 再請求, 再審査請求, and 保留 states and monthly timers. `EligibilityService`,
  `PharmacyNetwork`, and `LabSystem` become `OnlineEligibilitySystem`, `EPrescriptionService`,
  and `OutsourcedLabSystem`, with `InsurancePharmacy` and `ClaimsReviewOrganization` added.
  `FrontDesk` and `BillingSpecialist` become `ReceptionClerk`, `AccountsClerk`, and
  `ClaimsClerk`, with `MedicalClerk` and `Pharmacist` added. The largest `verify` BFS cone
  drops from 1,707,212 states (`AccountBalance`) to 969,167 (`Charge`).
- `check` prints each violated constraint or `after` assertion once, with a shortest
  counterexample in model terms: the rule's `path:line:col`, then one line per step with
  the use case, its bound instances (`Place [Order#1, Payment#1]`), and its declaration
  site, and under each step the values it changed with the site of the `transitions` arm
  or `sets` that wrote them. A multi-entity rule used to print once per entity it binds.
  When the check's cone does not count an entity's slots and the trace creates more of
  them than the instance bound, a `note:` says the whole model may not reach it. `states`
  and the generator gates report one violation per rule instead of up to 16.
- `verify` prints each TLC counterexample of an invariant or `after` assertion in model
  terms, through the renderer `check` uses, before TLC's `violated:` line and raw trace.
  It decodes TLC's states and replays them through the step relation BFS uses, and the
  violation message comes from the same code as in `check`; only the header adds
  `from TLC`. A step that replays to no move fails closed: `verify` says BFS and TLC
  disagree and prints the raw trace. Temporal counterexamples stay raw.
- `verify` runs each cone's TLC with `-continue`, so every violated check of a cone prints
  its own counterexample, and the state count on a failing cone's line is the whole cone.
  Each cone JVM gets `-Xmx1g` and the temporal run `-Xmx2g`. `RDRA_TLC_HEAP` (such as
  `4g`) replaces both, and a `-Xmx` in your own `JAVA_TOOL_OPTIONS` wins over either. A
  run that runs out of memory is a `tool_error` whose message names both settings.
- Language reference separates reserved kinds and unsupported/limited topics;
  UC `precondition`/`postcondition`/`guard` are documented as review metadata
  only (use `after.assert` for machine-checked posts).
- Bare `relate(..., N:M)` without `.via` is an error (was a warning).
- `coverage-score` no longer rates empty models as 100; stage-readiness gaps
  reduce the score; finding penalties are size-normalized (`×25/elements`).
- `lint` no longer reports `orphan-node` or `naming-id` on derived state nodes:
  a transition now counts as a connection for the states it joins, and state ids
  (`{Entity}_{variant}`) are tool-generated, so the naming rule skips them.
## v0.2.0 - 2026-07-20

### Breaking

- Conditions use comparison expressions only: `col == val`, `stock < selling`
  (no tuples or flat `col, val` pairs).
- Transitions require an enum column: `transitions(Entity.col, Event, from -> to)`.
  Global `state` labels are no longer used as transition endpoints.
- Cross-entity rules use multi-entity `forbidden(...)` / `invariant(...)` (with
  optional `.along(...)`); `cross_*` and `forbidden_when` surface forms are removed.
  Quantifiers are `when(...).none/has(...)`.
- `relate(..., N:1)` cardinality is unquoted. Temporal connectives prefer
  `and` / `or` / `not` (`/\` `\/` `~` remain as aliases).
- PostgreSQL type names are rejected in `sets`; use `present` for nullable non-null.

### Added

- `rdra-ish export --kind tla` and `rdra-ish verify --backend tlc` for TLA+/TLC.
  Export writes both `.tla` and `.cfg`. Coverage includes Int / Money / Decimal /
  `now` arithmetic axes, multi-entity `forbidden`/`invariant` (with `.along` /
  `*_owner`), `when(...).none/has`, `after(...).assert` equality and comparison
  postconditions, and multi-instance temporal quantifiers
  (`[](\A…)`, `\A i: <>…`, `\A i: (p ~> q)`).
- `property` label string is optional (`property StockOk always(...)`).
- Skill `rdra-ish-verify` for TLA+/TLC formal verification workflow (when to use
  TLA vs `states`, DSL surface, export/verify, bundled `samples/*.rdra`).
  Install via `npx skills` / `gh skill`; see `skills/README.md`.
- All skills declare `license: MIT` for Agent Skills / `gh skill publish` validation.

### Fixed

- Fail-closed validation: empty `Enum()`, lexer junk, unknown predicates / wrong
  arity, duplicate columns, missing input paths, and generator commands that
  previously succeeded on invalid models.
- Parse errors print human-readable “unexpected …; expected …” messages (no
  chumsky Debug dumps); `N:M` / temporal hints match the current surface;
  `value_object` is accepted alongside `valueobject`.
- Language-ref multi-entity `invariant` examples are valid; `N:M` is documented
  as unsupported (use an intermediate entity); Stage 5 no longer requires
  standalone `state` declarations; `condition`/`variation` marked reserved.
- User-facing multi-entity state diagnostics say “multi-entity” (ids may still
  be `Cross*`); OpenAPI lint warns when APIs lack both method and path;
  README learning path leads with incremental modeling.
- TLA `.cfg` sets `CHECK_DEADLOCK FALSE` so terminal lifecycle states are not
  reported as TLC deadlocks; CI TLC smoke-check accepts `-help` non-zero exit.
  Multi-instance exports always `EXTENDS Integers` for `1..InstanceCount`.
- Import scopes honor `as` aliases, selective imports, and namespaced refs;
  same id may exist in different modules when referenced via aliases.
  Closed scope is per-file (siblings without `import` stay open-world);
  unknown modules, duplicate module paths, and conflicting `import` All
  bindings are errors; module-scoped resolution no longer falls back to
  another module's unique match.
- Formal-verify CI exports `PATH` in the TLC install step and requires
  TLC-native fingerprints (`tlc_result: ok` / `tlc_result: counterexample`).
- Duplicate `import … as` aliases are errors; Init prefers the first Enum
  variant when no `states`/`@default` seed exists.
- FV docs/skills align with unconstrained Assign/TickNow and `now_coupon`
  as an expected TLC fail; cli-reference documents fail-closed generators;
  language-reference documents composite `@pk` FK limits.
- `after.assert` exports as independent `[][action => post]_vars` properties
  (no primed injection into SpecActions); stuttering-only Next is fatal;
  TLA obligation failures use `[TLA_FATAL:…]` tags only (legacy substring
  matching removed); multi-post asserts fold to `Act => (p1 /\ p2)`.
- Init `"pending"` last-resort is `[TLA_FATAL:init_pending_fallback]` unless
  `pending` is a declared Enum variant; `diagram --node-kind`/`--edge-kind`
  reject unknown kinds; `scripts/install-tlc.sh` verifies tla2tools.jar SHA256.
- `diagram --kind diff` fail-closes on semantic errors in `--diff-base`.
- TLA+: unique action names for multi-edge events; unresolved/dropped properties
  and contradictory `after.assert` fail export/verify; `now` Safety is not baked
  into `Assign`/`TickNow`; sets-only entities emit actions.
- `states` exits non-zero when output contains `[error]`.
- Composite `@pk(a,b)` recorded on the entity; duplicate API method+path rejected.
- FV samples: `now_coupon` is an expected TLC counterexample (Safety is checked,
  not enforced by Next).

### Changed

- Formal-verification docs and skills use multi-entity `forbidden`/`invariant` surface
  names (diagnostic ids may still say `Cross*`). Int/`now` are documented as a separate
  TLC layer from BFS comparison propositions. Docs/skills point to `export --kind tla`
  for quantifiers, temporal `property`, and relation-scoped `.along`. Sibling skills
  route deep FV work to `rdra-ish-verify`. FV sample `.rdra` files are canonical under
  `skills/rdra-ish-verify/samples/` with repo path symlinks for tests. Samples table
  records TLC pass/fail intent; order snapshot tracks the skill sample.
- CI runs TLC (`formal-verify` job) against pass/fail FV samples.

## v0.1.7 - 2026-06-23

### Added

- Added typed semantic-model representations for state transitions, concept-to-entity
  mappings, and parsed predicates (`StateTransition`, `EntityLifecycle`,
  `ConceptualRef` / `ConceptMapping`, `TypedPredicate`).
- Added `EntityStateVariant` derivation for reachable lifecycle states as
  discriminated unions.
- Added TypeScript state-union export via `rdra-ish states --format typescript`
  and `rdra-ish export --kind typescript-states`.

### Changed

- Updated GitHub Actions workflows to Node.js 24.
- Added manual `workflow_dispatch` trigger for PyPI publishing.

## v0.1.6 - 2026-06-16

<!-- derived-from ./docs/language-reference.md#relationship-predicates -->
<!-- derived-from ./docs/cli-reference.md#export -->
<!-- derived-from ./docs/state-derivation.md#diagnostics -->

### Added

- Added first-class business-flow modeling with `flow`, `step`, `precedes`,
  `branches`, `excepts`, `repeats`, and `covers`.
- Added richer requirement, ADR, NFR, quality, constraint, conceptual-model,
  screen-field, DTO, and API contract vocabulary.
- Added data-modeling annotations for indexes, composite constraints, checks,
  FK optionality/actions, soft delete, history, tenant scope, and derived columns.
- Added OpenAPI, AsyncAPI, DBML, JSON Schema, Mermaid ER, and PlantUML ER exports.
- Added diagram filtering, view presets, diff diagrams, and description rendering.
- Added `rdra-ish lint` and `rdra-ish fmt` for model readiness and formatting.

### Changed

- System ownership can now be declared with `owns(System, Entity)` and compared
  against API-derived ownership diagnostics.
- Relation-scoped `.along(...)` cross constraints now evaluate representative
  operation-linked cases instead of always falling back to global cross-product
  behavior.
- Skill definitions under `skills/` now guide modeling with the expanded DSL
  vocabulary and release/export review paths.

### Breaking Changes

<!-- derived-from ./docs/language-reference.md#file-structure-and-comments -->

- Line comments in `.rdra` files use `//`.
- Legacy `#` line comments are not accepted by the parser. Existing models that used
  `#` comments must migrate those lines to `//`.

### Migration: `#` Comments to `//`

Use a mechanical line-comment replacement for `.rdra` sources:

```sh
find path/to/model -name '*.rdra' -exec perl -pi -e 's/^(\s*)#/$1\/\//' {} +
```

Review the result if your model uses `#` inside string literals or external snippets.
Block comments remain available as `/* ... */`.
