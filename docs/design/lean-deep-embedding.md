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
| `Core₅` | split use cases and run marks, each step on one entity that no other step writes | D10 | `proofs/lean/RdraIsh/Deep/`; every theorem carried through `State.SameShape` |
| `After` | `after(UC).assert`: on a row the use case's last step binds, on the row a guard's `.along` path joins to one (existentially, in the state after the step), or on every present row | D6 `.along`, D17 | `proofs/lean/RdraIsh/Deep/`; `guard_protects_after` |
| Path guards | guards along `.along` paths of any length, plain or ending in a brace `.along(A, B, {C, D})`: `Model.paths`, each a list of nodes (a row the step binds, the other row's parent among them, or a witness, its atoms, and the earlier node it hangs off with the hop's key), read by `State.nodesHold`; `Model.succ` keeps a step of `Model.succBase` and `Model.succBound` when its action's paths hold (`Model.pathsOk`). A write's `.when` along a path is a read `At.along i` of a path marked `onWrite`. The local-check fragments `Core₀` to `Coreₛ` require `Model.pathFree`, so their theorems read `succBase` (`Model.succ_pathFree`) | D6 `.along`, D8 | `proofs/lean/RdraIsh/Deep/`; `nodesHold_brace`, `sibling_chain`, `nodesHold_key`, `Model.readHolds_along`, `Model.pathBound_otherParent`, `Model.mem_succ_otherBinds` |
| `Core₆` | events and counted triggers, `drives`, the clock, split steps over two entities | D11, D12 | next |
| Temporal | `always`, `eventually`, `leads_to`, `can_reach`, `stable`, `unchanged`, `precedes`, `.present()`, `.along` links: `Model.props`, their meaning per binding over any transition system of deep states (`Property.HoldsAt`, the liveness forms under `WF_vars(Next)`), and their decision on an explored graph (`Property.decide`, `GraphCheck.lean`) | D19 to D22 | `proofs/lean/RdraIsh/Deep/Temporal.lean`; `Property.decide_sound`, `Model.prop_sound`. `.fair` (`Fair_P`, D20) is not modelled |

Each fragment keeps the shapes of `semref/interp.rs::RefModel` where it has them, so that a
model can be carried from Rust to Lean without a second reading of the `SemanticModel`.

## Comparing with the Rust builder

`lake exe deep-check` (`proofs/lean/DeepCheckMain.lean`) holds the builder to the deep
semantics, as `syntax-check` holds it to the slot syntax. The ignored Rust test
`dump_deep_models` (`lifecycle/tests/reference/deep.rs`) writes one JSON line per model and
bound: the model as a `Deep.Model` (`semref/interp/deep.rs::RefModel::to_deep_json`, from the
reference's `RefModel`, so the `SemanticModel` is not read a second time), and the builder's
whole run decoded to deep states through the decoder `certify` uses
(`refcheck.rs::TransitionSystem::decoded_run`): initial states, reachable states, labelled
edges, and violated rules and `after` assertions. The rules the keys add are not written;
Lean derives them (`Model.keyRules`). For each line the checker computes `Model.inits`, the
states and edges a search by `Model.succ` reaches, the rules `Model.ruleHolds` finds broken,
and the `after` assertions some step of their use case's last action breaks
(`Model.afterBroken`, `Model.afterHolds`), and requires each to equal the builder's.
`scripts/check-lean-deep.sh` runs both, then plants four faults in copies of the dump's
lines (an initial state dropped, a reached state's value changed, an edge relabelled, a
violated rule left out, a property the engine finds holding reported broken) and requires
each to be reported, and later plants in the built
systems for the local checks; then it negates the atoms of the row a guard's path joins in
`after` assertions the builder never breaks, and requires every such line to be reported as
violated, and breaks the paths' readings (below). It reads the dump once and writes, per
plant, only the lines it changed. CI runs it after `check-lean-syntax.sh`.

The models are every corpus case and formal-verification sample in the reference's subset,
at one and two slots and `Int 0..5` and two slots and `Int 0..2` (up to three numbers more
where the model has a constant past those, since a column of the Lean model holds `0..intMax`
alone; a model with one further out is left out), and 100 seeds each of the
reference harness's random models: plain, keyed (keys and quantifiers), variant (variation
columns and `chooses`), copy (copies from the row, its parent or the other row), split (a
use case split into two steps, D10), keyed split (a keyed model whose guards read the parent,
a child or the unjoined entity), split3 (a use case split into three steps), guarded split (a
guard on the first step of a split use case) and per (`@per` entities), 300 seeds of after models (`gen::after_model`: an
`after` assertion on the row a guard's `.along` path joins, D17), and 200 seeds of path models
(`gen::path_model`: a guard along a walk of two to four entities of a tree of keys, at times
ending in a brace of two or three siblings, at times comparing an entity off the path, some
with an `after` read along it; at times a use case that creates `D` and creates or updates its
parent `A` beside it, on a path through `A`'s parent; at times a write whose `.when` reads
along a walk, at times with no guard of the use case), and 100 seeds of property models
(`gen::prop_model`, below): 1,700 models, 430,866 states and 2,750,126 edges on 2026-12-31,
263 of them with an `after` read along a guard's path and 21 of
those broken, 213 with a guard path of two hops or more and 83 with a branching one, 55 with a
path through the other row's parent (29 of them on an `.optional()` key of a created other
row) and 82 with a write's `.when` along a path, about twenty-five seconds in Lean.
`dump_deep_models` asserts floors of 100, 40, 30, 15 and 50 for the last five.

**Temporal properties.** Each line's model carries its temporal properties (`Model.props`,
written by `RefModel::to_deep_json` from each property as the model states it, apart from the
build: its binders the entities of its scope, of its `.along` path and of its operands, one per
entity; its link an owner equality per hop of the path; each atom on its entity's binder; a
property with a comparison of two entities' columns is left out), and the engine's verdicts on
them (`propHolds`, `propBroken`): `always`, `stable`, `unchanged` and `precedes` as `verify`
decides them on their cones (`TransitionSystem::decide_property`), `eventually` and `leads_to`
by `decide_liveness` under `WF_vars(Next)` alone with every `.fair` dropped, and `can_reach` by
`reach_failure`. `deep-check` builds the graph of `Model.lts` (`Model.graph`), checks it is the
system's (`Graph.ok`: its initial states `Model.inits` and each state's successors
`Model.succ`, in order), decides each property on it (`Property.decide`), and requires the two
lists to be the engine's. By `Model.prop_sound` each property Lean finds holding holds of the
model's transition system at every binding, so an agreement is a check of the engine's verdict
and of its reading of the property's bindings (semantics.md, "Temporal properties", and D21) against a proved one. Besides the
corpus's properties, 100 seeds of `gen::prop_model` (a keyed model with one to four properties
of random forms over one entity, or over the parent and the child, linked by `.along(B, A)` or
not, with `.present()` at times) give properties of every form; `dump_deep_models` asserts at
least 100 holding, 100 broken and 20 of each form. On 2026-12-03: 1,678 models, 450 properties
in 211 of them, 269 holding and 181 broken (66 `always`, 69 `eventually`, 124 `leads_to`, 53
`stable`, 43 `unchanged`, 54 `precedes`, 41 `can_reach`; 39 with an `.along` link), no line
differs, and the properties add under a second to the twenty-five. Four plants hold it: a
holding property reported broken (the one-line plant above), and, on every line where each
applies, a property's link dropped (6 of 31 lines differ), an atom read on another binder's row
(10 of 35) and `.present()` flipped on a goal (7 of 134), the engine's verdicts kept; the script
requires at least three lines of each to differ.
`RDRA_LEAN_DEEP_SEEDS=<n>` draws more by hand. Outside the
comparison: a copy into or from the other row of a two-entity step, a split step that writes
two entities (Lean has no form for either), `invokes`, and what the reference refuses.

The guards' paths are `Model.paths`, apart from the action they guard, so that no existing
constructor changes: a path guard is a list of nodes, each a row the step binds (the step's
row, the other row, the parent the step's row names, or the parent the other row names,
`Bound.otherParent`) or a witness, some present row of an entity in the state before the step,
with the atoms on it and the earlier node it hangs off by a hop's key. A brace hangs each sibling off the entity before it, so the list is a tree, and
an entity the body compares off the path hangs off none. `State.nodesHold` reads it as some
choice of a row per witness, all at once, as `semref/interp.rs::nodes_hold` does; `Model.succ`
keeps the steps of `Model.succBase` whose action's paths hold (`Model.pathsOk`). A parent of a
created row on an `.optional()` key that a path binds is also written as a read of the
parent with no atoms, so that `Act.readsParent` binds it, as D7 does for a parent a guard
reads. The other row's parent is read as the step's row's is, the slot the other row names,
present before the step (`Model.pathBound_otherParent`); a created other row binds it, on an
`.optional()` key too, as D7 binds a parent a guard reads. `Model.succ2` is `Model.succ2R` with
an other row that reads no parent, and `Model.succBound` gives the steps of a use case whose
paths read such a parent with the row linked to it (`Model.otherBinds`); `Model.pathsOk` drops
the steps of `succBase` that leave it unlinked (`Model.othersBound`,
`Model.mem_succ_otherBinds`). A write's `.when` along a path is a path of `Model.paths` marked
`onWrite`, which `Model.pathsOk` skips, read where the choice's guard names it: a read
`At.along i`, read by `Model.readHolds` on the rows the step binds as `pathsOk` reads an
action's path (`Model.readHolds_along`), so a pick whose path fails is dropped, as the
reference drops it (D8). `Model.pathFree` still says the model has no paths, so no read of a
write's path and no node of the other row's parent: `Model.succ_pathFree` shows that then
`succBound` is empty and every step meets `pathsOk`, and the local checks' fragments, which
admit no `At.along` read, keep their proofs. `nodesHold_key` shows a path reads of a row only
its slot, values and owners, not its run marks. A line whose guard reads a path is outside the
local checks of the built system
(`deep-compile-check` counts it apart): every local-check fragment requires
`Model.pathFree`, and the builder compiles the path into witnesses the key links, which the
local checks do not restate. `nodesHold_brace` proves that a path ending in a brace holds
exactly when some choice of rows for the stem, read once, lets every sibling find its own row
hanging off the stem's, and `sibling_chain` that a sibling so read is one hop of the
`State.chain` an `after` assertion reads. The plant after the `after` one moves the hop of a
path's last linked node, a braced sibling first, to a key no row has, on lines whose run has
a step of that action, and requires `deep-check` to report each. Three more break the new
readings on every line where each applies and whose run has a step of the action: the key a
node reads the other row's parent on moved to a key no row has; a created other row's parent
on an `.optional()` key read as any present row of its entity, so that Lean's step leaves the
key unlinked; and a hop of a write's `.when` path moved to a key no row has, on a write whose
one choice that path guards.

## What the deep embedding found

- **`!=` between two columns, and the literal `present`.** The first run of `deep-check`
  differed from the builder on 18 models, from two faults of the Lean definitions, which
  followed semantics.md where it was wrong or silent: D5 said `==` and `!=` between two
  columns hold only when both are non-null, so `qty != lim` failed on two null columns, where
  the language reference and the Rust code (corpus case `safety_null_columns_ne`, #355) make
  `!=` the negation of `==`; and `col == present`, which asks whether a column of any type is
  non-null, matched only a `{null, present}` column. Both are fixed in `Deep/Semantics.lean`
  (`cmpCols`, `eqLit`) and the D5 wording in semantics.md.

- **A use case that creates a child while it deletes the child's parent breaks
  `DanglingKey_*`.** D9's guard reads the pre-state, where the new child is absent, so the
  delete passes and the child is left naming a deleted parent. The Rust tool reports the same
  counterexample (`Deep.ExampleTwo.swap_violated`); `dangling_holds` holds for every model
  without such a use case (`NoSwap`). The language could reject the pair outright, as it
  rejects other conflicting effects; that is a decision for the language, not a fault of the
  checker.

- **`u == present` on a `@null` variation column was false in the build.** A variation's
  domain had no null then, `@null` or not, so the comparison held on every row; the build's
  `eq_atom` had no arm for a non-null domain and read it as false. Found by the reference's
  random variant models once the reference read variations; fixed in
  `build/preds/atoms.rs::eq_atom`. The same models found that the build names a variation
  column through a `chooses` only when a value is guarded, as D2 says. D2 now gives a
  `@null` variation column a null, as it gives a `@null` Enum column one: without it a
  `sets(.., u == null)` left the column at a value.

- **A created child's optional parent that the step reads, and a copy from a created row.**
  A run of the comparison at 1,000 seeds per generator (`RDRA_LEAN_DEEP_SEEDS=1000`, 4,066
  models) found two more faults of the Lean definitions. A create on an `.optional()` key whose
  guard, choice guard or copy reads the parent binds that parent and links the new row to it
  (D7 `Parent`, as the build and the reference read it); Lean left the owner unlinked, so the
  step never ran (`Act.readsParent`, `Act.ownerChoices`). And a created row's copy from
  itself reads the row after the step (D8); Lean read it as the step started, and kept a
  copied value outside the column's domain (`Write.ownCopy`, `Act.post`). With both fixed the
  4,066 models agree.

- **A created row's optional parent that only a `.when` path reads.** The build linked a
  created row to the parent on an `.optional()` key only when a guard of the use case read
  it (`links.rs::owner_bindings`), not when a `.when` guard of one of its writes did, as D7
  `Parent` ("a condition atom on a parent") and the reference read it; a write whose one
  choice such a path guards then never ran. The builder-vs-reference comparison found it once
  `gen::path_model` drew writes along paths in use cases with no guard of their own; the build
  now reads the writes' `.when` bodies too (`a_when_along_a_path_binds_a_created_rows_optional_parent`).

- **A hop over the key between a step's two rows bound a parent in the reference.** A path
  from a created row to the other row the step writes, its parent on the key between them,
  made the reference bind that parent as it binds one a path reads: any present row, so a step
  that creates both rows had no successor when none was present, where the build has one. The
  builder-vs-reference comparison found it once `gen::path_model` drew two-entity steps along
  a path; the reference now leaves the key to the link (`semref/interp.rs`, `along`), as D7
  does.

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
