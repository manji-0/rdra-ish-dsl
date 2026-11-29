import RdraIsh.LTS
import RdraIsh.Deep.Syntax

/-!
# A deep embedding of the language: semantics

The meaning of a `Core₀` model at a bound, as docs/theory/semantics.md defines it: the
domains and base values of D2 and D3, the initial state of D4, the predicate reading of D5,
the bindings of D7 and the successors of D8, assembled into the transition system of D13 as
an `LTS`, the structure the abstract theorems of this project are stated over. A state rule
holds as D16 says.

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

/-- One slot of an entity: its existence and a value per column, in declaration order. -/
structure Row where
  ex : Ex
  vals : List Val
  deriving DecidableEq, Repr, Hashable, Inhabited

/-- A state (D2): per entity, by index, a row per slot. -/
abbrev State := List (List Row)

/-! ## Domains and base values -/

/-- The domain of a column at integer bound `m` (D2): its declared values, `false`/`true`,
`0..m`, or `present`, with `null` first under `@null`. -/
def Col.domain (m : Nat) (c : Col) : List Val :=
  let core := match c.ty with
    | .enum vs => vs.map Val.enum
    | .bool => [.bool false, .bool true]
    | .int => (List.range (m + 1)).map fun (k : Nat) => Val.int (Int.ofNat k)
    | .opaque => [.present]
  if c.nullable then .null :: core else core

/-- The base value of a column (D3): its `@default`; else `null` under `@null`; else the first
Enum value, `false` or `0`. On a `{null, present}` column a non-null default gives `present`. -/
def Col.base (c : Col) : Val :=
  match c.default with
  | some v =>
    match c.ty with
    | .opaque => if v = .null then .null else .present
    | _ => v
  | none =>
    if c.nullable then .null
    else match c.ty with
      | .enum (v :: _) => .enum v
      | .enum [] => .null
      | .bool => .bool false
      | .int => .int 0
      | .opaque => .null

/-- The values of an absent or deleted slot of `e` (D3). -/
def Ent.baseVals (e : Ent) : List Val := e.cols.map Col.base

/-! ## Initial state -/

/-- Entity `i` is created: some action creates it (D4). -/
def Model.created (M : Model) (i : Nat) : Bool :=
  M.acts.any fun a => a.ent == i && a.kind == .create

/-- The initial state (D4): every slot at its base values, absent for a created entity and
present for a pre-existing one. `Core₀` has no variation columns and no owners, the only
components D4 lets range, so `I_β(M)` is this one state. -/
def Model.init (M : Model) (β : Bounds) : State :=
  M.ents.zipIdx.map fun (e, i) =>
    List.replicate (β.slots i)
      { ex := if M.created i then .absent else .present, vals := e.baseVals }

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
its successor (D8): a value; `present`, expanded to the non-null values of the domain; a
`transitions` arm only when the column holds its source before the step. -/
def Write.options (m : Nat) (cols : List Col) (r : Row) (w : Write) : List (Val × Option Expr) :=
  w.choices.flatMap fun c =>
    if c.source.isSome && c.source != some (r.get w.col) then []
    else if c.isPresent then
      match cols[w.col]? with
      | some col => (col.domain m).filter (· != .null) |>.map fun v => (v, c.guard)
      | none => []
    else [(c.val, c.guard)]

/-- Every way to pick one option per write, each tagged with its column: the product of
D8's choices. -/
def product : List (Nat × List (Val × Option Expr)) → List (List (Nat × Val × Option Expr))
  | [] => [[]]
  | (col, opts) :: rest =>
    opts.flatMap fun (v, g) => (product rest).map fun tail => (col, v, g) :: tail

/-- The successor rows of action `a` on pre-row `r` (D8). A create makes the row present at
its base values, a delete makes it deleted at its base values, an update keeps the row. The
writes then fork the row, one successor per pick, and a pick is kept when its guards and the
action's guard hold, read on the successor for a created row and on `r` otherwise. -/
def Act.post (a : Act) (m : Nat) (e : Ent) (r : Row) : List Row :=
  match a.kind with
  | .delete => if a.guard.eval r then [{ ex := .deleted, vals := e.baseVals }] else []
  | kind =>
    let start : Row := if kind = .create then { ex := .present, vals := e.baseVals } else r
    let opts := a.writes.map fun w => (w.col, w.options m e.cols r)
    (product opts).filterMap fun pick =>
      let next : Row := { start with vals := pick.foldl (fun vs (c, v, _) => vs.set c v) start.vals }
      let reads := if kind = .create then next else r
      let ok := a.guard.eval reads && pick.all fun (_, _, g) => (g.map (·.eval reads)).getD true
      if ok then some next else none

/-- A step's label: the action, by index, and the slot its row binds. -/
structure Label where
  act : Nat
  slot : Nat
  deriving DecidableEq, Repr

/-- The successors of `s`, each with its label (D13): for every action, every admissible slot
(D7) and every successor row (D8), `s` with that slot replaced. -/
def Model.succ (M : Model) (m : Nat) (s : State) : List (Label × State) :=
  M.acts.zipIdx.flatMap fun (a, k) =>
    match M.ents[a.ent]? with
    | none => []
    | some e =>
      (a.slots s).flatMap fun i =>
        (a.post m e (s.row a.ent i)).map fun r => ({ act := k, slot := i }, s.put a.ent i r)

/-- The transition system `T_β(M)` of D13, as an `LTS`. -/
def Model.lts (M : Model) (β : Bounds) : LTS State Label where
  init s := s = M.init β
  step s l t := (l, t) ∈ M.succ β.intMax s

/-! ## Rules -/

/-- A row rule holds in `s`: its body holds on every present slot of its entity (D16). -/
def Rule.holds (ρ : Rule) (s : State) : Bool :=
  (s.rows ρ.ent).all fun r => r.ex != .present || ρ.body.eval r

/-! ## Exploration -/

/-- A breadth-first search from the initial state, for at most `fuel` expansions: the states
it has seen. A state is expanded once. -/
def Model.exploreFrom (M : Model) (m : Nat) : Nat → List State → List State → List State
  | 0, seen, _ => seen
  | _ + 1, seen, [] => seen
  | fuel + 1, seen, s :: queue =>
    let fresh := ((M.succ m s).map Prod.snd).foldl
      (fun acc t => if t ∈ seen ∨ t ∈ acc then acc else acc ++ [t]) []
    M.exploreFrom m fuel (seen ++ fresh) (queue ++ fresh)

/-- The states a search of `fuel` expansions reaches from the initial state. -/
def Model.explore (M : Model) (β : Bounds) (fuel : Nat) : List State :=
  M.exploreFrom β.intMax fuel [M.init β] [M.init β]

/-- The rules some explored state breaks, by name. -/
def Model.violated (M : Model) (β : Bounds) (fuel : Nat) : List String :=
  (M.rules.filter fun ρ => (M.explore β fuel).any fun s => !ρ.holds s).map (·.name)

end RdraIsh.Deep
