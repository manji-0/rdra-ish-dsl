import RdraIsh.Deep.Refines

/-!
# Checks `verify` leaves to a refinement (#683)

`verify` on a model `L` with a `refines(...)` block does not explore a check of `L` that is, as
written, a check of `H` with each name of `H` replaced by the name of `L` the projection reads
it from (`crates/rdra-ish-core/src/lifecycle/refined.rs::Pair::same_checks`), when the
refinement holds at its bounds and `H`'s own search finds the check holding there. This file
proves that the syntactic equivalence is the semantic one the transfer theorems of
`Deep/Refines.lean` need, and composes the two into "skipping is sound".

* `Proj.col`, `Proj.renExpr`, `Proj.renBody`, `Proj.renPExpr`, `Proj.renProp`: a check of `H`
  with its entities, columns and keys renamed to `L`'s by the projection; `none` when it reads a
  column the projection does not read from `L` (one that keeps its base value), an entity or a
  binder out of range, or has a form that is not compared (a rule the keys add, a quantifier, a
  `can_reach`).
* `Agree`: a row of `L` and a row of `H` with the same existence, every column of `H` the
  projection reads equal to the column of `L` it reads, and every key likewise. The row of
  `π(s)` at a slot agrees with the row of `s` it is read from (`row_agree`), and an expression
  renamed reads the same on two rows that agree (`renExpr_eval`).
* `ruleHolds_ren`: if `L`'s rule body is `H`'s renamed, `L.ruleHolds s rL ↔ H.ruleHolds (π s) rH`;
  `Property` lemmas likewise for a renamed property (`pres_ren`, `linked_ren`, `trig_ren`,
  `ev_ren`, `goal_ren`, `liveTrig_ren`, `liveGoal_ren`, `stepOk_ren`, `both_ren`).
* `skip_rule`, `skip_prop`: with a passing check of the refinement (`Refines.check`), a rule of
  `H` that holds on a closed list of its states, or a property of `H` decided on a graph of it
  (with the side conditions for a liveness property), and `L`'s check the renamed one, `L`'s
  check holds of `L`: what `verify` would decide of it.
-/

namespace RdraIsh.Deep.Refines

open RdraIsh.Refinement

/-! ## Renaming -/

/-- The column of `L` that column `j` of entity `hi` of `H` is read from; `none` for a column
past `H`'s or one the projection does not read (it keeps its base value in `H`). -/
def Proj.col (p : Proj) (H : Model) (hi j : Nat) : Option Nat :=
  if j < ((H.ents[hi]?.map (·.cols)).getD []).length then (p.cols.getD hi []).getD j none
  else none

/-- The key of `L` that key `k` of entity `hi` of `H` is read from. -/
def Proj.key (p : Proj) (hi k : Nat) : Option Nat := (p.keys.getD hi [])[k]?

def Proj.renRhs (p : Proj) (H : Model) (hi : Nat) : Rhs → Option Rhs
  | .lit v => some (.lit v)
  | .set b vs => some (.set b vs)
  | .col j => (p.col H hi j).map .col

/-- An expression on a row of entity `hi` of `H`, its columns renamed to `L`'s. -/
def Proj.renExpr (p : Proj) (H : Model) (hi : Nat) : Expr → Option Expr
  | .atom a => do
    let c ← p.col H hi a.col
    let r ← p.renRhs H hi a.rhs
    pure (.atom { col := c, op := a.op, rhs := r })
  | .not e => (p.renExpr H hi e).map .not
  | .and a b => do pure (.and (← p.renExpr H hi a) (← p.renExpr H hi b))
  | .or a b => do pure (.or (← p.renExpr H hi a) (← p.renExpr H hi b))
  | .tt => some .tt

/-- A rule body of `H` renamed: a rule on the present rows of one entity. The others are not
compared. -/
def Proj.renBody (p : Proj) (H : Model) : Body → Option Body
  | .row hi φ =>
    if hi < H.ents.length then (p.renExpr H hi φ).map (.row (p.ents.getD hi 0)) else none
  | _ => none

/-! ## Rows that agree -/

/-- Row `x` of `L` and row `y` of entity `hi` of `H` agree: the same existence, each column of
`H` the projection reads equal to its column of `L`, each key likewise. -/
structure Agree (p : Proj) (H : Model) (hi : Nat) (x y : Row) : Prop where
  ex : y.ex = x.ex
  get : ∀ j lj, p.col H hi j = some lj → y.get j = x.get lj
  owner : ∀ k lk, p.key hi k = some lk → y.owners.getD k none = x.owners.getD lk none

theorem Proj.row_get (p : Proj) (H : Model) (hi : Nat) (r : Row) {j lj : Nat}
    (h : p.col H hi j = some lj) : (p.row H hi r).get j = r.get lj := by
  unfold Proj.col at h
  split at h
  · rename_i hj
    simp only [Proj.row, Row.get]
    rw [List.getD_eq_getElem?_getD, List.getElem?_map, List.getElem?_zipIdx,
      List.getElem?_eq_getElem hj]
    simp only [Option.map_some, Option.getD_some, Nat.zero_add]
    rw [h]
  · cases h

theorem Proj.row_owner (p : Proj) (H : Model) (hi : Nat) (r : Row) {k lk : Nat}
    (h : p.key hi k = some lk) : (p.row H hi r).owners.getD k none = r.owners.getD lk none := by
  unfold Proj.key at h
  simp only [Proj.row]
  rw [List.getD_eq_getElem?_getD, List.getElem?_map, h]
  rfl

/-- A row of `L` agrees with its projection. -/
theorem Proj.agree_row (p : Proj) (H : Model) (hi : Nat) (r : Row) :
    Agree p H hi r (p.row H hi r) :=
  ⟨rfl, fun _ _ h => p.row_get H hi r h, fun _ _ h => p.row_owner H hi r h⟩

/-- The rows of entity `hi` of `π(s)`: the rows of the entity of `L` it is read from, each
projected. -/
theorem Proj.state_rows (p : Proj) (H : Model) (s : State) {hi : Nat}
    (h : hi < H.ents.length) :
    (p.state H s).rows hi = (s.rows (p.ents.getD hi 0)).map (p.row H hi) := by
  simp [Proj.state, State.rows, List.getD_eq_getElem?_getD, h]

/-- The row of slot `i` of entity `hi` of `π(s)` agrees with the row of slot `i` of the entity
of `L` it is read from, a slot past the rows included (both absent, with no values). -/
theorem Proj.row_agree (p : Proj) (H : Model) (s : State) {hi : Nat} (h : hi < H.ents.length)
    (i : Nat) : Agree p H hi (s.row (p.ents.getD hi 0) i) ((p.state H s).row hi i) := by
  unfold State.row
  rw [p.state_rows H s h]
  generalize s.rows (p.ents.getD hi 0) = rs
  simp only [List.getD_eq_getElem?_getD, List.getElem?_map]
  by_cases hi' : i < rs.length
  · rw [List.getElem?_eq_getElem hi']
    exact p.agree_row H hi _
  · have hle : rs.length ≤ i := Nat.le_of_not_lt hi'
    rw [List.getElem?_eq_none hle]
    refine ⟨rfl, fun _ _ _ => ?_, fun _ _ _ => ?_⟩ <;> simp [Row.get]

/-- A renamed expression reads on a row of `L` what the expression reads on a row of `H` that
agrees with it. -/
theorem Proj.renExpr_eval (p : Proj) (H : Model) (hi : Nat) {x y : Row}
    (hxy : Agree p H hi x y) : ∀ {φ ψ : Expr}, p.renExpr H hi φ = some ψ → ψ.eval x = φ.eval y
  | .atom a, ψ, h => by
    simp only [Proj.renExpr, Option.bind_eq_bind] at h
    cases hc : p.col H hi a.col with
    | none => simp [hc] at h
    | some c =>
      cases hr : p.renRhs H hi a.rhs with
      | none => simp [hc, hr] at h
      | some r =>
        simp only [hc, hr, Option.bind_some, Option.pure_def, Option.some.injEq] at h
        subst h
        simp only [Expr.eval, Atom.eval]
        rw [hxy.get _ _ hc]
        cases ha : a.rhs with
        | lit v => simp [ha, Proj.renRhs] at hr; subst hr; rfl
        | set b vs => simp [ha, Proj.renRhs] at hr; subst hr; rfl
        | col j =>
          simp only [ha, Proj.renRhs] at hr
          cases hj : p.col H hi j with
          | none => simp [hj] at hr
          | some lj =>
            simp only [hj, Option.map_some, Option.some.injEq] at hr
            subst hr
            simp only
            rw [hxy.get _ _ hj]
  | .not e, ψ, h => by
    simp only [Proj.renExpr] at h
    cases he : p.renExpr H hi e with
    | none => simp [he] at h
    | some e' =>
      simp only [he, Option.map_some, Option.some.injEq] at h
      subst h
      simp only [Expr.eval, p.renExpr_eval H hi hxy he]
  | .and a b, ψ, h => by
    simp only [Proj.renExpr, Option.bind_eq_bind] at h
    cases ha : p.renExpr H hi a with
    | none => simp [ha] at h
    | some a' =>
      cases hb : p.renExpr H hi b with
      | none => simp [ha, hb] at h
      | some b' =>
        simp only [ha, hb, Option.bind_some, Option.pure_def, Option.some.injEq] at h
        subst h
        simp only [Expr.eval, p.renExpr_eval H hi hxy ha, p.renExpr_eval H hi hxy hb]
  | .or a b, ψ, h => by
    simp only [Proj.renExpr, Option.bind_eq_bind] at h
    cases ha : p.renExpr H hi a with
    | none => simp [ha] at h
    | some a' =>
      cases hb : p.renExpr H hi b with
      | none => simp [ha, hb] at h
      | some b' =>
        simp only [ha, hb, Option.bind_some, Option.pure_def, Option.some.injEq] at h
        subst h
        simp only [Expr.eval, p.renExpr_eval H hi hxy ha, p.renExpr_eval H hi hxy hb]
  | .tt, ψ, h => by
    simp only [Proj.renExpr, Option.some.injEq] at h
    subst h
    rfl

/-! ## Rules -/

/-- **A renamed rule is the rule read through `π`.** If `L`'s rule body is `H`'s renamed, it
holds of a state of `L` exactly when `H`'s holds of the state's image. -/
theorem ruleHolds_ren (L H : Model) (p : Proj) {b b' : Body} (h : p.renBody H b = some b')
    (s : State) : L.ruleHolds s b' = H.ruleHolds (p.state H s) b := by
  cases b with
  | row hi φ =>
    simp only [Proj.renBody] at h
    split at h
    · rename_i hlt
      cases hψ : p.renExpr H hi φ with
      | none => simp [hψ] at h
      | some ψ =>
        simp only [hψ, Option.map_some, Option.some.injEq] at h
        subst h
        simp only [Model.ruleHolds, p.state_rows H s hlt, List.all_map]
        apply List.all_congr rfl
        intro r
        simp only [Function.comp_apply, p.renExpr_eval H hi (p.agree_row H hi r) hψ]
        rfl
    · cases h
  | unique => cases h
  | minCard => cases h
  | maxCard => cases h
  | dangling => cases h
  | quant => cases h

/-- **Skipping a rule is sound (R2).** With a passing check of the refinement, a rule of `H`
that holds on a closed list of its states, and a rule of `L` whose body is `H`'s renamed, `L`'s
rule holds on every reachable state of `L`: what `verify` would find exploring it. -/
theorem skip_rule {L H : Model} {βL βH : Bounds} {p : Proj} {g : String → Option String}
    {I J : List State} {rL rH : Rule}
    (h : check L H βL βH (p.state H) g I = true) (hc : closed H βH J = true)
    (hr : ruleOn H J rH = true) (hs : p.renBody H rH.body = some rL.body) :
    (namedLts L βL).Holds (fun s => L.ruleHolds s rL.body = true) := by
  intro s hs'
  rw [ruleHolds_ren L H p hs s]
  exact check_rule h hc hr s hs'

/-! ## Properties -/

/-- An operand of a property of `H` whose binders are of the entities `bs`, its columns
renamed; a binder past them is not compared. -/
def Proj.renPExpr (p : Proj) (H : Model) (bs : List Nat) : PExpr → Option PExpr
  | .atom k x => if k < bs.length then (p.renExpr H (bs.getD k 0) x).map (.atom k) else none
  | .not e => (p.renPExpr H bs e).map .not
  | .and a b => do pure (.and (← p.renPExpr H bs a) (← p.renPExpr H bs b))
  | .or a b => do pure (.or (← p.renPExpr H bs a) (← p.renPExpr H bs b))
  | .tt => some .tt

/-- An owner equality of a link, its key renamed. -/
def Proj.renLink (p : Proj) (bs : List Nat) (l : PLink) : Option PLink :=
  if l.child < bs.length then
    (p.key (bs.getD l.child 0) l.key).map fun lk => { l with key := lk }
  else none

/-- A column of `unchanged`, (binder, column), its column renamed. -/
def Proj.renCol (p : Proj) (H : Model) (bs : List Nat) (kc : Nat × Nat) : Option (Nat × Nat) :=
  if kc.1 < bs.length then (p.col H (bs.getD kc.1 0) kc.2).map fun c => (kc.1, c) else none

/-- A property's form, its operands renamed; `can_reach` is not compared (it does not transfer). -/
def Proj.renKind (p : Proj) (H : Model) (bs : List Nat) : PKind → Option PKind
  | .always x => (p.renPExpr H bs x).map .always
  | .eventually x => (p.renPExpr H bs x).map .eventually
  | .leadsTo x y => do pure (.leadsTo (← p.renPExpr H bs x) (← p.renPExpr H bs y))
  | .stable q => (p.renPExpr H bs q).map .stable
  | .unchanged cs w => do
    pure (.unchanged (← cs.mapM (p.renCol H bs)) (← p.renPExpr H bs w))
  | .precedes x y => do pure (.precedes (← p.renPExpr H bs x) (← p.renPExpr H bs y))
  | .canReach _ => none

/-- A property of `H` renamed, under the name `name`: each binder's entity the one of `L` its
rows are read from, its link's keys, its operands and its columns `L`'s. -/
def Proj.renProp (p : Proj) (H : Model) (name : String) (P : Property) : Option Property :=
  if P.binders.all (· < H.ents.length) then do
    let links ← P.links.mapM (p.renLink P.binders)
    let kind ← p.renKind H P.binders P.kind
    pure { name, binders := P.binders.map (p.ents.getD · 0), links, kind, present := P.present }
  else none

/-- `all` over a list mapped by `f` in `Option`, read through `f`. -/
theorem all_mapM {α β : Type} {f : α → Option β} {pa : α → Bool} {qb : β → Bool}
    (hpq : ∀ a b, f a = some b → qb b = pa a) :
    ∀ {l : List α} {l' : List β}, l.mapM f = some l' → l'.all qb = l.all pa
  | [], l', h => by
    simp only [List.mapM_nil, Option.pure_def, Option.some.injEq] at h
    subst h
    rfl
  | a :: l, l', h => by
    simp only [List.mapM_cons, Option.bind_eq_bind, Option.pure_def] at h
    cases ha : f a with
    | none => simp [ha] at h
    | some b =>
      cases hl : l.mapM f with
      | none => simp [ha, hl] at h
      | some m =>
        simp only [ha, hl, Option.bind_some, Option.some.injEq] at h
        subst h
        simp only [List.all_cons, hpq a b ha, all_mapM hpq hl]

section Renamed

variable {p : Proj} {H : Model} {n : String} {P P' : Property}

theorem renProp_parts (h : p.renProp H n P = some P') :
    (∀ k, k < P.binders.length → P.binders.getD k 0 < H.ents.length) ∧
      P'.binders = P.binders.map (p.ents.getD · 0) ∧
      P.links.mapM (p.renLink P.binders) = some P'.links ∧
      p.renKind H P.binders P.kind = some P'.kind ∧ P'.present = P.present := by
  unfold Proj.renProp at h
  split at h
  · rename_i hb
    cases hl : P.links.mapM (p.renLink P.binders) with
    | none => simp [hl] at h
    | some ls =>
      cases hk : p.renKind H P.binders P.kind with
      | none => simp [hl, hk] at h
      | some k =>
        simp only [hl, hk, Option.bind_eq_bind, Option.bind_some, Option.pure_def,
          Option.some.injEq] at h
        subst h
        refine ⟨fun k hk' => ?_, rfl, rfl, rfl, rfl⟩
        have := List.all_eq_true.mp hb (P.binders[k]'hk') (List.getElem_mem hk')
        simpa [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hk'] using this
  · cases h

/-- The row a renamed property binds at binder `k` agrees with the row `H`'s binds in the
image. -/
theorem rows_agree (h : p.renProp H n P = some P') (s : State) (b : List Nat) {k : Nat}
    (hk : k < P.binders.length) :
    Agree p H (P.binders.getD k 0) (P'.rows s b k) (P.rows (p.state H s) b k) := by
  obtain ⟨hlt, hbs, -⟩ := renProp_parts h
  have hent : P'.binders.getD k 0 = p.ents.getD (P.binders.getD k 0) 0 := by
    rw [hbs]
    simp [List.getD_eq_getElem?_getD, List.getElem?_map, List.getElem?_eq_getElem hk]
  unfold Property.rows
  rw [hent]
  exact p.row_agree H s (hlt k hk) _

theorem binders_length (h : p.renProp H n P = some P') :
    P'.binders.length = P.binders.length := by
  obtain ⟨-, hbs, -⟩ := renProp_parts h
  simp [hbs]

/-- A renamed operand reads on a state of `L` what the operand reads on its image. -/
theorem ev_ren (h : p.renProp H n P = some P') (s : State) (b : List Nat) :
    ∀ {x x' : PExpr}, p.renPExpr H P.binders x = some x' →
      P'.ev s b x' = P.ev (p.state H s) b x
  | .atom k e, x', hx => by
    simp only [Proj.renPExpr] at hx
    split at hx
    · rename_i hk
      cases he : p.renExpr H (P.binders.getD k 0) e with
      | none => rw [he] at hx; cases hx
      | some e' =>
        simp only [he, Option.map_some, Option.some.injEq] at hx
        subst hx
        simp only [Property.ev, PExpr.eval]
        exact p.renExpr_eval H _ (rows_agree h s b hk) he
    · cases hx
  | .not e, x', hx => by
    simp only [Proj.renPExpr] at hx
    cases he : p.renPExpr H P.binders e with
    | none => simp [he] at hx
    | some e' =>
      simp only [he, Option.map_some, Option.some.injEq] at hx
      subst hx
      have := ev_ren h s b he
      simp only [Property.ev, PExpr.eval] at this ⊢
      rw [this]
  | .and a c, x', hx => by
    simp only [Proj.renPExpr, Option.bind_eq_bind] at hx
    cases ha : p.renPExpr H P.binders a with
    | none => simp [ha] at hx
    | some a' =>
      cases hc : p.renPExpr H P.binders c with
      | none => simp [ha, hc] at hx
      | some c' =>
        simp only [ha, hc, Option.bind_some, Option.pure_def, Option.some.injEq] at hx
        subst hx
        have h1 := ev_ren h s b ha
        have h2 := ev_ren h s b hc
        simp only [Property.ev, PExpr.eval] at h1 h2 ⊢
        rw [h1, h2]
  | .or a c, x', hx => by
    simp only [Proj.renPExpr, Option.bind_eq_bind] at hx
    cases ha : p.renPExpr H P.binders a with
    | none => simp [ha] at hx
    | some a' =>
      cases hc : p.renPExpr H P.binders c with
      | none => simp [ha, hc] at hx
      | some c' =>
        simp only [ha, hc, Option.bind_some, Option.pure_def, Option.some.injEq] at hx
        subst hx
        have h1 := ev_ren h s b ha
        have h2 := ev_ren h s b hc
        simp only [Property.ev, PExpr.eval] at h1 h2 ⊢
        rw [h1, h2]
  | .tt, x', hx => by
    simp only [Proj.renPExpr, Option.some.injEq] at hx
    subst hx
    rfl

theorem pres_ren (h : p.renProp H n P = some P') (s : State) (b : List Nat) :
    P'.pres s b = P.pres (p.state H s) b := by
  unfold Property.pres
  rw [binders_length h]
  apply Bool.eq_iff_iff.mpr
  simp only [List.all_eq_true, List.mem_range]
  constructor
  · intro hall k hk
    rw [(rows_agree h s b hk).ex]
    exact hall k hk
  · intro hall k hk
    have := hall k hk
    rwa [(rows_agree h s b hk).ex] at this

end Renamed

/-- How a form and its renaming correspond. -/
inductive KindRen (p : Proj) (H : Model) (bs : List Nat) : PKind → PKind → Prop
  | always {x x'} : p.renPExpr H bs x = some x' → KindRen p H bs (.always x) (.always x')
  | eventually {x x'} : p.renPExpr H bs x = some x' →
      KindRen p H bs (.eventually x) (.eventually x')
  | leadsTo {x x' y y'} : p.renPExpr H bs x = some x' → p.renPExpr H bs y = some y' →
      KindRen p H bs (.leadsTo x y) (.leadsTo x' y')
  | stable {x x'} : p.renPExpr H bs x = some x' → KindRen p H bs (.stable x) (.stable x')
  | unchanged {cs cs' w w'} : cs.mapM (p.renCol H bs) = some cs' →
      p.renPExpr H bs w = some w' → KindRen p H bs (.unchanged cs w) (.unchanged cs' w')
  | precedes {x x' y y'} : p.renPExpr H bs x = some x' → p.renPExpr H bs y = some y' →
      KindRen p H bs (.precedes x y) (.precedes x' y')

theorem kindRen_of {p : Proj} {H : Model} {bs : List Nat} {k k' : PKind}
    (h : p.renKind H bs k = some k') : KindRen p H bs k k' := by
  cases k with
  | always x =>
    cases hx : p.renPExpr H bs x with
    | none => simp [Proj.renKind, hx] at h
    | some x' =>
      simp only [Proj.renKind, hx, Option.map_some, Option.some.injEq] at h
      subst h; exact .always hx
  | eventually x =>
    cases hx : p.renPExpr H bs x with
    | none => simp [Proj.renKind, hx] at h
    | some x' =>
      simp only [Proj.renKind, hx, Option.map_some, Option.some.injEq] at h
      subst h; exact .eventually hx
  | stable x =>
    cases hx : p.renPExpr H bs x with
    | none => simp [Proj.renKind, hx] at h
    | some x' =>
      simp only [Proj.renKind, hx, Option.map_some, Option.some.injEq] at h
      subst h; exact .stable hx
  | leadsTo x y =>
    cases hx : p.renPExpr H bs x with
    | none => simp [Proj.renKind, hx] at h
    | some x' =>
      cases hy : p.renPExpr H bs y with
      | none => simp [Proj.renKind, hx, hy] at h
      | some y' =>
        simp only [Proj.renKind, hx, hy, Option.bind_eq_bind, Option.bind_some, Option.pure_def,
          Option.some.injEq] at h
        subst h; exact .leadsTo hx hy
  | precedes x y =>
    cases hx : p.renPExpr H bs x with
    | none => simp [Proj.renKind, hx] at h
    | some x' =>
      cases hy : p.renPExpr H bs y with
      | none => simp [Proj.renKind, hx, hy] at h
      | some y' =>
        simp only [Proj.renKind, hx, hy, Option.bind_eq_bind, Option.bind_some, Option.pure_def,
          Option.some.injEq] at h
        subst h; exact .precedes hx hy
  | unchanged cs w =>
    cases hc : cs.mapM (p.renCol H bs) with
    | none => simp [Proj.renKind, hc] at h
    | some cs' =>
      cases hw : p.renPExpr H bs w with
      | none => simp [Proj.renKind, hc, hw] at h
      | some w' =>
        simp only [Proj.renKind, hc, hw, Option.bind_eq_bind, Option.bind_some, Option.pure_def,
          Option.some.injEq] at h
        subst h; exact .unchanged hc hw
  | canReach _ => simp [Proj.renKind] at h

section Renamed

variable {p : Proj} {H : Model} {n : String} {P P' : Property}

theorem linked_ren (h : p.renProp H n P = some P') (s : State) (b : List Nat) :
    P'.linked s b = P.linked (p.state H s) b := by
  obtain ⟨-, -, hl, -⟩ := renProp_parts h
  unfold Property.linked
  refine all_mapM (fun l l' hll' => ?_) hl
  unfold Proj.renLink at hll'
  split at hll'
  · rename_i hc
    cases hkey : p.key (P.binders.getD l.child 0) l.key with
    | none => rw [hkey] at hll'; cases hll'
    | some lk =>
      rw [hkey] at hll'
      simp only [Option.map_some, Option.some.injEq] at hll'
      subst hll'
      simp only
      rw [(rows_agree h s b hc).owner _ _ hkey]
  · cases hll'

theorem trig_ren (h : p.renProp H n P = some P') (s : State) (b : List Nat) :
    P'.trig s b = P.trig (p.state H s) b := by
  simp only [Property.trig, pres_ren h, linked_ren h]

theorem goal_ren (h : p.renProp H n P = some P') (s : State) (b : List Nat) {x x' : PExpr}
    (hx : p.renPExpr H P.binders x = some x') :
    P'.goal s b x' = P.goal (p.state H s) b x := by
  obtain ⟨-, -, -, -, hpr⟩ := renProp_parts h
  simp only [Property.goal, hpr, pres_ren h, ev_ren h s b hx]

theorem both_ren (h : p.renProp H n P = some P') (s : State) (b : List Nat) {x x' : PExpr}
    (hx : p.renPExpr H P.binders x = some x') :
    P'.both b x' s = P.both b x (p.state H s) := by
  simp only [Property.both, trig_ren h, ev_ren h s b hx]

theorem liveTrig_ren (h : p.renProp H n P = some P') (s : State) (b : List Nat) :
    P'.liveTrig b s = P.liveTrig b (p.state H s) := by
  have hk := kindRen_of (renProp_parts h).2.2.2.1
  unfold Property.liveTrig
  generalize P.kind = k at *
  generalize P'.kind = k' at *
  cases hk with
  | eventually _ => exact trig_ren h s b
  | leadsTo hx _ => simp only [trig_ren h, ev_ren h s b hx]
  | _ => rfl

theorem liveGoal_ren (h : p.renProp H n P = some P') (s : State) (b : List Nat) :
    P'.liveGoal b s = P.liveGoal b (p.state H s) := by
  have hk := kindRen_of (renProp_parts h).2.2.2.1
  unfold Property.liveGoal
  generalize P.kind = k at *
  generalize P'.kind = k' at *
  cases hk with
  | eventually hx => exact goal_ren h s b hx
  | leadsTo _ hy => exact goal_ren h s b hy
  | _ => rfl

theorem stepOk_ren (h : p.renProp H n P = some P') (s t : State) (b : List Nat) :
    P'.stepOk b s t = P.stepOk b (p.state H s) (p.state H t) := by
  have hk := kindRen_of (renProp_parts h).2.2.2.1
  unfold Property.stepOk
  generalize P.kind = k at *
  generalize P'.kind = k' at *
  cases hk with
  | stable hx => simp only [trig_ren h, ev_ren h s b hx, ev_ren h t b hx, pres_ren h]
  | @unchanged cs cs' w w' hc hw =>
    simp only [trig_ren h, ev_ren h s b hw, pres_ren h]
    congr 1
    refine all_mapM (fun kc kc' hkc => ?_) hc
    unfold Proj.renCol at hkc
    split at hkc
    · rename_i hlt
      cases hcol : p.col H (P.binders.getD kc.1 0) kc.2 with
      | none => rw [hcol] at hkc; cases hkc
      | some c =>
        rw [hcol] at hkc
        simp only [Option.map_some, Option.some.injEq] at hkc
        subst hkc
        simp only
        rw [(rows_agree h t b hlt).get _ _ hcol, (rows_agree h s b hlt).get _ _ hcol]
    · cases hkc
  | _ => rfl

end Renamed

/-- **Skipping a property is sound.** With a passing check of the refinement, a property of `H`
that Lean decides holding on a graph of `H`, and a property of `L` that is `H`'s renamed, `L`'s
property holds of `L` at every binding: `always` by R2, `stable` and `unchanged` by R3,
`precedes` by R4a, and, under the variant and the side conditions, `eventually` and `leads_to`
under `L`'s `WF_vars(Next)` by R15′. That is what `verify` decides of `L`'s property, which has
no `.fair(...)` (the deep embedding has none). -/
theorem skip_prop {L H : Model} {βL βH : Bounds} {p : Proj} {g : String → Option String}
    {I : List State} {v : Measure} {G : RdraIsh.Graph State} {n : String}
    {P P' : Property}
    (h : check L H βL βH (p.state H) g I = true)
    (hG : G.ok (H.inits βH) (namedNext H βH.intMax) = true) (hP : P.decide G = true)
    (hren : p.renProp H n P = some P')
    (hlive : P.kind.isLive = true →
      variantOk L βL g v I = true ∧ imageMovesOk L βL (p.state H) g I = true ∧
        deadlockOk L H βL βH (p.state H) I = true) :
    P'.Holds (namedLts L βL) := by
  intro b hb
  have hbH : b.length = P.binders.length := by rw [hb, binders_length hren]
  have hk := kindRen_of (renProp_parts hren).2.2.2.1
  unfold Property.HoldsAt
  generalize hPk : P.kind = k at hk hlive
  generalize hPk' : P'.kind = k' at hk
  cases hk with
  | @always x x' hx =>
    have hH := check_always h hG hP hPk hbH
    intro s hs ht
    rw [trig_ren hren] at ht
    rw [ev_ren hren s b hx]
    exact hH s hs ht
  | @eventually x x' hx =>
    obtain ⟨hv, hm, hd⟩ := hlive rfl
    have hH := check_prop_leadsTo h hv hm hd hG hP (by rw [hPk]; rfl) hbH
    have e1 : (fun s => P'.liveTrig b s = true) = fun s => P.liveTrig b (p.state H s) = true := by
      funext s; rw [liveTrig_ren hren]
    have e2 : (fun s => P'.liveGoal b s = true) = fun s => P.liveGoal b (p.state H s) = true := by
      funext s; rw [liveGoal_ren hren]
    rw [e1, e2]
    exact hH
  | @leadsTo x x' y y' hx hy =>
    obtain ⟨hv, hm, hd⟩ := hlive rfl
    have hH := check_prop_leadsTo h hv hm hd hG hP (by rw [hPk]; rfl) hbH
    have e1 : (fun s => P'.liveTrig b s = true) = fun s => P.liveTrig b (p.state H s) = true := by
      funext s; rw [liveTrig_ren hren]
    have e2 : (fun s => P'.liveGoal b s = true) = fun s => P.liveGoal b (p.state H s) = true := by
      funext s; rw [liveGoal_ren hren]
    rw [e1, e2]
    exact hH
  | @stable x x' hx =>
    intro s t hs ⟨m, hst⟩
    rw [stepOk_ren hren]
    exact check_stepProp h hG hP (.inl ⟨x, hPk⟩) hbH hs hst
  | @unchanged cs cs' w w' hc hw =>
    intro s t hs ⟨m, hst⟩
    rw [stepOk_ren hren]
    exact check_stepProp h hG hP (.inr ⟨cs, w, hPk⟩) hbH hs hst
  | @precedes x x' y y' hx hy =>
    intro s₀ s h0 hp
    have e : (fun z => P'.both b x' z = false) = fun z => P.both b x (p.state H z) = false := by
      funext z; rw [both_ren hren z b hx]
    rw [e] at hp
    rw [both_ren hren s b hy]
    exact check_precedes h hG hP hPk hbH h0 hp

end RdraIsh.Deep.Refines
