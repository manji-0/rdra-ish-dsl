# Changelog

## Unreleased

### Added

- Every proof holds the set it keeps, each proved rule and each kept lemma, to the states it
  explored, on users' runs too: natively on the states the lemma miner's runs stored (no cone
  runs again), and as z3 reads it, by the ground evaluator, on every state the one-instance
  check of the encoding reaches. A state that breaks one is a fault: the proof proves nothing
  and `verify` ends `tool_error`. A cone stopped at the memory limit is decided by proof only
  when every formula of that set was read on some state; otherwise its line says
  `not decided by proof: ...` and the proof prints a `note:`. On the samples the checks cost
  65 to 280 ms and 80 to 190 ms at their caps (2^22 and 2^18 evaluations) beside 0.8 to 1.9 s
  of mining, and hold 3 to 11 MB of the miner's states through the rounds
  (`RDRA_ISH_KEPT_STATS=1` prints what they read; docs/theory B16, residual risk 2;
  docs/design/positive-verdicts.md, stages 4 and 5).

- `verify` checks a safety `ok` at run time where the run allows it: every complete run of a
  safety cone, plain or reduced and not up to `--symmetry`, of at most 2^20 states and 2^24
  moves, is held to a closure check on its stored states alone. Every initial state and every
  successor of every stored state, computed again, must be stored, no state twice, and no
  stored state or move from one may break a rule or `after` assertion the run passed. A fault
  prints `error[ClosureFault]` and makes the cone a tool error; a run past the cap says
  `closure not checked` on its cone line. On patent-ops (`--no-prove`) it checks 7 of 8 safety
  cones and adds about 0.15 to 0.4 s of wall time to a 2 s run (docs/theory N1, N5, T8,
  residual risk 2; docs/design/positive-verdicts.md, stage 1).

- The reference interpreter, which reads a subset of the language from the model without the
  builder, is part of the binary (`crates/rdra-ish-core/src/semref/`). Every build of a model
  in its subset, at the whole scope and without `now`, probes the built system against it:
  the initial states, and the steps from them and from up to 64 of their successors, must be
  the reference's, or the build stops as a tool error. Every trace and lasso a run prints of
  an unreduced system in the subset is held to it too: its first state, each step, a lasso's
  back edge, and an invariant's last state; one that fails is a `TraceFault` or `LiftFault`,
  a tool error. `verify --certify` compares the whole system and each exact cone of at most
  20,000 states with the reference's graph (initial states, states, labelled edges, rule
  names, violated rules), prints a `certify:` line, and ends `tool_error` on a difference,
  printed as `error[ReferenceFault]`, before any check runs. Outside the subset the probe is
  one refused read of the model a build (default `verify` on patent-ops and clinic-ops: within
  code layout, +0.5–0.7% instructions, max RSS within the spread); on the subset samples the
  probe and the trace checks add under 3 M instructions a run, and `--certify` costs ×1.1 to
  ×5.7 of the run on the samples it compares (docs/theory I1, N11;
  docs/design/certificate-plan.md C20, C28).

- The reference interpreter's subset takes in keys and quantifiers: `relate` keys of shape
  N:1, 1:N and 1:1 with child-side ranges, `.optional()` and `.on_delete` (owners and their
  start, the parent a created child takes, the delete guard, `MinCard_*`, `MaxCard_*`,
  `Unique_*` and `DanglingKey_*`), a child and its parent written in one step, guards on a
  parent, a child or an unjoined row, `.has`, `.none`, `.at_most`, `.at_least` and
  `.exactly` on a guard, and quantifier rules. The probe, the trace checks and
  `verify --certify` now run on 74 of the 122 corpus and formal-verification models (38
  before); every larger sample stays outside the subset. A model with more than 1,024 initial
  states is not probed, since owners that start at any parent slot multiply them. Default `verify` on the samples
  that enter costs 0.5–6.3 M instructions more a run, and stdout is unchanged
  (docs/design/certificate-plan.md C28).

- `.present()` on an `eventually` or `leads_to` property asks its goal for a present row:
  `leads_to(p, q).present()` is `(present /\ link /\ p) ~> (present /\ q)`, and
  `eventually(x).present()` is `[](present /\ link => <>(present /\ x))`, with `present` the
  trigger's. Without it a goal reads a deleted row's base values, so deleting a row meets a
  goal its `@default`s satisfy; that stays the default (docs/theory P6, P64). The native
  checker, the TLA+ export, and TLC read the same goal, and the property's cone, reduction,
  and symmetry are unchanged, as the trigger reads the presence already. `.present()` on
  `always`, `stable`, `unchanged`, `precedes`, or `can_reach` is `PresentOnNonGoalProperty`;
  with arguments or written twice it is `PresentRequiresNoArguments`
  ([language reference](./docs/language-reference.md#goals-on-present-rows-present)).
  `check` and `verify` print the hint `info[GoalMetByDelete_*]` for a plain goal a deleted
  row's base values satisfy on an entity some use case deletes (none on the samples). New
  engine-corpus cases `presence_goal_present_modifier` and `presence_goal_present_both_ok`.
- The lint warning `negated-order-admits-null` (P62): a `not` over `<`, `<=`, `>`, or `>=`
  with a `@null` column, in a `@check` or a `property`, holds while the column is null, so
  `not (qty < 1)` is not `qty >= 1`. An expression that names the column's null (`qty == null
  or ...`) is not flagged; neither is a logical `@derived` (three-valued), nor `!=` / `not in`
  on a nullable column, which samples use on purpose. `check` prints it with its rule id (it
  does not fail the run), and `lint` and the editor show it; the editor's diagnostic carries
  the rule id of every lint finding as its code. No sample or corpus model draws it. The
  language reference (§ Null) gains a truth table of every comparison operator over null, on
  either side and both, and under `not`, which a test computes through the builder and the
  evaluator and compares with the page.

- The warning `DeleteLeavesChildKeys` (P63): a use case deletes the parent of a key with
  `.on_delete(set_null)` or `.on_delete(set_default)`, which verification does not execute,
  while the SQL export writes `ON DELETE SET NULL` / `SET DEFAULT`; the children keep naming
  the deleted row. Not drawn when the same use case deletes the child or moves its key
  (`unlinks`, `relinks`), or for a `@soft_delete` parent. The language reference states that
  verification executes no referential action and that generated Go, Rust, and TypeScript
  code implements none either (it lists an unchecked `OnDelete_*` obligation). The corpus case
  `safety_delete_set_null` draws it.

- `codegen` (default output changes): the domain code has an unimplemented port, a stand-in
  for the contracts that a service takes while it is unfinished, so it builds before every
  method exists (dogfood G6; docs/design/algebraic-codegen.md, "The unimplemented port"). Go:
  `UnimplementedConformancePort` to embed, whose methods return `ErrUnimplemented`.
  TypeScript: `UnimplementedConformancePort` to extend, whose members reject with
  `Unimplemented`. Rust: a marker trait `Unimplemented<Contract>` per contract (`impl
  UnimplementedPayUseCase for Service {}`), whose blanket impl panics with
  `unimplemented!`. It stands in for `prepare` and `commit`, with `--conformance` in Go and
  TypeScript also for `Seed`/`seed` and `Snapshot`/`snapshot`, and for no entry point (Rust:
  a contract with one gets no marker). The harness counts each call that reached it; one the
  model runs stops its trace, a refused one is no refusal. The probe's test always prints
  what it counted, and `check --code=run` adds `unimplemented: <n> use cases (...)` to the
  coverage statement and warns `CodeUnimplemented`, an error with `--deny-incomplete`; a run
  whose `run` command hides that line gets `unimplemented: not reported` and the same
  finding. A self-check mutant whose changed row the stand-in left unchecked is counted as
  such, not as a survivor. `check --code=build` reports nothing of it. Every Go, Rust and
  TypeScript output with contracts grows by the stand-in (samples: +3 to +10 %, Rust the
  most), the names `UnimplementedConformancePort`, `ErrUnimplemented`, `Unimplemented` and
  `Unimplemented<Contract>` are claimed, the harness reports gain `unimplemented` and
  `stopped` (Rust's `ConformanceReport` is no longer `Copy`), and the default `run` command
  of a domain table shows the test's output (Go `-v`, Rust `--nocapture`), as an adapter
  table's did.

- A Claude Code plugin. The repository is a plugin marketplace
  (`.claude-plugin/marketplace.json`), and its `rdra-ish` plugin in `plugins/rdra-ish/` brings
  the agent skills and the language server for `.rdra` files: `/plugin marketplace add
  manji-0/rdra-ish-dsl`, then `/plugin install rdra-ish@rdra-ish`; `--sparse .claude-plugin
  plugins` on the `marketplace add` clones about 1.3 MB instead of the whole repository. The
  plugin holds a copy of `skills/` that `scripts/sync-plugin-skills.sh` writes (the pre-commit
  hook runs it, and a test fails while they differ), and an install copies only the plugin
  (the skills, `.lsp.json` and the manifest, about 370 KB) into the plugin cache. The server
  runs `rdra-ish lsp` from `PATH`, which the plugin does not install.
  `plugins/rdra-ish/.claude-plugin/plugin.json` carries the workspace version, and
  `scripts/check-release-version.sh` checks it with the others.
- `rdra-ish lsp` runs the language server over stdin and stdout, the same server as
  `rdra-ish-lsp`, so the PyPI install has it. The release binary grows by about a fifth.
- `serde = true` in `[code.rust]` derives `::serde::Serialize` and `::serde::Deserialize` on
  the data types of the generated Rust code: ids as their value, scalars and value sets in the
  model's spelling and back through their parsers, rows, records, DTOs, events and run marks
  as plain structs, and each entity with states as its row, back through `from_row`. The
  state structs, errors, results and conformance types get no derive. Off by default, and the
  output without it does not change; `serde` under `[code.go]` or `[code.ts]`, or `serde = true`
  with `adapter`, makes `--code` exit 1. docs/cli-reference.md, "The code tables", also says how a
  service on an async database crate keeps the synchronous contracts: the I/O goes around
  the pure domain functions, and the conformance test `block_on`s the same async methods.
- The conformance traces try every refusal of the model and check its kind (#439, PR 4). The
  format line is now `# rdra-ish conformance traces 4`, so traces and harnesses of an earlier
  version must be generated again (`check --code=fresh` says they are stale).
  - **Refusals.** In each reached state the traces now try every call the model refuses,
    where before they tried only use cases over one existing row: use cases over several
    rows, creates while a slot is free (never a full one), later steps of a split use case,
    and triggered use cases.
  - **Kinds.** An `X` row names the kind the functions refuse with (`X NotEnabled ...`,
    `Rejected`, `InvalidArgument`), and the harnesses of the port and of the model adapter
    fail a service that refuses with another kind. A call the functions would run, which the
    model refuses for a run mark, a raise, or a rule kept outside them, expects any kind
    (`X - ...`).
  - **Choices.** A refused call names a target the use case has.
  - **H1.** Up to 16 reached states are seeded directly and followed by one call. Each trace
    after the first seeds other values in the columns the model does not track.
  - **Id bands.** Each entity's ids have a band of their own: `Order 101`, `Shipment 201`.
  - **Coverage statement.** It counts refused calls by kind and adds `untried refusals:`,
    `seeded at a reached state:`, `never run:` and `never refused:` lines.
    `CodeCoverageIncomplete` and `--deny-incomplete` now also cover untried refusals and use
    cases never run.
  - **Self-check.** It adds one `guard-removed` mutant per condition that rejects a call of
    the traces, and names the conditions.
  - **Split adapters.** A model adapter with `prepare` and `commit` runs the traces again with
    every call made by them, so a `commit` that never stores fails. Its report line adds
    `split calls`, and `ran:` adds `calls made again by prepare and commit`.
  - **Size.** On insurance-claim-ops the traces take 16 s and 109 MB, against 4 s and 15 MB
    before this change and the fix of the second-column choices. The traces of every model
    that has them change.
- The codegen output (experimental) lists what each result commits, as data, in Rust, Go and
  TypeScript (docs/design/algebraic-codegen.md, "Committing a result"). Three services built on
  the output each wrote this glue by hand (about 160 lines in Rust, 550 in TypeScript, and a
  script that generated 2,326 lines in Go).
  - **Types.** `RowWrite` (a put or a delete of any entity's row, with its id and `expected`),
    `RunMark` and `MarkWrite` (a run mark stored, advanced, or deleted), `RaisedEvent`, and
    `Writes`. Rust and Go also have `StoredRow` and `StoredId`.
  - **Accessor.** Every result and outcome type lists its rows, marks, and events: the trait
    `IntoWrites` in Rust, the method `Writes()` and the interface `Committable` in Go, and a
    companion `<Type>.writes(r)` in TypeScript.
  - **Helper.** `commit_writes` / `CommitWrites` / `commitWrites` writes a `Writes` through a
    `CommitStore` the service implements once (write a row, write a mark, record an event). It
    stops with `NotEnabled` at the first row or mark that is no longer what it names.
  - **Marks to end.** The result of a step of a split use case now carries each run mark it
    takes and ends (`ended_<row>_mark`), so the commit can delete the mark.

  The change adds items only. It adds about 15% to the output (clinic-ops in Rust: 3,898 of
  25,212 lines). A model type named like one of the new types keeps its name, and the new
  type takes a trailing `_`.
- `codegen --adapter` (experimental, with `--conformance`) prints a black-box model adapter in
  place of the domain code, for Rust, Go and TypeScript (#439): plain data of the model's
  state (`ModelState`: rows by id with their tracked columns, run marks, raises) and calls
  (`Call`), the `ModelAdapter` interface (`reset`, `seed`, `observe`, `invoke`, which returns
  that the call ran or a refusal kind, and optional `prepare` and `commit`, only as a pair), and a harness over
  the same traces that reports in the same words. It uses no type of the domain code, so a
  project that renamed or restructured the code it took maps its service to the model in a
  small adapter. `adapter = "<file>"` in a `[code.<lang>]` table names it in place of
  `domain` (a table names one of them, and `adapter` needs `traces`; another table fails to load, as a table without `domain` did): `codegen --code` writes it
  and an adapter probe, `check --code=fresh` compares only it, the traces and the probe, and
  `--code=run` runs it, adds a `ran:` line with what the adapter ran (and how many
  interleaved commits it ran as plain calls when it has no `prepare` and `commit`), and runs
  the self-check through it. The default run command gains `--nocapture` (Rust) or `-v` (Go)
  for such a table. Nothing changes for a table with `domain`. See docs/cli-reference.md, "The
  model adapter".
- `codegen --lang rust --verus <DIR>` (experimental) also writes a Verus crate to `DIR`, in
  which a modified core is checked against the verified model for any number of rows (#444):
  the model as spec with a proof that every run keeps its rules, a contract per function as
  the methods of a trait the user's `core.rs` implements, and a port whose proof says the
  store moves exactly as one step of the model, with the store as the one trusted part. The
  ordinary output does not change. It covers `Enum`, `Bool` and key columns, conditions with
  quantifiers and counts, creates and deletes; on another model it writes the ordinary
  output, prints one line per reason, and exits 1. A differential test runs the verified port
  against every BFS move at two rows per entity. The output is checked with Verus
  `0.2026.11.22.1ce6a59` on Rust 1.100.0, which the new `Verus` workflow installs; the
  repository's toolchain does not change. See docs/design/verus.md.
- A `.lemma()` rule can read a row's marks (#428): `E.in_run(UC)` (a step of the split use
  case is in progress on the row), `E.in_run(UC, k)` (the row's run has done step `k` and not
  the next), and `E.raised(Ev)` (the row's event latch is set), among a `forbidden`'s
  conditions or in an `invariant`'s `.when(...)` and `.then(...)`. `check` reads them in every
  reached state, TLA+ export writes them, and `verify --prove` uses a proved one like any
  lemma. Any other rule, a quantifier, or a condition body that reads a mark fails to load
  (`MarkOutsideLemma`), so no other rule changes meaning; a mark the lifecycle has no var
  for is the error `NoSuchMark`. `fmt` writes marks as written, and the language server
  finds and renames the entity, use case, and event a mark names. The engine corpus case
  `z3_lemma_run_mark` proves `z3_needs_run_mark`'s rule with such a lemma. Mined candidates
  already read marks; nothing changes there.

- `check --code=run` (experimental) states what the conformance traces cover, on stdout
  before the `OK: code` / `FAIL: code` line, one statement per `[code.<lang>]` table (#439):
  the bound (rows created per entity, the Int range), whether the BFS behind the traces
  completed or stopped at its cap, the moves run and left out, the refused calls tried, what
  the harness does not compare, the assumptions H1 to H5, and what no test can show. A pass is
  called bounded conformance, never equivalence. Traces whose BFS stopped at
  `conformance_states` try no refused call: the run prints `warning[CodeCoverageIncomplete]`
  on stderr and the exit status does not change. The new flag `--deny-incomplete` (with
  `--code=run` only) makes it an error. `codegen --conformance` and `codegen --code` print the
  same statement on stderr after the `wrote <traces>` line, and `warning: <traces>: the
  conformance BFS stopped at its cap ...` when it stopped there. No generated file changes.
- `check --code=run` (experimental) checks the check (#439). After a passing run, it runs the
  run command again on mutant traces, by default one of each of four kinds, picked by
  `--mutant-seed` (default 0):
  - `refused-call-runs`: a refused call expected to run.
  - `call-refused`: a call that runs, expected to be refused.
  - `wrong-state`: a call expected to reach another state.
  - `absent-row`: a call on a row that does not exist, expected to run.

  Each is a cut trace whose last row the model never does, so a conforming service fails
  each at that row. A mutant that passes is the error `CodeMutantSurvived`, and the exit code
  is 1. It means the run command did not run the harness on the traces it was given, or
  (absent-row) the service runs a call without looking the row up by its id. The statement
  gains `self-check: <killed> of <n> mutant traces failed at their changed row (seed <s>)`.
  `--mutants <N>` sets how many of each kind; `0` turns the self-check off. The service code
  is never changed.
- `verify --prove` (experimental) prints `note: z3 <version> is not a version the proof's
  resource limits were measured on (5.1.0); ...` on stderr when the z3 it runs is not one the
  rule and lemma limits were measured on (exactly 5.1.0, the version the flake pins), or its
  version line cannot be read (#427). Nothing else changes: the exit code, stdout, and runs on
  z3 5.1.0 print the same as before. The note prints even when the proof then fails. The
  release test `proof_equivalence` now also fails when a check that keeps a rule or lemma
  spends more than a tenth of its limit, or any check nine tenths of it. On every sample on 2
  solvers, and on the costliest samples on 1 and 3, the most is 161,000 units for a rule (1/124
  of 20,000,000) and 114,000 for a lemma (1/17 of 2,000,000).
- `codegen --format json` (experimental) holds what a database mapper needs, as keys added
  under format 1 (every key it had keeps its value): `events` (each event type a use case
  raises, with the ids of the rows it marks), `actors` per use case (who performs it, as its
  `Caller` takes them), `primary_key` and `unique` (`@unique`) on each field of an entity, and
  each obligation's `kind`, `entity`, `columns` and `parent`. `domain_name` is documented.
  The generated code does not change.
- `rdra.toml` accepts `[code.typescript]` as another spelling of `[code.ts]`, as `--lang
  typescript` spells `--lang ts`. Naming both is an error (one table named twice).

### Changed

- A logical expression nests at most 256 levels: its tree depth (each `and`, `or` or `not`
  above a comparison is a level, so a chain of `n` comparisons joined by `and` is `n` deep)
  and its parentheses inside parentheses. Past either it is a syntax error at the expression,
  so `check`, `verify` and `fmt` refuse the model; the parse goes on past it. Parentheses
  nested past 512 are cut off before parsing, with the same error, so the parser's own
  recursion stays bounded. Before, a chain of about 7,000 `and`s overflowed the stack of
  `check` (exit 134), since every walk of the tree is recursive.
  No sample, skill or corpus model nests deeper than 3 (docs/theory S2).
- Every command: a panic (an integer overflow, a failed internal check, a `shadow:` twin that
  disagrees) prints a first line `tool error: rdra-ish <version> panicked at <file:line:col>
  (a tool bug, not a finding about the model); please report it at
  https://github.com/manji-0/rdra-ish-dsl/issues with the command and the model`, then Rust's
  usual panic text with the message verbatim and the backtrace `RUST_BACKTRACE` asks for. Only
  the first panic of a run prints, so a worker's panic, which the main thread passes on,
  prints once. The exit code stays 101, now documented in the
  [CLI reference](./docs/cli-reference.md#conventions). `rdra-ish lsp` keeps Rust's default
  hook: it answers a request whose handler panicked with an internal error and goes on.
- Release builds, the PyPI wheels and the nix package included, compile with overflow checks:
  an integer overflow stops the run with a panic instead of wrapping into a wrong verdict.
  `verify` takes about 10% longer on the samples; memory use does not change.
- `verify` (behavior change): the proof for any number of rows runs by default, as `--prove`
  ran it; it is no longer experimental in the help. A run prints the `proof (...)`,
  `proved:` and `lemma:` lines, the `OK:` line gains `; N of M rules proved ...`, a rule the
  proof leaves unproved is escalated (and fails the run on a counterexample at more
  instances), an invariant cone stopped at the memory limit can be decided by the proof, and
  the proof keeps its certificate under the user's cache directory. On the 43 runs of
  `scripts/verify-samples.sh` the total time goes from about 40 s to 85 s with an empty
  cache (59 s with a warm one), at `RDRA_JOBS=1`; each z3 process takes 29 to 63 MB.
  Without z3 (`--z3` or `RDRA_Z3` naming no file, or no `z3` on `PATH`) the run prints
  `note: z3 not found ...: the proof was skipped`, and otherwise prints and exits as before.
  A z3 that is found but fails is an error, as under `--prove`. `--no-prove` keeps the old
  behavior: no proof and no z3 lookup. `--prove` is accepted and changes only that a missing
  z3 is an error (exit 1); `--deny-unproved` makes a missing z3 an error too, and neither it
  nor `--z3` needs `--prove` any more. `--no-prove` with `--prove`, `--deny-unproved` or
  `--z3` is a usage error. The message of a cone the proof decides reads `decided by proof:
  z3 proved every check ...` (it named `--prove`). `check` and the editor's lifecycle check
  run no proof.
- `codegen` (output text only): the generated header, entry-point docs and skip reasons no
  longer carry plan words. The header says `Use cases with no function`, an entry point says
  the generator prints no function for its action (no `(#335)`), and reasons drop `(phase 5)`
  and `this phase does not print` (``reads `now` ``, `a choice among some values of a column`).
  The `--verus` error says `does not cover this model`, and `check --code` notes a level it
  does not support without `yet`. No behavior changes.
- `codegen`: a model whose conformance port cannot be built (an entity without a one-column,
  non-`Bool` primary key) gets the header line `No contracts: <why>.`, where before it got
  no contracts and no line saying why.
- `verify --prove` (output change): every line that says a rule or lemma is proved, the
  `proof (...)` header, the count of the `OK:` line, and the `--deny-unproved` error state one
  claim, the bounds the proof covers and the scope it holds in: `proved: R (for any number of
  rows and every --int-range-max from 4 to 254, in the whole model)`, or `in the selected
  scope: --without-usecase Open` under a scope flag (P2, P4). The Int range runs from the least
  `--int-range-max` every Int literal fits to the greatest the model builds at (255, or 254
  with a nullable Int column), found from the build; a model with no Int column names none.
  It replaces "any Int value", which the docs, the clause, and `Verdict::Proved` stated three
  ways. A proof costs a few builds more. No verdict changes.

- `DeleteLeavesChildren` (a use case deletes the parent of an `.on_delete(cascade)` key and
  not the child) is a warning, no longer an info (P63): the SQL export's `ON DELETE CASCADE`
  removes the children, and the verified model keeps them. It is no longer drawn for a
  parent with a `@soft_delete` column, which no SQL delete removes. `check` counts it among
  its warnings; the exit code does not change.

- `check --code` (experimental) says more of what failed, from three services built on the
  generated code: the compiler's whole output prints before the findings (rustc's errors
  were never shown); `CodeUnmapped` lists each unmapped error, and a `code:` line keeps the
  message's further lines (which member a TS2322 says differs) and shows its path relative
  to the working directory, as the other paths are; a call of a dispatcher or transition
  function (Go `RunPay`, `PayFromOpen`) maps to its use case, and so does an argument-count
  error (TS2554, E0061) by the call on its line; a probe that cannot resolve the service is
  one `CodeServiceNotFound` pointing at `service` in rdra.toml and `codegen --probe`, not
  one `CodeError` per use case; a failed run keeps the harness's `model only:` and
  `store only:` rows, and says where the service panicked or threw when the harness
  reported nothing, and a file the TypeScript probe cannot open (the traces at a wrong
  path) as such rather than `the service threw: ENOENT`; a `generator changed` names the
  table's settings in rdra.toml first.
  The CLI reference and the implement skill say what a pass does not show: the rest of the
  application, migrations, held locks, and that a raised event is never consumed.
- **Breaking for the experimental codegen output:** every `<UseCase>Error`, in Rust, Go and
  TypeScript, has two more cases, `NotFound` (a row the call names by id does not exist:
  `usecase`, `entity`, `id`) and `StoreFailed` (the store failed: `usecase` and the store's
  error as `cause`), so an HTTP service can answer 404 (`NotFound`), 409 (`NotEnabled`),
  422 (`Rejected`), 400 (`InvalidArgument`) and 500 (`StoreFailed`). The generated
  functions take rows already loaded and never return them; the service's load and commit
  do. Go adds `ErrNotFound`, `ErrStoreFailed` and the `Kind`s `<UseCase>ErrorNotFound` and
  `<UseCase>ErrorStoreFailed`, and `*StoreFailed` unwraps to the store's error. The commit
  helper returns `StoreFailed` for a store error: Rust's `CommitFailed` loses its type
  parameter and `Store(E)` for `StoreFailed(StoreFailed)` and converts into every
  `<UseCase>Error`, and the store's `Error` must convert into `Box<dyn Error + Send + Sync>`;
  Go's `CommitWrites` returns `*StoreFailed` instead of the bare store error; TypeScript's
  `commitWrites` returns `NotEnabled | StoreFailed` instead of `NotEnabled | E`. The
  conformance traces (format 5, so generate them and the harness again) call each use case
  over one existing row once with an id no row has (`X NotFound ...`), and the harnesses of
  the port and of the model adapter require `NotFound` there; `NotEnabled` no longer passes.
  A `StoreFailed` fails a conformance run as a failure of the service. The model adapter's
  refusal kinds gain `NotFound` and `StoreFailed` (Go: `Outcome` constants; TypeScript:
  `"notFound"`, `"storeFailed"`). The Verus output keeps its three cases. A model type named
  `NotFound` or `StoreFailed` (or, in Go, `ErrNotFound` or `ErrStoreFailed`) now fails
  `codegen` with a `NameCollision`, as `NotEnabled` does. These items are
  outside the compatibility contract (docs/compatibility.md), so a minor release may change
  them. On the samples the Rust output grows 7% to 12% in lines (each use case's error gains
  two variants with their `Display`, `source` and `From` arms, and `From<CommitFailed>`), Go
  2% to 9%, and TypeScript 20 lines; the traces gain one row per use case over one row.

  **Upgrading.** Add an arm for `NotFound` and one for `StoreFailed` to every exhaustive
  `match` on a `<UseCase>Error` in Rust, every `switch` on its `kind` that ends in
  `assertNever` in TypeScript, and, in Go, every `switch` on `Kind` that should not fall to
  its default; map them to 404 and 500. Return `NotFound` where `prepare` finds no row for an
  id it was given (it returned `NotEnabled` before), and `StoreFailed` where the store fails.
  In Rust, replace `CommitFailed::Store(e)` with `CommitFailed::StoreFailed(e)`, or drop the
  mapping and write `commit_writes(store, result)?`. In Go, a caller of `CommitWrites` that
  compared the store's error directly uses `errors.Is` or `errors.As`, which reach it through
  `Unwrap`. Model adapters map their errors to the new refusal kinds.
- The self-check of `check --code=run` picks its mutants in linear time (#439): it built
  the text of every candidate row and listed the states that differ for every call. On the
  traces of clinic-ops and patent-ops at the default cap (4.3 and 3.7 million lines),
  picking them took 299 s and 487 s and now takes 0.36 s and 0.33 s, in a release build.
  The same seed picks the same mutants: the function it replaces is kept as its twin, which
  a `shadow` build runs on every call and the tests compare on random traces.
- `verify --prove` (experimental) finds lemmas from a rule's counterexample to induction
  (#428), in the manner of IC3: the CTI's state over its rows becomes a set of facts, and
  the clause that forbids them is weakened, one fact at a time, while it holds initially and
  no step breaks it from a state where it, the rule, and the kept lemmas hold. A clause that
  survives joins the proof as a candidate and is kept only when it is inductive with the
  rest. It prints as `lemma: from the CTI of <rule>: <text>`, with `.lemma()` source to copy
  into the model where the language states it. The engine corpus case `z3_cti_true_rule` is
  now proved. A proof that needs no such lemma is unchanged; one that does is not reused from
  the proof cache.
- `verify --prove` (experimental) mines ∀∃ lemmas (#428): while a present row of one entity
  holds a column value, some present row of another entity holds one, for each pair of values
  that every state BFS reached at the run's bounds and that showed the first keeps. No key need
  link the rows. They join the proof only when a rule stays unproved with the other mined
  lemmas in, since they are many and cost z3 a quantifier alternation. The engine corpus case
  `z3_needs_exists_global` is now proved; nothing changes on the domain samples. A proof
  certificate an earlier version cached no longer matches, and the proof runs once in full.
- `verify --prove` (experimental) mines count lemmas from the model's count guards (#428):
  a parent row with a value the guarded step writes has at most or at least the guard's
  number of children by that key, all of them or those the guard pins (`exists` counts as at
  least one), up to 8. They join the proof only when a rule stays unproved without them. The
  engine corpus cases `safety_count_guard_order`, `z3_needs_count`, and `z3_needs_exists` are
  now proved; nothing changes on the domain samples.
- `verify --prove` (experimental) declares the mined lemmas that wait for an unproved rule
  (one child column with one or two parent columns) to z3, and checks them in the initial
  states, only when they join the proof (#428). A proof that needs none of them sends z3 the
  same checks whatever such lemmas a model offers, so a new kind of them changes no other
  proof's resource units. Every proof on the samples and the engine corpus is the same on 1,
  2, and 3 solvers, and nothing `verify` prints changes. A proof certificate cached by an
  earlier version misses once, and the proof runs in full.
- The release test `proof_equivalence` fails on a z3 check that runs out of its limit (z3
  says `canceled` for `get-info :reason-unknown`), in place of any check that spent nine tenths
  of it (#435). A check z3 gives up on by itself, on a quantifier it cannot decide, no longer
  counts: what it spends depends on what its solver checked before. On 2 solvers the most
  such a lemma check spends rose from 784,000 to 1,576,000 units of 2,000,000 with #440, with
  the same 301 checks giving up. The test still fails at a tenth for a check that keeps its
  candidate, and with the lemma limit at 50,000 it fails on the 44 insurance-claim-ops lemma
  checks that run out. Nothing `verify` prints changes.
- `verify --prove` (experimental) also mines a lemma over one child column and two parent
  columns: the values a present child row's column took together with two columns of the
  parent its key names (#428). It is offered only when the pairs it is made of do not already
  imply it, and like the other one-column pairs it joins the proof only when a rule stays
  unproved without it. insurance-claim-ops now proves all 22 rules without its `.lemma()`
  (a liability case before negotiation has no completed claim). The output of every sample
  is byte for byte the same; proof time on the domain samples is within 2% (`RDRA_JOBS=4`,
  cache off, medians of 3: clinic-ops 6.56 s to 6.70 s, food-permit-ops 4.75 s to 4.74 s,
  insurance-claim-ops 8.64 s to 8.64 s, patent-ops 1.44 s to 1.45 s). Unpruned, the view
  cost food-permit-ops 16%.
- The probe's conformance test (experimental), in Rust, Go and TypeScript, reads its traces
  from the file the environment variable `RDRA_ISH_TRACES` names when it is set and not
  empty. `check --code=run` clears the variable for the real run. The probe text changes, so
  `check --code=fresh` reports `generator changed` on a probe written by an earlier version
  until `codegen --code` writes it again.
- **Action needed** for a `[code.<lang>]` table whose `run` replaces the default command
  (#439). After a passing `--code=run`, the self-check runs that command again with
  `RDRA_ISH_TRACES` set to each mutant traces file. A command that does not run the generated
  probe's conformance test, or does not pass that variable through to it, now passes the
  mutants and fails the check with `CodeMutantSurvived`. Make the command run the probe's
  test with the variable in its environment. Alternatively, pass `--mutants 0` to turn the
  self-check off, at the cost of not knowing whether the run read the traces.
- `verify --prove` (experimental) asserts each rule and lemma once per solver, behind an
  activation literal, and each step's scope asserts only the literals of the set, instead
  of every candidate again (#421). The proof is the same on every sample, its rules, CTIs
  and kept lemmas alike, on 1 and 4 solvers, and the output is byte for byte the same. The
  SMT-LIB text sent to z3 falls to about an eighth (clinic-ops 113 MB to 14 MB,
  insurance-claim-ops 108 MB to 12 MB, food-permit-ops 75 MB to 9 MB, patent-ops 18 MB to
  3 MB), and `verify --prove` takes 27 to 36% less wall time (`RDRA_JOBS=4`, medians of 3:
  clinic-ops 10.4 s to 6.6 s, food-permit-ops 7.4 s to 4.8 s, insurance-claim-ops 12.1 s to
  8.8 s, patent-ops 2.0 s to 1.4 s). A certificate an earlier build kept is still reused.
- `verify --prove` (experimental) checks each rule the proof leaves unproved and BFS passes
  again on its own cone at one and two instances more per entity, after the other BFS runs
  (#421). Each such run may hold ten times the store the cone held at the run's bounds, and
  no more than the memory BFS has left: insurance-claim-ops with its lemma dropped stops at
  3 instances after about 40 s, at 340 MB. It prints `escalated: <rule>: ok at 3
  instances, counterexample at 4 instances (BFS on its cone; ok at 2)`. A counterexample
  there is an error with its trace (`counterexample (4 steps, at 4 instances):`), with or
  without `--deny-unproved`, and fails the run: a `--prove` run of such a model that passed
  before now exits 1. A run that cap, the memory limit, or `--max-states` stops decides
  nothing. No
  sample has such a rule; the engine corpus records the verdicts per bound it must match.
- `verify --prove` (experimental) keeps the set of rules and lemmas a proof kept as a
  certificate under the user's cache directory (`$XDG_CACHE_HOME/rdra-ish/proofs`, else
  `~/Library/Caches` on macOS and `~/.cache` elsewhere), never in the project (#421). The next
  run on the same encoding re-checks it in one round and, when every rule is in it and the
  round passes, skips the Houdini rounds; a stale or damaged certificate costs only that
  round. The output is the same with or without one; `RDRA_ISH_NO_PROOF_CACHE=1` turns it
  off. A rerun of `verify --prove` on a domain sample takes 25 to 54% less wall time
  (`RDRA_JOBS=4`, medians of 3: clinic-ops 10.0 s to 5.7 s, food-permit-ops 7.2 s to 3.3 s,
  insurance-claim-ops 11.8 s to 8.0 s, patent-ops 1.9 s to 1.5 s); the first run costs the
  same as without the cache. A model whose encoding changed, or with an unproved rule, gains
  nothing.
- `verify --prove` (experimental) runs the Houdini rounds without z3's model-based
  quantifier instantiation (MBQI) and turns it back on to find each counterexample to
  induction; a rule z3 gave up on without it is asked again with it (#421). The proof is
  the same on every sample, its rules, CTIs and kept lemmas alike, and takes 68 s instead
  of 150 s over all of them on one solver (clinic-ops 66 s to 16 s, food-permit-ops 33 s to
  12 s, oidc-auth 29 s to 22 s).
- `verify --prove` (experimental) starts the proof once the safety cones are decided, on its
  own thread beside the property and whole-model passes, and prints its lines where it did
  (#421). Under `--with-tlc` the cone runs get BFS's half of `--memory` before the proof,
  not after it, and each z3 process holds one of the cores the TLC runs are scheduled on.
  z3's memory, about 0.3 to 0.5 GiB per process, is still outside `--memory`; the docs now
  say so. The output does not change. The wall time barely moves on the samples, where z3
  takes far longer than the passes it now overlaps (clinic-ops at `RDRA_JOBS=4`: 26.4 s before, 25.8 s after, medians of 3).
- `verify --prove` (experimental) leaves out of the proof each state rule BFS violated in
  the same run (#421). The rule prints `refuted: <rule> (BFS counterexample at <n>
  instances)` with no counterexample to induction, the `proof:` lines end with `, <n>
  refuted` when there are any, and `--deny-unproved` does not count it, since BFS already
  fails the run. The other rules get the verdicts they got before; the CTI rows and the
  `lemma:` lines may differ, since a refuted rule no longer starts the pass with the fine
  lemmas. On insurance-claim-ops with one rule broken, `--prove` adds about 9 s instead
  of 24 s (`RDRA_JOBS=4`). The engine corpus records such a rule as `z3=refuted`.
- `check --code=build` for Rust and TypeScript counts a use case's missing members across
  the compiler's messages, as it does for Go: when the messages together miss every member
  of the contract, the finding is `CodeMissingUseCase_*`, not `CodeIncomplete_*`. One
  message that misses them all was `CodeMissingUseCase_*` already.
- A BFS run can keep its reached states in a table that its worker threads read while the run
  adds states, so that each worker looks up the moves it expands (#296 item 3.1, part 2). A
  release build leaves this off and runs as before: the look-ups took 12% off
  food-permit-ops at 8 jobs but cost clinic-ops and insurance-claim-ops 4% to 5%, and part 3
  decides. Unit tests and one run of the CI's shadow job turn it on. Output, `--memory` stop points
  and what a run charges do not change.
- `verify` finishes the largest cone sooner on several threads (#296 item 3.1, part 3). Once
  a cone's BFS ends, its deadlock findings now build the graph's two directions side by side
  and check each column and slot side by side, on the threads the BFS gave back. At 8 jobs:
  food-permit-ops 2.10 s to 1.81 s, clinic-ops 1.74 s to 1.58 s, insurance-claim-ops 4.23 s
  to 3.52 s. One job takes the time it took, and the output does not change.
- When a BFS run's table of reached states grows, it files the states again in the order the
  run stored them, so it reads them in order (#296 item 3.1, follow-up (a)). food-permit-ops
  at 1 job takes 1% fewer cycles. Output, `--memory` stop points and what a run charges do not
  change.
- `verify --with-tlc`: each `tlc:` run line of a cone, property or whole-model job ends with
  what its TLC launches cost: their wall time added up, the `-Xmx` of the last and the
  workers of the first, as `(31 states, 0.3 s, -Xmx1g, 8 workers)` (#384).
- `verify --with-tlc` schedules its TLC runs by cores as well as memory: a run gets one
  worker per 50,000 states BFS counted in its module, from 1 to 8 (more when memory, not the
  queue, bounds the runs), the largest runs start first, and the cone runs may hold all of
  `--memory` once BFS ends; a heap is still sized by the half, so no verdict depends on when
  a run starts. `--tlc-jobs` / `RDRA_TLC_JOBS` and `--tlc-workers` / `RDRA_TLC_WORKERS` set
  the runs at once and every run's workers ([design](./docs/design/tlc-scheduling.md),
  #384).
- Release builds no longer read `RDRA_ISH_G_T_STATS`, `RDRA_ISH_S_UP_TO_H_STATS`,
  `RDRA_ISH_QUOTIENT_STATS` and `RDRA_ISH_DIVERGENCE_STATS`: these measurement switches now
  work only in a `perf` build, and `crates/rdra-ish-core/src/perf.rs` documents them instead of
  the CLI reference. Verdicts and stdout do not change; in a release build the
  `RDRA_ISH_WF_REDUCED_STATS` line no longer fills its divergence columns. The test-only
  `RDRA_ISH_TEST_QUOTIENT_HITS` prints the quotient cache's hits for the CLI tests.
- TypeScript: `check --code` names a package that makes the probe and the domain code
  CommonJS (`"type": "commonjs"`, which npm 11's `npm init -y` writes); they are ES modules
  and need `"type": "module"`. At `build` under `verbatimModuleSyntax`, the new
  `CodeCommonJs` stands in for the `CodeError` per use case and `CodeUnmapped` that tsc's
  TS1286 / TS1287 / TS1295 gave; at `run`, the `CodeConformance` says so in place of Node's
  last line.
  The docs and the implement skill say so, recommend `seal = true` in `[code.ts]` (a state
  built as an object literal, skipping the transition function, fails `build` instead of
  passing `run`), and show how to answer an API's writes and reads in one shape
  (`<Entity>.toRow` over a result's states) and how to import the scalar `Date` without
  hiding the global.
- TypeScript: the conformance probe reads the traces line by line (`readline` over
  `createReadStream`) instead of `readFileSync` into one string, which Node refuses past
  about 512 MB (`ERR_STRING_TOO_LONG`). `conform`, of the domain code and of the model
  adapter, takes the text as before or a function returning the lines as an
  `AsyncIterable<string>` (the adapter's `conform` calls it once per run). Generated output changes:
  the probe's trace reading, and `conform`'s parameter type and loop.

### Added

- `codegen` prints the 19 sample use cases that had no function (#335): `links` /
  `relinks` / `unlinks` (the condition `Links_<Child>_<role>`), copies from another row, a
  created row's optional key left null, and a condition or `.when` on what the step writes
  (the parent a created row's key names, or the input a chosen value becomes). A guard that
  compares a nullable Enum or Bool column with a value prints too, with null satisfying no
  comparison and every `!=` (#359).
- `codegen`: a later step of a split use case whose guard reads a row an earlier step wrote
  takes that row as it is now, beside its mark, and checks the mark names it; a key between
  two such rows is the condition `Key_<Child>_<role>` (clinic-ops `CheckInPatient_2`), and a
  key between such a row and a row the step binds is an argument check. A
  choice among arms of a second lifecycle column is one function per target, and the
  dispatcher takes the target (insurance-claim-ops `DetermineFault`, six functions) (#335).
- The language server shows lifecycle findings (#214). After each analysis of a model that
  loads, it runs `check`'s exploration in the background at one instance per entity, one cone
  at a time on one thread, within 2 s and 512 MiB. A violated rule, a `Vacuous_` warning, a
  use case that never runs, or a deadlock is a diagnostic at its declaration, with source
  `rdra-ish check (1 instance)`. Each rule gets a code lens: `ok`, `violated`, or
  `not decided`, at 1 instance. A cone stopped by the budget or the limit is information. A
  new edit drops the result of an older check. `lifecycleCheck` in the initialization options
  or the `rdra-ish` settings turns it off (`enabled`) and sets `timeBudgetMs`, `memory`, and
  `quietMs`; the VS Code extension has `rdra-ish.lifecycleCheck.*`. In a release build the
  check adds 30 to 60 ms of one core after each analysis of clinic-ops, food-permit-ops and
  insurance-claim-ops.
  ([design](docs/design/lsp-lifecycle-check.md))
- `verify --with-tlc`: `RDRA_TLC_HEAP=states` raises a cone run's heap to 640 bytes per
  state BFS counted in its module, in whole GiB within TLC's share, when that is more than
  the module's rule gives (experimental; #384).
- `verify --with-tlc --plan <FILE> -o <DIR>` (experimental) writes as JSON the TLC launches
  `verify` would start, with BFS's verdict and states and the heap, workers and arguments of
  each, and starts no TLC (#384).

### Fixed

- `@derived` columns that read each other (`a: Bool @derived(b == true)` beside
  `b: Bool @derived(a == true)`, or a column that reads itself) overflowed the stack in
  `check`, `verify` and every command that builds the lifecycle, which aborted with exit 134.
  Analysis now reports the cycle as the error `DerivedColumnCycle`, which names its columns
  in order from the first one declared and points at that column, and the model does not
  load (exit 1). A logical `@derived` column may still read another derived column. Its
  expression, with every derived column it reads substituted, may hold at most 64
  comparisons, each substituted comparison counted as well. Past that the column is
  `DerivedChainTooLarge`: a chain of a few hundred links overflowed the stack, and one that
  reads a derived column twice per link doubles in size per link. The lifecycle also names
  the stored columns of a chain whatever order its columns are declared in. Before, a derived
  column declared before the one that read it left its own operands without a variable. No
  sample or corpus model has a derived column that reads another, so their output is
  unchanged.
- A logical `@derived` column that reads another one is null wherever that one is, as
  inlining the expressions gives under SQL's three values. Before, the lifecycle found no
  null operand in `d1: Bool @null @derived(d0 == true)`, as `d0` has no variable, so `d1`
  read as false where `d0` was null: `forbidden(E, d1 == null)` was `ok` beside a reachable
  null `d0`, and `forbidden(E, d1 == false)` failed there. BFS, TLC and z3 read the same
  built predicates, so all three gave the wrong verdict, and z3 printed `proved`. A
  comparison of a derived column with values (`d0 == true`, `d0 != false`, `d0 in (true,
  present)`) is now read through the expression of the column it reads: once for
  `d0 == true` or `d0 != false`, and at most twice for one that lists `null` or `present`
  or asks for `d0 == null`. No sample or corpus model had such a chain, so their output is
  unchanged; the corpus case
  `safety_null_derived_chain` holds the engines to it.
- The chain limit of `@derived` columns (`DerivedChainTooLarge`) now counts a derived column
  as many times as the lifecycle reads its expression. A chain that asks each link for null
  (`d1: Bool @null @derived(d0 == null)`, `d2: Bool @null @derived(d1 == null)`, ...) reads
  each link's expression twice, so the built predicate doubled per link while the limit
  counted it once: 20 links counted 20 comparisons and passed, and `verify` on them took
  1.4 s at 10 links, 3.7 s at 15 and 112 s at 20 in a debug build. Such a chain now counts
  1, 3, 7, ..., 63 comparisons, so six links load and `verify` decides them in about a
  second, and a seventh (127) is `DerivedChainTooLarge`. A chain of `d == true` or
  `d != false` links counts as before, and so does one whose comparison holds whatever `d`
  is (`d in (true, false, null)`). No sample or corpus model has a derived column that reads another, so their output
  is unchanged.

- The lifts of a counterexample no longer panic on a path they cannot follow (P20, after
  #522): a stored edge that is no move of its source up to symmetry, and in the reduced lift a
  start with no class or initial state, a rise or class move it cannot find, and a mismatched
  inner lift, are faults of the tool. A property path that does not break the property, and a
  reduced `always` whose lifted last state does not, are `tool_error` instead of a
  `debug_assert!` or an `expect`.
- A deadlock's, a `can_reach` failure's, or a witness's trace that fails to replay
  (`TraceFault`) now counts on `verify`'s tool-error line, as a `LiftFault` does: the run's
  `result:` is `tool_error`, not `counterexample` (P20 follow-up).
- Every printed trace now replays before it prints, and none panics when it does not (docs/theory
  P20, after #518): `always`, `stable`, `unchanged`, `precedes`, and `can_reach` traces,
  deadlock traces, and `states` witnesses replay through the run's step relation; the reduced
  lift checks each lifted step against the cone's steps in release builds (it was a
  `debug_assert!`); and a symmetric path that feeds a deadlock trace or the reduction's lift
  returns its fault. A failed trace is a tool error: `LiftFault` for a rule, `LassoFault` for a
  property, and the new `TraceFault_<finding>` for a deadlock, a `can_reach` failure, or a
  witness.
- A system whose packed state would pass `u32::MAX` bits, the width of a cell's bit offset
  in the native explorer, is the build error `StateTooWide`, beside `DomainTooLarge`, before
  any engine runs (docs/theory P50); before, the explorer panicked when it laid out the
  packing. No reachable bound comes near it: 255 slots of an entity take 2,040 bits per
  8-bit column.
- A counterexample that runs a use case without its event having been raised is a candidate
  only (docs/theory P1). The check's cone takes in that event's raisers and runs again, and
  repeats until a counterexample runs no use case without its event, or the cone is the
  check's exact cone (`TransitionSystem::recheck_on`): a counterexample-guided refinement in
  place of going straight to the exact cone, so the cone that decides is often smaller.
  Escalation refines the same way, counting the slots of an entity the candidate creates past
  the bound. The `note:` reads `the cone's counterexample is a candidate only ... on the cone
  refined with the event's raisers: ...`; a property that cannot use its cone's counterexample
  says `its counterexample is a candidate: ...`.
- Every state-rule and `after` counterexample now replays from an initial state through the
  run's own step relation before it prints, on plain runs too (docs/theory P20). A trace that
  does not replay is `error[LiftFault_<check>]` (a tool error, no trace), the fault type of
  P52, never a counterexample. Up to symmetry, a lifted violation or `always` trace that fails
  to replay, or whose last state no longer violates, is that fault instead of a panic.
- The reduction by an independent sub-lifecycle certifies its partition on every run, in
  every build (docs/theory P7): the blocks refine the labels, one sweep of the reference
  refinement with every block a splitter splits nothing, and the states of a block rise into
  the same blocks. Before, only a `shadow` build compared the worklist with the sweeps, and
  only up to 2,500,000 states. A partition that fails the certificate is a tool bug; the run
  prints a warning and uses the sweeps' partition, which is stable when they stop.
- Instance symmetry leaves out the class of a parent whose key a guard reads on the row the
  step creates, before the step (docs/theory P30, rule `AbsentOwner`). That row is absent, its
  key holds the base value, the parent in slot 0, and the group does not relabel a key on an
  absent row, so a run up to symmetry could merge states the guard tells apart. No cone of the
  samples or the engine corpus fires the rule, so no run changes.
- `check --code=fresh` counts one error per stale file: a domain file and traces both stale
  printed two error blocks over `FAIL: code: 1 error(s)`.
- The obligation ledger reads no marker inside a string literal, nor one whose name is not
  letters, digits and `_`: a script printing `` `-- rdra: obligation ${ob}` `` was a
  `` CodeObligationUnknown_${ob}`); `` warning.
- A counterexample found on a cone that leaves a raised mark out is no longer reported as a
  violation of the model (docs/theory P1). Such a cone runs the event's handler without the
  event, so its counterexample may be a run the event order forbids at every bound. `check`
  and `verify` now decide the check again on its exact cone, which keeps every action that
  writes into it (`TransitionSystem::exact_target_cone`, `::recheck`): its counterexample,
  with the raise on the trace, is the one reported; if it passes, the check holds; if it
  stops, the check is `not decided`. The cone's line keeps the module's verdict for TLC and
  says so in a `note:`. `--prove` no longer marks such a rule `refuted`, and escalation no
  longer prints `counterexample at k instances` for it. A property on such a cone, like one on
  a cone that frees slots, counts only its `ok` and is decided again on the whole model
  (`its counterexample may run a use case without its event having been raised`).
- An entity's state-model findings (missing witnesses, deadlocks, use cases that never run,
  arms never taken) are read on a cone that holds every raiser of the events its use cases
  wait for (P32). A cone that left the mark out ran the handler without the event, and could
  witness a state, run a use case, or leave a state that no run of the model does, so a real
  `NoWitness`, `Deadlock`, or `NeverRuns` could go unreported. On the samples no finding
  changes.
- Escalation no longer prints `counterexample at k instances` for a trace that needs more
  rows than `k` of an entity its cone does not count (P11): it decides the rule again on the
  exact cone that counts every slot, and prints that cone's instances. `refuted: ... (BFS
  counterexample at k instances)` names the rows of an uncounted entity the trace creates when
  they are more than `k`.
- Go: the contract probe and the adapter probe sort their import group by path, so `gofmt -l`
  no longer names a probe whose service package's import path sorts before the domain's
  (`example.com/clinic/clinic` before `example.com/clinic/domain`). The Go domain code passes
  staticcheck's default checks with its `Code generated` line removed: a Bool test prints as
  `x` or `!x` in place of `x == true`, `x == false` and `!(!x)` (S1002, SA4013), and
  `ptrTo`, `copyOf`, `anyOf`, `allOf` and `countOf` print only where the code calls them
  (U1000), as do the conformance harness's value parsers. Ids keep the model's spelling (`Id`,
  not `ID`). What the code does does not change.
- Go (breaking for a service that implements `ConformancePort`): `Seed` returns an `error`
  and `Snapshot` returns `(StoreSnapshot, error)`, so a store backed by a database reports a
  failure instead of panicking, and `Conform` ends with `the service's Seed failed: ...` (or
  `Snapshot`) on the traces line. Add `return nil` / `, nil` to an in-memory service.
- Docs: a seeded state can hold a child whose parent row is absent (`check` warns
  `PreExistingChildOfCreatedParent_*`); a store that enforces `Ref_*` as a foreign key turns
  that check off while `Seed` runs. The harness does not invent the parent
  (docs/cli-reference.md, "Conformance harness").
- The conformance traces (`codegen --conformance`, `codegen --code`) no longer leave out the
  moves of a use case that chooses the target of a lifecycle column other than the state
  column, such as `transitions(Decide, Case.liability, undetermined -> at_fault)` beside
  `undetermined -> no_fault` (#439). They were counted as `left out (a tick, or a use case
  with no function)` although the code has a function for each target, so the traces never
  ran them, nor the states and rows past them; on insurance-claim-ops 15 of 59 actions never
  ran. Such a move now runs with the target it took. The `moves` line names what it leaves
  out by use case (`a tick` for the clock), and a move whose use case has functions but none
  that makes it fails `codegen` instead of being left out. The traces of such a model change,
  so `check --code=fresh` reports them stale until `codegen --code` writes them again.
- `verify --prove` no longer panics (`a run that stops once every check fails keeps no edge
  list`) when it checks an unproved rule at more instances and the rule's cone splits off a
  sub-lifecycle (#421). The escalation now explores the cone with the caps BFS uses at the
  run's bounds, so the sub-lifecycle keeps the graph its quotient reads; the rule's own run
  still stops once the rule fails. The engine corpus gains four true rules the proof leaves
  unproved, each needing a lemma no candidate has the shape of: a ∀∃ fact over a key
  (`z3_needs_exists`) and over rows no key links (`z3_needs_exists_global`), counts of
  children (`z3_needs_count`), and a run mark between rows no key links
  (`z3_needs_run_mark`, the case that panicked) (#428).
- `verify --prove` no longer proves a rule that lists every Int value up to the range's top
  (#425). The build read `n not in (null, 0, 1, 2, 3, 4, 5)` on an Int column as `false` at
  the default range 0..5, which is exact for BFS and TLC but not for the proof, whose Int has
  no top: a rule or guard built so was proved although `--int-range-max 7` finds `n=6`. The
  build now reads a set as its column's whole domain only for Enum, Bool, null-or-present,
  and existence columns. BFS and TLC verdicts do not change; a cone that reads such a set now
  holds the Int column, so it may count more states. `proof_equivalence` also checks every
  proved rule against BFS at Int 0..7, and on the engine corpus.
- `codegen` output builds for a model with no function, only entry points (G15): TypeScript
  declares every use-case error its contracts name (`ShipError` was undeclared), and the
  TypeScript and Rust conformance harnesses of a port with no call pass `tsc --strict` and
  clippy.
- A time budget (`Caps::until`) on the entity cones `check` explores leaves their findings
  undecided (`UndecidedWhy::TimeBudget`) instead of panicking.
- `verify --prove` no longer proves a rule a guarded `present` write to an Int column breaks
  past the run's Int range. `sets(UC, E.n == present).when(C)` built its guard from one arm
  per value up to `--int-range-max`, which z3 read as a cap on the write, so `forbidden(E, n >
  5)` was `proved` at a range of 5 though the write reaches 6 at 7. The values that stand for
  every number are now kept in a form free of the bounds (`Effect::Choose::numbers`), which the
  prover reads in the effect and the guard states as one arm, `n != null` for a nullable
  column: the same within the range, and nothing of its top. BFS and TLC explore as before.
- A column with more than the 256 values a state cell holds is an error, `DomainTooLarge`: a
  nullable Int at `--int-range-max 255`, a nullable Enum of 256 values, or an Enum of 257. Its
  top values wrapped onto its first ones (null, for a nullable column) in writes, defaults and
  choices, so a rule the model breaks printed `ok`, and `proved` under `--prove`; for the Enums
  at the default bounds. A nullable Int column takes `--int-range-max 254` at most; a model
  without one still takes 255.
- A block comment ends at its first `*/`. A comment written `/** note **/` read its `**/` as
  part of the comment and ran on to the next `*/`, so the declarations between were dropped
  without an error (docs/theory S1). `/***/` is now a comment as well.
- A side condition followed by more of the file reports its own message: a bare `actor`,
  `system` or number in a chain call, `@end()`, `Enum()`, and a quoted `@check` or
  `@derived` were reported as an unexpected token after them (docs/theory S5).
- `fmt` no longer writes a comment into a multi-line string: a comment inside a predicate or
  property whose string argument spans lines went after the string's first line, inside the
  string, and changed the value (docs/theory S4). It now trails the string's last line.
- `fmt` keeps the quoting of equal metadata values: of `precondition v2` and
  `precondition "v2"` in one declaration it wrote both bare.
- A property comparing two Int columns with `==` or `!=` reads both columns. When nothing
  else read one of them as a number it had no variable, and the comparison read false:
  `always(Item.qty != lim)` was violated where it holds, and `always(not (Item.qty == lim))`
  held where it is violated, in every engine (docs/theory F3). A read of a column with no
  variable now stops the build as a tool error instead (F4).
- A bare right-hand name of a property comparison that names no column is `UnknownColumn`;
  `always(Item.qty != limm)` built, and read false.
- A composite `@pk(..)`, `@unique(..)` or `@index(..)` naming a column its entity does not have
  is `UnknownColumn`. The set was left out of the system without a word, so renaming a parent,
  which renames its key column `<parent>_id`, dropped a `@unique(room_id, slot)` rule (F1).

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
  [Instance symmetry](docs/cli-reference.md#instance-symmetry).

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
