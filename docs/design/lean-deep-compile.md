# Holding the built system to the deep semantics, model by model

<!-- derived-from ./lean-deep-embedding.md -->

The deep embedding (`proofs/lean/RdraIsh/Deep/`, [lean-deep-embedding.md](./lean-deep-embedding.md))
gives every model of its fragment a transition system, `Model.lts`. `deep-check` compares the
builder's run with it on the corpus and on random models: states and edges, enumerated, at the
bounds the comparison picks. This note is about the next step: holding the built system to
`Model.lts` without enumerating states, so that a model that passes is held to its semantics at
every number of slots.

## The chain

```
model ──(build_model, TransitionSystem::build)──▶ built system (lifecycle/types.rs)
  │                                                     │ ts_dump.rs, lossless
  │ RefModel::to_deep_json                              ▼
  ▼                                               Built.TS  ──(Built.TS.succ: a model of the explorer's step)
Deep.Model ──(Model.lts)                                │
         └──────────── Local.check ─────────────────────┘
```

- `lifecycle/ts_dump.rs` writes the built system as data, losing nothing its step reads: each
  var's kind, domain, base and start, and each action's params, guards and effects.
- `Deep/Built.lean` models that data and the step the native explorer takes
  (`explore/moves.rs::each_successor`, `candidate_slots`, `bindings`; `expr.rs::eval`,
  `compare`): bindings by role, guards on the pre-state and the successor, the effects but the
  choices in order, the deletes after them, and one successor per pick of the choices.
- `Deep/Local.lean::check` holds `Built.TS` to `Deep.Model` (below).

## Why not compile and compare

The first plan compiled a model to the built syntax in Lean and compared the result with the
builder's output word for word. The builder rewrites as it builds: `c not in (v1, v0)` on a
two-value Enum is `ff`, an arm's guard is `Or([c == v1])`, a choice's `.when` is a guard of the
action that reads the successor. A compiler that matched would have to repeat every rewrite, and
would change with each. So the check compares meanings, not text.

## The local check (`Core₀`)

In `Core₀` (no keys, every action on one entity, guards on the step's row, `sets`, `present`
and `transitions` with `.when`), a step reads and writes one row: the slot it binds. `check`
holds:

1. the initial values: the same entities by name (the build orders them by id), the same slots
   and birth, every column's base its var's base, every var starting at base;
2. every built var is an existence or a column of the model;
3. the actions: one built action per model action, by name, each **row-local** (one param of
   the action's entity, of the role its kind binds, guards and effects on that param's slot
   only), and, **on every value of that row**, the built guards and effects leave exactly the
   rows `Act.post` leaves.

Point 3 ranges over the values of one row, not over states: its cost is the product of the
row's column domains at the bound's Int range, whatever the slots per entity.

## What it holds, and on what

The soundness theorem to prove (next PR) is: if `check M T β` holds, then under the encoding
of a deep state as a built one, `Built.TS.inits T` are the encoded `Model.inits M β`, and from
every reachable state the successors of `Built.TS.succ` are the encoded successors of
`Model.succ`. With the encoding injective on reachable states, the built system's reachable
graph is the model's, at every number of slots and the bound's Int range.

It rests on one link the Lean side does not prove: that `Built.TS.succ` is the explorer's step.
`deep-compile-check` tests that link on every dumped system: it explores each `Built.TS` with
`Built.TS.succ` and requires the builder's own run's state and edge counts. On 2026-11-29 all
700 systems of the dump agreed (after one fault of the model was fixed: an `Identity` start of an
optional owner holds slot `k` as `k + 1`), and 220 of them, the `Core₀` ones, pass the local
check.

`scripts/check-lean-deep.sh` runs both on the dump `deep-check` reads, and plants a dropped
write in one built system of `Core₀`, which the local check must report.

## Next

1. The soundness theorem for `Core₀`: the eval and the effects of a row-local action read and
   write only its slot (by induction on the predicate and the effect list), the bindings by role
   are `Act.slots` under the encoding, and the agreement on every row value lifts to every state.
2. `Core₁`: keys. A step reads the parent its row names (a guard, D7's binding, D9's delete
   guard over the children); the check ranges over the values of the row and of the rows it
   binds or counts.
3. Quantifiers (`Core₂`) count rows the step does not bind; a check over one row does not reach
   them, and needs a symbolic argument (the quantifier's body, compared on one row, and the
   count lifted by the theorem) rather than enumeration.
