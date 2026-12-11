import RdraIsh.Deep.Semantics
import RdraIsh.Deep.Built

/-!
# Holding a built system to the deep semantics, one action and one row at a time

For a model of the fragment `Core₀` (no keys, every action on one entity, guards on the
step's row only, values from `sets`, `present` and `transitions` with `.when` guards), a step
reads and writes one row: the slot it binds. So the built system has the model's transitions
when (1) the two have the same initial states, (2) each action binds as the model's does, and
(3) on every value of that one row, the built action's guards and effects leave the rows the
model's `Act.post` leaves. `check` decides all three without exploring any state: (3) ranges
over the values of one row, so its cost does not grow with the slots per entity. A model that
passes is held to its semantics at the one bound β the built system was built at, not at
every number of slots or every Int range (docs/design/lean-deep-compile.md).

The map between the two: entity `i` of the model is entity `i` of the built system, with the
same name; a column is the built var of its entity and name, and a column with no var holds its
base value in every reachable state of both; a value is encoded as the built domain orders its
values (null first).
-/

namespace RdraIsh.Deep

open Built

/-! ## The map -/

/-- The built entity of model entity `i`: the one of the same name (the build orders entities
by id, the model by declaration). -/
def bent (M : Model) (T : TS) (i : Nat) : Option Nat :=
  M.ents[i]?.bind fun e => T.ents.findIdx? (·.name == e.name)

/-- The built var of column `name` of built entity `e`. -/
def colVar (T : TS) (e : Nat) (name : String) : Option Nat :=
  T.vars.zipIdx.findSome? fun (v, i) =>
    match v.kind with
    | .column e' n _ => if e' == e && n == name then some i else none
    | _ => none

/-- A value as a built domain encodes it. -/
def encVal : Dom → Val → Option Nat
  | .enum vs, .enum n => vs.idxOf? n
  | .nenum _, .null => some 0
  | .nenum vs, .enum n => (vs.idxOf? n).map (· + 1)
  | .bool, .bool b => some (if b then 1 else 0)
  | .nbool, .null => some 0
  | .nbool, .bool b => some (if b then 2 else 1)
  | .nullable, .null => some 0
  | .nullable, .present => some 1
  | .int, .int n => if n ≥ 0 then some n.toNat else none
  | .nint, .null => some 0
  | .nint, .int n => if n ≥ 0 then some (n.toNat + 1) else none
  | _, _ => none

def encEx : Ex → Nat
  | .absent => 0
  | .present => 1
  | .deleted => 2

/-- The values a row of `e` may hold in a reachable state: per column its domain at Int
bound `m`, or its base value when the built system has no var for it. -/
def rowVals (T : TS) (m : Nat) (bi : Nat) (e : Ent) : List (List Val) :=
  cartesian <| e.cols.map fun c =>
    match colVar T bi c.name with
    | some _ => c.domain m
    | none => [c.base]

/-! ## The fragment -/

/-- A copy from the step's own row (D8). -/
def Src.isOwn : Src → Bool
  | .own _ => true
  | .parent _ _ => false

/-- The model is in `Core₀`. -/
def Model.core0 (M : Model) : Bool :=
  M.splits.isEmpty && M.ents.all (·.keys.isEmpty) &&
    M.ents.all (·.cols.all fun c => c.variationValues.isNone) &&
    (M.acts.all fun a =>
      a.other.isNone &&
        (a.guard.all fun r => r.place == .param && r.quants.isEmpty) &&
        a.writes.all fun w => w.choices.all fun c =>
          (c.copy.all Src.isOwn) && (c.guard.all fun g => g.all fun r => r.place == .param && r.quants.isEmpty)) &&
    M.pathFree

/-- A guard on the step's row alone, read on `x`. -/
def rowHolds (x : Row) (g : Guard) : Bool := g.all (·.body.eval x)

/-! ## Row-local built actions -/

/-- A term reads only param 0's slot of a var of entity `e`, or is a literal. -/
def Built.Term.local (T : TS) (e : Nat) : Built.Term → Bool
  | .slot v (.param 0) | .slot v (.next 0) =>
    match T.var? v with
    | some x => match x.kind with
      | .exists e' => e' == e
      | .column e' _ _ => e' == e
      | _ => false
    | none => false
  | .lit _ => true
  | .int _ => true
  | _ => false

def Built.Pred.local (T : TS) (e : Nat) : Built.Pred → Bool
  | .tt => true
  | .ff => true
  | .cmp l _ r => Built.Term.local T e l && Built.Term.local T e r
  | .inn t ts => Built.Term.local T e t && ts.all (Built.Term.local T e)
  | .not p => Built.Pred.local T e p
  | .and ps => ps.attach.all fun ⟨p, _⟩ => Built.Pred.local T e p
  | .or ps => ps.attach.all fun ⟨p, _⟩ => Built.Pred.local T e p
  | _ => false

def Built.Eff.local (T : TS) (e : Nat) : Built.Eff → Bool
  | .create 0 => true
  | .delete 0 => true
  | .assign v 0 (.lit _) | .trans v 0 _ | .choose v 0 _ =>
    match T.var? v with
    | some x => match x.kind with
      | .column e' _ _ => e' == e
      | _ => false
    | none => false
  | _ => false

/-- A built action on one row of `e`: one param of `e`, of the role the kind binds, and
guards and effects that read and write only that row. -/
def Built.Action.local (T : TS) (e : Nat) (kind : Kind) (b : Built.Action) : Bool :=
  (match b.params with
   | [p] => p.ent == e && p.role == (if kind = .create then .new else .existing)
   | _ => false) &&
  b.guards.all (Built.Pred.local T e) && b.effects.all (Built.Eff.local T e)

/-! ## The check -/

/-- The built state of `T` with every var at its base on each slot of its entity. -/
def baseState (T : TS) : Built.State :=
  T.vars.map fun v =>
    let slots := match v.kind with
      | .exists e' | .column e' _ _ | .run e' _ => (T.ent? e').map (·.slots) |>.getD 1
      | .owner c _ => (T.ent? c).map (·.slots) |>.getD 1
      | .other => 1
    List.replicate slots v.base

/-- `t` with slot `k` of built entity `en` holding existence `ex` and the values `vals` of its
vars. -/
def putRow (t : Built.State) (en : Built.Ent) (k ex : Nat) (vals : List (Nat × Nat)) :
    Built.State :=
  vals.foldl (fun t (v, x) => setV t v k x) (setV t en.exists k ex)

/-- The built state of `T` with every slot at base (absent) but slot 0 of entity `e`, which
holds the existence and values `x` encodes. -/
def oneRow (T : TS) (_e : Nat) (en : Built.Ent) (ex : Nat) (vals : List (Nat × Nat)) :
    Built.State :=
  putRow (baseState T) en 0 ex vals

/-- Row `x` of entity `ei` as the built system holds it: its existence and the value of each
column that has a var. -/
def encRow (T : TS) (bi : Nat) (e : Ent) (x : Row) : Option (Nat × List (Nat × Nat)) := do
  let vals ← (e.cols.zip x.vals).filterMapM fun (c, v) =>
    match colVar T bi c.name with
    | none => pure none
    | some var => do
      let d ← (T.var? var).map (·.dom)
      let n ← encVal d v
      pure (some (var, n))
  pure (encEx x.ex, vals)

/-- The rows slot 0 of entity `ei` holds after built action `b` from `s`. -/
def builtPosts (T : TS) (ei : Nat) (en : Built.Ent) (vars : List Nat) (b : Built.Action)
    (s : Built.State) : List (Nat × List (Nat × Nat)) :=
  ((T.effects b [0] s).filter fun t => b.guards.all fun g => T.eval s t [0] [] g).map fun t =>
    (getV t en.exists 0, vars.map fun v => (v, getV t v 0))

/-- No element twice. -/
def _root_.List.Nodup' {α : Type} [BEq α] : List α → Bool
  | [] => true
  | x :: xs => !xs.contains x && xs.Nodup'

/-- Two lists hold the same elements. -/
def sameSet {α : Type} [BEq α] (xs ys : List α) : Bool :=
  xs.all (ys.contains ·) && ys.all (xs.contains ·)

/-- Action `a` of the model agrees with built action `b` on every value of its row. -/
def actOk (M : Model) (T : TS) (m : Nat) (a : Act) (b : Built.Action) : Bool :=
  match M.ents[a.ent]?, bent M T a.ent with
  | some e, some bi =>
    match T.ent? bi with
    | none => false
    | some en =>
    let vars := e.cols.filterMap fun c => colVar T bi c.name
    Built.Action.local T bi a.kind b &&
      -- A create binds the absent row at base values; an update or a delete any present row
      -- of values in the domains.
      (if a.kind = .create then [e.baseVals] else rowVals T m bi e).all fun vals =>
        let x : Row := { ex := if a.kind = .create then .absent else .present, vals }
        match encRow T bi e x with
        | none => false
        | some (ex, xs) =>
          let posts := a.post m e (fun r g => rowHolds r g) (fun _ _ _ => none) [] x
          let want := posts.map (encRow T bi e)
          -- C9: a row the step leaves is one the check ranges over (its values in the domains).
          posts.all (fun r => r.owners.isEmpty && r.runs.isEmpty &&
            (r.ex != .present || (rowVals T m bi e).contains r.vals) &&
            (r.ex == .present || r.vals == e.baseVals)) &&
          want.all Option.isSome &&
            sameSet (want.filterMap id) (builtPosts T bi en vars b (oneRow T bi en ex xs))
  | _, _ => false

/-- The initial values agree: every entity of the model is the built entity of its index,
with its name, slots and birth; every column's base is its var's base, and every var starts
at its base. -/
def initOk (M : Model) (T : TS) (β : Bounds) : Bool :=
  M.ents.length == T.ents.length && T.vars.all (·.start == .base) &&
    M.ents.zipIdx.all fun (e, i) =>
      match (bent M T i).bind fun bi => (T.ent? bi).map (bi, ·) with
      | none => false
      | some (bi, en) =>
        en.slots == β.slots i && en.pre == !M.created i &&
          en.owners.isEmpty && (rowVals T β.intMax bi e).contains e.baseVals &&
          e.cols.all fun c =>
            match colVar T bi c.name with
            | none => true
            | some v => match T.var? v with
              | some x => encVal x.dom c.base == some x.base
              | none => false

/-- Every var of the built system is an existence or a column of a model column. -/
def varsOk (M : Model) (T : TS) : Bool :=
  let ment (e : Nat) := (T.ent? e).bind fun en => M.ents.find? (·.name == en.name)
  T.vars.all fun v => match v.kind with
    | .exists e => (ment e).isSome
    | .column e n _ => ((ment e).map fun en => en.cols.any (·.name == n)).getD false
    | _ => false

/-- Each built entity's existence is an existence var of it, and its columns are column vars of
it, as a delete resets them. -/
def entsOk (T : TS) : Bool :=
  T.ents.zipIdx.all fun (en, i) =>
    (T.var? en.exists).any (·.kind == .exists i) &&
      en.columns.all fun v => (T.var? v).any fun x =>
        match x.kind with
        | .column e _ _ => e == i
        | _ => false

/-- The names the map reads are distinct: built entities (C2), built column vars per entity
and name (C4), and built actions (C6). -/
def namesOk (T : TS) : Bool :=
  let cols := T.vars.filterMap fun v => match v.kind with
    | .column e n _ => some (e, n)
    | _ => none
  let exs := T.vars.filterMap fun v => match v.kind with
    | .exists e => some e
    | _ => none
  (T.ents.map (·.name)).Nodup' && cols.Nodup' && exs.Nodup' && (T.acts.map (·.name)).Nodup'

/-- The check: `M` is in `Core₀`, has no clock, the initial values and vars agree, and the
actions are the built actions, by name, each agreeing with its built action row by row. -/
def check (M : Model) (T : TS) (β : Bounds) : Bool :=
  M.core0 && !T.clock && namesOk T && (M.ents.map (·.name)).Nodup' && entsOk T &&
    initOk M T β && varsOk M T &&
    M.acts.length == T.acts.length &&
    T.acts.all (fun b => M.acts.any (·.name == b.name)) &&
    M.ents.all (fun e => (e.cols.map (·.name)).Nodup') &&
    M.acts.all fun a =>
      match T.acts.find? (·.name == a.name) with
      | some b => actOk M T β.intMax a b
      | none => false

/-- The first part of `check` that fails, for the checker's report. -/
def checkWhy (M : Model) (T : TS) (β : Bounds) : String :=
  if !M.core0 then "outside Core₀" else if T.clock then "a clock"
  else if !namesOk T then "names the map reads twice"
  else if !(M.ents.map (·.name)).Nodup' then "two model entities of one name"
  else if !entsOk T then "the entities' vars"
  else if !initOk M T β then "the initial values" else if !varsOk M T then "the vars"
  else if M.acts.length != T.acts.length then s!"{M.acts.length} actions, {T.acts.length} built"
  else if !T.acts.all (fun b => M.acts.any (·.name == b.name)) then
    "a built action no action of the model names"
  else if !M.ents.all (fun e => (e.cols.map (·.name)).Nodup') then
    "two columns of one name in a model entity"
  else match M.acts.find? fun a => match T.acts.find? (·.name == a.name) with
      | some b => !actOk M T β.intMax a b
      | none => true with
    | some a =>
      match T.acts.find? (·.name == a.name) with
      | none => s!"no built action {a.name}"
      | some b =>
        if !((bent M T a.ent).any fun bi => Built.Action.local T bi a.kind b) then s!"{a.name}: the built action is not on one row"
        else s!"{a.name}: the rows differ"
    | none => "passes"

end RdraIsh.Deep
