# Semantics and notation

<!-- derived-from ../language-reference.md#entity-state-constraints -->
<!-- derived-from ../state-derivation.md#the-transition-system -->

This document gives the meaning of an rdra-ish model as a finite transition system. It also
gives the meaning of the model's rules and properties on that system, and of every verdict
the tools print. The theme documents listed in the [index](./README.md) state their guarantees
in this notation. The [claims inventory](./claims.md) refers to the definitions by number
(D1, D2, …), and each definition has an anchor of its own (`semantics.md#d1` … `#d25`).
This document describes main at `fe4f154c`.

**What the definitions rest on.** D1 to D13 and D24 define `T_β(M)` from the model's text.
Each clause names the surface construct it gives meaning to (an entity, a column and its
annotations, a `relate`, a `sets`, a `transitions` line, a `chooses`, a `.when`, a
`creates`, a `links`, a copy, a `raises`/`triggers` pair, a `deletes`, a split use case) and
says what that construct contributes to the variables, the initial states, or the steps.
The definitions follow [language-reference.md](../language-reference.md),
[state-derivation.md](../state-derivation.md), and the design notes
[event-order.md](../design/event-order.md) and [counted-events.md](../design/counted-events.md).
Where those notes leave a point open, the definition makes a choice, and a remark under the
definition marks it. No definition is stated in terms of what a function of the code
computes. Code is cited only as a pointer: in **Implemented by** notes, which say where to look, and
beside sentences that say where the build enforces a definition or departs from it. Whether
the code computes `T_β(M)` is a claim with evidence, not a definition: claim
[I1](./claims.md#0-the-build) says that `TransitionSystem::build` returns `T_β(M, σ)`.

The definitions apply to a model `M` that loads and builds at `β` with no diagnostic of
severity error. Examples are `IntLiteralOutOfBounds`, `DomainTooLarge`, `ConflictingEffects`,
`UnboundCopySource`, and `AmbiguousOwnerLink`. The build's diagnostics are
`lifecycle::diag::StateDiag` ([state-derivation.md, "Diagnostics"](../state-derivation.md#diagnostics)
describes them); the errors found while the model loads, such as `ChoosesAndSets`,
`SetsOffsetUnsupported`, `PerEntityMoved` and `PublishedNotInSourceTx`, are
`crates/rdra-ish-core/src/diagnostics.rs::RdraError`. Which models are well-formed is the
language's static semantics. This document does not restate it, and there it relies on those
two lists in the code. For a pair `(M, β)`
with an error, `T_β(M)` is undefined. On an error found while the model loads, `check`, `states`, `verify` and `export` print it and stop before the build. On a build error, `verify` and `export --kind tla` print the error and give no verdict (the other export kinds do not build `T_β(M)`); `check` and `states` print it and still report what they find on the system the build returned, which is no `T_β(M)`; `states` prints an entity's errors under it in its table and on stderr in its csv format, and exits with a failure. `states --screen` and `--screens` print the build's errors on stderr and exit with a failure before they project anything (`cli/src/states.rs::run_screens`). A run under a scope that leaves use cases out sees the errors of the scoped build only, and a run under `--entity` defers an error no selected target's exact cone reads (D24).

A `refines(...)` block contributes nothing to `T_β(M)`: it relates `M` to another model, and
[refinement.md](./refinement.md#the-implementation) gives it its meaning, a projection of
`T_β(M)`'s states onto those of the other model's `T_β'` and a label map, on which `rdra-ish
refines` decides Definition R.

D14 to D23 define the meaning of rules, properties, and verdicts on a transition system
`T`, and D25 that of the deadlock finding. They apply to `T_β(M)` and to every system
derived from it (a cone, a reduced cone, a quotient), and they cite code where a verdict is
printed.

Code is cited by Rust path (`lifecycle::types::Bounds`) or as `file.rs::symbol`, with file
paths relative to `crates/rdra-ish-core/src/lifecycle/` unless they start with `cli/` (`crates/rdra-ish-cli/`) or `core/`
(`crates/rdra-ish-core/src/lifecycle/`), as in the [claims inventory](./claims.md), or are paths from the
repository's root (`crates/`, `proofs/`). **Implemented by**
notes are pointers, not statements.

---

## Notation

<!-- derived-from ../state-derivation.md#variables -->

- `Ent` is the finite set of entities of `M` that the lifecycle holds. An entity
  published with `exposes(System, E).append()` or `.upsert()` is not in `Ent`.
- For a set `X`, `X⊥` is `X ∪ {⊥}`, where `⊥` is the value `null`.
- `[k] = {0, …, k-1}`. Slot `i` of entity `E` prints as `E#(i+1)`.
- A predicate `φ` with free *binders* `x₁ … x_k` over entities `E₁ … E_k` is evaluated
  under a *binding* `b ∈ [n_{E₁}] × … × [n_{E_k}]`. `φ_b(s)` is its value in state `s`.
- `s →_a s'` is a step of action `a`, and `s → s'` is a step of some action. `Reach(T)` is
  the set of states reachable from the initial states of `T`.
- `UC` is a use case of `M`. Its *writes* are the lines naming it as the writer: `creates`,
  `updates`, `deletes`, `sets`, `drives`, `links`, `relinks`, `unlinks`, `transitions`,
  `chooses`, and the CRUD lines of every API an `invokes(UC, Api)` names.
- The *join key* between two entities is the one `relate` between them. When there are
  several, it is the one a `.role(r)` of the line names. Several keys and no `.role` is the
  error `AmbiguousOwnerLink`
  ([Which key a join follows](../language-reference.md#which-key-a-join-follows)).

## Bounds

<!-- derived-from ../state-derivation.md#bounds -->

<a id="d1"></a>**D1 (Bounds).** A bound is `β = (n, m)`. `n : Ent → {1, …, 255}` gives the
slots per entity, and `m ∈ {1, …, 255}` is the top of the integer range `[m+1] = {0, …, m}`.
`--instance-count` sets `n` uniformly, `--instances E=k` overrides one entity, an
`instances` table of `rdra.toml`, under `[check]` for `check` and `states` and under
`[verify]` for `verify` and `export`, gives per-entity counts that `--instances` overrides
(`cli/src/export.rs::model_bounds`), and `--int-range-max` sets `m`. The reports of `check`, `states` and `verify` name `β` on their `bounds:` line; a TLA+
export names it in the module's header.
Defaults are `n ≡ 1`, `m = 5` for `states` and `check`, and `n ≡ 2`, `m = 5` for `verify` and
`export --kind tla`. A pair `(M, β)` is also ill-formed when some variable of D2 would have
more than 256 values: a nullable Int-like column read or written as a number (D2) at `m = 255`, a nullable Enum of 256
values, or an Enum or a variation of 257 (`DomainTooLarge`), when a child whose owner starts by Identity
(D4) has another number of slots than its parent (`IdentityStartSlots`), when a state would pass its packed width (`StateTooWide`), or when an integer the model writes or compares with, a `sets` value, the integer `@default` of a column read or written as a number (D2) or a literal of a predicate, is one no run holds: below 0, past `2^31 - 1`, or, where it is compared with an arithmetic `@derived` column, none that column can be (`IntLiteralOutOfBounds`).

*Implemented by* `lifecycle::types::Bounds` (`instances`, `per_entity`, `int_max`,
`Bounds::STATES`, `Bounds::VERIFY`). Every call that turns the flags into bounds goes
through `cli/src/export.rs::checked_bounds` (for `check`, `states`, `verify`, and `export`).
It rejects `--instance-count 0` and `--int-range-max 0`, as well as values above 255. `Bounds::int_max` is a
public `u8` field, so a library caller could still build at `m = 0`. That bound is outside
D1 and has no meaning here. The domain-size check is `build/vars.rs::Builder::column_var`.

The z3 encoding of `verify --prove` reads neither `n` nor, for most Int terms, `m`
(theme (b)).

## State variables

<!-- derived-from ../state-derivation.md#variables -->

<a id="d2"></a>**D2 (Variables and domains).** `T_β(M)` has one variable per row of the
table below, held per slot of its entity. A variable `v` of entity `E` is therefore `n_E`
state components `v[0] … v[n_E - 1]`. `V` is the set of variables a given system holds.

An Int-like column (Int, Money, Decimal, Date, DateTime) is *read as a number* when any of
the following holds:

- a `sets` writes an integer to it, or adds a constant to it (`sets(UC, E.c == E.c + k)`,
  D8), or writes it a date moved from a column, or reads it as that column (`sets(UC, E.c == F.d + days(n))`);
- it is compared with an integer literal, with `now`, or by an order comparison (`<`, `<=`,
  `>`, `>=`) in a rule, a `@check`, a condition body that `applies_to` or `.when` uses, an
  `after` assertion, or a property (which cannot compare with `now`);
- it is compared by `==` or `!=` with, or copied to or from, another Int-like column in a
  `sets` copy, a rule, a `@check`, a condition, an `after` assertion, or a property.

A comparison of a single-entity rule or a `@check` that a `drives` names reads none of its
columns: it reads its proposition (the `drives` row below).

A column is *named* when any of these, or a `chooses` value with a `.when` guard (which
reads the column on the successor), mentions it. An unguarded `chooses` does not name it: a
variation column only such lines mention is read by nothing, and has no variable.

| Declaration in `M` | Variable | Domain | In `V` when |
|---|---|---|---|
| an entity `E ∈ Ent` | `Exists(E)` | `{absent, present, deleted}` | always |
| a column of type Enum | the column | its declared values, with `⊥` first under `@null` | always |
| a column of type Bool | the column | `{false, true}`; `{⊥, false, true}` under `@null` | always |
| a column of type Int, Money, Decimal, Date, or DateTime | the column | `N_c(m)` (below), or `N_c(m)⊥` under `@null` | it is read as a number |
| a column of such a type under `@null`, not read as a number | the column | `{⊥, present}` | always |
| a String column under `@null` | the column | `{⊥, present}` | always |
| a column typed by a `variation` | the column | the variation's values, with `⊥` first under `@null` | it is named |
| `drives(UC, E.c op r, b)` on a comparison `c op r` | the proposition | `{false, true}` | some `drives` names it |
| a `relate` of shape N:1, 1:N, or 1:1 (its child is the left entity of `N:1` and `1:1` and the right of `1:N`) | the owner of the child | `[n_Parent]`, plus `⊥` under `.optional()` | always |
| a use case split into `k ≥ 2` transaction groups (D10) | the run mark `E._run_UC` | `{none, 1, …, k-1}` | a step before the last writes `E` |
| `creates(UC, C).many()` (D10a) | the run mark `P._run_UC` of the parent `P` the call creates | `{none, 1}` | always |
| a tracked event `Ev` (D11) | the latch `E._raised_Ev` | `{false, true}` | `E` is a mark entity of `Ev` that a handler without `.counted` on its `triggers(Ev, …)` reads |
| `triggers(Ev, UC).counted(k)` (D11) | the counter `E._pending_Ev_UC` | `{0, …, k, over}` | `E` is a mark entity of `Ev` that `UC` reads |
| a predicate reads `now` | `now`, one global component | `[m+1]` | always |

**The numbers of a column.** A copy, a comparison or a sum joins two columns, and a `@derived` column that something
reads is joined to each column of its expression. The columns that joins connect are one group `G`, and
in a refinement a column and the one the block maps it to are joined too ([refinement.md](./refinement.md)). `N_c(m)`, for a
column `c` of `G` read as a number, is `[m+1]` and the *constants* of `G`, which are past `m` and at most `2^31 - 1`:

- the integers from `k - d` to `k + d` for each integer literal `k ≥ m` that a `sets` writes to a column of `G` or a predicate
  compares one, or a total that adds one up, with. `d` is 1 and one more for each pair of columns of `G` that a comparison joins, a column whose
  rows a quantifier compares (`.same`, `.above`, `.below`) being a pair of itself, and the columns of one total
  (the ones it adds up and the one it is compared with) being joined;
- the integer `@default` of each column of `G`;
- for a `@range` of a column of `G` with no integer in `[m+1]`, its two lowest integers and its highest;
- the *worked* numbers of `G`: the numbers past `m` in the sets `W_c`, for the columns `c` of `G` that are read as numbers and not `@derived`, where
  these are at most 64 together.

The sets `W_c` are the least such that: `W_c` holds the integer `@default` of `c`, or without one, where `c` has no `@null`, the lowest
integer from 0 up in its `@range` (0 without a `@range`); it holds each integer literal a `sets` writes to `c`; a copy `c == a` gives `W_c` the numbers of
`W_a`, and an addition or a subtraction (`c == c + k`, `c == a ± b`) its result on each choice of numbers from the sets it reads;
and columns that a refinement maps to each other have one set. A result counts where it is from 0 to `2^31 - 1` and in the `@range` of
`c`. An addition reads no number past `K`, the greatest number of the first three items at `d = 0`, with a literal `m` among them; without a `K` there are no worked numbers. So
a count goes one step past its last constant. A step of a guard, a chosen number and a calculated date give nothing.

Where null, `[m+1]` and the constants of `G` together are more than 256 values, the worked numbers go first; then `d` is 1; then `d` is 0. `core/build/constants.rs` finds them, and the semantic reference on its own (`crates/rdra-ish-core/src/semref/interp.rs::constants`).

A state is an assignment `s` of a domain value to every component. Some columns have no
variable: a String column with no `@null`, a non-null Int-like column not read as a number, a variation column nothing names, a `@derived` column, a foreign-key column (the owner stands for it), and every column of a
published entity. A rule, a condition or a property that compares a String or Int-like
column with no variable is the build error `UnsupportedComparison`, as is one whose two sides
are one column of one row (`build/preds/atoms.rs::Builder::compares_with_itself`), and one that
reads an arithmetic `@derived` column that reads a key, or whose value can pass `2^31 - 1`, or that
holds more than 64 operations, is `DerivedColumnRead`. A rule (`forbidden`, `invariant`,
`required`, `exclusive`), a `holds` or an `after` that reads a published entity does not load
(`PublishedEntityReadByOwner`), a property that reads one is `UnsupportedComparison`, and a copy
from one is `UnboundCopySource`. A
foreign-key column is read through its relate's owner instead: a comparison of it with `null`
or `present` reads whether the owner links it (null exactly where an optional owner is
unlinked), `==` and `!=` between two keys to one parent column, or a key and that column of the
parent, compare the slots they name (an unlinked key equals none), any other comparison is
`UnsupportedComparison`, and `unchanged` of it reads
the owner, so a relink changes it; a key to a parent with no lifecycle state is
`UnsupportedComparison` in all three. `unchanged` of a String or Int-like column with no
variable holds, since no step writes it, except where a `drives` comparison reads the column,
which is `UnsupportedComparison`; `unchanged` of a column of a published entity is
`UnsupportedComparison`, as any property's read of it is; and an `unchanged` of a `@derived` column is
refused when the model loads. A predicate that reads a `@derived` column reads its defining
expression, a formula for a Bool one and a term for a number ([state-derivation.md, "Variables"](../state-derivation.md#variables)).

*Choice.* Two points follow the code (`build/naming.rs::Named` and
`build/vars.rs::Builder::column_var`), because the notes' variable table says only that such a column exists when something
names it. First, which columns are read as a
number. Second, that an Int-like `@null` column not read as a number is `{⊥, present}`. The reference interpreter (`crates/rdra-ish-core/src/semref/`) shares this
reading with the build, so claim I1 has no independent evidence for it.

*Implemented by* `lifecycle::types::VarKind`, `Domain`, `Domain::size`, and
`build/vars.rs`. The byte layout of a state (`TransitionSystem::offsets`, `width`) is not
part of the semantics.

<a id="d3"></a>**D3 (Base value).** Each variable has a base value `base(v)`:

- for a column, its `@default`; else `⊥` under `@null`; else the first declared Enum or
  variation value, `false`, or `0`. On a `{⊥, present}` column, a non-null `@default` or a
  default function (`now()`, `uuid()`) gives `present`. On a number column, a `@default` that
  is no integer (`9.99`, a date) is schema text and gives the unset value. On a number column
  with a `@range` whose integers from 0 up are `l … h` (`h = ∞` where the range is open), and
  `l ≤ m`, `l` stands for the `0`; a use case that creates a row and leaves the column at an `l > 0`
  no `@default` names is the error `StartOutsideRange`;
- for `Exists`, `absent`;
- for a run mark, a latch, and a counter: `none`, `false`, and `0`;
- for a proposition of `drives`, `false`;
- for `now`, `0`;
- for an owner, `⊥` under `.optional()` and parent slot 0 otherwise. D4 overrides it on
  pre-existing children, and D8 sets it when a child is created.

A slot that is `absent` or `deleted` holds the base value in every column. Only an
absent or deleted slot shows a variation column's base: a pre-existing row starts at any value
of its domain (D4), and so does a created row whose use case does not set the column (D8). So
the `@default` never pins a live row (`DefaultOnVariationIgnored`).

*Implemented by* `VarDecl::base`.

## Initial states

<!-- derived-from ../state-derivation.md#variables -->

<a id="d4"></a>**D4 (Initial states).** An entity is *created* when some use case has
`creates(UC, E)`, directly or through an API that `invokes(UC, Api)` names, and
*pre-existing* otherwise. (The build drops a direct `creates` of an entity an invoked API also
writes, claim [I1](./claims.md#0-the-build), open.) `I_β(M)` is the set of states in which every component is at its
base value, except that:

1. every slot of a pre-existing entity is `present`;
2. on a pre-existing slot, every variation column takes any value of its domain, `⊥` under
   `@null` among them, chosen independently per slot (a variation column is an attribute whose
   value an actor chooses:
   [vision.md](../vision.md#the-requirements-layer-conforms-to-rdra-30), and rule 1 of
   [its lifecycle rules](../vision.md#the-lifecycle-layer-has-one-semantics));
3. the owner of a pre-existing child starts by the shape of its `relate`:
   - **Any.** For an N:1 child, the owner takes any parent slot, chosen independently per
     slot, and also `⊥` under `.optional()`.
   - **Identity.** For a key with at most one child per parent (1:1, `0..1:1`) or at least
     one (`1..*:1`, `1..k:1`), slot `i` is owned by parent slot `i`; the child and the parent
     then have the same number of slots (D1, `IdentityStartSlots`).
   - **Base.** The owner of a created entity, and an `.optional()` owner whose parent is
     created, start at base (D3): `⊥` (unlinked) under `.optional()`, and parent slot 0 on a
     mandatory key, which only absent rows hold.

   A mandatory owner of a pre-existing child whose parent is created still starts by Any or
   Identity, under a parent slot that is `absent`. The warning
   `PreExistingChildOfCreatedParent` reports it.

`I_β(M)` is the product of these independent choices. No rule is assumed or checked to hold
in `I` before exploration. An initial state is a reachable state like any other, so a rule
an initial state breaks is violated with a trace of zero steps.

*Implemented by* `TransitionSystem::initial_states` (`explore/moves.rs`), `Birth`, and
`Start::{Any, Identity, Base}`.

<a id="per"></a>**Entities per parent (`@per`).** `entity X "…" @per(P) { … }` is sugar. It
has no meaning of its own: `M` means the model `M'` it expands to, before D2 reads it.

1. `X`'s column `status` gets the value `none "Not issued"` in front of its declared values,
   and `@default(none)`. An `X` that declares no `status` gets
   `status: Enum(none "Not issued", issued "Issued") @default(none)`, after its other columns.
2. `relate(X, P, 1:1)` is added right after the declaration, in its file.

`M` is an error, and so has no `M'`, when it has any of these: a `creates` or `deletes` of
`X`, or a `links`, `relinks` or `unlinks` of `X` on that key; an `updates(N, X)` beside a
`creates(N, Q)` of the same node `N` (the use case or one API) with `Q` a parent of `X`, or
another write of `X` in a use case that creates such a `Q`, in the step of the create or an
earlier one (the update that a `transitions`, `sets`, `chooses` or `drives` effect, a link,
or an invoked API's `updates` implies), which D8 would move to the created `Q`
(`PerEntityMoved`); another `relate` between `X` and `P`; a `status` that is no Enum, lists
`none`, or has `@default` or `@null`; or a `@per` of `X` itself or a chain of `@per` that
closes. So `X` is pre-existing, and D4 starts slot `i`
of `X` present, at `none`, under parent slot `i` (Identity). Nothing
moves a row of `X` out of that: it is never created, deleted or relinked, and an
update keeps its existence and its owner on that key (D8). In every reachable state, then, each parent slot `p` has exactly one
present `X` row that names it, the row of slot `p`: `n_X = n_P`, since another count is the
build error `IdentityStartSlots` (D1). A use case leaves `none` by
a `transitions` arm, which is the `creates` of a row that exists per parent.

*Choice.* The value is `none "Not issued"`, the name and label of the expansion written by
hand (`tests/microblog_protocol_explicit.rdra`), so the sugar builds the system
that form builds.

*Implemented by* `analysis::per` (the expansion and its errors). *Evidence:* the explicit
expansion, written out by hand, builds the same `ts_dump` on random models and on
`samples/microblog-oidc` (`tests/reference/per.rs`); the reference interpreter
checks the start on its own reading of the model (`semref::interp::per_start`); and
`Deep.per_one_child` (`proofs/lean/RdraIsh/Deep/Per.lean`) proves the invariant above over
`Model.lts`, for every model of the expansion's shape that makes none of the writes the errors
above rule out (`Deep.PerKey`).

## Predicates

<!-- derived-from ../language-reference.md#null -->

<a id="d5"></a>**D5 (Predicate evaluation).** A predicate is a comparison expression of the
language ([Comparison expressions in constraints](../language-reference.md#comparison-expressions-in-constraints)),
or a `.has`/`.none`/`.at_least`/`.at_most`/`.exactly` quantifier over related rows, combined
with `not`, `and`, and `or`. It is evaluated in two-valued logic: every predicate is true or
false in every state, and `not`, `and`, and `or` are Boolean.

- An entity alone in a `holds` body is true: it binds a row of the entity, as a comparison of a
  column would, and the step binds only present rows.
- A quantifier over entity `E` ranges over the slots of `E` that are `present`. A count
  compares `|{i ∈ [n_E] : Exists(E)[i] = present ∧ φ(i)}|` with its bound.
- **Totals.** `sum(E.c, φ)` is the integer `Σ c[i]` over `i ∈ [n_E]` with `Exists(E)[i] = present ∧ φ(i)`, and
  `count(E, φ)` the size of that set. `φ` includes the link to the row the rule is about, as for a
  quantifier. Both are 0 over no row and have no bound, whatever the Int range. No `c` holds `⊥`:
  the analysis and the build refuse a nullable column. `a op b` over two totals is `a - b op 0`.
- **Numbers and null.** When either side of a comparison is numeric (a column read as a
  number, an integer literal, or `now`), both sides are read as integers and `⊥` as "no
  number". `⊥` is `==` only to `⊥`, is `!=` to every number, and is never ordered. So when
  `x = ⊥`, `x < 3`, `x >= 1`, and `x == 3` are false and `x != 3` is true. Otherwise the two
  sides compare as values of one domain.
- **Two columns.** `==` between two nullable columns holds only when both are non-null and
  equal, as in SQL, so two `⊥` columns are not equal; `!=` is the negation of `==`, so a `⊥`
  column meets every `!=`. `col == null` holds on `⊥`.
- **Owners.** An owner compared with a row is "linked to that row". An unlinked owner (`⊥`)
  is linked to no row.
- **Sets.** `t in (v₁, …)` is the disjunction of `t == vᵢ`, and `not in` is its negation.

A consequence the reader must keep in mind: `not (x < 3)` is true when `x = ⊥`, so `not`
does not commute with the SQL reading of a comparison. The language reference
([Null](../language-reference.md#null)) gives the full table: every comparison operator with
`⊥` on the left, the right, or both, and under `not`. The lint warning
`negated-order-admits-null` flags `not` over an ordering with a nullable operand in a
`@check` or a `property` (a logical `@derived` also takes `not`, but reads null three-valued,
below), unless the expression names that column's null (claim I2). A logical `@derived` column
is not a predicate under this definition: it reads its comparison as SQL does and is `⊥`
while an operand is `⊥`, under `not` too. An operand that is another logical `@derived`
column is `⊥` exactly where that column's expression is, so a chain of them reads as its
expressions inlined.

An arithmetic `@derived` column is a term: `a + b`, `a - b` or `a * b` over the numbers its
operands hold in the state, and a `@derived` date `d + l` or `d - l` is `d + marks(l)` or `d - marks(l)` (D12), taken in the integers and not in `[m+1]`, and `⊥` where an operand is
`⊥`. The comparisons above read it as any number, so `null` tests on it ask whether an operand is
`⊥`. The build keeps the terms whose value stays within `2^31 - 1` in size at the run's bounds
(`types.rs::Term::span`), since TLC's integers end there, and reports the others.

*Implemented by* `lifecycle::types::Pred`, `TransitionSystem::eval` (`expr.rs`),
`expr.rs::compare`, `expr.rs::calculated` (the arithmetic), `build/preds/mod.rs::columns_cmp` (the two-column rule), and
`build/preds/atoms.rs::lists_whole_domain`; `tests/null_table.rs` computes the
reference's table through them and compares it with the page; `build/preds/checks.rs::passes`
is the `@derived` reading. `lists_whole_domain` folds a set that lists every value of a
finite domain to `true` and never folds an Int set. The fold does not
change a predicate's value under this definition.

## Actions

<!-- derived-from ../state-derivation.md#actions -->

<a id="d6"></a>**D6 (Action).** A use case with no write to an entity of `Ent` has no action. A
use case with such writes has one action per *transaction group* of its writes that holds such a
write. The groups, in order, are:

1. the writes of each invoked API, one group per API whether it writes one entity or
   several, in `invokes` order;
2. the direct writes, split into the groups that `relate` keys connect (the writes of two
   APIs never share a group);
3. each remaining isolated write.

A direct write of an entity that an invoked API writes makes no group of its own: the entity
is in that API's group. A direct `creates` or `deletes` there, where the build departs from D4
and D8, is an open gap of claim [I1](./claims.md#0-the-build). A direct write to a published entity joins the use
case's group when the use case has exactly one; with none or several it would be a group of its
own, and a group of published writes alone, an API's included, is the error
`PublishedNotInSourceTx`. A write through an API stays in that API's group.

An action `a` has:

- parameters `p₁ … p_r`, one per entity its group writes plus the rows it reads (D7);
- guards `G_a`, a conjunction of predicates over the parameters (D7, D8, D9, D10, D11, and
  the guards below);
- effects `F_a` (D8), applied simultaneously to the pre-state.

**Conditions as guards.** `applies_to(Cond, UC)` with a `holds` body guards `UC`'s action,
or the first step of a split use case. `applies_to(Cond, Api)` guards the step that writes
through that API, or the first step when the use case writes nothing through it, in every use case that invokes it. The body's atoms read rows as follows:

- an atom on an entity the step writes reads that parameter, in the pre-state for an
  updated row and in the post-state for a created row; `given(E.c)` reads it in the
  post-state for either, which holds the value a `chooses` gave;
- an atom on a parent the step only reads follows the join key;
- where a `links` or `relinks` of `UC` sets `owner[p] := q`, a join on that key reads `q` for `owner[p]`, as in
  the post-state (`Builder::moved`), also in the body of a `.when`;
- an atom on any other entity reads one existing row per entity, linked to the step's rows
  by a direct `relate` when there is one and independent otherwise. A row that no chain of
  links reaches is the warning `UnjoinedGuardRead`.

With `.along(A, B, …)`, each path entity the step does not bind is such a row, linked by each
hop's join key, except a path entity a quantifier of the body counts and the body does not
compare: it, and the path entities between it and the nearest earlier one the step binds or
the body compares, are bound inside the quantifier (`core/build/preds/guards.rs`;
[state-derivation.md, "Conditions as guards"](../state-derivation.md#actions)). `.has` and `.none` quantify over the related rows present in the pre-state
([state-derivation.md, "Conditions as guards"](../state-derivation.md#actions)). Without
`.along`, a quantifier counts the rows of its entity that the join key links to each row the
body reads or compares, where a key joins the two entities, or every present row when no key
joins any of them. The body reads one row of each entity the step binds, as the atoms above
do: none of a parent the step binds on two keys when no `.role` on the `holds` names one. A
row of the quantifier's entity that the step binds or the body compares is counted too.
After a quantifier over `E`, `.same(c, …)`, `.below(c)` and `.above(c)` read the row `p` of `E` the body
reads, on the post-state where the step creates it. A counted row `r` is then not `p`, and
`c[r] = c[p]`, `c[r] < c[p]` or `c[r] > c[p]` holds in each column named; each is false when either side is
`⊥`. A key column under `.same` compares owners
(`core/build/preds/cross_rules.rs::Builder::peer_values`).
`applies_to(Cond, System)` adds no guard.

*Implemented by* `lifecycle::types::Action` (`ActionOrigin::UseCase`, `Action::guards`,
`Action::effects`), `UsecaseTx::groups` (`crates/rdra-ish-core/src/tx.rs`), and `build/actions.rs`.

<a id="d7"></a>**D7 (Parameters and bindings).** A binding of `a` in `s` maps each parameter
to a slot. The role of a parameter comes from the line that introduces it:

| Line in `M` | Role | Admissible slot |
|---|---|---|
| `creates(UC, E)` | `New` | the lowest slot of `E` whose `Exists` is `absent`; none if there is none |
| `updates`, `deletes`, `sets`, `transitions`, `chooses`, `drives`, `links`/`relinks`/`unlinks` on an `E` the use case does not create | `Existing` | any `present` slot (in a split use case, one whose run mark is `none`, or, where an earlier step of the run wrote a row of `E`, that row, D10) |
| a mandatory `relate` from a created child, a copy source that is the target's parent, a condition atom on the parent of an `.optional()` key of a created child, a `links` or `relinks` to a parent the step does not write and no earlier step of its run wrote | `Parent{key}` | any `present` parent slot, with the guard that the child's owner on `key` names it, or for a created child, that the child is created under it; for a `links` or `relinks`, the slot the step links the child to (D8) |
| a row of `E` that an earlier step of a split use case wrote and this step does not write again (D10) | `Earlier{i}`, `i` the step that wrote the row | the slot whose run mark is the number of the step before this one, present or not |
| the first step of a handler of an event with a candidate that on no candidate has exactly one row that can be the raiser's (D11) | `Triggered` | a `present` slot of a mark entity whose latch or counter admits the handler |

Two keys between one pair of entities give independent parent parameters. A parent the
action also writes is the child's parent only on the join key. On a key from an entity to
itself the written row is the child only: the parent the step binds is another row of the step,
an `Earlier` one, or for `links` and `relinks` the `Parent{key}` parameter, which may range over
the child too. A created row with no such parent is unlinked under `.optional()`, and takes
a `Parent{key}` parameter on a mandatory key. A step that updates a row puts no guard on its self key.

*Choice.* Taking the lowest absent slot for `New` is a canonical choice: slots are created in
index order, and a deleted slot is never reused (`Exists` never leaves `deleted`). The z3
encoding lets a creation take any absent row, which only adds steps
([Remarks](#remarks-on-the-definitions)).

*Implemented by* `ParamRole` and `explore/moves.rs::candidate_slots`.

<a id="d8"></a>**D8 (Effects).** Each construct contributes a guard and an effect on its
parameter `p`, applied to the pre-state `s`:

| Construct in `M` | Guard | Effect |
|---|---|---|
| `creates(UC, E)` | — | `Exists[p] := present`; every column of `p` stays at base unless a line below writes it |
| a variation column of a created row that `UC` does not write | — | one successor per value of the column's domain, `⊥` under `@null` among them (a choice) |
| `deletes(UC, E)` | D9 | `Exists[p] := deleted`; every column and every `drives` proposition of `p` returns to base; `p`'s own owners keep their values, and owners that name `p` keep naming it |
| `sets(UC, E.c == v)`, `v` a value, a number, `true`, `false`, or `null` | — | `c[p] := v` (a number `k` on a nullable column is `k`, not `⊥`) |
| `sets(UC, E.c == present)`, `c` of domain `{⊥, present}` | — | `c[p] := present` |
| `sets(UC, E.c == present)`, `c` a nullable Enum, Bool, or number column | — | one successor per non-null value of `c`'s domain, which for a number column is `N_c(m)` (a choice) |
| `sets(UC, E.c == vᵢ).when(Cᵢ)`, one or more lines for `c` | the step has some successor | one successor per line whose body `Cᵢ` holds, with `c[p] := vᵢ`; the body is read on the post-state for a created row and on the pre-state for an updated row, but for a `given(E.d)`, read on the post-state |
| `sets(UC, E.c == E.c + k)`, `- k` (an addition; `k` an integer literal, so `k ≥ 0`; `c` an Int, Money, or Decimal column with no `@null`, on a row the step does not create; the line takes no `.when`) | `c[p] + k ∈ N_c(m)` for `+ k`, `c[p] - k ∈ N_c(m)` for `- k` | `c[p] := c[p] + k` (or `c[p] - k`); where the result would leave `[m+1]` the guard fails and the step has no successor, never a wrapped or a saturated value |
| `sets(UC, E.c == E.c + F.d)`, `- F.d` (an addition of a column; both columns Int with no `@null`, `F.d` stored or an arithmetic `@derived` one; on a row the step creates `c` has a `@default`) | `F`'s row `q` is found as a copy's; `0 ≤ c[p] + d[q] ≤ m` for `+`, `0 ≤ c[p] - d[q] ≤ m` for `-` | `c[p] := c[p] + d[q]` (or `c[p] - d[q]`), with `c[p]` read before the step, where the slot of a row the step creates holds the base value of `c`, its `@default` (D3), and `d[q]` read as a copy reads it |
| `sets(UC, E.c == A.x + B.y)`, `- B.y` with `A.x` not `E.c` (an addition of two columns; the three Int with no `@null`, the two read stored or arithmetic `@derived` ones) | The rows `q` of `A` and `r` of `B` are found as a copy's; `0 ≤ x[q] + y[r] ≤ m` for `+`, `0 ≤ x[q] - y[r] ≤ m` for `-` | `c[p] := x[q] + y[r]` (or `x[q] - y[r]`), each read as a copy reads it |
| `sets(UC, E.c == F.d)` (copy) | `F`'s row `q` is a parameter of the step, an `Earlier` row, or `p`'s parent on the join key; where `F.d` is an arithmetic `@derived` column, its value is null or in `N_c(m)` | `c[p] := d[q]`, with `d[q]` read before the step for an updated or earlier row and after it for a row the step creates; an arithmetic `@derived` `F.d` has the value of its expression over those reads |
| `sets(UC, E.c == t)`, `t` a date: `now`, `E.c` or `F.d`, or one of them `+ l` or `- l` with `l` a length of time | the marks of `t` (D12) are null or in `[m+1]`; `F`'s row is found as a copy's | `c[p] := ` the marks of `t`: `now`, `c[p]` before the step (`now` where the step creates `p` and `c` has `@default(now())`), or `d[q]` as a copy reads it, `± marks(l)`. A null column gives null. Where nothing reads `c` as a number, `c[p] := present`, or no change for a `c` without `@null`, which is no variable |
| `sets(UC, E.c == tᵢ).when(Cᵢ)`, one or more lines for `c`, at least one `tᵢ` a date | some line whose body `Cᵢ` holds has its value in `c`'s domain | one successor per such value, as for `vᵢ` above |
| a created row with a `@default(now())` on `c`, read as a number, that the step does not write | — | `c[p] := now` |
| `drives(UC, E.c op r, b)` | — | the proposition of `c op r` on `p` becomes `b` |
| a created child under a parent the step binds | — | `owner[p] := q` |
| an existing child the step updates, under a parent the step creates, when no key makes that parent a child of it | `owner[p] = ⊥` under `.optional()` | `owner[p] := q` |
| `links(UC, Child, Parent)` | `owner[p] = ⊥` | `owner[p] := q` |
| `relinks(UC, Child, Parent)` | `owner[p] ≠ ⊥` (none on a mandatory key) | `owner[p] := q` |
| `unlinks(UC, Child, Parent)` | `owner[p] = q` for the parent row the step or an earlier step of its run wrote, else `owner[p] ≠ ⊥` | `owner[p] := ⊥` |
| `transitions(UC, E.c, a -> b)`, one or more arms on `c` | `c[p]` is the source of some arm | one successor per arm whose source is `c[p]`, with `c[p] := b` (a choice when a source has several arms) |
| `transitions(UC, E.c, (a₁, a₂) -> b)` | as one arm per listed source | as one arm per listed source |
| `.when(C)` on an arm | — | the arm's successor is kept only when the body of `C` holds, read as for `sets … .when` |
| `chooses(UC, E.c)` | — | one successor per value of `c`'s domain (D2), `null` among them when `c` is `@null`; `c` is no inline Enum, no foreign key column, and a primary key column only where the use case creates the row |
| `chooses(UC, E.c, v₁, …)` with `.when(Cᵢ)` on values | — | one successor per listed value, a guarded value kept only when its body holds |
| any line above but a literal `sets`, on a number column `c` whose `@range` holds the integers `l … h` from 0 up, `l ≤ m` | `c[p]` is `⊥` or in `l … h` after the step | — (a literal outside the range is the error `ValueOutsideRange`; a range with no integer in `0 … m` guards nothing, `RangeNotExplored`) |
| a variable no line of the step writes | — | unchanged |

The effects other than choices apply together to the pre-state. Then every choice forks the
post-state, and two choices multiply. Arm, value, range, and copy guards filter the forked
successors. `Post_a(s, p)` is the set of successors of `s` under `(a, p)`. It is empty when
a pre-state guard fails or every successor is filtered out. A use case leaves one value per
column. Two unguarded values, a copy beside a value, an addition beside a value, a copy, or
another addition, or a `chooses` beside a `sets` of one column is an error
(`ConflictingEffects`, `ChoosesAndSets`), and so is any step that writes one
`(variable, parameter)` twice. So is a write of a column of a row the step deletes, by a
`transitions` arm, a `sets` of any form, a `chooses` of a column with a variable, or a
`drives` of a comparison on the row (`ConflictingEffects`,
`build/actions.rs::Builder::writes_of_deleted_rows`, and `build/sets.rs::Builder::copy_effects`
for a copy): a delete leaves every column of its row at base. An unguarded `chooses` of a
column nothing reads is not flagged; the column has no variable (D2), so the line writes
nothing. A column some `transitions` line writes takes no copy, and no
`sets` value on a row the step does not create (`DoubleModeledEnum`, an error). Two of
`creates(UC, E)`, `updates(UC, E)` and `deletes(UC, E)` on one `E`, or two such lines of one
API the use case invokes, are `ConflictingEffects`
(`build/actions.rs::Builder::conflicting_writes`): D7 gives `E` one parameter, which cannot be
a new row and an existing one, or a row kept and deleted.

An addition to the column itself reads the value the row holds before the step. On a row the step
creates that is the `@default`, which only `E.c + F.d` and `E.c - F.d` read; a literal added there, a
column with no `@default`, `F.d - E.c`, and a `@derived` column of the created row whose expression reads the column it goes to are the error `OffsetOnCreatedRow`. Every form but the row's own
column plus or minus a literal or an Int column, and an Int column plus or minus another, is an error of the model (`SetsOffsetUnsupported`): a `@null`
column, a write to a `@derived` one, a read of one whose expression reads a nullable column or none, a column that is not Int, Money, or Decimal (a Date or DateTime among them), a literal added
to another column, an operator other than `==`, a `k` too large to hold, or a
`.when` on the line. Its column is read as a number (D2). The
guard is the whole of its bound: an addition whose `k` is larger than `m` never runs, and
`+ 0` has no guard and leaves the state as it is.

*Choice.* The notes do not say how a `.when` arm guard combines with a second write of the
same column in one step. Such a step is an error, so the question does not arise.

*Implemented by* `lifecycle::types::Effect` (`Create`, `Delete`, `Assign`, `Transition`,
`Choose`), `GuardWhy::{ArmCondition, Copy, Link, Room, Floor}`, `build/sets.rs`,
`build/transitions.rs`, `build/actions.rs`, and `explore/moves.rs::each_successor`. An
addition is a `Transition` whose arms are `v -> v + k` over the values of `N_c(m)` whose sum
stays in it, with `k` kept beside them (`offset`), behind the guard `Room` (`+ k`) or `Floor`
(`- k`) (`build/sets.rs::Builder::add_effects`; `tests/offsets.rs`). An addition of a column is a
`Choose` of every number whose successor the guard `GuardWhy::Sum` pins, as a copy's
(`build/sets.rs::Builder::copy_effects`, `types.rs::Sum::pred`). The guard lists the sums of stored
columns as cases. A read of an arithmetic `@derived` column has no such list, so the guard of its copy
or sum is one equation over `Term::Arith` (`Guard::calculated_copy`, `Guard::sum`), and a cone keeps
that copy's guard as it keeps a condition's, since the step stops where the target cannot hold the
number (`tests/derived_sets.rs`).

<a id="d9"></a>**D9 (Delete guards).** For each `relate` whose child is `Child` and whose parent is `E`, with `.on_delete`
unset, `restrict`, or `no_action`, a `deletes(UC, E)` is guarded by: no present child names
the slot, apart from a child the same step deletes, unlinks, or relinks
(`build/preds/entity_rules.rs::restrict_guards`). The lifecycle does
not execute `cascade`, `set_null`, or `set_default`. The children of such a key stay present
and name a deleted parent, and the key gets no `DanglingKey_*`. The SQL export does write
`ON DELETE CASCADE`, `SET NULL`, or `SET DEFAULT`, so a database built from it removes the
children or clears their key where `T_β(M)` keeps them. Generated Go, Rust, and TypeScript
code executes no action either: it lists an unchecked `OnDelete_*` obligation. The warning
`DeleteLeavesChildren` (`cascade`) and the warning `DeleteLeavesChildKeys` (`set_null`,
`set_default`) name each use case that deletes such a parent and neither deletes the child
nor, for the latter two, moves its key (claim I3). An `E` whose delete marks its row gets no
guard and neither warning: it has a `@soft_delete` column that is a `Bool` or a nullable date or
time, and no `sets`, `chooses` or `drives` writes it (`SemanticModel::delete_marker`).

*Implemented by* `GuardWhy::Restrict`; the warnings by
`build/preds/entity_rules.rs::cascade_deletes`.

<a id="d10"></a>**D10 (Split use cases and runs).** A use case whose writes form `k ≥ 2`
transaction groups (D6) is the actions `UC_1 … UC_k`. Each entity that a step before the
last writes gets a run mark, `E._run_UC`. It records the last finished step of a pending run
on that row:

- `UC_1` binds only rows whose mark is `none` and sets the mark to `1`;
- `UC_i` (`i > 1`) binds each such row whose mark is `i-1`, as `Earlier{j}` for the step `j < i`
  that wrote it, and sets the mark to `i`, or to
  `none` at `i = k`. Two such rows of one entity are two slots. A row step `i` is the first to write it binds as `Existing` at mark `none` (as `New` when it creates the row, D7), and marks the same way (an entity only the last step writes has no mark);
- a run holds one row of `E` from the first step that writes it, and one more for each later
  step that creates one. Where `UC_i` updates or deletes `E` and the run holds a row of it, that
  parameter is the row, `Existing` at mark `i-1` in place of its `Earlier`, so it is `present`;
  with several, it is one of them;
- a line of D8 that writes a column, a proposition or a key of `E` (`sets`, `transitions`,
  `chooses`, `drives`, `links`, `relinks`, `unlinks`) takes effect in each step that writes `E`, but not on a
  row the run already holds: it applies once to each row of the run. A later step only deletes such a row, or
  moves it under a parent the step creates (D8), or leaves it as it is;
- any action may run between two steps, since each step is its own transaction.

A run never aborts. A step whose guard fails waits forever, which shows as a deadlock or a
use case that never runs. A delete does not reset the mark, so a run finishes on a row an
earlier step deleted. A condition applied to the use case guards step 1 only. A condition
applied to an API guards that API's step, or step 1 when the use case writes nothing through the API.

*Implemented by* `VarKind::Run` and `build/actions.rs` (`run_rows`, `run_marks`), with
`build/mod.rs::ActionDraft::param_of` for the lines.

<a id="d10a"></a>**D10a (Calls of several rows).** `creates(UC, C).many()`, on a use case with one
transaction group that creates a parent `P` of `C` under an N:1 key `κ`, adds the action
`UC_more_C`. It binds a `New` row `c` of `C` and an `Existing` row `p` of `P`, and a `Parent` row for each
other key of `C` that `UC` binds one for. Where `UC` updates that row (`U`) and the row of `P` has no key
to it, the row is `Existing` and `UC_more_C` applies the updates of `UC` to it. Its effects on `c` are those of `UC` on its row of `C`,
with `p` for the row of `P` that `UC` creates. Both actions also choose the mark of their row of
`P` from `{none, 1}`. Where `UC` adds a value of its row of `C` to a column `t` of its row of `P` (a *total*), `UC_more_C` writes
`t[p] := t[p] + d[c]` (or `-`) too, with the guard of that addition (D8). The guards of `UC_more_C` are:

- the mark of `p` is `1`;
- every other variable of `p` but the totals holds a value `UC` can give a row it creates, where that is one value
  or a listed choice (`GuardWhy::AsCreated`);
- each conjunct of a guard of `UC` that reads `c`, a row that is one for each `c` or a total, under a quantifier too,
  and each without a quantifier that reads only rows `UC_more_C` binds
  (`build/many.rs::asked_of_each`). A row of another entity that such a conjunct reads is bound as the
  `Parent` of `p`. Any other conjunct reads what no run of `UC_more_C` in the call changes, or counts rows
  the call has added to, and `UC` asked for it before the call. A conjunct that reads `c` and quantifies over `P` is
  the error `UnsupportedMany`;
- for each unique set over `C` that holds `κ` and a column or key `UC` gives by choice, no present
  row agrees with `c` on the set (`GuardWhy::RowsDiffer`).

An action other than these two with a guard that quantifies over `C` (`Forall`, `Exists`, `Count`, `Total`)
sets the mark of each row of `P` it binds to `none`: it reads which children the row has, so it
runs after the call. So does an action that reads a total in a guard or writes one.

A guard of `UC` on a total `t` is read after each row, and the call reads it after the last. A comparison
`t ≤ b` or `t < b`, with `b` one value for the whole call, that fails after a row fails after every
later one, since each row adds `d[c] ≥ 0`; so the guard holds after the last row exactly when it holds after
each. The same goes for `≥` and `>` when the rows take from `t`, and for `∧` and `∨` of such comparisons and
of atoms that read no total. Every other guard that reads a total is the error `UnsupportedMany`
(`build/many.rs::Builder::one_value_per_call`).

*What it decides.* Let `call_k` be the step a call of `k` rows is: the parent and `k` children
created together. `UC` and `k - 1` runs of `UC_more_C` in a row reach every state `call_k` reaches, so
a rule that holds has no exception. For the other direction, a step of another use case between
two of them leaves `p` alone and binds no quantifier over `C` with `p`, so it can run after `call_k`
instead and reach the same state. Three readings escape that: a step that quantifies over `C` and
reaches `P` without binding it, one that moves a present child off a value the added row then
takes on a unique set, and one that writes a row `UC_more_C` updates, such as stock that arrives
between two lines. There the run can report a state a real call does not reach, never miss one.

*Implemented by* `build/many.rs`. The reference interpreter leaves `.many()` out, so claim I1 has no
independent evidence for it; `engine_corpus/safety_many_rows` and `safety_many_totals` state the verdicts by hand.

<a id="d10b"></a>**D10b (Calls of every matching row).** `updates(UC, C).each(P)`, on a use case with one
transaction group and one `Existing` or `Parent` row `p` of `P`, and an N:1 key `κ` from `C` to `P`, makes the action of `UC`
one step on all the rows of `C` it applies to. Let `a₁` be the action D6 to D8 give for one row `c` of `C`. For a row
`k` of `C`, `match(s, p, k)` says that `k` is present, `owner_κ[k] = p`, and each column of `C` that `a₁` has a
transition of holds a source of it in `s`. Let `K = { k : match(s, p, k) }`. The action has the parameters of `a₁` but `c` and the rows
`c` names by a key, and with `k` read for `c`:

- a guard of `a₁` that reads neither `c` nor a row `c` names stays. Any other, but the transition's own
  and the key to `p`, holds for every `k ∈ K`, with the row `k` names read for the one `c` names. So does the
  presence of that row;
- a literal `sets` and a `transitions` (one target for each source) of `c` write each `k ∈ K`;
- `sets(UC, R.d == R.d ± C.n)`, with `R` the entity of `p` or of a row `c` names, leaves in each row `r` of
  `R` that some `k ∈ K` names `d[r] ± Σ n[k]`, over the `k ∈ K` that name `r`, with every value read in `s`. There is no
  step where one of these results is outside `[m+1]`;
- `after(UC).assert` is asked of the rows of `K`, read in the successor.

`K` is a function of `s` and the binding, so there is one successor for each choice on the other rows, and `K = ∅` is a step
too. Any other use of `c` in `a₁` is the error `UnsupportedEach`.

*Implemented by* `build/each.rs`, `Effect::Each`, `explore/moves.rs::each_successor`. The reference interpreter leaves
`.each()` out, so claim I1 has no independent evidence for it; `engine_corpus/safety_each_rows`, `safety_each_totals`,
`fair_each_rows` and `classes_each_step` state the verdicts by hand.

<a id="d10c"></a>**D10c (Rows by their role).** `updates(UC, E).role(ρ)`, on a use case with one transaction group, whose
written rows have one key `κ` with the role `ρ` to `E`, of the row `c`, gives the action of `UC` the parameter `q` that D7 has
for a `Parent` row of `κ`, and:

- where `c` exists before the step, the guard `owner_κ[c] = q`, unless a `links` or `relinks` of `UC` follows `κ`. Where the
  step creates `c`, or follows `κ` by such a line, it leaves `owner_κ[c] = q`, for an optional key too;
- a guard `q ≠ q'` for each other parameter `q'` of `E` that exists before the step and is written by it;
- each `sets` and `transitions` of `UC` on `E` with `.role(ρ)` read and written by D8 at `q`. The others stay at the row D7
  gives `UC` of `E`, if any.

Two parameters of one entity are then written by one step, at two slots, so the writes of D8 meet in none. Any other
`updates(..).role(..)` is the error `UnsupportedRole`.

*Implemented by* `build/roles.rs`. The reference interpreter leaves these lines out, so claim I1 has no independent
evidence for them; `engine_corpus/safety_roles_transfer`, `safety_roles_self_key` and `cone_roles_read_apart` state the
verdicts by hand.

<a id="d11"></a>**D11 (Triggers).** `raises(UC, Ev)` and `triggers(Ev, UC2)` order the two
use cases. An event is *tracked* when every `raises` of it names a use case with an action.
It is *free* otherwise: it has no `raises`, an external system raises it, or a
raiser writes nothing. The *candidates* of a tracked event are the entities that the last
step of every raiser binds. Its *mark entities* are the candidates some handler reads.

- **Latch.** The last step of every raiser sets `E._raised_Ev := true` on each of its
  parameters on a mark entity `E` other than a `Triggered` one. It never waits for the handler.
- **Guard.** The first step of a handler `triggers(Ev, UC2)` is guarded by the latch on its
  own row of `E` when it has exactly one row of `E` that can be the raiser's. When it has
  such a row on no candidate, it binds one `Triggered` parameter (D7), on a candidate that
  one direct key links to its rows, with that link as a guard, or else on a candidate with no
  link (`UnjoinedTrigger`, an info).
- **No candidate.** A tracked event whose raisers' last steps bind no entity in common has
  no mark, and its handlers no guard for it; the build says so (`UnanchoredTrigger`, an
  info).
- **Variants.** A use case that two or more tracked events with a candidate trigger, and
  that no free event or timer also starts, has one copy of its first step per such event,
  `UC2_by_Ev`.
- **Free events.** A free event has no mark and orders nothing. A handler that a free event or a timer also starts has no guard for its tracked events either.

The build departs from the Latch clause, and from the Counter clause below, where a raiser's
only step is also a handler's first step. The clauses name no order; the build has one. An
*edge* is a `triggers(Ev, UC2)` of a tracked event `Ev` with a candidate and a handler `UC2`
that has an action under the scope (D24) and that no free event or timer also starts. The
build lists the edges by the event's id, and by the handler's use case id among the edges of
one event, and reads each edge's candidates, and the candidates its handler reads the mark
on, as it lists them: before any step has a copy or a `Triggered` parameter
(`build/events.rs::tracked_edges`, `::edge`). It then takes the handlers in the order of
their first edges in that list (`::event_marks`). So a handler's place is that of the least
id among the events of its edges, handlers with the same such event are in the order of
their use case ids, and an event without a candidate places no handler. When the build
reaches a handler it makes the handler's copies (`UC_by_Ev`, one per edge when it has two or
more, `::trigger_variants`). Then it takes the handler's edges in the list's order, and for
each edge the entities the handler reads the mark on: for each it applies the event's raise
on that entity to the last step of each raiser the scope keeps, as that step is at that
moment, and gives the handler's step of that edge its guard and, where D11 asks for one, its
`Triggered` parameter. One thing depends on that order (the open gap of claim
[I1](./claims.md#0-the-build)):

- **Copies.** Where a raiser's only step has copies and the build made
  the copies before it applied a raise, `build/events.rs::raise` and `::count_up` put the raise on the last
  copy alone, and the other copies raise nothing. So every copy sets the latch on a mark
  entity only when some handler of the raised event that reads the mark on that entity comes
  before the raiser in that order, and every copy moves a counter only when the counted
  edge's own handler does.

A scope takes handlers out of that order and never reorders those it keeps: whether an event
is tracked, its raisers, its candidates, and the candidates a kept handler reads the mark on
are read on the whole model (D24). So a scope that leaves out
the one handler that came before a raiser makes the scoped build depart where the whole build
does not. The scoped build also makes a
latch or a counter only for an edge, and so only for a handler the scope keeps: a latch
`E._raised_Ev` that only left-out handlers read is not in it, and a left-out
handler's counted edge has no counter and no `EventOverflow` rule, where `T_β(M, σ)` has
the variables of `T_β(M)` (D24). So a scoped run does not decide that rule, which a trace
with no step of the left-out handler can break in `T_β(M, σ)`: `check --without-usecase H`
prints `OK` where the whole run reports `EventOverflow_<E>_<Ev>_H` by such a trace. A lemma that reads such a latch (`E.raised(Ev)`) is then
the build error `NoSuchMark` under the scope, where the whole build reports none
(`build/preds/cross_atoms.rs::mark_atom`).

**The latch is never reset, by design.** Nothing sets the latch back to `false`: neither the
handler, nor a delete, nor a second raise. So after the first raise on a row, the handler may
run there any number of times, including zero, with no further raise. The order the latch
imposes is "not before the first raise on these rows", nothing more. This is the decision
recorded in [event-order.md](../design/event-order.md#decisions-in-one-place), question 1 and
rule 9, with the reasons in its answer 1. A modeler who needs one handler run per raise opts in with
`triggers(Ev, UC2).counted(k)`
([Counting raises](../language-reference.md#counting-raises-counted),
[counted-events.md](../design/counted-events.md)):

- **Counter.** On that edge a counter `E._pending_Ev_UC2` replaces the latch. A raise moves
  it from `i` to `i+1` and from `k` to `over`. The handler needs a counter other than `0` and
  moves it from `i` to `i-1`. `over` stays `over`, and the handler then runs as under the
  latch.
- **Overflow.** The state rule `EventOverflow_<E>_<Ev>_<UC2>` says no present row is at
  `over`.

*Implemented by* `VarKind::Raised`, `GuardWhy::Raised`, `InvKind::Overflow`, and
`build/events.rs` (`count_up`, `count_down`).

<a id="d12"></a>**D12 (Clock).** When some predicate reads `now`, the system has the action
`Tick`. Its guard is `now < m` and its effect is `now := now + 1`. A Date or DateTime column
is a point on that clock: `sets(UC, E.due == 3)` places it at 3.

A length of time (`days(14)`, `hours(4)`, `minutes(30)`) is a number of marks. Let `g` be the greatest
common divisor of the lengths, in minutes, that move a column read as a number (D2), in a `sets` line or a `@derived` date, and `L` the longest. Where `L ≤ 4g`, a length
`l` is `marks(l) = l / g` marks. Otherwise `marks(l)` is the rank of `l` among the lengths, the shortest 1:
the marks keep the order of the lengths, not their sums. `now` in a `sets` line, or in a `@default(now())`, brings
the clock in too where its column is read as a number (D2).

*Implemented by* `ActionOrigin::Clock`, `build/vars.rs::Builder::tick` and `starts_at_now`, and
`crates/rdra-ish-core/src/model/clock.rs::ClockMarks`.

## The transition system

<a id="d13"></a>**D13 (Transition system).** `T_β(M) = (S, I, →)`, where `S` is the set of
assignments of D2, `I = I_β(M)` (D4), and `s → s'` holds iff some action `a` of D6, D10, D11,
or D12 and some binding `p` admissible in `s` (D7) give `s' ∈ Post_a(s, p)` (D8, D9). `S` is
finite for every `β`. A *step* is a triple `(s, (a, p), s')`. A step with `s' = s` is
possible (an action that rewrites a value with itself), and every liveness check treats it as
stuttering (D20).

*Implemented by* `TransitionSystem::build`. BFS (`check`, `states`, `verify`), the TLA+
printer (`export --kind tla`, `verify --with-tlc`), and the z3 encoding (`verify --prove`)
all read the one value it returns. None of them derives the system from the model on its
own: where `verify` reads the model again, it builds it through `TransitionSystem::build`: at
other bounds (`cli/src/prove.rs::int_range`, `prove/mod.rs::mining_twin`, `cli/src/verify/escalate.rs::same_system`), or, for a
`refines(...)` block, at the run's bounds with the block's conditions (`core/refines.rs::Pair::build`,
compared with the run's system by `core/refined.rs::Pair::same_checks`); or it reads which
rules are marked `.lemma()` (`prove/mod.rs::lemma_invariants`) and what its report prints
beside a verdict. So the
engines share any departure of that value from `T_β(M)`, and agreement between them cannot
show one. That the value is `T_β(M, σ)` is claim [I1](./claims.md#0-the-build).

<a id="d24"></a>**D24 (Scope).** A *scope* `σ` is the set of use cases a run keeps. `--buc`
keeps the use cases reachable from the named BUCs. `--without-usecase`, `--without-buc`, and
`--actor` leave use cases out. `T_β(M, σ)` is `T_β(M)` with every action of a left-out use
case removed, and `T_β(M) = T_β(M, ALL)`. So `T_β(M, σ)` is defined where `T_β(M)` is: for a
model whose whole build at `β` reports no error. D11 is read on the whole model where `σ` leaves out
a raiser of an event: the event stays tracked, its mark entities are those of `T_β(M)`, and the
left-out raiser's steps that would set the mark are among the actions removed, so a handler
with a guard for the event (D11) whose raisers are all left out never runs from that event. Every step of `T_β(M, σ)` is a step of `T_β(M)`,
and a counterexample of a scoped run is a behaviour of `T_β(M)`. `--entity` removes no action; it selects which
checks run. Every verdict of a scoped run is a verdict of `T_β(M, σ)`, and the `OK:` line
says `in the selected scope`. The definitions below are stated for `T_β(M)` and apply to
`T_β(M, σ)` unchanged. Theme (b) cites D24 for what a proof under a scope covers (claim B2).

That a counterexample of a scoped run is a behaviour of `T_β(M)`, and that every verdict of
a scoped run is one of `T_β(M, σ)`, hold as far as the scoped build returns
`T_β(M, σ)` (claim [I1](./claims.md#0-the-build)), and so with four exceptions. First, where
the build departs from D11 (the paragraph after D11's clauses), a scope can make it depart
where the whole build does not: the scoped system then has other steps than `T_β(M, σ)`, and
both an `ok` that `T_β(M, σ)` does not give and a finding it does not have are possible.
Second, a scoped build reports no error of a left-out use case's actions, since it does not
build them (`build/actions.rs::usecase_actions`); so a scoped build can report no error where the
whole build reports one. This document defines no `T_β(M, σ)` then, and nothing refuses the
run: it prints verdicts, `in the selected scope`, of the system it built. Third, a scoped
build has no counter and no `EventOverflow` rule for a counted edge whose handler is left out
(D11), so the run's `OK:` line does not cover that rule, which `T_β(M, σ)` can break. Fourth,
under `--entity` a build error whose entities no selected target's exact cone reads is deferred,
not reported as an error (`select.rs::select`, claim [B2](./claims.md#b-theorem-proving-with-z3)): the run
prints verdicts, `in the selected scope`, although the whole build at `β` reports that error and
this document defines no `T_β(M)`; claim B2 argues that such an error alters no action those
cones keep. The range of
`--int-range-max` a proof under a scope prints is likewise that of the scoped build's errors, and holds
only bounds whose build defers the errors the run's defers
(`cli/src/prove.rs::int_range` builds at the run's scope), so it can hold a bound at which
the whole model does not build.

*Implemented by* `select.rs::Scope`, passed to `TransitionSystem::build`; a left-out raiser's
last step is read from the use case actions of the whole model
(`build/actions.rs::left_out_raisers_last`, `build/events.rs::acts_in_model`).

<a id="d14"></a>**D14 (Behaviors).** A *finite trace* is `s₀ → s₁ → … → s_k` with `s₀ ∈ I`. A
*behavior* is an infinite sequence `σ = s₀ s₁ …` with `s₀ ∈ I` in which, for each `i`,
`s_i → s_{i+1}` or `s_{i+1} = s_i` (a stuttering step), as in TLA+. A behavior *stops* at
`s` when from some point on it stutters at `s` forever. A state with no successor other than
itself is *terminal*, and a behavior may stop there under every fairness assumption below.

<a id="d15"></a>**D15 (Cone).** Let `W ⊆ V` be a set of variables closed under the reads of
the actions that write it (`cone.rs`). `T|W` is the system restricted to `W`: actions that
write nothing in `W` and that the cone does not keep by name (among them an `after` assertion's steps, theme (a)'s
seeds) are dropped, the others keep their effects on `W` and their guards that read `W`, and states are
projected to `W` (`TransitionSystem::restrict_to`). Theme (a) defines the closure. It states
when `Reach(T|W) = π_W(Reach(T))` holds and when only `⊇` holds. This document needs only
the definition, because every verdict below is defined on `T_β(M)` itself.

## State rules

<!-- derived-from ../state-derivation.md#checks -->

<a id="d16"></a>**D16 (State rule).** A state rule has binders `E₁ … E_k` and a body `φ`. It
holds in `s` iff `φ_b(s)` holds for every binding `b` of present slots. `T` satisfies it iff
it holds in every `s ∈ Reach(T)`. A rule over an entity with no present slot holds. Every
rule form denotes one: `forbidden` and `invariant` (local and multi-entity, where `.along`
adds owner equalities to the body's guard), `required`, `exclusive`, quantifier rules,
`@check`, `@unique`, `@pk` and N:M `.via` (`Unique_*`), 1:1 keys (`Unique_<Child>_<role>`),
cardinality ranges (`MinCard_*`, `MaxCard_*`), restricting keys of a deleted parent
(`DanglingKey_*`) ([state-derivation.md, "Checks"](../state-derivation.md#checks)), and counted triggers
(`EventOverflow_*`, D11; [state-derivation.md, "Actions"](../state-derivation.md#actions)).

The bodies of the written forms, with conditions `c₁ … c_r` read by D5 and every binder
ranging over present slots
([language-reference.md, "Entity state constraints"](../language-reference.md#entity-state-constraints)):

| Form | Body `φ` | Name |
|---|---|---|
| `forbidden(E…, c₁, …, c_r)` | `¬(c₁ ∧ … ∧ c_r)` | `Forbidden_<E>_<n>`, `MultiForbidden_<E>_<n>` |
| `invariant(E…).when(g₁…).then(r₁…)` | `(g₁ ∧ …) ⇒ (r₁ ∧ …)` | `Inv_<E>_<n>`, `MultiInv_<E>_<n>` |
| `required(E, c₁, …, c_r)` | `c₁ ∧ … ∧ c_r` | `Required_<E>_<n>` |
| `exclusive(E, c₁, …, c_r)` | `∧_{i<j} ¬(c_i ∧ c_j)` | `Exclusive_<E>_<n>` |
| `invariant(E).when(g…).has(R.c…)` / `.none(…)` / `.at_least(k, …)` | `g ⇒ ∃r. link(e, r) ∧ c` / `g ⇒ ¬∃r. …` / `g ⇒ Count ≥ k` | `Quantifier_<E>_<n>` |

`.along(A, B, …)` conjoins the owner equalities of the path to the guard side, so the rule
speaks only of linked rows. A `.when(Cond)` adds the comparisons of `Cond`'s `holds` body.

The rules a key adds are named `<Kind>_<Child>_<role>`, with the key's `.role` or, without
one, its parent's id. Every slot below is present, and an unlinked owner (`⊥`) names no slot:

| Key | Rule | Body |
|---|---|---|
| at most one child per parent (1:1, `0..1:1`, `1..1:1`) | `Unique_<Child>_<role>` | no two children name one parent slot |
| a child-side minimum of 1 (`1..*:1`, `1..k:1`, `1..1:1`) | `MinCard_<Child>_<role>` | every parent slot has a child that names it |
| a child-side maximum `hi` from 2 to 255 | `MaxCard_<Child>_<role>` | no parent slot has more than `hi` children that name it |
| `.on_delete` unset, `restrict` or `no_action`, whose parent some use case deletes | `DanglingKey_<Child>_<role>` | every child names a present parent slot, or none under `.optional()` |

A key has no `DanglingKey_*` when a delete marks its parent (D9), or when it is
mandatory, its child pre-existing and its parent created: that child starts naming a parent
slot that is absent (D4). Under `.optional()` such a child starts unlinked, and the key has
the rule.

*Implemented by* `lifecycle::types::Invariant`, `InvKind`, and
`expr.rs::find_violation`.

<a id="d17"></a>**D17 (After assertion).** `after(UC).assert(ψ)` holds iff `ψ` holds in `s'`
for every `s ∈ Reach(T)` and every step `s →_a s'` with `s' ≠ s`, where `a` is the *last*
step of `UC` (of every variant `UC_by_Ev`). In `s'` the action's parameters are bound to
their slots. A scope entity `E` the action does not bind is read on a guard's path when the
`.along(E₀, …, Eₙ)` paths of the `holds` bodies applied to `UC` that name `E` and an entity
the action binds give one segment `B = F₀, F₁, …, Fₖ = E`, from the bound entity `F₀`
nearest `E` to `E`, with the keys `κ₁, …, κₖ` of its hops. Then `F₁ … Fₖ` are existentially
quantified over present slots of `s'`, each linked to the one before by `κᵢ`, and `ψ` holds
under them: `∃ f₁ … fₖ . ⋀ᵢ link_κᵢ(fᵢ₋₁, fᵢ) ∧ ψ`, the guard's own existential reading
of its path ("Conditions as guards" under [D6](#d6)) taken in `s'`. Segments that agree on
a prefix share its slots. Two different segments for one `E` are `AmbiguousAfterRead`, an
error. The remaining scope
entities the action does not bind are universally quantified over present slots of `s'`,
outside the existentials; for one with no segment that no parameter of the step is on, the
build warns `UnboundAfterRead` (`build/preds/temporal.rs::Builder::after_asserts`). States between two steps of a run are not checked, and neither is a
last step that changes nothing. The native run skips the check on a self-loop
(`explore/bfs.rs`, `Probe::Loop`, in every build). TLC checks the `PROPERTY`
`[][(\A p : UC(p) => post')]_vars`, which every stuttering step satisfies. This is the
intended reading, as in TLA+: the language reference says so, and D18 reports an assert
whose last step only ever stutters as vacuous.

<a id="d18"></a>**D18 (Vacuity).** A rule *holds vacuously* when no reachable state meets one
of its premises
([state-derivation.md, "Rules that hold vacuously"](../state-derivation.md#rules-that-hold-vacuously)).
Vacuity is a warning about a rule that holds and never changes a verdict. An after-assert's
premise is a step of its use case's last step with `s' ≠ s`, the steps D17 checks. A last
step that runs only with `s' = s` is reported (`UnmetPremise::OnlyStutters`), and so is one
that never runs, or an assertion over entities no parameter of the step binds when the step never ends in a state with rows of them (`targets.rs::unmet_of_assert`).

## Temporal properties

<!-- derived-from ../language-reference.md#temporal-path-properties -->
<!-- derived-from ../language-reference.md#order-and-stability-stable-unchanged-precedes -->
<!-- derived-from ../language-reference.md#goals-on-present-rows-present -->

A property has binders `E₁ … E_k`, a link predicate `ℓ` (the owner equalities of `.along`,
or `true` without it), a formula, and a set of fair use cases. For a binding `b`, define the
*trigger*

```
trig_b(s)  ≝  (∀j. s(Exists(E_j))[b_j] = present)  ∧  ℓ_b(s)
```

`pres_b(s)` is the first conjunct alone. Operands are evaluated by D5 on the slot whatever its
existence, so on an absent or deleted slot they read base values. The property holds iff it
holds for every binding. *Implemented by* `lifecycle::types::Property` and
`lasso.rs::TransitionSystem::triggers`.

<a id="d19"></a>**D19 (Safety forms).** On `T`:

| Form | Holds iff | Code |
|---|---|---|
| `always(x)` | `∀s ∈ Reach(T). trig_b(s) ⇒ x_b(s)` | `ComponentRun::unsafe_state` |
| `stable(p)` | for every step `s → s'` with `s ∈ Reach(T)`: `trig_b(s) ∧ p_b(s) ∧ pres_b(s') ⇒ p_b(s')` | `TransitionSystem::step_breaks` |
| `unchanged(c₁…c_r).when(p)` | for every step `s → s'` with `s ∈ Reach(T)`: `trig_b(s) ∧ p_b(s) ∧ pres_b(s') ⇒ ∀j. c_j(s') = c_j(s)` | `TransitionSystem::step_breaks` |
| `precedes(p, q)` | for every finite trace `s₀ … s_k`: `trig_b(s_k) ∧ q_b(s_k) ⇒ ∃j ≤ k. trig_b(s_j) ∧ p_b(s_j)` | `ComponentRun::unlatched_state` |

An `unchanged` (with or without `.when`) of a String or Int-like column with no variable (D2)
holds on every step, since no step writes it; `.when` and the other columns it names are read
as in any `unchanged`. A key column reads its relate's owner. A column with no variable that a `drives`
comparison reads, and a column of a published entity, is the build error `UnsupportedComparison`
(D2, `build/preds/temporal.rs`). `stable` and `unchanged` read the link
before the step only. Steps with `s' = s` break
neither form. `precedes` is the safety property "`q` not before `p`" per binding, and its
TLA+ form is a latch `P_seen` per binding.

<a id="d20"></a>**D20 (Fairness).** For a property `P` with `.fair(UC₁, …)`, a *fair
instance* is a pair `(a, κ)`: an action `a` of some `UC_i` (every step of a split use case),
and the slots `κ` its non-`New` parameters bind. `(a, κ)` is *enabled* at `s` when some
binding of `a` that extends `κ` has a successor `s' ≠ s`. It is *taken* by a step `s → s'`
with `s' ≠ s` when some binding of `a` that extends `κ` moves `s` to `s'`. A step is a pair of
states, so it takes every fair instance that has such a move. A move that changes no variable
neither enables nor takes an instance. This is how `⟨A⟩_vars` reads it in TLA+ and how
`lasso.rs::TransitionSystem::unfair_loop` reads the moves. So a behavior that stays at one state forever through a self-loop of a fair instance does not take
it. Two fairness conditions on a behavior `σ` are used:

- `Fair_P`: every fair instance that is enabled at every state of `σ` from some point on is
  taken infinitely often. This is weak fairness per instance,
  `∧_{(a,κ)} WF_vars(∃ new slots : a(κ, …))` in the TLA+ output.
- `WF_vars(Next)`: if from some point on a step to another state is enabled at every state,
  infinitely many steps change the state.

There is no strong fairness. No `SF` form exists in the language, in the TLA+ printer, or in
`lasso.rs::Fairness`. Its two values are `Plain` (`Fair_P` alone) and `WfNext`
(`Fair_P ∧ WF_vars(Next)`). A property with no `.fair` has `Fair_P = true`. *Implemented by*
`Property::fair_instance`, `ParamRole::keys_fair_instance`, and
`explore/liveness.rs::fair_steps`.

<a id="d21"></a>**D21 (Liveness forms).** Let `goal` and `cause` be `goal = x`,
`cause = true` for `eventually(x)`, and `goal = y`, `cause = x` for `leads_to(x, y)`. Under a
fairness condition `F`, the property holds on `T` iff the following is true: for every
behavior `σ` of `T` that satisfies `F`, every binding `b`, and every `i` with
`trig_b(σ_i) ∧ cause_b(σ_i)`, some `j ≥ i` has `goal_b(σ_j)`. So `eventually(x)` is
`□(trig ⇒ ◇x)` per binding, not `◇x`, and `goal` is read at `j = i` too. `goal_b(σ_j)` does
not require `pres_b(σ_j)`. On a slot deleted between `i` and `j` it reads the base values D8
leaves, so a delete meets a goal those values satisfy and no other goal. This is the defined
semantics: language-reference.md, "Temporal path properties", states it, and the TLA+ formulas
`[](present => <>x)` and `(present /\ x) ~> y` read it the same way.

With `.present()`, the goal asks for a present binding:

| Form | `cause` | `goal` |
|---|---|---|
| `eventually(x).present()` | `true` | `pres_b ∧ x` |
| `leads_to(x, y).present()` | `x` | `pres_b ∧ y` |

The definition above applies unchanged with this `goal`. `trig_b` is the same, so the link
`ℓ` stays in the trigger only. A deleted slot is never reused (D7), so once a bound slot is
deleted at some `k ≥ i` before any `j` with `goal_b(σ_j)`, no later `j` has `pres_b(σ_j)`,
and the behavior fails the property if it satisfies `F`. The TLA+ forms are
`[](present /\ link => <>(present /\ x))` and `(present /\ link /\ x) ~> (present /\ y)`.
`.present()` on any other form is the error `PresentOnNonGoalProperty`. *Implemented by*
`build/preds/temporal.rs::Builder::goal`, which conjoins `pres_b` into the goal predicate,
so the native search, the lasso check, and the TLA+ printer all read one predicate. `pres_b`
reads only the binders' `Exists` variables, which every property's cone already holds
(`cone.rs::check_reads`). So `.present()` changes neither the cone nor the reduction.

The verdict a property is meant to have is the one under `WfNext`. The exported `Spec`
conjoins `WF_vars(Next)` whenever the model has an `eventually` or `leads_to`, and `P` is
printed as `Fair_P ⇒ (…)`. `Plain` is a stronger requirement (more behaviors). So `ok` under
`Plain` implies `ok` under `WfNext`, and a counterexample under `WfNext` is one under `Plain`. Theme (c) states how the native checker decides each
run (`ComponentRun::decide_liveness`).

<a id="d22"></a>**D22 (Recoverability).** `can_reach(g)` holds iff

```
∀s ∈ Reach(T). trig_b(s) ⇒ ∃ s = t₀ → t₁ → … → t_r.  (∀j. pres_b(t_j)) ∧ g_b(t_r)
```

That is CTL `AG (trig ⇒ E[pres U (pres ∧ g)])` per binding, decided on the explored graph by
one backward pass per binding (`reach.rs::reach_failure`, which asserts a complete graph in
every build). The trigger alone reads the link. No fairness applies, and an instance
may also loop forever. *Implemented by* `lifecycle::types::Reach`.

## Verdicts

<!-- derived-from ../formal-verification.md#what-verify-checks -->

A verdict is a statement about `T_β(M, σ)` and one property or rule. For `proved`, it is a
statement about every `T_{β'}(M, σ)` in the proof's scope. Below, "within `β`" means "of
`T_β(M, σ)`". Every word the tools print for a check is one of these, but for
the `transferred:` and `not transferred:` lines of `rdra-ish refines` and the `transferred:`
line of `verify`, which [refinement.md](./refinement.md) defines (`cli/src/refines_cmd.rs`,
`cli/src/verify/refined.rs`). `verify --format json`
prints them as the values of one JSON report on stdout (`cli/src/verify/json.rs`): each
check's `verdict`, the proof's statuses, `result` and `tlc_result`, in snake case
(`not_decided`, `out_of_scope`), with a check's `counterexample` as `violated` and a check
`verify` leaves to the refinement (refinement.md, `cli/src/verify/refined.rs`) as
`transferred`; of the
`escalated` verdicts it keeps only a counterexample (a check with `escalated_instances`). `check` decides
no temporal property: it prints a note that names `verify` (`cli/src/lib.rs`). A verdict means what
this table says only as far as the build returns `T_β(M, σ)` (claim
[I1](./claims.md#0-the-build)). The tools' own output says nothing about that claim.
`verify --prove` names the proof, which `verify` runs unless `--no-prove` is given; the flag
`--prove` only makes a missing z3 an error where it is otherwise a note (`cli/src/cli.rs`).

<a id="d23"></a>**D23 (Verdict vocabulary).**

| Printed | Where | Meaning |
|---|---|---|
| `ok` | a cone or property line of `verify` (`cli/src/tlc_output.rs::Outcome::Ok`) | The checks of the line hold on `T_β(M)` (D16, D17, D19, D21 under the fairness of D20, D22). For a line of a cone the verdict is derived from the cone, and theme (a) owns the step from cone to model; a safety cone that BFS stopped at the memory limit prints `ok (…, decided by proof: …)` when z3 proved every check of it and the proof's kept set was held to explored states (z3.md, Corollary 6), which rests on theme (b) (claim B16). |
| `ok (checked in Cone_X)` | a covered safety cone (`cli/src/verify/bfs.rs`) | `ok`, decided by the run of a cone `Cone_X` that holds every check, variable and kept action of this one and gives each of its actions the same guards and parameters (cones.md, Proposition A27). |
| `counterexample` | a line, or `result:` (`RunResult::Counterexample`) | A finite trace (safety) or a lasso (liveness) of the explored system that breaks a check. It is a behavior of `T_β(M)` except where theme (a) says otherwise: a counterexample of a cone that leaves a raised mark out counts, for a state rule or `after`, only once a refined or exact cone vouches for its trace, and one of a cone that frees slots, with no free trigger, is a behavior of `T_{β'}(M)` at a larger bound `β'` and counts as printed, with its `over_bound` note (claim A2), and for a property only once the whole model decides it (claim A6). Every printed trace replays through the step relation of the system it is about before it prints; one that does not is a `tool_error` (claim N16). |
| `violated` | `property P (BFS on its cone): violated`; `can_reach (BFS on N cones): k checked, m violated` (`cli/src/verify/bfs.rs`) | `counterexample`, in the lines of the forms the native checker decides by BFS alone (`stable`, `unchanged`, `precedes`, `can_reach`; under `--with-tlc` TLC runs the first three too). |
| `not decided` | a line (`cli/src/verify/native.rs::Answer::Stopped`, `RunResult::NotDecided`) | The run stopped before it found a counterexample, or, on a `lemma` line, no cone of the run holds the lemma and the proof left it unproved or out of scope or did not run (`cli/src/verify/lemmas.rs`). No claim is made either way. The line's note names the stop: `stopped at the state cap (--max-states) or the memory limit`, `stopped at the state cap of N states`, `stopped at N states, the most one run numbers`, `stopped at the memory limit of L`, `stopped at the time budget of S s`, `ran out of the S s its search for a counterexample gets, once it had stopped at …`, for a property only BFS decides `BFS stopped at the state cap (--max-states), the memory limit, or the time budget (--temporal-budget)`, or, for a property its cone cannot decide, `needs the whole model's WF_vars(Next)`, `its counterexample may create instances past the bound` and `its counterexample is a candidate: it may run a use case without its event having been raised` (`cli/src/property_cone.rs::Why`); a TLC line of a cone past TLC's limit says `not run: …`. |
| `tool_error` | a line or `result:` | A tool fault, not a fact about the model: a counterexample or trace that does not certify itself (`LassoFault` for a property, `LiftFault` for a state rule or `after`, `TraceFault` for a deadlock, a `can_reach` failure, a witness, or a state rule's or `after`'s
counterexample that its exact cone does not vouch for), a stored graph that fails its closure check (`ClosureFault`), a TLA+ module its print-time checks fault (`TlaPrintFault`), a failed check of a proof's output, a system `--certify` finds different from the reference, a disagreement between the native checker and TLC, or a TLC failure without a violation. |
| `result: ok` | last lines | Every check of the run is `ok`, with no tool error, nothing undecided (a lemma no cone holds and no proof proved included), and, under `--deny-unproved`, nothing unproved (`cli/src/verify/end.rs::End::result`). A trace that fails to replay counts as a tool error there. |
| `result: not decided` | last lines | No failure and no tool error, but some finding a cap or budget left open, a lemma no cone holds and no proof proved, or an unproved rule under `--deny-unproved`. The exit status is 0 unless `--deny-undecided` is given, or the run left a rule unproved under `--deny-unproved`. The `OK:` line then holds only for what was decided. |
| `MemoryCapReached_*`, `StateCapReached_*` | `check`, `states` | An error: the cone stopped, so its rules are not checked. `check` does not report it as a pass. |
| `RowsCut_*` | `states` | A warning: the list of an entity's rows ends early. The findings come from runs that list none. |
| `proved: R` | `verify --prove` (`prove/mod.rs::Verdict::Proved`) | `R` belongs to a set of formulas that is inductive for the z3 encoding of the built system. That encoding widens D13: any absent row for `New`; Int terms and `now` over all non-negative
integers, so that `Tick` and an addition `+ k` (D8) run with no top, and a choice of every
number from `k` becomes `c ≥ k`; and a guard or write it cannot state is dropped or havocked
(claim B7). Hence, if z3 is sound and the hypotheses of [z3.md, Theorem 1](./z3.md#the-soundness-theorem) hold, `T_{β'}(M, σ) ⊨ R` for every `β'` in the proof's scope `Sc(M, β)` ([z3.md, Definition 3](./z3.md#the-soundness-theorem)). That scope contains `β` whenever the run builds without error; its conditions are owned by z3.md (claim B2). The `proved:` line, like every line that claims a proof, prints that scope: `for any number of rows and every --int-range-max from L to M` (`for any number of rows` alone when the system has no Int-valued variable), where `L` and `M` are the least and the greatest `m'` at which the run's build, scoped as the run is, reports no error and defers the errors the run's build defers (`cli/src/prove.rs::Claim::of`). Under any scope flag (D24, `--entity` included) the encoded system is the scoped build's, `T_β(M, σ)` where D24 defines it, and the claim ends `in the selected scope: <flags>`; with none it ends `in the whole model`. |
| `unproved: R: not inductive; …` / `unproved: R: z3 gave up on A` / `unproved: R: an initial state violates it` / `unproved: R: <why>` / `unproved: R: a check of the proof failed (see the fault line)` | `verify --prove` (`Verdict::Unproved`, printed by `cli/src/prove.rs`) | Not proved. `NotInductive`: a counterexample to induction exists from a state where `R` and every kept candidate hold, not necessarily reachable; the printed line says so ("it, every proved rule, and every kept lemma hold"). `Unknown`: the prover could not settle the rule: no CTI check on the step of action `A` was `sat` (z3 answered `unknown` or ran out of its resource limit, among other cases), or the initial states did not encode, or their check asked again was not `sat` (`the initial states`); [z3.md, "Verdicts other than proved"](./z3.md#verdicts-other-than-proved) lists the cases. `Initial`: an initial state of the encoding, possibly with more rows or larger Int values than `β`, breaks `R`. `Premise`: the premise every check assumes, the declarations and the initial states, is inconsistent, so no rule is proved, and `<why>` says so. `Uncertified`: a check of the proof's own output failed, a tool error printed on its fault line. None of these says anything about the bounded verdict. |
| `out of scope: R: why` | `verify --prove` (`Verdict::OutOfScope`) | The encoding cannot state `R`. No claim. |
| `refuted: R (BFS counterexample at k instances)` | `verify --prove` (`Verdict::Refuted`) | A safety cone of the same run reached a state that breaks `R`, so the prover did not try it (`cli/src/verify/refuted.rs`). The violation is BFS's error, not an unproved rule. Only a violation the cone vouches for, or one a rerun found again (`recheck_cones`, the refinement loop of claim A2), refutes a rule. `k` is the count of every entity of the cone when they share it; when the counts differ (under `--instances E=k`, or because the trace creates more rows of an entity the cone does not count than the bound), each is printed, as `Order=1 Payment=2 instances` (`cli/src/state_findings.rs::Instances`). |
| `escalated: R: ok at k instances` / `counterexample at k instances` / `not decided at k instances` / `tool error at k instances` | `verify --prove` (`cli/src/verify/escalate.rs`) | For a rule BFS passed and the prover left unproved, BFS on its cone at one and two more instances per entity. `counterexample` there fails the run, as does `tool error`, the exact cone's counterexample that is not one it vouches for (`error[TraceFault]`). A `counterexample` is a violation of `T_{β'}(M)` for some larger `β'` under the conditions of `counterexample` above. A counterexample the cone cannot vouch for, one that runs a use case without its event or creates more instances than the cone counts, is decided again (`recheck_on`) and its instances are printed: `k` is one number when every entity of the cone that decided has it, else each entity's own, as `ok at Loan=3 Member=2 instances` (claim A25). |
| `decided` | prose, design notes | Not printed as a verdict. A check is decided when its verdict is `ok` or `counterexample`. |

`stopped at the memory limit` and `stopped at the state cap` describe why a run is
`not decided`; they are not separate verdicts.

<a id="d25"></a>**D25 (Deadlock finding).** For an entity `E`, a lifecycle column `v` of `E`,
and a slot `k`, a reachable state `s` of the explored system with row `k` present is
*stuck at `v`* when no path from `s` takes an edge that changes `v` at `k` or deletes row
`k` (`findings.rs::leave_cells`, over the predecessor lists of the explored graph, and
`leave_sweeping`, which finds the same states from the run's own moves where the run's
memory pool has no room for those lists). A value `x` of `v` is *open* when `@end`
does not name it and some `transitions` arm of `v` leads from `x` to a value other than `x`
(`findings.rs::open_states`, which `::deadlocks` calls, keeps a value only when `has_way_on`
holds of its `exits`).
Every other value is an end state: one `@end` names, one no arm leaves, one whose only arms
lead back to itself, and one whose only way out is a use case that deletes the row. Such a
value gets no deadlock finding, even where a state holds it with no path out.
`Deadlock_<E>_<v>_<x>` reports the first reachable state, in BFS order, that is stuck at `v`
with row `k` holding an open value `x`. A deletion counts as leaving `x` only once `x` is
open: it is one of the edges `leave_cells` reads, never what makes `x` open. The definition reads
paths, not single steps: a state whose only paths run forever through steps that leave `v`
and row `k` alone, a silent cycle, is stuck exactly as a state with no step left is. This is
on purpose. It is the reading the cone reduction keeps, since a divergence-blind stuttering
bisimulation keeps whether a path reaches an edge that changes `T_v` ([cones.md, A8,
consequence 3](./cones.md#the-reduction-by-an-independent-sub-lifecycle)) and does not keep
whether a state has a successor. TLC's
deadlock, the `Deadlock_<E>_<v>_<x>` invariant of the exported `StateModel_` module
(`crates/rdra-ish-emit/src/tla/module.rs::state_checks`), is the other reading: a state with no
step left that changes a variable of the column's cone. The two differ on a silent
cycle whose steps change the column's cone, and `cli/tests/engine_equivalence.rs::tlc_alone_misses_a_deadlock_while_its_cone_cycles` holds such a case.

---

## Remarks on the definitions

- **Lowest-slot creation is a canonical choice.** D7 creates in index order. The TLA+ module
  does the same (`FirstAbsent`). The z3 encoding lets a creation take any absent row
  (`formal-verification.md`, "Proofs for any number of rows"), which only adds steps.
- **A latch, not a queue.** D11's latch lets a handler run any number of times after one
  raise, and a raiser never waits. For safety this over-approximates every consuming
  delivery. It can hide only a liveness or reachability finding that needs "one run per
  raise", which `.counted(k)` states.
- **The definitions are parametric in `β`.** `n` enters D2 (key domains, and one component per slot), D4 (Identity
  starts, and the parent slots of an Any start), D5, D6 (the existing row a guard reads of an entity the step does not bind), D9 (the
children a delete guard ranges over), D16 to D22 and D25 (a binder or a slot ranges over the
slots), and D7 (slots). `m` enters D2 (Int domains), D8 (`present` on a number, and the
  guard `c[p] + k ≤ m` of an addition), and D12 (`Tick`). Nothing else depends on `β` but D1's own conditions on it. Theme (b)'s Lemma U₀ lists those of D1 to D12, and Lemma U
rests on U₀.
