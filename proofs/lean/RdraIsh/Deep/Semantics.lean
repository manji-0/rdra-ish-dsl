import RdraIsh.LTS
import RdraIsh.Deep.Syntax

/-!
# A deep embedding of the language: semantics

The meaning of a `Core₅` model at a bound, as docs/theory/semantics.md defines it: the
domains and base values of D2 and D3, the initial states of D4, the predicate reading of D5,
the bindings of D7, the successors of D8 and the delete guards of D9, assembled into the
transition system of D13 as an `LTS`, the structure the abstract theorems of this project are
stated over. A state rule holds as D16 says, and `Model.keyRules` lists the rules the keys
add.

Everything here is a function that Lean can run: `Model.succ` lists the successors of a
state and `Model.explore` the states a bounded search reaches, so a model can be read and
explored here as the Rust code explores it. `Model.lts` gives the same steps as relations,
for proofs.
-/

namespace RdraIsh.Deep

/-- The existence of a slot (D2): `Exists(E)[i]`. -/
inductive Ex where
  | absent | present | deleted
  deriving DecidableEq, Repr, Hashable, Inhabited

/-- One slot of an entity: its existence, a value per column in declaration order, and per key
of the entity (`Ent.keys`) its owner: the parent slot it names, `none` when unlinked (D2). -/
structure Row where
  ex : Ex
  vals : List Val
  owners : List (Option Nat) := []
  /-- Per split use case, by index in `Model.splits`, the run mark of the row (D2, D10): the last
  finished step of a pending run, `0` for none. Trailing zeros are left out, so two rows with
  the same marks are equal. -/
  runs : List Nat := []
  deriving DecidableEq, Repr, Hashable, Inhabited

/-- A state (D2): per entity, by index, a row per slot. -/
abbrev State := List (List Row)

/-! ## Domains and base values -/

/-- The domain of a column at integer bound `m` (D2): its declared values, `false`/`true`,
`0..m`, or `present`, with `null` first under `@null`; a variation column's domain is its
values, `@null` or not. -/
def Col.domain (m : Nat) (c : Col) : List Val :=
  let core := match c.ty with
    | .enum vs => vs.map Val.enum
    | .variation vs => vs.map Val.enum
    | .bool => [.bool false, .bool true]
    | .int => (List.range (m + 1)).map fun (k : Nat) => Val.int (Int.ofNat k)
    | .opaque => [.present]
  match c.ty with
  | .variation _ => core
  | _ => if c.nullable then .null :: core else core

/-- The base value of a column (D3): its `@default`; else `null` under `@null`; else the first
Enum value, `false` or `0`. On a `{null, present}` column a non-null default gives `present`.
A variation column's base is its `@default`, else its first value, `@null` or not. -/
def Col.base (c : Col) : Val :=
  match c.default with
  | some v =>
    match c.ty with
    | .opaque => if v = .null then .null else .present
    | _ => v
  | none =>
    match c.ty with
    | .variation (v :: _) => .enum v
    | .variation [] => .null
    | _ =>
      if c.nullable then .null
      else match c.ty with
        | .enum (v :: _) => .enum v
        | .bool => .bool false
        | .int => .int 0
        | _ => .null

/-- The values of a variation column, `none` for any other column. -/
def Col.variationValues (c : Col) : Option (List Val) :=
  match c.ty with
  | .variation vs => some (vs.map Val.enum)
  | _ => none

/-- The values of an absent or deleted slot of `e` (D3). -/
def Ent.baseVals (e : Ent) : List Val := e.cols.map Col.base

/-- The base value of an owner (D3): unlinked under `.optional()`, parent slot 0 otherwise. -/
def Key.base (k : Key) : Option Nat := if k.optional then none else some 0

def Ent.baseOwners (e : Ent) : List (Option Nat) := e.keys.map Key.base

/-! ## Initial states -/

/-- Some row of action `a`, its main row or the other row of a two-entity step, is of entity
`i` and kind `kind`. -/
def Act.writesAs (a : Act) (i : Nat) (kind : Kind) : Bool :=
  (a.ent == i && a.kind == kind) || (a.other.any fun o => o.ent == i && o.kind == kind)

/-- Every action of the model: the use cases' and the steps of the split use cases. -/
def Model.allActs (M : Model) : List Act := M.acts ++ M.splits.flatMap (·.steps)

/-- Entity `i` is created: some action creates it (D4). -/
def Model.created (M : Model) (i : Nat) : Bool :=
  M.allActs.any (·.writesAs i .create)

/-- Every way to pick one element of each list. -/
def cartesian {α : Type} : List (List α) → List (List α)
  | [] => [[]]
  | xs :: rest => xs.flatMap fun x => (cartesian rest).map (x :: ·)

/-- The owners slot `i` of entity `e` may start with on key `k` (D4, clause 3). The owner of
a created entity, and an `.optional()` owner whose parent is created, start at base
(**Base**). Otherwise a 1:1 key or one with a child-side minimum of 1 has slot `i` owned by
parent slot `i` (**Identity**), and any other key takes any parent slot, or `none` under
`.optional()`, chosen per slot (**Any**). -/
def Model.starts (M : Model) (β : Bounds) (e i : Nat) (k : Key) : List (Option Nat) :=
  if M.created e || (k.optional && M.created k.parent) then [k.base]
  else if k.unique || k.minOne then [some i]
  else (if k.optional then [none] else []) ++ (List.range (β.slots k.parent)).map some

/-- The values slot of entity `e` starts with (D4, clause 2): on a pre-existing slot, every
variation column takes any value of its variation, chosen per slot; every other column is at
base. -/
def Model.startVals (M : Model) (ei : Nat) (e : Ent) : List (List Val) :=
  cartesian <| e.cols.map fun c =>
    match c.variationValues with
    | some vs => if M.created ei then [c.base] else vs
    | none => [c.base]

/-- The initial states (D4): absent slots of a created entity and present slots of a
pre-existing one, at base values but for the variation columns of `Model.startVals`, with
every owner by `Model.starts`; `I_β(M)` is the product of these choices. -/
def Model.inits (M : Model) (β : Bounds) : List State :=
  cartesian <| M.ents.zipIdx.map fun (e, ei) =>
    cartesian <| (List.range (β.slots ei)).map fun i =>
      (M.startVals ei e).flatMap fun vals =>
        (cartesian (e.keys.map (M.starts β ei i))).map fun owners =>
          { ex := if M.created ei then .absent else .present, vals, owners }

/-! ## Predicates -/

/-- An order comparison of two values (D5): both integers, else false; `null` is never
ordered. -/
def ordered (op : Op) (x y : Val) : Bool :=
  match x, y with
  | .int a, .int b =>
    match op with
    | .lt => decide (a < b)
    | .le => decide (a ≤ b)
    | .gt => decide (a > b)
    | .ge => decide (a ≥ b)
    | .eq => decide (a = b)
    | .ne => decide (a ≠ b)
  | _, _ => false

/-- A column's value `x` equals literal `v` (D5): the literal `present` asks about null itself
and holds on every non-null value, of a column of any type (`col == present`); any other
literal is equal only to itself. -/
def eqLit (x v : Val) : Bool :=
  if v == .present then x != .null else x == v

/-- A comparison of a column's value `x` with a literal (D5): `null` is `==` only to `null`
(`col == null` holds on `null`) and `!=` to every other value. -/
def cmpLit (op : Op) (x v : Val) : Bool :=
  match op with
  | .eq => eqLit x v
  | .ne => !eqLit x v
  | _ => ordered op x v

/-- A comparison of two columns of a row (D5, "Two columns"): `==` holds only when both are
non-null and equal, as in SQL, and `!=` is its negation, so two null columns are not equal and
a null column meets every `!=` (language reference, "Null"). -/
def cmpCols (op : Op) (x y : Val) : Bool :=
  match op with
  | .eq => x != .null && y != .null && x == y
  | .ne => !(x != .null && y != .null && x == y)
  | _ => ordered op x y

/-- The value of column `i` of a row; `null` past its columns. -/
def Row.get (r : Row) (i : Nat) : Val := r.vals.getD i .null

def Atom.eval (r : Row) (a : Atom) : Bool :=
  let x := r.get a.col
  match a.rhs with
  | .lit v => cmpLit a.op x v
  | .set isIn vs => vs.any (eqLit x) == isIn
  | .col j => cmpCols a.op x (r.get j)

/-- A predicate on a row, in two-valued logic (D5). -/
def Expr.eval (r : Row) : Expr → Bool
  | .atom a => a.eval r
  | .not e => !e.eval r
  | .and a b => a.eval r && b.eval r
  | .or a b => a.eval r || b.eval r
  | .tt => true

/-- A predicate on a row reads its values alone. -/
theorem Expr.eval_vals {x y : Row} (h : x.vals = y.vals) : ∀ φ : Expr, φ.eval x = φ.eval y
  | .atom a => by simp [Expr.eval, Atom.eval, Row.get, h]
  | .not φ => by simp [Expr.eval, Expr.eval_vals h φ]
  | .and φ ψ => by simp [Expr.eval, Expr.eval_vals h φ, Expr.eval_vals h ψ]
  | .or φ ψ => by simp [Expr.eval, Expr.eval_vals h φ, Expr.eval_vals h ψ]
  | .tt => rfl

/-! ## Steps -/

/-- The rows of entity `e` in `s`. -/
def State.rows (s : State) (e : Nat) : List Row := s.getD e []

/-- The row of slot `i` of entity `e`; an absent row past the slots. -/
def State.row (s : State) (e i : Nat) : Row := (s.rows e).getD i { ex := .absent, vals := [] }

/-- The present slots of entity `p`. -/
def State.presentSlots (s : State) (p : Nat) : List Nat :=
  (List.range (s.rows p).length).filter fun j => (s.row p j).ex == .present

/-- The action reads the parent its row names on key `ki`: a guard, or the guard of a write's
choice, reads it (`At.parent ki`), or a copy reads a column of it. Such a step binds that
parent (D7 `Parent`), so a row it creates takes it as its owner, `.optional()` or not. -/
def Act.readsParent (a : Act) (ki : Nat) : Bool :=
  let reads (g : Guard) : Bool := g.any (·.place == .parent ki)
  reads a.guard || a.writes.any fun w => w.choices.any fun c =>
    (c.guard.map reads).getD false ||
      match c.copy with
      | some (.parent k _) => k == ki
      | _ => false

/-- The owners a created child's row may take, one list per key in key order (D7 `Parent`,
D8): on a mandatory key, or an `.optional()` one whose parent the step reads
(`Act.readsParent`), any present slot of the parent, which the step binds; on another
`.optional()` key, unlinked. Rows a step updates or deletes keep their owners, so for them this
is the base owners, which `Act.post` does not read. -/
def Act.ownerChoices (a : Act) (e : Ent) (s : State) : List (List (Option Nat)) :=
  if a.kind = .create then
    cartesian <| e.keys.zipIdx.map fun (k, ki) =>
      if k.optional && !a.readsParent ki then [none] else (s.presentSlots k.parent).map some
  else [e.baseOwners]

/-- Whether a quantifier's count meets its bound (D5). -/
def Count.ok : Count → Nat → Bool
  | .has, n => n ≥ 1
  | .none, n => n == 0
  | .atMost k, n => n ≤ k
  | .atLeast k, n => n ≥ k
  | .exactly k, n => n == k

/-- How many present rows of `q.ent` in `s` match `q.body` and link to row `row`, slot `slot`
(D5, D6): their key names it (`down`), its key names them (`up`), or every row (`every`). The
compared row itself counts when the two are one entity. -/
def State.linkedCount (s : State) (q : Quant) (slot : Nat) (row : Row) : Nat :=
  ((List.range (s.rows q.ent).length).filter fun j =>
    let x := s.row q.ent j
    x.ex == .present && q.body.eval x &&
      match q.linked with
      | .down k => x.owners.getD k none == some slot
      | .up k => row.owners.getD k none == some j
      | .every => true).length

/-! ## Guards along paths -/

/-- The row a guard's path binds (D6), from the step's row `now` at slot `slot` of entity `ent`
and the other row `other` of a two-entity step: the step's row, the other row, or the parent
the step's row names on key `k`, or the parent of entity `p` the other row names on its key `k`,
each of which must be present in the pre-state `s`. A guard reads no earlier row. -/
def Model.pathBound (M : Model) (s : State) (ent slot : Nat) (now : Row)
    (other : Option (Nat × Row)) : Bound → Option (Nat × Row)
  | .param => some (slot, now)
  | .other => other
  | .parent k =>
    match M.ents[ent]?.bind (·.keys[k]?), now.owners.getD k none with
    | some key, some p =>
      if (s.row key.parent p).ex == .present then some (p, s.row key.parent p) else none
    | _, _ => none
  | .otherParent k p =>
    match other with
    | some (_, ro) =>
      match ro.owners.getD k none with
      | some j => if (s.row p j).ex == .present then some (j, s.row p j) else none
      | none => none
    | none => none
  | .earlier _ => none

/-- Hop `h` links the row `r` at slot `i` to the row `x` at slot `j`: `r`'s key names `x`
(`up`), or `x`'s key names `r` (`down`). -/
def Hop.links : Hop → Nat × Row → Nat × Row → Bool
  | .up k _, (_, r), (j, _) => r.owners.getD k none == some j
  | .down _ k, (i, _), (_, x) => x.owners.getD k none == some i

/-- The rows a node may read: the one it binds, or every present row of its entity in `s`. -/
def State.candidates (s : State) (bound : Bound → Option (Nat × Row)) : PathRow → List (Nat × Row)
  | .bound b => (bound b).toList
  | .witness e => (s.presentSlots e).map fun j => (j, s.row e j)

/-- A node read on `x`, after the rows `chosen` for the nodes before it: `x` meets its atoms and
its hop links the row of the node it hangs off to `x`. -/
def PathNode.fits (n : PathNode) (chosen : List (Nat × Row)) (x : Nat × Row) : Bool :=
  n.body.eval x.2 &&
    match n.link with
    | none => true
    | some (p, h) => match chosen[p]? with
      | some y => h.links y x
      | none => false

/-- The nodes `ns` hold after the rows `chosen` for the nodes before them, and `k` holds of the
rows chosen for all: some candidate row per node, chosen in order, fits it (D6). -/
def State.nodesHoldK (s : State) (bound : Bound → Option (Nat × Row))
    (k : List (Nat × Row) → Bool) : List PathNode → List (Nat × Row) → Bool
  | [], chosen => k chosen
  | n :: ns, chosen =>
    (s.candidates bound n.row).any fun x => n.fits chosen x && s.nodesHoldK bound k ns (chosen ++ [x])

/-- A guard's path holds on the pre-state `s` (D6): some row for every witness, all chosen at
once, with the rows the step binds, links every node to the one it hangs off and meets every
node's atoms. -/
def State.nodesHold (s : State) (bound : Bound → Option (Nat × Row)) (ns : PathGuard) : Bool :=
  s.nodesHoldK bound (fun _ => true) ns []

/-! ## Guards -/

/-- One read of a guard, from the step's row `now` at slot `slot` of entity `ent`, with the
other rows and every count read on the pre-state `s` (D6). -/
def Model.readHolds (M : Model) (s : State) (ent slot : Nat) (now : Row)
    (other : Option (Nat × Row)) (rd : Read) : Bool :=
  let ok (j : Nat) (x : Row) :=
    rd.body.eval x && rd.quants.all fun q => q.count.ok (s.linkedCount q j x)
  match rd.place with
  | .param => ok slot now
  | .parent k =>
    match M.ents[ent]?.bind (·.keys[k]?), now.owners.getD k none with
    | some key, some p => (s.row key.parent p).ex == .present && ok p (s.row key.parent p)
    | _, _ => false
  | .child c k =>
    (List.range (s.rows c).length).any fun j =>
      let x := s.row c j
      x.ex == .present && x.owners.getD k none == some slot && ok j x
  | .free c =>
    (List.range (s.rows c).length).any fun j =>
      let x := s.row c j
      x.ex == .present && ok j x
  | .other =>
    match other with
    | some (j, x) => ok j x
    | none => false
  | .along i =>
    match M.paths[i]? with
    | some g => s.nodesHold (M.pathBound s ent slot now other) g.nodes
    | none => false

/-- A guard holds: every read does. `other` is the other row of a two-entity step, its slot and
the row its atoms read. -/
def Model.guardHolds (M : Model) (s : State) (ent slot : Nat) (other : Option (Nat × Row))
    (now : Row) (g : Guard) : Bool :=
  g.all (M.readHolds s ent slot now other)

/-- The delete guard of D9: no present child names slot `i` of entity `p` on a key that
restricts the delete. -/
def Model.deleteOk (M : Model) (s : State) (p i : Nat) : Bool :=
  M.ents.zipIdx.all fun (c, ci) =>
    c.keys.zipIdx.all fun (k, ki) =>
      k.parent != p || !k.restricts ||
        (s.rows ci).all fun r => r.ex != .present || r.owners.getD ki none != some i

/-- `s` with slot `i` of entity `e` replaced by `r`. -/
def State.put (s : State) (e i : Nat) (r : Row) : State := s.set e ((s.rows e).set i r)

/-- The admissible slots of an action's row (D7): for `creates` the lowest absent slot, if
there is one; for `updates` and `deletes` every present slot. -/
def Act.slots (a : Act) (s : State) : List Nat :=
  let rows := s.rows a.ent
  match a.kind with
  | .create => match rows.findIdx? (·.ex == .absent) with
    | some i => [i]
    | none => []
  | _ => (List.range rows.length).filter fun i => (rows.getD i default).ex == .present

/-- The values one write may give its column on pre-row `r`, each with the guard that filters
its successor (D8): a value; a copy, the value `read` gives, and none when its row is missing;
`present`, expanded to the non-null values of the domain; a `transitions` arm only when the
column holds its source before the step. -/
def Write.options (m : Nat) (cols : List Col) (r : Row) (read : Src → Option Val) (w : Write) :
    List (Val × Option Guard) :=
  w.choices.flatMap fun c =>
    if c.source.isSome && c.source != some (r.get w.col) then []
    else if let some src := c.copy then
      match read src with
      | some v => [(v, c.guard)]
      | none => []
    else if c.isPresent then
      match cols[w.col]? with
      | some col => (col.domain m).filter (· != .null) |>.map fun v => (v, c.guard)
      | none => []
    else [(c.val, c.guard)]

/-- The source column of a write that is one copy from the row itself. -/
def Write.ownCopy (w : Write) : Option Nat :=
  match w.choices with
  | [c] => match c.copy with
    | some (.own sc) => some sc
    | _ => none
  | _ => none

/-- Every way to pick one option per write, each tagged with its column: the product of
D8's choices. -/
def product : List (Nat × List (Val × Option Guard)) → List (List (Nat × Val × Option Guard))
  | [] => [[]]
  | (col, opts) :: rest =>
    opts.flatMap fun (v, g) => (product rest).map fun tail => (col, v, g) :: tail

/-- The successor rows of action `a` on pre-row `r` (D8). A create makes the row present at
its base values, with the owners `owners`; a delete makes it deleted at its base values and
keeps its owners (language reference, "Deleting a parent"); an update keeps the row. The
writes then fork the row, one successor per pick: on a created row each variation column no
write names forks over its values. A pick is kept when its guards and the action's guard hold
(`holds`), read on the successor for a created row and on `r` otherwise. A copy reads, through
`parent`, the parent a key of the row names, before the step; from the row itself it reads
the row before the step when the step updates it, and after the step when it creates it
(`Write.ownCopy`), and a copied value outside the column's domain leaves no successor. -/
def Act.post (a : Act) (m : Nat) (e : Ent) (holds : Row → Guard → Bool)
    (parent : Row → Nat → Nat → Option Val) (owners : List (Option Nat)) (r : Row) :
    List Row :=
  match a.kind with
  | .delete =>
    if holds r a.guard then
      [{ ex := .deleted, vals := e.baseVals, owners := r.owners, runs := r.runs }]
    else []
  | kind =>
    let start : Row :=
      if kind = .create then { ex := .present, vals := e.baseVals, owners } else r
    let read : Src → Option Val
      | .own c => some (start.get c)
      | .parent k c => parent start k c
    let forks := if kind = .create then
        (e.cols.zipIdx.filter fun (c, ci) =>
          c.variationValues.isSome && !(a.writes.any (·.col == ci))).map fun (c, ci) =>
          (ci, (c.variationValues.getD []).map fun v => (v, (none : Option Guard)))
      else []
    let opts := a.writes.map (fun w => (w.col, w.options m e.cols r read)) ++ forks
    (product opts).filterMap fun pick =>
      let next₀ : Row := { start with vals := pick.foldl (fun vs (c, v, _) => vs.set c v) start.vals }
      -- D8: a created row's copy from itself reads the row after the step.
      let next : Row := if kind = .create then
          { next₀ with vals := a.writes.foldl (fun vs w =>
              match w.ownCopy with
              | some sc => vs.set w.col (next₀.get sc)
              | none => vs) next₀.vals }
        else next₀
      let fits := a.writes.all fun w =>
        w.choices.all (·.copy.isNone) ||
          (e.cols[w.col]?.map fun col => (col.domain m).contains (next.get w.col)).getD false
      let reads := if kind = .create then next else r
      let ok := fits && holds reads a.guard &&
        pick.all fun (_, _, g) => (g.map (holds reads)).getD true
      if ok then some next else none

/-- Column `c` of the parent a row of entity `ent` names on its key `k`, if that parent is
present (D8: a copy from "`p`'s parent on the join key", read before the step). -/
def Model.parentVal (M : Model) (s : State) (ent : Nat) (row : Row) (k c : Nat) : Option Val :=
  match M.ents[ent]?.bind (·.keys[k]?), row.owners.getD k none with
  | some key, some p =>
    if (s.row key.parent p).ex = .present then some ((s.row key.parent p).get c) else none
  | _, _ => none

/-- A step's label: the action, by index, the slot its row binds, and the slot its other row
binds in a two-entity step. -/
structure Label where
  act : Nat
  slot : Nat
  slot2 : Option Nat := none
  deriving DecidableEq, Repr

/-! ## Steps that write two rows -/

/-- The slots a row of kind `kind` of entity `ent` may bind (D7), as `Act.slots`. -/
def Kind.slots (kind : Kind) (ent : Nat) (s : State) : List Nat :=
  ({ name := "", ent, kind } : Act).slots s

/-- `Act.ownerChoices` for a row of kind `kind` of `e` whose action reads the parents `reads`
names, but the key `skip`, which the other row
of the step fills, stays at base. -/
def ownerChoicesSkip (kind : Kind) (e : Ent) (s : State) (skip : Option Nat)
    (reads : Nat → Bool := fun _ => false) : List (List (Option Nat)) :=
  if kind = .create then
    cartesian <| e.keys.zipIdx.map fun (k, ki) =>
      if (k.optional && !reads ki) || skip == some ki then [k.base]
      else (s.presentSlots k.parent).map some
  else [e.baseOwners]

/-- The delete guard of D9 for a step that may also delete a child: no present child names slot
`i` of entity `p` on a key that restricts the delete, apart from the child slot `spare` the same
step deletes. -/
def Model.deleteOkExcept (M : Model) (s : State) (p i : Nat) (spare : Option (Nat × Nat)) :
    Bool :=
  M.ents.zipIdx.all fun (c, ci) =>
    c.keys.zipIdx.all fun (k, ki) =>
      k.parent != p || !k.restricts ||
        (List.range (s.rows ci).length).all fun j =>
          let r := s.row ci j
          r.ex != .present || r.owners.getD ki none != some i || spare == some (ci, j)

/-- The guard on the child's owner when the step also writes its parent (D7, D8): none for a
created child; under `.optional()` an existing child moves only to a created parent when it is
unlinked; an existing child beside an update or delete of the parent must belong to it. -/
def childOk (childKind parentKind : Kind) (optional : Bool) (owner : Option Nat)
    (parentSlot : Nat) : Bool :=
  if childKind = .create then true
  else if parentKind = .create then !optional || owner == none
  else owner == some parentSlot

/-- Whether key `k` of entity `ent` is `.optional()`. -/
def Model.keyOptional (M : Model) (ent k : Nat) : Bool :=
  ((M.ents[ent]?.bind (·.keys[k]?)).map (·.optional)).getD false

/-- The pre-state guard of a two-entity step on its link (`childOk`), for its main row `r` at
slot `i` and other row `ro` at slot `j`. -/
def Model.linkOk (M : Model) (a : Act) (o : Other) (r ro : Row) (i j : Nat) : Bool :=
  match o.link with
  | .childOf k => childOk a.kind o.kind (M.keyOptional a.ent k) (r.owners.getD k none) j
  | .parentOf k => childOk o.kind a.kind (M.keyOptional o.ent k) (ro.owners.getD k none) i

/-- How a row of kind `kind` starts (D8): present at base with `owners` when created, deleted
at base with its owners kept when deleted, itself when updated. -/
def startRow (kind : Kind) (e : Ent) (owners : List (Option Nat)) (r : Row) : Row :=
  match kind with
  | .create => { ex := .present, vals := e.baseVals, owners }
  | .delete => { ex := .deleted, vals := e.baseVals, owners := r.owners, runs := r.runs }
  | .update => r

/-- The writes of one row of a step with their options, as `Act.post` reads them: none for a
deleted row, and on a created row a fork over each variation column no write names. -/
def writeOpts (kind : Kind) (writes : List Write) (m : Nat) (e : Ent) (r start : Row)
    (parent : Row → Nat → Nat → Option Val) : List (Nat × List (Val × Option Guard)) :=
  if kind = .delete then [] else
  let read : Src → Option Val
    | .own c => some (start.get c)
    | .parent k c => parent start k c
  let forks := if kind = .create then
      (e.cols.zipIdx.filter fun (c, ci) =>
        c.variationValues.isSome && !(writes.any (·.col == ci))).map fun (c, ci) =>
        (ci, (c.variationValues.getD []).map fun v => (v, (none : Option Guard)))
    else []
  writes.map (fun w => (w.col, w.options m e.cols r read)) ++ forks

/-- `product` over the writes of both rows of a step, each tagged with its row (`true` for the
main row). -/
def product2 : List ((Bool × Nat) × List (Val × Option Guard)) →
    List (List ((Bool × Nat) × Val × Option Guard))
  | [] => [[]]
  | (tag, opts) :: rest =>
    opts.flatMap fun (v, g) => (product2 rest).map fun tail => (tag, v, g) :: tail

/-- How the two rows of a two-entity step start (D8): each by `startRow`, and a created child,
or an existing child beside a created parent, takes the other row as its owner on the link
key. -/
def Act.starts2 (a : Act) (o : Other) (e eo : Ent) (os oos : List (Option Nat)) (i j : Nat)
    (r ro : Row) : Row × Row :=
  let created := a.kind = .create || o.kind = .create
  let s1 := startRow a.kind e os r
  let s2 := startRow o.kind eo oos ro
  match o.link with
  | .childOf k =>
    (if created then { s1 with owners := s1.owners.set k (some j) } else s1, s2)
  | .parentOf k =>
    (s1, if created then { s2 with owners := s2.owners.set k (some i) } else s2)

/-- The two rows a pick of values gives (D8): a deleted row keeps its start; the others take
the values the pick gives their columns. -/
def Act.rows2 (a : Act) (o : Other) (start : Row × Row)
    (pick : List ((Bool × Nat) × Val × Option Guard)) : Row × Row :=
  let set (side : Bool) (vs : List Val) :=
    pick.foldl (fun vs ((t, c), v, _) => if t == side then vs.set c v else vs) vs
  (if a.kind = .delete then start.1 else { start.1 with vals := set true start.1.vals },
   if o.kind = .delete then start.2 else { start.2 with vals := set false start.2.vals })

/-- The successor row pairs of a two-entity step on its main row `r` (slot `i`) and other row
`ro` (slot `j`) (D8): the rows start by `Act.starts2`, the writes of both fork together
(`Act.rows2`), and a pick is kept when the guards hold, each row read on its post-state when
created and its pre-state otherwise (`holds` takes the main row, then the other). -/
def Act.post2 (a : Act) (o : Other) (m : Nat) (e eo : Ent) (holds : Row → Row → Guard → Bool)
    (pv1 pv2 : Row → Nat → Nat → Option Val) (os oos : List (Option Nat)) (i j : Nat)
    (r ro : Row) : List (Row × Row) :=
  let start := a.starts2 o e eo os oos i j r ro
  let o1 := (writeOpts a.kind a.writes m e r start.1 pv1).map fun (c, x) => ((true, c), x)
  let o2 := (writeOpts o.kind o.writes m eo ro start.2 pv2).map fun (c, x) => ((false, c), x)
  (product2 (o1 ++ o2)).filterMap fun pick =>
    let n := a.rows2 o start pick
    let r1 := if a.kind = .create then n.1 else r
    let r2 := if o.kind = .create then n.2 else ro
    if holds r1 r2 a.guard && pick.all fun (_, _, g) => (g.map (holds r1 r2)).getD true then
      some n else none

/-- The successors of a two-entity action `a` with other row `o` (D7 to D9), whose created other
row binds the parent on each `.optional()` key `ki` with `oreads ki`, as a created row binds the
parents its action reads (`Act.readsParent`). -/
def Model.succ2R (M : Model) (m : Nat) (s : State) (a : Act) (k : Nat) (o : Other)
    (oreads : Nat → Bool) : List (Label × State) :=
  match M.ents[a.ent]?, M.ents[o.ent]? with
  | some e, some eo =>
    (a.slots s).flatMap fun i => (o.kind.slots o.ent s).flatMap fun j =>
      let r := s.row a.ent i
      let ro := s.row o.ent j
      let spare1 := if o.kind = .delete then some (o.ent, j) else none
      let spare2 := if a.kind = .delete then some (a.ent, i) else none
      if !M.linkOk a o r ro i j ||
          (a.kind = .delete && !M.deleteOkExcept s a.ent i spare1) ||
          (o.kind = .delete && !M.deleteOkExcept s o.ent j spare2) then [] else
      let skip1 := match o.link with | .childOf kk => some kk | .parentOf _ => none
      let skip2 := match o.link with | .parentOf kk => some kk | .childOf _ => none
      (ownerChoicesSkip a.kind e s skip1 a.readsParent).flatMap fun os =>
        (ownerChoicesSkip o.kind eo s skip2 oreads).flatMap fun oos =>
          (a.post2 o m e eo (fun r1 r2 g => M.guardHolds s a.ent i (some (j, r2)) r1 g)
            (M.parentVal s a.ent) (M.parentVal s o.ent) os oos i j r ro).map fun (r1, r2) =>
            ({ act := k, slot := i, slot2 := some j }, (s.put a.ent i r1).put o.ent j r2)
  | _, _ => []

/-- The successors of a two-entity action `a` with other row `o` (D7 to D9): `succ2R` with an
other row that reads no parent. -/
def Model.succ2 (M : Model) (m : Nat) (s : State) (a : Act) (k : Nat) (o : Other) :
    List (Label × State) :=
  M.succ2R m s a k o fun _ => false

/-- The successors of `s`, each with its label (D13): for every action, every admissible slot
(D7), every binding of a created child's parents, and every successor row (D8), `s` with that
slot replaced, unless the delete guard of D9 fails; a two-entity action's are `Model.succ2`'s. -/
def Model.succActs (M : Model) (m : Nat) (s : State) : List (Label × State) :=
  M.acts.zipIdx.flatMap fun (a, k) =>
    if let some o := a.other then M.succ2 m s a k o else
    match M.ents[a.ent]? with
    | none => []
    | some e =>
      (a.slots s).flatMap fun i =>
        if a.kind = .delete && !M.deleteOk s a.ent i then [] else
        (a.ownerChoices e s).flatMap fun owners =>
          (a.post m e (M.guardHolds s a.ent i none) (M.parentVal s a.ent) owners
            (s.row a.ent i)).map fun r =>
            ({ act := k, slot := i }, s.put a.ent i r)

/-! ## Split use cases -/

/-- The run mark of a row for split use case `u` (D10); `0` is none. -/
def Row.run (r : Row) (u : Nat) : Nat := r.runs.getD u 0

/-- A list of naturals without its trailing zeros. -/
def trimZeros (l : List Nat) : List Nat := (l.reverse.dropWhile (· == 0)).reverse

/-- The row with its run mark for split use case `u` set to `v`, trailing zeros left out. -/
def Row.setRun (r : Row) (u v : Nat) : Row :=
  { r with runs := trimZeros ((r.runs ++ List.replicate (u + 1 - r.runs.length) 0).set u v) }

/-- The successors of step `n` (0-based) of split use case `u` (D10). The step binds its own row
as an action of its kind binds it, a row of an entity that is written in no run (mark `0`)
unless the step creates it; and for every entity an earlier step wrote, a row whose mark is `n`
(`Earlier`), present or not. Its own row moves by D8 as in `Model.succ`, and every row it binds
takes the mark `n + 1`, or none after the last step. -/
def Model.splitSucc (M : Model) (m : Nat) (s : State) (u n : Nat) (sp : Split) (a : Act) :
    List (Label × State) :=
  let next := if n + 1 < sp.steps.length then n + 1 else 0
  let earlier := ((sp.steps.take n).map (·.ent)).eraseDups
  match M.ents[a.ent]? with
  | none => []
  | some e =>
    ((a.slots s).filter fun i => a.kind == .create || (s.row a.ent i).run u == 0).flatMap fun i =>
      if a.kind = .delete && !M.deleteOk s a.ent i then [] else
      (a.ownerChoices e s).flatMap fun owners =>
        (a.post m e (M.guardHolds s a.ent i none) (M.parentVal s a.ent) owners
          (s.row a.ent i)).flatMap fun r =>
          (cartesian (earlier.map fun x =>
              ((List.range (s.rows x).length).filter fun j => (s.row x j).run u == n).map
                (x, ·))).map fun bound =>
            let t := (s.put a.ent i (r.setRun u next))
            ({ act := u, slot := i, slot2 := some (1000 + n) },
              bound.foldl (fun t (x, j) => t.put x j ((t.row x j).setRun u next)) t)

/-! ## Guards along paths of a whole action -/

/-- The action step `l` takes: `Model.acts[l.act]`, or step `n` of split use case `l.act` for a
label `1000 + n` (`Model.splitSucc`). -/
def Model.stepAct (M : Model) (l : Label) : Option Act :=
  match l.slot2 with
  | some k => if 1000 ≤ k then (M.splits[l.act]?).bind (·.steps[k - 1000]?) else M.acts[l.act]?
  | none => M.acts[l.act]?

/-- Guard path `g` is one of the action step `l` takes (`Model.stepAct`). -/
def GuardPath.of (g : GuardPath) (l : Label) : Bool :=
  g.act == l.act && match l.slot2 with
    | some k => if 1000 ≤ k then g.step == some (k - 1000) else g.step.isNone
    | none => g.step.isNone

/-- The key a path node reads the other row's parent on, if it does. -/
def PathNode.otherParentKey (n : PathNode) : Option Nat :=
  match n.row with
  | .bound (.otherParent k _) => some k
  | _ => none

/-- A path of use case `Model.acts[k]`, of its guard or of a write's, reads the parent the other
row names on its key `ki`. -/
def Model.otherReads (M : Model) (k ki : Nat) : Bool :=
  M.paths.any fun g => g.act == k && g.step.isNone && g.nodes.any (·.otherParentKey == some ki)

/-- The `.optional()` keys of the row `o` that use case `Model.acts[k]` creates beside its main
row, but the key that links the two, on which a path of the use case reads the parent the row
names. The step binds that parent, as it binds one its main row's guard reads (D7, D6), so the
created row names a present parent on each. -/
def Model.otherBinds (M : Model) (k : Nat) (o : Other) : List Nat :=
  if o.kind = .create then
    (List.range ((M.ents[o.ent]?.map (·.keys.length)).getD 0)).filter fun ki =>
      M.keyOptional o.ent ki && M.otherReads k ki &&
        match o.link with
        | .parentOf kk => kk != ki
        | .childOf _ => true
  else []

/-- The other row of step `l` to `t`, of a use case that creates it, names a parent on every key
of `Model.otherBinds`. -/
def Model.othersBound (M : Model) (lt : Label × State) : Bool :=
  let (l, t) := lt
  match M.acts[l.act]?, l.slot2 with
  | some a, some j =>
    1000 ≤ j || match a.other with
      | some o => (M.otherBinds l.act o).all fun ki => (t.row o.ent j).owners.getD ki none != none
      | none => true
  | _, _ => true

/-- Step `l` from `s` to `t` meets the `.along(…)` paths of its action's guard, each read as the
guard is (D6): on the step's row and the other row, after the step when created and before it
otherwise, and on the pre-state `s` for the parents and every witness; and its other row names
the parents its paths read (`othersBound`). The paths of writes' guards are read where the
guards are (`At.along`). -/
def Model.pathsOk (M : Model) (s : State) (lt : Label × State) : Bool :=
  let (l, t) := lt
  match M.stepAct l with
  | none => true
  | some a =>
    let now := if a.kind = .create then t.row a.ent l.slot else s.row a.ent l.slot
    let other := match a.other, l.slot2 with
      | some o, some j => some (j, if o.kind = .create then t.row o.ent j else s.row o.ent j)
      | _, _ => none
    M.othersBound (l, t) &&
      (M.paths.filter fun g => !g.onWrite && g.of l).all fun g =>
        s.nodesHold (M.pathBound s a.ent l.slot now other) g.nodes

/-- No guard reads an `.along(…)` path: the models of the local-check fragments. A read of a
write's path (`At.along`) names one of `Model.paths`, so a model without paths has none, and no
path reads the other row's parent. -/
def Model.pathFree (M : Model) : Bool := M.paths.isEmpty

/-- The successors of `s` before the guards' paths are read, each with its label (D13): those of
the use cases (`succActs`) and those of every step of every split use case (`splitSucc`). -/
def Model.succBase (M : Model) (m : Nat) (s : State) : List (Label × State) :=
  M.succActs m s ++
    M.splits.zipIdx.flatMap fun (sp, u) =>
      sp.steps.zipIdx.flatMap fun (a, n) => M.splitSucc m s u n sp a

/-- The successors of the use cases whose created other row binds a parent a path reads
(`Model.otherBinds`): `succ2R` with that row reading those parents. `succBase` has the same
steps with the row unlinked on those keys, which `othersBound` leaves out. -/
def Model.succBound (M : Model) (m : Nat) (s : State) : List (Label × State) :=
  M.acts.zipIdx.flatMap fun (a, k) =>
    match a.other with
    | some o => if (M.otherBinds k o).isEmpty then [] else M.succ2R m s a k o (M.otherReads k)
    | none => []

/-- The successors of `s`, each with its label (D13): those of `succBase` and `succBound` whose
step meets the `.along(…)` paths of its action's guard (`pathsOk`). -/
def Model.succ (M : Model) (m : Nat) (s : State) : List (Label × State) :=
  (M.succBase m s ++ M.succBound m s).filter (M.pathsOk s)

/-- Without paths, no path reads the other row's parent. -/
theorem Model.otherReads_pathFree {M : Model} (h : M.pathFree = true) (k ki : Nat) :
    M.otherReads k ki = false := by
  simp only [Model.pathFree, List.isEmpty_iff] at h
  simp [Model.otherReads, h]

theorem Model.otherBinds_pathFree {M : Model} (h : M.pathFree = true) (k : Nat) (o : Other) :
    M.otherBinds k o = [] := by
  unfold Model.otherBinds
  split
  · simp [Model.otherReads_pathFree h]
  · rfl

/-- Without paths, no use case binds a parent for its other row. -/
theorem Model.succBound_pathFree {M : Model} (h : M.pathFree = true) (m : Nat) (s : State) :
    M.succBound m s = [] := by
  unfold Model.succBound
  apply List.flatMap_eq_nil_iff.mpr
  rintro ⟨a, k⟩ -
  simp only [Model.otherBinds_pathFree h, List.isEmpty_nil, ite_true]
  split <;> rfl

/-- Without paths, every step names the parents its other row's paths read. -/
theorem Model.othersBound_pathFree {M : Model} (h : M.pathFree = true) (lt : Label × State) :
    M.othersBound lt = true := by
  obtain ⟨l, t⟩ := lt
  unfold Model.othersBound
  dsimp only
  rcases M.acts[l.act]? with _ | a
  · rfl
  rcases l.slot2 with _ | j
  · rfl
  simp only [Model.otherBinds_pathFree h, List.all_nil, Bool.or_eq_true, decide_eq_true_eq]
  right
  split <;> rfl

/-- Without paths, every successor of `succBase` is one, and there are no others: the
successors are what they were before paths were read. -/
theorem Model.succ_pathFree {M : Model} (h : M.pathFree = true) (m : Nat) (s : State) :
    M.succ m s = M.succBase m s := by
  unfold Model.succ
  rw [Model.succBound_pathFree h, List.append_nil]
  have hp := h
  simp only [Model.pathFree, List.isEmpty_iff] at hp
  apply List.filter_eq_self.mpr
  rintro ⟨l, t⟩ -
  have hb := M.othersBound_pathFree h (l, t)
  cases ha : M.stepAct l with
  | none => simp [Model.pathsOk, ha]
  | some a => simp [Model.pathsOk, ha, hp, hb]

/-- `succ2` is `succ2R` with an other row that reads no parent. -/
theorem Model.succ2_eq_succ2R (M : Model) (m : Nat) (s : State) (a : Act) (k : Nat) (o : Other) :
    M.succ2 m s a k o = M.succ2R m s a k o fun _ => false := rfl

/-- The transition system `T_β(M)` of D13, as an `LTS`. -/
def Model.lts (M : Model) (β : Bounds) : LTS State Label where
  init s := s ∈ M.inits β
  step s l t := (l, t) ∈ M.succ β.intMax s

/-! ## Rules -/

/-- Per present slot of key `k`'s parent, how many present rows of child `c` name it. -/
def State.children (s : State) (k : Key) (c ki : Nat) : List Nat :=
  (s.presentSlots k.parent).map fun j =>
    ((s.rows c).filter fun r => r.ex == .present && r.owners.getD ki none == some j).length

/-- A state rule holds in `s` (D16). -/
def Model.ruleHolds (M : Model) (s : State) : Body → Bool
  | .row e φ => (s.rows e).all fun r => r.ex != .present || φ.eval r
  | .unique c ki =>
    let named := ((s.rows c).filter (·.ex == .present)).filterMap (·.owners.getD ki none)
    named.eraseDups.length == named.length
  | .minCard c ki => match (M.ents[c]?.bind (·.keys[ki]?)) with
    | some k => (s.children k c ki).all (· ≥ 1)
    | none => true
  | .maxCard c ki most => match (M.ents[c]?.bind (·.keys[ki]?)) with
    | some k => (s.children k c ki).all (· ≤ most)
    | none => true
  | .dangling c ki => match (M.ents[c]?.bind (·.keys[ki]?)) with
    | some k => (s.rows c).all fun r =>
        r.ex != .present ||
          match r.owners.getD ki none with
          | some j => (s.row k.parent j).ex == .present
          | none => k.optional
    | none => true
  | .quant e g q =>
    (List.range (s.rows e).length).all fun j =>
      let x := s.row e j
      x.ex != .present || !g.eval x || q.count.ok (s.linkedCount q j x)

/-- Some action deletes entity `p`. -/
def Model.deleted (M : Model) (p : Nat) : Bool :=
  M.allActs.any (·.writesAs p .delete)

/-- The rules the keys add (D16), named `<Kind>_<Child>_<role>` with the key's role or, without
one, its parent's name. `DanglingKey_*` needs a restricting key whose parent some action
deletes, and is left out when the key is mandatory, its child pre-existing and its parent
created: that child starts naming a parent slot that is absent (D4). -/
def Model.keyRules (M : Model) : List Rule :=
  M.ents.zipIdx.flatMap fun (c, ci) =>
    c.keys.zipIdx.flatMap fun (k, ki) =>
      let role := k.role.getD ((M.ents[k.parent]?.map (·.name)).getD "")
      let name (kind : String) := s!"{kind}_{c.name}_{role}"
      let absentStart := !M.created ci && M.created k.parent && !k.optional
      (if k.unique then [{ name := name "Unique", body := .unique ci ki }] else []) ++
      (if k.minOne then [{ name := name "MinCard", body := .minCard ci ki }] else []) ++
      (match k.most with
       | some hi => [{ name := name "MaxCard", body := .maxCard ci ki hi }]
       | none => []) ++
      (if k.restricts && M.deleted k.parent && !absentStart then
        [{ name := name "DanglingKey", body := .dangling ci ki }] else [])

/-! ## Exploration -/

/-- A breadth-first search for at most `fuel` expansions: the states it has seen. A state is
expanded once. -/
def Model.exploreFrom (M : Model) (m : Nat) : Nat → List State → List State → List State
  | 0, seen, _ => seen
  | _ + 1, seen, [] => seen
  | fuel + 1, seen, s :: queue =>
    let fresh := ((M.succ m s).map Prod.snd).foldl
      (fun acc t => if t ∈ seen ∨ t ∈ acc then acc else acc ++ [t]) []
    M.exploreFrom m fuel (seen ++ fresh) (queue ++ fresh)

/-- The states a search of `fuel` expansions reaches from the initial states. -/
def Model.explore (M : Model) (β : Bounds) (fuel : Nat) : List State :=
  M.exploreFrom β.intMax fuel (M.inits β) (M.inits β)

/-- The rules some explored state breaks, by name: the written rules, then the key rules. -/
def Model.violated (M : Model) (β : Bounds) (fuel : Nat) : List String :=
  ((M.rules ++ M.keyRules).filter fun ρ =>
    (M.explore β fuel).any fun s => !M.ruleHolds s ρ.body).map (·.name)

/-! ## After assertions -/

/-- The existential reading of an `.along(…)` path in `t` (D6, D17): from the row `r` at slot
`i`, some present row per hop, linked to the row before it by the hop's key, meets the hop's
atoms. An `up` hop reads the one row the key names; a `down` hop any row that names the row
before. -/
def State.chain (t : State) : Nat × Row → List (Hop × Expr) → Bool
  | _, [] => true
  | (i, r), (h, φ) :: rest =>
    match h with
    | .up k e =>
      match r.owners.getD k none with
      | some j => (t.row e j).ex == .present && φ.eval (t.row e j) && t.chain (j, t.row e j) rest
      | none => false
    | .down e k =>
      (List.range (t.rows e).length).any fun j =>
        let x := t.row e j
        x.ex == .present && x.owners.getD k none == some i && φ.eval x && t.chain (j, x) rest

/-- Whether step `l` from `s` to `t` is a step of the last action of the use case `A` is on:
`Model.acts[i]`, whose labels carry no split step (`Model.succActs`), or the last step of split
use case `u` (`Model.splitSucc` labels step `n` with `1000 + n`). -/
def Model.lastStepOf (M : Model) (l : Label) : Anchor → Bool
  | .act i => l.act == i && l.slot2.all (· < 1000)
  | .split u =>
    l.act == u && match M.splits[u]? with
      | some sp => l.slot2 == some (1000 + (sp.steps.length - 1))
      | none => false

/-- The action whose step the assertion reads. -/
def Model.anchorAct (M : Model) : Anchor → Option Act
  | .act i => M.acts[i]?
  | .split u => (M.splits[u]?).bind fun sp => sp.steps.getLast?

/-- The slot and the row in `t` of a row step `l` of action `a` binds, from `s` (D17). The
parent is the one the step's row, or the other row, names in `t`; an earlier row of split use case `u`'s last step
is the row of the entity whose run mark was that step's in `s` and that the step clears (D10). -/
def Model.boundRow (M : Model) (s t : State) (l : Label) (a : Act) (u : Option Nat) :
    Bound → Option (Nat × Row)
  | .param => some (l.slot, t.row a.ent l.slot)
  | .other =>
    match a.other, l.slot2 with
    | some o, some j => some (j, t.row o.ent j)
    | _, _ => none
  | .parent k =>
    match M.ents[a.ent]?.bind (·.keys[k]?), (t.row a.ent l.slot).owners.getD k none with
    | some key, some p => some (p, t.row key.parent p)
    | _, _ => none
  | .otherParent k p =>
    match a.other, l.slot2 with
    | some o, some j =>
      match (t.row o.ent j).owners.getD k none with
      | some q => some (q, t.row p q)
      | none => none
    | _, _ => none
  | .earlier x =>
    match u with
    | some u =>
      let n := ((M.splits[u]?).map (·.steps.length)).getD 0 - 1
      ((List.range (s.rows x).length).find? fun j =>
        (s.row x j).run u == n && (t.row x j).run u == 0).map fun j => (j, t.row x j)
    | none => none

/-- `after(UC).assert(ψ)` after step `l` of action `a` from `s` to `t` (D17): each read of
`A`, on the rows the step binds as `Model.boundRow` gives them in `t`; it holds outright when an
`every` read's entity has no present row in `t`, since those rows are bound outside. -/
def Model.afterHolds (M : Model) (s t : State) (l : Label) (a : Act) (A : After) : Bool :=
  let u := match A.anchor with
    | .split u => some u
    | .act _ => none
  let vacuous := A.reads.any fun
    | .every e _ => (t.presentSlots e).isEmpty
    | _ => false
  vacuous || A.reads.all fun
    | .row b φ => ((M.boundRow s t l a u b).map fun (_, r) => φ.eval r).getD false
    | .along b hops => ((M.boundRow s t l a u b).map fun p => t.chain p hops).getD false
    | .every e φ => (t.rows e).all fun r => r.ex != .present || φ.eval r

/-- The `after` assertions some step from `s` breaks, by name: a step of the use case's last
action that changes the state, after which the assertion does not hold (D17). -/
def Model.afterBroken (M : Model) (m : Nat) (s : State) : List String :=
  (M.afters.filter fun A =>
    match M.anchorAct A.anchor with
    | some a => (M.succ m s).any fun (l, t) =>
        M.lastStepOf l A.anchor && t != s && !M.afterHolds s t l a A
    | none => false).map (·.name)

end RdraIsh.Deep
