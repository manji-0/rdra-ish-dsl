import RdraIsh.Deep.Local2
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The local check of `Core₃ₐ`: a step that writes a parent and one of its children

docs/design/lean-deep-compile.md, "Core₃". `Core₂ₐ`, and a use case may write a row and one child
that names it (`Act.other`, `Link.parentOf`, D7): update or create the row and create the child,
or update or delete the row and update the child. The build writes such a step as one action with a param per row, each guard and
effect on one of them, a created child's owner assigned from the parent's param, and an updated
child linked to it by a guard on its owner var (`linkVar`). The check splits the step into two
actions of one row each (`splitAct`, `splitB`): the parent's part, and the child's, whose parent
param, for a created child, is the parent's row. The split model and the split built system
must pass `Core₂ₐ`'s check (`check2`), the built action must be exactly the two parts and the
links, and the built actions must have distinct names, each a model action's.
`Local3Sound.lean` proves the check sound (`check3_sound`).
-/

namespace RdraIsh.Built

/-! ## Renaming params -/

def At.ren (σ : Nat → Nat) : Built.At → Built.At
  | .param p => .param (σ p)
  | .next p => .next (σ p)
  | .bound b => .bound b

def Term.ren (σ : Nat → Nat) : Built.Term → Built.Term
  | .slot v a => .slot v (a.ren σ)
  | .index a => .index (a.ren σ)
  | t => t

def Pred.ren (σ : Nat → Nat) : Built.Pred → Built.Pred
  | .tt => .tt
  | .ff => .ff
  | .cmp l op r => .cmp (l.ren σ) op (r.ren σ)
  | .inn t ts => .inn (t.ren σ) (ts.map (·.ren σ))
  | .not p => .not (p.ren σ)
  | .and ps => .and (ps.attach.map fun ⟨p, _⟩ => p.ren σ)
  | .or ps => .or (ps.attach.map fun ⟨p, _⟩ => p.ren σ)
  | .all e p => .all e (p.ren σ)
  | .any e p => .any e (p.ren σ)
  | .count e p op n => .count e (p.ren σ) op n

def Rhs.ren (σ : Nat → Nat) : Built.Rhs → Built.Rhs
  | .lit v => .lit v
  | .param q => .param (σ q)

def Eff.ren (σ : Nat → Nat) : Built.Eff → Built.Eff
  | .create p => .create (σ p)
  | .delete p => .delete (σ p)
  | .assign v p rhs => .assign v (σ p) (rhs.ren σ)
  | .trans v p arms => .trans v (σ p) arms
  | .choose v p vs => .choose v (σ p) vs
  | .tick => .tick

/-! ## The params a guard or an effect reads -/

def At.param? : Built.At → Option Nat
  | .param p => some p
  | .next p => some p
  | .bound _ => none

def Term.params : Built.Term → List Nat
  | .slot _ a => a.param?.toList
  | .index a => a.param?.toList
  | _ => []

def Pred.params : Built.Pred → List Nat
  | .cmp l _ r => l.params ++ r.params
  | .inn t ts => t.params ++ ts.flatMap Built.Term.params
  | .not p => p.params
  | .and ps => ps.attach.flatMap fun ⟨p, _⟩ => p.params
  | .or ps => ps.attach.flatMap fun ⟨p, _⟩ => p.params
  | .all _ p => p.params
  | .any _ p => p.params
  | .count _ p _ _ => p.params
  | _ => []

def Term.slotVars : Built.Term → List Nat
  | .slot v _ => [v]
  | _ => []

def Term.nextVars : Built.Term → List Nat
  | .slot v (.next _) => [v]
  | _ => []

/-- The vars a guard reads at a slot. -/
def Pred.slotVars : Built.Pred → List Nat
  | .cmp l _ r => l.slotVars ++ r.slotVars
  | .inn t ts => t.slotVars ++ ts.flatMap Built.Term.slotVars
  | .not p => p.slotVars
  | .and ps => ps.attach.flatMap fun ⟨p, _⟩ => p.slotVars
  | .or ps => ps.attach.flatMap fun ⟨p, _⟩ => p.slotVars
  | .all _ p => p.slotVars
  | .any _ p => p.slotVars
  | .count _ p _ _ => p.slotVars
  | _ => []

/-- The vars a guard reads on the successor. -/
def Pred.nextVars : Built.Pred → List Nat
  | .cmp l _ r => l.nextVars ++ r.nextVars
  | .inn t ts => t.nextVars ++ ts.flatMap Built.Term.nextVars
  | .not p => p.nextVars
  | .and ps => ps.attach.flatMap fun ⟨p, _⟩ => p.nextVars
  | .or ps => ps.attach.flatMap fun ⟨p, _⟩ => p.nextVars
  | .all _ p => p.nextVars
  | .any _ p => p.nextVars
  | .count _ p _ _ => p.nextVars
  | _ => []

/-- The entities a guard quantifies over. -/
def Pred.quantEnts : Built.Pred → List Nat
  | .not p => p.quantEnts
  | .and ps => ps.attach.flatMap fun ⟨p, _⟩ => p.quantEnts
  | .or ps => ps.attach.flatMap fun ⟨p, _⟩ => p.quantEnts
  | .all e p => e :: p.quantEnts
  | .any e p => e :: p.quantEnts
  | .count e p _ _ => e :: p.quantEnts
  | _ => []

/-- The var an effect writes. -/
def Eff.var? : Built.Eff → Option Nat
  | .assign v _ _ | .trans v _ _ | .choose v _ _ => some v
  | _ => none

/-- The row param of an effect. -/
def Eff.row? : Built.Eff → Option Nat
  | .create p | .delete p | .assign _ p _ | .trans _ p _ | .choose _ p _ => some p
  | .tick => none

end RdraIsh.Built

namespace RdraIsh.Deep

/-! ## The split of a two-entity step -/

/-- The parent's part of two-entity action `a`: its update or create, guarded by the reads of its
guard that do not read the other row. -/
def mainAct (a : Act) : Act :=
  { a with name := a.name ++ "#main", other := none, guard := a.guard.filter (·.place != .other) }

/-- A guard of the other row's write, read as a guard of the row's own step: its reads of the
other row (`At.other`) read the param. -/
def otherToParam (g : Guard) : Guard := g.map fun rd => { rd with place := .param }

/-- The other row's writes, their guards read as the row's own. -/
def childWrites (ws : List Write) : List Write :=
  ws.map fun w => { w with choices := w.choices.map fun c => { c with guard := c.guard.map otherToParam } }

/-- The child's part of two-entity action `a` with other row `o`: its create or update, guarded by
the reads of `a`'s guard of the other row, read as its own. -/
def childAct (a : Act) (o : Other) : Act :=
  { name := a.name ++ "#child", ent := o.ent, kind := o.kind, writes := childWrites o.writes,
    guard := otherToParam (a.guard.filter (·.place == .other)) }

def splitAct (a : Act) : List Act :=
  match a.other with
  | some o => [mainAct a, childAct a o]
  | none => [a]

/-- The model with each two-entity action split into its two rows. -/
def M3 (M : Model) : Model := { M with acts := M.acts.flatMap splitAct }

/-- The built entity a var is the existence or a column of. -/
def varEntOf (T : TS) (v : Nat) : Option Nat :=
  (T.var? v).bind fun x => match x.kind with
    | .exists e => some e
    | .column e _ _ => some e
    | _ => none

/-- The params of built action `b` on model entities `pe` (the parent) and `ce` (the child):
their indices, when `b` has exactly these two. -/
def twoParams (M : Model) (T : TS) (pe ce : Nat) (b : Action) : Option (Nat × Nat) :=
  match bent M T pe, bent M T ce, b.params with
  | some pb, some cb, [p0, p1] =>
    if pb == cb then none
    else if p0.ent == pb && p1.ent == cb then some (0, 1)
    else if p0.ent == cb && p1.ent == pb then some (1, 0)
    else none
  | _, _, _ => none

/-- The renaming that puts param `pm` at 0 (the parent's part). -/
def renMain (pm : Nat) (p : Nat) : Nat := if p = pm then 0 else p + 2

/-- The renaming that puts param `pc` at 0 and `pm` at 1 (the child's part). -/
def renChild (pm pc : Nat) (p : Nat) : Nat := if p = pc then 0 else if p = pm then 1 else p + 2

/-- A guard of built action `b` of two-entity action `a` that goes to the parent's part: one on
the parent's param `pm` alone. A guard on no param, a constant the builder folded, goes to the
child's part when `a`'s guard reads the other row, since such a read goes there. -/
def mainG (a : Act) (pm : Nat) (g : Pred) : Bool :=
  g.params.all (· == pm) && !(g.params.isEmpty && a.guard.any (·.place == .other))

/-- The parent's part of built action `b`: the guards and effects on the parent's param. -/
def mainB (a : Act) (b : Action) (pm : Nat) : Action :=
  { name := a.name ++ "#main", params := [b.params.getD pm ⟨0, .existing⟩],
    guards := (b.guards.filter (mainG a pm)).map (·.ren (renMain pm)),
    effects := (b.effects.filter fun x => x.row? == some pm).map (·.ren (renMain pm)) }

/-- A guard that links the child's row to the parent's: the child's owner var at its param is the
parent's param's slot. -/
def linkVar (pm pc : Nat) : Pred → Option Nat
  | .cmp (.slot ov (.param p)) .eq (.index (.param q)) => if p = pc ∧ q = pm then some ov else none
  | _ => none

def linkG (pm pc : Nat) (g : Pred) : Bool := (linkVar pm pc g).isSome

/-- Does two-entity action `a` move its child to its parent's row by assigning the child's owner:
when it creates its parent and updates an existing child, or creates a child on an `.optional()`
key, whose owner the split's create of the child leaves unlinked? -/
def moves (M : Model) (a : Act) : Bool :=
  match a.other with
  | some o =>
    (a.kind == .create && o.kind == .update) ||
      (o.kind == .create && match o.link with
        | .parentOf k => M.keyOptional o.ent k
        | .childOf _ => false)
  | none => false

/-- The move of the child to the created parent in a step that `moves`: the child's owner var at
its param assigned the parent's param's slot. -/
def isMove (M : Model) (a : Act) (pm pc : Nat) : Built.Eff → Bool
  | .assign _ p (.param q) => moves M a && p == pc && q == pm
  | _ => false

/-- The guard of a step that `moves` that the child is unlinked (under `.optional()`): its owner
var at its param is `0`. -/
def unlinkVar (pc : Nat) : Pred → Option Nat
  | .cmp (.slot ov (.param p)) .eq (.lit 0) => if p = pc then some ov else none
  | _ => none

def isUnlink (M : Model) (a : Act) (pc : Nat) (g : Pred) : Bool := moves M a && (unlinkVar pc g).isSome

/-- The child's part of built action `b`: the guards and effects on the child's param but the
links, a move's assignment and unlink guards, and for a created child the parent's param as the
parent its key binds. -/
def childB (M : Model) (a : Act) (b : Action) (pm pc : Nat) : Action :=
  { name := a.name ++ "#child",
    params := b.params.getD pc ⟨0, .new⟩ ::
      (if a.other.any (·.kind == .create) && !moves M a then
        [{ b.params.getD pm ⟨0, .existing⟩ with role := .parent }] else []),
    guards := (b.guards.filter fun g => !mainG a pm g && !linkG pm pc g && !isUnlink M a pc g).map
      (·.ren (renChild pm pc)),
    effects := (b.effects.filter fun x => x.row? != some pm && !isMove M a pm pc x).map
      (·.ren (renChild pm pc)) }

/-- The built actions of the split model: a two-entity action's built action split in two. -/
def splitB (M : Model) (T : TS) (b : Action) : List Action :=
  match M.acts.find? (·.name == b.name) with
  | some a => match a.other with
    | some o => match twoParams M T a.ent o.ent b with
      | some (pm, pc) => [mainB a b pm, childB M a b pm pc]
      | none => [b]
    | none => [b]
  | none => [b]

def T3 (M : Model) (T : TS) : TS := { T with acts := T.acts.flatMap (splitB M T) }

/-! ## The check -/

/-- The two-entity steps of `Core₃ₐ`, whose guard reads the other row without quantifiers:
- an update of a row, or a create of a row with no mandatory key, that creates one child naming
  it on its only mandatory key, with no writes of its own;
- an update or a delete of a row, or a create of a row with no mandatory key, and an update of
  one child naming it on a key, whose writes' guards read the child alone, without quantifiers;
- an update of a row, or a create of a row with no mandatory key, that creates one child naming it
  on an `.optional()` key, with no writes of its own and no mandatory key. -/
def twoOk (M : Model) (a : Act) : Bool :=
  match a.other with
  | none => true
  | some o =>
    a.guard.all (fun rd => rd.place != .other || rd.quants.isEmpty) &&
    (a.writes ++ o.writes).all (·.choices.all (·.copy.isNone)) &&
    match o.link, M.ents[o.ent]? with
    | .parentOf k, some ce => match ce.keys[k]? with
      | some key => key.parent == a.ent &&
        ((a.kind == .update ||
            (a.kind == .create && (M.ents[a.ent]?.all fun e => e.keys.all (·.optional)))) &&
          o.kind == .create && o.writes.isEmpty && !key.optional &&
          (ce.keys.zipIdx.all fun (k', ki) => ki == k || k'.optional) ||
         (a.kind == .update || a.kind == .delete ||
            (a.kind == .create && (M.ents[a.ent]?.all fun e => e.keys.all (·.optional)))) &&
          o.kind == .update &&
          (o.writes.all fun w => w.choices.all fun c => c.guard.all fun g =>
            g.all fun rd => rd.place == .other && rd.quants.isEmpty) ||
         (a.kind == .update ||
            (a.kind == .create && (M.ents[a.ent]?.all fun e => e.keys.all (·.optional)))) &&
          o.kind == .create && o.writes.isEmpty && key.optional && ce.keys.all (·.optional))
      | none => false
    | _, _ => false

/-- The built action of a two-entity step is its two parts: each guard on one row, each effect
on one row, the child's on its param but for the assignment of its owner from the parent's. -/
def twoBOk (M : Model) (T : TS) (a : Act) (b : Action) : Bool :=
  match a.other with
  | none => true
  | some o => match twoParams M T a.ent o.ent b with
    | some (pm, pc) =>
      (b.params.getD pm ⟨0, .new⟩).role ==
        (if a.kind = .create then .new else .existing) &&
      (b.params.getD pc ⟨0, .existing⟩).role ==
        (if o.kind = .create then .new else .existing) &&
      let pb := (b.params.getD pm ⟨0, .existing⟩).ent
      let cb := (b.params.getD pc ⟨0, .existing⟩).ent
      let mainVar (v : Nat) := varEntOf T v == some pb
      let links := b.guards.filter (linkG pm pc)
      (if o.kind = .create then links.isEmpty
        else if a.kind = .create then links.isEmpty
        else !links.isEmpty && match ownerVar T cb pb with
          | some ov => links.all (linkVar pm pc · == some ov)
          | none => false) &&
      (!moves M a || match ownerVar T cb pb, o.link with
        | some ov, .parentOf k =>
          let unlinks := b.guards.filter (isUnlink M a pc)
          (b.effects.filter (isMove M a pm pc)).map Built.Eff.var? == [some ov] &&
          unlinks.all (unlinkVar pc · == some ov) &&
          unlinks.isEmpty == !(o.kind == .update && M.keyOptional o.ent k) &&
          b.guards.all (fun g => !g.nextVars.contains ov) &&
          b.effects.all (fun x => isMove M a pm pc x || x.var? != some ov)
        | _, _ => false) &&
      b.guards.all (fun g => if mainG a pm g then g.nextVars.all mainVar
        else linkG pm pc g || g.params.all (· == pc) && g.slotVars.all (!mainVar ·) &&
          g.quantEnts.all (· != pb)) &&
      b.effects.all fun x =>
        (x.row? == some pm && (if a.kind = .delete then (match x with | .delete _ => true | _ => false) else (match x with
          | .assign _ _ (.param _) | .delete _ | .tick => false
          | _ => true) && (x.var?.all mainVar))) ||
        (x.row? == some pc && (match x with
          | .assign _ _ (.param q) => q == pm && (o.kind == .create || moves M a)
          | .create _ => o.kind == .create
          | .delete _ | .tick => false
          | _ => true) && (x.var?.all (!mainVar ·)))
    | none => false

/-- The local check of `Core₃ₐ`. -/
def check3 (M : Model) (T : TS) (β : Bounds) : Bool :=
  M.acts.all (twoOk M) && (M.acts.map (·.name)).Nodup' && (T.acts.map (·.name)).Nodup' &&
    (T.acts.all fun b => M.acts.any (·.name == b.name)) &&
    (M.acts.all fun a => match T.acts.find? (·.name == a.name) with
      | some b => twoBOk M T a b
      | none => false) &&
    check2 (M3 M) (T3 M T) β

/-- `Core₃ₐ`: the split model is in `Core₂ₐ`, and every two-entity step is of the shape the
check splits. -/
def Model.core3a (M : Model) : Bool := M.acts.all (twoOk M) && (M3 M).core2a

def check3Why (M : Model) (T : TS) (β : Bounds) : String :=
  if !M.core3a then "outside Core₃ₐ"
  else if !(M.acts.map (·.name)).Nodup' || !(T.acts.map (·.name)).Nodup' then "the actions' names"
  else if !(T.acts.all fun b => M.acts.any (·.name == b.name)) then
    "a built action no model action names"
  else match M.acts.find? fun a => match T.acts.find? (·.name == a.name) with
      | some b => !twoBOk M T a b
      | none => true with
    | some a => s!"{a.name}: the two rows of the built action"
    | none => if check3 M T β then "passes" else check2Why (M3 M) (T3 M T) β

end RdraIsh.Deep
