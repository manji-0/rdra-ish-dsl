---
name: rdra-ish-buc-update
description: >-
  Change a BUC (business use case) an RDRA-ish model already holds: add, modify, or
  remove its use cases, performers, screens, API calls, events, state transitions, or
  rules without breaking the rest. Use when a request changes behavior that is already
  in a buc/*.rdra file. For a BUC no file holds yet, use rdra-ish-buc-create.
license: MIT
---

Keep the BUC at its stage. When it is a skeleton, ask for the next stage's facts instead of
adding columns, APIs, or rules. Skill `rdra-ish-write` holds the stage table, the step files,
and the syntax.

## Steps

1. Read `buc/buc_<name>.rdra` and the shared files it imports: its use cases and
   performers (direct, or through `performs(Actor, Buc)`), entities, screens, events, and
   whether `shared/` is split.
2. Run `rdra-ish check src/` before editing and keep its findings, so you know which ones
   the change adds.
3. Run `rdra-ish next src/ --buc <BucId> --format json`. Its `next.asks` and `next.gaps`
   name what the next stage needs; add no more than one stage unless the user gave the
   facts. Ask for the missing ones as "Asking" in `../rdra-ish-write/SKILL.md` says.
4. Place each new declaration with `../rdra-ish-write/references/layout.md`, and write it
   as the step file of its stage shows (`../rdra-ish-write/references/`). Do not remove or
   rename a predicate unless the request deletes that behavior.
5. Run `rdra-ish check src/`, `rdra-ish lint src/ --format table`, and
   `rdra-ish fmt --check src/`. A new `error[...]` or `warning[...]` comes from the change,
   so fix it. Paste the `bounds:` line and the last line of each `check` or `verify` run
   exactly as printed, in a code block (for `verify`, also `result:`).

## Adding a use case

```rdra
usecase ChangeAddress "Change Delivery Address"

contains(BucOrder, ChangeAddress)
performs(Customer, ChangeAddress)
updates(ChangeAddress, Order)
displays(ChangeAddress, OrderScreen)
```

If the BUC has `performs(Actor, Buc)`, that actor now performs the new use case and needs
its permissions. When that is wrong, move the actor to `performs` on the use cases it runs.

## Removing a use case

1. Delete the `usecase` and every predicate that names it: `contains`, `performs`, CRUD,
   `displays`, `navigates(...).via`, `invokes`, `raises`, `triggers`, `transitions`,
   `sets`, `applies_to`, `after`, `compensates`, `covers`.
2. Remove an `import` whose last use you deleted.
3. Run `check`. A state only that use case entered, which another arm still leaves, now
   fails as `Witness_*`.

## After the change

- Each new use case belongs to a BUC and has a performer, or an event or timer starts it.
- Each changing column has a `transitions` arm or a `sets`.
- A use case that writes two entities related only through a third also writes the one
  between, or `check` warns `UnjoinedWrite_<UC>_<A>_<B>`.
- For a review of the whole BUC, use skill `rdra-ish-review`.

## References

- `../rdra-ish-write/SKILL.md`: the stage table and the step files.
- `../rdra-ish-write/references/layout.md`: where each declaration goes.
- `../rdra-ish-write/references/syntax.md`: predicate signatures and common mistakes.
