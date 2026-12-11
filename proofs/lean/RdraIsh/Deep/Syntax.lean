/-!
# A deep embedding of the language: syntax

The first fragment of the lifecycle language as data, so that its meaning can be defined by
a function (`Deep/Semantics.lean`) and theorems can be stated over every model of the
fragment rather than over one transition system at a time. The shapes follow the semantic
reference of the Rust code (`semref/interp.rs::RefModel`), which reads the same fragment and
more from the `SemanticModel`; the definitions they denote are D1 to D16 of
docs/theory/semantics.md.

The fragment, `Core₅`:

- entities with Enum, Bool and Int columns, each with or without `@null` and a default, and
  `@null` columns of any other type, which hold only `null` or `present` (D2, D3);
- one action per use case, on one entity: `creates`, `updates` or `deletes`, a guard on the
  row, and per written column the values it may take: a value or `present` from `sets`, each
  with an optional `.when` guard, or the arms of `transitions` (D6 to D8);
- the row rules `forbidden`, `invariant(..).when(..).then(..)`, `required` and `exclusive` on
  one entity (D16);
- `relate` keys of shape N:1, 1:N and 1:1, at most one between two entities and none from an
  entity to itself: the owner of each child slot (D2), how it starts (D4), the parent a
  created child is bound to on a mandatory key (D7, D8), the delete guard of a restricting key
  (D9), and the rules `Unique_*`, `MinCard_*`, `MaxCard_*` and `DanglingKey_*` (D16);
- guards that read other rows (D6, "Conditions as guards"): the parent a step's row names, a
  child that names it, or a present row of an entity no key joins to it, each with the
  quantifiers `.has`, `.none`, `.at_most`, `.at_least` and `.exactly` over the rows linked to
  the row read (D5), and the quantifier rules `Quantifier_*` (D16);
- variation columns: a pre-existing slot starts at any value of its variation (D4, clause 2), a
  created row forks over the values of a variation column the step does not write, and
  `chooses` lists the values a step may give (D8);
- copies, `sets(UC, E.c == F.d)`, from another column of the step's row or from the parent it
  names (D8);
- use cases that write two entities one key joins (one transaction group, D6): a created child
  takes the other row as its owner, an existing child moves to a created parent (under
  `.optional()`, only an unlinked one), and an existing child beside an update or delete of the
  parent must belong to it (D7, D8); a delete of the parent spares a child the same step
  deletes (D9);
- split use cases (D10): a use case whose writes form `k ≥ 2` transaction groups, each step on
  one entity, with the run mark each row of an entity a step before the last writes: step 1
  binds rows in no run, step `i` binds the rows step `i - 1` left (`Earlier`), and the last
  step ends the run;
- `after(UC).assert` (D17), read after every step of the use case's last action that changes
  the state: on a row the step binds, on the row the `.along(…)` path of a guard of the use
  case joins to one, existentially, or on every present row;
- guards along `.along(…)` paths of any length, plain or ending in a brace
  `.along(A, B, {C, D})` (D6): `Model.paths`, apart from the actions they guard, each a list of
  nodes, a row the step binds (the parent the other row of a two-entity step names among them)
  or a witness, each hanging off an earlier one by a hop's key; and `.when` guards of writes
  along such paths, a read (`At.along`) of a path of `Model.paths` marked `onWrite`.

`Core₀` is the fragment without keys and with guards on the step's row only; `Core₁` adds the
keys, `Core₂` the guards on other rows and the quantifiers, `Core₃` the variations and copies.
None of them has a guard along a path (`Model.pathFree`).

Left for later fragments: a step of a split use case that writes two entities, copies from
the other row a step writes or an earlier step's row, events, `drives`, the clock and
multi-entity rules. The temporal properties (D19 to D22) are `Model.props`, which nothing that
builds the transition system reads; `Deep/Temporal.lean` gives their meaning.
docs/design/lean-deep-embedding.md gives the order.

Columns and entities are referred to by their index in the model's lists, as the Rust
reference does; names are kept for printing and for comparing with the Rust code.
-/

namespace RdraIsh.Deep

/-- A value of a column (D2). `present` is the one non-null value of a column the lifecycle
reads only as null or not; `enum` holds the value's name. -/
inductive Val where
  | null
  | present
  | bool (b : Bool)
  | enum (name : String)
  | int (n : Int)
  deriving DecidableEq, Repr, Inhabited, Hashable

/-- The type of a column as the lifecycle reads it (D2). `opaque` is a `@null` column of a type
with no other lifecycle value: a String, or an Int-like column not read as a number. -/
inductive Ty where
  | enum (values : List String)
  /-- A column typed by a `variation`: its values (D2). -/
  | variation (values : List String)
  | bool
  | int
  | opaque
  deriving DecidableEq, Repr

structure Col where
  name : String
  ty : Ty
  nullable : Bool
  /-- The `@default`, as a value of the column (D3 reads it). -/
  default : Option Val := none
  deriving DecidableEq, Repr

/-- A `relate` key of a child entity: its owner (D2). The shape fields are the key's, as the
language reference reads `relate(Child, Parent, …)`. -/
structure Key where
  /-- The parent entity, by index. -/
  parent : Nat
  /-- `.optional()`: the owner may be unlinked (`none`). -/
  optional : Bool := false
  /-- A 1:1 key: no two children name one parent slot. -/
  unique : Bool := false
  /-- A child-side minimum of 1 (`1..*:1`, `1..1:1`): every parent slot has a child. -/
  minOne : Bool := false
  /-- A child-side maximum `hi` from 2 to 255. -/
  most : Option Nat := none
  /-- `.on_delete` unset, `restrict` or `no_action`: a delete of the parent waits until no
  present child names it (D9). -/
  restricts : Bool := true
  /-- `.role(r)`, which names the key's rules; the parent's name without one. -/
  role : Option String := none
  deriving DecidableEq, Repr

structure Ent where
  name : String
  cols : List Col
  /-- The keys whose child this entity is. -/
  keys : List Key := []
  deriving DecidableEq, Repr

inductive Op where
  | eq | ne | lt | le | gt | ge
  deriving DecidableEq, Repr

/-- The right-hand side of a comparison on a row: a literal, a set (`in` when the flag is
true, `not in` when false), or another column of the same row, by index. -/
inductive Rhs where
  | lit (v : Val)
  | set (isIn : Bool) (vs : List Val)
  | col (i : Nat)
  deriving DecidableEq, Repr

/-- A comparison of column `col` of a row (D5). -/
structure Atom where
  col : Nat
  op : Op
  rhs : Rhs
  deriving DecidableEq, Repr

/-- A predicate on one row (D5): comparisons under `not`, `and` and `or`. -/
inductive Expr where
  | atom (a : Atom)
  | not (e : Expr)
  | and (a b : Expr)
  | or (a b : Expr)
  | tt
  deriving DecidableEq, Repr

/-- How a quantifier compares its count of matching linked rows (D5). -/
inductive Count where
  /-- `.has`: at least one. -/
  | has
  /-- `.none`: none. -/
  | none
  | atMost (n : Nat)
  | atLeast (n : Nat)
  | exactly (n : Nat)
  deriving DecidableEq, Repr

/-- How a quantifier's rows link to the row it hangs off (D6). -/
inductive Linked where
  /-- The counted entity's key `key` names the row. -/
  | down (key : Nat)
  /-- The row's key `key` names the counted row. -/
  | up (key : Nat)
  /-- No key joins the two: every present row. -/
  | every
  deriving DecidableEq, Repr

/-- `.has/.none/.at_most/.at_least/.exactly(R.c …)`: the present rows of `ent` linked to a row
that match `body`, counted on the pre-state (D5, D6). -/
structure Quant where
  count : Count
  ent : Nat
  linked : Linked
  body : Expr := .tt
  deriving DecidableEq, Repr

/-- Which row a guard's atoms on one entity read (D6, "Conditions as guards"). -/
inductive At where
  /-- The step's row: the post-state of a created row, the pre-state otherwise. -/
  | param
  /-- The parent the step's row names on its key `key`, which must be present. -/
  | parent (key : Nat)
  /-- Some present row of `ent` whose key `key` names the step's row. -/
  | child (ent key : Nat)
  /-- Some present row of `ent`, which no key joins to the step's row. -/
  | free (ent : Nat)
  /-- The other row a two-entity step writes: the post-state when created, else the pre-state. -/
  | other
  /-- The `.along(…)` path `Model.paths[i]` of a write's `.when` guard (D6, D8): it holds when
  that path does, read on the rows the step binds as an action's path is (`Model.pathsOk`). A
  read with this place has no atoms or quantifiers of its own. -/
  | along (i : Nat)
  deriving DecidableEq, Repr

/-- The atoms of a guard on one entity, the row they read, and the quantifiers that hang off
that row. -/
structure Read where
  place : At := .param
  body : Expr := .tt
  quants : List Quant := []
  deriving DecidableEq, Repr

/-- A guard: a conjunction of reads. -/
abbrev Guard := List Read

/-- A guard on the step's row alone. -/
def Guard.row (e : Expr) : Guard := [{ body := e }]

inductive Kind where
  | create | update | delete
  deriving DecidableEq, Repr

/-- Where a copy reads its value (D8, `sets(UC, E.c == F.d)`): column `col` of the step's own
row, or column `col` of the parent its key `key` names. -/
inductive Src where
  | own (col : Nat)
  | parent (key col : Nat)
  deriving DecidableEq, Repr

/-- One way a written column may change (D8). A `sets` line writes a value, or `present`
(`isPresent`), under an optional `.when` guard; a `transitions` arm moves the column from
`source` to its value, under an optional guard. -/
structure Choice where
  val : Val
  /-- `sets(UC, E.c == present)`: any non-null value of the column's domain. -/
  isPresent : Bool := false
  /-- The `.when` body; read on the post-state of a created row, the pre-state otherwise. -/
  guard : Option Guard := none
  /-- For a `transitions` arm: the value the column holds before the step. -/
  source : Option Val := none
  /-- A copy: the value is read from `copy` instead of `val`. -/
  copy : Option Src := none
  deriving DecidableEq, Repr

/-- A write of one column: its index and the ways it may change. A step takes one of them;
none applies, and the step has no successor, when every choice is filtered out. -/
structure Write where
  col : Nat
  choices : List Choice
  deriving DecidableEq, Repr

/-- How the two rows of a two-entity step are joined (D6): the step's main row is the child
on its key `key` (`childOf`), or the other row is the child on its key `key` (`parentOf`). -/
inductive Link where
  | childOf (key : Nat)
  | parentOf (key : Nat)
  deriving DecidableEq, Repr

/-- The second row of a use case that writes two entities one key joins. -/
structure Other where
  ent : Nat
  kind : Kind
  writes : List Write := []
  link : Link
  deriving DecidableEq, Repr

/-- How a row of an `.along(…)` path joins the row before it (D6): the row before names it on
its key `key` (`up`), or it names the row before on its own key `key` (`down`). `ent` is the
entity of the row the hop reaches. -/
inductive Hop where
  | up (key ent : Nat)
  | down (ent key : Nat)
  deriving DecidableEq, Repr

/-- The entity of the row a hop reaches. -/
def Hop.ent : Hop → Nat
  | .up _ e => e
  | .down e _ => e

/-- A row the last step of a use case binds, which an `after` assertion reads (D17): the step's
row, the other row of a two-entity step, the parent the step's row names on its key `key`
(bound by the step, D7 `Parent`), the row of entity `ent` an earlier step of a split use case
wrote (D10 `Earlier`), or the parent of entity `parent` the other row of a two-entity step
names on its key `key` (bound as the step's row's is). -/
inductive Bound where
  | param
  | other
  | parent (key : Nat)
  | earlier (ent : Nat)
  | otherParent (key parent : Nat)
  deriving DecidableEq, Repr

/-- A row of a guard's `.along(…)` path (D6): one the step binds (`Bound`, read as the guard
reads it: the step's row, the other row, or the parent either names; never an earlier row), or
a witness, some present row of `ent` in the pre-state. -/
inductive PathRow where
  | bound (b : Bound)
  | witness (ent : Nat)
  deriving DecidableEq, Repr

/-- One row of a guard's `.along(…)` path (D6): the row, the atoms on it, and the node it hangs
off, earlier in the path's list, with the hop from that node's row to this one; `none` for a
node that hangs off none (the first, or an entity the body compares off the path). A path that
ends in a brace `.along(A, B, {C, D})` hangs each braced entity off the entity before the brace,
so a node list is a forest, not only a chain. -/
structure PathNode where
  row : PathRow
  body : Expr := .tt
  link : Option (Nat × Hop) := none
  deriving DecidableEq, Repr

/-- A guard's `.along(…)` path: it holds when some choice of a row per witness, all at once,
links every node to the one it hangs off and meets every node's atoms (`State.nodesHold`). -/
abbrev PathGuard := List PathNode

/-- The `.along(…)` path `nodes` of an `applies_to` guard of action `Model.acts[act]`, or with
`step = some n` of step `n` of split use case `Model.splits[act]`, read with the action's
`guard` on the same rows (`Model.pathsOk`). With `onWrite`, the path of a `.when` guard of one
of the action's writes instead, read where a choice's guard names it (`At.along`) and not by
`Model.pathsOk`. -/
structure GuardPath where
  act : Nat
  step : Option Nat := none
  nodes : PathGuard
  onWrite : Bool := false
  deriving DecidableEq, Repr

/-- The action of a use case on one entity, or on two one key joins (D6). -/
structure Act where
  name : String
  ent : Nat
  kind : Kind
  /-- The `applies_to` guards, read on the pre-state of an updated or deleted row and the
  post-state of a created one. -/
  guard : Guard := []
  writes : List Write := []
  /-- The second row, for a use case that writes two entities. -/
  other : Option Other := none
  deriving DecidableEq, Repr

/-- What a state rule says (D16). `row e φ`: `φ` holds on every present slot of entity `e`.
The others are the rules key `k` of child entity `c` adds; every slot they count is present,
and an unlinked owner names no slot. -/
inductive Body where
  | row (ent : Nat) (body : Expr)
  /-- `Unique_*`: no two children name one parent slot. -/
  | unique (child key : Nat)
  /-- `MinCard_*`: every parent slot has a child that names it. -/
  | minCard (child key : Nat)
  /-- `MaxCard_*`: no parent slot has more than `most` children that name it. -/
  | maxCard (child key most : Nat)
  /-- `DanglingKey_*`: every child names a present parent slot, or none under `.optional()`. -/
  | dangling (child key : Nat)
  /-- `Quantifier_*`, `invariant(E).when(g…).has/none/…(R …)`: on every present slot of `ent`
  where `guard` holds, the quantifier `q` from that slot holds. -/
  | quant (ent : Nat) (guard : Expr) (q : Quant)
  deriving DecidableEq, Repr

structure Rule where
  name : String
  body : Body
  deriving DecidableEq, Repr

/-- `forbidden(E, c₁, …, cᵣ)`: `¬(c₁ ∧ … ∧ cᵣ)` (D16). -/
def Rule.forbidden (name : String) (ent : Nat) (cs : List Expr) : Rule :=
  { name, body := .row ent (.not (cs.foldr .and .tt)) }

/-- `required(E, c₁, …, cᵣ)`: `c₁ ∧ … ∧ cᵣ`. -/
def Rule.required (name : String) (ent : Nat) (cs : List Expr) : Rule :=
  { name, body := .row ent (cs.foldr .and .tt) }

/-- `invariant(E).when(g…).then(r…)`: `(g₁ ∧ …) ⇒ (r₁ ∧ …)`. -/
def Rule.invariant (name : String) (ent : Nat) (gs rs : List Expr) : Rule :=
  { name, body := .row ent (.or (.not (gs.foldr .and .tt)) (rs.foldr .and .tt)) }

/-- `exclusive(E, c₁, …, cᵣ)`: no two of the conditions hold together. -/
def Rule.exclusive (name : String) (ent : Nat) (cs : List Expr) : Rule :=
  let pairs := cs.zipIdx.flatMap fun (c, i) =>
    (cs.drop (i + 1)).map fun d => Expr.not (.and c d)
  { name, body := .row ent (pairs.foldr .and .tt) }

/-- A use case whose writes form `k ≥ 2` transaction groups (D10): its steps `UC_1 … UC_k`, in
order, each an action on one entity (`Act.other` is not read). A condition applied to the use
case guards step 1 only, so later steps carry their own guards. -/
structure Split where
  name : String
  steps : List Act
  deriving DecidableEq, Repr

/-- One part of `after(UC).assert(ψ)` (D17), read on the state after the step:

- `row b φ`: `φ` on a row the step binds;
- `along b hops`: some present row per hop, each linked to the row before it by its hop, the
  first to the bound row `b`, meets the hop's atoms: the row a guard's `.along(…)` path joins
  to `b`, read existentially, as the guard reads its path;
- `every e φ`: `φ` on every present row of entity `e`, which the step does not bind and no
  guard's path joins. These are bound outside the witnesses, so an assertion with one whose
  entity has no present row holds. -/
inductive AfterRead where
  | row (place : Bound) (body : Expr)
  | along (start : Bound) (hops : List (Hop × Expr))
  | every (ent : Nat) (body : Expr)
  deriving DecidableEq, Repr

/-- The use case an `after` assertion is on: `Model.acts[i]`, or the last step of split use
case `Model.splits[u]`. -/
inductive Anchor where
  | act (i : Nat)
  | split (u : Nat)
  deriving DecidableEq, Repr

/-- `after(UC).assert(ψ)` (D17): `ψ`, as its reads, holds after every step of the use case's
last action that changes the state. -/
structure After where
  name : String
  anchor : Anchor
  reads : List AfterRead
  deriving DecidableEq, Repr

/-! ## Temporal properties (D19 to D22) -/

/-- An operand of a property (semantics.md, "Temporal properties"): a formula over the rows its
binders bind, each comparison on one binder's row. `atom k x` reads `x` (D5) on the row
binder `k` binds, whatever its existence. -/
inductive PExpr where
  | atom (binder : Nat) (x : Expr)
  | not (e : PExpr)
  | and (a b : PExpr)
  | or (a b : PExpr)
  | tt
  deriving DecidableEq, Repr

/-- One owner equality of a property's `.along(…)` link (semantics.md, "Temporal
properties"): the row binder `child` binds names the row binder `parent` binds on its key
`key`. -/
structure PLink where
  child : Nat
  key : Nat
  parent : Nat
  deriving DecidableEq, Repr

/-- The form of a property (D19, D21, D22), with its operands. `unchanged` lists its columns as
(binder, column) pairs; its `.when` is `PExpr.tt` without one. -/
inductive PKind where
  | always (x : PExpr)
  | eventually (x : PExpr)
  | leadsTo (x y : PExpr)
  | stable (p : PExpr)
  | unchanged (cols : List (Nat × Nat)) (when : PExpr)
  | precedes (p q : PExpr)
  | canReach (g : PExpr)
  deriving DecidableEq, Repr

/-- A property (semantics.md, "Temporal properties"): its binders, each an entity by
index, the owner equalities of its link (none without `.along`), its form, and `.present()`
on a goal (D21). Its `.fair(…)` is not kept: the deep embedding decides a property under
`WF_vars(Next)` alone
(docs/theory/refinement.md, "The liveness transfer"). -/
structure Property where
  name : String
  binders : List Nat
  links : List PLink := []
  kind : PKind
  present : Bool := false
  deriving DecidableEq, Repr

/-- A model of the fragment. An entity is created when some action creates it, and
pre-existing otherwise (D4). `rules` are the written rules; the rules the keys add are
`Model.keyRules`. -/
structure Model where
  ents : List Ent
  acts : List Act
  rules : List Rule := []
  /-- The split use cases (D10), apart from `acts`. -/
  splits : List Split := []
  /-- The `after` assertions (D17). -/
  afters : List After := []
  /-- The `.along(…)` paths of the actions' guards (D6). A model with one is outside the
  local-check fragments (`Model.pathFree`). -/
  paths : List GuardPath := []
  /-- The temporal properties (D19 to D22), read by `Deep/Temporal.lean` and by nothing that
  builds the transition system. -/
  props : List Property := []
  deriving DecidableEq, Repr

/-- A bound (D1): slots per entity, by index, and the top `m` of the integer range `0..m`. -/
structure Bounds where
  slots : Nat → Nat
  intMax : Nat

end RdraIsh.Deep
