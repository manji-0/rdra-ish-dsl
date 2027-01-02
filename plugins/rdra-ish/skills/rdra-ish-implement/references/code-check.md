# `check --code`

<!-- derived-from ../../../docs/cli-reference.md#check---code -->

`check --code` asks whether the service has what the model requires. It parses no service
code: it generates every file of the `[code.<lang>]` tables again and compares, and at
`build` and `run` it reads the compiler. It runs after the model check, and checks nothing
on a model that fails it.

| Level | Checks | Runs |
|---|---|---|
| `fresh` (default) | Each generated file is what the model generates now | Nothing |
| `build` | `fresh`, then the probe compiles, the `dto` file too, and in TypeScript every skeleton | Rust `cargo check --test <probe>`; TypeScript `tsc --noEmit -p tsconfig.rdra.json`; Go `go test -run ^$` |
| `run` | `build`, then the conformance test passes | Rust `cargo test --test <probe> -- rdra_conformance`; TypeScript `node <probe>`; Go `go test -run ^TestRdraConformance$` |

A passing run prints one `ok:` line per file on stderr and ends with
`OK: code: what the model requires, at --code=<level>` on stdout.

At `run`, a coverage statement per table comes before that line: the bound (rows created per
entity, the Int range), whether the BFS behind the traces completed or stopped at its cap,
the patterns run and refused (a pattern is a call with the values it reads and writes), the refused calls tried, and the assumptions H1 to H5. A pass is
**bounded conformance**, never equivalence: the safety rules the model verified over tracked
columns hold for runs through the port, within that bound, if the service answers from the
tracked columns alone (H1), what a call does depends on the cells the model has it read and write (H2), seed and snapshot reach the
real store (H3), every write goes through the port (H4), and the rules read tracked columns
only (H5). Say so when you report a pass.

A use case whose BFS stopped at its cap has no refused call on an existing row, so a service
that runs a call the model refuses passes. `run` then prints `warning[CodeCoverageIncomplete]` and still exits 0; raise
`conformance_states` in the table and run `codegen --code` again, or pass `--deny-incomplete`
in CI to fail on it.

After a passing run, the self-check runs the run command again on one mutant trace of each of
four kinds, plus one `guard-removed` mutant per condition that rejects a call, each wrong at
one row (`self-check: <k> of <n> mutant traces failed at their changed row`). A
`CodeMutantSurvived` error means one passed. When the absent-row mutant passes, make the
service look rows up by the id it is given. For any other kind, make the run command run
the probe's test on the file `RDRA_ISH_TRACES` names and fail when that test fails.

TypeScript and Rust, experimental: with `pbt = "<file>"` in `[code.ts]` or `[code.rust]` (a
`.rs` file under the crate's `tests/`; the table also needs `module` and `new`), `codegen
--code` also writes a model-based property test, and `check model --code=run` runs it after
the self-check (`--no-pbt` skips it): 200 generated cases (`pbt_cases` in the table, or
`--pbt=N`) at two rows per entity, seed 0 (`pbt_seed`, or `--pbt-seed`), which show
faults the traces at one row created per entity cannot, such as a write keyed by the parent
instead of the row, an update lost on a second row, or a wrong value in a column no rule reads. The project needs fast-check (4.11 or later, or 5) where the file resolves it; a Rust crate needs
`cargo add --dev proptest@1 proptest-state-machine@0.9`. A pass adds a
`pbt:` line to the statement. A failing case is replayed through the model, and stderr gets
the case with the `rdra-ish codegen model --replay -` command that replays it.

Go, experimental: with `pbt = "<file>_test.go"` in `[code.go]`, in the directory of `probe`,
`codegen --code` writes the same test for `pgregory.net/rapid`, behind the build tag
`rdra_pbt`, and `check model --code=run` runs it with `go test -tags rdra_pbt`. The
service's module needs rapid: `go get pgregory.net/rapid@v1.3.0` (Go 1.25 or later).

## Findings

The compiler's whole output prints first. A build error then maps back to a use case: by the
probe line it is on, by the method, contract, or generated function it names (Go `RunPay`),
or, for a wrong number of arguments, by the generated function its line calls. One block per
use case and kind:

```text
error[CodeMissingUseCase_Ship]: use case Ship has no implementation in svc::service::Service
  model: model/order.rdra:22:1  usecase Ship "Ship"
  code:  src/service.rs:70:26  E0277: the trait bound `Service: ShipUseCase` is not satisfied
  fix:   impl ShipUseCase for svc::service::Service (prepare_ship, commit_ship)
FAIL: code: 1 error(s) at --code=build
```

| Finding | Cause | Fix |
|---|---|---|
| A file `is not what codegen generates`, with `file edited`, `model changed`, or `generator changed` | The file was edited, the model changed, or rdra-ish changed | `rdra-ish codegen model --code`; move hand-written code out of the file |
| `CodeMissingUseCase_<UC>` | The service does not implement the contract | Implement `<UC>UseCase` |
| `CodeIncomplete_<UC>` | Some methods are missing | Add the methods the `fix:` line names |
| `CodeSignature_<UC>` | A method takes or returns other types | Match the contract's signature |
| `CodeError_<UC>` | Another error on the use case's probe line or methods | Read the quoted compiler error |
| `CodeCommonJs` | TypeScript: the package makes the probe and the domain code CommonJS | Set `"type": "module"` in `package.json` |
| `CodeServiceNotFound` | The probe cannot resolve the type `service` names: it was renamed or moved | Set `service` (and `module`, `new`) in the table, then `rdra-ish codegen model --probe` |
| `CodeUnmapped`, `CodeBuildFailed` | Errors that belong to no use case, each listed; a failed build with no error rdra-ish reads | Fix the build by hand |
| `CodeConformance` | `run`: the store differs from the model after a call, or the service panicked or threw | Read the first difference: the traces line, and the `model only:` / `store only:` rows; or where it panicked |
| `CodeMutantSurvived` | `run`: a mutant trace of the self-check passed | The `fix:` line: look rows up by id, or make the run command use `RDRA_ISH_TRACES` |
| `CodePbtService` | the property test: a generated case fails and the model agrees with every step of it | Fix the service: the `code:` line is the first difference; replay the printed case |
| `CodePbtCore`, `CodePbtOutside` | the property test: the model disagrees with the case's answers, or cannot hold the case: a bug of rdra-ish, not of the service | Report it with the printed case; check by the traces alone meanwhile (`--no-pbt`) |
| `CodePbtLibraryMissing`, `CodePbtUnavailable` | fast-check (or, in Rust, proptest; in Go, `pgregory.net/rapid`) is not installed; or, with `--pbt`, the table names no `pbt` | `npm install --save-dev fast-check@4`, `cargo add --dev proptest@1 proptest-state-machine@0.9`, or `go get pgregory.net/rapid@v1.3.0`; set `pbt` in `[code.ts]`, `[code.rust]` or `[code.go]`, then `codegen --code` |
| `CodePbtError` | the property test failed with no case to replay, or passed without its closing `ok` line | Read its output on stderr |
| `CodeCoverageIncomplete` | `run`: the BFS behind the traces stopped at `conformance_states`, or the traces leave a refusal untried or a use case never run; a warning, an error with `--deny-incomplete` | For the cap, raise `conformance_states`, then `codegen --code`; else report what the statement lists under `untried refusals:` and `never run:` |
| `CodeReadUnlocked` | A values function or an `allow` over PostgreSQL reads a list that no lock keeps new rows out of; a warning | State the rule as a condition of the model (`.none`, `.all`, a count, a `sum`), or set `SERIALIZABLE` in `db` for the whole service. Leave it, and say so, where a row more or less changes nothing |
| `CodeSkeletonMissing` | A file of `skeletons` or a validator of `validate` is not there | `rdra-ish codegen model --code` writes the missing ones only |
| `CodeSkeletonUnwritten` | Files of `skeletons` with a function nobody has written; a warning, an error with `--deny-incomplete` | Write each function that fails as not implemented |
| `CodeSkeletonLeftOver` | A file of `skeletons` for a use case or an entity the model no longer has, or a validator nothing calls any more; a warning | Move what is still needed to the file of the new name; delete the old one |
| `CodeSqlcStale` | With `stores = "sqlc"`, the Go code in `sqlcgen` is not of the generated statements | Run `sqlc generate` in the directory of `skeletons`; delete a file reported as left over |
| `CodeReyloEmpty` | npm picked the empty `reylo` 0.0.0 on a Node older than 24 | Use Node 24, then `npm install reylo@0.13` |
| `CodeSqlUntyped` | With `stores = "reylo"` or `sqlx_checked = true`, the development database lacks a table or a column of a statement, or is out of reach | Bring it up to date with `export --kind sql` and the files of `sql/schema`, or `sql/store_schema.sql` for `sqlx` |
| `CodeConformance` with `the HTTP check fails` | `run`: a handler answered a call of the model with another status, stored other rows, or said something else in the body. Each line has the request, and what the model says | Fix the handler the line names. Where the status is meant, say so in `status` of the `http_test` file |
| `CodeConformance` with `the store check fails` | `run`: a store of `skeletons`, tried by itself, lost or changed a row | Fix the method of the store the line names |
| `CodeConformance` with `the read check fails` | `run`: a declared read returned other rows than the model gives, or in another order; the line names the call | Where the statement is as generated, report it as a bug of rdra-ish; else restore it with `codegen model --code` |
| `CodeUnimplemented` | `run`: calls reached the unimplemented port, so their traces stopped; a warning, an error with `--deny-incomplete` | Implement the use cases it names in place of the stand-in |

## The obligation ledger

The header lists the obligations: what `check` and `verify` assume and no type enforces
(`OneTransaction`, `Unique_Payment_Order`, `Ref_Order_customer_id`, ...). Once one owner
exists, `check --code` requires an owner for each. An owner is a line
`rdra: obligation <name> [file]` after a comment token (`//`, `#`, `--`) anywhere under the
table's `root`, or an entry under `[code.obligations]`:

```toml
[code.obligations]
Unique_Payment_Order = "../service/migrations/003_payment.sql"
```

Do not list what a generated file keeps. `schema` under `[code]` names the file of
`export --kind sql` the database is made from, and that file owns each foreign key, unique constraint,
`CHECK` and computed column in it. The generated stores (`stores`) own `OneTransaction` and
`CompleteRows_*`, and `RuleChecks` and the `[checked]` rules unless a use case has no generated
function. List the rest: `Timer_*`, `RunMarks_*`, `Fair_*`, and the rules a hand-written use case can break.

```toml
[code]
schema = "../schema.sql"
```

A name is letters, digits, and `_`; a marker inside a string literal (after an odd number of
`"` or `` ` `` on its line) is not one, so a script that prints markers owns nothing.

The ledger says an obligation **has an owner**, never that it holds. A `OneTransaction`
owner says who keeps it; what `run` shows of it is the interleaved commits, which the
optimistic write passes (`UPDATE .. WHERE id = ? AND status = ?`, no row matched is
`NotEnabled`). The harness is one thread, so held locks and races are not shown.

| Finding | Fix |
|---|---|
| `CodeObligationUnowned_<name>` (error) | Add the marker or the entry |
| `CodeObligationOwnerMissing_<name>` (error) | Point the owner at a file that exists |
| `CodeSchemaMissing`, `CodeSchemaStale` (error) | Run the `export --kind sql` command of the `fix:` line, and migrate the database |
| `CodeObligationUnknown_<name>` (warning) | Remove the owner of an obligation the model no longer has |

## What a pass does not show

- `build` compiles the probe and what it imports, and in TypeScript the skeletons, not the rest of the application.
- Each trace starts from a fresh store: `new` runs once per trace (420 times
  on clinic-ops), and `seed` empties the store. Share one
  database and keep `new` cheap. Migrations and data an earlier version stored are not run.
- A raised event is never consumed: the raise stays recorded on its row (a delete does not
  clear it), and the use case it triggers may run there again. Keep it as long as the row's
  history matters; `snapshot` lists it.
- No trace calls a values function of `skeletons`: a trace holds the values itself. The tests of
  `value_tests` do, and the run names the functions without one (`not tested:`, or `not run:` where
  none is written). A test that is skipped, or whose code never names the function, does not count. It calls no handler or DTO.

## The HTTP check
<!-- derived-from ../../../docs/cli-reference.md#the-http-check -->

Set `http_test = "../tests/support/http.rs"` in a Rust table, `http.ts` in a TypeScript one, or a `_test.go` file beside the `probe` in a Go one, and run `codegen model --code`. It writes the file
once: fill in `send` (`httpSend` in Go), which builds the router over the given database, adds the token or session of
`request.caller`, and returns the status and the body. `request.left` has the ids the service finds by
itself, such as the account of the session. The run then compares the status, the rows and the body of each call with the model, and
tries each API that has an `auth` without a caller: `request.caller` is none (`null`, or empty) then, and `send` adds no token.

- Add each `maps_field` line that the `http:` lines of the run ask for. An API without one gets no call.
- A warning `CodeHttpUncalled` means that no API has what it takes, so no handler was checked.
- A warning `CodeHttpNeverRan` means that the service refused every call the model runs of the API it names, or every one with
  several items. Look for a handler that refuses them by mistake.
- A line `one value in every call that runs` names the fields a handler can ignore and still pass. Test
  those by hand.
- A field of a response is compared where a `maps_field` ties it to a column of the row the call is about.
- A use case with `creates(..).many()` gets requests of several items where the request DTO has a `List(..)` whose
  fields `maps_field` ties to the columns of the row.
- A `GET` API whose `reads` line has `.by`, `.where`, `.order` or `.page` is asked for its list. Where the service has pages, let `send` put
  `request.page` in the query and `sends_pages` (`sendsPages`, `httpSendsPages`) name the API; the first page of any other has to hold up to 10 rows. `request.left` has each `.by` column that the path does not, by its own name, such as `account_id`. A line `not told by the rows of a list`
  names a sort or a condition to test by hand.
- It compares no body of a refusal.

## Run the service

A pass leaves those open, so run the service itself before you call it done.

1. List what to call: every function the run names as `not tested:` or `not run:`, and one path for each BUC from the
   first `creates` to an end state. Where the model has flows,
   `rdra-ish list model --kind flow-step --format json` has the order.
2. Write down the expected result of each call first, from the model and the requirement, not from
   the code. Use at least two rows and unequal numbers: with a quantity of 1, a wrong total can
   look right.
3. Start the service the way it starts in production, its own entry point and migrations, over a
   scratch database of the kind it uses. Never use the production database.
4. Call it from outside, over HTTP where the model has an `api`. For each path, also make one call
   the model refuses, and one body the DTO refuses.
5. After each call compare the answer, and the stored rows as a second call or a query reads them:
   each total, sign, time and copied value. Call each generated read that a screen or API uses,
   past its first page.
6. Fix what differs and call it again. When the model is what is wrong, change the model first and
   generate again.
7. Keep the calls as tests of the service, so that CI repeats them.
8. Report the use cases you called with what each returned, and those you did not call.
