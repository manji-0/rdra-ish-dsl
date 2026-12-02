import RdraIsh.Deep.Local
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The local check of `Core₁`: keys

docs/design/lean-deep-compile.md, "Core₁". `Core₀` with `relate` keys: a create binds a present
parent slot per mandatory key, an update or a delete keeps the owners, a delete of a parent waits
until no present child names it. The row part of each action is `Core₀`'s check on the action
with its key parts stripped (`strip`); the key parts are checked by shape (`keyOk`).
-/

namespace RdraIsh.Deep

/-- `Core₁`: `Core₀` but keys, none from an entity to itself and at most one between two
entities. -/
def Model.core1 (M : Model) : Bool :=
  M.splits.isEmpty &&
    M.ents.zipIdx.all (fun (e, i) => e.keys.all fun k => k.parent != i && k.parent < M.ents.length) &&
    M.ents.all (fun e => (e.keys.map (·.parent)).Nodup') &&
    (M.acts.all fun a =>
      a.other.isNone &&
        (a.guard.all fun r => r.place == .param && r.quants.isEmpty) &&
        a.writes.all fun w => w.choices.all fun c =>
          (c.copy.all Src.isOwn) && (c.guard.all fun g => g.all fun r => r.place == .param && r.quants.isEmpty)) &&
    M.pathFree

/-- The owner var of child built entity `c` on its key to built entity `p`. -/
def ownerVar (T : TS) (c p : Nat) : Option Nat := T.vars.findIdx? (·.kind == .owner c p)

/-- The guard of D9 for a child built entity and its owner var, as the build writes it. -/
def isD9 : Pred → Option (Nat × Nat)
  | .all c (.not (.cmp (.slot ov (.bound 0)) .eq (.index (.param 0)))) => some (c, ov)
  | _ => none

/-- An assignment of an owner on the step's row: from a parent param, or `0` (unlinked under
`.optional()`). -/
def isOwnerAssign (T : TS) : Eff → Bool
  | .assign v 0 (.param _) | .assign v 0 (.lit 0) =>
    (T.var? v).any fun x => match x.kind with | .owner _ _ => true | _ => false
  | _ => false

def isParamAssign : Eff → Bool
  | .assign _ _ (.param _) => true
  | _ => false

/-- The action with its key parts left out: its first param, its guards but D9's, its effects
but the assignments of owners. -/
def strip (T : TS) (b : Action) : Action :=
  { b with params := b.params.take 1, guards := b.guards.filter fun g => (isD9 g).isNone,
           effects := b.effects.filter fun x => !isOwnerAssign T x }

/-- The key parts of built action `b` of model action `a` on entity `e` (built `bi`): a create
binds one parent param per mandatory key and assigns the key's owner from it; no other action
assigns an owner or has a param past its row's; a delete of a parent has exactly the D9 guards
of the keys that restrict it. -/
def keyOk (M : Model) (T : TS) (a : Act) (e : Ent) (bi : Nat) (b : Action) : Bool :=
  let mand := e.keys.filter (!·.optional)
  let parentQs := b.params.zipIdx.drop 1
  let assigns := b.effects.filter (isOwnerAssign T)
  let optVars := (e.keys.filter (·.optional)).filterMap fun k =>
    (bent M T k.parent).bind (ownerVar T bi)
  -- An unlinking assignment names the owner of an `.optional()` key, at most once each.
  let unlinks := assigns.filter (!isParamAssign ·)
  let unlinksOk := unlinks.all (fun
      | .assign v _ _ => optVars.contains v && unlinks.count (.assign v 0 (.lit 0)) == 1
      | _ => false)
  let creates :=
    if a.kind = .create then
      parentQs.length == mand.length && unlinksOk &&
        -- Param `j + 1` binds the parent of the `j`-th mandatory key, in key order, and the
        -- owner assignments from params are one per mandatory key, in key order.
        (mand.zipIdx.mapM (m := Option) fun ((k, j) : Key × Nat) => (bent M T k.parent).bind fun pb =>
          (ownerVar T bi pb).map fun ov => (pb, ov, j)).any (fun (l : List (Nat × Nat × Nat)) =>
            l.all (fun (pb, _, j) => b.params[j + 1]? == some ⟨pb, .parent⟩) &&
            assigns.filter isParamAssign == l.map fun (_, ov, j) => .assign ov 0 (.param (j + 1)))
    else parentQs.isEmpty && assigns.isEmpty
  let restricting := if a.kind = .delete then
      M.ents.zipIdx.flatMap fun (c, ci) =>
        (c.keys.filter fun k => k.parent == a.ent && k.restricts).map fun _ => ci
    else []
  let want := restricting.filterMap fun ci =>
    (bent M T ci).bind fun cb => (ownerVar T cb bi).map (cb, ·)
  let got := b.guards.filterMap isD9
  creates && want.length == restricting.length && got.length == want.length && sameSet got want

def actOk1 (M : Model) (T : TS) (m : Nat) (a : Act) (b : Action) : Bool :=
  match M.ents[a.ent]?, bent M T a.ent with
  | some e, some bi => keyOk M T a e bi b && actOk M T m a (strip T b)
  | _, _ => false

/-- Every built var is an existence, a column or an owner of the model. -/
def varsOk1 (M : Model) (T : TS) : Bool :=
  let ment (e : Nat) := (T.ent? e).bind fun en => M.ents.find? (·.name == en.name)
  T.vars.all fun v => match v.kind with
    | .exists e => (ment e).isSome
    | .column e n _ => ((ment e).map fun en => en.cols.any (·.name == n)).getD false
    | .owner c p => match ment c, T.ent? p with
      | some ce, some pe => ce.keys.any fun k => (M.ents[k.parent]?.map (·.name)) == some pe.name
      | _, _ => false
    | _ => false

def entsOk1 (T : TS) : Bool :=
  entsOk T && T.ents.zipIdx.all fun (en, i) =>
    en.owners.all fun v => (T.var? v).any fun x =>
      match x.kind with
      | .owner c _ => c == i
      | _ => false

/-- The owner var of key `k` of child `e` (model `i`, built `bi`) starts as D4 says. -/
def ownerStartOk (M : Model) (T : TS) (i bi : Nat) (k : Key) : Bool :=
  match bent M T k.parent with
  | none => false
  | some pb => match ownerVar T bi pb with
    | none => false
    | some ov => match T.var? ov with
      | none => false
      | some x =>
        x.dom == .inst pb k.optional &&
          if M.created i || (k.optional && M.created k.parent) then x.start == .base && x.base == 0
          else if k.unique || k.minOne then x.start == .identity
          else x.start == .any

/-- The start of the var of column `c` of entity `i` (D4, clause 2): a variation column of a
pre-existing entity starts at any value of its variation, which the var's domain encodes in
order; every other column at base. -/
def varStartOk (M : Model) (T : TS) (i : Nat) (c : Col) (x : Var) : Bool :=
  match c.variationValues with
  | some vs =>
    if M.created i then x.start == .base
    else x.start == .any && vs.map (encVal x.dom) == (List.range (T.domSize x.dom)).map some
  | none => x.start == .base

def initOk1 (M : Model) (T : TS) (β : Bounds) : Bool :=
  M.ents.length == T.ents.length &&
    T.vars.all (fun x => match x.kind with
      | .owner _ _ => true
      | .column _ _ true => true
      | _ => x.start == .base) &&
    M.ents.zipIdx.all fun (e, i) =>
      match (bent M T i).bind fun bi => (T.ent? bi).map (bi, ·) with
      | none => false
      | some (bi, en) =>
        en.slots == β.slots i && en.pre == !M.created i &&
          en.owners.length == e.keys.length &&
          e.keys.all (ownerStartOk M T i bi) &&
          (rowVals T β.intMax bi e).contains e.baseVals &&
          e.cols.all fun c =>
            match colVar T bi c.name with
            | none => c.variationValues.isNone || M.created i
            | some v => match T.var? v with
              | some x => encVal x.dom c.base == some x.base && varStartOk M T i c x
              | none => false

def namesOk1 (T : TS) : Bool :=
  namesOk T && (T.vars.filterMap fun v => match v.kind with
    | .owner c p => some (c, p)
    | _ => none).Nodup'

/-- The local check of `Core₁`. -/
def check1 (M : Model) (T : TS) (β : Bounds) : Bool :=
  M.core1 && !T.clock && namesOk1 T && (M.ents.map (·.name)).Nodup' && entsOk1 T &&
    initOk1 M T β && varsOk1 M T &&
    M.acts.length == T.acts.length &&
    T.acts.all (fun b => M.acts.any (·.name == b.name)) &&
    M.ents.all (fun e => (e.cols.map (·.name)).Nodup') &&
    M.acts.all fun a =>
      match T.acts.find? (·.name == a.name) with
      | some b => actOk1 M T β.intMax a b
      | none => false

def check1Why (M : Model) (T : TS) (β : Bounds) : String :=
  if !M.core1 then "outside Core₁" else if T.clock then "a clock"
  else if !namesOk1 T then "names the map reads twice"
  else if !(M.ents.map (·.name)).Nodup' then "two model entities of one name"
  else if !entsOk1 T then "the entities' vars"
  else if !initOk1 M T β then "the initial values" else if !varsOk1 M T then "the vars"
  else if M.acts.length != T.acts.length then s!"{M.acts.length} actions, {T.acts.length} built"
  else if !T.acts.all (fun b => M.acts.any (·.name == b.name)) then
    "a built action no action of the model names"
  else if !M.ents.all (fun e => (e.cols.map (·.name)).Nodup') then
    "two columns of one name in a model entity"
  else match M.acts.find? fun a => match T.acts.find? (·.name == a.name) with
      | some b => !actOk1 M T β.intMax a b
      | none => true with
    | some a =>
      match T.acts.find? (·.name == a.name), M.ents[a.ent]?, bent M T a.ent with
      | some b, some e, some bi =>
        if !keyOk M T a e bi b then s!"{a.name}: the key parts"
        else s!"{a.name}: the row part (the check of Core₀ on the action without its key parts)"
      | _, _, _ => s!"no built action {a.name}"
    | none => "passes"

end RdraIsh.Deep
