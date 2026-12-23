---
name: rdra-ish-verify
description: >-
  Verify an RDRA-ish model past what rdra-ish check decides, with rdra-ish verify, its
  z3 proofs, and rdra-ish refines. Use for a temporal property (always, eventually,
  leads_to, stable, unchanged, precedes, can_reach), after(..).assert, a rule over two
  or more rows (.none, .has, .along, @unique), a not decided result, the work budget or
  the memory limit, a counterexample or a counterexample to induction, a .lemma(),
  verify --format json, TLC or export --kind tla, whether check is enough or verify is
  needed, and whether one model refines another (refines, overlays).
license: MIT
---

`verify` answers what `check` cannot at one instance per entity. It is a native checker: it
needs no JVM, and it uses z3 when `z3` is on `PATH`.

## Steps

1. Run `rdra-ish check <model>` first, and fix what it finds: it is the fast loop. Pass the
   model's root directory, not a list of its files.
2. Decide whether `verify` is needed with `references/when-to-use.md`.
3. Run `rdra-ish verify <model>`. With z3 it also proves the state rules for any number of
   rows; without it a `note:` says the proof was skipped. For a second opinion on a result
   that matters, add `--with-tlc` (`tlc` or `tlc2` on `PATH`, or `--tlc-jar <tla2tools.jar>`).
4. Read the run with `references/workflow.md`.
5. Report each failure by the name after its severity (`error[MultiForbidden_Order_0]`)
   with its counterexample. Paste the `bounds:` line, the `result:` line, and the last line
   exactly as printed, in a code block. `result: not decided` is open, not passed: its line
   names what stopped it, and `references/workflow.md` says which setting to raise.

When a tool or a CI job reads the run, add `--format json`. It prints one object on stdout,
also when the verdict exits 1, and keeps the exit code.

A passing run names its bounds first and last. A property its cone leaves `not decided` is
decided by the `RdraSpec_` line that follows, on the whole model:

```text
$ rdra-ish verify samples/order.rdra
bounds: 2 instances per entity, Int 0..5 (TLA+ InstanceCount=2, IntRange=0..5); no state cap per BFS cone, memory 20GiB; entities a check does not read are unbounded
...
proved: Forbidden_Order_0 (for any number of rows, in the whole model)
...
Cone_Forbidden_Order_0 [Forbidden_Order_0, Inv_Order_0, AfterAssert_DeliverOrder_0]: ok (31 states)
Cone_PaidLeadsToShipped [PaidLeadsToShipped]: not decided (31 states, Cone_PaidLeadsToShipped_WF: ok, needs the whole model's WF_vars(Next))
...
RdraSpec_PaidLeadsToShipped [PaidLeadsToShipped]: ok (31 states)
...
result: ok
OK: no errors within 2 instances per entity, Int 0..5; 2 of 2 rules proved for any number of rows, in the whole model
```

| The question | Load |
|---|---|
| Is `check` enough, or do I need `verify`? | `references/when-to-use.md` |
| How do I write a `property`, `after.assert`, quantifier, or `.along` rule? | `references/dsl-surface.md` |
| What does this output mean? Which rules does a guard protect? | `references/workflow.md` |
| How does a script read the verdict and counterexamples? | `references/workflow.md` |
| Does a rule hold for any number of rows? What is this CTI? | `references/prove.md` |
| What do the bounds leave out? Which sample shows X? | `references/limits-and-samples.md` |
| Does a protocol model refine the use-case model it implements? | `references/refines.md` |

`verify` repeats the lifecycle findings of `check` (`Witness_*`, `Deadlock_*`, `Runs_*`,
`Vacuous_*`): read them with `../rdra-ish-buc-analyze/references/state-patterns.md`.

The models under `samples/` ship with the skill, each with its expected result in `// expect`
lines. Run them from the skill's directory, one file at a time: they reuse ids such as
`Order`, so the whole directory fails on duplicate declarations.
