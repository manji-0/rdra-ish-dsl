# A deep embedding of the language in Lean

<!-- derived-from ../theory/semantics.md -->

The Lean proofs under `proofs/lean/` are stated over abstract transition systems and over
models of a cone that the code's sets are read into. That a model of the language denotes
the system they talk about is read from the code, not proved: proofs/lean/README.md says
"Reading the builder itself would need a deep embedding of it". This note plans that
embedding: the language as Lean data, its meaning as a Lean function, and the checks and
theorems that then become possible.

## What it is for

1. **Theorems over every model.** A fact of docs/theory/semantics.md that its prose states
   (a deleted slot stays deleted; an absent slot holds its base values; every value stays in
   its domain) becomes a theorem over the semantics, for every model of the fragment.
2. **A third reading of the definitions.** The builder (`lifecycle/build`) and the semantic
   reference (`semref/`) read D1 to D16 twice in Rust; PR #630 found a fault both shared,
   because the reference restated the builder's rule. A Lean reading, written from
   semantics.md and run on the same models, is checked by Lean's kernel where it is proved
   and shares no Rust code.
3. **The bridge to the abstract theorems.** `Model.lts` is an `LTS`, the structure A8, A15,
   A18 and the rest are stated over, so their hypotheses can later be discharged from the
   syntax of a model instead of being read from the code.

## Fragments, in order

| Fragment | Adds | Definitions | Status |
|---|---|---|---|
| `Core₀` | entities with Enum, Bool, Int and `{null, present}` columns; one action per use case on one entity: `creates`, `updates`, `deletes`, `sets` (value, `present`, `.when`), `transitions` arms, row guards; row rules | D1 to D5, D6 to D8 for one row, D13, D16 for row rules | `proofs/lean/RdraIsh/Deep/` |
| `Core₁` | `relate` keys of shape N:1, 1:N, 1:1: owners, their start, the parent a create binds, delete guards, the key rules | D2 owners, D4 clause 3, D7 `Parent`, D8 owner effects, D9, D16 key rules | `proofs/lean/RdraIsh/Deep/`; `dangling_holds` |
| `Core₂` | conditions on other rows: parents, children, free rows; quantifiers `.has`, `.none`, `.at_most`, `.at_least`, `.exactly` and the quantifier rules | D5 quantifiers, D6 "Conditions as guards", D16 `Quantifier_*` | `proofs/lean/RdraIsh/Deep/`; `explore_sound` |
| `Core₃` | variations and `chooses`, copies from the step's row and its parent | D4 clause 2, D8 copies and choices | `proofs/lean/RdraIsh/Deep/` |
| `Core₄` | use cases over two entities one key joins: two rows a step binds, the child created under or moved to the parent it writes | D6 groups, D7, D8 owner effects | `proofs/lean/RdraIsh/Deep/`; `dangling_holds` with `NoSwap` |
| `Core₅` | split use cases and run marks, each step on one entity | D10 | `proofs/lean/RdraIsh/Deep/`; every theorem carried through `State.SameShape` |
| `Core₆` | events and counted triggers, `drives`, the clock, split steps over two entities | D11, D12 | next |
| Temporal | `always`, `eventually`, `leads_to`, `can_reach`, `stable`, `unchanged`, `precedes`, fairness, verdicts | D19 to D23 | over `Behaviour.lean` and `Fairness.lean` |

Each fragment keeps the shapes of `semref/interp.rs::RefModel` where it has them, so that a
model can be carried from Rust to Lean without a second reading of the `SemanticModel`.

## Checking the Rust code against it

The next step is an executable, as `syntax-check` is one: Rust writes each model of
the corpus and the samples that is in the fragment as JSON (the reference's `RefModel`,
which `semref` already reads from the `SemanticModel`), together with the graph the native
checker explores; the Lean executable reads both, explores the model with `Model.explore`,
and compares states, edges and violated rules by names. It would hold the builder and the
reference to a third, independent reading on every model CI runs, as `certify` holds the
builder to the reference today.

## What the deep embedding found

- **A use case that creates a child while it deletes the child's parent breaks
  `DanglingKey_*`.** D9's guard reads the pre-state, where the new child is absent, so the
  delete passes and the child is left naming a deleted parent. The Rust tool reports the same
  counterexample (`Deep.ExampleTwo.swap_violated`); `dangling_holds` holds for every model
  without such a use case (`NoSwap`). The language could reject the pair outright, as it
  rejects other conflicting effects; that is a decision for the language, not a fault of the
  checker.

## Theorems to come

- **Domains.** Every reachable value lies in its column's domain (D2), given a model whose
  literals do: the semantic counterpart of N2's "no value wraps".
- **Exploration, the other half.** `explore_sound` proves the search returns only reachable
  states; that enough fuel returns all of them would make a "holds" computed by it the
  semantics' too.
- **Cones from syntax.** A cone closed under the reads of its actions (D15) reaches the
  projection of the whole system's states (A1), proved over the deep model instead of over
  read and write sets taken from the code.

## Decisions

- **No Mathlib**, as the rest of the project: core Lean, `List`-based states, functions that
  run.
- **Indices, not names**, for entities and columns, as `RefModel` does; names stay for
  printing and comparing.
- **Initial states as a list.** D4 lets owners range (and, later, variation columns), so
  `Model.inits` lists the product of the choices; in `Core₀` it has one element.
- **A copy from the row itself reads the row as the step starts it** (base values for a
  created row). D8 says "after the step" for a created row; the two differ only when the step
  also writes the source column, which `Core₃`'s examples do not.
- **A run mark changes nothing else.** A split step sets the run marks of the rows it binds and
  leaves their existence, values and owners alone, so every theorem over those carries from a
  single-row step to a split step (`State.SameShape`, `Step1`).
- **Owners as one choice per key.** A created child's owners are a pick of `cartesian` over
  its keys, a present parent slot on a mandatory key and `none` on an optional one, so each
  key's owner is read off its position (`Act.owner_of_create`).
- **`decide`, not `native_decide`,** for the example's figures, so that they rest on Lean's
  standard axioms only and `scripts/check-lean-proofs.sh` accepts them.
