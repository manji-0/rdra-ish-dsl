import Lean.Data.Json
import RdraIsh.LTS

/-!
# The built transition system, as the Rust code holds it

A model of `lifecycle/types.rs`'s `TransitionSystem` that loses nothing its step reads, and of
the step the native explorer takes (`explore/moves.rs::each_successor`, `candidate_slots`,
`bindings`; `expr.rs::eval`, `compare`). The Rust test `dump_deep_models` writes each built
system in this form (`lifecycle/ts_dump.rs`), and `lake exe deep-compile-check` holds it to the
deep embedding's semantics (`Deep/Local.lean`, docs/design/lean-deep-compile.md).

That this model is the explorer's step is the one link the Lean side assumes and does not
prove: it is a reading of the Rust functions named above, kept beside them. Every other link
from a model to the built system's transitions is either proved here or checked per model.

A state holds, per var and per slot of the var's entity, one value: the index of a value in the
var's domain (`Domain`), with null first in a nullable domain and an absent existence `0`,
present `1`, deleted `2`.
-/

namespace RdraIsh.Built

open Lean

/-- A var's domain (`Domain`). An Enum's values are kept by name; a literal is an index. -/
inductive Dom where
  | existence
  | enum (values : List String)
  | nenum (values : List String)
  | bool
  | nbool
  | nullable
  | int
  | nint
  | inst (parent : Nat) (optional : Bool)
  deriving DecidableEq, Repr, ToJson, FromJson

/-- What a var stands for (`VarKind`); props, latches and the clock are `other`. -/
inductive VKind where
  | «exists» (ent : Nat)
  | column (ent : Nat) (name : String) (variation : Bool)
  | owner (child parent : Nat)
  | run (ent : Nat) (uc : String)
  | other
  deriving DecidableEq, Repr, ToJson, FromJson

inductive Start where
  | base | any | identity
  deriving DecidableEq, Repr, ToJson, FromJson

structure Var where
  kind : VKind
  dom : Dom
  base : Nat
  start : Start
  deriving DecidableEq, Repr, ToJson, FromJson

structure Ent where
  name : String
  pre : Bool
  slots : Nat
  «exists» : Nat
  columns : List Nat
  owners : List Nat
  deriving DecidableEq, Repr, ToJson, FromJson

/-- A param's role (`ParamRole`). -/
inductive Role where
  | new | existing | parent
  | earlier (step : Nat)
  | triggered
  deriving DecidableEq, Repr, ToJson, FromJson

structure Param where
  ent : Nat
  role : Role
  deriving DecidableEq, Repr, ToJson, FromJson

/-- Where a slot term reads (`At`). -/
inductive At where
  | param (p : Nat)
  | bound (b : Nat)
  | next (p : Nat)
  deriving DecidableEq, Repr, ToJson, FromJson

inductive Term where
  | slot (var : Nat) («at» : At)
  | lit (v : Nat)
  | int (n : Int)
  | index («at» : At)
  | now
  deriving DecidableEq, Repr, ToJson, FromJson

inductive Op where
  | eq | ne | lt | le | gt | ge
  deriving DecidableEq, Repr, ToJson, FromJson

inductive Pred where
  | tt
  | ff
  | cmp (l : Term) (op : Op) (r : Term)
  | inn (t : Term) (ts : List Term)
  | not (p : Pred)
  | and (ps : List Pred)
  | or (ps : List Pred)
  | all (ent : Nat) (body : Pred)
  | any (ent : Nat) (body : Pred)
  | count (ent : Nat) (body : Pred) (op : Op) (n : Nat)
  deriving Repr, ToJson, FromJson

inductive Rhs where
  | lit (v : Nat)
  | param (q : Nat)
  deriving DecidableEq, Repr, ToJson, FromJson

structure Arm where
  src : Nat
  dst : Nat
  deriving DecidableEq, Repr, ToJson, FromJson

inductive Eff where
  | create (p : Nat)
  | delete (p : Nat)
  | assign (var p : Nat) (rhs : Rhs)
  | trans (var p : Nat) (arms : List Arm)
  | choose (var p : Nat) (values : List Nat)
  | tick
  deriving DecidableEq, Repr, ToJson, FromJson

structure Action where
  name : String
  params : List Param
  guards : List Pred
  effects : List Eff
  deriving Repr, ToJson, FromJson

structure TS where
  ents : List Ent
  vars : List Var
  acts : List Action
  intMax : Nat
  clock : Bool
  deriving Repr, ToJson, FromJson

/-- A state: per var, per slot of its entity, a value index. -/
abbrev State := List (List Nat)

/-- The value of var `v` at slot `k`. -/
def getV (s : State) (v k : Nat) : Nat := (s.getD v []).getD k 0

/-- `s` with var `v` at slot `k` set to `x`. -/
def setV (s : State) (v k x : Nat) : State := s.set v ((s.getD v []).set k x)

namespace TS

variable (T : TS)

def var? (v : Nat) : Option Var := T.vars[v]?
def ent? (e : Nat) : Option Ent := T.ents[e]?

/-- The slot is present (`Value::PRESENT`). -/
def present (s : State) (e k : Nat) : Bool :=
  match T.ent? e with
  | some en => getV s en.exists k == 1
  | none => false

end TS

/-! ## Comparison (`expr.rs::compare`) -/

/-- An operand (`Operand`): a value with the domain of the slot it came from, a number, or a
slot index. -/
inductive Operand where
  | val (v : Nat) (d : Option Dom)
  | num (n : Int)
  | slot (i : Nat)

def Dom.numeric : Dom → Bool
  | .int => true
  | .nint => true
  | _ => false

/-- The integer a value stands for in a numeric domain (`Domain::number`). -/
def Dom.number : Dom → Nat → Option Int
  | .int, v => some v
  | .nint, v => if v > 0 then some (v - 1 : Nat) else none
  | _, _ => none

/-- The parent slot an owner value names (`Domain::slot`). -/
def Dom.slotOf : Dom → Nat → Option Nat
  | .inst _ true, v => if v = 0 then none else some (v - 1)
  | _, v => some v

def ordered (c : Ordering) : Op → Bool
  | .eq => c == .eq
  | .ne => c != .eq
  | .lt => c == .lt
  | .le => c != .gt
  | .gt => c == .gt
  | .ge => c != .lt

def compareNumbers (l : Option Int) (op : Op) (r : Option Int) : Bool :=
  match l, r with
  | some a, some b => ordered (compare a b) op
  | _, _ => match op with
    | .eq => l == r
    | .ne => l != r
    | _ => false

def numericDom : Operand → Option Dom
  | .val _ (some d) => if d.numeric then some d else none
  | _ => none

def compareOps (l : Operand) (op : Op) (r : Operand) : Bool :=
  let linked (i v : Nat) (d : Dom) : Bool :=
    match op with
    | .eq => d.slotOf v == some i
    | .ne => d.slotOf v != some i
    | _ => false
  match l, r with
  | .slot i, .val v (some d) => linked i v d
  | .val v (some d), .slot i => linked i v d
  | _, _ =>
    let dom := (numericDom l).orElse fun _ => numericDom r
    let isNum : Operand → Bool := fun | .num _ => true | _ => false
    if dom.isSome || isNum l || isNum r then
      let num : Operand → Option Int
        | .num n => some n
        | .slot s => some s
        | .val v d =>
          match ((d.bind fun d => if d.numeric then some d else none).orElse fun _ => dom) with
          | some d => d.number v
          | none => some v
      compareNumbers (num l) op (num r)
    else
      let index : Operand → Nat
        | .val v _ => v
        | .slot s => s
        | .num _ => 0
      ordered (compare (index l) (index r)) op

/-! ## Evaluation (`expr.rs::eval`) -/

namespace TS

variable (T : TS)

/-- The slot a reference names under the params' slots and the binders (outermost first). -/
def slotAt (params bound : List Nat) : At → Nat
  | .param p => params.getD p 0
  | .next p => params.getD p 0
  | .bound b => bound.getD b 0

def operand (s t : State) (params bound : List Nat) : Term → Operand
  | .slot v a =>
    let read := match a with | .next _ => t | _ => s
    .val (getV read v (slotAt params bound a)) ((T.var? v).map (·.dom))
  | .lit v => .val v none
  | .int n => .num n
  | .index a => .slot (slotAt params bound a)
  | .now => .num 0

/-- A predicate on the pre-state `s` and the successor `t`. Quantifiers range over the
present slots of `s`, each appended as the next binder. -/
def eval (s t : State) (params : List Nat) : List Nat → Pred → Bool
  | _, .tt => true
  | _, .ff => false
  | bound, .cmp l op r => compareOps (T.operand s t params bound l) op (T.operand s t params bound r)
  | bound, .inn x ys =>
    ys.attach.any fun ⟨y, _⟩ =>
      compareOps (T.operand s t params bound x) .eq (T.operand s t params bound y)
  | bound, .not p => !eval s t params bound p
  | bound, .and ps => ps.attach.all fun ⟨p, _⟩ => eval s t params bound p
  | bound, .or ps => ps.attach.any fun ⟨p, _⟩ => eval s t params bound p
  | bound, .all e p =>
    (List.range ((T.ent? e).map (·.slots) |>.getD 0)).all fun k =>
      !T.present s e k || eval s t params (bound ++ [k]) p
  | bound, .any e p =>
    (List.range ((T.ent? e).map (·.slots) |>.getD 0)).any fun k =>
      T.present s e k && eval s t params (bound ++ [k]) p
  | bound, .count e p op n =>
    let c := ((List.range ((T.ent? e).map (·.slots) |>.getD 0)).filter fun k =>
      T.present s e k && eval s t params (bound ++ [k]) p).length
    ordered (compare c n) op

/-! ## Steps (`explore/moves.rs`) -/

/-- The slots a param may bind (`candidate_slots`): the lowest absent slot for `new`, the
present slots for `existing`, `parent` and `triggered`, any slot for `earlier`. -/
def candidates (s : State) (p : Param) : List Nat :=
  match T.ent? p.ent with
  | none => []
  | some en =>
    let slots := List.range en.slots
    match p.role with
    | .new => (slots.filter fun k => getV s en.exists k == 0).take 1
    | .earlier _ => slots
    | _ => slots.filter fun k => getV s en.exists k == 1

/-- Every binding of the params, each on one of its candidates (`bindings`). -/
def bindings (s : State) (ps : List Param) : List (List Nat) :=
  ps.foldr (fun p acc => (T.candidates s p).flatMap fun k => acc.map (k :: ·)) [[]]

/-- Every way to pick one value per choice. -/
def picks : List (Nat × Nat × List Nat) → List (List (Nat × Nat × Nat))
  | [] => [[]]
  | (v, k, vs) :: rest => vs.flatMap fun x => (picks rest).map ((v, k, x) :: ·)

/-- The accumulator of the effects: the state so far, the params deleted, the choices left. -/
abbrev Acc := State × List Nat × List (Nat × Nat × List Nat)

/-- One effect of action `a` under binding `b`, on the pre-state `s` (`each_successor`'s loop):
a create, an assignment and a transition with one target write at once, a delete and a choice
are kept for later. -/
def effStep (a : Action) (b : List Nat) (s : State) : Acc → Eff → Acc
  | (t, del, ch), .create p =>
    match T.ent? (a.params.getD p ⟨0, .existing⟩).ent with
    | some en => (setV t en.exists (b.getD p 0) 1, del, ch)
    | none => (t, del, ch)
  | (t, del, ch), .delete p => (t, del ++ [p], ch)
  | (t, del, ch), .assign v p rhs =>
    let x := match rhs with
      | .lit x => x
      | .param q =>
        match (T.var? v).map (·.dom) with
        | some (Dom.inst _ true) => b.getD q 0 + 1
        | _ => b.getD q 0
    (setV t v (b.getD p 0) x, del, ch)
  | (t, del, ch), .trans v p arms =>
    match (arms.filter (·.src == getV s v (b.getD p 0))).map (·.dst) with
    | [] => (t, del, ch)
    | [x] => (setV t v (b.getD p 0) x, del, ch)
    | xs => (t, del, ch ++ [(v, p, xs)])
  | (t, del, ch), .choose v p vs => (t, del, ch ++ [(v, p, vs)])
  | (t, del, ch), .tick => (t, del, ch)

/-- A delete of param `p` (`each_successor`, after the loop): the row's columns back at base,
its existence deleted; its owners and run marks kept. -/
def delStep (a : Action) (b : List Nat) (t : State) (p : Nat) : State :=
  match T.ent? (a.params.getD p ⟨0, .existing⟩).ent with
  | some en =>
    let t := en.columns.foldl (fun t v =>
      setV t v (b.getD p 0) ((T.var? v).map (·.base) |>.getD 0)) t
    setV t en.exists (b.getD p 0) 2
  | none => t

/-- One pick of the choices, applied. -/
def applyPick (t : State) (pk : List (Nat × Nat × Nat)) : State :=
  pk.foldl (fun t (v, k, x) => setV t v k x) t

/-- The successors of action `a` under binding `b` (`each_successor`): the effects but the
choices applied to `s` in order, then the deletes (a deleted row's columns at base, its
existence deleted, its owners and run marks kept), then one successor per pick of the choices
on rows not deleted. -/
def effects (a : Action) (b : List Nat) (s : State) : List State :=
  let (t, del, ch) := a.effects.foldl (T.effStep a b s) (s, [], [])
  let t := del.foldl (T.delStep a b) t
  let ch := ch.filter fun (_, p, _) => !del.contains p
  (picks (ch.map fun (v, p, vs) => (v, b.getD p 0, vs))).map (applyPick t)

/-- How many values a domain has (`Domain::size`). -/
def domSize : Dom → Nat
  | .existence => 3
  | .enum vs => vs.length
  | .nenum vs => vs.length + 1
  | .bool => 2
  | .nbool => 3
  | .nullable => 2
  | .int => T.intMax + 1
  | .nint => T.intMax + 2
  | .inst parent opt => ((T.ent? parent).map (·.slots) |>.getD 0) + (if opt then 1 else 0)

/-- The values var `v` may start with at slot `k` of a present row (`Start`): its base, any
value of its domain, or the slot's own index. -/
def startVals (v k : Nat) : List Nat :=
  match T.var? v with
  | none => [0]
  | some x => match x.start with
    | .base => [x.base]
    | .any => List.range (T.domSize x.dom)
    -- The slot's own index, through the owner's encoding (`Domain::of_slot`).
    | .identity => [match x.dom with | .inst _ true => k + 1 | _ => k]

/-- The initial states (D4, `starts.rs`): a pre-existing entity's slots present and each var
by its start, a created entity's slots absent at base, the vars of no entity at base. -/
def inits : List State :=
  let perVar (v : Nat) (x : Var) : List (List Nat) :=
    let e := match x.kind with
      | .exists e => some e
      | .column e _ _ => some e
      | .owner c _ => some c
      | .run e _ => some e
      | .other => none
    match e.bind T.ent? with
    | none => [[x.base]]
    | some en =>
      if v == en.exists then [List.replicate en.slots (if en.pre then 1 else 0)]
      else if en.pre then
        (List.range en.slots).foldr (fun k acc =>
          (T.startVals v k).flatMap fun a => acc.map (a :: ·)) [[]]
      else [List.replicate en.slots x.base]
  T.vars.zipIdx.foldr (fun (x, v) acc =>
    (perVar v x).flatMap fun col => acc.map (col :: ·)) [[]]

/-- The successors of `s`: per action, binding and successor whose guards hold on `s` and the
successor, the action's index and the successor (`moves`). -/
def succ (s : State) : List (Nat × State) :=
  T.acts.zipIdx.flatMap fun (a, i) =>
    (T.bindings s a.params).flatMap fun b =>
      ((T.effects a b s).filter fun t => a.guards.all fun g => T.eval s t b [] g).map (i, ·)

end TS

end RdraIsh.Built
