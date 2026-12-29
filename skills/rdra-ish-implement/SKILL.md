---
name: rdra-ish-implement
description: >-
  Implement a service in Rust, TypeScript, or Go from an RDRA-ish model: generate its
  domain types and use case contracts with rdra-ish codegen, write the service against
  them, and hold it to the model with rdra-ish check --code. Use when the user asks to
  implement, scaffold, or generate service code from a .rdra model; about a [code.rust],
  [code.ts], or [code.go] table of rdra.toml, the codegen --format json contract or a
  slice of it, the obligation ledger, or the conformance or property test; about a Code*
  finding (CodeMissingUseCase, CodeConformance, CodeObligationUnowned); or about code
  that fell behind a changed model.
license: MIT
---

`codegen` prints the model's data layer and use case contracts; you write the service that
stores rows and calls them; `check --code` checks that the service still has what the model
requires, and at `run` that it conforms to the model's traces within their bound (bounded
conformance, not equivalence). `codegen` and `check --code` are experimental, and their
output may change in any release.

## Steps

1. Make the model pass `rdra-ish check model/`. `codegen` refuses a model `check` rejects.
   Run `rdra-ish verify model/` for rules that need two rows.
2. Name the files in `model/rdra.toml`, paths relative to it. `rdra-ish codegen model --init rust`
   (or `ts`, `go`; `--into <dir>` when the service is not above the model) writes a table to
   start from, and prints what to do next:

   ```toml
   [code.rust]
   domain = "../src/domain.rs"
   harness = "../src/domain_harness.rs"
   traces = "../tests/rdra_traces.txt"
   probe = "../tests/rdra_contract.rs"
   skeletons = "../src/service"
   stores = "memory"
   value_tests = true
   ```

   With `skeletons` and `stores` the service layer is generated, and only the open values are left
   to write. For a database set `stores` to `"postgres"` or `"sqlite"`, to `"sqlx"` in async Rust,
   to `"sqlc"` in Go, or to `"reylo"` in TypeScript. When the model has APIs with DTOs, add `dto`. Every key, and the table of a
   service that writes its own stores, are in `references/contracts.md`. When a use case adds to a column
   (`sets(UC, E.col == E.col + 1)`), give the column a `@range` in the model, or
   set its ceiling under `[code.ceilings]`: without either the generated code refuses to go past the
   checked Int range, 5 by default.

3. Run `rdra-ish codegen model --code`. It writes every file the table names and prints
   `wrote <path>` for each. Never edit a generated file; regenerate it. The files of `skeletons`
   that say `Written once` are yours. With `stores = "sqlc"`, run `sqlc generate` in that directory
   whenever `codegen --code` asks for it.
4. Read the generated header: the **obligations** (what `check` assumes and no type
   enforces), the **candidate rules**, and the use cases it printed no function for.
   `rdra-ish codegen model --format json` gives the same contract as data, with the
   events, each use case's actors, `@unique` columns, and each obligation's kind, entity
   and columns for a database mapper. Its `model_hash` names the model it came from.
   `--buc`, `--usecase`, `--entity`, and `--event` slice it to the use cases one part of the
   model needs, checked against the whole model (`references/contracts.md`).
   The model also holds what each use case is to do beyond its contract. Read it with
   `rdra-ish list model --kind <kind> --format json`: `effect` (every write), `event-flow`
   (what raises and starts what), `flow-step` (the order of the work and its exceptions) and
   `value` (the ids behind the labels `condition` and `rule` print); `usecase` and `api` end
   with their actors, permissions and DTOs.
5. Write what the generator left open.
   - With `skeletons` (experimental): fill in the values function of each use case that has a
     file, and the test beside it (`value_tests`), and a store per entity when the table has no `stores`. Call `execute<UseCase>` for the
     others. See "The skeletons" in `references/contracts.md`.
   - Without: implement each `<UseCase>UseCase` and the `ConformancePort`, load rows through
     `fromRow`, call the dispatcher, and store each row in one transaction only where it still is
     what the result expects. See "A use case in the service" there.

   To add a rule on a request that the model cannot state, name its DTO in `validate`
   ("The DTOs of an API" there). In Rust, "Ownership and sharing in Rust" there says where `Arc`, `Box`, `dyn` and `clone`
   belong. Read and write the bodies of the APIs with the DTOs of `dto`, and serve a list screen
   from the generated reads, before you write either by hand.
6. Give each obligation an owner: a line `// rdra: obligation <name> [file]` in the code
   that keeps it, or `<name> = "<file>"` under `[code.obligations]`.
7. Run `rdra-ish check model --code=build`, then `rdra-ish check model --code=run`. Fix
   each finding with `references/code-check.md`. The last line is
   `OK: code: what the model requires, at --code=<level>` or
   `FAIL: code: <n> error(s) at --code=<level>`; paste it as printed. A table with a `pbt`
   key also runs generated cases at two rows per entity after the traces (experimental,
   `references/code-check.md`).
8. Start the service and call its main use cases, as "Run the service" in
   `references/code-check.md` says. Step 7 runs no handler or DTO unless a Rust or TypeScript table names `http_test`
   ("The HTTP check" there), and passes a wrong total in a function
   it names as `not tested:`. Do not report the service done before this step; when you
   cannot start it, say so and name what stayed unchecked.
9. After a model change, run `rdra-ish codegen model --code` again and repeat steps 7 and 8. In
   CI, `rdra-ish check model --code` (`fresh`, no compiler) fails when a generated file is
   stale. The editor's LSP flags a stale file on its table's line of `rdra.toml`, and runs
   no build.

`--code` needs the table:

```text
$ rdra-ish check ../rdra-ish-verify/samples/order.rdra --code
Error: --code needs an rdra.toml with a [code.rust], [code.go] or [code.ts] table; this model has no rdra.toml
```

## References

- `references/contracts.md`: the `[code.<lang>]` keys, the generated shapes per language,
  how a service implements a use case, the JSON contract and its slices, and how to join
  the JSON of `verify`, `states`, and `codegen` with `diagram --event` on one model.
- `references/code-check.md`: the levels of `check --code`, its findings, the obligation
  ledger, and how to run the service after a pass.
- `../rdra-ish-verify/SKILL.md`: verify the model before building on it.
