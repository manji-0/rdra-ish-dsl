import RdraIsh.Deep.Local1
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The local check of `Core₂ₐ`: guards on other rows

docs/design/lean-deep-compile.md, "Core₂". `Core₁`, and a guard may read the parent its row
names on a key (`At.parent`; on a create, a mandatory key), a child naming the row
(`At.child`) or a row no key joins (`At.free`), and each read may count rows linked down to the
row it reads or every row (`quantShape`, `readsQuantAs`, `quantsPair`). The build writes a parent
read as a guard `any pb (and (owner (param 0) == index (bound 0) :: rest))` over the present
parent slots (`isParentRead`), a child read as
`any cb (and (owner (bound 0) == index (param 0) :: rest))` (`isChildRead`), a free read as
`any fb (and rest)` (`isFreeRead`), and a create's parent read as a guard on the param it binds
the parent to (`readsParam1`). The check compares each with the read's body on every value of
one row of the other entity (`parentOk`, `createParentOk`, `childReadsOk`, `freeReadsOk`), and
checks the rest of the action as `Core₁` does, with those reads left out on both sides
(`paramAct`, `strip2`).
-/

namespace RdraIsh.Deep

/-- `Core₂ₐ`: `Core₁`, but a guard may read the parent its row names (a create's, on a mandatory
key), a child naming the row, or a row no key joins, and a read may count rows linked down to
the row it reads or every row. -/
def Model.core2a (M : Model) : Bool :=
  M.splits.isEmpty &&
    M.ents.zipIdx.all (fun (e, i) => e.keys.all fun k => k.parent != i && k.parent < M.ents.length) &&
    M.ents.all (fun e => (e.keys.map (·.parent)).Nodup') &&
    (M.acts.all fun a =>
      a.other.isNone &&
        (a.guard.all fun r =>
          (r.quants.all fun q => match q.linked with | .up _ => false | _ => true) &&
          match r.place with
          | .param => true
          | .parent k => a.kind != .create ||
            match M.ents[a.ent]?.bind (·.keys[k]?) with
            | some key => !key.optional
            | none => false
          | .child _ _ => true
          | .free _ => true
          | .other => false
          | .along _ => false) &&
        a.writes.all fun w => w.choices.all fun c =>
          (c.copy.all Src.isOwn) && (c.guard.all fun g => g.all fun r => r.place == .param && r.quants.isEmpty)) &&
    M.pathFree

/-- A built guard that reads the parent through owner var `ov`: its body but the owner test. -/
def isParentRead : Pred → Option (Nat × Nat × List Pred)
  | .any pb (.and (.cmp (.slot ov (.param 0)) .eq (.index (.bound 0)) :: rest)) => some (pb, ov, rest)
  | _ => none

/-- A built guard that reads a child naming the step's row through the child's owner var
`ov`: its body but the owner test. A create names its row as `next 0`, the same slot. -/
def isChildRead : Pred → Option (Nat × Nat × List Pred)
  | .any cb (.and (.cmp (.slot ov (.bound 0)) .eq (.index (.param 0)) :: rest)) => some (cb, ov, rest)
  | .any cb (.and (.cmp (.slot ov (.bound 0)) .eq (.index (.next 0)) :: rest)) => some (cb, ov, rest)
  | _ => none

/-- A built guard that reads some present row of built entity `fb`, no key joining it to the
step's row: its body. -/
def isFreeRead (g : Pred) : Option (Nat × List Pred) :=
  if (isParentRead g).isSome || (isChildRead g).isSome then none else
  match g with
  | .any fb (.and rest) => some (fb, rest)
  | _ => none

/-- A term that reads a param past the step's row: on a create, a parent it binds. -/
def Built.Term.readsParam1 : Built.Term → Bool
  | .slot _ (.param (_ + 1)) => true
  | _ => false

/-- A guard with a term that reads a param past the step's row: on a create, a read of a parent
it binds. -/
def Built.Pred.readsParam1 : Built.Pred → Bool
  | .cmp l _ r => Built.Term.readsParam1 l || Built.Term.readsParam1 r
  | .inn t ts => Built.Term.readsParam1 t || ts.any Built.Term.readsParam1
  | .not p => Built.Pred.readsParam1 p
  | .and ps => ps.attach.any fun ⟨p, _⟩ => Built.Pred.readsParam1 p
  | .or ps => ps.attach.any fun ⟨p, _⟩ => Built.Pred.readsParam1 p
  | _ => false

/-- A read of another row the check pairs with a built guard: of the parent, of a child, of a
row no key joins, or of a parent a create binds. -/
def isOtherRead (g : Pred) : Bool :=
  (isParentRead g).isSome || (isChildRead g).isSome || (isFreeRead g).isSome ||
    Built.Pred.readsParam1 g

/-- A term that reads only vars of built entity `e` at binder `d`. -/
def Built.Term.boundAt (T : TS) (e d : Nat) : Built.Term → Bool
  | .slot v (.bound d') =>
    d' == d && match T.var? v with
    | some x => match x.kind with
      | .exists e' => e' == e
      | .column e' _ _ => e' == e
      | _ => false
    | none => false
  | .lit _ => true
  | .int _ => true
  | _ => false

def Built.Pred.boundAt (T : TS) (e d : Nat) : Built.Pred → Bool
  | .tt => true
  | .ff => true
  | .cmp l _ r => Built.Term.boundAt T e d l && Built.Term.boundAt T e d r
  | .inn t ts => Built.Term.boundAt T e d t && ts.all (Built.Term.boundAt T e d)
  | .not p => Built.Pred.boundAt T e d p
  | .and ps => ps.attach.all fun ⟨p, _⟩ => Built.Pred.boundAt T e d p
  | .or ps => ps.attach.all fun ⟨p, _⟩ => Built.Pred.boundAt T e d p
  | _ => false

/-- A term that reads only vars of built entity `e` at param `q`. -/
def Built.Term.paramLocal (T : TS) (e q : Nat) : Built.Term → Bool
  | .slot v (.param q') =>
    q' == q && match T.var? v with
    | some x => match x.kind with
      | .exists e' => e' == e
      | .column e' _ _ => e' == e
      | _ => false
    | none => false
  | .lit _ => true
  | .int _ => true
  | _ => false

def Built.Pred.paramLocal (T : TS) (e q : Nat) : Built.Pred → Bool
  | .tt => true
  | .ff => true
  | .cmp l _ r => Built.Term.paramLocal T e q l && Built.Term.paramLocal T e q r
  | .inn t ts => Built.Term.paramLocal T e q t && ts.all (Built.Term.paramLocal T e q)
  | .not p => Built.Pred.paramLocal T e q p
  | .and ps => ps.attach.all fun ⟨p, _⟩ => Built.Pred.paramLocal T e q p
  | .or ps => ps.attach.all fun ⟨p, _⟩ => Built.Pred.paramLocal T e q p
  | _ => false

/-- The param a create binds the parent of its key `k` to: one per mandatory key, in key order,
after the row's. -/
def parentParam (e : Ent) (k : Nat) : Nat := ((e.keys.take k).filter (!·.optional)).length + 1

/-- The model action with its guard's reads of other rows, and its quantifiers, left out. -/
def paramAct (a : Act) : Act :=
  { a with guard := (a.guard.filter (·.place == .param)).map fun rd => { rd with quants := [] } }

/-- A built quantifier: an `any`, an `all` or a `count` over the present slots of an entity. -/
def isQuantPred : Pred → Bool
  | .any _ _ | .all _ _ | .count _ _ _ _ => true
  | _ => false

/-- A guard of a param read, its quantifiers left out. -/
def Built.Pred.split1 : Pred → Pred
  | .and ps => .and (ps.filter fun p => !isQuantPred p)
  | g => g

/-- The quantifiers of a param read's guard. -/
def Built.Pred.split2 : Pred → List Pred
  | .and ps => ps.filter isQuantPred
  | _ => []

/-- `strip`, the guards that read other rows left out, and the quantifiers of the rest. -/
def strip2 (T : TS) (b : Action) : Action :=
  let b' := strip T b
  { b' with guards := (b'.guards.filter fun g => !isOtherRead g).map Built.Pred.split1 }

/-- The kind of a built quantifier. -/
inductive QKind where
  | any
  | all
  | count (op : Built.Op) (n : Nat)

/-- A built quantifier: its kind, entity, the owner var, binder and target of its link (none:
every row), and its body. -/
def quantShape : Pred → Option (QKind × Nat × Option (Nat × Nat × Built.At) × List Pred)
  | .any qb (.and [.tt, .and rest]) => some (.any, qb, none, rest)
  | .any qb (.and [.and [.cmp (.slot ov (.bound d)) .eq (.index tgt)], .and rest]) =>
    some (.any, qb, some (ov, d, tgt), rest)
  | .all qb (.not (.and rest)) => some (.all, qb, none, rest)
  | .all qb (.or [.not (.and [.cmp (.slot ov (.bound d)) .eq (.index tgt)]), .not (.and rest)]) =>
    some (.all, qb, some (ov, d, tgt), rest)
  | .count qb (.and [.tt, .and rest]) op n => some (.count op n, qb, none, rest)
  | .count qb (.and [.and [.cmp (.slot ov (.bound d)) .eq (.index tgt)], .and rest]) op n =>
    some (.count op n, qb, some (ov, d, tgt), rest)
  | _ => none

/-- A quantifier's count, as the kind of a built quantifier tests it. -/
def countAs : Count → QKind → Bool
  | .has, .any => true
  | .none, .all => true
  | .atLeast k, .count .ge n => k == n
  | .atMost k, .count .le n => k == n
  | .exactly k, .count .eq n => k == n
  | _, _ => false

/-- Does built quantifier `g`, counted at binder `d` and linked to the slot `tgt` names, count
as model quantifier `q`? Its count, its entity, its link (the owner var of `q`'s key, or none
for every row), and its body, which reads the counted row alone and agrees with `q`'s body on
every value of a present row. -/
def readsQuantAs (M : Model) (T : TS) (m d : Nat) (tgt : Built.At) (q : Quant) (g : Pred) : Bool :=
  match quantShape g with
  | none => false
  | some (kind, qb, link, rest) =>
    countAs q.count kind &&
    match M.ents[q.ent]?, bent M T q.ent with
    | some qe, some qb' => match T.ent? qb' with
      | some qen =>
        qb == qb' && rest.all (Built.Pred.boundAt T qb d) &&
          (match q.linked, link with
           | .every, none => true
           | .down kk, some (ov, d', tgt') => d' == d && tgt' == tgt && match qe.keys[kk]? with
             | some key => match bent M T key.parent with
               | some pb => ownerVar T qb pb == some ov
               | none => false
             | none => false
           | _, _ => false) &&
          (rowVals T m qb qe).all fun vals =>
            let x : Row := { ex := .present, vals }
            match encRow T qb qe x with
            | none => false
            | some (ex, xs) =>
              let S := oneRow T qb qen ex xs
              (rest.all fun p => T.eval S S [] (List.replicate (d + 1) 0) p) == q.body.eval x
      | none => false
    | _, _ => false

/-- Model quantifiers `qs` are, one for one, built quantifiers `got`, counted at binder `d` and
linked to the slot `tgt` names. -/
def quantsPair (M : Model) (T : TS) (m d : Nat) (tgt : Built.At) (qs : List Quant)
    (got : List Pred) : Bool :=
  got.length == qs.length &&
    qs.all (fun q => got.any (readsQuantAs M T m d tgt q)) &&
    got.all (fun g => qs.any fun q => readsQuantAs M T m d tgt q g)

/-- The quantifiers of the model action's param reads are, one for one, the built action's
quantifiers of its param reads, linked to the row's slot (`param 0`, or `next 0` as a create's
built guards name it). -/
def quantsOk (M : Model) (T : TS) (m : Nat) (a : Act) (b : Action) : Bool :=
  let qs := (a.guard.filter (·.place == .param)).flatMap (·.quants)
  let got := (b.guards.filter fun g => !isOtherRead g).flatMap Built.Pred.split2
  quantsPair M T m 0 (.param 0) qs got || quantsPair M T m 0 (.next 0) qs got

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
          let body := g.2.2.filter fun p => !isQuantPred p
          g.1 == pb && g.2.1 == ov && body.all (Built.Pred.boundAt T pb 0) &&
            quantsPair M T m 1 (.bound 0) rd.quants (g.2.2.filter isQuantPred) &&
            (rowVals T m pb pe).all fun vals =>
              let x : Row := { ex := .present, vals }
              match encRow T pb pe x with
              | none => false
              | some (ex, xs) =>
                let S := oneRow T pb pen ex xs
                (body.all fun p => T.eval S S [] [0] p) == rd.body.eval x
        | _, _ => false
      | _, _ => false
  | _ => false

/-- Does built child read `(cb', ov', rest)` read model read `rd`? `rest` reads the child row
alone and agrees with the read's body on every value of a present child row. -/
def readsChildAs (M : Model) (T : TS) (m : Nat) (rd : Read) (g : Nat × Nat × List Pred) : Bool :=
  match rd.place with
  | .child c k => match M.ents[c]?, bent M T c with
    | some ce, some cb => match ce.keys[k]? with
      | none => false
      | some key => match bent M T key.parent, T.ent? cb with
        | some pb, some cen => match ownerVar T cb pb with
          | some ov =>
            let body := g.2.2.filter fun p => !isQuantPred p
            g.1 == cb && g.2.1 == ov && body.all (Built.Pred.boundAt T cb 0) &&
              quantsPair M T m 1 (.bound 0) rd.quants (g.2.2.filter isQuantPred) &&
              (rowVals T m cb ce).all fun vals =>
                let x : Row := { ex := .present, vals }
                match encRow T cb ce x with
                | none => false
                | some (ex, xs) =>
                  let S := oneRow T cb cen ex xs
                  (body.all fun p => T.eval S S [] [0] p) == rd.body.eval x
          | none => false
        | _, _ => false
    | _, _ => false
  | _ => false

/-- Does built free read `(fb', rest)` read model read `rd`? `rest` reads the row alone and
agrees with the read's body on every value of a present row. -/
def readsFreeAs (M : Model) (T : TS) (m : Nat) (rd : Read) (g : Nat × List Pred) : Bool :=
  match rd.place with
  | .free c => match M.ents[c]?, bent M T c with
    | some ce, some cb => match T.ent? cb with
      | some cen =>
        let body := g.2.filter fun p => !isQuantPred p
        g.1 == cb && body.all (Built.Pred.boundAt T cb 0) &&
          quantsPair M T m 1 (.bound 0) rd.quants (g.2.filter isQuantPred) &&
          (rowVals T m cb ce).all fun vals =>
            let x : Row := { ex := .present, vals }
            match encRow T cb ce x with
            | none => false
            | some (ex, xs) =>
              let S := oneRow T cb cen ex xs
              (body.all fun p => T.eval S S [] [0] p) == rd.body.eval x
      | none => false
    | _, _ => false
  | _ => false

/-- Does built guard `g` of a create on entity `e` read model read `rd` of the parent it binds on
a mandatory key? `g` reads that parent's row alone, at its param, and agrees with the read's
body on every value of a present parent row. -/
def readsCreateParentAs (M : Model) (T : TS) (m : Nat) (e : Ent) (rd : Read) (g : Pred) : Bool :=
  match rd.place with
  | .parent k => match e.keys[k]? with
    | some key => !key.optional && match M.ents[key.parent]?, bent M T key.parent with
      | some pe, some pb => match T.ent? pb with
        | some pen =>
          Built.Pred.paramLocal T pb (parentParam e k) (Built.Pred.split1 g) &&
            quantsPair M T m 0 (.param (parentParam e k)) rd.quants (Built.Pred.split2 g) &&
            (rowVals T m pb pe).all fun vals =>
              let x : Row := { ex := .present, vals }
              match encRow T pb pe x with
              | none => false
              | some (ex, xs) =>
                let S := oneRow T pb pen ex xs
                T.eval S S (List.replicate (parentParam e k + 1) 0) [] (Built.Pred.split1 g) ==
                  rd.body.eval x
        | none => false
      | _, _ => false
    | none => false
  | _ => false

def isFreePlace : At → Bool
  | .free _ => true
  | _ => false

def isParentPlace : At → Bool
  | .parent _ => true
  | _ => false

def isChildPlace : At → Bool
  | .child _ _ => true
  | _ => false

/-- The child reads of model action `a` are, one for one, the built action's child-read
guards. -/
def childReadsOk (M : Model) (T : TS) (m : Nat) (a : Act) (b : Action) : Bool :=
  let reads := a.guard.filter (isChildPlace ·.place)
  let got := b.guards.filterMap isChildRead
  got.length == reads.length &&
    reads.all (fun rd => got.any (readsChildAs M T m rd)) &&
    got.all (fun g => reads.any fun rd => readsChildAs M T m rd g)

/-- The free reads of model action `a` are, one for one, the built action's free-read guards. -/
def freeReadsOk (M : Model) (T : TS) (m : Nat) (a : Act) (b : Action) : Bool :=
  let reads := a.guard.filter (isFreePlace ·.place)
  let got := b.guards.filterMap isFreeRead
  got.length == reads.length &&
    reads.all (fun rd => got.any (readsFreeAs M T m rd)) &&
    got.all (fun g => reads.any fun rd => readsFreeAs M T m rd g)

/-- The parent reads of a create are, one for one, the built action's guards that read a param
past the row; an update or a delete has no such guard. -/
def createParentOk (M : Model) (T : TS) (m : Nat) (a : Act) (e : Ent) (b : Action) : Bool :=
  let reads := if a.kind = .create then a.guard.filter (isParentPlace ·.place) else []
  let got := b.guards.filter Built.Pred.readsParam1
  got.length == reads.length &&
    reads.all (fun rd => got.any (readsCreateParentAs M T m e rd)) &&
    got.all (fun g => reads.any fun rd => readsCreateParentAs M T m e rd g)

/-- The parent reads of an update or a delete are, one for one, the built action's parent-read
guards. -/
def parentOk (M : Model) (T : TS) (m : Nat) (a : Act) (e : Ent) (bi : Nat) (b : Action) : Bool :=
  let reads := if a.kind = .create then [] else a.guard.filter (isParentPlace ·.place)
  let got := b.guards.filterMap isParentRead
  got.length == reads.length &&
    reads.all (fun rd => got.any (readsParentAs M T m e bi rd)) &&
    got.all (fun g => reads.any fun rd => readsParentAs M T m e bi rd g)

def actOk2 (M : Model) (T : TS) (m : Nat) (a : Act) (b : Action) : Bool :=
  match M.ents[a.ent]?, bent M T a.ent with
  | some e, some bi =>
    keyOk M T a e bi b && parentOk M T m a e bi b && childReadsOk M T m a b &&
      freeReadsOk M T m a b && createParentOk M T m a e b && quantsOk M T m a b &&
      actOk M T m (paramAct a) (strip2 T b)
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
        else if !childReadsOk M T β.intMax a b then s!"{a.name}: the child reads"
        else if !freeReadsOk M T β.intMax a b then s!"{a.name}: the free reads"
        else if !createParentOk M T β.intMax a e b then s!"{a.name}: the parents it binds"
        else if !quantsOk M T β.intMax a b then s!"{a.name}: the quantifiers"
        else s!"{a.name}: the row part"
      | _, _, _ => s!"no built action {a.name}"
    | none => if check2 M T β then "passes" else "the entities, vars or initial values"

end RdraIsh.Deep
