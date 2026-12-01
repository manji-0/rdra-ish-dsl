import RdraIsh.Deep.Local3Ren
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The local check of split use cases (`Coreₛ`)

docs/design/lean-deep-compile.md, "Split use cases". A split use case (D10) of two steps on two
entities: the first step marks its row (the run mark), and the second binds a row of the first
step's entity that carries the mark (`Role.earlier`) and clears it. The build writes the mark as
a run var of the first step's entity, read by a guard and written by an assignment of each step.

The check reduces the model to one without the split, whose steps are ordinary actions (`MS`),
and the built system to one without the run var, the guards and assignments of it and the
earlier param (`TS0`), and asks `Core₁`'s check of those. It asks the run var's guards and
assignments of each step's built action besides.
-/

namespace RdraIsh.Built

/-- A guard reads var `v`. -/
def Pred.reads (v : Nat) (g : Pred) : Bool := g.slotVars.contains v

end RdraIsh.Built

namespace RdraIsh.Deep

/-- A run var. -/
def isRunVar (x : Var) : Bool :=
  match x.kind with
  | .run _ _ => true
  | _ => false

/-- Not a param an earlier step binds. -/
def notEarlier (p : Param) : Bool := match p.role with | .earlier _ => false | _ => true

/-- The model with its split use case's steps as ordinary actions. -/
def MS (M : Model) : Model :=
  { M with splits := [], acts := M.acts ++ M.splits.flatMap (·.steps) }

/-- A built action without the run var `rv`: its guards and effects on it and its earlier
params. -/
def stripRun (rv : Nat) (b : Action) : Action :=
  { b with
    params := b.params.filter notEarlier,
    guards := b.guards.filter fun g => !g.reads rv,
    effects := b.effects.filter fun x => x.var? != some rv }

/-- The built system without its run var, the last var. -/
def TS0 (T : TS) (rv : Nat) : TS :=
  { T with vars := T.vars.take rv, acts := T.acts.map (stripRun rv) }

/-- The guard `run(param p) == x`. -/
def runGuard (rv p x : Nat) : Pred := .cmp (.slot rv (.param p)) .eq (.lit x)

/-- A guard is `runGuard rv p x`. -/
def isRunGuard (rv p x : Nat) : Pred → Bool
  | .cmp (.slot v (.param q)) .eq (.lit y) => v == rv && q == p && y == x
  | _ => false

/-- An effect is `assign rv p (lit x)`. -/
def isRunAssign (rv p x : Nat) : Eff → Bool
  | .assign v q (.lit y) => v == rv && q == p && y == x
  | _ => false

/-- The run guards and assignments of a step's built action: the guards and effects on `rv` are
exactly `run(p) == x` (when `x` is given) and `run(p) := y`. -/
def runOk (rv p : Nat) (x : Option Nat) (y : Nat) (b : Action) : Bool :=
  (match x with
    | some x => (b.guards.filter (·.reads rv)).length == 1 &&
        (b.guards.filter (·.reads rv)).all (isRunGuard rv p x)
    | none => (b.guards.filter (·.reads rv)).isEmpty) &&
  (b.effects.filter (·.var? == some rv)).length == 1 &&
  (b.effects.filter (·.var? == some rv)).all (isRunAssign rv p y)

/-- The local check of a split use case of two steps on two entities. The second step's built
action binds its params, then the first step's row as `Earlier` (its last param, `n`). -/
def checkS (M : Model) (T : TS) (β : Bounds) : Bool :=
  match M.splits, T.vars.findIdx? isRunVar with
  | [sp], some rv =>
    match sp.steps with
    | [a1, a2] =>
      a1.ent != a2.ent &&
      ((MS M).acts.map (·.name)).Nodup' &&
      rv + 1 == T.vars.length &&
      (match T.var? rv, bent M T a1.ent with
        | some x, some bA => x.kind == .run bA sp.name && x.base == 0 && x.start == .base &&
            (match x.dom with | .enum [_, _] => true | _ => false) &&
            T.ents.all fun en => en.exists != rv && !en.columns.contains rv
        | _, _ => false) &&
      (match T.acts.find? (·.name == a1.name), T.acts.find? (·.name == a2.name) with
        | some b1, some b2 =>
          let n := b2.params.length - 1
          runOk rv 0 (if a1.kind = .create then none else some 0) 1 b1 &&
          b1.params.all notEarlier &&
          runOk rv n (some 1) 0 b2 &&
          (match b2.params.getLast? with
            | some p1 => p1.role == .earlier 1 && some p1.ent == bent M T a1.ent
            | none => false) &&
          b2.params.dropLast.all notEarlier &&
          (b2.effects.all fun x => x.var? == some rv || (effBinds x).all (· < n)) &&
          (b2.guards.all fun g => g.reads rv || g.params.all (· < n))
        | _, _ => false) &&
      (T.acts.all fun b => b.name == a1.name || b.name == a2.name ||
        (b.guards.all (!·.reads rv) && b.effects.all (·.var? != some rv) &&
          b.params.all notEarlier)) &&
      check1 (MS M) (TS0 T rv) β
    | _ => false
  | _, _ => false

/-- Whether a model is of the fragment of `checkS`. -/
def Model.coreS (M : Model) : Bool :=
  match M.splits with
  | [sp] => match sp.steps with
    | [a1, a2] => a1.ent != a2.ent && (MS M).core1
    | _ => false
  | _ => false

def checkSWhy (M : Model) (T : TS) (β : Bounds) : String :=
  if !M.coreS then "outside Coreₛ"
  else match T.vars.findIdx? isRunVar with
    | none => "no run var"
    | some rv =>
      if checkS M T β then "passes"
      else if check1 (MS M) (TS0 T rv) β then "the run var's guards and assignments"
      else check1Why (MS M) (TS0 T rv) β

end RdraIsh.Deep
