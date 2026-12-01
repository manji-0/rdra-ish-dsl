import RdraIsh.Deep.LocalS
import RdraIsh.Deep.Local3Del
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The built system with its run vars set apart

docs/design/lean-deep-compile.md, "Split use cases". A built state of `T` is one of `TSk T r0`
with the run vars' columns, the vars from `r0` on, appended. An effect or a guard that does not
touch the run vars reads and writes the first part as `TSk T r0` does (`effects_appK`,
`eval_appK`), and an assignment of a run var writes its column alone.
-/

namespace RdraIsh.Deep

variable {T : TS} {rv : Nat}

/-! ## Picks -/

theorem length_applyPick (S : Built.State) :
    ∀ (L : List (Nat × Nat × Nat)), (TS.applyPick S L).length = S.length := by
  intro L
  induction L generalizing S with
  | nil => rfl
  | cons e L ih => rw [applyPick_cons, ih, length_setV]

/-! ## Effect steps -/

theorem length_effStep0 {a : Action} {bd : List Nat} {S : Built.State} (acc : TS.Acc) (x : Eff) :
    (T.effStep a bd S acc x).1.length = acc.1.length := by
  obtain ⟨t, del, ch⟩ := acc
  cases x with
  | create p => simp only [TS.effStep]; split <;> simp [length_setV]
  | assign v p rhs => simp [TS.effStep, length_setV]
  | trans v p arms => simp only [TS.effStep]; split <;> simp [length_setV]
  | _ => rfl

theorem effStep_with (T : TS) (a : Action) (E : List Eff) :
    T.effStep { a with effects := E } = T.effStep a := rfl

theorem delStep_with (T : TS) (a : Action) (E : List Eff) :
    T.delStep { a with effects := E } = T.delStep a := rfl

/-! ## The vars a guard reads on the successor -/

theorem term_next_sub {x : Built.Term} {v : Nat} (h : v ∈ x.nextVars) : v ∈ x.slotVars := by
  cases x with
  | slot w a => cases a <;> simp_all [Built.Term.nextVars, Built.Term.slotVars]
  | _ => simp [Built.Term.nextVars] at h

theorem next_sub : ∀ (g : Built.Pred) {v : Nat}, v ∈ g.nextVars → v ∈ g.slotVars
  | .cmp l op r, v, h => by
    simp only [Built.Pred.nextVars, Built.Pred.slotVars, List.mem_append] at h ⊢
    exact h.imp term_next_sub term_next_sub
  | .inn x ys, v, h => by
    simp only [Built.Pred.nextVars, Built.Pred.slotVars, List.mem_append, List.mem_flatMap] at h ⊢
    rcases h with h | ⟨y, hy, h⟩
    · exact Or.inl (term_next_sub h)
    · exact Or.inr ⟨y, hy, term_next_sub h⟩
  | .not p, v, h => by
    simp only [Built.Pred.nextVars, Built.Pred.slotVars] at h ⊢
    exact next_sub p h
  | .and ps, v, h => by
    simp only [Built.Pred.nextVars, Built.Pred.slotVars, List.mem_flatMap, List.mem_attach,
      true_and, Subtype.exists] at h ⊢
    obtain ⟨p, hp, h⟩ := h
    exact ⟨p, hp, next_sub p h⟩
  | .or ps, v, h => by
    simp only [Built.Pred.nextVars, Built.Pred.slotVars, List.mem_flatMap, List.mem_attach,
      true_and, Subtype.exists] at h ⊢
    obtain ⟨p, hp, h⟩ := h
    exact ⟨p, hp, next_sub p h⟩
  | .all e p, v, h => by
    simp only [Built.Pred.nextVars, Built.Pred.slotVars] at h ⊢
    exact next_sub p h
  | .any e p, v, h => by
    simp only [Built.Pred.nextVars, Built.Pred.slotVars] at h ⊢
    exact next_sub p h
  | .count e p op n, v, h => by
    simp only [Built.Pred.nextVars, Built.Pred.slotVars] at h ⊢
    exact next_sub p h
  | .tt, v, h => by simp [Built.Pred.nextVars] at h
  | .ff, v, h => by simp [Built.Pred.nextVars] at h

/-! ## Lengths -/

theorem length_delStep (T : TS) (a : Action) (bd : List Nat) (t : Built.State) (p : Nat) :
    (T.delStep a bd t p).length = t.length := by
  unfold TS.delStep
  split
  · dsimp only
    rw [length_setV]
    have : ∀ (cols : List Nat) (t : Built.State), (cols.foldl (fun t v => setV t v (bd.getD p 0)
        ((T.var? v).map (·.base) |>.getD 0)) t).length = t.length := by
      intro cols
      induction cols with
      | nil => intro; rfl
      | cons v cols ih => intro t; simp only [List.foldl_cons]; rw [ih, length_setV]
    rw [this]
  · rfl

theorem length_dels (T : TS) (a : Action) (bd : List Nat) :
    ∀ (del : List Nat) (t : Built.State), (del.foldl (T.delStep a bd) t).length = t.length
  | [], _ => rfl
  | p :: del, t => by simp only [List.foldl_cons]; rw [length_dels T a bd del, length_delStep]

theorem length_effects {T : TS} {a : Action} {bd : List Nat} {S t : Built.State}
    (ht : t ∈ T.effects a bd S) : t.length = S.length := by
  unfold TS.effects at ht
  rw [fold_all S] at ht
  simp only [List.nil_append, List.mem_map] at ht
  obtain ⟨pk, -, rfl⟩ := ht
  rw [length_applyPick, length_dels, length_applyPick]

end RdraIsh.Deep

namespace RdraIsh.Built

theorem At.ren_id (a : At) : a.ren id = a := by cases a <;> rfl

theorem Term.ren_id (x : Term) : x.ren id = x := by
  cases x <;> simp [Term.ren, At.ren_id]

theorem Pred.ren_id : ∀ (g : Pred), g.ren id = g
  | .tt => by simp [Pred.ren]
  | .ff => by simp [Pred.ren]
  | .cmp l op r => by simp [Pred.ren, Term.ren_id]
  | .inn x ys => by simp [Pred.ren, Term.ren_id]
  | .not p => by simp [Pred.ren, Pred.ren_id p]
  | .and ps => by
    simp only [Pred.ren]
    congr 1
    conv => rhs; rw [← List.attach_map_subtype_val ps]
    apply List.map_congr_left
    rintro ⟨p, hp⟩ -
    exact Pred.ren_id p
  | .or ps => by
    simp only [Pred.ren]
    congr 1
    conv => rhs; rw [← List.attach_map_subtype_val ps]
    apply List.map_congr_left
    rintro ⟨p, hp⟩ -
    exact Pred.ren_id p
  | .all e p => by simp [Pred.ren, Pred.ren_id p]
  | .any e p => by simp [Pred.ren, Pred.ren_id p]
  | .count e p op n => by simp [Pred.ren, Pred.ren_id p]

theorem Rhs.ren_id (r : Rhs) : r.ren id = r := by cases r <;> rfl

theorem Eff.ren_id (x : Eff) : x.ren id = x := by
  cases x <;> simp [Eff.ren, Rhs.ren_id]

end RdraIsh.Built

namespace RdraIsh.Deep

theorem row_mem_effBinds {x : Eff} {p : Nat} (h : x.row? = some p) : p ∈ effBinds x := by
  cases x with
  | assign v q rhs => cases rhs <;> simp_all [Built.Eff.row?, effBinds]
  | tick => simp [Built.Eff.row?] at h
  | _ => simp_all [Built.Eff.row?, effBinds]

variable {T : TS} {r0 : Nat}

/-! ## States with the run columns appended -/

theorem getV_app_lt {S0 : Built.State} (hl : S0.length = r0) (Rs : List (List Nat)) {v : Nat}
    (hv : v < r0) (k : Nat) : getV (S0 ++ Rs) v k = getV S0 v k := by
  unfold getV
  congr 1
  simp only [List.getD_eq_getElem?_getD]
  rw [List.getElem?_append_left (by omega)]

theorem getV_app_ge {S0 : Built.State} (hl : S0.length = r0) (Rs : List (List Nat)) (i k : Nat) :
    getV (S0 ++ Rs) (r0 + i) k = (Rs.getD i []).getD k 0 := by
  simp [getV, List.getD_eq_getElem?_getD, List.getElem?_append_right, hl]

theorem setV_app_lt {S0 : Built.State} (hl : S0.length = r0) (Rs : List (List Nat)) {v : Nat}
    (hv : v < r0) (k x : Nat) : setV (S0 ++ Rs) v k x = setV S0 v k x ++ Rs := by
  simp only [setV]
  rw [List.set_append_left _ _ (by omega)]
  simp only [List.getD_eq_getElem?_getD, List.getElem?_append_left (by omega : v < S0.length)]

/-- A column of the run vars, set at a slot. -/
def setCol (Rs : List (List Nat)) (i k x : Nat) : List (List Nat) :=
  Rs.set i ((Rs.getD i []).set k x)

theorem setV_app_ge {S0 : Built.State} (hl : S0.length = r0) (Rs : List (List Nat)) (i k x : Nat) :
    setV (S0 ++ Rs) (r0 + i) k x = S0 ++ setCol Rs i k x := by
  simp only [setV, setCol]
  rw [List.set_append_right _ _ (by omega)]
  simp [hl, List.getD_eq_getElem?_getD, List.getElem?_append_right]

theorem applyPick_appK {S0 : Built.State} (hl : S0.length = r0) (Rs : List (List Nat)) :
    ∀ (L : List (Nat × Nat × Nat)), (∀ e ∈ L, e.1 < r0) →
      TS.applyPick (S0 ++ Rs) L = TS.applyPick S0 L ++ Rs := by
  intro L
  induction L generalizing S0 with
  | nil => intro; rfl
  | cons e L ih =>
    intro h
    rw [applyPick_cons, applyPick_cons, setV_app_lt hl Rs (h e (List.mem_cons_self ..))]
    exact ih (by rw [length_setV]; exact hl) fun e' he' => h e' (List.mem_cons_of_mem _ he')

/-! ## The effects and guards that leave the run vars alone -/

/-- What the run vars ask of the built system: they are the vars from `r0` on, and no entity's
existence or column. -/
structure RunVarK (T : TS) (r0 : Nat) : Prop where
  le : r0 ≤ T.vars.length
  ents : ∀ e en, T.ent? e = some en → en.exists < r0 ∧ ∀ v ∈ en.columns, v < r0

theorem RunVarK.var? (h : RunVarK T r0) {v : Nat} (hv : v < r0) :
    (TSk T r0).var? v = T.var? v := by
  simp only [TS.var?, TSk]
  rw [List.getElem?_take_of_lt hv]

theorem ent?_TSk : (TSk T r0).ent? = T.ent? := rfl

/-- One run assignment, applied to the run vars' columns. -/
def runStepK (r0 : Nat) (bd : List Nat) (Rs : List (List Nat)) : Eff → List (List Nat)
  | .assign v p (.lit y) => if r0 ≤ v then setCol Rs (v - r0) (bd.getD p 0) y else Rs
  | _ => Rs

/-- The run vars' columns after the run assignments of effects `xs` under binding `bd`. -/
def runsAfterK (r0 : Nat) (bd : List Nat) (xs : List Eff) (Rs : List (List Nat)) :
    List (List Nat) :=
  xs.foldl (runStepK r0 bd) Rs

theorem lt_of_runFrom {x : Eff} (hx : x.runFrom r0 = false) {v : Nat} (hv : x.var? = some v) :
    v < r0 := by
  simp only [Built.Eff.runFrom, hv, Option.any_some, decide_eq_false_iff_not] at hx
  omega

theorem runStepK_ne {bd : List Nat} {Rs : List (List Nat)} {x : Eff} (hx : x.runFrom r0 = false) :
    runStepK r0 bd Rs x = Rs := by
  cases x with
  | assign v p rhs =>
    cases rhs with
    | lit y =>
      have hv : v < r0 := lt_of_runFrom hx (by simp [Built.Eff.var?])
      simp [runStepK, show ¬ r0 ≤ v by omega]
    | param q => rfl
  | _ => rfl

/-- An effect on a run var is an assignment of a value. -/
def RunAssignsK (r0 : Nat) (xs : List Eff) : Prop :=
  ∀ x ∈ xs, x.runFrom r0 = true → ∃ i p y, x = .assign (r0 + i) p (.lit y)

theorem effStep_appK (h : RunVarK T r0) {a : Action} {bd : List Nat} {S0 t0 : Built.State}
    (hl : S0.length = r0) (htl : t0.length = r0) (Rs Rs' : List (List Nat)) (del : List Nat)
    (ch : List (Nat × Nat × List Nat)) {x : Eff} (hx : x.runFrom r0 = false) :
    T.effStep a bd (S0 ++ Rs) (t0 ++ Rs', del, ch) x =
      ((T.effStep a bd S0 (t0, del, ch) x).1 ++ Rs', (T.effStep a bd S0 (t0, del, ch) x).2) := by
  cases x with
  | create p =>
    simp only [TS.effStep]
    split
    · rename_i en hen
      rw [setV_app_lt htl Rs' (h.ents _ en hen).1]
    · rfl
  | delete p => rfl
  | assign v p rhs =>
    have hv : v < r0 := lt_of_runFrom hx (by simp [Built.Eff.var?])
    simp only [TS.effStep, setV_app_lt htl Rs' hv]
  | trans v p arms =>
    have hv : v < r0 := lt_of_runFrom hx (by simp [Built.Eff.var?])
    simp only [TS.effStep, getV_app_lt hl Rs hv]
    split <;> simp [setV_app_lt htl Rs' hv]
  | choose v p vs => rfl
  | tick => rfl

theorem effStep_TSk (h : RunVarK T r0) {a : Action} {bd : List Nat} {S0 : Built.State}
    (acc : TS.Acc) {x : Eff} (hx : x.runFrom r0 = false) :
    (TSk T r0).effStep a bd S0 acc x = T.effStep a bd S0 acc x := by
  obtain ⟨t, del, ch⟩ := acc
  cases x with
  | assign v p rhs =>
    have hv : v < r0 := lt_of_runFrom hx (by simp [Built.Eff.var?])
    simp only [TS.effStep, h.var? hv]
  | _ => rfl

theorem fold_appK (h : RunVarK T r0) {a : Action} {bd : List Nat} {S0 : Built.State}
    (hl : S0.length = r0) (Rs : List (List Nat)) :
    ∀ (xs : List Eff) (t0 : Built.State) (Rs' : List (List Nat)) (del : List Nat)
      (ch : List (Nat × Nat × List Nat)), t0.length = r0 → RunAssignsK r0 xs →
      xs.foldl (T.effStep a bd (S0 ++ Rs)) (t0 ++ Rs', del, ch) =
        (((xs.filter (!·.runFrom r0)).foldl ((TSk T r0).effStep a bd S0) (t0, del, ch)).1 ++
            runsAfterK r0 bd xs Rs',
          ((xs.filter (!·.runFrom r0)).foldl ((TSk T r0).effStep a bd S0) (t0, del, ch)).2)
  | [], t0, Rs', del, ch, _, _ => rfl
  | x :: xs, t0, Rs', del, ch, htl, hA => by
    have hA' : RunAssignsK r0 xs := fun y hy => hA y (List.mem_cons_of_mem _ hy)
    by_cases hx : x.runFrom r0 = true
    · obtain ⟨i, p, y, rfl⟩ := hA x (List.mem_cons_self ..) hx
      simp only [List.foldl_cons, List.filter_cons, hx, Bool.not_true, Bool.false_eq_true,
        ↓reduceIte]
      simp only [TS.effStep]
      rw [setV_app_ge htl, fold_appK h hl Rs xs t0 _ del ch htl hA']
      simp [runsAfterK, runStepK]
    · have hx' : x.runFrom r0 = false := by simpa using hx
      simp only [List.foldl_cons, List.filter_cons, hx', Bool.not_false, ↓reduceIte]
      rw [effStep_appK h hl htl Rs Rs' del ch hx', effStep_TSk h _ hx']
      have htl' : (T.effStep a bd S0 (t0, del, ch) x).1.length = r0 := by
        rw [length_effStep0]; exact htl
      generalize T.effStep a bd S0 (t0, del, ch) x = E at htl' ⊢
      obtain ⟨t1, d1, c1⟩ := E
      rw [fold_appK h hl Rs xs t1 Rs' d1 c1 htl' hA']
      have hR : runsAfterK r0 bd (x :: xs) Rs' = runsAfterK r0 bd xs Rs' := by
        simp only [runsAfterK, List.foldl_cons, runStepK_ne hx']
      rw [hR]

theorem cols_length {bd : List Nat} {p : Nat} (U : TS) :
    ∀ (cols : List Nat) (t : Built.State), (cols.foldl (fun t v => setV t v (bd.getD p 0)
      ((U.var? v).map (·.base) |>.getD 0)) t).length = t.length := by
  intro cols
  induction cols with
  | nil => intro; rfl
  | cons v cols ih => intro t; simp only [List.foldl_cons]; rw [ih, length_setV]

theorem delStep_appK (h : RunVarK T r0) {a : Action} {bd : List Nat} {t0 : Built.State}
    (htl : t0.length = r0) (Rs : List (List Nat)) (p : Nat) :
    T.delStep a bd (t0 ++ Rs) p = (TSk T r0).delStep a bd t0 p ++ Rs := by
  unfold TS.delStep
  rw [ent?_TSk]
  split
  · rename_i en hen
    obtain ⟨hex, hcol⟩ := h.ents _ en hen
    dsimp only
    have key : ∀ (cols : List Nat) (t : Built.State), t.length = r0 → (∀ v ∈ cols, v < r0) →
        cols.foldl (fun t v => setV t v (bd.getD p 0) ((T.var? v).map (·.base) |>.getD 0))
          (t ++ Rs) =
        cols.foldl (fun t v => setV t v (bd.getD p 0) (((TSk T r0).var? v).map (·.base) |>.getD 0))
          t ++ Rs := by
      intro cols
      induction cols with
      | nil => intro _ _ _; rfl
      | cons v cols ih =>
        intro t htl hc
        have hv : v < r0 := hc v (List.mem_cons_self ..)
        simp only [List.foldl_cons]
        rw [setV_app_lt htl Rs hv, h.var? hv]
        exact ih _ (by rw [length_setV]; exact htl) fun v' hv' => hc v' (List.mem_cons_of_mem _ hv')
    rw [key en.columns t0 htl hcol]
    have hl' := (cols_length (bd := bd) (p := p) (TSk T r0) en.columns t0).trans htl
    rw [setV_app_lt hl' Rs hex]
  · rfl

theorem dels_appK (h : RunVarK T r0) {a : Action} {bd : List Nat} (Rs : List (List Nat)) :
    ∀ (del : List Nat) (t0 : Built.State), t0.length = r0 →
      del.foldl (T.delStep a bd) (t0 ++ Rs) = del.foldl ((TSk T r0).delStep a bd) t0 ++ Rs
  | [], _, _ => rfl
  | p :: del, t0, htl => by
    simp only [List.foldl_cons]
    rw [delStep_appK h htl Rs p]
    exact dels_appK h Rs del _ ((length_delStep _ _ _ _ _).trans htl)

/-- An action whose effects on the run vars assign them: its successors are those of the
action without them on `TSk T r0`, with the run columns they leave. -/
theorem effects_appK (h : RunVarK T r0) {a : Action} {bd : List Nat} {S0 : Built.State}
    (hl : S0.length = r0) (Rs : List (List Nat)) (hA : RunAssignsK r0 a.effects) :
    T.effects a bd (S0 ++ Rs) =
      ((TSk T r0).effects { a with effects := a.effects.filter (!·.runFrom r0) } bd S0).map
        (· ++ runsAfterK r0 bd a.effects Rs) := by
  unfold TS.effects
  rw [fold_appK h hl Rs a.effects S0 Rs [] [] hl hA]
  simp only [effStep_with, delStep_with]
  rw [fold_all (T := TSk T r0) S0]
  simp only [List.nil_append]
  have hW : (TS.applyPick S0 ((a.effects.filter (!·.runFrom r0)).flatMap
      (effW (TSk T r0) a bd S0))).length = r0 := by
    rw [length_applyPick]; exact hl
  rw [dels_appK h _ _ _ hW, List.map_map]
  apply List.map_congr_left
  intro pk hpk
  simp only [Function.comp_apply]
  rw [applyPick_appK]
  · exact (length_dels _ _ _ _ _).trans hW
  · intro e he
    obtain ⟨c, hc, hce⟩ := pickOf_vars (mem_picks.mp hpk) e he
    obtain ⟨c0, hc0, hcc⟩ := List.mem_map.mp hc
    obtain ⟨x, hx, hcx⟩ := List.mem_flatMap.mp (List.mem_filter.mp hc0).1
    have hxv : x.runFrom r0 = false := by simpa using (List.mem_filter.mp hx).2
    have hv := effC_var hcx
    obtain ⟨v, p, vs⟩ := c0
    have he1 : e.1 = v := by rw [← hce, ← hcc]
    rw [he1]
    exact lt_of_runFrom hxv hv

/-! ## Guards -/

theorem operand_TSk (h : RunVarK T r0) {S t : Built.State} {P B : List Nat} {x : Built.Term}
    (hx : ∀ v ∈ x.slotVars, v < r0) :
    (TSk T r0).operand S t P B x = T.operand S t P B x := by
  cases x with
  | slot v a =>
    simp only [TS.operand, h.var? (hx v (by simp [Built.Term.slotVars]))]
  | _ => rfl

theorem eval_TSk (h : RunVarK T r0) {S t : Built.State} {P : List Nat} :
    ∀ (g : Built.Pred) (B : List Nat), (∀ v ∈ g.slotVars, v < r0) →
      (TSk T r0).eval S t P B g = T.eval S t P B g
  | .tt, _, _ => by simp [TS.eval]
  | .ff, _, _ => by simp [TS.eval]
  | .cmp l op r, B, hg => by
    simp only [TS.eval]
    rw [operand_TSk h fun v hv => hg v (by simp [Built.Pred.slotVars, hv]),
      operand_TSk h fun v hv => hg v (by simp [Built.Pred.slotVars, hv])]
  | .inn x ys, B, hg => by
    simp only [TS.eval]
    rw [operand_TSk h fun v hv => hg v (by simp [Built.Pred.slotVars, hv])]
    congr 1
    funext ⟨y, hy⟩
    rw [operand_TSk h fun v hv => hg v (by
      simp only [Built.Pred.slotVars, List.mem_append, List.mem_flatMap]
      exact Or.inr ⟨y, hy, hv⟩)]
  | .not p, B, hg => by
    simp only [TS.eval]
    rw [eval_TSk h p B fun v hv => hg v (by simpa [Built.Pred.slotVars] using hv)]
  | .and ps, B, hg => by
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_TSk h p B fun v hv => hg v (by
      simp only [Built.Pred.slotVars, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
      exact ⟨p, hp, hv⟩)
  | .or ps, B, hg => by
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_TSk h p B fun v hv => hg v (by
      simp only [Built.Pred.slotVars, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
      exact ⟨p, hp, hv⟩)
  | .all e p, B, hg => by
    simp only [TS.eval]
    congr 1
    funext k
    rw [eval_TSk h p (B ++ [k]) fun v hv => hg v (by simpa [Built.Pred.slotVars] using hv)]
    rfl
  | .any e p, B, hg => by
    simp only [TS.eval]
    congr 1
    funext k
    rw [eval_TSk h p (B ++ [k]) fun v hv => hg v (by simpa [Built.Pred.slotVars] using hv)]
    rfl
  | .count e p op n, B, hg => by
    simp only [TS.eval]
    congr 4
    funext k
    rw [eval_TSk h p (B ++ [k]) fun v hv => hg v (by simpa [Built.Pred.slotVars] using hv)]
    rfl

/-- A guard that does not read the run vars reads a state with the run columns appended as
`TSk T r0` reads the state without them. -/
theorem eval_appK (h : RunVarK T r0) {S0 t0 : Built.State} (hl : S0.length = r0)
    (htl : t0.length = r0) (Rs Rs' : List (List Nat)) {P B : List Nat} {g : Built.Pred}
    (hg : g.readsFrom r0 = false) :
    T.eval (S0 ++ Rs) (t0 ++ Rs') P B g = (TSk T r0).eval S0 t0 P B g := by
  have hg' : ∀ v ∈ g.slotVars, v < r0 := by
    intro v hv
    simp only [Built.Pred.readsFrom, List.any_eq_false, decide_eq_true_eq] at hg
    have := hg v hv
    omega
  rw [eval_TSk h g B hg',
    eval_pre_congr g B (fun v hv k => getV_app_lt hl Rs (hg' v hv) k) fun e _ k =>
      present_congr (fun en hen k => getV_app_lt hl Rs (h.ents e en hen).1 k) k,
    eval_next_congr g B fun v hv k => getV_app_lt htl Rs' (hg' v (next_sub g hv)) k]

/-! ## Bindings -/

theorem candidates_appK (h : RunVarK T r0) {S0 : Built.State} (hl : S0.length = r0)
    (Rs : List (List Nat)) (p : Param) : T.candidates (S0 ++ Rs) p = (TSk T r0).candidates S0 p := by
  simp only [TS.candidates, ent?_TSk]
  split
  · rfl
  · rename_i en hen
    have hex := (h.ents _ en hen).1
    simp only [getV_app_lt hl Rs hex]

theorem bindings_appK (h : RunVarK T r0) {S0 : Built.State} (hl : S0.length = r0)
    (Rs : List (List Nat)) (ps : List Param) : T.bindings (S0 ++ Rs) ps = (TSk T r0).bindings S0 ps := by
  simp only [TS.bindings, candidates_appK h hl Rs]

end RdraIsh.Deep
