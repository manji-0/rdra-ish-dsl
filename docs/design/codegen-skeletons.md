# Skeletons: the service layer around the generated core

<!-- derived-from ../codegen.md#transition-functions-dispatchers-and-contracts -->
<!-- constrained-by ../codegen.md#what-a-conformance-run-shows -->
<!-- constrained-by ./code-check.md -->

Status: built for TypeScript, Rust and Go, experimental. `skeletons` in a `[code.<lang>]`
table turns it on; the reference is [The skeletons](../cli-reference.md#the-skeletons).

## The problem

The contracts say what a use case takes and returns. Around each transition function a service
still wrote the same steps: begin a transaction, load the rows by id, load the related rows a
condition ranges over, check the states, call the function, store each written row only where
it still is what the function read, store the events and the run marks, and commit or roll
back. All of it follows from the model, and each step is a place to get it wrong.

What does not follow from the model is small. Of the 370 use cases that write in the samples,
243 leave no value open. The other 127 need values: an id, an amount, a time.

## The split

| Written by | What |
|---|---|
| `codegen`, on every run | `execute<Action>` for each action, in the domain file: the steps above. The interfaces it calls: `Db`, `Stores`, and a `<Entity>Store` per entity. The conformance port over them (`servicePort`), and a check of the stores by themselves (`checkStores`). |
| You, once | A **values function** per action that leaves something open: it gets the rows as loaded and the stores of the transaction, and returns the open values or an error of your own. |
| You, once | A **store** per entity, the run store where a use case is split, and `db`, which runs a transaction. |

An action the model decides whole has no file. The service calls `executeCancel(db, args)`, with
`allow` where it has a rule of its own on the rows the action loads.

The id of a new row is a value the values function may leave out: the entity's store then numbers
it (`nextId`), in the same transaction. Where ids are all an action leaves open, its file is
complete as `codegen` writes it, and is there for a refusal or an id of your own.

A store has only the operations some use case calls, besides `load`, `all` and `insert`: a
lookup by a column exists because a condition ranges over the rows linked by it. `read` loads a row
the use case neither writes, deletes nor marks, so that a store can hold it by a weaker lock than
`load` does. A store may leave it out, and `load` runs instead: a default method in Rust, an optional
member in TypeScript, an optional method the generated code looks for in Go. `hold` keeps rows from
being added below a row, and is optional in the same way: without it nothing runs, which is right where
transactions are serializable or run one at a time. A write
names the state the row must still be in, so a store that ignores it is a lost update, which
the interleaved traces find.

## The choices

- **Every action loads its rows in one order**, a parent before its children, whatever order its
  function takes them in. Two calls that lock the same rows then wait for each other in turn, and
  do not deadlock over them.
- **Locks keep the conditions, not the isolation level.** The generated PostgreSQL stores run at
  `READ COMMITTED`, the server's default. `SERIALIZABLE` protects only transactions that all run at it,
  and needs every caller to retry: 480 orders of 3 products from 8 connections took about 650
  retries, and none with locks. The model says which rows a condition reads, so the stores can lock
  them. A lock on the rows found does not stop a new one, so an action also holds the parent of a list
  that a new row could make a condition false for: `.none`, `.all`, an upper bound, a derived value.
  `.has` needs no more than the row it found. An action that writes a row of such a list holds the parent
  as well, since two of them would otherwise lock a row each and wait for the other's. Every list
  of the samples is found by its parent's key; a list that is not locks its table.
- **An inserted id is looked up among the deleted ones twice.** The insert waits for a call that is
  deleting the row of its id, and at `READ COMMITTED` still sees the deleted ids as they were before the
  wait. The second look, a statement of its own, sees the new one.
- **A key over several columns may name a new row after a delete.** The model creates no row twice, but
  the traces and `--pbt` take such a key for a fact that may hold again. A store finds run marks and
  events by the key, so the new row takes the deleted one's. Refusing the key while one is left would
  refuse it for good, since events are never removed, and the check leaves such a call open.
- **Skeletons are files you own, one per action or entity.** `codegen --code` writes a file
  where there is none and never touches one that is there. The alternative, marked regions
  inside a generated file, makes every regeneration a merge.
- **What the model decides stays in the generated file.** A changed condition, a new state or
  another related row changes `execute<Action>` and no file of yours. A new open value or
  column changes a type, and the compiler names the function to change. In Go a struct literal
  with a missing field compiles, so the values are made by `New<Action>Values(..)`, whose
  argument list the compiler checks.
- **An unwritten function fails with one name the check knows** (`unwritten(..)`,
  `unimplemented!("rdra-ish unimplemented port")`, `ErrUnimplemented`), so a service builds from the
  first day, and `check --code` lists what is left.
- **A values function runs in the transaction, after the rows are loaded.** It may refuse the
  call with its own error, and it may read through the stores. It is not told whether the
  use case will pass: the transition function decides that, on the values it returns.
- **A service's own refusal has one place per action.** It is the values function, or `allow`
  where there is none. Both get the same context, and run between the load and the transition
  function. A check before `execute<Action>` would read the row in another transaction. Rust has
  `execute_<action>_if` beside `execute_<action>`, since an optional closure leaves its error
  type open.
- **The store numbers rows, not a function on `Db`.** A sequence, an identity column and a UUID are
  each a table's own choice, and the store is typed by the entity's id. In Go the constructor
  leaves such a field out, since it is a pointer that may stay nil. A time is not filled in the
  same way: the model does not say which of a use case's times is the clock's.
- **A call of several rows is one values function.** `creates(UC, Child).many()` adds a list to the
  values of `UC`, one entry per further row, and no second function: the caller has the whole order
  in hand. The first row stays among the other values, so the type says a call gives at least one.
  Each row goes through the transition function of the added step, so what the model says of one
  row, such as that two differ, is checked for each.
- **A generated store is a file like the domain code.** With `stores`, `stores.*` is written on every
  run and `check --code` compares it, so a new column needs no edit. `db` stays yours: the driver, the
  pool and the retries are choices of the service. Every statement passes and reads text, cast in the
  statement itself, so the three languages share the SQL and no driver's type mapping is involved.
- **The stores are checked by themselves.** The traces call the stores through the use cases,
  and pass a lookup that finds nothing where no trace depends on the row it lost. So the probe
  also stores, reads, looks up, updates and deletes a few rows of each entity directly, compares,
  and asks for a new id, which no row may have or have had.

## What a model change does to the files

| Change | Your files |
|---|---|
| A condition, a target state, a link between rows | None |
| A new column the caller gives | The values function of each use case that writes it, and the store |
| A new column the model decides | The store, when it lists its columns |
| A new use case that leaves something open | One new file, written by `codegen --code` |
| A new entity | One new store, and one line in `db` |
| A renamed or removed use case | A left-over file, which `check --code` names |

## Limits

- **A row deleted between two steps of a split use case.** `execute<Action>` loads the rows its
  transition function takes. Where an earlier step deleted a row a later step only names, the
  later step finds no row and answers `NotFound`; the model allows the step. The conformance run
  reports it as a difference on the first trace that does so.
- **All rows of an entity.** A condition over rows no key links to the use case's own loads every
  row through `all`.
- **Every use case is one transaction on one database.** A call to another system goes before or
  after `execute<Action>`, or through the events it stores.
- **Reads are not covered.** Screens and lists query the database as they like.
- **The store check uses the column types, not the database's own rules.** It stores rows without
  their parents, so the test database keeps foreign key checks off. It reads back every column of
  a row, and cannot show that a column has the type you want.
- **The Go probe is a `_test.go` in the skeletons' directory**, unless `service` names another
  package: Go's test imports the service's package.
- `adapter` and `skeletons` exclude each other: the skeletons are written against the domain code.

## How it is tested

`crates/rdra-ish-cli/tests/codegen_skeletons.rs` writes the skeletons of one model, compiles them
as written, fills them in over a store in memory in each language, and runs `check --code=run`.
Three planted faults must fail it: an update that ignores the state its row is in, by the traces,
and a lookup that returns nothing and a new id that a row has, by the store check alone. The stores in
memory pass as written there. With `value_tests` a test filled in there fails on a wrong value that
`check --code=run` passes. `codegen_stores.rs` does the same on PostgreSQL and SQLite with the real
drivers, which CI's `sql-stores` job fetches, and runs calls at the same time over the exported schema.
On PostgreSQL it also begins one call while another holds its transaction open (`races.rdra`): one that
changes a row the first only read, one that adds a row the first found absent, and one that takes the
id of a row the first deletes. With the locks before this design at `READ COMMITTED`, all three got through.
