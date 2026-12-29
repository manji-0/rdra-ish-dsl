# Conformance traces that cover every pattern

<!-- derived-from ../codegen.md#the-conformance-port-harness-and-traces -->
<!-- constrained-by ./algebraic-codegen.md#the-conformance-harness -->
<!-- constrained-by ./code-check.md -->

Status: implemented. `crates/rdra-ish-core/src/lifecycle/patterns.rs` finds the patterns and
the walk; `crates/rdra-ish-emit/src/codegen/conformance/mod.rs` writes the walk as traces.

## The problem

The traces came from one BFS of the whole system, and a walk that took every edge of it. The
states of the whole system are the product of what its use cases read, so the BFS of
clinic-ops, patent-ops, food-permit-ops and oidc-auth stopped at its cap of 65,536 states. A
stopped BFS tried no refused call on an existing row and never ran the use cases past the cap
(22 of them on clinic-ops). The file still held millions of calls, most of which differed only
in rows the call does not touch.

## What is covered

A **pattern** of a use case's action is:

- its binding: which row each parameter names;
- the values, before the call, of the **footprint**: every cell a step of the action at that
  binding reads or writes;
- the values the step leaves in the cells it writes, or that the model refuses the call.

Two states that agree on the footprint run the action alike, so one of them stands for both.
The traces run every pattern the model has at the traces' bound, and try every refused one.

The footprint also holds what the generated code reads and the model does not: the state column
of a row that picks which function runs. For example, a use case that creates a row under a
parent in any state has one function per state of the parent. The model does not read the
parent's state there, and a service can still get one of those functions wrong.

Around the patterns, the traces vary what a call should not depend on:

- **Other columns of the rows the call binds.** The traces run the action over each value of
  each such column once. They do not run it over the combinations of those values.
- **The other rows.** After the patterns, more traces walk the whole system. Each step takes
  the use case that meets the most values it has not run beside yet, in any cell. A fixed
  seed breaks ties, so the file is the same on every run. These traces end after 16,384 calls
  or after 32 traces in a row that meet nothing new.

## How it is found

1. **One cone per action.** The cone of an action holds its footprint's columns, the columns of
   the rows it binds, everything that decides them, and every action that writes one of them.
   The reachable states of a cone are the projection of the whole system's (claim A1 of
   [the theory notes](../theory/claims.md)), so the cone has every pattern of the action, and
   no other. Actions with the same cone share it.
2. **Each cone is explored on its own**, to at most `--conformance-states` states.
3. **One walk of the whole system** covers the patterns of all cones. At each point it takes
   the shortest path, in any cone, to a call whose pattern is not covered yet. A cone only says
   where to go: each step is a move of the whole system, and one step can cover patterns of
   several cones. When no cone can reach more from where the walk stands, a new trace starts.
4. **The result is checked.** Each pattern is counted again from the whole system's states the
   walk passed. If a pattern is missing, or a cone has a move the whole system lacks, `codegen`
   fails with an error in place of a file with a gap.

When a cone stops at the cap, the patterns found in it are still run. Its refused calls on
existing rows are not tried, because a state past the cap can have the move. The coverage
statement and the `CodeCoverageIncomplete` warning name its use cases.

## Measurements

`codegen --lang rust --conformance`, release build, on a 4-core cloud container. Before is
`af6ad844`, at its cap of 65,536 states.

| Sample | Time before | Time | Calls before | Calls | File before | File | Largest cone |
|---|---|---|---|---|---|---|---|
| ec-site | 0.06 s | 0.03 s | 430 | 419 | 62 KB | 53 KB | 18 |
| microblog-oidc | 0.12 s | 0.10 s | 17,592 | 1,515 | 1.8 MB | 213 KB | 1,201 |
| insurance-claim-ops | 3.9 s | 0.5 s | 888,478 | 2,910 | 112 MB | 715 KB | 9,010 |
| food-permit-ops | 2.9 s | 0.4 s | 1,160,760, stopped | 2,731 | 71 MB | 686 KB | 20,778 |
| oidc-auth | 3.3 s | 2.7 s | 705,529, stopped | 9,807 | 79 MB | 4.3 MB | 60,547 |
| patent-ops | 3.4 s | 0.2 s | 2,294,240, stopped | 4,155 | 155 MB | 597 KB | 11,821 |
| clinic-ops | 9.1 s | 0.8 s | 1,617,138, stopped | 7,095 | 237 MB | 3.7 MB | 6,416 |

No cone stops at the default cap of 262,144 states, so every sample now has all its patterns
and refusals.

A model of an ordinary shop does stop there. One with six entities (a ticket type with a price and a stock, an
order with a total, a line with a quantity, a unit price and an amount) had 39,154 traces, 38,448 of
which ran one use case over other combinations of the numbers, in a file of 23 MB. `codegen` took 68 s, and the
run over PostgreSQL 1,090 s, with 4 of its refusals. So where a cone stops, the traces take
the largest `Int` range at which none does, every use case the stopped search had reached still runs, and which goes one past each number the model writes. At `0..1` that model has 83 patterns
run and 264 refused, in 155 KB. `codegen` takes 5 s, and all of `check --code=run` 16 s, on an 18-core Mac.

## What is given up

The old traces met more combinations of a call and a row it does not touch. A bug that shows
only for one such combination can now pass. Counted as pairs of a use case and one value of any
cell when it runs, the new traces keep this share of the pairs the old ones held:

| Sample | Pairs kept | Pairs only the new traces hold |
|---|---|---|
| ec-site | 99% | 0 |
| microblog-oidc | 99% | 0 |
| oidc-auth | 99% | 2,777 |
| clinic-ops | 92% | 4,307 |
| food-permit-ops | 86% | 832 |
| insurance-claim-ops | 77% | 0 |
| patent-ops | 75% | 0 |

The assumption H2 of the coverage statement says so: what a call does depends on the cells the
model has it read and write. The [property test](./pbt-conformance.md) runs calls among other
rows, at two rows per entity.

The bound is still one row created per entity. At two rows, cones of 6 of the 8 domain samples
passed 300,000 states in the prototype, so a second row per entity needs a further reduction,
such as the row symmetry `verify` uses.

## Tests

- `lifecycle/tests/patterns.rs` compares the patterns of the cones with those of the whole
  system on every sample and engine corpus case small enough to explore whole, and shows that a
  planted fault in the cones and one in the walk are found.
- `codegen_conformance.rs`, `codegen_adapter.rs` and `codegen_code_build*.rs` run services with
  planted faults against the traces, in Rust, Go and TypeScript.
