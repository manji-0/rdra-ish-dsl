import RdraIsh.Deep.Local3Ren
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The local check of split use cases of any number of steps

docs/design/lean-deep-compile.md, "Split use cases". A split use case (D10) of `k ≥ 2` steps on
`k` entities. Step `n` (from 0) binds its own row, with no run mark unless it creates it, and,
for each earlier step `s`, a row of step `s`'s entity whose mark is `n` (`Role.earlier`); it
sets the marks of every row it binds to `n + 1`, or clears them at the last step. The build
writes the mark of each step's entity but the last's as a run var, the last `k - 1` vars, from
`r0` on: step `s`'s at `r0 + s`.

The check reduces the model to one without the split (`MS`) and the built system to one without
the run vars, their guards and assignments and the earlier params (`TSk`), and asks `Core₂ₐ`'s
check of those. It asks each step's built action for exactly the run guards and assignments
above besides (`runGuardsK`, `runAssignsK`).
-/

namespace RdraIsh.Deep

/-- Not a param an earlier step binds. -/
def notEarlier (p : Param) : Bool := match p.role with | .earlier _ => false | _ => true

/-- The model with its split use case's steps as ordinary actions. -/
def MS (M : Model) : Model :=
  { M with splits := [], acts := M.acts ++ M.splits.flatMap (·.steps) }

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

end RdraIsh.Deep

namespace RdraIsh.Built

/-- A guard reads a var from `r0` on. -/
def Pred.readsFrom (r0 : Nat) (g : Pred) : Bool := g.slotVars.any (r0 ≤ ·)

/-- An effect writes a var from `r0` on. -/
def Eff.runFrom (r0 : Nat) (x : Eff) : Bool := x.var?.any (r0 ≤ ·)

end RdraIsh.Built

namespace RdraIsh.Deep

/-- A built action without the vars from `r0` on: its guards and effects on them and its
earlier params. -/
def stripRunK (r0 : Nat) (b : Action) : Action :=
  { b with
    params := b.params.filter notEarlier,
    guards := b.guards.filter fun g => !g.readsFrom r0,
    effects := b.effects.filter fun x => !x.runFrom r0 }

/-- The built system without its run vars, the vars from `r0` on. -/
def TSk (T : TS) (r0 : Nat) : TS :=
  { T with vars := T.vars.take r0, acts := T.acts.map (stripRunK r0) }

/-- The mark step `n` of `k` leaves on the rows it binds. -/
def nextMark (n k : Nat) : Nat := if n + 1 < k then n + 1 else 0

/-- Two lists that agree pointwise. -/
def all2 {α β : Type} (f : α → β → Bool) : List α → List β → Bool
  | [], [] => true
  | a :: as, b :: bs => f a b && all2 f as bs
  | _, _ => false

/-- The run guards of step `n` of `k`, whose own params are the first `L`, as triples
`(var, param, mark)` of `runGuard`: its own row has no mark (but for a create, or at the last
step, whose entity has no run var), and the row of each earlier step `s`, param `L + s`, has
mark `n`. -/
def runGuardsK (r0 L n k : Nat) (kind : Kind) : List (Nat × Nat × Nat) :=
  (if n + 1 < k && kind != .create then [(r0 + n, 0, 0)] else []) ++
    (List.range n).map fun s => (r0 + s, L + s, n)

/-- The run assignments of step `n` of `k`, as triples `(var, param, mark)`: its own row's
mark (but at the last step) and each earlier row's, to `nextMark n k`. -/
def runAssignsK (r0 L n k : Nat) : List (Nat × Nat × Nat) :=
  (if n + 1 < k then [(r0 + n, 0, n + 1)] else []) ++
    (List.range n).map fun s => (r0 + s, L + s, nextMark n k)

/-- The earlier params of step `n`: a row of each earlier step's entity. -/
def earlierParams (M : Model) (T : TS) (sp : Split) (n : Nat) : List Param :=
  (List.range n).map fun s =>
    ⟨((sp.steps[s]?).bind fun a => bent M T a.ent).getD 0, .earlier (s + 1)⟩

/-- The built action of step `n`: its own params, then the earlier params; exactly the run
guards and assignments; its other guards and effects on its own params. -/
def stepOkK (M : Model) (T : TS) (r0 k : Nat) (sp : Split) (n : Nat) (a : Act) (b : Action) :
    Bool :=
  let L := b.params.length - n
  n ≤ b.params.length &&
  b.params.drop L == earlierParams M T sp n &&
  (b.params.take L).all notEarlier &&
  all2 (fun g (v, p, x) => isRunGuard v p x g) (b.guards.filter (·.readsFrom r0))
    (runGuardsK r0 L n k a.kind) &&
  all2 (fun e (v, p, x) => isRunAssign v p x e) (b.effects.filter (·.runFrom r0))
    (runAssignsK r0 L n k) &&
  (b.effects.all fun x => x.runFrom r0 || (effBinds x).all (· < L)) &&
  (b.guards.all fun g => g.readsFrom r0 || g.params.all (· < L))

/-- The run var of step `s`'s entity. -/
def runVarOk (M : Model) (T : TS) (r0 k : Nat) (sp : Split) (s : Nat) (a : Act) : Bool :=
  match T.var? (r0 + s), bent M T a.ent with
  | some x, some bA => x.kind == .run bA sp.name && x.base == 0 && x.start == .base &&
      (match x.dom with | .enum vs => vs.length == k | _ => false)
  | _, _ => false

/-- The local check of a split use case of `k ≥ 2` steps on `k` entities. -/
def checkS (M : Model) (T : TS) (β : Bounds) : Bool :=
  match M.splits with
  | [sp] =>
    let k := sp.steps.length
    let r0 := T.vars.length - (k - 1)
    2 ≤ k && k - 1 ≤ T.vars.length &&
    (sp.steps.map (·.ent)).Nodup' &&
    ((MS M).acts.map (·.name)).Nodup' &&
    ((sp.steps.take (k - 1)).zipIdx.all fun (a, s) => runVarOk M T r0 k sp s a) &&
    (T.ents.all fun en => en.exists < r0 && en.columns.all (· < r0)) &&
    (sp.steps.zipIdx.all fun (a, n) =>
      match T.acts.find? (·.name == a.name) with
      | some b => stepOkK M T r0 k sp n a b
      | none => false) &&
    (T.acts.all fun b => sp.steps.any (·.name == b.name) ||
      (b.guards.all (!·.readsFrom r0) && b.effects.all (!·.runFrom r0) &&
        b.params.all notEarlier)) &&
    ((MS M).acts.all fun a => a.writes.all (·.choices.all (·.copy.isNone))) &&
    check2 (MS M) (TSk T r0) β
  | _ => false

/-- Whether a model is of the fragment of `checkS`. -/
def Model.coreS (M : Model) : Bool :=
  match M.splits with
  | [sp] => 2 ≤ sp.steps.length && (sp.steps.map (·.ent)).Nodup' && (MS M).core2a &&
    (MS M).acts.all fun a => a.writes.all (·.choices.all (·.copy.isNone))
  | _ => false

def checkSWhy (M : Model) (T : TS) (β : Bounds) : String :=
  if !M.coreS then "outside Coreₛ"
  else match M.splits with
    | [sp] =>
      let r0 := T.vars.length - (sp.steps.length - 1)
      if checkS M T β then "passes"
      else if check2 (MS M) (TSk T r0) β then "the run vars' guards and assignments"
      else check2Why (MS M) (TSk T r0) β
    | _ => "outside Coreₛ"

end RdraIsh.Deep
