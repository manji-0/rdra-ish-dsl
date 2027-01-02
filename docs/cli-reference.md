# CLI reference

`rdra-ish` loads `.rdra` sources, checks them, and writes diagrams, tables, exports, state
derivations, verification results, and code. This page says what each command does. The
[language reference](./language-reference.md) says what the DSL means.

```
rdra-ish <COMMAND> <INPUTS...> [OPTIONS]
rdra-ish --version        # or -V; prints "rdra-ish <version>"
rdra-ish <COMMAND> --help # or -h; every command takes it
```

| Command | What it does |
|---|---|
| [`check`](#check) | Type-check the model and explore its lifecycle. Writes no file. |
| [`lint`](#lint) | Report coverage and review-readiness findings. |
| [`next`](#next) | Show each BUC's modeling stage and what the next stage asks for. |
| [`files`](#files) | Print the `.rdra` files the inputs load. |
| [`fmt`](#fmt) | Format `.rdra` files. |
| [`diagram`](#diagram) | Write a Mermaid diagram. |
| [`csv`](#csv) | Write a CSV or Markdown table. |
| [`export`](#export) | Write OpenAPI, AsyncAPI, DBML, SQL, JSON Schema, Mermaid ER, or TLA+. |
| [`verify`](#verify) | Verify every rule and temporal property, each on its own cone. |
| [`refines`](#refines) | Check that the model refines the model its `refines(...)` block names. |
| [`list`](#list) | Print model elements as a table, JSON, CSV, or Markdown. |
| [`states`](#states) | Derive the reachable state patterns of each entity. |
| [`codegen`](#codegen) | Print the model's domain types and functions as TypeScript, Rust, or Go. |
| [`lsp`](#lsp) | Run the language server over stdin and stdout. |

[compatibility.md](./compatibility.md) says which commands, flags, exit codes, and output
formats are stable.

## Conventions

**Inputs.** `<INPUTS...>` is one or more files or directories; at least one is required. A
directory is searched recursively for `.rdra` files. Every loading command collects inputs
the same way: each file as given, then each directory walked with the entries of every
directory sorted by name, so the load order is the same on every platform. All reachable
files merge into one model. Imports resolve against include paths derived from the input
layout (see [Modules and imports](./language-reference.md#modules-and-imports)). Each
loading command reads the [project manifest](#project-manifest).

**Diagnostics** go to stderr. A load or consistency diagnostic is `error: ...` or
`warning: ...`. A lifecycle finding carries its stable name: `error[<Name>]: ...`,
`warning[<Name>]: ...`, or `info[<Name>]: ...`. [Diagnostics](./state-derivation.md#diagnostics)
lists the names. A source site prints as `file:line:col` with the resolved absolute path;
this page shortens it.

**Exit codes.**

| Code | Meaning |
|---|---|
| `0` | Success. Warnings and info findings do not change it. |
| `1` | The command failed: a load error, an error finding, a refused output, a failed `--check`, or a malformed `rdra.toml`. |
| `2` | Usage error: an unknown flag, a bad flag value, a removed value (its message names the replacement), or two flags that do not go together. |
| `101` | A tool bug: the run panicked, on an integer overflow or a failed internal check. |
| `141` | The reader of the output closed it early, as `head` does. Nothing is printed about it. |

**A tool bug** that stops the run (a panic) prints to stderr one label line, then Rust's panic
text: the thread, the place, and the message verbatim on its own line, and a backtrace under
`RUST_BACKTRACE=1`. Only the first panic of a run prints, wherever it happened:

```
tool error: rdra-ish <version> panicked at <file>:<line>:<col> (a tool bug, not a finding about the model); please report it at https://github.com/manji-0/rdra-ish-dsl/issues with the command and the model

thread '<unnamed>' (<id>) panicked at <file>:<line>:<col>:
attempt to add with overflow
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
```

A fault a run catches without stopping, such as a counterexample that fails its own check,
is a `tool error: ...` diagnostic or a `tool_error` result and exits 1
([`verify`](#verify)). `rdra-ish lsp` prints a handler's panic with Rust's default text and
answers the request with an internal error.

Every generator refuses to write when the model has parse or resolve errors. `fmt` needs
only a parseable file and runs no analysis. `files` and `fmt` read no manifest.

---

## Lifecycle errors

An output that prints a reachability result is **fail-closed**: it refuses while `check`
reports a lifecycle error. Any other output is written and exits 0. An output of declared
facts or of the data layer does not explore the lifecycle and says nothing about it; run
`check` for the lifecycle errors. `crates/rdra-ish-cli/src/lifecycle_gate.rs` classifies
every `--kind` by what it reads, and `crates/rdra-ish-cli/tests/export_gate.rs` holds every
kind to this table.

| Output | Reads | On a lifecycle error |
|---|---|---|
| `list`, every kind | declared facts | writes |
| `csv`, every kind | declared facts and the data layer | writes |
| `diagram --kind state` | each state model's start states and reachable states | refuses, unless every error is a deadlock, which it colours |
| `diagram`, every other kind | declared facts, `sequence` included | writes |
| `export --kind tla` | the transition system, built at `--instance-count` / `--int-range-max` | writes, with a note: the error count, that the whole-model `.cfg` checks the rules only, that the `StateModel_` specs check the deadlocks and witnesses with TLC, and `verify`; a build error of the system refuses |
| `export`, every other kind | the data layer | writes |
| `states` | the derivation, which is its output | prints the report with its `[error]` rows and exits 1 |

[`codegen`](#codegen) refuses (exit 1) while `check` reports any error, unless
`--allow-failing` is given. `verify` refuses on a build error of its transition system and
reports every other finding itself.

The generators that explore the lifecycle (`codegen`, `next`, `diagram --kind state`,
`export --kind tla`) explore it as `check` with no flag does: with `instances` under `[check]`, and at
`check`'s default caps. With `memory` under `[check]`, one that passes
that [limit](#memory-limit) ends with an error and writes nothing.

`diagram --kind state` and `export --kind tla` keep what the exploration found under the user's
cache directory, `$XDG_CACHE_HOME/rdra-ish/explorations`, never in the project, and the next
run reads it when nothing it depends on changed: the text and path of every source file, and
the `rdra-ish` executable. The file holds those in full and is compared with
them, so an edit of any source file, a comment too, explores again. An exploration that did not
end is not kept, and neither are entries past the 200 newest. A missing or damaged file costs only the exploration, and the output is the
same with or without one. `RDRA_ISH_NO_EXPLORATION_CACHE=1` turns it off, as does any other
`RDRA_ISH_` variable that is set.

`codegen` and `check --code` keep two more results the same way: the states of a model that passed
`check` (`reached`), and the conformance traces (`traces`). A `check` of the whole model at the
bounds the generator reads keeps the first too, so a `codegen` after it explores for the traces alone. The
bounds and the caps are part of what is compared, and for the traces every option the code is
printed with, `[code.ceilings]` included. A model that fails `check` keeps neither.

---

## `check`

<!-- derived-from ./state-derivation.md#diagnostics -->

Type-check the model, run the consistency checks, and explore the lifecycle. Writes no file.

```
rdra-ish check <INPUTS...> [--strict] [--deny-deprecated] [--guards] [--code[=fresh|build|run]]
               [--deny-incomplete] [--mutants <N>] [--mutant-seed <SEED>]
               [--pbt[=<N>] | --no-pbt] [--pbt-seed <SEED>]
               [--max-patterns <N>] [--max-states <N>] [--memory <SIZE>]
               [--instance-count <N>] [--instances <ENTITY=N>]... [--int-range-max <N>]
               [--buc <ID>]... [--entity <ID>]... [--without-usecase <ID>]...
               [--without-buc <ID>]... [--actor <ID>]...
```

`check` stops at the first load error. Otherwise it runs the consistency checks and
explores the lifecycle, one cone per rule and entity view. It checks safety only: the rules,
the `after` assertions, and the state-model findings. It evaluates no `property`; that is
[`verify`](#verify)'s, and `check` prints `note: <n> temporal properties were not
model-checked by check; use verify` when the model has some.

The consistency checks cover:

- actor permissions for `requires_permission` on use cases and the APIs they invoke,
  missing and excess, inferred from performer paths;
- API invocation and API entity-operation gaps;
- system boundaries and cross-system entity coordination;
- FK and API transaction boundaries;
- event links: an event never raised, a raised event that nothing consumes (`outbox(Event)`
  silences this one), a triggered use case in no BUC;
- the lifecycle findings of [Diagnostics](./state-derivation.md#diagnostics): unreachable
  values, states with no witness, deadlocks, use cases that never run, violated rules and
  `after` assertions, vacuous rules (`Vacuous_<name>`), unbindable conditions, and cones
  stopped at a cap.

| Flag | Default | Meaning |
|---|---|---|
| `--strict` | off | Make permission and access gaps (`ActorPermissionMissing`, a path with no actor, ...) errors. |
| `--deny-deprecated` | off | Make each `DeprecatedSyntax` warning (a [deprecated form](./language-reference.md#deprecated-and-removed-forms)) an error. |
| `--guards` | off | After a clean run, print which rules each guard protects. See [Guard dependencies](#guard-dependencies). |
| `--code[=<LEVEL>]` | off; `fresh` when given bare | After a clean run, check the service code the [`[code]` tables](#the-code-tables) name: `fresh`, `build`, or `run`. Write the level with `=`. See [`check --code`](#check---code). |
| `--mutants <N>` | `1` | With `--code=run` only (else exit 1): after a passing `--code=run`, run the run command again on `N` mutant traces of each kind and fail when one passes. `0` runs none. See [The self-check](#the-self-check). |
| `--mutant-seed <SEED>` | `0` | With `--code=run` only (else exit 1): the seed that picks the mutant traces. The same model and seed pick the same ones. |
| `--pbt[=<N>]` | `pbt_cases` of the table, else `200` | Experimental. With `--code=run` only (else exit 1): run the model-based property test (`[code.ts]`, `[code.rust]`, `[code.go]`) of every table on `N` generated cases (at least 1), and fail a table that names no `pbt` file. Without it, the tables that name one run theirs anyway. Write the number with `=`. See [The property test](#the-property-test---pbt). |
| `--no-pbt` | off | With `--code=run` only (else exit 1), not with `--pbt` or `--pbt-seed` (exit 2): run no property test; the traces and the self-check run as without a `pbt` key. |
| `--pbt-seed <SEED>` | `pbt_seed` of the table, else `0` | With `--code=run` only (else exit 1): the seed of the generated cases, `0` to `4294967295`. The same model and seed generate the same cases. |
| `--deny-incomplete` | off | With `--code=run` only (else exit 1; without `--code`, exit 2): fail when a table's traces are not complete: their BFS stopped at `conformance_states`, they leave refusals of the model untried, or they never run a use case of the port; when calls reached the unimplemented port or the run did not say (`CodeUnimplemented`); and when the HTTP check can call no API (`CodeHttpUncalled`) or no call ran of one (`CodeHttpNeverRan`). See [What a run covers](#what-a-run-covers). |
| `--max-patterns <N>` | 2^(10 + 8·(n − 1)) for n = `--instance-count` (`1024`, `262144`, ...) | Accepted for scripts; `check` lists no rows, so it stops nothing. See [`states`](#states). |
| `--max-states <N>` | none | Cap on the joint states of one cone. Past it: the `StateCapReached` error, which names what the states vary in. |
| `--memory <SIZE>` | `memory` under `[check]`, else none | The most the process may hold. Past it the run ends at once with an error. See [Memory limit](#memory-limit). |
| `--instance-count <N>` | `1` | Slots per entity, `1..=255`. A violation that needs two rows of an entity shows only from `2`. In `states`, a larger value raises the default `--max-patterns`. |
| `--instances <ENTITY=N>` | `instances` under `[check]` | One entity's slots, `1..=255`; repeatable. See [Per-entity instance counts](#per-entity-instance-counts). |
| `--int-range-max <N>` | `5` | The Int domain is `0..=N`, `1..=255`; at most `254` when the model has a nullable Int column (`DomainTooLarge`). |
| `--buc`, `--entity`, `--without-usecase`, `--without-buc`, `--actor` `<ID>` | whole model | Check part of the model; each repeatable. See [Partial runs](#partial-runs). |

**Output.** stderr opens with a `bounds:` line (the slots per entity, the Int range, the state
cap or `no state cap per cone`, and that entities a check does not read are
unbounded). The last stdout line is the verdict:

| Line | When |
|---|---|
| `OK: no errors within <bounds>` | No error. |
| `OK: no errors in the selected scope, within <bounds>` | No error, under `--buc` or `--entity`. |
| `FAIL: <E> errors, <W> warnings within <bounds>` | Some error (`in the selected scope,` under a scope). Info findings are not counted. |
| `FAIL: <E> errors, <W> warnings; the model did not load, so nothing was explored` | A load error. |

`<bounds>` reads like `1 instance per entity, Int 0..5`.

**Exit codes.** `0` with no error; `1` on any error, including an Error-severity lifecycle
finding.

**Findings.** A violated rule or `after` assertion prints once, with a counterexample: a
shortest one from explicit BFS, or a valid one, possibly longer, from the symbolic engine:

```
error[MultiForbidden_Order_0]: invariant MultiForbidden_Order_0 is violated: multi-entity forbidden state is reachable across [Order, Payment]: Order.status=cancelled AND Payment.status=captured witnessed by Order(status=cancelled); Payment(status=captured)
  rule: cross_order_payment_split.rdra:44:1
  counterexample (3 steps):
    1. Place [Order#1, Payment#1]                            cross_order_payment_split.rdra:17:1
         + Order#1 (status=pending)
         + Payment#1 (status=pending, owner Order=Order#1)
    2. Pay_1, transaction 1 of Pay [Payment#1]               cross_order_payment_split.rdra:18:1
         Payment#1.status: pending -> captured               cross_order_payment_split.rdra:39:1
    3. Cancel [Order#1]                                      cross_order_payment_split.rdra:19:1
         Order#1.status: pending -> cancelled                cross_order_payment_split.rdra:38:1
```

Each step names the use case (`Pay_1, transaction 1 of Pay` for a split one), the instances
it binds, and its site. Under it, `+ E#k` is a creation with the values the check reads,
`- E#k` a deletion, `now: a -> b` a clock tick, and `E#k.col: a -> b` a change with the
`transitions` arm or `sets` that wrote it. `start` lists the instances present before the
first step. The trace shows only what the rule's cone reads. When the cone does not count an
entity's slots and the trace creates more of them than the bound, a `note:` says the whole
model may not reach that state at this bound.

The state-model findings ([State models and witnesses](./state-derivation.md#state-models-and-witnesses),
[Use cases that never run](./state-derivation.md#use-cases-that-never-run),
[Deadlocks](./state-derivation.md#deadlocks)):

```
error[Witness_Order_status_refunded]: state Order.status = refunded has no reachability witness: no sequence of use cases from the start reaches it
  state model: Order.status, entered by Refund (shipped -> refunded)   unwitnessed_state.rdra:31:1

warning[Runs_Pay_2]: transaction 2 of Pay (Pay_2) can never run: in no reachable state do its guards hold
  declared: transaction 2 of Pay (Pay_2)   never_runs.rdra:5:1
  guard: condition Settled                 never_runs.rdra:20:1

error[Deadlock_Order_status_paid]: deadlock: Order#1 stays at status = paid forever, and paid is not an end state
  leaves paid: Ship (paid -> shipped)   deadlock.rdra:29:1
    guard: condition Packed             deadlock.rdra:33:1
  reached by (2 steps):
    1. Place [Order#1]                     deadlock.rdra:12:1
         + Order#1 (status=pending)
    2. Pay [Order#1]                       deadlock.rdra:13:1
         Order#1.status: pending -> paid   deadlock.rdra:28:1
```

- `Witness_*` (error): a state of a state model that no reachable state holds, with each arm
  that would enter it.
- `Runs_*` (warning): a use case, or one transaction of a split one, that no edge carries. It
  names only what blocks it: `needs:` for an instance no reachable state has (or a free slot
  the bound never leaves), `guard:` for each guard that holds nowhere, or a first line that
  says the guards never hold together.
- `Deadlock_*` (error): an instance at a state with a way out that no path takes. It lists
  each way out with what blocks it, and a shortest path into the state. When a way out lacks
  only a free slot of an entity it creates, or a number past the top of the Int range, the
  bound blocks it, not the model: it is the warning `deadlock at the bound`.

A cone stopped at a cap leaves these undecided. Each is listed under `not checked:`
(`state E.col = v is not decided: ...`, `whether Pay_2 can run is not decided: ...`, `whether
some E can get stuck at col = v is not decided: ...`) and is neither an error nor a warning.

### `check --code`
<!-- derived-from ./design/code-check.md -->

`check --code` asks whether the service code has what the model requires. It is
experimental, as `codegen` is. rdra-ish parses no service code: it generates every file the
[`[code]` tables](#the-code-tables) name again and compares, and at `build` and `run` it
reads the compiler's errors. It runs after the model check; on a model that fails `check` it
checks nothing, a note says so, and the exit status is the model check's.

| Level | What it checks |
|---|---|
| `fresh` | Each file `codegen --code` writes is what the model generates now: the domain code (or the [model adapter](#the-model-adapter)) by its text, as [`codegen --check`](#codegen) compares it, and the traces by hash. A missing file is an error. No compiler runs. |
| `build` | `fresh`, then the language's build command on the probe. Each compiler error maps back to a use case. |
| `run` | `build`, then the conformance test. |

Only `build` and `run` start a command: the language's default, or `build` / `run` from the
table. The LSP never does.

| Language | `build` | `run` |
|---|---|---|
| Rust | `cargo check --test <probe> --message-format=json` in `root` | `cargo test --test <probe> -- rdra_conformance --nocapture` |
| TypeScript | `tsc --noEmit --pretty false -p tsconfig.rdra.json` in `root` | `node <probe>` (Node 22.18 or later, by type stripping; the service imports name the `.ts` files; the `package.json` above the probe sets `"type": "module"`) |
| Go | `go test -count=1 -run ^$ -gcflags=-e ./<probe dir>` in `root` | `go test -count=1 -v -run ^TestRdraConformance$ ./<probe dir>` |

`tsconfig.rdra.json` is a generated file that extends the project's tsconfig and holds the
probe, the files of [`skeletons`](#the-skeletons) and the `dto` file. An older Node fails `run` with a
`CodeConformance` that says so. The probe and the domain code are ES modules, and npm 11's `npm init -y` writes `"type": "commonjs"`: under
`verbatimModuleSyntax` tsc then fails `build` with one `CodeCommonJs` in place of an error
per use case, and without it Node fails `run` with a `CodeConformance` that names the
setting. A project that runs TypeScript another way sets `run` (`["npx", "tsx", "src/rdra_contract.ts"]`). Go names
one missing method per error, so the Go probe names each method of a contract on a line of
its own.

The compiler's whole output comes first on stderr (for Rust, the text rustc prints for each
error of cargo's JSON). A compiler error then maps to a use case by the probe line it is on
(one line per use case), by the generated method, contract, dispatcher, or transition
function it names (Go `RunPay`, `PayFromOpen`), or, for an error about a call's number of
arguments that names no function (tsc TS2554, rustc E0061), by the generated function the
call on its line names. The `code:` line quotes the whole message, its further lines
indented under it (which member a TS2322 says differs, Go's `have` and `want`), with the
path relative to the working directory, as the other paths of the check are. One block per
use case and kind:

```
error[CodeMissingUseCase_Ship]: use case Ship has no implementation in svc::service::Service
  model: model/order.rdra:22:1  usecase Ship "Ship"
  code:  src/service.rs:70:26  E0277: the trait bound `Service: ShipUseCase` is not satisfied
  fix:   impl ShipUseCase for svc::service::Service (prepare_ship, commit_ship)
```

A stale file prints under the cause lines of `codegen --check`, and each stale file counts
as one error in the summary line. A `generator changed` names the settings of the table in
`rdra.toml` first (`the settings of [code.rust] in rdra.toml (paths, service, ...) changed`):
the fingerprint records the model and the file, not the settings, so a changed `service` or
path looks the same as another rdra-ish version.

```
error: ../svc/src/domain.rs is not what `codegen` generates from the model
  model changed: its source text is not the text ../svc/src/domain.rs was generated from
  1 line(s) only in ../svc/src/domain.rs, 1 only in the generated code
  ...
  generate them again: rdra-ish codegen model --code
```

**The obligation ledger.** At every level, each obligation the generated code lists
(`Unique_Payment_Order`, `Ref_Order_customer_id`, ...) needs an owner: a marker line
`rdra: obligation <name> [file]` after any comment token (`//`, `#`, `--`) in the service
code, or `<name> = "<file>"` under `[code.obligations]`. A name is letters, digits, and `_`,
as the generator builds them, and a marker after an odd number of `"` or `` ` `` on its line
is inside a string literal: neither owns anything, so code that prints markers
(`` `-- rdra: obligation ${name}` ``) is not read as one. A marker's file is relative to the
root it was found under; without one, the owner is the marker's own file. The check says an
obligation **has an owner**, never that it holds, and confirms the owning file exists.
Markers are searched under each table's `root`, skipping hidden directories, `target`,
`node_modules`, `vendor`, `dist`, the generated files, and files over 1 MiB. Until there is a
marker, a `[code.obligations]` entry, or a `schema`, `check --code` prints a note and checks no
obligation.

Two kinds of files own obligations without being listed. An owner you declare takes their place.

- **The schema.** `schema = "<file>"` under `[code]` names the file of `export --kind sql` that the
  database is made from. It owns each obligation one of its constraints keeps: foreign keys, unique
  constraints and indexes, `CHECK`s, exclusion constraints, and columns the database computes. The
  check compares the file with the schema the model gives, in the dialect of the first table with
  database stores, else PostgreSQL. Statements and indexes of your own may be in the file too. A
  line of a table, type or constraint that is missing or differs is `CodeSchemaStale`. If you keep the schema as
  a series of migrations, leave the key out and name the migrations as owners.
- **The generated stores.** With [`stores`](#the-skeletons), the generated `stores` file owns
  `OneTransaction` and `CompleteRows_*`. It also owns `RuleChecks` and the obligations marked
  `[checked]`, since the generated functions keep them, unless a use case has no generated
  function. The code of that use case could then break them, so they need an owner; the finding's
  `fix:` names the use case.

`RunMarks_*`, `Fair_*` and `Timer_*` ask for something that runs beside the functions, so they always
need an owner you declare.

```
error[CodeObligationUnowned_Unique_Order_note]: no code owns the obligation Unique_Order_note
  model: model/order.rdra:6:1  no two Order rows share note.
  fix:   add `// rdra: obligation Unique_Order_note <file that keeps it>` or list it under [code.obligations]
```

| Name | Severity | When |
|---|---|---|
| `CodeMissingUseCase_<UseCase>` | error | The service does not implement the use case's contract (Rust E0277; TS2739 / TS2740 / TS2741 naming every member; Go: every method missing). |
| `CodeIncomplete_<UseCase>` | error | It implements the contract without some methods (E0046; TS2739 / TS2740 / TS2741; Go `missing method`, `has no field or method`). |
| `CodeSignature_<UseCase>` | error | A method takes or returns other types than the contract's (E0053, E0050; TS2322; Go `wrong type for method`). |
| `CodeError_<UseCase>` | error | Another error on the use case's probe line or naming its methods. |
| `CodeServiceNotFound` | error | Errors on the probe that cannot resolve the service `service` names (Go `undefined:`, rustc E0433, tsc TS2305 / TS2307): one finding for them all, whose `fix:` points at `service` in the table and `codegen --probe`. A renamed service type or path gives this, not one `CodeError` per use case. |
| `CodeUnmapped` | error | The errors that belong to no use case: the count, and the first line of each (at most 20; the rest are in the compiler's output above). |
| `CodeBuildFailed` | error | The build failed with no error rdra-ish reads. |
| `CodeCommonJs` | error | TypeScript: tsc compiles the probe and the domain code as CommonJS under `verbatimModuleSyntax` (TS1286, TS1287, TS1295); the one finding of that build. Fix: `"type": "module"` in `package.json`. |
| `CodeConformance` | error | `run`: the conformance test failed. The `code:` line is the harness's first difference with its `model only:` and `store only:` rows; after `the HTTP check fails`, the first call of each API that a [handler](#the-http-check) answers wrong; when the harness reported nothing, where the service panicked (Rust, Go) or what it threw (Node); else the output's last line. |
| `CodeMutantSurvived` | error | `run`: a mutant trace of the self-check passed. The `code:` line says whether the run passed or failed at another row. |
| `CodePbtService` | error | `run`, the property test: a generated case failed, and the model agrees with every step of it: the service is wrong. The `code:` line is the case's first difference; the case and the command that replays it are on stderr above. |
| `CodePbtCore` | error | `run`, the property test: a generated case failed, and the model disagrees with the model port's answer at the line the `model:` line names: the generated core or the model port is wrong, a bug of rdra-ish. |
| `CodePbtOutside` | error | `run`, the property test: a generated case failed, and the model cannot hold it (the `model:` line says why): the generator made a case outside the model, a bug of rdra-ish; whether the service is wrong there is not known. |
| `CodePbtLibraryMissing` | error | `run`: the property test's library is not installed where the test resolves it (TypeScript: Node's `Cannot find package 'fast-check'`, or a fast-check before 4.10; Rust: rustc's E0433 on `proptest` or `proptest_state_machine`, which the crate needs as dev-dependencies; Go: the module does not provide `pgregory.net/rapid`, or the Go toolchain is older than rapid v1.3.0 needs, 1.25). |
| `CodePbtUnavailable` | error | `run`: with `--pbt`, a `[code.ts]`, `[code.rust]` or `[code.go]` table names no `pbt` or no table has one; in Go, a `pbt` that is no `_test.go` file beside the probe; or the model is outside the property test. |
| `CodePbtError` | error | `run`: the property test failed with no case to replay (it threw), or passed and printed no `rdra-ish pbt: ok` line. |
| `CodeUnimplemented` | warning; error with `--deny-incomplete` | `run`: the run passed, but calls reached the [unimplemented port](#the-unimplemented-port) (the message names their use cases and calls), or the run printed no line saying whether any did. |
| `CodeCoverageIncomplete` | warning; error with `--deny-incomplete` | `run`: the BFS of some use cases stopped at `conformance_states`, so their patterns past it are not run and none of their calls on an existing row is tried as refused; or the traces leave refusals of the model untried, or never run a use case of the port. |
| `CodeRoutesUnchecked` | warning | `dto` has the [routes](./codegen.md#the-dtos-of-an-api) of the model's APIs, and no file under `root` calls `apiRoutes` (`api_routes`, `ApiRoutes`): a route that the service lacks would go unseen. |
| `CodeReadUnlocked` | warning | With [generated stores](#generated-stores) over PostgreSQL, a file that calls `execute<UseCase>` reads a list through the stores (`stores.order.all()`, `stores.order.byAccountId(id)`) that the locks of that use case leave open to new rows, and `db` does not name `SERIALIZABLE`. |
| `CodeObligationUnowned_<name>` | error | The obligation has no owner. |
| `CodeObligationOwnerMissing_<name>` | error | Its owner names a file that does not exist. |
| `CodeSchemaMissing` | error | `schema` under `[code]` names a file that does not exist. |
| `CodeSchemaStale` | error | That file lacks a line of the schema the model gives. The `code:` line shows the first one, and `fix:` the command that writes the file. |
| `CodeObligationUnknown_<name>` | warning | An owner names an obligation the model does not have. |
| `CodeSkeletonMissing` | error | A file of [`skeletons`](#the-skeletons) or a validator of `validate` is not there. `codegen --code` writes it. |
| `CodeServiceTest` | error | `run`: a [test of your values functions](#tests-of-the-values-functions) fails, or did not compile. The `code:` line is where. The model's traces have passed by then, so look at the function and at what the test expects. |
| `CodeTestDatabase` | error | `run`: the tests need a PostgreSQL server, and `TEST_DATABASE_URL` is not set, names one that does not answer, or the image of `test_database` did not start. The first two are found before the traces, all of them before the build. See [The database of the tests](#the-database-of-the-tests). |
| `CodeSkeletonOther` | error | The file `http_test` names is not the one `codegen --code` writes for [the HTTP check](#the-http-check): it lacks `SETS_CLOCK`, `send` or `status` (`setsClock` in TypeScript; `httpSetsClock`, `httpSend` and `httpStatus` in Go). |
| `CodeHttpUncalled` | warning | `http_test` is set and the HTTP check can call no API. An error with `--deny-incomplete`. |
| `CodeHttpNeverRan` | warning | `run`: the service refused every call that the model runs of an API, or every one with several items in its list, as it may for a value it picks itself. An error with `--deny-incomplete`. |
| `CodeSkeletonUnwritten` | warning | Files of `skeletons` with a function nobody has written. An error with `--deny-incomplete`. |
| `CodeSkeletonLeftOver` | warning | A file `codegen` once wrote for a use case or an entity the model no longer has, or a validator of a DTO that `validate` no longer names, which nothing calls. |
| `CodeSqlcStale` | error | With [`stores = "sqlc"`](#generated-stores), `sqlcgen` lacks the Go code of a statement, holds the code of an older one or of older types, or has a file whose query file is gone. Run `sqlc generate`. |
| `CodeReyloEmpty` | error | `build`, with `stores = "reylo"`: `node_modules` has `reylo` 0.0.0, a placeholder with no code, which npm picks on a Node older than 24. |
| `CodeSqlUntyped` | error | With [`stores = "reylo"`](#generated-stores) or `sqlx_checked = true`, `reylo` or `sqlx` refuses statements over the development database: a table or a column is not there or holds something else, or the database is out of reach. The one finding of that build. Bring the database up to date with `export --kind sql` and `sql/schema`, or `sql/store_schema.sql` for `sqlx`. |

#### What a pass does not show

- `build` compiles the probe and what it imports: Rust `cargo check --test <probe>` (the
  library and that test), TypeScript the files `tsconfig.rdra.json` reaches from the probe
  and the skeletons, Go the probe's package. The [`dto`](./codegen.md#the-dtos-of-an-api) file is built
  with them, and alone in a table with no `probe`. An `OK` at `build` says nothing of a binary, a
  handler, or a file they do not reach.
- Each trace runs on a fresh store: the harness calls `new` once per trace, which
  on the clinic-ops sample is some hundred times (the counts are in [Costs](./codegen.md#costs)), and `seed` empties the store before
  it stores the trace's rows. Make `new` cheap: share one database and let `seed` clear it, rather than
  open or migrate one per call. Migrations, and data an earlier version of the service
  stored, are outside what the check runs.
- The `OneTransaction` obligation's owner is a declaration, as every owner is. What the run
  shows of it is the interleaved commits: a commit prepared before another call changed its
  row must be refused. That is the optimistic write (`UPDATE .. WHERE id = ? AND <tag> = ?`,
  a write that matches no row rolls back as `NotEnabled`). The harness is one thread, so
  held reads (`SELECT .. FOR UPDATE`, serializable isolation) and races between real
  connections are not shown.
- A raised event is never consumed. Once a raiser ran on a row, the raise stays recorded on
  it (rule 3 of the [event order](./design/event-order.md#the-rules)): a delete does not
  clear it, and the use case it triggers may run on that row as often as its states and
  guards allow. `snapshot` lists each raise a triggered use case reads, and the harness
  compares them, so the store keeps them as long as the row's history matters, with no
  queue to drain. A `.counted(k)` trigger is the exception, and `codegen` prints no
  function for its use cases.

#### What a run covers

After `--code=run`, stdout states what the traces of each table cover, before the summary
line. The lines come in this order and hold counts only, so the text is the same on every
run of the same model. On `tests/fixtures/codegen/conformance.rdra`:

```
coverage of [code.rust]: bounded conformance to the model, not equivalence
  bound: 1 row created per entity, Int 0..5
  BFS: complete, 4 cones of the use cases, 6 states in the largest; the traces pass 6 states
  patterns: 5 run and 9 refused, every one of the model
  refused calls: 11 tried (NotEnabled 8, NotFound 2, Rejected 1); interleaved commits: 7
  seeded at a reached state: 3 traces, each then one call (H1: seed and path agree)
  never refused: 1 (Place)
  assumes: H1 the service answers from the tracked columns and the call alone; H2 what a call does depends on the cells the model has it read and write; H3 seed and snapshot reach the real store; H4 every write goes through the port, one call one transaction; H5 the rules read tracked columns only
  cannot show: writes outside the port, locking, races, external effects, liveness, who issues a capability, data outside the model
```

The `patterns` line counts what the traces cover. A pattern is a call, the values it reads and
writes as they were before it, and what it leaves, or that the model refuses it; states that
differ elsewhere are one pattern ([design](./design/conformance-patterns.md)). A cone is the
part of the model that decides one or more use cases, and each has a BFS of its own. The line
ends `; <n> traces vary the other rows` when the traces go on to run calls beside other
values of the rows they do not touch.

When there is something to list, a `left out (a tick, or a use case with no function):` line
after the patterns names it (`a tick` for the clock), and a
`not compared:` line after the refused calls names what the harness
does not compare (a counted trigger, a proposition, a clock no function reads).

- **Refused calls.** The traces try every pattern of a call the model refuses: each binding
  of the use case's rows to the rows there (a created row on the lowest free slot, never
  when none is free), for every use case of the port. A row names the kind of refusal the
  functions give, and the service must refuse with it: `NotEnabled` when no function runs
  from the rows' states, `InvalidArgument` when an argument check fails, `Rejected` when a
  condition does not hold. A call the functions would run, which the model refuses for a run
  mark, a raise, or a rule the service keeps outside them, expects any kind (`any kind` in
  the counts). The first trace also calls, once, each use case over one existing row with
  no run mark or event, naming an id no row has: the service must refuse it with
  `NotFound`. `NotEnabled` does not pass there, and `NotFound` does not pass for a row that
  exists. These calls are tried even when a BFS stopped at its cap, and do not count for
  `never refused:`. A `StoreFailed` fails the run as a failure of the service, on any row.
- **`untried refusals:`** counts the refusals no trace tries: those of a use case with more
  than 64 bindings in one state.
- **`seeded at a reached state:`** counts the traces that seed a state the calls reach (one
  with no run mark or raise, at most 16) and then make one call from it, which the other
  traces make from the same state reached by calls. Each trace after the first seeds other
  values in the columns the model does not track. Both check H1.
- **`never run:`** names the port's use cases no row runs, and **`never refused:`** those no
  row tries as refused.

Ids are banded by entity: the `k`-th entity of the port numbers its rows from `100k + 1`
(`Customer 1`, `Order 101`, `Shipment 201`), so a service that looks a row up by another
entity's id finds none. A key that cannot hold the number has a value made from it: `101` is
`2101-01-11` for a `Date`, `2101-01-11T00:00:00Z` for a `DateTime`, and `1.01` for a
`Decimal(3, 2)`. A `Date` or `DateTime` key that a condition compares is the time the model holds
there. A decimal with fewer digits than the number, such as `Decimal(2, 0)`, still gets the
number: the generated stores' own test tables hold it, a table of yours may refuse it.
A passing run means bounded conformance: under H1 to H5, the safety rules the model verified
over tracked columns hold for runs driven through the port, with at most that many rows
created per entity. It does not mean the service is equivalent to the model. Where a BFS would stop at
its cap, the traces take fewer numbers than `check` did, and the `bound:` line says so. When a BFS
stopped at its cap even so, the `BFS` line says `stopped at its cap of <N> states for <use cases>`,
the traces try no refused call of those use cases but the `NotFound` calls on rows that do not
exist, and stderr gets `warning[CodeCoverageIncomplete]`: a service that runs a
call the model refuses passes such a suite. The same warning names untried refusals and
use cases never run. The exit status does not change unless `--deny-incomplete` is given.
Raise `conformance_states` and run `codegen --code` again to complete a capped suite. The statement describes the traces, so it is the same when `run` in the table
replaces the default command.

#### The unimplemented port

The domain code has a stand-in for the contracts, which a service takes while it is
unfinished, so it builds before every method exists: Go's `UnimplementedConformancePort` to
embed, TypeScript's `UnimplementedConformancePort` class to extend, and Rust's
`Unimplemented<Contract>` marker trait per contract (`impl UnimplementedPayUseCase for
Service {}`), which gives the service the contract. It stands in for each `prepare` and
`commit` method, and with `--conformance` Go's and TypeScript's also for `Seed` / `seed` and
`Snapshot` / `snapshot`. It stands in for no entry point (`Run<Action>`): the harness drives
none, so the service writes each, and Rust gives a contract with one no marker. Each method
fails as the language says "not implemented": Go returns `ErrUnimplemented`, TypeScript
rejects with `Unimplemented`, Rust panics with `unimplemented!`. A method the service
declares takes the place of the stand-in's.

`check --code=build` passes such a service: the build checks signatures, and cannot tell a
stand-in from a method the service wrote. The run tells them apart. The harness counts every
call that reached the stand-in. One the model runs (or either call of an interleaving) stops
its trace, and the next trace starts; a refused one is no refusal, and its trace goes on. A
`Seed` or `Snapshot` that reached it fails the run, as any store error does. The probe's
test prints `rdra-ish conformance: unimplemented: none`, or `... unimplemented: <n> traces
stopped; <action> <calls>, ...`. When calls reached the stand-in, the statement gains a line
and stderr a `CodeUnimplemented` warning, which `--deny-incomplete` makes an error:

```
  unimplemented: 1 use case (Cancel): 7 calls reached the unimplemented port; 4 traces stopped there
warning[CodeUnimplemented]: [code.go]: the service has not implemented Cancel (7 calls): a trace stops at such a call the model runs, so nothing after it is checked, and such a refused call is no refusal
```

A `run` command in the table that hides the test's output on a pass hides the line too: the
statement then says `unimplemented: not reported`, with the same warning. A mutant of the
self-check whose changed row the stand-in left unchecked (its trace stopped earlier, or the
row's own call reached it) is counted on the `self-check` line as `left unchecked by a call
that reached the unimplemented port`, not as a survivor.

A table with a [model adapter](#the-model-adapter) adds one line after the statement, read
from the line the adapter's conformance test prints on a pass:

```
  ran: 12 traces, 22 calls, 11 refused calls, 7 interleaved commits; 33 calls made again by prepare and commit
```

An adapter with `prepare` and `commit` runs the traces a second time with every call and
refused call made by `prepare` and then `commit`, so a `commit` that never stores fails. An
adapter without them runs each interleaved commit as a plain call, and
the line ends `; 7 interleavings run as plain calls: the adapter has no prepare and commit, so
conditional writes are not checked`. A `run` command that hides the test's output gets
`ran: not reported`.

#### The self-check

After a run passes, `--code=run` checks the check. It runs the run command again on mutant
traces, by default one of each kind. Each mutant is one trace of the real traces, cut after
one row and with that row changed into something the model never does:

| Kind | The row becomes |
|---|---|
| `refused-call-runs` | A call the model refuses (`X`), expected to run. |
| `call-refused` | A call the model runs (`C`), expected to be refused. |
| `wrong-state` | A call expected to reach another state, one whose rows differ. |
| `absent-row` | A call on one existing row that names an id no row has, expected to run as before. |
| `guard-removed` | A call one condition rejects (`X Rejected`), expected to run, as the model without that guard runs it. One per condition the traces reject a call with. |

The probe's conformance test reads its traces from the file `RDRA_ISH_TRACES` names, when the
variable is set and not empty, instead of the file it names. The self-check sets the variable
for each mutant, and the real run clears it. A mutant counts as failed only when the run fails
and its output names the changed row (`traces line <n>:`). The statement ends with one line:

```
  self-check: 5 of 5 mutant traces failed at their changed row (seed 0); guard-removed mutants: Big
```

`guard-removed mutants:` names the conditions. When the traces give no mutant of a kind, the line says so (`; no refused-call-runs: the
traces try no refused call` on traces whose BFS stopped at its cap and that call no use case
over one row with an id no row has). A mutant that passes is
a `CodeMutantSurvived` error, and the exit code is 1. No mutant is equivalent to the real
traces, so a conforming service never passes one:

- Every kind but `absent-row` passes only when the run command does not run the harness on
  the traces it is given, or swallows its failure. For example, a `run` that tests something
  else, or a probe test that ignores the result. These kinds check the pipeline, not the
  service.
- `absent-row` passes when the service runs a call on a row it never looked up: it ignores
  the id. At one row per entity every id is `1`, so the real traces cannot show this.
- A service whose snapshot ignores the store fails the real traces first.

The service code is never changed. A table without `traces` or without a run command gets no
self-check.

#### The property test (`--pbt`)

<!-- derived-from ./design/pbt-conformance.md#in-check---coderun -->

Experimental, TypeScript, Rust and Go. A `[code.ts]` table that names a `pbt` file gets it from `codegen --code`: the
model-based property test of [`codegen --pbt`](#codegen), then a runner that makes the
service as the probe does (`new`) and reads the traces. After the traces and the self-check
pass, `--code=run` runs `node <pbt>` in `root`, whatever `run` the table gives. It runs on
`pbt_cases` generated cases (default 200) at the seed `pbt_seed` (default 0); `--pbt=N` and
`--pbt-seed` override both. Each case starts on a trace's calls and goes on with up to 64
steps at two rows per entity, and `conform` holds the service to the model port's answers, so
a fault that needs two rows or a long run shows, which the traces at one row created per
entity cannot show. At the end of a case the test compares every column of every row, also
those the traces leave out because no rule reads them, so a value stored wrong shows.

```toml
[code.ts]
# ...
pbt = "../service/src/rdra_pbt.ts"
pbt_cases = 500   # optional, default 200
pbt_seed = 0      # optional, default 0
```

A table that names no `pbt` file runs its traces alone, as before. `--no-pbt` skips every
table's property test; `--pbt` asks for one in every table, and fails a `[code.ts]`,
`[code.rust]` or `[code.go]` table that names none. The project needs fast-check (4.11 or later, or 5) where the file
resolves it, and Node 22.18 or later, as `run` does. `build` does not compile the file:
`tsconfig.rdra.json` does not hold it, and a project tsconfig that includes the file
needs fast-check's types.

A `[code.rust]` table that names a `pbt` file, a `.rs` file under the crate's `tests/` as the
probe is, gets from `codegen --code` a test file that holds the domain module `module` names
(re-exported as `domain`), the property test as a module beside it, and the test `rdra_pbt`,
which makes the service with `new`. `--code=run` runs `cargo test --color never --test <pbt>
-- rdra_pbt --nocapture` in `root`. The table needs `domain`, `traces` (inside the crate),
`service`, `module` and `new`, and the crate needs proptest (1.x) and proptest-state-machine
(0.9) as dev-dependencies: `cargo add --dev proptest@1 proptest-state-machine@0.9`. The
probe's `build` and `run` do not compile the file.

A pass adds one line to the statement:

```
  pbt: 200 cases at 2 rows per entity, up to 64 steps after the trace calls each starts with; 5 of 5 actions run, 2094 refusals, 137 interleavings (seed 0): no difference from the model port
```

It counts the actions the cases ran, the calls the service had to refuse, and the late commits
it had to refuse after another call changed the row. `never run: A, B` follows when no case ran
an action: raise `pbt_cases`.

A failing case is shrunk, then replayed through the model's step relation, as [`codegen
--replay`](#codegen) does. stderr gets the case with the command that replays it from the
working directory, and one finding by the verdict, each an error: `CodePbtService` (the
service is wrong), `CodePbtCore` (the generated core or the model port is), or
`CodePbtOutside` (the generator made a case the model cannot hold). The last two are bugs of
rdra-ish, and fail the run because it then holds the service to no answer of the model.

```
error[CodePbtService]: [code.ts]: a generated case fails (seed 7), and the model agrees with every step of it, so the service is wrong
  model: trace 1 (line 39): the model agrees with all 8 steps, at Customer=1 Order=2 Shipment=1 row(s) per entity; the seed is an initial state
  code:  traces line 49: after `Cancel 102`, the store differs from the model:
           model only: Order 101 status=shipped paid_at=+ qty=2 customer_id=1
           store only: Order 101 status=cancelled paid_at=+ qty=2 customer_id=1
  fix:   make the service pass the case: the case and the `codegen --replay` command that replays it are printed above
```

The statement then ends `pbt: a generated case fails (seed 7); replayed through the model:
service`. A project without fast-check, a crate without proptest, or a Go module without
rapid fails with `CodePbtLibraryMissing`, whether `pbt` or `--pbt` asked for the test. A
`[code.ts]`, `[code.rust]` or `[code.go]` table with no `pbt` fails `--pbt` with
`CodePbtUnavailable`. See [In `check
--code=run`](./design/pbt-conformance.md#in-check---coderun) for why each choice was made.

In Go, `pbt` in `[code.go]` names a `_test.go` file in the directory of `probe`, which
`codegen --code` writes in the probe's test package: the test of [`codegen
--pbt`](#codegen) for `pgregory.net/rapid`, which dot-imports the domain package, and
`TestRdraPbt`, which makes the service as the probe does (`new`). The file starts with
`//go:build rdra_pbt`, so the probe's build and run leave it out and need no rapid.
`--code=run` runs `go test -count=1 -v -tags rdra_pbt -run ^TestRdraPbt$` on the probe's
package in `root`, with the same cases (`pbt_cases`, default 200), seed (`pbt_seed`, default
0), flags and findings as TypeScript. The service's module needs `pgregory.net/rapid` (`go get
pgregory.net/rapid@v1.3.0`, Go 1.25 or later); without it the run fails with
`CodePbtLibraryMissing`, and `--no-pbt` runs the traces alone. The file declares `ModelPort`, `Pbt`, `PbtRun`,
`PbtCases`, `PbtOptions`, `PbtReport` and names starting `pbt` or `conf` in the test package,
and the dot import brings the domain package's exported names into the file: another test
file of the package that declares one of those names does not build under the tag.

**Output and exit codes.** The last stdout line, after the model check's `OK:` line, is
`OK: code: what the model requires, at --code=<level>`, or `FAIL: code: <n> error(s) at
--code=<level>` with exit 1. `--code` on a model with no `[code.rust]`, `[code.go]`, or
`[code.ts]` table exits 1, so a check of nothing never passes. Without `--code`, a model that
has one gets `note: rdra.toml has [code]; `check --code` also checks the service code against
the model` on stderr.

### Partial runs

`check`, `states`, and `verify` take the same scope flags, each repeatable. Each id is
checked against the model; an unknown one is an error.

| Flag | Keeps | Decides witnesses, deadlocks, use cases that never run |
|---|---|---|
| `--buc <ID>` | The use cases reachable from the BUC. | No: each is **not decided**, since the use cases left out could reach, enable, or unblock them. |
| `--entity <ID>` | The entity's view, each invariant that binds the entity, and each `after` assertion whose anchor or predicate binds it, each on its own cone as in a whole run. | Yes for the selected targets; a use case no selected cone keeps is not decided. |
| `--without-usecase <ID>` | Every use case but this one, which is assumed never to run. | Yes, under that assumption. |
| `--without-buc <ID>` | Every use case but those the BUC reaches and no other BUC reaches. | Yes, under that assumption. |
| `--actor <ID>` | The use cases the actor performs, and those no actor performs (started by an event or a timer, or with no `performs`). | Yes, under that assumption. |

Under a scope, the proof of `verify` proves the rules of the system the scope leaves, which lacks
the use cases it drops: a rule `proved` there may still break in the whole model. So every
line that says something is proved says so: the `proof (...)` header, each `proved:` and
`lemma:` line, and the clause the `OK:` line ends with end `in the selected scope: <flags>`
where a whole run says `in the whole model` (see [the claim a proof
makes](formal-verification.md#proofs-for-any-number-of-rows)), and the count reads `<n>
proved in the selected scope`. `unproved:` and
`refuted:` lines carry no such note: what breaks a rule in the smaller system breaks it in the
whole model too.

A use case a scope leaves out raises nothing. An event stays tracked or free as in the whole
model ([Triggers](state-derivation.md#triggers)), so a handler of a tracked event whose raisers
are all left out never runs: `--without-usecase Exec` on a model where only `Exec` raises the
event that starts `Handle` reports that `Handle` never runs, and does not run it without a raise.

A deadlock that another actor's use case hides is an error under `--actor`: `check --actor
Staff` finds a state a staff member cannot leave by their own use cases, even though an
operator's deletion leaves it.

A build error whose entities no selected cone reads is **deferred**: listed under `not
checked:`, it does not fail the run. The cone here is the exact one: it keeps every use case
that writes into it, the events those wait for and every use case that raises them, and the
entities they create. A build error that alters a use case (a dropped guard or
effect) also involves every entity that use case writes. A build error that names no entity
always fails the run. Without `--entity`, every build error fails the run.

```
$ rdra-ish check samples/formal-verification/partial_scope.rdra --entity Order
bounds: 1 instance per entity, Int 0..5; no state cap per cone; entities a check does not read are unbounded
scope: --entity Order
not checked: 1 entity view (Audit), 1 invariant (Forbidden_Audit_1), 0 after-asserts; 1 build error deferred; 1 finding not decided
  deferred error[DerivedColumnRead_Audit_score]: Audit: Audit.score is derived by arithmetic, and it reads order_id, a key, whose value the lifecycle does not hold
  whether Record can run is not decided: no cone of a selected entity keeps it
OK: no errors in the selected scope, within 1 instance per entity, Int 0..5
```

The `scope:` line follows `bounds:` and names each flag. For `--buc` it counts the use cases
left out; for `--without-usecase`, `--without-buc`, and `--actor` it lists them. The `not
checked:` block lists the targets the scope leaves out, the deferred build errors, and each
finding a scope or a cap left undecided. Two or more use cases not decided share one line that
counts them and names the first three (`whether 39 use cases (A, B, C, ...) can run is not
decided: ...`). A whole run prints the block only when a cap left something undecided. A
scoped `verify` also lists its temporal properties there: it checks none.

### Guard dependencies

`check --guards` reports which rules each guard protects. A guard is a condition the model
applies to a use case: a `holds` condition that `applies_to` it, or the `.when` conditions of
one column's `transitions` arms, `chooses` values, or `sets` values. For each guard, the run
removes it from every action of the use case (each transaction and each `<UC>_by_<Ev>` copy),
explores again each rule cone that keeps the use case, and lists the rules that now fail.
Triggers, `transitions` sources, keys, and links are not removed. A condition with no `holds`
body, or one applied to something other than a use case, guards nothing and is not listed.
Removing a column's `.when` conditions opens every arm or value at once, which differs from
deleting one `.when(...)` from the source.

```
$ rdra-ish check crates/rdra-ish-cli/tests/fixtures/guards/unprotected.rdra --guards
bounds: 1 instance per entity, Int 0..5; no state cap per cone; entities a check does not read are unbounded
guards: 2 guards: 1 protect a rule, 1 no rule depends on; 2 cones explored again
guard: condition PaidOnly on Ship   unprotected.rdra:28:1
  protects: 「A shipped order was paid」
guard: condition StockChecked on Ship   unprotected.rdra:32:1
  no rule depends on this guard; it is either a business rule nobody wrote as a rule, or not needed
rules:
  「A shipped order was paid」 depends on condition PaidOnly on Ship
OK: no errors within 1 instance per entity, Int 0..5
```

- The report is on stdout, before `OK:`, in the build's order of use cases and guards, so two
  runs print the same. It is text only.
- A `guard:` line names the guard and its site (the `holds` body, or the first guarded arm or
  value), then each rule it protects, by its `.label` or check name. The `rules:` block lists
  each rule with the guards it depends on, or `no guard`.
- A guard no rule depends on is not wrong. It states a business rule nobody wrote as a
  `forbidden` or `invariant`, or the model does not need it. A guard that backs up another
  guard or a trigger lands here too.
- A rule is `not decided without` a guard when its cone, without the guard, stops at
  `--max-states` before a counterexample.
- The runs use `check`'s caps. Under a scope, only the selected rules run. A
  model that fails `check` gets only a `note:`. A guard that serves only a `property` is one
  no rule depends on. `--guards` adds no finding and does not change the exit status.

---

## `lint`

Report coverage and review-readiness findings beside the `check` diagnostics.

```
rdra-ish lint <INPUTS...> [--format table|json|csv|markdown]
```

| Flag | Default | Meaning |
|---|---|---|
| `--format` | `table` | `table`, `json`, `csv`, or `markdown` (a Markdown table with the CSV columns). |

Each row has a severity, a rule, the subject's kind and id, a message, and a hint. Load and
model errors are `semantic-error` rows. **Exit codes:** `1` when a `semantic-error` row is
present, else `0`; warnings do not fail.

| Rule | Severity | Marks |
|---|---|---|
| `api-contract-incomplete` | warning | An API that declares only one of `method` and `path`. |
| `api-contract-missing` | warning | An API with neither `method` nor `path`; the OpenAPI export omits it. |
| `api-unused` | warning | An API no use case `invokes`. |
| `buc-empty` | warning | A BUC that contains no use case; `info` while the BUC is before the skeleton stage. |
| `comparison-trivial-in-range` | warning | A comparison of an Int, Money, or Decimal column with a literal that every value in `0..5` meets (`qty >= 0`), on a column that is not `@null`. It constrains nothing. |
| `comparison-unsatisfiable-in-range` | warning | Such a comparison that no value in `0..5` meets (`qty > 5`), in a rule or a `holds` body. What it guards never applies. |
| `condition-applied-without-body` | info | A condition with no `holds` body and no `combines` that `applies_to` a use case or an API. It guards nothing. |
| `condition-no-rdra-anchor` | warning | A [condition](./language-reference.md#conditions) whose body names neither a variation-typed nor a lifecycle column and that guards no use case (by `applies_to` or `.when`). |
| `consistency-warning` | warning | A whole-model consistency diagnostic of `check`, such as a missing relation. |
| `constraint-unscoped` | warning | A `constraint` that `constrains` nothing. |
| `coverage-score` | info | A readiness signal from 0 to 100. An empty model scores `0`. The score is 100, minus the findings' penalty times 25 divided by the number of model elements, minus 8 for each empty layer (`scope`, `business-flow`, `data`, `interaction`, `system-boundary`, `rules`), and never below 0. |
| `deprecated-syntax` | warning | A [deprecated form](./language-reference.md#deprecated-and-removed-forms). The message names the rewrite and the version that removes it; `fmt --write` rewrites it. |
| `dto-unused` | warning | A DTO no API names in `request`, `response`, or `error_response`. |
| `end-redundant` | warning | An `@end` value that no `transitions` arm leaves: an end state already. |
| `enum-attribute` | warning | An inline `Enum` column that no `transitions` and no `sets` moves: an actor chooses it, so type it by a [`variation`](./language-reference.md#variations). |
| `field-column-unwritten` | warning | A field mapped to a `@null` column that no `sets` and no `chooses` fills, so it shows a value the model never produces. |
| `field-unmapped` | warning | A screen field that no `maps_field` maps. |
| `field-unplaced` | warning | A screen field that no screen `contains`. |
| `flow-cycle` | warning | `precedes` / `branches` edges that form a cycle. |
| `flow-empty` | warning | A flow that contains no step. |
| `goal-unmeasured` | info | A `goal` with no `metric` or no `target`. |
| `multi-rule-unscoped` | warning | A multi-entity `forbidden`, `invariant`, or `property` with no `.along(...)` and no `.global()`, when keys relate its entities. The message names the `.along(...)` of the shortest key path. |
| `naming-column` | warning | A column that is not snake_case. |
| `naming-dto-field` | warning | A DTO field that is not snake_case. |
| `naming-id` | warning | An element id that is not UpperCamelCase. |
| `negated-order-admits-null` | warning | A `not` over `<`, `<=`, `>`, or `>=` with a `@null` column, in a `@check` or a `property`, whose expression does not name the column's null. It holds while the column is null, unlike the ordering it reads as ([Null](./language-reference.md#null)). |
| `nfr-unscoped` | warning | An `nfr` that `applies_to` nothing. |
| `orphan-node` | warning | An element no predicate connects; the `rdra-*` rules replace it for their kinds. |
| `query-index-missing` | warning | A lookup no index serves; skipped below 10,000 `rows`. See [Query shapes](./language-reference.md#query-shapes). |
| `rdra-*` | warning | The RDRA sheet's 不整合 columns that `lint` enforces: an actor, external system, entity, condition, variation, or timer no BUC reaches, and a `transitions` use case in no BUC. See [RDRA lint rules](./language-reference.md#rdra-lint-rules). |
| `requirement-no-goal` | info | A `requirement` that achieves no `goal`, unless its status is `out-of-scope`. |
| `requirement-untraced` | warning | A requirement that `motivates` no BUC. |
| `rule-unlabeled` | info | A rule with no [`.label("...")`](./language-reference.md#labelling-a-rule), so `list --kind rule` shows it unlabelled. Not shown in the editor. |
| `screen-no-fields` | warning | A screen that contains no field. |
| `screen-no-transition` | info | A screen that no `navigates` enters or leaves and that no flow reaches in order. |
| `semantic-error` | error | A load or model error of `check`. |
| `semantic-warning` | warning | Any other warning of `check`. |
| `stage-readiness` | info | Each BUC's stage and the stage after it, as [`next`](#next) decides them: `BucOrder stage 2 (next 3); BucPayment stage 6 (required stages complete)`. |
| `step-no-cover` | warning | A step that `covers` nothing. |
| `triggered-usecase-unguarded` | info | A use case only an event or timer starts, that writes, and that no condition guards and no `transitions` gives a from-state. Once the event was raised on a row, the use case may run there in every state its guards allow, as often as they allow. |
| `version-unchecked` | info | A use case that updates a row with a `@version` column and compares it with no version its caller saw ([`given`](./language-reference.md#the-value-a-caller-gives-given)). One that an event or a timer starts is left out. |

---

## `next`

Show each BUC's incremental modeling stage and what the next stage asks for.

```
rdra-ish next <INPUTS...> [--buc <ID>]... [--format text|json]
```

| Flag | Default | Meaning |
|---|---|---|
| `--buc <ID>` | every BUC | Show only these BUCs; repeatable. An unknown id is an error. |
| `--format` | `text` | `text` or `json`. |

`next` places each BUC on the [stage map](./incremental-modeling.md#stage-map). Each stage
has a gate of clauses. A blocking clause that fails is a gap, and the stage is **open**; an
advisory clause that fails is a review note and never holds a BUC back. A stage whose clauses
pass but which owns a [`check`](#check) error (a `Witness_`, `Deadlock_`, or violated rule on
an entity the BUC touches) is **blocked**. Otherwise it is **met**. A BUC is at the last stage
of the met prefix of the required stages, 0 to 6. The rule stages 7A to 7C are optional:
`next` offers them and does not demand them.

<!-- stage-spec: gates -->
| Stage | The gate passes when | Review notes |
|---|---|---|
| 0 Scope sketch | the BUC `belongs` to a business |  |
| 1 BUC skeleton | an actor `performs` it or one of its use cases, or an event or timer `triggers` one; and it holds a use case (by `contains`, or through a flow's steps and `covers`), or an event or timer `triggers` the BUC itself |  |
| 2 Screens | the BUC holds a use case; and every use case `displays` a screen, or an event or timer `triggers` it |  |
| 3 Data touchpoints | the BUC holds a use case; and a use case creates, reads, updates, or deletes an entity, directly or through an API it `invokes` | once a use case touches data, each use case with no touchpoint is data-free on purpose; and once a use case touches data, each screen its use cases display with no `shows` is data-free on purpose |
| 4 API and access boundary | every API a use case `invokes` belongs to a `system` | when the model declares a `permission` or `medium`, each use case with no `requires_permission` / `requires_medium` on it or its APIs is open to every actor and device on purpose |
| 5 Entity structure | every touched entity has a column that is neither a primary key nor a foreign key | when the BUC touches two or more entities, each touched entity with no `relate` to another touched entity stands alone on purpose |
| 6 Lifecycle | a use case moves an Enum or Bool column, with `transitions` or with `sets` on it | a `sets` that only marks presence, an Int, or a comparison follows a lifecycle Enum or Bool |
| 7A Local guardrails (optional) | a `forbidden` or `exclusive` with no comparison reads a column this BUC moves |  |
| 7B Local obligations (optional) | an `invariant` or `required` with no comparison reads a column this BUC moves |  |
| 7C Advanced rules (optional) | a rule that holds a comparison or names more than one entity reads a column this BUC moves |  |
<!-- /stage-spec -->

A gate is evidence, not a verdict; the stage sections of
[Incremental Modeling Flow](./incremental-modeling.md) say when a stage is stable enough to
move on.

**Text output.** A summary table when there are several BUCs, then one block per BUC: each
stage with what its gate counted (`[x]` met, `[ ]` open, `[!]` blocked, and the counts of notes
and findings), then the first required stage not met, with its question, `Gaps:` (at most 8;
JSON lists all), `Notes:`, `Findings:` (by name; `check` prints the traces), `Ask:`, the
commands that review the stage, and its guide section. Findings no BUC owns print first.

```text
BucStoreRestock "Maintain Store Restock": stage 1 BUC skeleton
  [x] 0  Scope sketch             belongs to StoreOperations
  [x] 1  BUC skeleton             2 use cases, 1 `performs` / `triggers` starting them
  [ ] 2  Screens                  0/2 use cases display a screen or run on a trigger
  ...

Next: stage 2 Screens
  What does the actor see and do in each use case?
  Gaps:
    - usecase ChangeNextRestockDate: add `displays(ChangeNextRestockDate, Screen)` for the screen the actor works on, or `triggers(Event, ChangeNextRestockDate)` when no actor starts it
    ...
  Ask:
    - Which screen does the actor work on in each use case?
    ...
  Then review with:
    rdra-ish check src
    rdra-ish diagram src --kind rdra --format mermaid --buc BucStoreRestock
    ...
  See docs/incremental-modeling.md#stage-2-screens
```

Once every required stage is met the block reads `stage 6 Lifecycle, required stages
complete`, then `Every required stage is met.`, the met rule stages, and an `Optional: stage
7C Advanced rules` block per open one. A blocked stage reads `Next: stage 6 Lifecycle is
blocked: the elements exist, but check rejects them`.

**JSON output.** `{"bucs": [...], "unowned_findings": [...]}`. Each BUC has `id`, `label`,
`stage` (`"2"`, `"7A"`, or `null` before stage 0), `stage_name`, `slug` (a stable id such as
`data-touchpoints`), `required_complete`, `gates`, and `next`. A gate has `stage`,
`stage_name`, `slug`, `passed`, `verdict` (`met`, `open`, `blocked`), `evidence`, the counts
`gaps` and `notes`, and `findings`. `next.kind` is `required` while a required stage is not
met, with that stage's `stage`, `stage_name`, `slug`, `verdict`, `question`, `doc`, `asks`,
`validate`, `gaps` and `notes` (each with `kind`, one of `buc`, `usecase`, `screen`, `api`, or
`entity`; `id`; and `message`), and `findings` (`name`, `severity`). Once every required
stage is met it is `optional`, with the same fields per rule stage under `stages`. Skills
key on `slug` and read `next.asks` and `next.gaps`.

**Exit codes.** `0` at every stage and verdict; `1` when the model has load or model errors
(run `check` first). `next` explores the lifecycle as `check` does, so it takes as long.

---

## `files`

Print the `.rdra` files the inputs load, one path per line, in load order.

```
rdra-ish files <INPUTS...>
```

The order is the one every loading command uses (see [Conventions](#conventions)).
`scripts/verify-samples.sh` reads a sample's `// expect` header from the first path (see
[Sample expectations](./formal-verification.md#sample-expectations)). **Exit codes:** `1`
when the inputs hold no `.rdra` file, else `0`.

---

## Project manifest

A model may have an `rdra.toml`. Every loading command but `files` and `fmt` reads it.

```toml
[model]
name = "shop"                       # required

[dependencies]                      # parsed, not used yet; free-form
auth = { path = "../auth-model" }

[check]                             # check, states; memory also for the generators
memory = "8GiB"                     # no limit when left out
instances = { Loan = 4 }

[verify]                            # verify and export --kind tla
memory = "16GiB"
instances = { Loan = 4 }
work = 1000000000
```

| Table | Key | Meaning |
|---|---|---|
| `[model]` | `name` | The model's name. Required. |
| `[dependencies]` | any | Parsed and not used yet. |
| `[check]`, `[verify]` | `memory` | The command's [memory limit](#memory-limit), a size such as `4GiB`. |
| `[check]`, `[verify]` | `instances` | Per-entity slot counts, `1..=255`; see [Per-entity instance counts](#per-entity-instance-counts). |
| `[verify]` | `work` | The symbolic engine's [work budget](#work-budget), a whole number of units above 0. Under `[check]` it is accepted but not read, and `verify` warns about it. |
| `[code]` | `obligations`, `rust`, `go`, `ts` | See [The code tables](#the-code-tables). |
| `[code]` | `schema` | The file of `export --kind sql` the database is made from; it owns the obligations its constraints keep. See [the obligation ledger](#check---code). |
| `[code]` | `ceilings` | The ceiling constants of the generated code; see [Ceilings](#ceilings). |

A flag overrides its key. Every loading command exits 1, naming `rdra.toml` and the line, on a
malformed file, a missing `[model] name`, an unknown table or key (a misspelled `[verfiy]`;
only `[dependencies]` is free-form), a `memory` that is not a [size](#memory-limit), a `work`
that is not a whole number above 0, an `instances` count outside `1..=255`, or the removed
`symmetry`:

```
Error: /work/shop/rdra.toml:3: unknown field `verfiy`, expected one of `model`, `dependencies`, `check`, `verify`, `code`
```

**Discovery.**

1. Take each input as given, made absolute without resolving symlinks, with `..` collapsed.
2. Look for `rdra.toml` in the input's directory (a file input's directory), then in each
   parent.
3. Stop after the first directory that holds `.git` (searched too), or at the filesystem
   root. A stray `rdra.toml` above a repository never applies.
4. With several inputs, every input's manifest is read, so a malformed one fails the command
   in any order. When all are valid, the first input's manifest is the project's.

### The code tables

`[code.rust]`, `[code.go]`, and `[code.ts]` (also spelled `[code.typescript]`, as
`--lang typescript` is; one of the two) name the files `codegen --code` writes for a
service in that language, which [`check --code`](#check---code) holds against the model. Each
path is relative to the directory of `rdra.toml`. A table names `domain` or `adapter`, not
both.

`codegen <INPUTS> --init <ts|rust|go>` writes the table for you, with a path for the domain code, the
[harness](./codegen.md#the-harness-in-its-own-file), the traces, the probe and the
[skeletons](#the-skeletons) with [their tests](#tests-of-the-values-functions), and prints the commands to run next. It generates no code. The paths
start from the service's directory: `--into <DIR>`, or the nearest one from the model up that has a
`package.json`, `Cargo.toml` or `go.mod`. Where the model has no `rdra.toml` it writes one beside the
model, whose `[model]` name is that directory's. It exits 1 with nothing written when the table is
there, or when a path holds a file, which `codegen --code` would overwrite.

```toml
[code]
schema = "../service/schema.sql"               # export --kind sql wrote it

[code.rust]
domain = "../service/src/domain.rs"
traces = "../service/tests/traces.txt"
conformance_states = 262144

[code.ts]
domain = "../web/src/domain.ts"
traces = "../web/src/traces.txt"
probe = "../web/src/rdra_contract.ts"
service = "../web/src/order_service.ts#OrderService"

[code.go]
domain = "../shop/domain/domain.go"
traces = "../shop/svc/traces.txt"
probe = "../shop/svc/rdra_contract_test.go"    # a _test.go in the service's package
service = "example.com/shop/svc.Service"       # <import path>.<Type>
new = "svc.New()"

[code.obligations]
OneTransaction = "../service/src/db.rs"
```

| Key | Meaning |
|---|---|
| `domain` | The file `codegen` writes for the language. |
| `adapter` | In place of `domain`: the [model adapter](#the-model-adapter) (`codegen --adapter`). Needs `traces`. `fresh` then compares only this file, the traces, and the probe, so the project may rename and edit the domain code it took. |
| `traces` | The conformance traces. With it, `domain` also holds the conformance port and harness (`--conformance`). |
| `conformance_states` | `--conformance-states` of the traces. Default `262144`. Past it the traces take fewer numbers ([The bounds](./codegen.md#what-it-rests-on)). |
| `harness` | A file for the part of `domain` that only tests run: the conformance port and harness, and the tests of the service layer. See [The harness in its own file](./codegen.md#the-harness-in-its-own-file). Needs `domain` and `traces`. Go: in the directory of `domain`, not a `_test.go`. |
| `probe` | The file `codegen --code` (or `--probe`) writes: one line per use case stating that `service` implements its contract (`<UseCase>UseCase`). Rust: a file under the service crate's `tests/`. TypeScript: a `.ts` file in the project; `codegen --code` also writes `tsconfig.rdra.json` in `root`. Go: a `_test.go` in the service's package directory (`package <svc>_test`). `build` needs it. |
| `service` | The type that implements the contracts. Rust: its path, `svc::service::Service`. TypeScript: its file relative to `rdra.toml`, `#`, and the exported type, `../web/src/order_service.ts#OrderService`. Go: `<import path>.<Type>`. |
| `module` | Rust: the path of the generated module in the service's crate, `svc::domain`; the Rust probe needs it. Go: the import path of `domain`'s package; default: the service's import path moved as `domain`'s directory is from the probe's. |
| `new` | An expression that makes a fresh service. With `traces`, the probe also holds the conformance test (`rdra_conformance` in Rust, `TestRdraConformance` in Go) that `run` runs. Rust: required for the test. TypeScript: default `new service.<Type>()`. Go: default `new(<pkg>.<Type>)`. |
| `package` | Go: the package name of `domain` (`--package`), default `domain`. When set, the probe imports the domain package under this name, so an import path whose last element differs builds. |
| `root` | The directory the build runs in and the ledger scans. Default: the nearest directory above `domain` with `Cargo.toml`, `go.mod`, `package.json`, or `tsconfig.json`. |
| `build`, `run` | The command `--code=build` / `--code=run` runs in place of the default, as a list of arguments. Runs only when that level is given on the command line. |
| `seal` | TypeScript: `false` writes `domain` as `codegen --no-seal` does. Default `true`: a state built as an object literal, which skips the transition function and its rule checks, fails `build` (TS2741). Without the seal it builds, and `run`, which compares only what is stored, passes it wherever the traces store the same rows. A service that makes states only through `fromRow` and the transition functions builds the same either way. |
| `tsconfig` | TypeScript: the tsconfig `tsconfig.rdra.json` extends. Default: `tsconfig.json` in `root` when it exists; else `tsconfig.rdra.json` sets `strict` itself. |
| `pbt` | TypeScript, Rust and Go, experimental: the model-based property test `codegen --code` writes, a `.ts` file in the project, a `.rs` file under the crate's `tests/`, or a `_test.go` file in the directory of `probe`, which [`check --code=run`](#the-property-test---pbt) runs unless `--no-pbt` is given. Needs `domain`, `traces` and `service`, in Rust `module` and `new`, and in Go `probe`. |
| `pbt_cases` | The number of generated cases the `pbt` test runs, at least 1; `--pbt=N` overrides it. Default 200. Needs `pbt`. |
| `pbt_seed` | The seed of the `pbt` test's generated cases, `0` to `4294967295`; `--pbt-seed` overrides it. Default 0. Needs `pbt`. |
| `serde` | Rust: `true` adds `::serde::Serialize` and `::serde::Deserialize` to the derives of the data types in `domain`, so the crate needs `serde` with its `derive` feature. Ids go over the wire as their value, and scalars and value sets in the model's spelling (`"paid"`, `"12.50"`); a scalar or value set comes back through its parser, so text the parser refuses fails to deserialize. Rows, records, DTOs, events and run marks are plain structs with each column under its model name. An entity with states goes over the wire as its `<Entity>Row` and comes back through `from_row`, so a row that fits no state fails; a state struct gets no derive, and stays made only by a transition function and `from_row`. The errors, results and dispatcher outcomes, and the conformance types, get none. Default `false`, which leaves the output as it was before the key. |
| `dto` | Experimental: a file for the DTOs of the model's APIs, with what reads and writes them as JSON. See [The DTOs of an API](./codegen.md#the-dtos-of-an-api). Needs `domain`. Rust: a module of the same crate, which needs `serde` with `derive`. Go: in another directory than `domain`, with Go 1.27 or later in `go.mod`. |
| `validate` | Experimental: the DTOs whose reader in `dto` also calls a validator of the service's own, such as `["CreateOrderRequest"]`. `codegen --code` writes `<dto>_validator` beside the `dto` file, in snake case, and never overwrites it. See [Validate a request](./extending-generated-code.md#validate-a-request). Needs `dto`. |
| `http_test` | Experimental: the file with the function that gives a request to the service's router, which `codegen --code` writes once. With it, `check --code=run` sends the calls of the traces through the handlers too. See [The HTTP check](#the-http-check). Needs `dto`, `traces`, `probe` and `skeletons`, and the `Port` of `skeletons` as `service`. |
| `skeletons` | Experimental: the directory of the files you write once, a store per entity and the open values per use case, which `codegen --code` creates and never overwrites. See [The skeletons](#the-skeletons). Needs `domain`, in another directory. |
| `stores` | Experimental: generates the stores and the database of `skeletons` too, over `"memory"`, `"postgres"` or `"sqlite"`, or by `"sqlx"` in Rust, `"sqlc"` in Go and `"reylo"` in TypeScript, which leaves only the open values to you. See [Generated stores](#generated-stores). Needs `skeletons`. With `async`, `"memory"` or `"sqlx"`. |
| `test_database` | The image of a PostgreSQL server, such as `"postgres:17"`: `check --code=run` starts it in Docker for the tests and removes it. See [The database of the tests](#the-database-of-the-tests). Needs stores over PostgreSQL. |
| `value_tests` | Experimental: `true` writes a test beside each values function of `skeletons`, once, for you to fill in. See [Tests of the values functions](#tests-of-the-values-functions). Needs `skeletons` and `traces`. |
| `dialect` | The database of `stores = "sqlx"`, `"sqlc"` or `"reylo"`: `"postgres"` or `"sqlite"`. |
| `sqlx_checked` | Experimental: `true` has the macros of `sqlx` check each statement against a database when the crate compiles. See [Check the statements when the crate compiles](#check-the-statements-when-the-crate-compiles). Needs `stores = "sqlx"`. Default `false`. |
| `async` | Rust: `true` makes the contracts, `ConformancePort` and `CommitStore` async, on `&self` with `Send` futures. See [An async Rust service](#an-async-rust-service). Needs `domain`. Default `false`. |

An unknown key fails every loading command, as under `[check]`. `seal` or `tsconfig` under
`[code.rust]` or `[code.go]` makes `--code` exit 1, and so does `serde` or `async` under
`[code.go]` or `[code.ts]`, either set to `true` in a table with `adapter`, `seal` in a
table with `adapter`, `skeletons` in a table with `adapter` or naming the directory of `domain`,
`stores` without `skeletons`, or `"postgres"` or `"sqlite"` with `async`, `stores = "sqlx"` without
`dialect` or without `async = true`, `stores = "sqlc"` without `dialect` or outside `[code.go]`,
`stores = "reylo"` without `dialect` or outside `[code.ts]`,
`dialect` with other `stores`, `sqlx_checked` without `stores = "sqlx"`, `value_tests` without
`skeletons` or `traces`,
`http_test` naming no `.rs` file in Rust, no `.ts` file in TypeScript or no `_test.go` file beside the `probe` in Go, without `dto`, `traces`, `probe` or `skeletons`, or for a model with no API
that has a `method` and a `path`,
`harness` in a table with `adapter`, without `traces`, or naming the file of `domain`,
`dto` in a table with `adapter`, naming the file of `domain` or `harness`, or in Go the directory of
`domain` or a `go.mod` that asks for less than Go 1.27,
`pbt` in a
table with `adapter` or without `traces`, `pbt_cases` or `pbt_seed` without `pbt`,
`pbt_cases = 0`, a table with neither
`domain` nor `adapter`, one with both, or one with `adapter` and no `traces`.

#### Ceilings

`[code.ceilings]` sets the ceiling constants of the generated code: the largest value of a
column a use case adds to (`sets(UC, E.col == E.col + k)`, `+ F.n`), or of a nullable `Int` column the
model compares and the caller passes a value for (`sets(UC, E.col == present)`), past which the
function returns `Rejected` (`Ceiling_<Entity>_<column>`). Every `codegen` reads it, with or without `--code`,
so `codegen --check` and `check --code=fresh` compare against the code it generates. There is
no flag for it.

```toml
[code.ceilings]
default = 1000000         # every column with a ceiling
"Visit.count" = 99        # one column; overrides default
```

| Key | Meaning |
|---|---|
| `default` | The ceiling of every such column that no other key names. |
| `"Entity.column"` | The ceiling of that column. For a column with a `@range`, the smaller of this and the range's top is the limit. |

A column with a [`@range`](./language-reference.md#value-conditions) has its limit in the model
(`Range_<Entity>_<column>`) and needs no key here.

Without a key, a ceiling is the top of the Int range `check` ran at (`0..5`). `codegen` exits
1, naming `rdra.toml`, on a value below that top (the code would refuse values the model
runs) and on a key that names no such column. The constant's comment
says whether its value comes from `rdra.toml` or from the checked range ([Code
generation](./codegen.md#transition-functions-dispatchers-and-contracts)).

#### An async Rust service

`async = true` in `[code.rust]` makes the Rust contracts, `ConformancePort` and `CommitStore`
async, for a service on an async database crate (sqlx, tokio-postgres). The transition
functions, the dispatchers and the types stay as they are: they do no I/O.

```rust
pub trait PayUseCase {
    fn prepare_pay(&self, order: OrderId) -> impl Future<Output = Result<PayOutcome, PayError>> + Send;
    fn commit_pay(&self, write: PayOutcome) -> impl Future<Output = Result<(), PayError>> + Send;
}

impl PayUseCase for Service {
    async fn prepare_pay(&self, order: OrderId) -> Result<PayOutcome, PayError> { /* ... */ }
    async fn commit_pay(&self, write: PayOutcome) -> Result<(), PayError> { /* ... */ }
}
```

- A service writes each method as an `async fn`. The trait states the future as `Send`, so a
  handler generic over `PayUseCase` runs on a runtime of several threads, and a method that
  holds a value that is not `Send` across an `.await` fails to compile.
- The methods take `&self`, so requests share one service. Hold the pool in it, and no lock
  across a request.
- `CommitStore` takes `&mut self`: implement it on the transaction of the call, and call
  `commit_writes(&mut tx, writes).await`.
- The generated code names no runtime. The harness runs each call through
  `ConformancePort::block_on`, which polls on the test's thread. A service on tokio overrides it
  with its runtime's `block_on`. The test calls `new` once per trace, so share the runtime and
  the pool across calls (a `static` `OnceLock`).
- The contracts return `impl Future`, so there is no `dyn PayUseCase`. The generated code then
  needs Rust 1.75 or later.

Without the key, the contracts are synchronous (`&mut self`). A service on a synchronous driver
(rusqlite) implements them directly and runs them on `spawn_blocking`. An async service can also
keep them: write prepare and commit once as async methods of the service, and implement the
contracts for the test on an adapter that calls `block_on` on those methods. Do not put the
async service behind a mutex to call it through the synchronous contracts from a handler: that
serialises every request.

#### The skeletons
<!-- derived-from ./design/codegen-skeletons.md -->

With `skeletons`, `codegen` also prints the service layer into `domain`, and `codegen --code`
writes the files it leaves to you, each once:

```toml
[code.ts]
domain = "../src/domain.ts"
traces = "../src/traces.txt"
probe = "../src/rdra_contract.ts"
skeletons = "../src/svc"
```

- `<use_case>`, one for each use case that leaves a value open: a function that returns the
  values. Its comment lists them with the columns they go to and the conditions, ranges and formats
  that refuse the call for them. It gets the rows as loaded and the stores of the transaction, and
  refuses the call by returning an error of your own. The comment of `execute<UseCase>` in the domain
  module says what it must not do. That module is written again with the model, and this file is not.
  The id of a new row may be left out: the store numbers it, unless the use case
  [`chooses`](./language-reference.md#choosing-a-value-again-chooses) it. Where ids are all that is left open,
  the file is complete as written.
  An update takes a value from its caller where the model says
  [`chooses`](./language-reference.md#choosing-a-value-again-chooses).
  For a [`.many()`](./language-reference.md#several-rows-in-one-call-many) line it returns the
  first row's values with the others and each further row in a list (`moreOrderLineRows`,
  `more_order_line_rows` in Rust, `MoreOrderLineRows` in Go). Where each line updates a row of its
  own, its comment asks for the order of their ids ([why](./codegen.md#the-skeletons)).
- `<entity>_store`: how the entity's rows are read and written in a transaction. Each method's
  comment says what it does. `nextId` (`next_order_id` in Rust, `NextId` in Go) returns the id of a
  new row: a sequence's next value, or a UUID. `run_store` holds the run marks of split use cases.
  Where a condition depends on rows that are not there, the comment asks for a lock that keeps new
  ones out, or for `SERIALIZABLE`.
- `db`: the transaction type of your database library, `transaction`, and a test database. The comment
  of `Db` in the domain module says when `READ COMMITTED` is enough and when the service needs
  `SERIALIZABLE`.
- Rust also has a `mod.rs`, which is generated on every run. It declares a `dto`
  file in the directory too. For a `domain` or `dto` in a directory below, such as `svc/wire/dto.rs`, it declares `wire`,
  and `svc/wire/mod.rs` is yours to write unless it is the `domain` itself. A `domain` file declares the `dto`
  and the `skeletons` that are in its own directory of modules, such as `src/domain/dto.rs` below `src/domain.rs`.

The generated `execute<UseCase>` (`execute_pay` in Rust, `ExecutePay` in Go) does the rest: it
begins the transaction, loads the rows, asks your function for the values, runs the transition
function, stores what it wrote, and commits. A use case that leaves nothing open has no file;
the service calls its `execute<UseCase>`. It takes a check of the service's own, `allow`, which runs
in the transaction on the rows as loaded, and whose error rolls back and is returned:

```ts
const cancel = await executeCancel(db, { order }, async ({ order }) =>
  order.account_id === caller ? { ok: true, value: undefined } : { ok: false, error: { kind: "NotYours" } as const });
```

That is the place for a rule of who may touch which row, which the model does not have: `by` says
only that the caller is an actor who performs the use case. In TypeScript and Go `allow` is the
optional last argument (Go takes several and asks each); in Rust it is the last argument of
`execute_cancel_if`. The rows of a use case with open values are refused in its values function.

A filled-in values function, in TypeScript:

```ts
export function pay(db: Db<DbError>, args: Readonly<{ order: OrderId }>, at: DateTime): Promise<Result<PayOutcome, PayError>> {
  return executePay(db, args, async () => ({ ok: true, value: { orderPaidAt: at } }));
}
```

`service` defaults to `Port` of `db` in that directory, `new` to the function there that makes one
(`testPort`, `test_port`, `NewTestPort`), and `module` to where `domain` is by `Cargo.toml` or
`go.mod`. In Go, `probe` is then a `_test.go` in the directory of `skeletons`.

`check --code` reads the files for one mark, the call a function nobody has written fails with, and
for their first line. It reports `CodeSkeletonMissing`, `CodeSkeletonUnwritten` and
`CodeSkeletonLeftOver` ([Findings](#check---code)). At `run`, after the traces, the probe also tries each
store by itself: it stores, reads, looks up, updates and deletes rows of the entity in the test
database and compares. A pass prints `stores: each tried by itself`. The traces alone pass a
lookup that loses rows no trace depends on. The rows hold cents and times of day, and another value
in each of two columns of one type, so a store that rounds a value or takes one column for the other
fails. Decimal numbers are compared by value: `1` and `1.00` are one. A `@derived` column holds what
its expression gives; one that reads the primary key is not compared where the store updates rows. A
row that breaks a rule of the model is not tried, and so neither is a mistake
that shows only in such a row.

No trace calls your values functions. A trace holds the values of its calls, so a function that
adds to the stock where it should subtract passes the traces. [Their tests](#tests-of-the-values-functions) are
what checks them, and the run includes the written ones. Where none is written, the coverage statement says so:

```
  not run: 2 hand-written values functions (Pay, Ship2): the traces give the values themselves, so one may compute a wrong value and pass; test them in the service (`value_tests = true` in [code.ts] writes the tests to fill in)
```

A row that an earlier step of a split use case deleted cannot be loaded by a later step that
names it, and `execute<UseCase>` answers `NotFound` there.

#### Tests of the values functions

`value_tests = true` beside `skeletons` and `traces` writes one test for each values function, once, in the
directory of `skeletons`: `pay.test.ts`, `pay.test.rs` or `pay_test.go`. It puts the rows of the model from which
the use case runs in the store, has the call of your function as a comment, and reads back what the store holds.
The comment at its end lists the values the model does not decide.

```ts
  // What the store holds before Pay, from a trace of the model. Change the rows to what you
  // want to test, with unequal numbers: where each is 1, a wrong total looks right.
  await port.seed({
    order: [
      { id: ok(OrderId.parse(101)), status: "placed", paid_at: null },
    ],
  });
  // Call your function as the service does, with what it takes now:
  // const { pay } = await import("./pay.ts");
  // ok(await pay(db, { order: ok(OrderId.parse(101)) }));
  const after = await port.snapshot();
  // Compare `after` with what the call must store, in place of the last line. The model does
  // not decide:
  // - orderPaidAt: DateTime. Written to order.paid_at.
  unwritten("the values of Pay", after);
```

To write one:

1. Change the numbers of the rows, and add rows.
2. Make the call code, with the arguments your function takes.
3. Put what the store must hold in place of the last line.

The call is a comment because you give the function parameters of its own, such as a quantity or the
current time. A test that nobody has written compiles whatever the function takes, so it does not keep the
others from running. A use case that no trace runs gets a test with no rows. A function
that is complete as written, since the store gives its ids, gets none.

`check --code=run` runs the ones that are written, after the model's traces pass, and a failure is
`CodeServiceTest`. The statement names the functions with a test and those without:

```
  your functions: the tests of PayOrder, PlaceOrder passed; not tested: Register, where a wrong value passes
```

A function counts as tested when a test of its file ran and the code of the file, not a comment, names the
function. Otherwise the statement says which of the two is missing. A run in which every test is skipped is
`CodeServiceTest`.

It runs the tests you add to these files too. A file that nobody has written is `CodeSkeletonUnwritten`. Run
them alone as the tests of the service, with `node --test`, `cargo test` or `go test`; over PostgreSQL they
read [`TEST_DATABASE_URL`](#the-database-of-the-tests). The TypeScript ones import `node:test`, so `tsc` needs `@types/node`,
and with `"reylo"` Node needs `--import reylo/register`. In Rust, a `db.rs` that an earlier release wrote for a database lacks
`TestDatabase::database`, which gives a test the `Database` inside: add it, or move the file away and run
`codegen --code` again.

#### The HTTP check
<!-- derived-from ./design/http-check.md -->
<!-- derived-from ./design/http-check-reads.md -->

The traces call the functions of the use cases, not the HTTP handlers in front of them. A handler that swaps two
arguments, or answers 200 for a refused call, passes them. With `http_test`, `check --code=run`
also sends the calls of the traces through the handlers:

```toml
[code.rust]
# domain, traces, probe, dto, skeletons and the rest
http_test = "../tests/support/http.rs"
```

`codegen --code` writes that file once, with one function to fill in. It gives a request to the router of the service in
the process of the test, so no server is started. With axum, a session in a token and `stores = "sqlx"`:

```rust
pub async fn send(db: &Database, request: HttpRequest) -> HttpResponse {
    // The account of the session: an argument of a use case, or a column of a list.
    let account = ["parent_account", "account_id"].iter().find_map(|name| request.left.get(*name));
    let account = account.cloned().unwrap_or_default();
    let mut to = axum::http::Request::builder()
        .method(request.method.as_str())
        .uri(request.path);
    if let Some(caller) = request.caller {
        to = to.header("authorization", format!("Bearer {}", token_for(&caller, &account)));
    }
    let to = to.body(axum::body::Body::from(request.body.unwrap_or_default())).unwrap();
    let said = ticket::app::router(db.clone()).oneshot(to).await.unwrap();
    let status = said.status().as_u16();
    let body = axum::body::to_bytes(said.into_body(), usize::MAX).await.unwrap();
    HttpResponse { status, body: String::from_utf8_lossy(&body).into_owned() }
}
```

With Hono, in `[code.ts]` with `http_test = "../tests/support/http.ts"`:

```ts
export const send = async (db: ReturnType<typeof openTestDb>, request: HttpRequest): Promise<HttpResponse> => {
  // The account of the session: an argument of a use case, or a column of a list.
  const account = request.left["parent_account"] ?? request.left["account_id"] ?? "";
  const headers: Record<string, string> = request.caller === null ? {} : { authorization: `Bearer ${tokenFor(request.caller, account)}` };
  const said = await router(db).request(request.path, { method: request.method, headers, body: request.body });
  return { status: said.status, body: await said.text() };
};
```

In `[code.go]` it is a test file in the directory of the `probe`, `http_test = "../service/http_test.go"`:

```go
func httpSend(ctx context.Context, db domain.TestDb, request domain.HttpRequest) (domain.HttpResponse, error) {
	// The account of the session: an argument of a use case, or a column of a list.
	account := cmp.Or(request.Left["parent_account"], request.Left["account_id"])
	r := httptest.NewRequestWithContext(ctx, request.Method, request.Path, strings.NewReader(request.Body))
	if request.Caller != "" {
		r.Header.Set("Authorization", "Bearer "+tokenFor(request.Caller, account))
	}
	w := httptest.NewRecorder()
	app.Router(db).ServeHTTP(w, r)
	return domain.HttpResponse{Status: w.Code, Body: w.Body.String()}, nil
}
```

`token_for` and `app::router`, `tokenFor` and `router`, are the service's. `HttpRequest` has:

| Field | What it holds |
|---|---|
| `api`, `method`, `path`, `body` | The request, with the body as JSON text |
| `caller` | The actor that performs the use case. Add what says who that is. None (`null`, in Go empty) in the request that tries the API without a caller |
| `left` | The ids of existing rows that the use case takes and the request has no place for, by the name of the function's argument: the account of the session, which `PlaceOrder` takes as `parent_account`. For a list, the `.by` columns that the path does not hold, by their own names. Empty without a caller |
| `page` | The page of a list to ask for, for the APIs that `sends_pages` (`sendsPages`, `httpSendsPages`) names. None (`null`, `nil`) otherwise |
| `rows` | What the store holds, for a rule of the service's own, such as whose order it is |
| `now` | The time the times of the rows are told from |

Each request starts from the rows of its state, in the test database that the traces use. Beside each row that the call names
there is another of the same entity where the rules allow one, so a handler that takes any row, or changes all, fails too.
The answer has to be:

| The call | Status | The rows |
|---|---|---|
| It has no caller, and the API has an `auth` other than `none` | 401 or 403 | Unchanged |
| The DTO, or a parameter of the path, refuses a value | 400 | Unchanged |
| The model refuses it | The one of [the refusal](./codegen.md#the-dtos-of-an-api): 404, 409 or 422 | Unchanged |
| The model runs it | 200 to 299 | The model's. A column that the service fills itself, such as an id or a total, is compared by null or not null alone, and one with `@on_update` not at all |

A condition or a `@range` on a value the service picks itself, such as a total that has to be within the credit of the account,
has no answer in the model. Such a call may run, or be refused for that condition with the rows unchanged. The run counts the
refused ones by API:

```text
  http: 7 calls that run, 8 refused and 0 without a caller, through 2 APIs; refused for a value of the service's own, which the model cannot tell: PartyApi 2
```

The body of a call that runs has to be the DTO of the `response`. Each field that `maps_field` ties to a column has to equal the
stored value of the row the call creates, changes or deletes, the values the service fills itself too: the new id, the total.
A field the DTO does not mark `@null` has to be there, and a `Money` or `Decimal` has to be a text, as in
[the DTO](./codegen.md#the-dtos-of-an-api). Two times are equal when they are of the same second. A field with no
`maps_field`, of another type than its column, or of a row that the call does not take, is named in the coverage and not compared.

Where the service answers a refusal with another status on purpose, say so in `status` of the same file. The code of a
value the DTO refuses is `request`, and that of a request without a caller `caller`:

```rust
pub fn status(refusal: &ApiRefusal) -> u16 {
    match refusal.code {
        "request" => 422,
        _ => refusal.status,
    }
}
```

In TypeScript:

```ts
export const status = (refusal: ApiRefusal): number => (refusal.code === "request" ? 422 : refusal.status);
```

In Go:

```go
func httpStatus(refusal dto.ApiRefusal) int {
	if refusal.Code == "request" {
		return http.StatusUnprocessableEntity
	}
	return refusal.Status
}
```

The values of a request come from `maps_field`, which ties a field of the request DTO, or a parameter of the path, to a
column the use case takes. The check does not match equal names. An API it cannot call is named with the line to add,
and `codegen --code` prints the same lines:

```text
  http: 498 calls that run, 213 refused and 6 without a caller, through 7 APIs
    no call of KeepApi: add maps_field(KeepApi.id, Booking.id)
    only refused calls, so a handler that refuses each passes: LeaveApi
    one value in every call that runs, so a handler that ignores it passes: RoomRequest.floor
```

For each API up to two more calls hold values unlike each other and unlike the ones of the traces, such as `3.25` for a price, and two
different rows where the use case takes two of one entity. Two fields with the same two values to choose from hold each other's in the
second call. Where the stored numbers leave a field one value, as a stock of 1 does a quantity, or the request has a list, one more call
starts from a store whose rows were made with larger numbers. So a field that the handler ignores, rounds or swaps shows. Where no
such call runs, the lines name the fields that hold one value, or the same one.

A use case with `creates(..).many()` creates several rows in one call, so its request has a list:
`lines: List(OrderLineRequest, 1..10)`, with a `maps_field` from the fields of `OrderLineRequest` to the columns of the row.
The check sends such an API requests of up to three items: unlike each other, two that are equal, and ones with an item that the
model refuses or that names a missing row, which has to leave no row at all. A list that starts at more items, `4..10`, gets as many
where the check finds values for them; one that starts above 20 gets no request. A service may write the items in any order: a request whose answer hangs on the order is not sent.
The lines say which of these requests an API did not get. A response is not
compared in a field about the items, since it does not say of which.

**Lists.** A `GET` API of a use case that changes no row is asked for its list where one
[declared read](language-reference.md#query-shapes) says which rows it shows: a `reads` line with `.by`, `.where`,
`.order` or `.page`, of the API itself or of the use case that invokes it.

```rdra
api ListOrdersApi "One's orders" method GET path "/orders" auth bearer
reads(ListOrdersApi, Order).by(account_id).order(created_at.desc).page(cursor)
response(ListOrdersApi, OrderView)
```

The check makes rows for the read: some that it lists, others that differ from them in one column of `.by` or `.where`, and some that
sort alike. The rules of the model that read one row allow each of them, and the rows they belong to are there too, with the
`@default` of an enum such as a status. It asks for the list on no rows, on all of them, by another value of each `.by` column and,
where the API has an `auth`, without a caller.

- A `.by` column that `maps_field` ties to a parameter of the path goes there, directly or as the key of the row it names:
  `maps_field(ListSalesApi.show_id, Show.id)`. Any other is in `request.left` by its own name, such as `account_id`: `send` puts it in
  the session, or in the query. That is the name of the column, where a call that writes has the name of an argument, such as `parent_account`, so a `send` for both reads both.
- The status has to be 200 to 299, for an empty list too, and the rows unchanged.
- The list is the body itself, or its one member that is an array. With several, name it in the response DTO:
  `dto SalesView "Sales" { orders: List(OrderView)  warnings: List(Warning) }`.
- The items have to be those of the model, in its order where the read has an `.order`, or in any order without. Rows that sort alike come by their key where the read has a
  `.page`, from the last on where the last column of the `.order` is `.desc`; without one the check makes no such rows. An item is compared in the fields that `maps_field` ties to a column of its entity.
- The first page has to hold all of up to 10 rows, unless `send` asks for the further ones.

The model does not name the query parameters of a page, so `send` writes them. Say in the same file for which APIs it does:

```rust
pub fn sends_pages(api: &str) -> bool {
    ["ListShowsApi", "ListOrdersApi"].contains(&api)
}
```

The check then asks for the page that the service shows by itself, which may hold fewer rows, and for the whole list by pages of one item and of three.
`request.page` has the `size`, how many items the pages before had (`skip`), and the body of the page before (`last`), none for the first. With a cursor in the body:

```rust
let mut path = request.path.clone();
if let Some(page) = &request.page {
    path += &format!("?limit={}", page.size);
    if let Some(last) = &page.last {
        let last: serde_json::Value = serde_json::from_str(last).unwrap();
        match last["next"].as_str() {
            Some(next) => path += &format!("&after={next}"),
            None => return HttpResponse::end(),
        }
    }
}
```

In TypeScript:

```ts
export const sendsPages = (api: string): boolean => ["ListShowsApi", "ListOrdersApi"].includes(api);
```

```ts
let path = request.path;
if (request.page !== null) {
  path += `?limit=${request.page.size}`;
  if (request.page.last !== null) {
    const { next } = JSON.parse(request.page.last);
    if (next === null) {
      return httpEnd;
    }
    path += `&after=${next}`;
  }
}
```

In Go:

```go
func httpSendsPages(api string) bool {
	return api == "ListShowsApi" || api == "ListOrdersApi"
}
```

```go
path := request.Path
if page := request.Page; page != nil {
	path += fmt.Sprintf("?limit=%d", page.Size)
	if page.Last != "" {
		var last struct{ Next *string }
		if err := json.Unmarshal([]byte(page.Last), &last); err != nil {
			return domain.HttpResponse{}, err
		}
		if last.Next == nil {
			return domain.HttpResponse{}, domain.ErrHttpEnd
		}
		path += "&after=" + *last.Next
	}
}
```

A list ends where `send` returns `HttpResponse::end()`, in TypeScript the `httpEnd` of the harness and in Go the error `ErrHttpEnd`, or with a page of no items.
In Go a list with no items has to be `[]` too: `encoding/json` writes a nil slice as `null`, which is no list. A service that takes an offset needs `page.size` and `page.skip` alone.
A file written by an earlier version has no such function, and works as it is. Add the function to it, and run `codegen --code` again, so that the probe calls it.
The run names the lists with a `.page` that were checked on the first page alone.

A list with a `.range`, `.count()` or `.sum(..)`, and a read of one row by its key, gets no request. The lines name what the
rows do not show, so that a handler may leave it out: a sort by an enum or by nulls, which databases order each their own way, or the filter of
rows marked as deleted, which the stores hold none of.

It calls an API that exactly one use case `invokes`. These calls are not sent, and the lines count them:

- One that the model refuses for what no row shows, such as the id of a deleted row.
- One whose answer changes in the moment after `now`. Set `SETS_CLOCK` (`setsClock`, `httpSetsClock`) in the file to `true` when `send` makes
  `request.now` the current time of the service.
- More than 200 of one API, spread over what they answer.

In TypeScript and Go a request with no answer within 10 seconds is a fault and ends the check, and so is one that leaves the database busy: a handler that begins a transaction inside another
waits for good on the one connection of the test database.

A handler that refuses every request with that status gives the same answers. So an API of which no call ran is the warning
`CodeHttpNeverRan`, and an error with `--deny-incomplete`. The calls with several items in their list count by themselves, since a handler
may refuse those alone. Where the service is right to refuse them all, make it accept some of the rows and values of the calls.

Where no API can be called, the run says so in the warning `CodeHttpUncalled`, and with `--deny-incomplete` it fails.

Each API with an `auth` other than `none` gets one call again without a caller. An API with no `auth` in the model does not, and
the coverage names it.

A pass says nothing yet of the body of a refusal ([the design](./design/http-check.md)). The calls are in `<traces>_http.txt` beside the traces, a generated file
that `fresh` compares.

#### Generated stores
<!-- derived-from ./design/codegen-skeletons.md -->

`stores` beside `skeletons` generates what would otherwise be yours: `codegen --code`
writes `stores.ts` (`stores.rs`, `stores.go`) on every run, with every entity's store, the run
marks and events, and the transaction, and writes no `<entity>_store` or `run_store`. `db` is still
written once, and is complete: the service builds, runs, and passes `check --code=run` before you
write a line. What stays unwritten is the open values of each use case.

| `stores` | The rows are in | Driver of `db` in TypeScript, Rust and Go |
|---|---|---|
| `"memory"` | the process | none |
| `"postgres"` | PostgreSQL | `pg`, `postgres`, `pgx` through `database/sql` |
| `"sqlite"` | a file | `node:sqlite`, `rusqlite`, `modernc.org/sqlite` |
| `"sqlx"` | the database `dialect` names | Rust only: `sqlx`, for `async = true` |
| `"sqlc"` | the database `dialect` names | Go only: `pgx/v5` with its pool, or `modernc.org/sqlite`, below the code `sqlc` makes |
| `"reylo"` | the database `dialect` names | TypeScript only: `pg` with its pool, or `node:sqlite`, below `reylo` |

`codegen --init` sets `"memory"`.

**A deleted row's id.** No new row takes it, but for a key over several columns, which names a fact
that may hold again: a student enrolls, withdraws, and enrolls again. Under
`@soft_delete` the row is there still, so its key stays taken. A store finds run marks and events by the
key: what a split use case began on the deleted row, or an event raised on it, counts for the new one.
`--code=run` holds each store to the same, also one you wrote.

**In memory.** The rows are gone when the process ends, which fits a prototype and the
tests of the code that calls the service. A transaction works on a copy of the rows, so one that
fails leaves nothing. In TypeScript and Go, transactions run one at a time: do not begin one inside
another's body. In Rust a transaction borrows the `Database`; with `async = true` a `Database` is
shared by its clones, and `commit` fails when another transaction committed after this one began.
A new row's id is one more than the highest id so far, as text where the id is a `String`.

**Over a database.** The project adds the driver, and `db` opens the database: `openDb(url)` in
TypeScript, `Database::open(url)` in Rust, `Open(url)` in Go; SQLite takes the path of the file. The
tables are the ones `export --kind sql` writes for the same dialect. The stores need a few more, for
events, run marks, the ids of deleted rows and the numbering of new ones: run the statements of
`storeTables` (`STORE_TABLES`, `StoreTables`) in the same migration. Each does nothing where its
table exists.

**By `sqlx`.** `stores = "sqlx"` with `dialect = "postgres"` or `"sqlite"` is for an async Rust
service, and runs over the same tables, with the same locks:

```toml
[code.rust]
async   = true
stores  = "sqlx"
dialect = "postgres"
```

Each statement is a file in `sql/queries` beside `stores.rs`, written on every run: read there what the
service runs, and use one with `sqlx` elsewhere. `stores.rs` has a struct for a row of each entity,
`OrderDbRow`, which `TryFrom` checks and turns into the row of `domain`. A query of your own that selects
the same columns, written as in `order_load.sql`, can use both. `STORE_SCHEMA` holds the statements of the
stores' own tables: run it with `sqlx::raw_sql`. `Database` holds a pool, so the requests share one, and
its clones too.

```toml
[dependencies]
sqlx  = { version = "0.9", default-features = false, features = ["derive", "postgres", "runtime-tokio"] }
tokio = { version = "1", features = ["rt"] }
```

A server that is reached by TLS needs one of the crate's TLS features too, such as `tls-rustls`: without
one, `sqlx` connects unencrypted unless the URL asks for TLS, and then fails.

A build needs no database: the statements are checked when they run, which `check --code=run` does.
`check --code=fresh` fails on a file in `sql` that was edited, or that the code no longer runs. An amount,
a date and an enum's value cross as text, as `domain` holds them.

<a id="check-the-statements-when-the-crate-compiles"></a>
**Check the statements when the crate compiles.** With `sqlx_checked = true` beside `stores = "sqlx"`,
`stores.rs` and `reads.rs` call `sqlx::query_file_as!` and `sqlx::query_file_scalar!`, which compare each
statement with a development database. The crate then compiles only where the tables, the columns, their
types and their nullability are what the model says. Use it where the database has migrations of its own, which can
drift from the model.

```toml
[code.rust]
async        = true
stores       = "sqlx"
dialect      = "postgres"
sqlx_checked = true
```

1. Name the feature `macros` of `sqlx` in place of `derive` in `Cargo.toml`.
2. Make a development database from the schema and `sql/store_schema.sql` beside `stores.rs`, which holds
   the stores' own tables. The file is there after the first `codegen --code`, where the model needs one.
3. Name that database in `DATABASE_URL`, in the environment or in a `.env` file beside `Cargo.toml`:
   `postgres://..`, or `sqlite://` and the path of the file.

```console
$ rdra-ish codegen model --code
$ rdra-ish export model --kind sql --dialect postgres -o schema.sql
$ cat schema.sql src/shop/sql/store_schema.sql | psql -v ON_ERROR_STOP=1 "$DATABASE_URL"
$ rdra-ish check model --code=run
$ cargo sqlx prepare
```

`cargo sqlx prepare`, of `sqlx-cli`, writes what the database said into `.sqlx/`. Commit that directory, and a
build without `DATABASE_URL`, such as one in CI or in an image, reads it in place of a database. Run it
again after each change of a statement or of the database.

- A build that the database does not fit fails with `CodeSqlUntyped` in `check --code`. A column of another
  number type can show as a plain type error of `stores.rs` instead.
- Cargo does not see that a database changed. `check --code` compiles the stores again on every run; with
  `cargo check` alone, run `touch src/lib.rs` first.
- The database does not say whether a value it computes can be null: an enum, an amount, a date or a time read
  as text, a `@derived` column, and in SQLite an integer of the key. The statement states it from the
  model there (`AS "total!"`), so the build does not notice a column of these that became nullable. A null in
  it is an error when it is read. On PostgreSQL the name of such a column has at most 62 bytes, since the
  `!` counts.
- SQLite gives no types for the parameters. The build compares their number alone.

**By `sqlc`.** `stores = "sqlc"` with `dialect = "postgres"` or `"sqlite"` in `[code.go]` puts the stores
over the Go code that [`sqlc`](https://sqlc.dev) makes of the statements, on the same tables and with the
same locks:

```toml
[code.go]
stores  = "sqlc"
dialect = "postgres"
```

`codegen --code` writes `sqlc.yaml`, `sql/schema.sql` and the query files in `sql/queries` beside
`stores.go`. Then run `sqlc generate` in that directory: it writes the package `sqlcgen`, which
`stores.go` calls, so commit it with the rest. Install `sqlc` 1.31 or 1.32, which this is tested with.

```console
$ rdra-ish codegen model --code
$ (cd internal/shop && sqlc generate)
$ rdra-ish check model --code=run
```

After a change to the model that changes a statement or a column's type, `codegen --code` says to run
`sqlc generate` again. `check --code` fails with `CodeSqlcStale` until you have: Go code of an older
statement can still compile when only a lock or a condition in the SQL differs. The check compares the
text and needs no `sqlc`.

- The structs of `sqlcgen` have the id and enum types of `domain`. `stores.go` checks each row that it
  reads and turns it into the row of `domain`.
- Put a query of your own in another file of `sql/queries`: `sqlc` makes a method of it beside the
  generated ones, and `codegen` leaves the file alone. `sqlc.yaml` and the generated files are written on
  every run. A struct that `sqlc` makes for your query alone prints its `@personal` and `@secret` columns
  as they are.
- On PostgreSQL `Database.Pool` is a `*pgxpool.Pool`, and on SQLite `Database.DB` is a `*sql.DB`. Run the
  statements of `StoreTables` in the migration, as for the other stores.

**By `reylo`.** `stores = "reylo"` with `dialect = "postgres"` or `"sqlite"` in `[code.ts]` puts the stores
over `.sql` files that TypeScript imports, on the same tables and with the same locks.
[`reylo`](https://reylo.dev) is a content mapper of TypeScript 7.1: it gives each file the types that a
development database infers for its parameters and rows, so `tsc` fails where a statement and the schema
do not fit.

```toml
[code.ts]
stores  = "reylo"
dialect = "postgres"
```

It needs Node 24, TypeScript 7.1 and `reylo`; this is tested with `typescript` 7.1.2 and `reylo` 0.13.0.
Set the project up once:

1. On Node 24 or later, install the version by name: `npm install reylo@0.13 && npm install --save-dev typescript@7.1`.
   On an older Node a bare `npm install reylo` installs 0.0.0, a placeholder with no code, since that release
   alone does not ask for Node 24. `check --code=build` then reports `CodeReyloEmpty`.
2. Add the mapper to `tsconfig.json`: `"contentMappers": [{ "package": "reylo" }]`. `tsc` runs it only with
   `--runExternalCode`.
3. Make a development database from the schema and the files of `sql/schema` beside `stores.ts`, which hold
   the stores' own tables, one statement each. `sql/schema` is there after the first `codegen --code`.
4. Name that database in `DATABASE_URL`, or as `direct_url` in `.reylo.yaml`.

```console
$ rdra-ish codegen model --code
$ rdra-ish export model --kind sql --dialect postgres -o schema.sql
$ cat schema.sql src/shop/sql/schema/*.sql | psql -v ON_ERROR_STOP=1 "$DATABASE_URL"
$ rdra-ish check model --code=run
$ node --import reylo/register src/main.ts
```

Bring the development database up to date after a change to the model, before `check --code=build`. The
build fails with `CodeSqlUntyped` where a table or a column is missing.

- Node loads a `.sql` file by `--import reylo/register`, or a bundler does by the plugin `reylo` has for it.
  `reylo/register` needs the development database or the analyses in `reylo/.cache`, which a type check
  fills. `reylo` keeps that directory out of git, so copy it into the image that runs the service.
- `check --code` passes the two options itself, unless `build` or `run` in the table replaces its command.
- `openDb(url)` opens a `pg` pool, or a file of `node:sqlite`. Its `reader` is what the declared reads run on:
  the pool, or a second connection to the file that only reads and does not see what a transaction has not
  committed.
- `reylo` reads dates and times in PostgreSQL's `ISO` style alone, which is the default. A server with another
  `DateStyle` needs it set on the database or the role.
- Put a query of your own in another directory than `sql`: `check --code=fresh` reports a file there that the
  model does not generate.

**The declared reads.** With `"sqlx"`, `"sqlc"` or `"reylo"`, a model with a
[declared read](language-reference.md#query-shapes) gets `reads.rs`, `reads.go` or `reads.ts` too, which
has a function for each, and its statements in `sql/reads`, or `sql/queries/reads.sql` for `sqlc`. A `reads` line with no method after it says only
which entity a use case reads, and gets none.

```text
reads(ListOrders, Order).by(customer_id, status).order(created_at.desc).page(cursor)
```

```rust
let mut query = ListOrdersOrderQuery { customer_id, status: OrderStatus::Paid, after: None, limit: 20 };
let page = list_orders_order(&db.0, &query).await?;   // page.rows: Vec<OrderRow>
query.after = page.next;                              // None after a page that is not full
```

```go
query := svc.ListOrdersOrderQuery{CustomerId: customer, Status: domain.OrderStatusPaid, Limit: 20}
page, err := svc.ListOrdersOrder(ctx, db.Pool, query) // page.Rows: []domain.OrderRow
query.After = page.Next                               // nil after a page that is not full
```

```ts
const query = { customer_id, status: "paid", limit: 20 } as const;
const page = await listOrdersOrder(db.reader, { ...query, after: null }); // page.value.rows: OrderRow[]
if (page.ok && page.value.next !== null) {                                // null after a page that is not full
  await listOrdersOrder(db.reader, { ...query, after: page.value.next });
}
```

- The function takes a pool, a connection or a transaction (`&mut *tx.0` in Rust). It locks nothing: a use case
  that decides on a row reads it through its store.
- `<Name>Query` has a field for each value of the call: the `@tenant` column, the `.by` columns, `_from` and
  `_to` of a `.range`, `limit`, and `offset` or `after`. The rows of a soft-deleted entity that are deleted
  are on no page.
- A read by a use case returns the rows of `domain`. A read by an API whose `response` maps columns returns
  `<Name>Item` with those alone, named by the fields of the DTO. `.count()` returns `i64`, `int64` or
  `number`, and `.sum(column)` an `Option`, a pointer or a value that is `None`, `nil` or `null` for no row.
- `Debug`, and `fmt` in Go, print a `@personal` or `@secret` value as `[REDACTED]`; the fields hold the
  values as they are. In TypeScript a query and an item are plain objects, which print every value.
- A second read of one entity by the same source has `_2` after its name (`2` in Go and TypeScript), in the order of the
  model.
- SQLite holds a `DateTime` as text and compares it as text. The generated stores write each one in UTC with
  six digits after the second (`2026-12-27T09:00:00.000000Z`), so a key, a sort and a range go by the time
  whatever the offset it was given with. SQL of your own that writes a `DateTime` has to use that form.
- SQLite does not round an amount to the scale of its column, so the generated stores do before they write
  it. Round an amount that SQL of your own writes: a page that begins after a finer one can skip a row or
  repeat one.

`check --code=run` calls each of these functions in the test database, on rows made for the read, and
compares what it returns with what the model says. It works the answer out without SQL. The rows
hold one that meets every condition, and others that differ from it in one column each: another
tenant, both edges of a range, a null, a deleted row. The rest tie in the columns of the sort or hold
nulls there. Each function is called on no rows, with another value of each argument, and page by page
at one row, three rows and all of them. A pass prints how many reads it called:

```
  reads: 15 of 15 declared reads called on rows made for each (conditions, sort, pages, totals)
```

A failure is `CodeConformance`, and names the call and the first line that differs: `listOrdersOrder(customer_id:
10, status: paid, limit: 3): line 2 of the answer: want .., got ..`. The rows are rolled back after each read.
The check does not see who calls the function: that a screen passes the right tenant is for the
service's own tests. The names in the rows sort alike in every collation, so the check says nothing of how
your database sorts other text.

For every database:

- PostgreSQL runs each transaction at `READ COMMITTED`. The stores lock every row a condition reads, so
  what the call decided on is still true when it commits:

  | Row | Lock | What waits for it |
  |---|---|---|
  | One the use case may write | `FOR NO KEY UPDATE` | A call that writes the row or reads it for a condition |
  | One it only reads | `FOR SHARE` | A call that writes the row |
  | The parent of rows a condition counts or finds absent (`.none`, at most two) | `FOR UPDATE` | The same, and a call that adds a row below it |

  The last lock works through the foreign keys that `export --kind sql` writes: a table without them
  lets a new row in. The generated stores lock the whole table (`SHARE ROW EXCLUSIVE`) where a condition
  ranges over rows that no key links to the call's own.
- These locks last until the transaction ends, so keep slow work, such as a call to another service, out
  of a values function. The third one makes calls below one parent take turns, whichever rows they add.
- Two calls that each wait for a row of the other fail with `40P01`. In TypeScript and Go, `transaction`
  runs its body again, up to seven times, so a values function may run more than once for one call. In
  Rust the call returns the error, and the caller runs it again. `Database` is one connection there, so
  give each worker its own; with `"sqlx"` it is a pool, which they share.
- The locks cover what the model's conditions read. A values function that reads more through the
  stores holds the rows it finds, and not the absence of others. Where that is not enough, change the
  level in `db` to `SERIALIZABLE` for the whole service: PostgreSQL finds a conflict only between
  transactions that all run at that level. Calls then also fail with `40001`, which `transaction` treats
  as it does `40P01`. `check --code` warns of such a read (`CodeReadUnlocked`) in a file that calls
  `execute<UseCase>`. It finds the call by its text, so it does not see one in a helper of another
  file, a store kept in a variable of another name, SQL of your own, or a row that `load` did not find.
- <a id="members-on-several-rows"></a>The PostgreSQL stores have members on several rows, for a use case with
  [`.many()`](./language-reference.md#several-rows-in-one-call-many): `loadMany`, `readMany`, `insertMany`,
  `updateMany` and `nextIds` (`load_many_<entity>` and `next_<entity>_ids` in Rust, `LoadMany` in Go). Each is one
  statement whatever the number of rows, which go to it as one JSON parameter. A store of your own may leave them
  out: `execute<UseCase>` then runs the member on one row for each. `check --code=run` tries those a store has.
  Where a condition follows keys down from the row a call loads (`.none(Token.status == live).along(Member, Session,
  Token)`), the stores also have a lookup by many values (`byMemberIdMany`, `<entity>_by_member_id_many`,
  `ByMemberIdMany`) and `holdMany`, which locks the rows found. The call then runs at most two statements a table,
  whatever the number of rows.
  SQLite runs in the process of the service, so its stores leave them out.
- SQLite takes the write lock when a transaction begins, so transactions run one at a time.
- A new row's id is the next value of a sequence in PostgreSQL, which leaves gaps, and one more than
  the highest id in SQLite. An id that is a `String` gets a UUID where the column has room for one, and a ULID where its key is a [`ulid`](./language-reference.md#text-formats).
- A rule only the database checks, such as a unique index over a name, fails the call as
  `StoreFailed`. The rows of one commit are written one after another, and PostgreSQL checks a unique
  index at each statement: a use case that moves a unique value from one row to another fails where
  the row that takes it is written before the row that gives it up.
- Every generated store, in memory too, rounds alike what has more digits than the column holds: an
  amount to the scale of its column, half a unit away from zero, and a time to six digits of a second. The
  row the call returns has the values it was given until it is read again. PostgreSQL may round a time that is
  exactly between two microseconds the other way.
- SQLite has no exact decimal type: a `Money` or `Decimal` of more than 15 digits is rounded. The tables of
  `export --kind sql` refuse one past 1e308, which SQLite holds as `Inf` and no store can read back.
- A commit writes a new row before the rows whose keys may name it, and deletes a row after them, as the
  foreign keys of `export --kind sql` need. Two rows whose keys name each other cannot be created in one
  call: create one, and link it to the other in a later use case. A call that deletes a row and writes
  one that still names it through `.on_delete(cascade)` fails.
- The database computes a `@derived` column, as `export --kind sql` declares it: the stores read it
  and never write it. Where a function takes such a value from its caller, the row it returns holds
  the caller's value until the row is read again. A column that reads `now` cannot be computed there,
  so the stores write it. Refused are: a column without `@null` whose expression is null where a column
  it reads is null (mark it `@null`), one that compares a `Date` with a `DateTime`, and for PostgreSQL one
  that compares two inline `Enum`s, or a `DateTime(local)` with a `DateTime`, or reads over 1,000 columns through other `@derived` ones.
- `check --code=run` uses a [database of its own](#the-database-of-the-tests), which it empties.

##### The database of the tests

For SQLite it is in memory. For PostgreSQL the tests need a server. Name an image in the table, and
each run starts one in Docker, on a free port, and removes it:

```toml
[code.rust]
test_database = "postgres:17"
```

`TEST_DATABASE_URL` names a server of yours instead, and goes first where both are there. The tests make
temporary tables in it, and touch no other table. `cargo test`, `go test` and `node --test` by
themselves read this variable too, so set it to one server while you work on a function:

```sh
docker run -d --name testdb -e POSTGRES_HOST_AUTH_METHOD=trust -p 127.0.0.1:5433:5432 postgres:17
export TEST_DATABASE_URL=postgres://postgres@127.0.0.1:5433/postgres
```

A run looks for the server first, and ends with `CodeTestDatabase` in seconds when there is none. The container ends
with the run, also when you stop it with Ctrl-C. A `run` command of your own gets the variable too. Without
`test_database` and the variable, such a command has to find its server itself, and the tests of your
functions do not run: the statement says so.

To move from memory to a database, change the key and delete `db.*`, and `codegen --code` writes both
again. To write the stores yourself, remove the key, `stores.*` and `sql`: `codegen --code` then writes a
file for each store to fill in. `db` is yours by then, so write its `transaction` too. Where you add
the key to a table that had hand-written stores, `check --code` lists them as left over, and `db`,
which imports them, is yours to change: delete it to have it written again.

#### The model adapter
<!-- derived-from ./design/code-check.md#the-black-box-model-adapter -->

A project that changed the domain code it took (renamed it, split it, wrote its own) can no
longer pass `fresh` on it, and its service no longer implements the generated port. It binds
the service to the traces through a model adapter instead: `adapter` in the table, written
by `codegen --adapter`. The file holds plain data and no type of the domain code:

- `ModelState`: per entity, the rows with their id and the columns the model tracks (a
  column whose value the model ignores is a bool, set or not), the pending run marks, and
  the raises a triggered use case reads.
- `Call`: one case per use case action, with the ids, the event, the inputs and the choices
  the traces give.
- `ModelAdapter`: `reset`, `seed(ModelState)`, `observe() -> ModelState`, and
  `invoke(Call)`, which says the call ran or the kind of refusal (`NotEnabled`, `NotFound`,
  `Rejected`, `InvalidArgument`), or `StoreFailed`, which the harness reports as a failure of
  the service. Optional, and only as a pair, `prepare(Call)` and `commit()` split a
  call for the traces' interleaved commits (Rust: `split()` returns the adapter as a
  `SplitAdapter`; Go: the adapter also implements `SplitAdapter`; TypeScript: optional
  members, and each method may return a promise). `invoke` must do what `prepare` then
  `commit` do: the traces' plain calls go through `invoke` only, so nothing else shows that a
  commit ever stores its write.
- `conform` / `Conform`: the harness. It reads the same traces as the port's harness and
  reports a difference in the same words.

The service implements `ModelAdapter` over its own code; `service` names that type, `module`
the adapter file's module (Rust) or import path (Go, which puts the file in a package of its
own named by `package`), and `new` makes one. The probe then holds only the conformance test,
and the self-check runs through it. The adapter picks the values of the columns the model
does not track when it seeds, and it must reach the real store (H3).

### Per-entity instance counts
<!-- constrained-by #project-manifest -->

`--instance-count` gives every entity the same number of slots. `--instances <Entity>=<n>`
gives one entity its own, `1..=255`, and is repeatable:

```sh
rdra-ish verify model/ --instances Loan=4      # two slots of everything, four of Loan
rdra-ish verify model/ --instance-count 1 --instances Loan=3 --instances Room=3
```

- `check`, `states`, `verify`, and `export --kind tla` take the flag. `instances` under
  `[check]` sets it for `check`, `states` and the generators; under `[verify]`, for `verify` and `export --kind
  tla`. A flag replaces the table's count of its entity and keeps the others. An id that names
  no entity is an error that lists the entity ids.
- The generators (`codegen`, `next`, and the lifecycle gate of the outputs) take no flag. They
  run as `check` with no flag does, so a model that needs two rows of an entity, such as an
  approval by two people, needs the table under `[check]`. So does the language server.
- An entity of which one call writes several rows by their role, such as both accounts of a transfer, gets that many
  slots where the flags and the table give it no count of its own
  ([Rows by their role](./language-reference.md#rows-by-their-role-role)).
- The `bounds:` and final lines name each count: `OK: no errors within 2 instances per entity
  (Loan=4), Int 0..5`. The TLA+ module's header names them, and the entity's id set is
  `Loan_Ids == 1..4`. The largest count sets the default `--max-patterns`.
- A pre-existing child that starts linked to the parent slot of its own index (a 1:1 key, or
  a `1..` range under a pre-existing parent) needs as many slots as its parent; other counts
  are the `IdentityStartSlots` error.
- A counted rule names the count it needs. `.at_most(3, Loan)` and a card `0..3:1` break only
  with four rows of `Loan`; below that the `Vacuous_*` warning ends `(Loan has 2 slots;
  --instances Loan=4 gives it 4)`. `.at_least(3, Loan)` and `.exactly(3, Loan)` with fewer
  slots draw the `CountAboveBound` warning with the same flag (see
  [Counted quantifiers](./language-reference.md#counted-quantifiers)).

### Memory limit
<!-- constrained-by #project-manifest -->

By default a run has no memory limit. `--memory`, or `memory` in `rdra.toml`, sets a hard one:
once the process holds more, the run ends at once with an error and exit code 1.

| Command | Limit |
|---|---|
| `check`, `states`, `refines` | `--memory`, else `memory` under `[check]`, else none |
| `verify` | `--memory`, else `memory` under `[verify]`, else none |
| `codegen`, `next`, `diagram --kind state`, `export --kind tla` | `memory` under `[check]`, else none; no flag |

The other outputs do not explore. A **size** is a whole number and a binary unit: `4GiB`,
`512MiB`, `64KiB`, `1TiB`. `G` and `GB` mean `GiB`, and likewise `K`, `M`, `T`. A bare
number, `0`, and a fraction are refused.

```text
$ rdra-ish verify samples/insurance-claim-ops --memory 100MiB
error: memory limit 100MiB reached: the process holds 104MiB, so the run ended without a result; raise it with --memory or `memory` under [verify] in rdra.toml, or leave it out for no limit
result: tool_error
```

**The limit changes no result.** A run that stays within the limit prints what it prints without
one. Where memory gets short, the search for deadlocks goes over the moves of a cone again and
again instead of listing them backward, which takes less memory and more time. A run that passes the
limit ends with no result, even for the checks it had decided. To stop a large cone and keep the rest of the run, use
`--max-states`.

**What the limit counts.** The memory of the `rdra-ish` process that is in RAM, read every
10 ms: the peak resident set on Linux, the peak working set on Windows, the physical footprint
on macOS. A run can pass the limit by what it allocates in that time. The process holds some
tens of MB before it explores anything. On a system where it cannot be read the run warns and
goes on without the limit.

**With no limit** a run takes what its cones need. BFS stores every state, and the symbolic
engine held 5 to 20 GiB on the cones that reach its default [work budget](#work-budget). When
the machine has too little, the operating system may slow down or kill the process, with no
message from `rdra-ish`. Set a limit a little under what the machine can spare to get the error
above instead.

- **TLC** (`verify --with-tlc`). The TLC cone runs get half the limit (at least `64MiB`) and
  this process the rest, as its hard limit; a cone run that starts once BFS has ended, and the
  whole-model property runs, may take all of it. With no limit, TLC's runs share `20GiB` the
  same way, since a JVM needs a heap size, and this process has no limit. Each
  run counts its `-Xmx` plus `256MiB`. A run's heap is 512 MiB per MiB of module text in whole
  GiB, at least `1g` (cone) or `2g` (whole model), at most the share. A run starts once its
  heap fits beside the running ones, or when none runs. A run that runs out of memory runs
  once more at twice its heap if the share holds it (`rerun at -Xmx<2h> after -Xmx<h> ran out
  of memory`), else it is a `tool_error`. A module that needs more than the share is not run:
  a `tool_error` naming the heap. `RDRA_TLC_HEAP` or an `-Xmx` in `JAVA_TOOL_OPTIONS` sets the
  heap as given, with no rerun. A `--memory` that leaves this process nothing beside `64MiB` of
  TLC heap is refused. A run that passes its limit ends the TLC runs that go.
- **TLC's cores** (`verify --with-tlc`). Each TLC run holds its `-workers` of the cores while
  it goes. A run gets one worker per 50,000 states BFS counted in its module, from 1 to 8. A
  run BFS has not counted gets 8 on 16 cores or more, and otherwise the cores divided among
  the runs left. When memory, not the number of runs waiting, bounds the
  runs at once, a run gets the cores divided among those that fit, up to 32. The largest runs
  start first. A run starts once the cores for its workers are free and its heap fits, or
  when none runs, and a smaller run does not pass it. Whole-model runs go 2 at once.
  `--tlc-workers` and `--tlc-jobs` set the workers and the most runs at once; see
  [docs/design/tlc-scheduling.md](./design/tlc-scheduling.md).
- **z3** (`verify`, unless `--no-prove`). The proof starts once the safety cones are decided and runs
  beside the property and whole-model passes, on one z3 process per `RDRA_JOBS` (default:
  the cores, at most 8). Each process holds one core in the TLC runs' count while the proof
  runs, so under `--with-tlc` the runs that start meanwhile leave those cores free. Their
  memory is not counted and is not bounded by `--memory`: 29 to 63 MB per process on the
  samples at their `// expect` bounds (z3 5.1.0, `RDRA_JOBS=1`). Allow for it beside the
  limit, lower `RDRA_JOBS`, or pass `--no-prove`.
  z3 at its own `memory_max_size` exits, which would end the proof.

### Work budget

[The symbolic engine](./design/symbolic-engine.md) counts a cone's states without storing
each of them, so it can decide a cone far past what BFS can hold. The work budget bounds what
it spends on one cone, or on the sub-lifecycle that reduces one, before it gives up and
leaves the cone to BFS. The budget is `verify --work <UNITS>`, else `work` under `[verify]`,
else `RDRA_ISH_SYMBOLIC_WORK`, else `500000000` on a cone and `100000000` on the
sub-lifecycle that reduces one: a stop there leaves the cone unreduced, not undecided. No other command has the setting: `check`
and `states` run the engine on the cones of rules under the default.

A **unit** is work, not time, so a cone stops at the same point on every machine: 2 for each
question the engine asks about a use case's steps, 1 for each 40 relation cells it builds, and
2 for each node of its diagram and up to 1 for each step of its walks over it. A unit took 0.2 to 1.1 µs on the samples and up to 2.7 µs on
a larger model, so the default ends after about 1 to 10 minutes a cone, or 20 minutes at the
slowest.

A cone that ends `not decided` after the engine stopped at the budget says so, with where BFS
then stopped:

```text
  whether some Panel can get stuck at status = open is not decided: on the Panel cone the symbolic engine stopped at its work budget (200 units; raise it with --work or `work` under [verify] in rdra.toml), and explicit BFS at 8000000 states, as it cannot finish the cone
```

When the engine had already counted more states than BFS can finish (100,000,000, or fewer where
their store would pass 10 GiB), or BFS had stopped at 8,000,000 states before the engine went
on, BFS runs up to 8,000,000 states only, or 10 GiB of store. It still reports each violation it
meets. Otherwise BFS runs to its end.

An invariant cone that BFS left so before a violation is decided when z3 proves every rule in
it for any number of rows. It reads `ok`, counts as decided, and still says where BFS stopped:
`ok (8000000 states, BFS stopped, as it cannot finish the cone, decided by proof: z3 proved every
check for any number of rows)`. A cone with an `after` assertion, with a rule z3 leaves
unproved or out of scope, or stopped at `--max-states` stays `not decided`. See
[Proofs for any number of rows](./formal-verification.md#proofs-for-any-number-of-rows).

Past the default budget the engine often needs much more memory: the cones measured held 5 to
20 GiB at 500,000,000 units. Nothing mentions the budget when the cone was
decided all the same, or when it stopped at `--max-states`: it then holds more states than
that cap, whatever the budget.

---

## `fmt`

Format `.rdra` files.

```
rdra-ish fmt <INPUTS...> [--write | --check]
```

| Flag | Default | Meaning |
|---|---|---|
| `--write` | off | Rewrite the files in place. |
| `--check` | off | Change nothing; print a `needs formatting:` row per file that differs and exit 1. |

Without a flag, the formatted source goes to stdout, each file under a `// <path>` line when
there are several, and no file changes. **Exit codes:** `1` on a parse error or under
`--check` when a file differs, else `0`.

`fmt` reprints the parsed file. It keeps the model, identifiers, labels, metadata values,
columns, predicates, chains, tuples, and comparisons; a second run changes nothing. A
[deprecated form](./language-reference.md#deprecated-and-removed-forms) prints in its current
form, so `fmt --write` migrates it; a removed form is a parse error. The layout:

- The `module` line, one blank line, the `import` lines as one block, one blank line.
- A declaration whose only clause is `description` keeps it on its line while the line is at
  most 120 display columns (a wide character, such as most Japanese text, counts as two; a
  trailing comment does not count). Otherwise each clause gets its own line, indented two
  spaces, as do entity and DTO columns and variation values.
- A declaration on several lines is set off by one blank line each side. Between one-line
  items the source's grouping stands: a blank line is kept (several become one), none is
  added. Ids are not aligned.
- Annotations use compact spacing; a predicate call keeps its chain on one line, except
  `refines(...)` and `overlays(...)`, whose chain methods each get their own line, indented
  two spaces; the `.by(...)`, `.commit(...)` and `.retries(...)` of an `.implements(...)` stay on
  its line.
- A trailing comment stays at the end of its line; an own-line comment stays above the line
  after it. A comment from a line `fmt` joins moves above its item.

---

## `diagram`

Write one RDRA diagram as Mermaid text (`.mmd`).

```
rdra-ish diagram <INPUTS...> [--kind <KIND>] [--buc <ID>]... [--event <ID>]...
                 [--usecase <ID>]... [--entity <ID>]... [--actor <ID>]...
                 [--node-kind <KIND>]... [--edge-kind <KIND>]...
                 [--title] [--legend] [--format mermaid] [-o <OUT>]
rdra-ish diagram <INPUTS...> --all [--title] [--legend] -o <DIR>
```

The text is written for a reader that redraws it, a person or a tool, under the
[encoding contract](#encoding-contract): a `%%` header, node ids `<kind>__<DSL id>` that are the
same in every kind, a `:::<kind>` tag and a shape per kind, the RDRA layer names, and the
predicate names as edge labels where the ends do not already say the relation. Colours and
direction mean nothing beyond the tag.

| Flag | Default | Meaning |
|---|---|---|
| `--kind <KIND>` | `rdra` | One of the [kinds](#kinds). |
| `--buc <ID>` | whole model | Draw what the BUCs reach, the union over every id; repeatable; every kind. The [kinds](#kinds) table says what each keeps. |
| `--event <ID>` | whole model | Draw the causal chains starting at the named events; repeatable; every kind. |
| `--usecase <ID>` | whole model | Draw these use cases; repeatable. `usecase`, `robustness`, and `sequence` (which needs exactly one, `--buc`, or `--event`). |
| `--entity <ID>` | whole model | Repeatable. `state`: these entities' state models, every lifecycle column, whole (an entity with none is an error). `er`, `information`: these entities and those a `relate` joins to them. `usecase`, `robustness`: the use cases that read or write them, through an API included. |
| `--actor <ID>` | whole model | The use cases the actors perform, directly or through a BUC; repeatable. `usecase` and `robustness`; an actor that performs no use case is an error. |
| `--node-kind <KIND>` | all | `rdra` only: draw only these node kinds (`actor`, `buc`, `usecase`, `entity`, ...); repeatable. Alias `--kind-filter`. |
| `--edge-kind <KIND>` | all | `rdra` only: draw only these relations (`contains`, `invokes`, `reads`, `maps-field`, `relate`, ...); repeatable. Alias `--edge-filter`. |
| `--all` | off | Write the [review set](#the-review-set) into the directory `-o` names. Not with a scope, `--node-kind`, or `--edge-kind`; `--kind` is not read. |
| `--title` | off | Open with a Mermaid title (`---`, `title: "UC複合図: Order"`, `---`): the RDRA name and the labels of the scope. |
| `--legend` | off | Add a `凡例` subgraph to a `flowchart`, one node per node kind in its colour. Other diagram types are unchanged. |
| `--format` | `mermaid` | The only format. Render with `mmdc` or any Mermaid tool for an image. |
| `-o`, `--out <OUT>` | stdout | The output file. The extension is always `.mmd`: `-o out` writes `out.mmd`, `-o x.foo` writes `x.mmd`, `-o d.tar.gz` writes `d.tar.mmd`. With `--all`, the directory. |

Use only one of `--buc`, `--event`, `--usecase`, `--entity`, and `--actor` at a time.
Do not combine a scope with `--all`. An unknown id is an error. `--node-kind` and `--edge-kind`
hide nodes and the edges whose ends are hidden; the `omitted:` line names what they hid.

An event scope includes the direct raisers of the selected events. It follows each event's
`triggers`, including the use cases of a triggered BUC, then follows the events those use
cases raise. A BUC that only contains a reached use case provides context without adding its
other use cases. `er` and `information` draw the entities the chain touches without
following `relate` links to other entities. `sequence` numbers the seed raisers first, then
the triggered use cases in successive waves, sorted by id within each wave. `state` draws each
state model a use case in the chain moves, with all its transitions.

**Removed values** fail (exit 2) with the replacement: `--kind boundaryless-graph`,
`business-area`, `technical-area`, `diff`, `event-flow`; `--format puml`, `svg`, `png`.
`--show-description`, `--view-preset`, and `--diff-base` are unknown arguments; descriptions
are always written as `%% desc` lines.

**stderr.**

- `warning: this diagram has 73725 characters and 475 edges; Mermaid's defaults stop at 50000
  characters (maxTextSize) and 500 edges (maxEdges), so it does not render as is.` The text is
  written anyway. The warning names the flags that narrow that kind; or raise both limits in
  the renderer.
- `note: nothing to draw: the model declares nothing --kind flow draws in this scope`. The
  text is the header alone, with `%% kinds: (none)`.

**Exit codes.** `0` when written; `1` on a load error, an unknown id, or a refused `state`
diagram ([Lifecycle errors](#lifecycle-errors)).

### Kinds

Each kind is one RDRA 3.0 diagram, or `rdra`, the base graph of every element and relation.

| Kind | RDRA diagram | Draws | Leaves out | With `--buc` |
|---|---|---|---|---|
| `rdra` | RDRAGraph | Every element in its layer and every relation | ADRs; columns (`er`), variation values and condition bodies (`condition`) | Everything reachable from the BUCs, and the states their use cases move between |
| `context` | システムコンテキスト | One derived edge per actor, labelled with the BUCs it performs, and one per external system and direction, labelled with the events exchanged | BUCs, use cases, and events as nodes | The actors and external systems with an edge through the BUCs, and the systems they reach |
| `requirement` | 要求モデル | Goals (with metric and `baseline → target`), the requirements that achieve them, and the BUCs they `motivate`; out-of-scope requirements apart in `やらないこと` | NFRs, constraints, qualities, entities, systems (`list --kind nfr`, `--kind constraint`), ADRs, BUCs no requirement motivates | The BUCs, the requirements that motivate them, and those requirements' goals |
| `business` | 業務の流れ図 | Each business with its BUCs, and a BUC-to-BUC hand-off edge labelled with the event that passes it | Actors and external systems (`list --kind buc-roles`); use cases, steps, events as nodes; a hand-off no event carries | The BUCs and the BUCs they hand off to or from, with their businesses |
| `usecase` | UC複合図 | Each use case with its actors, screens and what they show, entities read and written, events, external systems, timers, conditions, and transitions | BUCs, steps, media, permissions, fields, APIs (their CRUD folds into the use case), DTOs | The use cases the BUCs contain, directly or through a step |
| `robustness` | ロバストネス図 | Actors, boundaries (screens, external systems, timers), controls (APIs, or the use case), and the entities each control reads and writes | BUCs, steps, events (in edge labels), conditions, states, media, permissions, fields, DTOs | The use cases the BUCs contain |
| `sequence` | シーケンス図 | One use case in order: its starter, the screens it walks through (`navigates ... .via(UC)`), controls, entities, external systems, guards, writes with `sets` values and the lifecycle move, and raised events | BUCs, steps, other use cases (a triggered one is one message), permissions, media, fields, DTOs | The BUCs' use cases one after another, each under a numbered note |
| `flow` | 業務フロー | Each flow with its steps, their `precedes`, `branches`, `excepts`, `repeats`, what each step `covers`, and a lane per actor | Actors without `performs(Actor, Step)`; screens; entities | The flows the BUCs contain |
| `screen` | 画面遷移図 | Each screen; a solid edge per `navigates`, labelled with its `.via` use case; where none is declared, a dashed `業務上の順番` edge between the screens of consecutive steps in one actor's lane | Use cases, fields, entities as nodes | The screens the BUCs' use cases display, and the order of the BUCs' flows |
| `information` | 情報モデル | Entities with their `relate` links, state models, and the variations their columns take | Columns (`er`), use cases | The entities `er` draws for the BUCs |
| `condition` | バリエーション・条件 | Each condition with the variations and state models it combines and what it applies to; each variation with its values | Entities (a state model stands for its column) | The conditions on the BUCs' use cases and their APIs, and what they combine |
| `state` | 状態モデル | Without a scope, an index of state models. With `--entity`, `--buc`, or `--event`, each state model whole, coloured by the lifecycle check | `Enum` columns no `transitions` drive (`omitted:`) | Each state model one of the BUCs' use cases moves |
| `event` | システム間連携（イベント） | `raises` and `triggers` between use cases, BUCs, external systems, events, and timers | States and transitions | The events reachable from the BUCs and their links |
| `er` | (RDRASpec logical data model) | Entities with columns and `relate` cardinality, as an `erDiagram` | Variation values and state models (column types only) | The entities reachable from the BUCs |

`state` is the one kind that reads the lifecycle. Every other kind draws declared facts.

**Per kind.**

- **`rdra`.** Layers: システム価値 (`actor`, `extsystem`, `requirement`, `nfr`), システム外部環境
  (`quality`, `constraint`, `business`, `buc`, `flow`, `step`, `timer`, `medium`, `permission`),
  システム境界 (`usecase`, `screen`, `field`, `event`), システム (`system`, `api`, `dto`,
  `entity`, `state`, `variation`, `condition`).
- **`context`.** No layers. An actor has one `-.->` edge to the system, labelled with the
  labels of the BUCs it performs, joined by `、`: a `performs` to a BUC counts it; one to a use
  case or step counts each BUC that contains it. An external system has one edge per
  direction, labelled with the events exchanged: toward the system for each event it raises
  that triggers a use case or BUC of the system, away for each event a use case raises that
  triggers it. Each edge is followed by `%% derived ... via <ids>`. With one declared system
  every edge ends there; with several, at each system that contains an API the use cases
  behind the edge invoke. With none, or none traceable, it ends at `system__Model["システム"]`,
  followed by `%% synthesized system__Model: <reason>`. `--buc` labels edges with the scoped
  BUCs only.
- **`requirement`.** No layers. A goal's label adds a line with its `metric` and `baseline →
  target`. Edges: `motivates` (requirement to BUC) and `achieves`, drawn goal to requirement
  and followed by `%% derived <goal> -> <requirement> via <requirement>`. A `status
  "out-of-scope"` requirement sits in `subgraph group_out_of_scope["やらないこと"]` with dashed
  edges. The whole model draws every goal and requirement, linked or not.
- **`business`.** No layers. Each business is `subgraph business__<id>["<label>"]`. A BUC in
  several businesses sits in the first by id, with a `belongs` edge to each other; a BUC of no
  business sits outside. `buc__A -->|<event label>| buc__B` is a hand-off: a use case of A
  (directly or through a step) raises the event, which triggers a use case of B or B itself.
  It is drawn once per `(A, B, event)` with `%% derived <A> -> <B> via event__<Id>`. A BUC with
  no edge is a gap to look at.
- **`usecase`.** Nodes keep their `rdra` layers and ids. Derived edges carry `%% derived`: an
  API's CRUD drawn from the invoking use case (`via api__<Api>`), and an actor performing the
  use cases of the BUC or step it performs (`via buc__<Buc>`, `via step__<Step>`). A use case
  an event or timer starts gets only its explicit `performs`. A condition has `-.->|applies_to|`
  to a use case, and a derived `-.->|when|` to a use case whose arm or `chooses` value its
  `.when` guards. A declared edge wins over a derived one. `omitted:` names the left-out kinds
  linked to a drawn node.
- **`robustness`.** One flat list, ordered actor, boundary, control, entity, each by id; no
  layers. Boundary: a displayed `screen`; an `extsystem` that raises an event starting a use
  case in scope, or that an event a use case in scope raises triggers; a `timer` that triggers
  a use case in scope. Control: each invoked `api`, and the use case itself when it reads or
  writes an entity directly or invokes no API. Edges: `actor --> screen`; `screen -->|<use case
  label>| control`; `control -->|<CRUD letters>| entity`; and dotted `-.->|<event label>|`
  between controls and external systems, and `timer -.-> control`, when both ends are in
  scope. Never drawn: actor to control, or screen, external system, or timer to entity. An
  actor whose use cases display no screen is left out.
- **`sequence`.** A `sequenceDiagram` of one use case; with `--buc`, the BUC's use cases in
  the order the model places them (`contains`, or a step's `covers`; a use case after those
  whose events trigger it), each under `Note over <screen>: <n>. <label>`. Participants, in
  order and only those taking part: the actors that perform it (an event- or timer-started
  one only its explicit `performs`) or the external system, timer, or raising use case that
  starts it; the screens, in the order the actor reaches them; each control, as in
  `robustness`; the entities; and the controls and external systems its events reach.
  Messages:
  1. The actor calls the first screen with the use case label, or the starter sends its event
     to the control.
  2. A use case with `navigates(A, B).via(UC)` edges walks them, one `A ->> B: <B label>`
     message per edge; without them its screen is the first one it `displays`. The walk:
     - It starts at the first screen, in declaration order of the edges, that no edge enters,
       or at the `from` of the first edge when every screen is entered (a cycle).
     - On each screen it takes the first edge out of it, in declaration order, that it has not
       taken, and stops on a screen with no edge left to take. Each `(A, B)` pair is drawn
       once.
     - The calling screen is the first screen the use case `displays`. The edges up to its
       last visit come before the call, and the rest after the `done` reply. When the walk
       never visits that screen, the screen it stops on calls.
     - The edges the walk does not take, a branch or an edge off the walk, follow in
       declaration order in `opt other navigation`.
     - A screen on a `.via(UC)` edge is drawn even when the use case does not `displays` it.
  3. The calling screen calls the control with the use case or API label.
  4. With guards, `alt <guards>` opens: each applied condition with a body (label, then body),
     and per moved column `Entity.column == <from>` (or `in (<from>, ...)`) unless a condition
     says it. `else guard fails` ends with `rejected` to the screen. The `alt` holds a guard
     and the arms of a choice, never a choice between transactions.
  5. Each control `->>` its entities: `read`, then one transaction at a time, each write
     `create`, `update`, or `delete` with the lifecycle move (`status <from> -> <to>`) and the
     `sets` values (`paid_at=set`). Arms from one state to several are an `alt` with one branch
     per arm. A transaction of several writes, or inferred from keys, opens with `Note over
     <control>: transaction (...)`.
  6. A use case that the lifecycle splits into transactions (`<UC>_1` to `<UC>_k`, see
     [state derivation](./state-derivation.md)) draws them in that order instead, the API
     transactions in `invokes` order. The screen calls each control when its first transaction
     starts, after the controls that only read. Each transaction opens with `Note over <control>: transaction <i> of <UC> (<i> of <k>)`,
     the name `check` and `verify` print for the step, with `, API atomic boundary` or
     `, inferred from FK` after `<k>` for a group. Other use cases can run between two
     transactions. A transaction that writes only published rows is not a step and has no
     number.
  7. For each raised event, `-)` to the control of each triggered use case and to each
     triggered external system; an event that triggers nothing is a `Note`.
  8. The control replies `done` to the screen, or to the starter.
- **`flow`.** `flowchart TD`, no layers. Each flow is `subgraph flow__<id>["<label>"]`; the
  whole model also draws steps of no flow. Edges: `-->|precedes|`, `-->|branches|`,
  `-.->|excepts|`, `-->|repeats|`, and `-.->` (`covers`) to the use cases, APIs, events, and
  timers a step covers. A step that exactly one actor performs sits in
  `subgraph lane__<Flow>__<Actor>`, whose first line is `%% lane lane__<Flow>__<Actor>:
  actor__<Actor>`. A step several actors perform has a `performs` edge from each. A BUC with no
  flow draws the header only.
- **`screen`.** `flowchart LR`, no layers, every screen in scope. `navigates(A, B)` is
  `screen__A -->|<use case label>| screen__B` (`-->|navigates|` without `.via`), and a `.via`
  adds `%% via screen__A -> screen__B usecase__<id>`. Where no `navigates` goes from A to B, two
  consecutive steps of one flow (`precedes`, `branches`, `excepts`) that the same single actor
  performs give `screen__A -.->|業務上の順番| screen__B` for each pair of screens their use cases
  display, with `%% derived ... via <flow and step ids>`. A dashed edge is the order the work
  visits screens, not a transition the UI offers.
- **`information`.** No layers. Each `relate` is `entity__<Child> ---|<card>| entity__<Parent>`
  (no child-side minimum). Each state model is `statemodel__<Entity>_<column>` with a
  `statemodel` edge; each variation a column takes has `-.->|variation <column>|`.
- **`condition`.** No layers. Each condition has `%% holds <id>: <body>` when it has a body,
  and `combines` edges to its variations and state models (`%% derived ... from holds` when read
  from the body). `applies_to` edges go to APIs and systems unlabelled and to use cases
  labelled. A `.when` guard adds a derived `-.->|when|` edge to the use case with `%% derived
  <condition> -> <usecase> via transitions <Entity>.<column> <from>-><to>` or `via chooses
  <Entity>.<column> <value>`. Each variation is `subgraph variation__<id>` with one
  `variation__<Variation>__<value>:::value` node per value. The whole model draws every
  variation.
- **`state`.** See the `stateDiagram-v2` part of the [encoding contract](#encoding-contract).
- **`event`.** Node ids `event__`, `usecase__`, `buc__`, `extsystem__`, `timer__`. Prints the
  event-integrity warnings (never raised, raised but never consumed, triggers a use case in no
  BUC); `outbox(Event)` silences the second. `%% omitted: state transitions` says a drawn use
  case drives one. With `--event`, a trigger to a BUC also draws derived trigger edges to
  the BUC's use cases. A `%% derived` line names the BUC.
- **`er`.** The header only, then the `erDiagram`, whose entity names stay the DSL ids.
  `export --kind mermaid-er` writes the same text without `model=` in the header.

#### The review set

`--all -o <dir>` writes one file per diagram:

- `<kind>.mmd` for the kinds readable on a whole model: `context`, `requirement`, `business`,
  `information`, `condition`, `er`, `screen`, `event`, and `state` (the index).
- `<kind>__<BucId>.mmd` per BUC: `usecase`, `robustness`, `flow`, `sequence`.
- `state__<EntityId>.mmd` per entity with a state model.

A diagram with nothing to draw is left out; the last line counts them: `wrote 58 diagrams to
docs/diagrams (1 with nothing to draw left out)`. With lifecycle errors, the `state` diagrams
are left out with a note.

### Encoding contract

Every kind but `state` and `er` is a `flowchart` from which each fact it draws can be read
back:

```
%% rdra-ish diagram=rdra scope=buc:BucPayment model=samples/ec-site
%% layers: value=システム価値 environment=システム外部環境 boundary=システム境界 system=システム
%% kinds: actor extsystem business buc usecase screen event api entity state
%% omitted: (none)
flowchart LR
  subgraph layer_value["システム価値"]
    actor__Customer(["Customer"]):::actor
  end
  ...
  actor__Customer -.-> buc__BucPayment
  buc__BucPayment --> usecase__Capture
  usecase__Capture -.->|updates| entity__Order
  usecase__Capture -.->|transitions Order.status awaiting_capture->paid| state__Order_paid
  classDef actor fill:#ffe3e3,stroke:#c92a2a,color:#000;
```

- **Header.** `scope` is `whole`, `buc:<id>[,<id>]`, `event:<id>[,<id>]`, `usecase:<id>[,<id>]` (also what
  `--entity` or `--actor` keeps in `usecase` and `robustness`), or `entity:<id>[,<id>]`
  (`--entity` in `state`, `er`, `information`). `model` is the inputs as given. `layers:` (in
  `rdra` and `usecase`) and `kinds:` list only what the body draws. `omitted:` names the node
  kinds linked to a drawn node that the kind leaves out, and in `rdra` what a filter hid, or
  `(none)`.
- **Ids.** `<kind>__<DSL id>`, with the `--node-kind` tokens, so an element has one id in
  every kind. The label is the DSL label, always quoted, `"` written `#quot;`. Ids that name
  no DSL element of their own:

  | Id | `:::` | Kinds | What it is |
  |---|---|---|---|
  | `state__<Entity>_<variant>` | `state` | `rdra`, `usecase`, `state` | A state of a state model (`<Entity>_<column>_<variant>` with several lifecycle columns) |
  | `statemodel__<Entity>_<column>` | `statemodel` | `information`, `condition`, `state` | A state model |
  | `variation__<Variation>__<value>` | `value` | `condition` | One value, inside `subgraph variation__<Variation>` |
  | `lane__<Flow>__<Actor>` | `lane` (subgraph) | `flow` | One actor's lane in one flow |
  | `system__Model` | `system` | `context` | The system when no declared one stands for it |

- **Shapes** (`rdra_ish_emit::NODE_SHAPES`). Each node is `<id><open>"<label>"<close>:::<kind>`,
  so kinds differ in black and white too. The kinds one focused diagram draws have distinct
  shapes (a `value` sits inside its subgraph); `rdra` repeats shapes across layers. A subgraph
  is `subgraph <id>["<label>"]` whatever its kind.

  | Shape | Mermaid | Kinds |
  |---|---|---|
  | stadium | `([..])` | `actor` |
  | rounded | `(..)` | `usecase` |
  | rectangle | `[..]` | `screen`, `buc`, `step`, `system`, `value`, `field`, `dto`, `flow`, `medium`, `permission`, `quality`, `adr` |
  | hexagon | `{{..}}` | `api` |
  | cylinder | `[(..)]` | `entity` |
  | subroutine | `[[..]]` | `extsystem`, `statemodel` |
  | asymmetric | `>..]` | `event` |
  | circle | `((..))` | `timer` |
  | double circle | `(((..)))` | `state` |
  | rhombus | `{..}` | `condition` |
  | parallelogram | `[/../]` | `goal` |
  | trapezoid | `[/..\]` | `requirement` |
  | parallelogram, leaning left | `[\..\]` | `nfr`, `constraint`, `variation` |
  | trapezoid, upside down | `[\../]` | `business` |

- **Classes.** One `classDef <kind>` per kind closes the diagram. Each family has a light
  fill (actors red, BUCs and flows green, use cases blue, screens violet, events pink,
  information yellow, variations and conditions purple). A renderer may replace the colours.
- **Subgraphs.** A layer is `subgraph layer_<token>["<RDRA name>"]`. A subgraph with an element
  id (`business__<id>`, `flow__<id>`, `variation__<id>`) is that element.
- **Edges.** `<from> <arrow>|<label>| <to>`, from the predicate's first argument to its
  second. The label is left off when the two end kinds have exactly one relation in that kind;
  `rdra_ish_emit::implied_relation` reads it back from `rdra_ish_emit::EDGE_RELATIONS`. So
  `performs`, `invokes`, `displays`, `shows`, `raises`, `triggers`, `contains`, `covers`,
  `belongs`, `motivates`, `achieves` / `achieved_by`, `applies_to` (to an API or system),
  `combines`, robustness `uses` and timer `triggers`, and information `statemodel` go
  unlabelled. A condition to a use case is two relations in `rdra`, `usecase`, and
  `condition`, so `-.->|applies_to|` and `-.->|when|` are labelled. Labels stay where they add
  something: CRUD verbs, `request` / `response` / `error_response`, step order, a relate's
  cardinality (`N:1`), a transition (`transitions <Entity>.<column> <from>-><to>`, from the use
  case to the state it enters), robustness use cases, CRUD letters, and events, context and
  business labels, `variation <column>`, and every screen edge.
- **Line style** is the relation kind: `-->` for hierarchy (`contains`, `belongs`, `owns`) and
  flow order (`precedes`, `branches`, `repeats`), `---` for `relate`, `-.->` for every other
  association. A fact is drawn once.
- **Comment lines** say what shapes cannot; a renderer ignores them. An edge without a `%%
  derived` line is a declared relation.

  | Line | Follows | Kinds |
  |---|---|---|
  | `%% desc <id>: <text>` | A node with a `description`, lines joined by a space | every flowchart |
  | `%% derived <from> -> <to> via <ids>` | An edge derived through the named nodes | `business`, `usecase`, `context` |
  | `%% derived <from> -> <to> from holds` | A `combines` link read from a `holds` body | `rdra`, `condition` |
  | `%% derived <from> -> <to> via transitions <Entity>.<column> <from>-><to>` / `via chooses <Entity>.<column> <value>` | A `when` edge, `, `-joined | `rdra`, `usecase`, `condition` |
  | `%% holds <id>: <body>` | A condition with a body | `condition` |
  | `%% lane <lane>: actor__<id>` | A lane's first line | `flow` |
  | `%% synthesized system__Model: <reason>` | The synthesized system node | `context` |

**`--kind state`** is a `stateDiagram-v2`; the header and id prefixes carry the kinds:

```
%% rdra-ish diagram=state scope=buc:BucPayment model=samples/ec-site
%% kinds: statemodel state usecase
%% omitted: (none)
%% set-only: Payment.status (Enum a `sets` writes and no `transitions` drive: a state axis of check, not a state model)
%% legend: stateunreachable = no reachable state holds it, statedeadlock = an instance cannot leave it, stateend = no transition out
stateDiagram-v2
  state "Order.status" as statemodel__Order_status {
    [*] --> state__Order_pending
    state "pending" as state__Order_pending
    ...
    %% transition usecase__Capture
    state__Order_awaiting_capture --> state__Order_paid : Capture Payment
    state__Order_delivered --> [*]
  }
```

- Each state model is a composite state `statemodel__<Entity>_<column>` labelled
  `<Entity>.<column>`, its states in the `Enum` order with their `rdra` ids.
- A transition is labelled with the use case label, then `[...]` with each condition whose
  body guards it. The line before, `%% transition <usecase id>`, names the use case.
- `[*] -->` marks the start state; `--> [*]` an end state (no transition out).
- `omitted:` names the in-scope `Enum` columns no `transitions` drive and no `sets` writes. One
  a `sets` writes is a state axis of `check`, not a state model, and is named on `%% set-only:`.
- `--buc` draws each state model a BUC's use case moves; `--entity` (not with `--buc`) the
  entities' state models. With neither, the diagram is an index: each composite state holds
  one note, `<n> 状態 / <m> 遷移 (--entity <Entity>)`, and nothing else; the header's kinds are
  `statemodel state`.
- A full diagram colours each state by the first class that applies, in this order, with a
  `class <state id> <class>` line, a `classDef` per class used, and the `%% legend:` line:

  | Class | State | Found by |
  |---|---|---|
  | `statedeadlock` | One an instance cannot leave though it has a way out | `Deadlock_<Entity>_<column>_<value>` |
  | `stateunreachable` | A declared value no reachable state holds, drawn with no transition | `UnreachableEnumVariant` (warning) |
  | `stateend` | One with no transition out, drawn `--> [*]` | The transitions |

---

## Sample artifact snapshots

`scripts/sample-artifacts.tsv` lists every committed `out/` file of the samples (`ec-site`,
`clinic-ops`, `patent-ops`, `food-permit-ops`, `insurance-claim-ops`, `oidc-auth`,
`personal-info`, each `incremental-order` step, `api-contract`), each with the command that
writes it. CI runs `scripts/check-sample-artifacts.sh <binary>`, which runs every row, then
`scripts/embed-sample-artifacts.py` (copies each file into the block under its `<!-- embed:
<path> -->` line in the step `design.md` files and `docs/diagram-sample-review.md`, and fails
when a printed command is not the row for its `--out`) and `scripts/gen-clinic-ops-docs.py`
(writes `design-doc.md` and `prd.md` of the four operations samples). It fails if a tracked
file changes, so a generator change shows as a diff. After an intended change, run the script
and commit the files.

`scripts/data-diff.sh LABEL` writes the DBML, JSON Schema, and entity CSV of every
`samples.txt` root, with exit codes and logs, under `target/data-diff/LABEL/`, using
`target/release/rdra-ish` (`RDRA_BIN` overrides). Compare two builds with `diff -r`.
`scripts/verify-samples.sh <binary>` runs `check` and `verify` on every `samples.txt` root
against its `// expect` header ([Sample expectations](./formal-verification.md#sample-expectations)).

---

## `csv`

Write one table as CSV or Markdown to a file.

```
rdra-ish csv <INPUTS...> [--kind <KIND>] [--format csv|markdown] [-o <OUT>]
```

| Flag | Default | Meaning |
|---|---|---|
| `--kind <KIND>` | `entity` | The table; see below. |
| `--format` | `csv` | `markdown` writes the rows as a Markdown table, `\|` escaped and line breaks as `<br>`. |
| `-o`, `--out <OUT>` | `out` | A path with an extension is used as is. Otherwise `.<kind>.csv` (or `.<kind>.md`) is appended: `-o out` writes `out.matrix.csv` for `--kind matrix`. |

| Kind | Rows |
|---|---|
| `actor` | Actors. |
| `entity` | Each entity column with its type and key, index, check, and marker flags. |
| `matrix` | Use case × entity CRUD. |
| `api` | API contracts: `id,label,method,path,idempotency,mode,auth_scheme`. |
| `api-matrix` | API × entity CRUD. |
| `screen-constraints` | Screen × use case / API permission and medium paths. |
| `permission-callables` | Each permission with the use cases and APIs that require it, with `UseCase->Api` paths for API-level requirements. |
| `actor-permission-audit` | Actor × permission: `missing` and `excess` assignments inferred from the requirements. |
| `business-inputs` (alias `actor-inputs`) | Actor × inferred input field × use case, from C/U paths. |

The command prints `wrote <path>` and no rows. **Exit codes:** `0` when written; `1` on a
load error.

---

## `export`

Write one machine-readable artifact.

```
rdra-ish export <INPUTS...> [--kind <KIND>] [-o <OUT>] [--dialect postgres|sqlite]
                [--instance-count <N>] [--instances <ENTITY=N>]... [--int-range-max <N>]
```

| Flag | Default | Meaning |
|---|---|---|
| `--kind <KIND>` | `openapi` | `openapi`, `asyncapi`, `dbml`, `sql`, `json-schema`, `mermaid-er`, or `tla`. |
| `-o`, `--out <OUT>` | `out` | See below. |
| `--dialect` | `postgres` | `sql` only: `postgres` or `sqlite`. |
| `--instance-count <N>` | `2` | `tla` only: slots per entity, `1..=255`; `1` warns (one id cannot tell instances apart). |
| `--instances <ENTITY=N>` | `instances` under `[verify]` | `tla` only: one entity's slots; repeatable. See [Per-entity instance counts](#per-entity-instance-counts). |
| `--int-range-max <N>` | `5` | `tla` only: `IntRange == 0..N`, `1..=255`; at most `254` with a nullable Int column. |

**Output path.** For every kind but `tla`, a path with an extension is used as is; otherwise
the kind's suffix is appended: `out.openapi.json`, `out.asyncapi.json`, `out.schema.dbml`,
`out.schema.sql`, `out.json-schema.json`, `out.er.mmd`. For `tla`, a path ending in `.tla` is
the module (its stem the module name) with a sibling `.cfg`; any other path is a directory,
created if missing, that receives `RdraSpec.tla` and `RdraSpec.cfg` (`-o out` writes
`out/RdraSpec.tla`); a path with another extension writes into its parent. Beside them, `tla`
writes `StateModel_<E>.tla`, `StateModel_<E>.cfg`, and `StateModel_<E>_witnesses.cfg` per
entity cone with a state model, which check its deadlocks and witnesses with TLC
([State models with TLC alone](./formal-verification.md#state-models-with-tlc-alone)). The
command prints `wrote <path>`.

**Removed kinds** fail (exit 2) with the replacement: `plantuml-er` (use `mermaid-er`), and
`typescript-states` / `type-script-states` (use `codegen <INPUTS> --lang ts -o <FILE>.ts`).

**Exit codes.** `0` when written; `1` on a load error or a refused `tla`
([Lifecycle errors](#lifecycle-errors)).

| Kind | What it writes |
|---|---|
| `openapi` | OpenAPI 3.0 JSON. Only APIs with both `method` and `path` become operations. `{name}` path segments are required `in: path` parameters, strings but where `maps_field(Api.name, Entity.column)` gives one the type of a column. A `List(D, 1..50)` of a DTO is an `array` with `minItems` and `maxItems`. `auth` `bearer` / `api_key` map to standard schemes; another value is an `apiKey` header `X-Auth` with `x-rdra-ish-auth-scheme`. `requires_permission(Api, P)` is `x-rdra-ish-requires-permission`, not `security`. DTOs are `components.schemas`; a `Money` or `Decimal` is a `string` of `format: decimal` whose `pattern` holds the digits of `Decimal(p, s)`; a marked field has `x-rdra-ish-sensitivity`. A length is `minLength` and `maxLength`, and a `@range` is `minimum` and `maximum`, or on a `Money` or `Decimal`, which is text, `x-rdra-ish-minimum` and `x-rdra-ish-maximum`; `@format(email)` is `format: email`. A field has those of the column it maps to as well. A `@check` is text in `x-rdra-ish-check-constraints`. |
| `asyncapi` | AsyncAPI 3.1. Each `event` is a channel and message. `raises` and `outbox` are `send` operations; `triggers` are `receive` operations listing the triggered use cases' `transitions`. An external system that raises the event is `x-publisher`; one it triggers, `x-subscriber` (each only when non-empty). Protocols, servers, and payloads are not modeled; other facts are `x-rdra-ish-*`. |
| `dbml` | One table per `entity`, with its Enum types (one per inline Enum column, one per variation), indexes, unique sets, and a `Ref` per key (`-` for 1:1, the composite form `Ref: Stock.(bin_site, bin_shelf) > Bin.(site, shelf)`). `@check`, `@soft_delete`, `@history`, `@tenant`, `@personal`, `@secret`, and `@derived` are column notes; a table's rules are listed in its `Note` by name, label, and text (a multi-entity rule on its first entity). |
| `sql` | SQL DDL; see [SQL export](#sql-export). |
| `json-schema` | Draft 2020-12 definitions under `$defs` as `Dto.<id>` and `Entity.<id>`. A `Money` or `Decimal` is a string, as in `openapi`. Keys, indexes, checks, soft delete, history, tenant, and derived expressions are `x-rdra-ish-*`: `x-rdra-ish-foreign-key`, `x-rdra-ish-fk-target`, `x-rdra-ish-fk-target-column` (composite or `.references` keys), `x-rdra-ish-fk-role` (explicit `.role`), `x-rdra-ish-fk-min-children: 1`, `x-rdra-ish-version`, `x-rdra-ish-maps-to`, `x-rdra-ish-check-constraints`, `x-rdra-ish-derived`, `x-rdra-ish-sensitivity`. |
| `mermaid-er` | The text of `diagram --kind er`, without `model=` in the header. |
| `tla` | A TLA+ module and TLC config of the lifecycle and rules. See [formal-verification.md](./formal-verification.md). |

### SQL export

`export --kind sql` writes one script that creates the data model in an empty database:
`CREATE TABLE` per entity in id order, the indexes, then (PostgreSQL) the foreign keys. Every
sample's script loads into SQLite and PostgreSQL 16.

| Model | PostgreSQL | SQLite |
|---|---|---|
| `Int` | `BIGINT` | `INTEGER` |
| `String` / `String(n)` | `TEXT` / `VARCHAR(n)` | `TEXT` / `VARCHAR(n)` with a `CHECK`, since SQLite ignores the length |
| `Money`, `Decimal` / with `(p, s)` | `NUMERIC` / `NUMERIC(p, s)` | `NUMERIC` / `NUMERIC(p, s)` |
| `DateTime`, `DateTime(tz)` / `DateTime(local)` | `TIMESTAMPTZ` / `TIMESTAMP` | `TEXT` (ISO 8601) |
| `Date` | `DATE` | `TEXT` (ISO 8601) |
| `Bool` | `BOOLEAN` | `BOOLEAN` |
| `Enum(...)` | `CREATE TYPE "<Entity>_<column>" AS ENUM (...)` | `TEXT` with `CHECK ("<col>" IN (...))` named `<Entity>_<column>_values` |
| variation `V` | `CREATE TYPE "V" AS ENUM (...)` | as an `Enum` |

- **Keys.** `@pk` / `@pk(a, b)` is the `PRIMARY KEY`. `@unique`, `@unique(a, b)`, a junction pair,
  and a 1:1 key are `UNIQUE`. Each `relate` key is a `FOREIGN KEY` `<Child>_<columns>_fkey` with
  its `.on_delete` / `.on_update`, referring to the primary key or the `.references(...)`
  columns; PostgreSQL adds it by `ALTER TABLE`, SQLite in the table.
- **Soft delete.** With a `@soft_delete` column, a declared unique set holds among live rows:
  `CREATE UNIQUE INDEX "<Entity>_<columns>_live_key" ... WHERE` the marker is null (or `FALSE`).
  Where `deletes` marks the row, so do a key a `relate` makes unique and an `.at_most(1, ..)` rule.
  Otherwise such a key stays full `UNIQUE`, as the primary key and a set a foreign key refers to always do.
- **Names.** A table takes the entity's `table` name, else its id, and so do its key, index,
  and Enum-check names. Rule constraints keep the entity id.
- **Computed values.** `@default(now())` is `DEFAULT CURRENT_TIMESTAMP` (`CURRENT_DATE` on a
  `Date`). `@generated(identity)` is `GENERATED BY DEFAULT AS IDENTITY` (SQLite: a single
  `INTEGER` primary key is the rowid). `@version` is `DEFAULT 1` with a comment.
  `@generated(uuid)` and `@default(uuid())` are `DEFAULT gen_random_uuid()::text` in PostgreSQL.
  What a dialect cannot compute (a UUID in SQLite, a ULID, `@on_update(now())`) is a comment.
- **Columns.** No `@null` is `NOT NULL`, except on a `@derived` column whose expression is null where
  a column it reads is. `@default(v)` is `DEFAULT v`. `@derived` is `GENERATED ALWAYS AS (...)`
  (`STORED` in PostgreSQL, `VIRTUAL` in SQLite), and SQLite rounds a calculated amount
  to the scale of its column, or to 8 digits. A `@derived` `DateTime` in SQLite is an ordinary column
  that the generated stores write. `@label`, `@soft_delete`,
  `@history`, `@tenant`, `@personal`, `@secret`, and `@derived` are comments.
- **Indexes.** `@index` / `@index(a, b)` is `CREATE INDEX "<Entity>_<columns>_idx"`. Each
  foreign key gets one unless the primary key, a unique set, an `@index`, or an `index(...)` of
  every row starts with its columns. `index(Order, created_at.desc).where(status == pending)` is
  `CREATE INDEX "Order_created_at_desc_where_status_idx" ... ("created_at" DESC) WHERE "status" =
  'pending'`, and `unique(...).where(...)` is a `CREATE UNIQUE INDEX` named as `check` names the
  rule.
- **At most one child.** `invariant(Member).at_most(1, Plan.status in (trial, paid))` is
  `CREATE UNIQUE INDEX "Quantifier_Member_<n>" ON "Plan" ("member_id") WHERE "status" IN
  ('trial', 'paid')`, named as `check` names the rule, so two sessions that write at once cannot
  break it. The rule must have no `.when` and no `.along`, reach the child over one key
  (`.role` picks it among several), and compare the child's own columns, not `now`. Any other
  counted rule, `.exactly(1, ...)` included, stays under **Not enforced**. The database checks the index
  at each statement: to pass the one place to another row, write the row that gives it up first.
- **Ranges that stay apart.** `no_overlap(Slot, start_at, end_at).by(provider_id)` is, in
  PostgreSQL, `ALTER TABLE "Slot" ADD CONSTRAINT "NoOverlap_Slot_start_at_end_at" EXCLUDE USING
  gist ("provider_id" WITH =, tstzrange("start_at", "end_at") WITH &&)`. A `.by` needs the
  `btree_gist` extension, which the script creates first (a `Bool` column there needs PostgreSQL
  15). PostgreSQL refuses a row whose range ends before it starts. In SQLite the rule is under
  **Not enforced**.
- **Rules.** Each entity-local rule is a `CHECK` named as `check` names it: `@check`
  (`Check_<E>_<column>_<n>`), `forbidden` (`Forbidden_<E>_<n>`), `invariant ... .then`
  (`Inv_<E>_<n>`), `required` (`Required_<E>_<n>`), `exclusive` (`Exclusive_<E>_<n>`). SQL reads
  a null operand as unknown, which a `CHECK` accepts, so each comparison on a nullable column
  spells out the [null](./language-reference.md#null) case: `qty: Int @null @check(qty >= 1)`
  is `CHECK (("qty" IS NOT NULL AND "qty" >= 1))`. `in` / `not in` are `IN` / `NOT IN` with the
  same null case. A rule's `.label` is a comment above its `CHECK`. A
  [value condition](./language-reference.md#value-conditions) is `Range_<E>_<column>`,
  `Length_<E>_<column>` or `Format_<E>_<column>`, which a null passes. A foreign key has none: its parent is held to it.
- **Reads.** The script ends with comments: first the indexes lookups want and nothing gives,
  as `-- CREATE INDEX ... ; -- <readers>` (the `reads` [query shapes](./language-reference.md#query-shapes),
  a timer-started use case that finds rows by state, a `.has` / `.none` over 1,000,000 or more
  `rows`, a guard over an unjoined entity). An index only timer-started use cases want keeps to
  the states they move off (`WHERE "status" = 'pending'`); write the state as a literal in the
  statement, since a planner cannot match a parameter to that condition. Each comes with `small table, <n> rows: a scan is cheap` under
  10,000 `rows`. Then each declared read as its `SELECT`: tenant and `.by` columns compared to
  parameters (`$1` / `?1`), `.where` with its values as literals, `.range` as `>= $1 AND < $2`, live rows only under `@soft_delete`, `ORDER BY`, and the page. A
  read that pages by a cursor is two statements: the first page, and the page after a row
  (`("created_at", "id") < ($2, $3)`; one disjunct per key for mixed directions,
  and for a nullable key, whose parameter is null where the last row's column is). Where the first key is
  nullable, the page is the `UNION ALL` of three ranges, so that an index serves each: after a value, after a
  null, and the rows of the other kind. `.count()` and
  `.sum(col)` select `count(*) AS count` and `sum("col") AS sum`. A read by an API selects the columns its
  response DTO maps, any other read every column by name.
- **Not enforced.** A multi-entity rule (`MultiForbidden_*`, `MultiInv_*`), a `.has` / `.none`
  (`Quantifier_*`, but for **At most one child**), a minimum cardinality (`MinCard_*`), a rule with `.when(Condition)`, for SQLite a `@format`, and a
  rule that reads `now` have no `CHECK`. A closing comment lists each by name, reason, label,
  and rule, as an obligation of the application or a trigger.
- **Layout.** `-- Types` (PostgreSQL), `-- Tables`, `-- Foreign keys` (PostgreSQL). A variation's
  label and value labels are a comment above its type, `-- PaymentMethod (Payment method): cash =
  Cash, card`; SQLite lists them under `-- Value sets`.

---

## `verify`

Check every invariant, `after` assertion, and temporal property, each on its own cone, with
the native checker, and prove each state rule for any number of rows with z3. No JVM starts
unless `--with-tlc` is given; no z3 starts under `--no-prove`. See
[formal-verification.md](./formal-verification.md).

```
rdra-ish verify <INPUTS...> [--format text|json]
                [--with-tlc [--tlc-jar <PATH>] [--tlc-jobs <N>] [--tlc-workers <N>]
                [--plan <FILE>]] [-o <DIR>]
                [--instance-count <N>] [--instances <ENTITY=N>]... [--int-range-max <N>]
                [--max-states <N>] [--max-patterns <N>] [--memory <SIZE>]
                [--work <UNITS>]
                [--temporal-budget <SECS>] [--deny-undecided] [--certify] [--havoc-split]
                [--no-refines-skip] [--no-prove | [--prove] [--deny-unproved] [--z3 <PATH>]]
                [--no-cache]
                [--buc <ID>]... [--entity <ID>]... [--without-usecase <ID>]...
                [--without-buc <ID>]... [--actor <ID>]...
```

| Flag | Default | Meaning |
|---|---|---|
| `--format text\|json` | `text` | Print the detailed text output or one JSON report. `--format json` conflicts with `--plan`. |
| `--with-tlc` | off | Also run TLC on every cone and property run, on each `stable`, `unchanged`, and `precedes` cone, and on the state models of each entity cone BFS finished, up to 100,000 states. Fails (exit 1) when the engines decide a check differently. `can_reach` has no TLC run. A safety cone the symbolic engine decides past 4,294,967,295 states gets no TLC run, which would not end: its `tlc:` line says `not decided (not run: the native checker counted <n> states, over TLC's limit of 4294967295 for a cone)`. Needs TLC ([Getting TLC](#getting-tlc)). |
| `-o`, `--out <DIR>` | none; a temp dir under `--with-tlc` | Write the specs for a TLC run by hand; see [Specs](#with-tlc). The native checker reads none of them. |
| `--instance-count <N>` | `2` | Slots per entity, `1..=255`; `1` warns. |
| `--instances <ENTITY=N>` | `instances` under `[verify]` | One entity's slots; repeatable. See [Per-entity instance counts](#per-entity-instance-counts). |
| `--int-range-max <N>` | `5` | `IntRange == 0..N`, `1..=255`; at most `254` with a nullable Int column. |
| `--max-states <N>` | none | State cap of every BFS run (entity, safety, and property cones, `_Full` and `_WF` included, and the whole-model run). A run past it is `not decided`. One BFS run numbers at most 4294967295 states (`u32::MAX`), whatever the cap; [the symbolic engine](./design/symbolic-engine.md) decides an entity cone past that, up to the cap, and leaves a cone past the cap to BFS. Under `--with-tlc` TLC's whole-model run keeps 2,097,152 states without it; its cone runs have no cap. |
| `--max-patterns <N>` | `256` | Accepted for scripts; no `verify` run builds an entity view, so it stops nothing. |
| `--memory <SIZE>` | `memory` under `[verify]`, else none | The most the process may hold. Past it the run ends at once with an error. Under `--with-tlc` the process has half of it, and the TLC runs the rest (at least `64MiB`). See [Memory limit](#memory-limit). |
| `--work <UNITS>` | `work` under `[verify]`, else `500000000` on a cone and `100000000` on the sub-lifecycle that reduces one | What the symbolic engine may spend on one cone before it leaves the cone to BFS. Raise it when a `not decided` line names the work budget. See [Work budget](#work-budget). |
| `--temporal-budget <SECS>` | `300` | Seconds a property's whole-model run gets when its cone does not decide it. [The symbolic engine](./design/symbolic-engine.md#liveness-on-sets) tries first, on at most 1,000,000 units of [work](#work-budget) for each of these seconds, and BFS then gets all the seconds where it does not decide. When BFS stops, the search of its states for a counterexample of an `eventually` or a `leads_to` gets the same seconds again, for each property. Past them (or `--max-states`, or `--memory`) the property is `not decided` unless a counterexample was found. Under `--with-tlc`, TLC's whole-model run gets the same. |
| `--deny-undecided` | off | Exit 1 when a finding is left undecided: a property past the budget, or a check, state, deadlock, or use case a cone left at a cap. A check that holds [at the bound](./state-derivation.md#constants-of-the-model) (`AtBound_<name>`) counts too. What `--buc` or `--entity` leaves open does not. |
| `--certify` | off | Compare the built system, and the exact cone of each check and entity, with the semantic reference: an interpreter of a subset of the language that reads the model without the builder. Each of them of at most 20,000 states is explored by both again, so the run costs about twice as much on those. Prints `certify: <k> of <n> systems (the whole system and its cones) equal the semantic reference (<s> states, <e> edges)`, with `; not compared: <count> <why>` for the rest, or `certify: not compared with the semantic reference: <why>` for a model outside the subset, a scope, or a clock. A difference prints `error[ReferenceFault]: <system>: <difference>`, and the run ends `tool_error` before any check runs. Without the flag every run on the subset of at most 1,024 initial states still probes the first two steps and checks every printed trace against the reference ([What verify checks](./formal-verification.md#what-verify-checks)). |
| `--havoc-split` | off | Experimental. Decide each invariant and after-assert of a safety cone first on its havoc split: a smaller system that keeps whole the side the check reads (grown from one party's entities, or from one variable the check reads, by every use case that writes it) and keeps of the rest of the cone only its writes to what that side reads, under the guards that read no more ([The havoc split](./theory/cones.md#the-havoc-split)). When every check of the cone passes there, the cone is `ok` and its line says `decided on its havoc split: <n> systems of the cone's <v> vars: ...`, with the states of those systems. A violation there refines the split up to four times per cone; past that the cone runs as without the flag, and its line says `the havoc split did not decide it`. No counterexample comes from the split, so the verdicts are those of a run without it. A `VacuousRule` warning of a check the split decides is read off the split, so one can be missing. Temporal properties, `can_reach` and the entity cones never use it. `RDRA_ISH_HAVOC_STATS=1` prints a `havoc-stats:` line per cone. |
| `--no-refines-skip` | off | Check here every check of a model with a `refines(...)` block, as of a model without one; the output is then that of a run without the block. See [Checks left to a refinement](#checks-left-to-a-refinement). |
| `--no-prove` | off: the proof runs | Run no proof. Without it `verify` also tries to prove each selected state rule (`forbidden`, `invariant`, `required`, `@check`, quantifiers, `Unique_*`, `MinCard_*`) for any number of rows and every Int range the model builds at, with z3; see [Proofs](#proofs). Without z3 ([Getting z3](#getting-z3)) the run prints a `note:`, skips the proof, and prints and exits as under `--no-prove`. With `--prove`, `--deny-unproved`, or `--z3`: a usage error (exit 2). |
| `--prove` | off | Accepted for scripts; the proof runs anyway. With it a missing z3 is an error (exit 1), not a note. |
| `--deny-unproved` | off | Exit 1 when a rule is unproved. A rule out of scope, or one BFS refuted (already an error), does not count. A missing z3 is an error (exit 1), as under `--prove`. |
| `--z3 <PATH>` | `RDRA_Z3`, else `z3` on `PATH` | The z3 binary the proof runs. One that names no file is no z3: a note, or an error under `--prove` or `--deny-unproved`. |
| `--no-cache` | off | Check again and keep no result. See [Repeated runs](#repeated-runs). |
| `--tlc-jobs <N>` | `RDRA_TLC_JOBS`, else as many as the cores and memory allow | With `--with-tlc`: at most `N` TLC runs at once. The memory they share still bounds them. The verdicts do not change. Without `--with-tlc` it warns. |
| `--tlc-workers <N>` | `RDRA_TLC_WORKERS`, else by the states BFS counted | With `--with-tlc`: every TLC run gets `-workers N`; a safety cone that does not pass still reruns on one worker. See [Memory limit](#memory-limit). Without `--with-tlc` it warns. |
| `--plan <FILE>` | none | Experimental. With `--with-tlc` and `-o`: run the native checker as usual, write the specs, and write to `FILE` as JSON the TLC launches `--with-tlc` would start first, and start no TLC. Each launch gives its module, cfg, kind, checks, the cone it is checked in, BFS's verdict and states, and the heap, workers and arguments the scheduler would give it, with the runs that follow from what it prints. No `tlc:` or `tlc_result:` line prints. The format (`"version": 1`) may change in any release. |
| `--tlc-jar <PATH>` | `RDRA_TLC_JAR` | With `--with-tlc`: run `java -cp <PATH> tlc2.TLC` from `tla2tools.jar` instead of a `tlc` / `tlc2` launcher. Needs `java`. Without `--with-tlc` it warns and starts nothing. |
| `--buc`, `--entity`, `--without-usecase`, `--without-buc`, `--actor` `<ID>` | whole model | See [Partial runs](#partial-runs). A scoped run checks no property. |

**What runs.** Warnings and errors of the transition system print first; a build error stops
`verify` before any cone runs.

- Each invariant and `after(..).assert` is checked on its own **cone of influence**, a
  restriction of the system whose reachable states are the whole model's projected onto it (a
  superset where a cone action creates an entity the cone does not read). Cones run side by
  side. A `.lemma()` rule gets no cone: `check` checks it, the proof uses it once proved, and
  a cone of another selected rule whose vars include every var the lemma reads checks it. A
  lemma no such cone checks is not decided when the proof leaves it unproved (or out of
  scope), or when no proof runs (`--no-prove`, or no z3): `verify` prints `lemma <name>: not
  decided (no cone of a selected rule reads everything it reads, and the proof left it
  unproved)`, or `... and the proof did not run)`, and a `note:` with what to do (run `check`,
  drop `.lemma()` to give it a cone of its own, and either add the lemma the proof needs or
  let the proof try it: z3 on PATH, without `--no-prove`), and the run ends `result: not
  decided`.
- Each `always`, `eventually`, and `leads_to` is checked on a cone of what it reads and of the
  use cases its `.fair` lists: one run (`Cone_<P>`) or two (`Cone_<P>_WF` adds `WF_vars(Next)`).
  When neither decides it, the whole model decides it (`RdraSpec_<P>`) after the cones, under
  `--temporal-budget`. See [Temporal properties on a cone](./formal-verification.md#temporal-properties-on-a-cone).
- `stable`, `unchanged`, and `precedes` are decided by BFS on their cones, or by [the symbolic
  engine](./design/symbolic-engine.md#stage-6-safety-properties): `order and stability
  properties: <n>, each decided by BFS on its cone`, then `property <P> (BFS on its cone):
  ok|violated|not decided: ...` per property
  ([Order and stability properties](./formal-verification.md#order-and-stability-properties)).
- `can_reach` is decided by BFS on its cone, or by [the symbolic engine](./design/symbolic-engine.md#stage-5-can_reach), with no TLC run: `can_reach properties: <n>,
  decided natively by BFS on each one's cone (TLC cannot check AG EF)`, then `can_reach (BFS on
  <k> cones): <n> checked, <v> violated` (and `, <u> not decided`)
  ([Recoverability on a cone](./formal-verification.md#recoverability-on-a-cone)).
- Each **entity cone** is explored with BFS at the same bounds, before the cone lines. It
  reports what `check` reports for state models: a state with no witness and a deadlock are
  errors that fail the run even when every check holds; a deadlock at the bound and a use case
  that never runs are warnings. It also warns `Vacuous_<name>` for a rule, assertion, or
  property that holds vacuously ([Rules that hold vacuously](./state-derivation.md#rules-that-hold-vacuously)).
  Then: `state models (BFS on 2 entity cones): 2 state models, 5 states witnessed, 0 deadlocks,
  0 use cases that never run`.

A condition's `holds` body applied to a use case is a guard of the step relation and of the
TLC spec; `verify` prints no notice for conditions.

<a id="checks-left-to-a-refinement"></a>**Checks left to a refinement.** In a model with a
[`refines(...)` block](./language-reference.md#refinement-between-two-models-refines), a
whole run (no `--entity` or `--buc`) does not explore a check that is, as built, one of the
refined model's checks read through the block's mapping: a state rule over one entity
(`forbidden`, `invariant`, `required`, `exclusive`) with the refined model's rule as its body,
each column replaced by the column `.maps` reads it from, or a temporal property without
`.fair(...)` on either side, likewise. It does so only when the refinement holds at `verify`'s
bounds (by the search of `rdra-ish refines`, run here under `--max-states`, or by
the block's `.invariant(...)`, with the proof's z3) and the refined model's own search at those
bounds finds the check holding; an `eventually` or `leads_to` also needs the variant and the
side conditions of the liveness transfer under `WF_vars(Next)` (R15′). The plan says what the
block decided, and each check it decides prints before `result:`:

```text
$ rdra-ish verify samples/formal-verification/refines_order_protocol.rdra
...
refines: refines_order.rdra: the refinement is established by the search (R6a) at these bounds; 2 of the 2 checks of this model that are its checks read through the mapping hold there, so they are decided there, not here (--no-refines-skip checks them here)
...
transferred: Forbidden_Order_0: ok (by refinement: Forbidden_Order_0 on refines_order.rdra, R2)
transferred: PlacedConfirmed: ok (by refinement: PlacedConfirmed on refines_order.rdra, R15′)
result: ok
```

No cone, property run, TLA+ module or TLC run reads such a check, so `--with-tlc` compares
nothing of it; the proof still tries a state rule for any number of rows, and no `Vacuous_`
warning is read for it. A block that decides nothing says why:
`refines: <model>: <why>, so each check of this model is checked here`. `--no-refines-skip`
checks every check here. The theory, and the Lean proof that a check so renamed holds of this
model, are in [refinement.md](./theory/refinement.md#the-implementation).

**Output.** stdout names the bounds (`bounds: 2 instances per entity, Int 0..5 (TLA+
InstanceCount=2, IntRange=0..5); no state cap per BFS cone; ...`), the cone
count, and each run's result. A violation prints once in model terms, through `check`'s
renderer, with BFS's shortest trace, from the first cone that breaks it:

```
$ rdra-ish verify samples/formal-verification/cross_order_payment_split.rdra
...
Cone_MultiForbidden_Order_0 [MultiForbidden_Order_0]: counterexample (31 states)
error[MultiForbidden_Order_0]: invariant MultiForbidden_Order_0 is violated: ...
  rule: cross_order_payment_split.rdra:44:1
  counterexample (3 steps):
    ...
result: counterexample
Error: verification failed: 1 invariant or after-assert violation(s)
```

A violated property prints `error[<Property>]: property <Property> is violated: ...`. The head
names the instance and the step that shows the failure (for `leads_to`, the step after which
the trigger holds). An `always` counterexample ends at the breaking state. An `eventually` or
`leads_to` counterexample is a lasso: its last numbered step is followed by `then loops back to
step K` or `then nothing changes forever`. A native counterexample that does not replay, does
not violate the property, or loops unfairly prints `error[LassoFault]: <module> [<P>]: ...; a
tool bug, not a finding about the model` ([What verify checks](./formal-verification.md#what-verify-checks)).
A safety cone whose complete run fails its closure check prints `error[ClosureFault]: <module>
[<checks>]: <clause>: ...`, one line per clause (`Initial`, `Successor`, `Rule`, `AfterAssert`,
`Duplicate`): the run's stored states miss a state BFS should have reached, or pass a rule a
stored state breaks. The cone's verdict is then `tool_error`. A cone whose run is past the
check's cap says so on its line: `ok (<n> states, closure not checked: over 1048576 states or
16777216 moves)`.
A TLA+ module the print-time checks fault prints `error[TlaPrintFault]: <module> [<clause>]:
...; the module does not print the system, so TLC does not run it (a tool bug, not a finding
about the model)`, one line per clause. The names are checked on every run, the class tables of a
reduced cone only under `-o` or `--with-tlc`, where the module's text is printed.

**Result line.** Every run that reaches its checks prints `result:
ok|not decided|counterexample|tool_error`: `ok` on stdout only when the run exits 0 with
nothing undecided, otherwise on stderr.

| Result | Meaning | Exit |
|---|---|---|
| `ok` | Every check holds and nothing is undecided. | `0` |
| `not decided` | Nothing failed, but a cap, the budget, `--deny-unproved`, or a `.lemma()` neither the proof nor a cone decided left something open. stderr: `warning: <what> undecided; the OK line holds only for what was decided (--deny-undecided fails the run)`. | `0`; `1` under `--deny-undecided` or `--deny-unproved` |
| `counterexample` | A check or property is violated, or a state-model finding fails (a deadlock, a state with no witness, a `can_reach` error). Ends `Error: verification failed: <n> invariant or after-assert violation(s)` and/or `<n> property violation(s)`. | `1` |
| `tool_error` | A native counterexample failed its own check, a complete safety run failed its closure check (`ClosureFault`), a TLA+ module failed its print-time checks, `--certify` found a system that differs from the semantic reference, the engines disagree, or a TLC run failed without a model violation. | `1` |

Usage errors exit 2.

### The list of unchecked sets

A `@unique` set or a `@pk` that gives no `Unique_*` rule is the database's to hold
([Unique column sets](./state-derivation.md#unique-column-sets)). `verify` lists each one after
the plan, one line for each reason, so an `ok` does not read as a check of them:

```text
issued by @generated, taken as unique: @pk(id) of Order
given by the caller, refused when a row has it: @pk(sku) of Product
left to the database: 3 unique set(s) and primary key(s), not checked
  the lifecycle holds no value of a String column: @unique(email) of Member
  the model does not say which number or date a new row's key gets: @pk(id) of Member, Shop
```

| `reason` in JSON | The set or key |
|---|---|
| `string_column` | Has a `String` column, which has no value in the lifecycle. |
| `key_number` | Is a `@pk` with a number or a date that some use case creates a row without setting to a literal. A created row starts at the column's base value. |
| `unread_number` | Is a `@unique` set with a number or a date that nothing reads, or that has no `@default` and some use case creates a row without setting. So is one that the caller gives, where another use case can bring a row to a taken value. |
| `part_of_key` | Holds some but not all columns of a composite foreign key. |
| `rows_not_created` | Is on rows no use case creates, and for a `@unique` set, no use case writes it. |
| `issued` | Has a `@generated` column that no use case sets or `chooses`, so each new row gets a value of its own. The text names these on a line of their own, outside the count. |
| `given` | Has a column that each use case that creates the row `chooses`, so the caller gives the value and the service refuses one that a row has. The text names these on a line of their own, outside the count. |

A `no_overlap(...)` rule is on the list too, counted apart: `left to the database: 2 unique
set(s) and primary key(s), 1 no_overlap rule(s), not checked`. Its `reason` is `range_overlap`, as
`verify` compares no ranges of two rows, and its `columns` are the two ends.

The list changes no verdict and no exit code. A run with a scope flag does not print it.

### Repeated runs

A run that reads nothing an earlier run did not read prints that run's result in place of
checking again. It adds one line on stderr, `note: (cached) ...`; stdout, the rest of stderr,
and the exit code are the earlier run's. `--no-cache` checks again.

`verify` keeps results under the user's cache directory, `$XDG_CACHE_HOME/rdra-ish/verify`,
never in the project. An entry holds in full, and a run compares in full:

- the path and text of every source file, and of those of the model a `refines(...)` block names, so
  an edit of any of them, a comment too, checks again, and an edit undone does not;
- every option, with the values `rdra.toml` sets, and under `--format json`, which prints them, the
  inputs as given and the working directory;
- the `rdra-ish` executable, and the z3 of the proof: its file and its version.

These runs always check, and keep nothing:

- a run with `--with-tlc`, `-o`, `--certify`, or `--no-cache`;
- a run with any `RDRA_ISH_` variable set (`RDRA_ISH_NO_VERIFY_CACHE=1` is the one to set for this).

A result is kept when every check was decided, a violation included. One that a cap, the work
budget, or the time budget left undecided, or that ends in `tool_error`, is not. A rule reported
`unproved`, or `not decided` on an `escalated:` line, does not count as undecided here, as it
does not in the result line: fixed limits stop those attempts, and the next run would stop at
them too. The directory keeps the 200 entries used last.

### JSON output

`--format json` writes one pretty-printed object and a newline to stdout, including when a
verification verdict exits 1. Diagnostics still go to stderr. The format does not change
exit codes. Usage errors and models that fail to load or build have no report.

| Key | Value |
|---|---|
| `format`, `generator` | Schema identifier `rdra-ish verify json 1` and CLI version `rdra-ish <VERSION>`. |
| `model` | `inputs`, the input paths relative to the working directory, joined by spaces; `hash`, the 16-digit hexadecimal program fingerprint used by codegen. |
| `bounds` | `instance_count`, `instances` (per-entity overrides, including the manifest), `int_range_max`, `max_states` (`null` without a cap flag), `temporal_budget_secs`, and `text` (the bounds and scope lines). |
| `scope` | `null` for a whole-model run. Otherwise `flags`, `bucs`, `entities`, and `without_flags`. |
| `result` | `ok`, `not_decided`, `counterexample`, or `tool_error`. See the result table above. |
| `tlc_result` | `null` without `--with-tlc`. With it, the same four values apply to TLC. A skipped or unfinished TLC check can leave `tlc_result` as `not_decided` without changing the exit status. |
| `state_models` | Counts for `entity_cones`, `state_models`, `states_witnessed`, `deadlocks`, `never_run`, and `errors`. |
| `proof` | `null` without a completed proof run. Otherwise `solver`, `whole_model`, counts for `proved`, `unproved`, `refuted`, and `out_of_scope`, and `rules`. Each rule has a `name`, one of those four values as `status`, and a nullable `detail`. Lemmas are not counted as rules. `unchecked_lemmas` names each `.lemma()` the proof left unproved that no cone checked. |
| `checks` | Each entry has a `name`; a `kind` of `invariant`, `after_assert`, `temporal`, `order_stability`, or `can_reach`; and a `verdict` of `ok`, `violated`, `not_decided`, `transferred`, or `tool_error`. `cone`, `states`, `proof` (rule proof status), and `transferred_from` (`<check> on <model>`) are `null` when unavailable. See below for whole-model and escalated runs. |
| `undecided` | Descriptions of undecided findings, a check's ending with `: <reason>` when the [work budget](#work-budget) is one. Scope exclusions do not trigger `--deny-undecided`. |
| `violations` | Errors from violated checks or state-model findings. Each entry has `name`, `severity` (`error`), `message`, nullable `site`, and a `trace` array of rendered lines (empty when there is no trace). A native BFS trace also has a `steps` array. |
| `unchecked_sets` | `null` in a scoped run. Otherwise one entry for each declared unique set and primary key [left to the database](#the-list-of-unchecked-sets): `reason`, `kind` (`unique`, `primary_key`, or `no_overlap`), `columns`, `entity`, `filter` (the condition of a `unique(...)` or `no_overlap(...)`, absent without one), and `text`, the reason in words. |

When a temporal check falls back to the whole model, `cone` names the whole-model module
and `states` counts its states. A `.lemma()` neither the proof nor a cone decided is a
`checks` entry with `verdict` `not_decided`, `cone` and `states` `null`, and `proof` `unproved`,
`out_of_scope`, or `null` when no proof ran, and its line is in `undecided`. When an unproved invariant fails at a larger instance bound,
`checks` keeps the base entry and appends a `violated` entry with the same `name`.
Only the latter has `escalated_instances`, a string such as `"3"` or `"Loan=4 Member=3"`.
Its `cone` and `states` are `null`. A check that holds on a run that lacks a number which may break it has `at_bound`, the text of its
`AtBound_<name>` warning.

Each structured step matches an entry in `witness.steps` from `states --format json`.
It has `action`, nullable `usecase`, `bound` instance labels, `changes`, and nullable `site`.
The change kinds are `create`, `delete`, `set`, and `tick`. A trace can have zero steps
if the initial state violates the check. Reports omit `steps` for TLC findings and for
findings without a trace.

### Value classes

A column that use cases fill by choice often has more values than any check can tell apart. A
`verify` that writes no TLA+ module cuts each cone to its value classes before it explores it: of
the values a choice offers, it keeps one for each class of values every guard and check treats
alike.

Some columns can be lumped. Such a column starts at its
default, and every write of it is a `chooses` with no `.when`, a literal `sets`, or a delete's
reset. Every read of it is a literal atom on one slot: `c == v`, `c != v`, `c in (v, ...)`, or
for a number an order such as `fee < 4` or a `@range`.
That covers every guard, rule body and premise, and after-assert post. Two values of such a column are one class when every atom
gives them the same truth value, and the cone keeps one value of each class a choice offers,
the default when the choice offers it. A copy, `sets(Ask, Ride.fee == Zone.fee)`, joins two columns: they
are lumped together or not at all, and the atoms on either tell the values of both apart. A
column a property, a `can_reach` goal, a comparison with another column, a sum, `now`, a
`@unique` key or a guarded choice reads keeps all its values, and so does each column a copy joins to it.

`check`, `codegen` and the editor cut the numbers in the same way, and no other column. They read where a
column is null off the states, so null is a class of its own there.

The rewritten cone is a strong bisimulation of the cone that keeps each step's use case
(`Lump.bisim` in [the Lean proofs](../proofs/lean/README.md#value-classes-of-create-chosen-columns)):
every check has the same verdict in both, each state model has the same findings, and each
counterexample is a run of the cone. The trace of a counterexample or a deadlock may show another
value of the same class than a run of the whole cone would.

The rewritten cone reaches fewer states, and the count `verify` prints is that smaller one. The
line of a cut cone says so, and `states` in `--format json` is the same count:

```text
Cone_Forbidden_Request_0 [Forbidden_Request_0]: ok (13 states, after value classes)
```

An `eventually` or `leads_to` assumes weak fairness, which counts a step only when it changes the
state. A use case that moves a request from one value to another of its class changes the state
of the cone and not of the rewritten one. So the cone of such a property lumps a column only when
every use case that writes it creates or deletes the row. An `always` lumps as a rule does. The
cones of `stable`, `unchanged`, `precedes` and `can_reach`, and a whole-model run, keep every value.

Under `-o` and `--with-tlc` every cone runs whole, since TLC checks the cone itself, so the counts
there can be larger than those of a plain `verify`. There a safety cone that every other route
leaves undecided gets one more try on its value classes: BFS stopped at `--max-states`
or could not finish it, and the havoc split and the proof did not decide it either.
The line of a cone the retry decides prints both counts when the engine can count the cone:

```text
Cone_Forbidden_Request_0 [Forbidden_Request_0]: ok (13 states, 133 before value classes)
```

The symbolic engine decides the retry's cone first. Otherwise it runs explicitly, stopped at
the first violation of every check, unless the engine counted it above the states the cone's
run stored before it stopped. A retry that does not decide leaves the cone's line as it was.
`RDRA_ISH_CLASSES_STATS` prints a `classes:` stderr line per cone the retry looked at.

### With TLC

Under `--with-tlc`, `verify` writes the specs and runs TLC on them while BFS runs, then on
the whole-model module of each property TLC's cones leave undecided. Each cone run uses
`-continue`. TLC reports one violated check per state, so a cone run with a violation reruns
without the checks it reported (`<module>_rest<n>.cfg`) until no new one appears.

**Specs** (`-o`, or a temp dir kept when TLC fails or the engines disagree):

- `Cone_<check>.tla` / `.cfg` per safety cone, named after its first invariant or `after`
  assertion;
- `Cone_<Property>` per `always`, `eventually`, and `leads_to`, with `Cone_<Property>_WF` for an
  `eventually` or `leads_to` and `Cone_<Property>_Full` for a reduced cone;
- under `--with-tlc`, `Cone_<Property>` per `stable`, `unchanged`, and `precedes`, and the
  `StateModel_<E>` specs of each entity cone TLC checks;
- `cones.txt`, listing each module and the checks it answers;
- with temporal properties, `RdraSpec.tla` / `.cfg` with every `PROPERTY`, and
  `RdraSpec_<Property>` per property its cone leaves undecided.

A `-o` path ending in `.tla` writes into its directory and names the whole-model module after
its stem (`<stem>_<Property>` per property). With `-o`, stdout says `wrote <n> specs and
<dir>/cones.txt`.

**Comparison.** `verify` compares the engines check by check: each safety cone's verdict and
the checks its counterexample breaks, and each property's verdict on every run both made.
`not decided` on one side is no disagreement. Two verdicts print `error[EngineDisagreement]:
<module> [<checks>]: native <verdict>, TLC <verdict>; one engine is wrong (a tool bug, not a
finding about the model)`; both result lines read `tool_error`, and the run fails with `<n>
check(s) the native checker and TLC decide differently (a tool bug)`. Every TLC counterexample,
each trace of each run, is replayed through BFS's step relation, whatever the native verdict;
a run with a trace that does not replay prints `error[EngineDisagreement]: <module> [<checks>]:
<k> of TLC's <n> counterexample(s) do not replay through BFS's step relation (the first:
<why>); ...` and counts as one disagreement.

**TLC's output** prints after the native lines. Each TLC run prints a `tlc: ` line, and a
`tlc_result: ok|counterexample|tool_error` line follows `result:`. The line of a cone,
property, or whole-model run ends with what its TLC launches cost: their wall time added up
(the reruns, `_rest<n>`, `_Full`, and `_WF` included), the `-Xmx` of the last launch, and the
workers of the first, as `(31 states, 0.9 s, -Xmx1g, 8 workers)`. A cone checked in another
cone's run, and a module over the share, launch nothing and print no cost. The `tlc:` lines
are not covered by [compatibility.md](./compatibility.md#what-is-not-covered); `tlc_result:`
is. A safety cone the native checker counted past 4,294,967,295 states (only the symbolic
engine decides such a cone) gets no TLC run, which would not end: one that has started is
stopped once the count comes, and its line reads `tlc: <module> [<checks>]: not decided (not
run: the native checker counted <n> states, over TLC's limit of 4294967295 for a cone)`. A cone
checked in such a cone does not run either: `not decided (not run: checked in <module>, whose
<n> states the native checker counted are over TLC's limit of 4294967295 for a cone)`. Neither
fails anything, and `tlc_result:` is that of the runs TLC made. A violation TLC printed before
it was stopped stands: the line reads `counterexample` and notes `stopped once the native
checker counted <n> states, ...`. A failed run prints under
`tlc: <module> (<path>):` the counterexample decoded and replayed through BFS's step relation
(the lowest binding when several give the same state), marked `from TLC`, then TLC's
`violated: ...` line and raw trace. A TLC step that matches no move prints `error: TLC step <n>
(label <action>) matches no move of the cone; BFS and TLC disagree (a tool bug). Raw TLC trace
follows.` TLC's lasso ends `State N: Stuttering` or `Back to state K: <action>`. A TLC run that
fails without a model violation fails the run with `<n> TLC run(s) that failed without a model
violation`. When TLC does not pass or the engines disagree, the run ends `specs: <dir>`, with
`(kept because a check failed)` or `(kept because the engines disagree)` for a temp dir.

```
$ rdra-ish verify samples/formal-verification/cross_order_payment_split.rdra --with-tlc
...
tlc: Cone_MultiForbidden_Order_0 [MultiForbidden_Order_0]: counterexample (31 states, 1.6 s, -Xmx1g, 8 workers)
tlc: StateModel_Order (31 states): 1 deadlock and 3 witness checks; found none
tlc: StateModel_Payment (31 states): 1 deadlock and 2 witness checks; found none
tlc: Cone_MultiForbidden_Order_0 (/tmp/rdra-ish-tlc-4242/Cone_MultiForbidden_Order_0.tla):
error[MultiForbidden_Order_0]: invariant MultiForbidden_Order_0 is violated: ...
  counterexample (3 steps, from TLC):
    ...
violated: Error: Invariant MultiForbidden_Order_0 is violated.
counterexample:
  State 1: Initial predicate
    ...
result: counterexample
tlc_result: counterexample
specs: /tmp/rdra-ish-tlc-4242 (kept because a check failed)
Error: verification failed: 1 invariant or after-assert violation(s)
```

TLC's heap and the memory it shares are under [Memory limit](#memory-limit). A run that runs
out of memory twice, or cannot rerun, is a `tool_error` whose message names `RDRA_TLC_HEAP`
and `JAVA_TOOL_OPTIONS`.

#### Getting TLC

`verify` looks for TLC in this order: `--tlc-jar`, `RDRA_TLC_JAR`, then `tlc` and `tlc2` on
`PATH`. Without one, `--with-tlc` exits 1. Homebrew has no formula that puts `tlc` on `PATH`.

- **Nix:** `nix shell nixpkgs#tlaplus` (add `--extra-experimental-features 'nix-command flakes'`
  if flakes are off); this gives TLC 1.7.4 on JDK 8. In this repository `nix develop`, and the
  flake's package on the `PATH` of `rdra-ish`, give TLC 1.8.0 on JDK 25 with a class-data
  archive that starts runs sooner.
- **The jar:** download `tla2tools.jar` from the
  [TLA+ releases](https://github.com/tlaplus/tlaplus/releases), install a JDK (11 or later for
  TLC 1.8.0), and pass `--tlc-jar` or set `RDRA_TLC_JAR`.

`verify` reads TLC 1.7.x and 1.8.0. TLC 1.8.0 is a pre-release rebuilt under one tag; the flake
pins the build of 2026-11-19 (`TLC2 Version 2026.11.19.180144`) and downloads it from this
repository's release
[`tlc-1.8.0-bc1b506`](https://github.com/manji-0/rdra-ish-dsl/releases/tag/tlc-1.8.0-bc1b506).

Use TLC 1.8.0, or TLC 1.7.x on JDK 17 or earlier. On JDK 21 and later, TLC 1.7.x reads a trace
record back wrongly, and a `-continue` run that prints many traces stops with
`java.lang.ArrayIndexOutOfBoundsException` (#314). `verify` warns once (`warning: TLC 2.19 (TLC
1.7.x) runs on Java 21.0.11; …`) when the first banner shows that pair. A run that stops on the
exception is a `tool_error`, even after printing violations; its report starts `hint: TLC
stopped with an ArrayIndexOutOfBoundsException while it read a trace back, …`.

#### Getting z3

`verify` looks for z3 in this order: `--z3`, `RDRA_Z3`, then `z3` on `PATH`. Without one it
prints `note: z3 not found on PATH: the proof was skipped (install z3, or pass --no-prove to
run without it)` on stderr and runs as under `--no-prove`: the same output otherwise, and the
same exit code. Under `--prove` or `--deny-unproved` a missing z3 is an error (exit 1)
instead.

- **Nix:** `nix shell nixpkgs#z3`; `nix develop` here provides it.
- **A package manager:** `apt install z3`, `brew install z3`, or `pip install z3-solver`.

The proof's budgets were measured on z3 5.4.1, the version `nix develop` provides, and 5.1.0. Another
version, as a package manager may install, runs the same and prints a `note:` (see
[Proofs](#proofs)).

### Proofs

The proof prints one `proved:`, `unproved:`, `out of scope:`, or `refuted:` line per selected
rule. A rule left `unproved` that BFS passes is checked again at one and two instances more,
on its own cone: an `escalated: <rule>: ok at 3 instances, counterexample at 4 instances (BFS
on its cone; ok at 2)` line follows the proof's, and a counterexample there is an error that
fails the run, with its trace. Where the cone's entities have different counts (`--instances
E=k`), each count is listed, as `ok at Loan=3 Member=2 instances`. The set of rules and lemmas a proof keeps is stored as a certificate under the user's cache
directory (`XDG_CACHE_HOME`), never in the project, and offered to the next run on the same
encoding, which re-checks it in one round and reuses it only when every rule is in it and the
round passes. A missing, stale, or damaged certificate costs only that round; the output is the
same with or without one. `RDRA_ISH_NO_PROOF_CACHE=1` turns it off. A rule BFS violated in the same run is not tried: it reads `refuted: <rule> (BFS
counterexample at <n> instances)`, with no CTI, and `--deny-unproved` does not count it. The
`OK:` line gains `; <n> of <m> rules proved for any number of rows and every --int-range-max
from <least> to <greatest>, in the whole model`, the claim each `proved:` line ends with too
([what it covers](formal-verification.md#proofs-for-any-number-of-rows)). A rule
the SQL schema does not enforce is marked `[not enforced by the SQL schema: <why>]`, and a
`proof: the SQL schema leaves ...` line counts them. Each z3 check has a fixed budget of z3
resource units, not time, so the verdicts do not depend on the machine or its load. The
budgets were measured on z3 5.4.1 and 5.1.0; with another z3, or one whose `z3 --version` line cannot be
read, the run prints `note: z3 <version> is not a version the proof's resource limits were
measured on (5.4.1, 5.1.0); a check may give up, or settle, where it would not on those` on stderr,
and nothing else changes. An
invariant cone that neither the symbolic engine nor BFS can finish is `ok` when z3 proves every
rule in it (see [Work budget](#work-budget)). See
[Proofs for any number of rows](./formal-verification.md#proofs-for-any-number-of-rows).

---

## `refines`

Check that the model refines the one its [`refines(...)` block](./language-reference.md#refinement-between-two-models-refines)
names (#683; [refinement.md](./theory/refinement.md#the-implementation)). A model with an
[`overlays(...)` block](./language-reference.md#a-protocol-layer-written-as-a-delta-overlays) is
read as the whole lower model it stands for, and checked against the model it names the same way.

```
rdra-ish refines <INPUTS...> [--max-states <N>] [--memory <SIZE>] [--no-transfer]
                 [--z3 <PATH>] [--bounded] [--print-elaborated]
                 [--instance-count <N>] [--instances <ENTITY=N>]... [--int-range-max <N>]
```

| Flag | Default | Meaning |
|---|---|---|
| `--max-states <N>` | none | Cap on the states of the search of the model. Past it, `RefinesUndecided`. |
| `--memory <SIZE>` | `memory` under `[check]`, else none | As `check`. |
| `--instance-count <N>` | `1` | Both models are built at it. |
| `--instances <ENTITY=N>` | `instances` under `[check]` | An entity of this model; the refined model's entity it maps to gets the same slots. |
| `--int-range-max <N>` | `5` | Both models are built at it. |
| `--no-transfer` | off | Stop after the check: do not decide the refined model's rules or report them for this model. |
| `--z3 <PATH>` | `RDRA_Z3`, else `z3` on PATH | The z3 that proves the block's `.invariant(...)` for any number of rows. |
| `--bounded` | off | Check the block's `.invariant(...)` at the bounds only, on its states enumerated without a search, even where z3 is found. |
| `--print-elaborated` | off | For an `overlays(...)` block: print the lower model it stands for as plain `.rdra`, then the `refines(...)` block with the whole mapping written out, and exit `0` without checking. |

Both models are built at the same bounds, and the refined model's state is read off this
one's through the block's map. The command checks that every initial state maps to an
initial state of the refined model, then searches this model's states and checks every step
from a reached state: a step of a mapped use case must be a step of the use case it maps to
between the two states' images, computed by the refined model's own step relation, and a
stutter must leave the image unchanged. A stutter whose writes touch no mapped column is not
compared: it cannot change the image.

With a [`.variant(...)`](./language-reference.md#refinement-between-two-models-refines), the
same search also checks, on every step that changes this model's state, that a stutter's step
lowers the variant (`RefinesVariant` otherwise), and that a mapped use case's step changes the
image (a `note:` otherwise), and looks for a state this model cannot leave while the refined
model can leave its image (a `note:` with the trace to it). A `variant:` line on stderr says
what the check read.

After a passing check, `refines` decides the refined model's state rules, `after`
assertions, and temporal properties by a search of that model at the same bounds, `eventually`
and `leads_to` under `WF_vars(Next)` alone (each property's `.fair` dropped), and prints one
stdout line per check ([The transfer](./theory/refinement.md#the-implementation)):

- `transferred: <name>: ...` when the refined model's search finds it holding. A state rule
  then holds on every reachable state of this model, read through the map (R2); an `after`
  assertion holds after every step of the use cases mapped to its use case that changes the
  image (R3a). An `always` holds on every reachable state of this model, read through the map
  (R2); a `stable` or `unchanged` of every step of this model, a stutter included (R3); a
  `precedes` of every finite trace of this model (R4a). The claim is for the `bounds:` line's
  bounds.
- `transferred: <name>: holds of this model under WF_vars(Next), ... (R15′)` for an `eventually`
  or `leads_to` the refined model holds, when the variant falls on every stutter step, every
  mapped step that changes this model's state changes the image, and this model stops only
  where the refined one does: the property, read through the map, holds of every behaviour of
  this model under its `WF_vars(Next)`. When this model can stop where the refined one moves,
  the line says `on every behaviour of this model that never stops ... (R14′)` instead.
- `not transferred: <name>: ...` when the refined model breaks it (its counterexample follows
  on stderr), when that model's search stopped at a cap (but for a state rule z3 proves, as
  below), for a liveness property without a
  variant, with a variant that fails or a mapped step that leaves the image, or that the
  refined model holds only under its `.fair(...)`, and for each `can_reach` goal of the
  refined model, with the reason. Decide these with `verify` on this model.

A failed check transfers nothing.

With an [`.invariant(...)`](./language-reference.md#refinement-between-two-models-refines), the
refinement is checked by the invariant first, action by action and not on the search
([The invariant](./theory/refinement.md#the-implementation)): with z3, the invariant is proved
inductive and each use case's step shown to map on every state of it, for any number of rows;
without z3, or with `--bounded`, the same on every state of it at the bounds. `invariant:` lines
on stderr say what was proved: each condition `inductive`, the lemmas kept with it, Definition
P per use case, and the native moves the lifted conditions were held to. A stdout line names how
the refinement was established, `refinement: established by the invariant (R6), with z3, for
any number of rows at Int 0..<m>`, `... on its states at these bounds, without a search and
without z3`, or `... by the search (R6a) at these bounds`. Where the invariant fails and the
search passes, the transfer is at the bounds and the run exits 1 for the invariant's error.
Where it establishes the refinement with z3, a state rule of the refined model that z3 proves
there transfers for any number of rows: `transferred: <name>: holds on every reachable state of
this model, read through the mapping, for any number of rows at Int 0..<m> (R2 with ...)`.

```text
$ rdra-ish refines samples/formal-verification/refines_order_protocol.rdra
refines: skills/rdra-ish-verify/samples/refines_order.rdra
bounds: 1 instance per entity, Int 0..5, for both models; no state cap
invariant (Z3 version 4.8.12 - 64 bit): Order.paid == true when Order.request == waiting, Order.status == placed; checked for any number of rows at Int 0..5
invariant: inductive: Order.paid == true when Order.request == waiting, Order.status == placed
invariant: lemma: an absent Order row holds base values
invariant: lemma: no Order row is ever deleted
invariant: Definition P under the invariant: initial states: map to initial states; RecvPlaceAck -> Place: holds; RecvConfirmOk -> Confirm: holds; Open -> Open: holds; Pay -> Pay: holds; SendPlace, SendConfirm: stutters discharged by their write sets (Lemma P2)
invariant: the lifted conditions held to 18 native moves of this model at these bounds, from the 7 states its search reaches and the 12 states where the invariant and its lemmas hold, reached or not
checked: 1 initial state, 7 states and 8 steps of this model; 6 mapped steps checked against the steps of the refined model, 0 stutter steps compared with the image; the 2 stutter steps of SendPlace, SendConfirm not compared: they write no mapped variable (Lemma P2)
variant: the number of rows that meet Order.request == idle (0 to 1 on the reached states) falls on each of the 2 stutter steps that change the state (P3)
refinement: established by the invariant (R6), with z3, for any number of rows at Int 0..5
variant: the number of rows that meet Order.request == idle (0 to 1 on the reached states) falls on each of the 2 stutter steps that change the state (P3)
transfer: the refined model's state rules, `after` assertions and temporal properties, decided by its own search (5 states) at the bounds above, the liveness properties under WF_vars(Next) alone, read on this model through the mapping; what holds there holds here at these bounds (R2, R3, R3a, R4a, R14′ and R15′ of docs/theory/refinement.md)
transferred: Forbidden_Order_0: holds on every reachable state of this model, read through the mapping, for any number of rows at Int 0..5 (R2 with the refinement by the invariant and the refined model's proof of it)
transferred: AfterAssert_Confirm_0: after Confirm: holds, read through the mapping, after every step of RecvConfirmOk that changes the image (R3a)
transferred: PaidStaysPaid: holds of every step of this model, a stutter included, read through the mapping (R3)
transferred: PaidBeforeConfirmed: holds of every finite trace of this model, read through the mapping (R4a)
transferred: PlacedConfirmed: holds of this model under WF_vars(Next), read through the mapping (R15′)
transferred: OrderConfirmed: holds of this model under WF_vars(Next), read through the mapping (R15′)
OK: no errors within 1 instance per entity, Int 0..5
```

A failure is `error[<name>]:`, at most one per use case:

| Name | When |
|---|---|
| `RefinesInit` | An initial state maps to a state that is not initial in the refined model. |
| `RefinesStep` | A step maps to a use case that has no step between the images. The trace of this model to it, the image of that trace in the refined model, what the step does to the image, and what the use case does there follow. |
| `RefinesStutter` | A stutter changes the image. |
| `RefinesVariant` | A stutter's step that changes the state does not lower the variant. Its trace, and the variant before and after it. The rules still transfer; no liveness property does. |
| `RefinesUndecided` | The search stopped at `--max-states`, with no invariant that establishes the refinement; or the invariant's states at the bounds are too many for `--bounded`. |
| `RefinesInvariant` | A condition of the invariant is not inductive: a step breaks it from a state of the invariant (with z3, the step and its rows from the solver's model; at the bounds, the two states). |
| `RefinesInvariantInit` | An initial state breaks a condition of the invariant. |
| `RefinesLocalStep` | From a state of the invariant, a step of a mapped use case has no step of its use case between the images: its guard does not imply that use case's on the image, or its effect on the mapped columns is not that use case's (Definition P (a)). The state and the step follow. |
| `RefinesLocalStutter` | From a state of the invariant, a stutter changes the image (Definition P (b)). |
| `RefinesLocalInit` | z3 could not show that the initial states map to initial states. |
| `RefinesUnknownName`, `RefinesUnmapped`, `RefinesDomainMismatch`, `RefinesUnsupported`, `RefinesModel` | The map cannot be checked as written ([the block](./language-reference.md#refinement-between-two-models-refines)); nothing is explored. |
| `RefinesNeverRuns` | An `overlays(...)` block only: a commit step that no step of the search takes, so the refinement holds of it because there is nothing to hold. Nothing transfers. Read on a complete search only. |
| `RefinesStuck` | An `overlays(...)` block only: a reached state no step leaves, whose image the refined model can still move (the deadlock condition of the liveness transfer). The trace of the model to it follows. Nothing transfers. Read on a complete search only: a state a capped search did not expand has no step. |

**Exit codes.** `0` when the model refines the other one at these bounds and its variant and
invariant, if it has them, hold, `1` on any error, a model that does not load, or a search that
stopped with no invariant that establishes the refinement. A `fault:` line (a check of the
invariant's own output failed, a tool bug) is an error. A model with neither block is an error.
`--print-elaborated` exits `0` with the model on stdout, or `1` for a model with a `refines(...)`
block (it is the whole lower model already) or with modules or imports (one flat model cannot
say them); comments are not kept.
The verdict is about these bounds only, as `check`'s are. A check the refined model breaks
does not change the exit code: it is that model's finding, for `verify` on it.

## `list`

Print model elements to stdout.

```
rdra-ish list <INPUTS...> [--kind <KIND>] [--format table|json|csv|markdown]
```

| Flag | Default | Meaning |
|---|---|---|
| `--kind <KIND>` | `actor` | The kind to list; see below. |
| `--format` | `table` | `table`, `json`, `csv`, or `markdown` (a Markdown table with the CSV columns). `--kind surface` prints its canonical text only; another `--format` exits 2. |

An empty `table` result says so (`No APIs found.`), except for `surface`. CSV prints the header
only, Markdown the header and separator, JSON `[]`. **Exit codes:** `0`; `1` on a load error;
`2` on a usage error.

| Kind | Columns or content |
|---|---|
| `actor` | `id,label,description` |
| `buc` | `id,label,business,usecases,description` (use cases in declaration order) |
| `usecase` | Preconditions, guards, postconditions, alternatives, errors, then `description,bucs,screens,apis,actors,permissions,media`; see [Links](#list-links) |
| `goal` | `id,label,metric,baseline,target,window,description,requirements` (achieving requirements, `\|`-joined) |
| `requirement` | Requirement metadata, ending `rationale,goals,bucs,description` (`\|`-joined) |
| `adr` | Decision metadata and the targets of `decides` |
| `adr-impact` | One row per pair of an ADR and a target |
| `nfr`, `constraint` | Non-functional metadata |
| `quality`, `flow`, `step`, `system`, `variation`, `screen`, `event`, `timer` | Id and label |
| `field` | Field metadata, `Entity.column` mappings, then `screens`; see [Links](#list-links) |
| `api` | API contract metadata: `api_id,api_label,method,path,idempotency,mode,auth_scheme`, then `request,responses,errors,permissions`; see [Links](#list-links) |
| `dto` | DTO fields, with the `sensitivity` of each |
| `entity` | Each column with type, PK / unique / index / FK flags, FK optionality and actions, checks, soft-delete / history / tenant markers, derived expressions, `sensitivity` (`personal`, `secret`, or empty) |
| `condition` | The `holds` body, the variations and state models it combines (from the body, or `combines` when there is none), and the `applies_to` targets |
| `rule` | Every rule and condition: `kind,label,entities,rule,applies_to,site`. `kind` is `forbidden`, `invariant`, `required`, `exclusive`, `quantifier`, `after`, or `condition`; `label` is the `.label` (empty when none); `applies_to` is the use case an `after` follows or what a condition guards; `site` is `file:line` |
| `permission-callables` | Each permission with the use cases and APIs that require it, and `UseCase->Api` paths |
| `actor-permission-audit` | Inferred actor-side assignment gaps |
| `business-inputs` (alias `actor-inputs`) | Inferred actor-entered fields |
| `buc-roles` | See below |
| `transition` | See below |
| `screen-transition` | See below |
| `effect` | See below |
| `event-flow` | See below |
| `flow-step` | See below |
| `value` | See below |
| `surface` | See [Surface text](#surface-text) |

**`--kind buc-roles`** is a matrix: rows are the actors, then the external systems, each by
id; columns are `role` (the label), `kind` (`actor` or `extsystem`), and one per BUC, headed by
its label, ordered business by business (each BUC under its first business; BUCs of no
business last). A cell is `担当` for an actor that `performs` the BUC, a use case in it, or a
step in it; `イベント送信` for an external system that raises an event starting the BUC or one
of its use cases; `イベント受信` for one an event raised by its use cases reaches; both joined
with `、`; empty otherwise.

**`--kind transition`** is the table behind `diagram --kind state`, one row per drawn
transition: `entity,column,from,to,usecase,guards,actors,site`, ordered by state model, then the
Enum order of `from` and `to`, then use case id. `from` and `to` are `label (value)` (`予約済
(scheduled)`); `usecase` is `label (id)`; `guards` are the labels of conditions whose body
guards the use case; `actors` are the labels of its direct performers plus those of each
containing BUC (an event- or timer-started use case: direct `performs` only); `site` is the
`transitions` line. Several values are `|`-joined.

**`--kind screen-transition`** is one row per `navigates`, in declaration order:
`from,to,usecase,usecase_label,bucs,site`. `from` and `to` are screen ids; `usecase` and
`usecase_label` are the `.via` use case, empty when the `navigates` has none; `bucs` are the ids
of the BUCs that contain that use case, `|`-joined; `site` is the `navigates` `file:line`. The
dashed business-order edges of `diagram --kind screen` are not transitions the UI offers, and
are not listed. With `--format json` every cell is a string, as in the other kinds.

### List links

The last columns of three kinds hold ids, `|`-joined:

- `usecase`: `actors` are its direct performers plus those of each containing BUC (an event-
  or timer-started use case: direct `performs` only); `permissions` and `media` are those
  `requires_permission` and `requires_medium` declare on the use case, not on its APIs.
- `api`: `request`, `responses` and `errors` are the DTOs of `request`, `response` and
  `error_response` (the DSL declares no status code); `permissions` are its
  `requires_permission`.
- `field`: `screens` are the screens that `contains` it. A DTO declares its own fields and
  contains no `field`; `list --kind dto` lists them.

### Implementation facts

`effect`, `event-flow`, `flow-step` and `value` list what a use case's implementation reads
from the model and the other kinds do not carry. `site` is `file:line`; several values are
`|`-joined.

**`--kind effect`** is one row per declared write, in declaration order:
`usecase,op,entity,column,from,to,via,condition,site`.

| `op` | Declaration | `column`, `from`, `to` |
|---|---|---|
| `create`, `update`, `delete` | `creates`, `updates`, `deletes` | All empty |
| `set` | `sets`, or a `drives` of a value equality | `to` is `present`, `null`, `true`, a number, an enum value id, or the source of a copy or addition (`Order.total`, `Order.total + 1`) |
| `transition` | `transitions` (one row per source) | Value ids |
| `choose` | `chooses` | `to` is the value id, empty when any value may follow |
| `drive` | `drives` of a comparison | `to` is `stock < selling is true` |
| `link`, `relink`, `unlink` | `links`, `relinks`, `unlinks` | `entity` is the child, `column` its key columns, `to` the parent entity |

A `creates`, `updates` or `deletes` declared on an API has one row per use case that
`invokes` it, with the API id in `via`; `usecase` is empty when none does. `condition` is the
body of the declaration's `.when(Cond)`, as `--kind condition` prints it. A condition that
`applies_to` puts on the whole use case is in `--kind condition`, not here.

**`--kind event-flow`** is one row per `raises` and `triggers`, in declaration order:
`event,event_label,event_kind,direction,node_kind,node,bucs,site`. `event_kind` is `event` or
`timer`. `direction` is `raised_by` (`node` raises the event) or `starts` (the event starts
`node`; for an external system, is delivered to it). `node_kind` is `usecase`, `buc` or
`extsystem`; `bucs` are the node itself for a BUC, the BUCs that contain a use case, and empty
for an external system.

**`--kind flow-step`** is one row per step of a flow:
`flow,flow_label,bucs,step,step_label,actors,usecases,apis,events,next,branches,exceptions,repeats,site`.
Flows are in declaration order, and steps in the order the flow `contains` them; a step no
flow contains comes last, with `flow` empty. `actors` `performs` the step; `usecases`, `apis`
and `events` (timers included) are what it `covers`; `next`, `branches`, `exceptions` and
`repeats` are the targets of its `precedes`, `branches`, `excepts` and `repeats`. `site` is
the step's declaration.

**`--kind value`** is one row per value of each `Enum` or variation column, by entity id, then
column and value in declaration order: `entity,column,type,value,label,is_default,site`.
`type` is the variation id, empty for an inline `Enum`; `label` is empty when the value
declares none; `is_default` is `true` for the column's `@default`. `site` is the column of an
inline `Enum`, and the declaration of a variation. A variation no column uses is not listed.

### Surface text

`--kind surface` prints one line per published element (`exposes` and `shares`; see
[Publishing to other models](./language-reference.md#publishing-to-other-models)), by kind in
the order `usecase`, `event`, `entity`, `writer`, `shared`, then by id. A model that publishes
nothing prints nothing. The format is frozen: a consumer's lock records this text.

```text
usecase Login "Log in" caller(actor) requires(CanLogin) raises(EvLoggedIn)
entity SessionView "Session (published)" upsert { session_id: Int @pk  account_id: Int  status: Enum(active, ended) }
writer SessionView Login: status == active
writer SessionView (unexposed): status == ended
```

- `usecase <Id> "<label>" caller(<kind>)`, then `requires(<permissions>)` and `raises(<events>)`
  when present, each sorted.
- `event <Id> "<label>"`.
- `entity <Id> "<label>" <append | upsert> { <columns> }`: each column `name: Type` with `@pk`,
  `@unique`, `@null`, two spaces between columns.
- `writer <Entity> <UseCase>: <effects>` per exposed use case that writes the entity, use cases
  by id. A column `sets` is `col == val`; a proposition is `<prop> == true|false`; effects are
  sorted; a writer with no `sets` has no colon. The unexposed writers merge into one last line,
  `writer <Entity> (unexposed)`, so internal names never leak.
- `shared <Id> "<label>" { <columns> }` per `shares`.
- A `<label>` is quoted, with `\\`, `\"`, `\n`, and `\r` escapes. Ids, column names, types, and
  values never need escaping.

---

## `states`

Derive each entity's reachable state patterns, across BUCs. See
[state-derivation.md](./state-derivation.md).

```
rdra-ish states <INPUTS...> [--format table|csv|json]
                [--screen <ID> ... | --screens]
                [--max-patterns <N>] [--max-states <N>] [--memory <SIZE>]
                [--instance-count <N>] [--instances <ENTITY=N>]... [--int-range-max <N>]
                [--buc <ID>]... [--entity <ID>]... [--without-usecase <ID>]...
                [--without-buc <ID>]... [--actor <ID>]...
```

| Flag | Default | Meaning |
|---|---|---|
| `--format` | `table` | `table`, `csv`, or `json` ([Output formats](./state-derivation.md#output-formats)). `typescript` / `type-script` were removed: exit 2, naming [`codegen --lang ts`](#codegen). |
| `--screen <ID>` | none | Project the lifecycle onto this screen. Repeat for more screens. An unknown ID is an error. |
| `--screens` | off | Project the lifecycle onto every declared screen. A model without screens is an error. |
| `--max-patterns <N>` | 2^(10 + 8·(n − 1)) for n = `--instance-count` (`1024`, `262144`, ...) | The most rows listed of one entity. Past it the list ends, marked `truncated`, with the warning `RowsCut`; the findings are those of `check`. In screen mode, a cap per screen: past it, the result is `truncated` and `PatternCapReached` is an error. |
| `--max-states <N>` | none | As `check`. Past it, `truncated` and `StateCapReached`, which names what the states vary in ([example](./state-derivation.md#exploration-by-cone-of-influence)). |
| `--memory <SIZE>` | `memory` under `[check]`, else none | As `check`. |
| `--instance-count <N>` | `1` | As `check`. |
| `--instances <ENTITY=N>` | `instances` under `[check]` | As `check`. |
| `--int-range-max <N>` | `5` | As `check`. |
| `--buc`, `--entity`, `--without-usecase`, `--without-buc`, `--actor` `<ID>` | whole model | See [Partial runs](#partial-runs). Under `--entity`, every format holds only those views. |

Without a screen flag, entity views go to stdout. In the table each entity opens with an
`axes:` line, the domain of each axis, and a `labels:` line when an inline `Enum` has labelled values
(`status[pending=受付前|paid=支払済]`). With `--format json`, each pattern carries a `witness`:
a shortest path to its first state, as `start` and `steps` with sites. stderr carries the
`bounds:` line, diagnostics that name no entity, and the `not checked:` block.

### Screen states and actions

Screen mode shows the entities in `shows` and fields with `maps_field`. If neither names an
entity, it uses the entities the bound use cases read or write, including through invoked APIs.
A use case is bound by `displays(UC, Screen)` or by `.via(UC)` on a navigation out of the
screen. Screen mode can use the BUC, actor and `--without-*` scopes, but cannot be combined with
`--entity`. It projects reachable states; use `check` to verify model constraints.

Each screen gets an independent exploration at the given bounds. Patterns use the displayed
state columns, the existence of each displayed slot, and run marks and tracked events read or
written by bound use cases. A pattern is initial if it occurs in an initial lifecycle state.
It is terminal if no reached state with that pattern can leave it by a transition or navigate
to another screen, or if all displayed slots have reached their declared ends or have been
deleted and no displayed run is pending or navigation can leave. In truncated results, the
absence of an outgoing transition does not establish that a state is terminal.

A use case is enabled if it has a valid move in any reached state with that pattern.
`active_steps` names the actions that can make those moves, including individual steps of a
split use case.
A read-only use case has no lifecycle action. It is enabled if any entity it reads is present
in a reached state with that pattern, or if it reads no modeled entity. Enabled use cases have
no blockers. For a disabled use case, the blockers explain the failed preconditions and guards
of its steps in the first state that reached the pattern.

- `table` prints the axes and a row per pattern with enabled steps, blocked use cases, and
  the witness's action sequence.
- `csv` prints one row per screen, pattern, and bound use case. Screens without bound use cases
  have no rows. The columns are `screen_id`, `screen_label`, `pattern_idx`, `usecase_id`,
  `state_summary`, `is_initial`, `is_terminal`, `enabled`, `active_steps`, `navigates_to`,
  `blocked_by`, and `witness`. Diagnostics go to stderr.
- `json` prints one object with the following keys.

| Key | What it holds |
|---|---|
| `format`, `generator` | Schema identifier `rdra-ish screen-states json 1` and version `rdra-ish <VERSION>`. |
| `model` | `inputs`, the input paths relative to the working directory, joined by spaces. `hash` is the 16-digit hexadecimal program fingerprint used by `verify` and `codegen`. |
| `bounds` | `instance_count`, `instances` (per-entity overrides, including the manifest), `int_range_max`, `max_states` (`null` with no state cap), `max_patterns` (the effective pattern cap), and `text` (the bounds and scope lines from stderr). |
| `scope` | `null` for `--screens` without lifecycle filters. Otherwise `screens` lists IDs passed with `--screen` and is empty for `--screens`. `bucs` lists IDs passed with `--buc`. `without_flags` lists the `--without-*` and `--actor` filters with their values. |
| `screens` | Screen projections sorted by `screen_id`. Each contains `screen_id`, `screen_label`, `entities`, `fields`, `navigations`, `axes`, `states`, `truncated`, and `diagnostics` (`code`, `severity`, `message`). |

JSON `fields` contain `id`, `label`, `access`, `required`, `source`, `mapped_entity`, and
`mapped_column`. `navigations` contain `to_screen`, `to_label`, and `via_usecase`.
`axes` contain `key`, `entity`, `slot` (one-based), `source` (`existence`, `column`, `run_mark`,
or `event`), `kind`, and `domain`. The source's details are in `column`, `mark` (`usecase`,
`step`), or `event` (`id`, `handler` for counted triggers). Unset details are `null`.

Each state contains `idx`, `values`, `is_initial`, `is_terminal`, `witness`, and `actions`.
`values` are keyed by `Entity.column`, `Entity.@exists`, `run_mark:UseCase:step` (a Boolean),
or `event:Event`. Multiple slots use `Entity[n]`; repeated mark or event keys add
`@Entity[n]` (or `@Entity`) and, for counted events, `:Handler`. Columns on absent or deleted
slots are `null`. The witness uses the same `start`, `steps`, `over_bound`, and `free_triggers`
keys as entity states.

An action contains `usecase_id`, `usecase_label`, `actors`, `read_only`, `enabled`,
`active_steps`, `navigates_to`, and `blocked_by`. Each blocker has a `kind` and these details:
`entity_absent` and `target_bound_reached` have `entity`; `state_mismatch` has `entity`,
`column`, `expected`, and `actual`; `condition_failed` has `condition`, `label`, and `formula`;
`missing_trigger` has `event`; `in_flight_mark` has `step` and `detail`; `guard_failed` has
`detail`.

**Exit codes.** By structured severity, in every format: `1` when an error finding is present
(a capped exploration still prints its partial report), else `0`. Screen selection errors
also exit `1`; conflicting flags exit `2`.

---

## `codegen`

Print the model's domain types and functions as TypeScript, Rust, or Go, for an agent to
finish.

```
rdra-ish codegen <INPUTS...> --lang ts|rust|go [-o <FILE> | --check <FILE>] [--package <NAME>]
                 [--allow-failing] [--conformance <FILE> [--conformance-states <N>] [--adapter]]
                 [--no-seal] [--verus <DIR>] [--pbt <FILE>]
rdra-ish codegen <INPUTS...> --format json [-o <FILE>] [--allow-failing]
                 [--buc <ID>]... [--usecase <ID>]... [--entity <ID>]... [--event <ID>]...
rdra-ish codegen <INPUTS...> --code
rdra-ish codegen <INPUTS...> --probe
rdra-ish codegen <INPUTS...> --replay <CASE>
```

Most of `codegen` is experimental. [compatibility.md](./compatibility.md#the-typescript-types-of-codegen)
covers one part: the types it prints for a model `check` passes. In TypeScript they are `Result`,
`InvalidValue`, `InvalidRow`, the scalars, the id types, the value sets, the state types with
`<Entity>Kind`, the `<Entity>Row` types, and the signatures of their companion objects and of
`parse<Entity>Row`, and in [Rust and Go](./compatibility.md#the-rust-and-go-types-of-codegen)
the same types. Everything else may change in any release: the functions, rule checks,
dispatchers, header and obligations, `--allow-failing`, `--check` and the fingerprint, and
`--no-seal`. [Code Generation](./codegen.md) says what the output holds and
guarantees. [The design](./design/algebraic-codegen.md) describes where it is
going, and [Generated code style](./design/algebraic-codegen.md#generated-code-style) the shapes.

| Flag | Default | Meaning |
|---|---|---|
| `--lang` | none | `ts` (alias `typescript`), `rust`, or `go`. Required, except with `--format json`, `--code`, or `--probe`. |
| `--format` | `code` | `json` prints the contract as data; see [The JSON contract](#the-json-contract). Not with `--conformance` or `--check`. |
| `--buc <ID>` | none | JSON only. Keep the use cases reachable from this BUC. Repeatable. |
| `--usecase <ID>` | none | JSON only. Keep this use case. Repeatable. |
| `--entity <ID>` | none | JSON only. Keep this entity and use cases that read or write it, including via an invoked API. Repeatable. |
| `--event <ID>` | none | JSON only. Keep use cases that raise this event and follow its downstream triggers. Repeatable. |
| `--code` | off | Write every file the [`[code.<lang>]` tables](#the-code-tables) name (domain code, traces, probe), paths and sites relative to `rdra.toml`. Not with other flags. |
| `--probe` | off | Write only the probe of each table that names one. Not with other flags. |
| `-o`, `--out <FILE>` | stdout | Write to this file. |
| `--package <NAME>` | `domain` | Go only: the package name. Put the file in its own directory and finish it in another package, so only code outside it is kept from building a state. |
| `--allow-failing` | off | Generate when `check` fails. The state types then narrow no column, there are no functions or rule checks, and each error is an obligation `NotMet_<error>`. |
| `--conformance <FILE>` | none | On a model `check` passes, also print the conformance port and harness, and write the traces to `FILE`. |
| `--conformance-states <N>` | `262144` | The most states the BFS of each cone of the traces explores. A cone is the part of the model that decides one or more use cases. After writing the traces, `codegen` prints their coverage statement on stderr (as [`check --code=run`](#what-a-run-covers) does), and `warning: <traces>: the conformance BFS stopped at its cap ...` when it stopped there. |
| `--no-seal` | off | `--lang ts` only (else exit 2). By default each state type has a property keyed by an unexported `unique symbol`, so code outside the module cannot write a state as an object literal (TS2741); a type assertion still gets around it. This leaves the property out. `--seal`, the option that asked for it before v6.0.0, is accepted and does nothing. |
| `--check <FILE>` | none | Generate again and compare with `FILE` instead of printing. Not with `-o`. With `--conformance <TRACES>`, also compares the traces by hash. |
| `--adapter` | off | Experimental, with `--conformance` only (else exit 2). Print the [model adapter](#the-model-adapter) in place of the domain code: plain data of the model's state and calls, `ModelAdapter`, and its harness. The traces are the same. Not with `--code`, `--probe`, `--no-seal` or `--verus`. |
| `--pbt <FILE>` | none | Experimental, `--lang ts`, `--lang rust` or `--lang go` (else exit 2), with `--conformance` and `-o`. Also write to `FILE`, in the directory of `-o`, a model-based property test, for fast-check in TypeScript and for proptest with proptest-state-machine in Rust (a module the service declares under `#[cfg(test)]`, which reads the domain module as `super::<stem of -o>`, so the stem must name a module: an identifier, not a keyword, `mod`, `main`, `lib` or the stem of `FILE`, else exit 1): a model port built from the core, then generated cases with two rows per entity, each starting on a trace's calls and checked by `conform`; created rows take the ids the model gives them. The domain code does not change. The model port runs every action, the steps of split use cases and functions that take lists of related rows among them. For `--lang go`, `FILE` is a `_test.go` file for `pgregory.net/rapid` in any directory under the `go.mod` that names the domain package's import path (else exit 1); it is in package `<pkg>_test` (the package clause of that directory, or `--package` beside `-o`), dot-imports the domain package and checks with `Conform`; the domain package does not import rapid. Not with `--code`, `--probe`, `--check`, `--no-seal`, `--adapter` or `--verus`; in a project, `pbt` in `[code.ts]`, `[code.rust]` or `[code.go]` has `--code` write the test with a runner, which [`check --code=run --pbt`](#the-property-test---pbt) runs. See [the design](./design/pbt-conformance.md). |
| `--replay <CASE>` | none | Experimental. Replay `CASE` (`-` reads stdin), a file in the traces format such as the counterexample the `--pbt` test prints, through the model's step relation, at as many rows per entity as the case names. Each line names a trace and what the model makes of it. The last line is `verdict: service` (the model agrees with every step, so a service that fails the case is wrong; exit 0), `verdict: core` (the model disagrees with a step, so the generated core or the model port's store is wrong; exit 1), or `verdict: outside` (the model cannot hold the case; exit 1). A file that is not a case is an error, exit 1. Takes only the inputs. See [Attributing a failure](./design/pbt-conformance.md#attributing-a-failure-service-or-core). |
| `--verus <DIR>` | none | Experimental, `--lang rust` only (else exit 2). Also write to `DIR` a Verus crate in which a modified core is checked against the verified model for any number of rows: check it with `verus DIR/main.rs`. The ordinary output does not change. Covers `Enum`, `Bool` and key columns, conditions with quantifiers and counts, creates and deletes; on another model it writes the ordinary output, prints one line per reason, and exits 1. Not with `--code`, `--probe`, `--check` or `--conformance`. See [the design](./design/verus.md). |

**Exit codes.** `0` when written or matched, or when `--replay` finds the model agrees with
the case; `1` when `check` fails (without `--allow-failing`), on model errors, when `--replay`
finds a step the model disagrees with or a case outside the model, on a name collision (two declarations that generate one
type name, such as an entity `OrderStatus` beside the inline `Enum` of `Order.status`), or when
`--check` finds a difference; `2` on a usage error.

`codegen` runs `check` first, at its bounds, and prints them in the header. Everything below
rests on the rules `check` verifies.

**Header and obligations.** The output is one compilation unit: a TypeScript module, a Rust
module file, or a Go file (`// Code generated by rdra-ish codegen. DO NOT EDIT.`, as `gofmt`
prints it). It opens with the **obligations**: what `check` and `verify` assume of the data and
no type enforces, each named and with its site. The name is the invariant's where `check`
checks one (`Unique_*`, `MinCard_*`, `MaxCard_*`, `Check_*`, marked `[checked]`), else
`Ref_<Entity>_<columns>`, `Unique_<Entity>_<columns>`, `OnDelete_*`, `OnUpdate_*`,
`Derived_<Entity>_<column>`, `OneTransaction`, `RunMarks_<UseCase>`, `CompleteRows_<Type>`,
`RuleChecks`, `Fair_<Property>`, `Timer_<Timer>`, or `NotMet_<error>`. `Fair_*` and `Timer_*` ask
the service to keep running: a liveness property (`eventually`, `leads_to`) holds only where the
use cases it names are not starved, and a timer is a scheduler the service has. A name does not move when the model gains an unrelated
declaration, so the [obligation ledger](#check---code) can name it. The header also lists the
use cases with no function and why, and **candidate rules**: a nullable column that every
reachable row of a state holds present (or null) with no rule saying so, printed as the
`invariant` or `forbidden` that would narrow the type (a column null everywhere is listed once,
as one no use case writes).

**Types.** The scalars a project may replace (`Money`, `Decimal`, `Date`, `DateTime`), an id
type per entity with a primary key (a struct of the columns when there are several), each
variation and inline `Enum` as a value
set, and each entity and DTO as a record. A key column takes its parent's id type; a `@null`
column is `T | null`, `Option<T>`, or `*T`. Ids and scalars are opaque and made only by parsing:
`OrderId.parse(1)` / `OrderId::from(7)` / `ParseOrderId`, `"12.50".parse::<Money>()`,
`ParseMoney("12.50")`; text of another shape is `InvalidValue`.
TypeScript exports each scalar as a type and a companion object of the same name, so a
module that imports `Date` by name hides the global `Date` (as any model name that is also a
global's would): import it renamed (`import { Date as IsoDate } from "./domain.ts"`) or
import the module as a namespace (`import * as d`).

**State types.** An entity whose tag column is an inline `Enum` that `transitions` drive is a
state type: one variant per value of the tag (among the columns `transitions` names: `status`,
else a `*_status` column, else the first by name). It is a TypeScript union of `Readonly`
types told apart by `kind` (`"Pending"`, one value of `<Entity>Kind` per state), a Rust enum of
structs with `kind()`, or a Go interface per state implemented by one unexported struct, with
`Kind()` returning `<Entity>Kind` (`OrderKindPaid`). No variant holds the tag column; a column
named `kind` is `kind_` (TypeScript, Rust) or `Kind_()` (Go). A variant narrows a nullable
column only where a rule says so: `invariant(E).when(status == v).then(x == present)` makes `x`
present in `v`, `forbidden(E, status == v, x == present)` null there, `required(E, x ==
present)` present everywhere; a rule with another atom or a `.when(Cond)` narrows nothing.
Fields are private in Rust and unexported in Go, read by methods (`paid_at()`, `PaidAt()`).
Only a transition function and `from_row` make a state. In Go a state variable that holds
nothing is `nil`; a function refuses a `nil` state with `InvalidArgument`, and each state type
has a visitor (`OrderVisitor[R]`, `MatchOrder(state, v) (R, error)`), so a visitor that lacks a
new state's method no longer compiles. An entity whose `Enum` only `sets` writes is a plain
record.

**Row types.** Each state type has `<Entity>Row`, every column as the data layer declares it
(Go: with `json` tags). `Order.fromRow` / `Order::from_row` / `OrderFromRow` returns the state
or `InvalidRow` naming the column; `Order.toRow` / `into_row` / `OrderToRow` the row. A state
column marked `@null` keeps its declared values as states: its row column is nullable, and a
row whose state column is null is an `InvalidRow`. TypeScript's `parseOrderRow(value:
unknown)` reads a row from outside, each column through its type's parser.

**Marked columns.** A `@personal` or `@secret` column is `Sensitive<T>` (Go `Sensitive[T]`) in
the state types, the records, and the inputs of the use cases, and bare in `<Entity>Row` and in
a DTO. `Sensitive` prints as `[REDACTED]` and `expose()` reads the value. A record with such a
column gets a `<Entity>Row` of its own. See [Personal data and
secrets](./codegen.md#personal-data-and-secrets).

The two serialize differently: a state names its variant in `kind` (`"Paid"`, the state's
name) and has no tag column, a row holds the tag column with the model's value (`status:
"paid"`). A result holds states, a store holds rows. An API that answers a write with the
result and a read with the stored row sends two shapes for one entity unless it converts one:
pass each state of the result through `Order.toRow` (it takes any state of the entity) to
answer both with rows, or each row through `Order.fromRow` to answer both with states.

**Transition functions.** Each use case gets one function per combination of its rows'
source states (`cancelFromPending`, `cancelFromPaid`), so a call from another state does not
compile. A row whose state changes nothing but the parameter's type, such as the parent of a
created row, is one parameter of the entity's type. It takes the rows it reads, then an input per value the model leaves open (a column
`sets` makes `present`, a chosen variation value, a created row's column no var holds, a date
`sets` gives as a mark of the clock), then the current time when a condition compares a column
with `now` ([The current time](./codegen.md#the-current-time)). A
`@derived` column of a written row is computed from the new values, as a database computes it
([Derived columns](./codegen.md#derived-columns)); one it cannot compute, such as one that reads
`now`, is an input, and the doc says why. It returns `<Name>Result` with the rows written or created, the id of each
deleted row, the raised events, and per written row the source it must still have at commit
(`order_expected`: `Absent`, `In { column, value }`, or `Present`); the obligations ask for one
transaction per call and a guarded write (`UPDATE .. WHERE id = ? AND status = ?`), a write that
matches no row rolling back as `NotEnabled`, and a store error as `StoreFailed`. The last step of a split use case also returns
the run marks it ends (`ended_<row>_mark`). Every result and outcome lists what its commit
writes (`into_writes`, `Writes()`, `<Type>.writes`), and `commit_writes` / `CommitWrites` /
`commitWrites` writes that list through a `CommitStore` the service implements once
([design](design/algebraic-codegen.md#committing-a-result)).

- **Errors.** A condition applied to the use case is checked first; when it fails the
  function returns `Rejected` (TypeScript `{ kind: "Rejected", condition, label, site }`). A row
  that breaks what the model keeps, or a parent that is not the child's, is
  `InvalidArgument`. Every `<UseCase>Error` also has `NotFound` (`usecase`, `entity`, `id`: a
  row the call names does not exist) and `StoreFailed` (`usecase` and the store's error as
  `cause`), which only the service's load and commit return: the functions take rows already
  loaded. An HTTP service maps `NotFound` to 404, `NotEnabled` to 409, `Rejected` to 422,
  `InvalidArgument` to 400, and `StoreFailed` to 500, as the
  [`dto` file](./codegen.md#the-dtos-of-an-api) does for it. Rust returns
  `Result<_, <UseCase>Error>` (`NotEnabled`, `NotFound`, `Rejected`, `InvalidArgument`,
  `StoreFailed`, each `std::error::Error`; `StoreFailed::new(usecase, cause)` takes any error
  that converts into `Box<dyn Error + Send + Sync>`, and `source()` returns it, unless the model has a
  [marked column](./codegen.md#personal-data-and-secrets)); TypeScript
  `Result<<Name>Result, <UseCase>Error>` (`StoreFailed.cause` is `unknown`); Go
  `(<Result>, error)` with a `*<UseCase>Error` whose `Kind` is `<UseCase>ErrorNotEnabled`,
  `...NotFound`, `...Rejected`, `...InvalidArgument`, or `...StoreFailed`, reachable by
  `errors.As` and `errors.Is` (`ErrNotEnabled`, `ErrNotFound`, `ErrRejected`,
  `ErrInvalidArgument`, `ErrStoreFailed`); `*StoreFailed` unwraps to its `Cause`, so
  `errors.Is` reaches the store's error. Nothing panics or throws but TypeScript's
  `assertNever`.
- **Split use cases** get one function per step (`openSettlement1`, `openSettlement2`), linked
  by **run marks**: a step that leaves a row for the next returns a mark
  (`OpenSettlementClaimMark1 { id }`) the next takes. The obligations say how to store marks:
  one per row, stored in the step's transaction, step 1 only on a row with none, and a run
  never abandoned.
- **Events** carry the id of each row the raise marks (`EvOrderExecuted {
  certificate_order_id }`). A triggered use case takes the event after any marks and checks
  its row is the event's.
- **Choices.** Arms from one state to several are one function per target
  (`decideFilingToDecidedFile`), guarded by the arm's `.when`; the dispatcher takes the chosen
  state. A second lifecycle column is a branch on its value; a row in no `from` state is
  `Rejected` by `TransitionFrom`. A choice among its arms is one function per target too
  (`determineFaultFromInvestigatingToAtFault`), and the dispatcher takes the target
  (`claimCaseLiabilityTo`). A `.has(..)` / `.none(..)` condition takes a list of related
  rows (`terminalCertAssignmentRows`), every present row of that entity; the function keeps
  those the key links.
- **Links and copies.** `links` / `relinks` / `unlinks` is the condition
  `Links_<Child>_<role>` (`Relinks_..`, `Unlinks_..`) on the child's key, which the function
  then sets to the parent's id or to null; a created row's optional key nobody links is null.
  `sets(UC, E.column == F.source)` copies the source row's value; from a row the use case creates,
  what it writes there, so an input of both columns is one parameter. A condition or `.when` on
  what the step writes reads the value it writes: the parent a created row's key names, a
  literal, or the input a chosen value becomes (`caseScope === "free"`). A nullable Enum or
  Bool column compared with a value takes a present value (`== Some(..)`, `!= nil && *x ==
  ..`), so null satisfies no `==` and every `!=`.
- **No function:** a use case outside the vocabulary above (one that guards on
  or drives a comparison proposition, or raises or handles a counted event, among others)
  gets no function; the header lists it with the reason, its contract gives it an entry
  point, and the code that finishes the output writes it. The full list of reasons is in
  [Transition functions, dispatchers and contracts](./codegen.md#transition-functions-dispatchers-and-contracts).

**Rule checks.** Each record and state type gets `orderPaidRuleViolations(row)` /
`rule_violations(&self)` / `RuleViolations()`: the names `check` reports (`Forbidden_Order_0`,
`Check_Order_qty_0`) of the entity-local rules the row breaks. A rule the state type
guarantees is left out; a rule over several rows is an obligation instead.

**Dispatchers.** Each use case whose functions take a state type gets `runCancel` /
`run_cancel` / `RunCancel`: it calls the function of the rows' states and returns its result
as a `CancelOutcome` case, or `NotEnabled`, whose `conditions` name the conditions those states break.

**Contracts and callers.** Each use case with a function or entry point gets a contract:
`<UseCase>UseCase` with `prepare_*` / `commit_*` (and `run_<action>` for an action with no
function). It is a Rust trait, a TypeScript type of `readonly` members returning `Promise`, a Go
interface (`Prepare*`, `Commit*`, `Run<Action>`). A use case actors perform takes a caller
first, `by: <UseCase>Caller`, over the capabilities of those actors: a Rust enum of
`EndUserCapability`-style types made only by `issue()`; a TypeScript union of capability types
with an unexported `unique symbol` (an object literal is refused, TS2741; `as unknown as`
still forges one); a Go interface with an unexported method only those capabilities implement,
made valid only by `Issue<Actor>Capability()`. Go cannot forbid the zero value or a nil
caller; `Valid()` and `CallerValid(by)` report them. Whether the code that calls `issue`
authenticated the actor is not checked. The contracts name rows by their key, so they need
every entity to have a primary key; [codegen.md](codegen.md#known-limitations) names the keys
they do not cover. When the conformance port
cannot be built for the model (chiefly for that key), the header says `No contracts: <why>`,
the output has no contracts, entry points, callers, or conformance port (the functions, rule
checks and dispatchers stay), `check --code` has no contract to check the service against,
and `--conformance` fails with `codegen: no conformance harness for this model: <why>`.

**Conformance harness** (`--conformance <FILE>`). The service implements `ConformancePort`:
`seed` empties its store and stores an initial state; `snapshot` returns every row (the
`<Entity>Row` of a state type, else the record), every pending run mark (`<UseCase><Entity>Run
{ id, step }`), and every event a triggered use case reads; `prepare_pay` / `PreparePay` loads
the rows and returns the dispatcher's result, writing nothing, and `commit_pay` / `CommitPay`
stores it in one transaction; either returns the use case's error when it does not run. The
test calls `conform(|| MyService::new(), &traces)` (Rust), `Conform(func() ConformancePort {
return newService() }, traces)` (Go), or `await conform(() => newService(), traces)`
(TypeScript, whose port members return `Promise`s; it returns `Result<ConformanceReport,
string>`, and `traces` is the file's text or a function returning its lines as an
`AsyncIterable<string>`, which the probe uses so a file past Node's longest string, about
512 MB, still runs). Per trace, the harness starts a fresh port, seeds it, makes each call, and compares
the store, cut down to what the model tracks (an enum's value, null or not, an integer, a key's
parent), with the state BFS reached. A refused call must fail and change nothing, and so must
a commit after another call changed a row it writes. It returns the first difference, with
the traces line and the rows only one side holds. It checks what is stored, not how. In Go,
`Seed` returns an `error` and `Snapshot` a `(StoreSnapshot, error)`: a store that fails ends
the run with `the service's Seed failed: <error>` (or `Snapshot`) on the traces line, instead
of a panic. Its methods take a `context.Context` first, and `Conform` gives each
`context.Background()`.

A seeded state is the model's state as `check` reached it, row by row, and it can hold a child
whose parent row does not exist: an entity no use case creates starts present while its parent
starts absent (`check` warns `PreExistingChildOfCreatedParent_<Child>_<Parent>`, and clinic-ops
seeds an `AccountBalance` naming `PatientAccount` 1 before any `PatientAccount` exists). The
harness seeds such a row as it is, and `Snapshot` must return it. A store that enforces the
`Ref_<Child>_<key>` obligation as a foreign key at once refuses that seed; turn the check off
while `Seed` runs (SQLite: `PRAGMA foreign_keys = OFF` around the inserts; a deferred check
still fails at the commit), or give the model a use case that creates the child after its parent so the warning goes away.
The harness does not invent the missing parent, because the model's state has no such row.

**Traces.** A text file of calls at `check`'s bounds, or at fewer numbers where those are too many, running every pattern of a use case with
a function, trying every pattern the model refuses, with the kind it must fail with (`X <kind>
<call>`, `-` for any kind; see [What a run covers](#what-a-run-covers)), and once a call on a row that
does not exist (`X NotFound <call>`). A use case whose BFS stops at `--conformance-states` has
only the patterns it found and tries no refusal on an existing row. The header says how
many patterns are covered and what the harness does not compare (a counted trigger, a comparison
proposition, the clock where no function takes the current time). The file opens `# rdra-ish conformance traces 5`, then a fingerprint
line.

**Fingerprint.** The output's second line is `// rdra-ish codegen fingerprint: model=<hash>
code=<hash>` (`#` in a traces file). The model hash covers the loaded files' source text; the
code hash, the output without this line.

**`--check <FILE>`** generates with the same inputs and options and compares, ignoring the
fingerprint line. Run it from the same directory with the same input paths: the header names
them. It writes nothing to stdout. A match prints `ok: <FILE> is what the model generates` on
stderr and exits 0; a model edit that changes no code (a comment) passes. A difference exits 1
and prints the causes, the count of differing lines, and the first difference:

| Cause | Meaning |
|---|---|
| `file edited` | The file no longer matches its own code hash. |
| `model changed` | The model's source text differs from the text the fingerprint records. |
| `generator changed` | Neither changed, so `codegen`'s output did: other settings (`--lang`, `--package`, `--allow-failing`, `--conformance-states`, or other input paths; under `check --code`, the table's settings in `rdra.toml`), or another version. |
| no fingerprint line | The file was not generated by `codegen`, or the line was removed. |

Restore or regenerate the file; code that finishes the output belongs in other files. With
`--conformance`, the traces are compared by their hash, reading the file once without holding
it.

### The JSON contract

`codegen --format json` prints what the code is generated from as one JSON object, for a tool
that generates another language or checks code against the model. Experimental. `--lang` does
not change it.

With any scope flag, the output contains the union of the selected use cases. An event root
selects its raisers and the use cases it triggers, including the members of any BUC it triggers.
The search continues from events those triggered use cases raise. An explicit `--usecase` or
`--entity` alone does not follow event triggers. An unknown ID is an error.

The slice keeps the selected functions, generated events they raise or read, and generated
events named by `--event`. It keeps the entities their contracts need, DTOs of APIs they
invoke, and the types those declarations reference. A named event without a generated event
type still appears in `scope.events`. The slice keeps obligations about its entities or run
marks and, when it has functions, the applicable global obligations.

`codegen` checks and builds the whole model before slicing. The `types`, `states`, `events`,
`usecases`, `functions`, and `obligations` arrays keep entries from the full contract in order,
without changing them. `check` and `model_hash` still describe the whole model.

| Key | What it holds |
|---|---|
| `format` | `"rdra-ish codegen json 1"`; a reader refuses another. |
| `generator`, `model`, `check` | The rdra-ish version, the input paths as a single string, and whether `check` passed (`passed`, and `bounds` or `errors`). |
| `model_hash` | The whole-model fingerprint, identical to `model=<hash>` in generated code (16 hexadecimal digits). |
| `scope` | `null` for the whole-model contract. Otherwise the requested IDs as four arrays: `bucs`, `usecases`, `entities`, and `events`. |
| `types` | Value sets (`kind: "enum"`, with `variation` and `site` for a variation), id types (`"id"`, with `entity`, and `repr`, or `fields` for a primary key over several columns), records (`"entity"` or `"dto"`, with `id`, `site`, `fields`). A field has `name` (the column as the model and the row spell it), `domain_name` (the field's name in the generated state and record types, from which each language derives its own spelling; today the same as `name`), `ident` (PascalCase), `type` (`{"kind": "scalar" \| "enum" \| "id" \| "rows", "name"}`, or for a list of a DTO `{"kind": "list", "of", "min", "max"}`), and `nullable`. A field of an entity record also has `primary_key` and `unique` (`@unique` on the column; a key spanning several columns is a `unique` obligation). A column marked `@personal` or `@secret` has `sensitivity` (`"personal"` or `"secret"`), a record with one has `row`, the name of its row type, and a function's input that the code takes as `Sensitive` has `sensitive: true`. |
| `states` | Each state type: `name`, `entity`, `site`, `row`, `tag`, and `variants` with their `fields` and `always_null` columns. |
| `events` | Each generated event type: `id` (the DSL event ID), `name`, `doc`, and `fields`, the id of each row the raise marks (`name`, `entity`, `type`). |
| `usecases` | The selected use cases in model order: `id`, `label`, `site`, `kind` (`functions`, `unprinted`, or `read-only`), `actors` (the ids of the actors that perform it, whose capabilities its `Caller` takes; empty for one an event or a timer starts), and `actions`, each with its `functions`, `dispatcher`, and why it is `unprinted`. |
| `functions` | Each function: `name`, `usecase`, `action`, `step`, `rows`, `marks`, `event`, `inputs`, `conditions`, `result`, `writes`, `raises`. |
| `obligations` | Each obligation: `name`, `checked`, `text`, `site`, and what it is about: `kind` (`reference`, `unique`, `no-overlap`, `min-children`, `max-children`, `on-delete`, `on-update`, `check`, `derived`, `invariant`, `rule-checks`, `transaction`, `run-marks`, `complete-rows`, `fairness`, `timer`, or `not-met`), `entity` (or `null`), `columns` (the key, the unique set, or the column a check or a derivation is on; `[]` when none), `parent` (the entity a key names, or `null`), and `usecases` (the use cases a `fairness` or `timer` one asks the service to keep running; `[]` for the rest). |

Keys are only added under one `format`: a reader of format 1 ignores a key it does not know.
Both the full contract and a slice declare generated `mark`, `result`, `error`, and
`expected-source` types for their functions and use cases. Each `event` entry in `types`
names its payload declaration in `events`. Field `type` strings in `mark` and `result`
declarations refer to names in `types` or `states`.

Sites are `path:line:col` relative to the working directory, or to `rdra.toml`'s directory under
`--code`.

---

## Environment variables

| Variable | Read by | Effect |
|---|---|---|
| `RDRA_JOBS` | `check`, `states`, `verify`, the generators | A whole number above 0: the cones explored at once, the threads that compute one cone's moves, and the z3 processes of the proof. Default: cones and z3 processes are the cores, at most 8; one cone's threads are a third of the cores, at least 4 and at most 12, never more than the cores. `1` runs everything one after another on one thread. Lower uses less memory; the output does not change. TLC runs are not counted. |
| `RDRA_TLC_JAR` | `verify --with-tlc` | Path to `tla2tools.jar`, used as `--tlc-jar` when the flag is absent. |
| `RDRA_TLC_JOBS` | `verify --with-tlc` | A whole number above 0, used as `--tlc-jobs` when the flag is absent. |
| `RDRA_TLC_WORKERS` | `verify --with-tlc` | A whole number above 0, used as `--tlc-workers` when the flag is absent. |
| `RDRA_TLC_HEAP` | `verify --with-tlc` | The heap of every TLC JVM, such as `4g`, with no rerun. Runs queue so their heaps fit; see [Memory limit](#memory-limit). `states` instead raises a cone run's heap to 640 bytes per state BFS counted in its module, in whole GiB, within TLC's share (experimental; the heap then depends on whether BFS counted the cone before its run started). |
| `JAVA_TOOL_OPTIONS` | `verify --with-tlc` | Appended after the options `verify` sets (`-Xmx`, `-Djava.io.tmpdir`, and `-XX:TieredStopAtLevel=1` on a state-model run of at most 10,000 BFS states, added only after TLC started once with it), so a value here wins. |
| `RDRA_TLC_BATCH` | `verify --with-tlc` | `0` runs each TLC job as its own process instead of in the `tlc-batch` JVM the flake provides. |
| `RDRA_Z3` | `verify` | The z3 binary, used as `--z3` when the flag is absent. |
| `XDG_CACHE_HOME` | `verify`, `check`, `codegen`, `diagram --kind state`, `export --kind tla` | Where `rdra-ish` keeps files between runs: `$XDG_CACHE_HOME/rdra-ish`, else `~/Library/Caches/rdra-ish` on macOS and `~/.cache/rdra-ish` elsewhere. `proofs` holds the set a proof kept, for the next run to re-check first ([Proofs](#proofs)), and `explorations`, `reached` and `traces` what an exploration found ([Lifecycle errors](#lifecycle-errors)). |
| `RDRA_ISH_NO_EXPLORATION_CACHE` | `check`, `codegen`, `diagram --kind state`, `export --kind tla` | Set: read and write no kept exploration; every run explores the lifecycle. The output does not change. See [Lifecycle errors](#lifecycle-errors). |
| `RDRA_ISH_NO_VERIFY_CACHE` | `verify` | Set: read and keep no result, as `--no-cache`. See [Repeated runs](#repeated-runs). |
| `RDRA_ISH_NO_PROOF_CACHE` | `verify` (the proof) | Set: read and write no certificate; every proof runs from the start. The output does not change. |
| `RDRA_BIN` | `scripts/data-diff.sh` | The binary to run (default `target/release/rdra-ish`). |

For developers. These change only diagnostics or turn an optimisation off; the verdicts stay:

| Variable | Effect |
|---|---|
| `RDRA_ISH_CLOSURE_STATS` | Per safety cone's complete run, a `closure:` stderr line of its states, the moves it read, what the closure check found, and how long the check took; see [What verify checks](./formal-verification.md#what-verify-checks). |
| `RDRA_ISH_CLASSES_STATS` | A `classes:` stderr line per safety cone the [value-classes](#value-classes) retry looked at: `none` (no column to lump), `past_stop` (the engine counted the rewritten cone past where the cone's run stopped), `undecided`, or `decided by=set\|bfs states=<n> lumped=<column>:<values>-><classes>,...`, with its time. |
| `RDRA_ISH_WF_REDUCED_STATS` | A stderr line per `WF_vars(Next)` run on a reduced cone. |
| `RDRA_ISH_HAVOC_STATS` | Under `verify --havoc-split`, a `havoc-stats:` stderr line per safety cone: per group of checks its cut (party or writer), the size of the kept side `K` and of `W`, or the check that needs every var of the cone, which leaves it whole; and one per candidate counterexample of a havoc system: the check, the vars, and the use cases its trace runs. |
| `RDRA_ISH_SPLIT_STATS` | A `split-stats:` stderr line per cone the reduction tries whose sub-lifecycle reads back a var of the target side that is not monotone: the size of T in the reduction's split, the size it would have if those reads were checked against a havoc of T, and the vars read back (#682). |
| `RDRA_ISH_REDUCTION_SHAPE_STATS` | Test only: a `reduction-shape:` stderr line per reduction built, with its nesting depth, the params on a stub bound to any slot (`scripts/reduction-diff.py` reads it), and the folds whose bits the check of Lemma 6's step (a) enumerated, found too large, or left as node folds (`exact_enumerated`, `exact_too_large`, `exact_linked`). |
| `RDRA_ISH_TEST_QUOTIENT_HITS` | Test only: a `quotient-hits:` stderr line of how many cones took a shared quotient. |
| `RDRA_ISH_NO_QUOTIENT_CACHE` | Do not share quotients between cones. |
| `RDRA_ISH_NO_REDUCE` | Do not reduce cones to their quotient. |
| `RDRA_ISH_NO_WF_REDUCED` | Do not run `WF_vars(Next)` on a reduced cone first. |
| `RDRA_ISH_SYMBOLIC` | `0` turns off [the symbolic engine](./design/symbolic-engine.md), which is on by default, and leaves every cone to explicit BFS, for comparing the two and for debugging. The engine computes each cone's reachable set, plain or reduced, by MDD saturation and decides from it, without BFS, a cone with no finding whose checks it reads. A cone it gives up on, past its call budget or its cost guard, or with a finding, runs BFS. A cone the cost guard stops runs BFS up to 8,000,000 states (`RDRA_ISH_SYMBOLIC_COST_CAP`), or less where its store would not fit within 10 GiB; a run those caps stop goes back to the engine, which decides it without the guard. The output is the same either way, except past 4294967295 states (`u32::MAX`), the most one BFS run numbers: the engine decides such a cone, up to `--max-states`, where explicit BFS stops at that count, if the machine holds that many. Where BFS cannot finish a cone (past 100,000,000 states, which BFS takes about ten minutes or more on, or a store past 10 GiB, read off the engine's set), the engine also decides a safety cone `verify` runs in the entity pass for both, and one the safety pass runs alone, unless it has a havoc split (`--havoc-split`), and prints a vacuous rule, a state no state holds and an arm never taken itself; where BFS can finish them those run BFS. The route depends on the model and the flags, never on `--memory`, the machine or the time. Its call budget grows with the count, from 50,000 calls to one per 5,000 states, up to 10,000,000. A reduction's sub-lifecycle the engine counts past that limit without classifying it leaves its cone unreduced, without an explicit run of it. A reduction's sub-lifecycle S whose explicit run passes 50,000 states (`RDRA_ISH_SYMBOLIC_PARTITION_ABOVE`) is handed to the engine, which reads the reduction's classes off S's set instead, under a cost guard on the nodes it makes; an S the guard stops runs explicitly under the caps of a cone the guard stopped, up to 8,000,000 states, and past them the engine reads its classes without the guard. Classes read off the engine's set have the same counts but other class numbers and representatives, so TLA+ tables and lifted traces may differ from a run with the engine off. Several samples have an S past 50,000 states at their `// expect` flags ([Which route an S takes](./design/symbolic-engine.md#which-route-an-s-takes)). With the engine off, the [value-classes](#value-classes) retry of a run under `-o` or `--with-tlc` still counts the cone and its value classes with it, so its line is the same; it decides the rewritten cone by explicit BFS. |
| `RDRA_ISH_SYMBOLIC_ORDER` | `actions` lays every system out in the order FORCE computes from its actions' read and write sets alone, for comparing orders and for debugging. By default the engine starts in that order or in the one FORCE computes from the cells each binding of an action reads and writes, whichever makes the actions' read and write sets span fewer levels, and past its cost guard it gives the other orders two turns each, within one work budget, and then the most promising one the rest, until one closes the set ([Variable order](./design/symbolic-engine.md#variable-order)). The order changes no count: a cone the engine decides in one order has the same count and verdict in another, and the order decides only how long it takes, how much memory it holds, and so whether it ends within the work budget. |
| `RDRA_ISH_SYMBOLIC_PARTITION_ABOVE` | The fewest states of S past which the engine reads the reduction's classes off S's set (default 50,000), where its cost guard lets it; an S the guard stops runs explicitly up to 8,000,000 states (`RDRA_ISH_SYMBOLIC_COST_CAP`), or this count if it is larger, and past them takes the engine's route without the guard. `0` sends every S that way, to check that the counts do not change. |
| `RDRA_ISH_SYMBOLIC_BFS_CAP` | The most states BFS gets a cone or an S at, where the engine could take it (default 100,000,000, at most 4294967295): one a later pass reads, one with a finding no trace shows, and, within the cost cap, one the cost guard stopped. Past it, or past 10 GiB of store (`RDRA_ISH_SYMBOLIC_BFS_BYTES`), the engine takes the run. For tests that send a small run past it. |
| `RDRA_ISH_SYMBOLIC_COST_CAP` | The states BFS runs a cone or an S the engine's cost guard stopped up to before the engine runs it again without the guard, and a cone the engine left at its [work budget](#work-budget) that BFS cannot finish (default 8,000,000), for tests that send a small run past it. |
| `RDRA_ISH_SYMBOLIC_TRY_AFTER` | The states BFS runs an unreduced cone the engine's cost guard stopped up to before the engine tries it without the guard, for at most 8,000,000 units of work (default 300,000), for tests that send a small run past it. |
| `RDRA_ISH_SYMBOLIC_BFS_BYTES` | The bytes of store BFS may take for a cone or an S the engine could take, in place of 10 GiB, for tests that send a small run past it. |
| `RDRA_ISH_SYMBOLIC_WORK` | The engine's work budget where neither `--work` nor `work` under `[verify]` sets it ([Work budget](#work-budget)), on a cone or an S, in units of 2 × projections + relation cells / 40 + 2 × nodes made (default 500,000,000 on a cone, 100,000,000 on an S), for tests. Past it the engine gives up (`fallback=gave_up_budget`, or `gave_up_nodes` when the nodes took it past) and the cone runs BFS. |
| `RDRA_ISH_SYMBOLIC_SPLIT` | `0` learns each T action of a reduced cone whose steps can move the class (a non-steady one) whole: on its reads plus the class key, through the move generator with `recanon`. By default the engine learns such an action on its own reads, with no `recanon`, and reads the class part of its moves off the reduction's rise table, joining the two relations ([The recanon split](./design/symbolic-engine.md#the-recanon-split)). The set, its count and every verdict are the same either way; whole, the engine asks the move generator far more projections, so its call budget stops it on cones it decides by default, such as food-permit-ops' reduced cone of 166,571,283 states at `--entity PermitApplication --instance-count 3`. For comparing and debugging. |
| `RDRA_ISH_SYMBOLIC_STATS` | Unless `RDRA_ISH_SYMBOLIC=0`, a `symbolic:` stderr line per cone run: whether the engine decided the cone (its count and its work, `work=`) or why it ran BFS (`fallback=`, `gave_up_cost` for the cost guard), with the engine's time. After `gave_up_cost` a `capped states=… room_mib=… ran=… past=…` line gives the caps BFS ran the cone or the S under (the most states and the room in MiB), the states it reached, and whether the caps stopped it (`past`); then the engine's second line carries `guard=off`. A cone the engine ran beside BFS prints whether it finished (its count, projections asked, those of them that moved the class, rounds, nodes, relation cells built, work) or gave up and why, or skipped a stopped cone, whether the cone is reduced, with its time and the explicit run's. An S whose classes the engine read, or whose read stopped at a limit, prints a `symbolic-partition:` line. |

A `shadow` build also reads `RDRA_ISH_SHADOW_STATS`, `RDRA_ISH_DROP_RULE`, and `RDRA_ISH_FORCE_PROBES`, and prints a
`shadow: compared/skipped/stopped` line at exit whenever a reference twin let a call through
unchecked, with or without `RDRA_ISH_SHADOW_STATS`; a `perf` build `RDRA_PERF` (`1` the pass and run lines, `2` the
costly columns too), `RDRA_PERF_EVAL_TWICE`, and the measurement switches the `perf` module
lists (`crates/rdra-ish-core/src/perf.rs`). The test suites read `RDRA_REQUIRE_*` and other
variables of their own.

---

## `lsp`

Run the language server over stdin and stdout.

```
rdra-ish lsp
```

`rdra-ish lsp` is the server the `rdra-ish-lsp` binary runs, built into the CLI, so a PyPI
install (`uv tool install rdra-ish`) has it too. It takes no arguments and reads no file
until a client opens a workspace. Stdout carries only protocol messages; nothing else is
written to it. It exits after the client's `exit` notification. The
[Claude Code plugin](../README.md#claude-code-plugin) starts it for `.rdra` files.
[Editor support](#editor-support) says what the server does.

---

## Editor support

`rdra-ish-lsp` is the language server. It offers diagnostics, go to definition, references,
rename, completion, hover, signature help, document and workspace symbols, formatting (as
`fmt`), semantic tokens, code actions, code lenses, inlay hints, linked editing, and folding.

- It loads a workspace as the CLI does: every `.rdra` file under the workspace roots plus the
  open buffers, with include paths derived from those files. An import resolves by the
  `module` a loaded file declares before its path, so an import no loaded file declares is
  "unknown module" in the editor, as in `check`.
- It publishes results under the URIs the editor opened the files by.
- A malformed `rdra.toml` clears the diagnostics, shows the error in a message, and adds a
  diagnostic on an open `.rdra` file; the server keeps running.
- It runs no `codegen` and no build. When a file under `[code]` is missing, has no
  fingerprint, or was generated from other source text, it shows an information diagnostic on
  the table's line of `rdra.toml` (a comment-only edit shows it too; `check --code` decides).
- A key's role is a symbol: see [Which key a join follows](./language-reference.md#which-key-a-join-follows).
- After each analysis of a model that loads, it runs the lifecycle exploration of `check` in
  the background, at one instance per entity and `instances` under `[check]`, one cone at a time on one thread, within a
  time budget and a memory limit. Each finding is a diagnostic at the declaration it is
  about: a violated rule or a `Vacuous_` warning at the rule, a use case that never runs at
  the use case, and a deadlock or an unreachable state at the entity. Its source is
  `rdra-ish check (1 instance)`, with the table's counts when there is one (`1 instance,
  Approval=2`), and its code is the name `check` prints. A cone that stopped
  at the budget or the limit, and each finding it left undecided, is information. Each
  invariant, `forbidden`, and `after(..).assert` gets a code lens: `check: ok (1 instance)`,
  `check: violated (1 instance)`, or `check: not decided (1 instance)`. `verify` explores two
  instances, so it may decide otherwise. A new edit drops a check that has not finished
  publishing, and the next analysis withdraws the last check's findings until its own check
  publishes.
- `lifecycleCheck` in the initialization options, or under the `rdra-ish` section of the
  settings, sets the check: `enabled` (default `true`), `timeBudgetMs` (`2000`), `memory`
  (`"512MiB"`), and `quietMs` (`200`, how long after an analysis it starts). The VS Code
  extension passes its `rdra-ish.lifecycleCheck.*` settings. The design and its open
  questions are in [lsp-lifecycle-check.md](./design/lsp-lifecycle-check.md).

---

## See also

- [language-reference.md](./language-reference.md): what the DSL means.
- [incremental-modeling.md](./incremental-modeling.md): the staged modeling flow `next` follows.
- [state-derivation.md](./state-derivation.md): how `check` and `states` explore, and every finding name.
- [formal-verification.md](./formal-verification.md): `verify` and `export --kind tla`.
- [codegen.md](./codegen.md): what `codegen` writes, and what `check --code` shows of the service code.
- [compatibility.md](./compatibility.md): which commands, flags, exit codes, and formats are stable.
