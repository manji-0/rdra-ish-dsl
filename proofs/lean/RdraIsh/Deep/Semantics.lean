import RdraIsh.LTS
import RdraIsh.Deep.Syntax

/-!
# A deep embedding of the language: semantics

The meaning of a `Core₃` model at a bound, as docs/theory/semantics.md defines it: the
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
  deriving DecidableEq, Repr, Hashable, Inhabited

/-- A state (D2): per entity, by index, a row per slot. -/
abbrev State := List (List Row)

/-! ## Domains and base values -/

/-- The domain of a column at integer bound `m` (D2): its declared values, `false`/`true`,
`0..m`, or `present`, with `null` first under `@null`. -/
def Col.domain (m : Nat) (c : Col) : List Val :=
  let core := match c.ty with
    | .enum vs => vs.map Val.enum
    | .variation vs => vs.map Val.enum
    | .bool => [.bool false, .bool true]
    | .int => (List.range (m + 1)).map fun (k : Nat) => Val.int (Int.ofNat k)
    | .opaque => [.present]
  if c.nullable then .null :: core else core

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

/-- Entity `i` is created: some action creates it (D4). -/
def Model.created (M : Model) (i : Nat) : Bool :=
  M.acts.any fun a => a.ent == i && a.kind == .create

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

/-- A comparison of a column's value `x` with a literal (D5): `null` is `==` only to `null`
(`col == null` holds on `null`) and `!=` to every other value. -/
def cmpLit (op : Op) (x v : Val) : Bool :=
  match op with
  | .eq => x == v
  | .ne => x != v
  | _ => ordered op x v

/-- A comparison of two columns of a row (D5, "Two columns"): `==` and `!=` hold only when
both are non-null, as in SQL. -/
def cmpCols (op : Op) (x y : Val) : Bool :=
  match op with
  | .eq => x != .null && y != .null && x == y
  | .ne => x != .null && y != .null && x != y
  | _ => ordered op x y

/-- The value of column `i` of a row; `null` past its columns. -/
def Row.get (r : Row) (i : Nat) : Val := r.vals.getD i .null

def Atom.eval (r : Row) (a : Atom) : Bool :=
  let x := r.get a.col
  match a.rhs with
  | .lit v => cmpLit a.op x v
  | .set isIn vs => vs.any (· == x) == isIn
  | .col j => cmpCols a.op x (r.get j)

/-- A predicate on a row, in two-valued logic (D5). -/
def Expr.eval (r : Row) : Expr → Bool
  | .atom a => a.eval r
  | .not e => !e.eval r
  | .and a b => a.eval r && b.eval r
  | .or a b => a.eval r || b.eval r
  | .tt => true

/-! ## Steps -/

/-- The rows of entity `e` in `s`. -/
def State.rows (s : State) (e : Nat) : List Row := s.getD e []

/-- The row of slot `i` of entity `e`; an absent row past the slots. -/
def State.row (s : State) (e i : Nat) : Row := (s.rows e).getD i { ex := .absent, vals := [] }

/-- The present slots of entity `p`. -/
def State.presentSlots (s : State) (p : Nat) : List Nat :=
  (List.range (s.rows p).length).filter fun j => (s.row p j).ex == .present

/-- The owners a created child's row may take, one list per key in key order (D7 `Parent`,
D8): on a mandatory key, any present slot of the parent, which the step binds; under
`.optional()`, unlinked. Rows a step updates or deletes keep their owners, so for them this
is the base owners, which `Act.post` does not read. -/
def Act.ownerChoices (a : Act) (e : Ent) (s : State) : List (List (Option Nat)) :=
  if a.kind = .create then
    cartesian <| e.keys.map fun k =>
      if k.optional then [none] else (s.presentSlots k.parent).map some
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

/-- One read of a guard, from the step's row `now` at slot `slot` of entity `ent`, with the
other rows and every count read on the pre-state `s` (D6). -/
def Model.readHolds (M : Model) (s : State) (ent slot : Nat) (now : Row) (rd : Read) : Bool :=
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

/-- A guard holds: every read does. -/
def Model.guardHolds (M : Model) (s : State) (ent slot : Nat) (now : Row) (g : Guard) : Bool :=
  g.all (M.readHolds s ent slot now)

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
the row as the step starts it (base values for a created row), which differs from D8's "after
the step" only when the step also writes the source column. -/
def Act.post (a : Act) (m : Nat) (e : Ent) (holds : Row → Guard → Bool)
    (parent : Row → Nat → Nat → Option Val) (owners : List (Option Nat)) (r : Row) :
    List Row :=
  match a.kind with
  | .delete =>
    if holds r a.guard then [{ ex := .deleted, vals := e.baseVals, owners := r.owners }] else []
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
      let next : Row := { start with vals := pick.foldl (fun vs (c, v, _) => vs.set c v) start.vals }
      let reads := if kind = .create then next else r
      let ok := holds reads a.guard && pick.all fun (_, _, g) => (g.map (holds reads)).getD true
      if ok then some next else none

/-- Column `c` of the parent a row of entity `ent` names on its key `k`, if that parent is
present (D8: a copy from "`p`'s parent on the join key", read before the step). -/
def Model.parentVal (M : Model) (s : State) (ent : Nat) (row : Row) (k c : Nat) : Option Val :=
  match M.ents[ent]?.bind (·.keys[k]?), row.owners.getD k none with
  | some key, some p =>
    if (s.row key.parent p).ex = .present then some ((s.row key.parent p).get c) else none
  | _, _ => none

/-- A step's label: the action, by index, and the slot its row binds. -/
structure Label where
  act : Nat
  slot : Nat
  deriving DecidableEq, Repr

/-- The successors of `s`, each with its label (D13): for every action, every admissible slot
(D7), every binding of a created child's parents, and every successor row (D8), `s` with that
slot replaced, unless the delete guard of D9 fails. -/
def Model.succ (M : Model) (m : Nat) (s : State) : List (Label × State) :=
  M.acts.zipIdx.flatMap fun (a, k) =>
    match M.ents[a.ent]? with
    | none => []
    | some e =>
      (a.slots s).flatMap fun i =>
        if a.kind = .delete && !M.deleteOk s a.ent i then [] else
        (a.ownerChoices e s).flatMap fun owners =>
          (a.post m e (M.guardHolds s a.ent i) (M.parentVal s a.ent) owners
            (s.row a.ent i)).map fun r =>
            ({ act := k, slot := i }, s.put a.ent i r)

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
  M.acts.any fun a => a.ent == p && a.kind == .delete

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

end RdraIsh.Deep
