import RdraIsh.Deep.Local1
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The local check of `Core₂ₐ`: guards on the parent

docs/design/lean-deep-compile.md, "Core₂". `Core₁`, and an update's or a delete's guard may read
the parent its row names on a key (`At.parent`, no quantifier). The build writes such a read as
a guard `any pb (and (owner (param 0) == index (bound 0) :: rest))` over the present parent
slots (`isParentRead`). The check compares `rest` with the read's body on every value of one
parent row (`parentOk`), and checks the rest of the action as `Core₁` does, with the parent
reads left out on both sides (`paramAct`, `strip2`).
-/

namespace RdraIsh.Deep

/-- `Core₂ₐ`: `Core₁`, but an update's or a delete's guard may read the parent its row names. -/
def Model.core2a (M : Model) : Bool :=
  M.splits.isEmpty &&
    M.ents.all (·.cols.all fun c => c.variationValues.isNone) &&
    M.ents.zipIdx.all (fun (e, i) => e.keys.all fun k => k.parent != i && k.parent < M.ents.length) &&
    M.ents.all (fun e => (e.keys.map (·.parent)).Nodup') &&
    M.acts.all fun a =>
      a.other.isNone &&
        (a.guard.all fun r => r.quants.isEmpty &&
          (r.place == .param || (a.kind != .create &&
            match r.place with | .parent _ => true | _ => false))) &&
        a.writes.all fun w => w.choices.all fun c =>
          c.copy.isNone && (c.guard.all fun g => g.all fun r => r.place == .param && r.quants.isEmpty)

/-- A built guard that reads the parent through owner var `ov`: its body but the owner test. -/
def isParentRead : Pred → Option (Nat × Nat × List Pred)
  | .any pb (.and (.cmp (.slot ov (.param 0)) .eq (.index (.bound 0)) :: rest)) => some (pb, ov, rest)
  | _ => none

/-- A term that reads only vars of built entity `e` at the first binder. -/
def Built.Term.boundLocal (T : TS) (e : Nat) : Built.Term → Bool
  | .slot v (.bound 0) =>
    match T.var? v with
    | some x => match x.kind with
      | .exists e' => e' == e
      | .column e' _ _ => e' == e
      | _ => false
    | none => false
  | .lit _ => true
  | .int _ => true
  | _ => false

def Built.Pred.boundLocal (T : TS) (e : Nat) : Built.Pred → Bool
  | .tt => true
  | .ff => true
  | .cmp l _ r => Built.Term.boundLocal T e l && Built.Term.boundLocal T e r
  | .inn t ts => Built.Term.boundLocal T e t && ts.all (Built.Term.boundLocal T e)
  | .not p => Built.Pred.boundLocal T e p
  | .and ps => ps.attach.all fun ⟨p, _⟩ => Built.Pred.boundLocal T e p
  | .or ps => ps.attach.all fun ⟨p, _⟩ => Built.Pred.boundLocal T e p
  | _ => false

/-- The model action with its guard's parent reads left out. -/
def paramAct (a : Act) : Act := { a with guard := a.guard.filter (·.place == .param) }

/-- `strip`, and the parent-read guards left out. -/
def strip2 (T : TS) (b : Action) : Action :=
  let b' := strip T b
  { b' with guards := b'.guards.filter fun g => (isParentRead g).isNone }

/-- Does built parent read `(pb', ov', rest)` read model read `rd` of an action on entity `e`
(built `bi`)? `rest` reads the parent row alone and agrees with the read's body on every value
of a present parent row. -/
def readsParentAs (M : Model) (T : TS) (m : Nat) (e : Ent) (bi : Nat) (rd : Read)
    (g : Nat × Nat × List Pred) : Bool :=
  match rd.place with
  | .parent k => match e.keys[k]? with
    | none => false
    | some key => match M.ents[key.parent]?, bent M T key.parent with
      | some pe, some pb => match T.ent? pb, ownerVar T bi pb with
        | some pen, some ov =>
          g.1 == pb && g.2.1 == ov && !key.optional &&
            g.2.2.all (Built.Pred.boundLocal T pb) &&
            (rowVals T m pb pe).all fun vals =>
              let x : Row := { ex := .present, vals }
              match encRow T pb pe x with
              | none => false
              | some (ex, xs) =>
                let S := oneRow T pb pen ex xs
                (g.2.2.all fun p => T.eval S S [] [0] p) == rd.body.eval x
        | _, _ => false
      | _, _ => false
  | _ => false

/-- The parent reads of model action `a` are, one for one, the built action's parent-read
guards. -/
def parentOk (M : Model) (T : TS) (m : Nat) (a : Act) (e : Ent) (bi : Nat) (b : Action) : Bool :=
  let reads := a.guard.filter (·.place != .param)
  let got := b.guards.filterMap isParentRead
  got.length == reads.length &&
    reads.all (fun rd => got.any (readsParentAs M T m e bi rd)) &&
    got.all (fun g => reads.any fun rd => readsParentAs M T m e bi rd g)

def actOk2 (M : Model) (T : TS) (m : Nat) (a : Act) (b : Action) : Bool :=
  match M.ents[a.ent]?, bent M T a.ent with
  | some e, some bi =>
    keyOk M T a e bi b && parentOk M T m a e bi b && actOk M T m (paramAct a) (strip2 T b)
  | _, _ => false

/-- The local check of `Core₂ₐ`. -/
def check2 (M : Model) (T : TS) (β : Bounds) : Bool :=
  M.core2a && !T.clock && namesOk1 T && (M.ents.map (·.name)).Nodup' && entsOk1 T &&
    initOk1 M T β && varsOk1 M T &&
    M.acts.length == T.acts.length &&
    T.acts.all (fun b => M.acts.any (·.name == b.name)) &&
    M.ents.all (fun e => (e.cols.map (·.name)).Nodup') &&
    M.acts.all fun a =>
      match T.acts.find? (·.name == a.name) with
      | some b => actOk2 M T β.intMax a b
      | none => false

def check2Why (M : Model) (T : TS) (β : Bounds) : String :=
  if !M.core2a then "outside Core₂ₐ"
  else match M.acts.find? fun a => match T.acts.find? (·.name == a.name) with
      | some b => !actOk2 M T β.intMax a b
      | none => true with
    | some a =>
      match T.acts.find? (·.name == a.name), M.ents[a.ent]?, bent M T a.ent with
      | some b, some e, some bi =>
        if !keyOk M T a e bi b then s!"{a.name}: the key parts"
        else if !parentOk M T β.intMax a e bi b then s!"{a.name}: the parent reads"
        else s!"{a.name}: the row part"
      | _, _, _ => s!"no built action {a.name}"
    | none => if check2 M T β then "passes" else "the entities, vars or initial values"

end RdraIsh.Deep
