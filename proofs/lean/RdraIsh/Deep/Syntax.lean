/-!
# A deep embedding of the language: syntax

The first fragment of the lifecycle language as data, so that its meaning can be defined by
a function (`Deep/Semantics.lean`) and theorems can be stated over every model of the
fragment rather than over one transition system at a time. The shapes follow the semantic
reference of the Rust code (`semref/interp.rs::RefModel`), which reads the same fragment and
more from the `SemanticModel`; the definitions they denote are D1 to D16 of
docs/theory/semantics.md.

The fragment, `Core₀`:

- entities with Enum, Bool and Int columns, each with or without `@null` and a default, and
  `@null` columns of any other type, which hold only `null` or `present` (D2, D3);
- one action per use case, on one entity: `creates`, `updates` or `deletes`, a guard on the
  row, and per written column the values it may take: a value or `present` from `sets`, each
  with an optional `.when` guard, or the arms of `transitions` (D6 to D8);
- the row rules `forbidden`, `invariant(..).when(..).then(..)`, `required` and `exclusive` on
  one entity (D16).

Left for later fragments: keys and owners, quantifiers, variations and `chooses`, copies,
split use cases and run marks, events, `drives`, the clock, multi-entity rules, `after`
assertions and temporal properties. docs/design/lean-deep-embedding.md gives the order.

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

structure Ent where
  name : String
  cols : List Col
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

inductive Kind where
  | create | update | delete
  deriving DecidableEq, Repr

/-- One way a written column may change (D8). A `sets` line writes a value, or `present`
(`isPresent`), under an optional `.when` guard; a `transitions` arm moves the column from
`source` to its value, under an optional guard. -/
structure Choice where
  val : Val
  /-- `sets(UC, E.c == present)`: any non-null value of the column's domain. -/
  isPresent : Bool := false
  /-- The `.when` body; read on the post-state of a created row, the pre-state otherwise. -/
  guard : Option Expr := none
  /-- For a `transitions` arm: the value the column holds before the step. -/
  source : Option Val := none
  deriving DecidableEq, Repr

/-- A write of one column: its index and the ways it may change. A step takes one of them;
none applies, and the step has no successor, when every choice is filtered out. -/
structure Write where
  col : Nat
  choices : List Choice
  deriving DecidableEq, Repr

/-- The action of a use case on one entity (D6). -/
structure Act where
  name : String
  ent : Nat
  kind : Kind
  /-- The `applies_to` guards, read on the pre-state of an updated or deleted row and the
  post-state of a created one. -/
  guard : Expr := .tt
  writes : List Write := []
  deriving DecidableEq, Repr

/-- A row rule: its body holds on every present slot of `ent` (D16). The written forms are
encoded into `body` by `Rule.forbidden` and the others below. -/
structure Rule where
  name : String
  ent : Nat
  body : Expr
  deriving DecidableEq, Repr

/-- `forbidden(E, c₁, …, cᵣ)`: `¬(c₁ ∧ … ∧ cᵣ)` (D16). -/
def Rule.forbidden (name : String) (ent : Nat) (cs : List Expr) : Rule :=
  { name, ent, body := .not (cs.foldr .and .tt) }

/-- `required(E, c₁, …, cᵣ)`: `c₁ ∧ … ∧ cᵣ`. -/
def Rule.required (name : String) (ent : Nat) (cs : List Expr) : Rule :=
  { name, ent, body := cs.foldr .and .tt }

/-- `invariant(E).when(g…).then(r…)`: `(g₁ ∧ …) ⇒ (r₁ ∧ …)`. -/
def Rule.invariant (name : String) (ent : Nat) (gs rs : List Expr) : Rule :=
  { name, ent, body := .or (.not (gs.foldr .and .tt)) (rs.foldr .and .tt) }

/-- `exclusive(E, c₁, …, cᵣ)`: no two of the conditions hold together. -/
def Rule.exclusive (name : String) (ent : Nat) (cs : List Expr) : Rule :=
  let pairs := cs.zipIdx.flatMap fun (c, i) =>
    (cs.drop (i + 1)).map fun d => Expr.not (.and c d)
  { name, ent, body := pairs.foldr .and .tt }

/-- A model of the fragment. An entity is created when some action creates it, and
pre-existing otherwise (D4). -/
structure Model where
  ents : List Ent
  acts : List Act
  rules : List Rule := []
  deriving DecidableEq, Repr

/-- A bound (D1): slots per entity, by index, and the top `m` of the integer range `0..m`. -/
structure Bounds where
  slots : Nat → Nat
  intMax : Nat

end RdraIsh.Deep
