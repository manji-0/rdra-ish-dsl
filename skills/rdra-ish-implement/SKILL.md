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
   (or `ts`, `go`) writes a table to start from, with `skeletons` (step 5). Only `domain` is required.
   `probe` and `service` enable `build`; `traces` adds the conformance test that `run`
   runs (in Rust it also needs `new`). Go, TypeScript, and every key are in
   `references/contracts.md`. When a use case adds to a column
   (`sets(UC, E.col == E.col + 1)`), also set its ceiling under `[code.ceilings]`: without
   one the generated code refuses to go past the checked Int range, 5 by default.

   ```toml
   [model]
   name = "shop"

   [code.rust]
   domain = "../svc/src/domain.rs"
   traces = "../svc/tests/traces.txt"
   probe = "../svc/tests/rdra_contract.rs"
   service = "svc::service::Service"
   module = "svc::domain"
   new = "svc::service::Service::new()"
   ```

3. Run `rdra-ish codegen model --code`. It writes every file the table names and prints
   `wrote <path>` for each. Never edit a generated file; regenerate it.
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
5. Write the service against the contracts (`references/contracts.md`): implement each
   `<UseCase>UseCase` and the `ConformancePort`, load rows through `fromRow`, call the
   dispatcher, and store each row in one transaction only where it still is what the
   result expects. In Rust, its "Ownership and sharing in Rust" says where `Arc`, `Box`,
   `dyn` and `clone` belong. With `skeletons = "<dir>"` in the table (experimental), the
   generated code does the loading and storing, and you fill in one store per entity and the
   open values per use case, in files `codegen --code` writes once
   (`references/contracts.md`).
6. Give each obligation an owner: a line `// rdra: obligation <name> [file]` in the code
   that keeps it, or `<name> = "<file>"` under `[code.obligations]`.
7. Run `rdra-ish check model --code=build`, then `rdra-ish check model --code=run`. Fix
   each finding with `references/code-check.md`. The last line is
   `OK: code: what the model requires, at --code=<level>` or
   `FAIL: code: <n> error(s) at --code=<level>`; paste it as printed. A table with a `pbt`
   key also runs generated cases at two rows per entity after the traces (experimental,
   `references/code-check.md`).
8. After a model change, run `rdra-ish codegen model --code` again and repeat step 7. In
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
- `references/code-check.md`: the levels of `check --code`, its findings, and the
  obligation ledger.
- `../rdra-ish-verify/SKILL.md`: verify the model before building on it.
