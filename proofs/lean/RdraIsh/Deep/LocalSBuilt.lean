import RdraIsh.Deep.LocalS
import RdraIsh.Deep.Local3Del
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The built system with its run var set apart

docs/design/lean-deep-compile.md, "Split use cases". A built state of `T` is one of `TS0 T rv`
with the run var's column appended. An effect or a guard that does not touch the run var reads
and writes the first part as `TS0 T rv` does (`effects_app`, `eval_app`), and an assignment of
the run var writes the last column alone.
-/

namespace RdraIsh.Deep

variable {T : TS} {rv : Nat}

/-! ## States with the run column appended -/

theorem getV_app_ne {S0 : Built.State} (hl : S0.length = rv) (R : List Nat) {v : Nat}
    (hv : v ≠ rv) (k : Nat) : getV (S0 ++ [R]) v k = getV S0 v k := by
  unfold getV
  congr 1
  simp only [List.getD_eq_getElem?_getD]
  rcases Nat.lt_or_ge v rv with h | h
  · rw [List.getElem?_append_left (l₁ := S0) (l₂ := [R]) (by omega)]
  · rw [List.getElem?_eq_none (l := S0 ++ [R]) (by simp; omega),
      List.getElem?_eq_none (l := S0) (by omega)]

theorem getV_app_rv {S0 : Built.State} (hl : S0.length = rv) (R : List Nat) (k : Nat) :
    getV (S0 ++ [R]) rv k = R.getD k 0 := by
  simp [getV, List.getD_eq_getElem?_getD, List.getElem?_append_right, hl]

theorem setV_app_ne {S0 : Built.State} (hl : S0.length = rv) (R : List Nat) {v : Nat}
    (hv : v ≠ rv) (k x : Nat) : setV (S0 ++ [R]) v k x = setV S0 v k x ++ [R] := by
  simp only [setV]
  rcases Nat.lt_or_ge v rv with h | h
  · rw [List.set_append_left _ _ (by omega)]
    simp only [List.getD_eq_getElem?_getD, List.getElem?_append_left (by omega : v < S0.length)]
  · rw [List.set_eq_of_length_le (by simp; omega), List.set_eq_of_length_le (by omega)]

theorem setV_app_rv {S0 : Built.State} (hl : S0.length = rv) (R : List Nat) (k x : Nat) :
    setV (S0 ++ [R]) rv k x = S0 ++ [R.set k x] := by
  simp only [setV]
  rw [List.set_append_right _ _ (by omega)]
  simp [hl, List.getD_eq_getElem?_getD, List.getElem?_append_right]

theorem applyPick_app {S0 : Built.State} (hl : S0.length = rv) (R : List Nat) :
    ∀ (L : List (Nat × Nat × Nat)), (∀ e ∈ L, e.1 ≠ rv) →
      TS.applyPick (S0 ++ [R]) L = TS.applyPick S0 L ++ [R] := by
  intro L
  induction L generalizing S0 with
  | nil => intro; rfl
  | cons e L ih =>
    intro h
    rw [applyPick_cons, applyPick_cons, setV_app_ne hl R (h e (List.mem_cons_self ..))]
    exact ih (by rw [length_setV]; exact hl) fun e' he' => h e' (List.mem_cons_of_mem _ he')

theorem length_applyPick (S : Built.State) :
    ∀ (L : List (Nat × Nat × Nat)), (TS.applyPick S L).length = S.length := by
  intro L
  induction L generalizing S with
  | nil => rfl
  | cons e L ih => rw [applyPick_cons, ih, length_setV]

/-! ## The effects and guards that leave the run var alone -/

/-- What the run var asks of the built system: it is the last var, and no entity's existence or
column. -/
structure RunVar (T : TS) (rv : Nat) : Prop where
  last : rv + 1 = T.vars.length
  ents : ∀ e en, T.ent? e = some en → en.exists ≠ rv ∧ rv ∉ en.columns

theorem RunVar.var? (h : RunVar T rv) {v : Nat} (hv : v ≠ rv) : (TS0 T rv).var? v = T.var? v := by
  simp only [TS.var?, TS0]
  rcases Nat.lt_or_ge v rv with hl | hl
  · rw [List.getElem?_take_of_lt hl]
  · rw [List.getElem?_eq_none (by simp; omega), List.getElem?_eq_none (by have := h.last; omega)]

theorem ent?_TS0 : (TS0 T rv).ent? = T.ent? := rfl

/-- The run var's column after the run assignments of effects `xs` under binding `bd`. -/
def runsAfter (rv : Nat) (bd : List Nat) (xs : List Eff) (R : List Nat) : List Nat :=
  xs.foldl (fun R x => match x with
    | .assign v p (.lit y) => if v = rv then R.set (bd.getD p 0) y else R
    | _ => R) R

/-- An effect on the run var is an assignment of a value. -/
def RunAssigns (rv : Nat) (xs : List Eff) : Prop :=
  ∀ x ∈ xs, x.var? = some rv → ∃ p y, x = .assign rv p (.lit y)

theorem length_effStep0 {a : Action} {bd : List Nat} {S : Built.State} (acc : TS.Acc) (x : Eff) :
    (T.effStep a bd S acc x).1.length = acc.1.length := by
  obtain ⟨t, del, ch⟩ := acc
  cases x with
  | create p => simp only [TS.effStep]; split <;> simp [length_setV]
  | assign v p rhs => simp [TS.effStep, length_setV]
  | trans v p arms => simp only [TS.effStep]; split <;> simp [length_setV]
  | _ => rfl

theorem effStep_app (h : RunVar T rv) {a : Action} {bd : List Nat} {S0 t0 : Built.State}
    (hl : S0.length = rv) (htl : t0.length = rv) (R R' : List Nat) (del : List Nat)
    (ch : List (Nat × Nat × List Nat)) {x : Eff} (hx : x.var? ≠ some rv) :
    T.effStep a bd (S0 ++ [R]) (t0 ++ [R'], del, ch) x =
      ((T.effStep a bd S0 (t0, del, ch) x).1 ++ [R'], (T.effStep a bd S0 (t0, del, ch) x).2) := by
  cases x with
  | create p =>
    simp only [TS.effStep]
    split
    · rename_i en hen
      rw [setV_app_ne htl R' (h.ents _ en hen).1]
    · rfl
  | delete p => rfl
  | assign v p rhs =>
    have hv : v ≠ rv := fun he => hx (by simp [Built.Eff.var?, he])
    simp only [TS.effStep, setV_app_ne htl R' hv]
  | trans v p arms =>
    have hv : v ≠ rv := fun he => hx (by simp [Built.Eff.var?, he])
    simp only [TS.effStep, getV_app_ne hl R hv]
    split <;> simp [setV_app_ne htl R' hv]
  | choose v p vs => rfl
  | tick => rfl

theorem effStep_TS0 (h : RunVar T rv) {a : Action} {bd : List Nat} {S0 : Built.State}
    (acc : TS.Acc) {x : Eff} (hx : x.var? ≠ some rv) :
    (TS0 T rv).effStep a bd S0 acc x = T.effStep a bd S0 acc x := by
  obtain ⟨t, del, ch⟩ := acc
  cases x with
  | assign v p rhs =>
    have hv : v ≠ rv := fun he => hx (by simp [Built.Eff.var?, he])
    simp only [TS.effStep, h.var? hv]
  | _ => rfl

theorem fold_app (h : RunVar T rv) {a : Action} {bd : List Nat} {S0 : Built.State}
    (hl : S0.length = rv) (R : List Nat) :
    ∀ (xs : List Eff) (t0 : Built.State) (R' : List Nat) (del : List Nat)
      (ch : List (Nat × Nat × List Nat)), t0.length = rv → RunAssigns rv xs →
      xs.foldl (T.effStep a bd (S0 ++ [R])) (t0 ++ [R'], del, ch) =
        (((xs.filter (·.var? != some rv)).foldl ((TS0 T rv).effStep a bd S0) (t0, del, ch)).1 ++
            [runsAfter rv bd xs R'],
          ((xs.filter (·.var? != some rv)).foldl ((TS0 T rv).effStep a bd S0) (t0, del, ch)).2)
  | [], t0, R', del, ch, _, _ => rfl
  | x :: xs, t0, R', del, ch, htl, hA => by
    have hA' : RunAssigns rv xs := fun y hy => hA y (List.mem_cons_of_mem _ hy)
    by_cases hx : x.var? = some rv
    · obtain ⟨p, y, rfl⟩ := hA x (List.mem_cons_self ..) hx
      have hxv : ((Eff.assign rv p (.lit y)).var? != some rv) = false := by
        simp [Built.Eff.var?]
      simp only [List.foldl_cons, List.filter_cons, hxv, Bool.false_eq_true, ↓reduceIte]
      simp only [TS.effStep]
      rw [setV_app_rv htl, fold_app h hl R xs t0 _ del ch htl hA']
      simp [runsAfter]
    · have hx' : (x.var? != some rv) = true := by simpa using hx
      simp only [List.foldl_cons, List.filter_cons, hx', ↓reduceIte]
      rw [effStep_app h hl htl R R' del ch hx, effStep_TS0 h _ hx]
      have htl' : (T.effStep a bd S0 (t0, del, ch) x).1.length = rv := by
        rw [length_effStep0]; exact htl
      generalize T.effStep a bd S0 (t0, del, ch) x = E at htl' ⊢
      obtain ⟨t1, d1, c1⟩ := E
      rw [fold_app h hl R xs t1 R' d1 c1 htl' hA']
      have hR : runsAfter rv bd (x :: xs) R' = runsAfter rv bd xs R' := by
        simp only [runsAfter, List.foldl_cons]
        congr 1
        cases x with
        | assign v p rhs =>
          cases rhs with
          | lit y =>
            have hv : v ≠ rv := fun he => hx (by simp [Built.Eff.var?, he])
            simp [hv]
          | param q => rfl
        | _ => rfl
      rw [hR]

theorem delStep_app (h : RunVar T rv) {a : Action} {bd : List Nat} {t0 : Built.State}
    (htl : t0.length = rv) (R : List Nat) (p : Nat) :
    T.delStep a bd (t0 ++ [R]) p = (TS0 T rv).delStep a bd t0 p ++ [R] := by
  unfold TS.delStep
  rw [ent?_TS0]
  split
  · rename_i en hen
    obtain ⟨hex, hcol⟩ := h.ents _ en hen
    dsimp only
    have key : ∀ (cols : List Nat) (t : Built.State), t.length = rv → rv ∉ cols →
        cols.foldl (fun t v => setV t v (bd.getD p 0) ((T.var? v).map (·.base) |>.getD 0))
          (t ++ [R]) =
        cols.foldl (fun t v => setV t v (bd.getD p 0) (((TS0 T rv).var? v).map (·.base) |>.getD 0))
          t ++ [R] := by
      intro cols
      induction cols with
      | nil => intro _ _ _; rfl
      | cons v cols ih =>
        intro t htl hc
        have hv : v ≠ rv := fun he => hc (he ▸ List.mem_cons_self ..)
        simp only [List.foldl_cons]
        rw [setV_app_ne htl R hv, h.var? hv]
        exact ih _ (by rw [length_setV]; exact htl) fun hc' => hc (List.mem_cons_of_mem _ hc')
    rw [key en.columns t0 htl hcol]
    have hl' : (en.columns.foldl (fun t v => setV t v (bd.getD p 0)
        (((TS0 T rv).var? v).map (·.base) |>.getD 0)) t0).length = rv := by
      have : ∀ (cols : List Nat) (t : Built.State), (cols.foldl (fun t v => setV t v (bd.getD p 0)
          (((TS0 T rv).var? v).map (·.base) |>.getD 0)) t).length = t.length := by
        intro cols
        induction cols with
        | nil => intro; rfl
        | cons v cols ih => intro t; simp only [List.foldl_cons]; rw [ih, length_setV]
      rw [this]; exact htl
    rw [setV_app_ne hl' R hex]
  · rfl

theorem dels_app (h : RunVar T rv) {a : Action} {bd : List Nat} (R : List Nat) :
    ∀ (del : List Nat) (t0 : Built.State), t0.length = rv →
      del.foldl (T.delStep a bd) (t0 ++ [R]) = del.foldl ((TS0 T rv).delStep a bd) t0 ++ [R]
  | [], _, _ => rfl
  | p :: del, t0, htl => by
    simp only [List.foldl_cons]
    rw [delStep_app h htl R p]
    apply dels_app h R del
    unfold TS.delStep
    split
    · dsimp only
      rw [length_setV]
      have : ∀ (cols : List Nat) (t : Built.State), (cols.foldl (fun t v => setV t v (bd.getD p 0)
          (((TS0 T rv).var? v).map (·.base) |>.getD 0)) t).length = t.length := by
        intro cols
        induction cols with
        | nil => intro; rfl
        | cons v cols ih => intro t; simp only [List.foldl_cons]; rw [ih, length_setV]
      rw [this]; exact htl
    · exact htl

theorem effStep_with (T : TS) (a : Action) (E : List Eff) :
    T.effStep { a with effects := E } = T.effStep a := rfl

theorem delStep_with (T : TS) (a : Action) (E : List Eff) :
    T.delStep { a with effects := E } = T.delStep a := rfl

/-- An action whose effects on the run var assign it: its successors are those of the action
without them on `TS0 T rv`, with the run column they leave. -/
theorem effects_app (h : RunVar T rv) {a : Action} {bd : List Nat} {S0 : Built.State}
    (hl : S0.length = rv) (R : List Nat) (hA : RunAssigns rv a.effects) :
    T.effects a bd (S0 ++ [R]) =
      ((TS0 T rv).effects { a with effects := a.effects.filter (·.var? != some rv) } bd S0).map
        (· ++ [runsAfter rv bd a.effects R]) := by
  unfold TS.effects
  rw [fold_app h hl R a.effects S0 R [] [] hl hA]
  simp only [effStep_with, delStep_with]
  rw [fold_all (T := TS0 T rv) S0]
  simp only [List.nil_append]
  have hW : (TS.applyPick S0 ((a.effects.filter (·.var? != some rv)).flatMap
      (effW (TS0 T rv) a bd S0))).length = rv := by
    rw [length_applyPick]; exact hl
  rw [dels_app h _ _ _ hW, List.map_map]
  apply List.map_congr_left
  intro pk hpk
  simp only [Function.comp_apply]
  rw [applyPick_app]
  · have : ∀ (del : List Nat) (t : Built.State), t.length = rv →
        (del.foldl ((TS0 T rv).delStep a bd) t).length = rv := by
      intro del
      induction del with
      | nil => intro t ht; exact ht
      | cons p del ih =>
        intro t ht
        simp only [List.foldl_cons]
        apply ih
        unfold TS.delStep
        split
        · dsimp only
          rw [length_setV]
          have : ∀ (cols : List Nat) (t : Built.State),
              (cols.foldl (fun t v => setV t v (bd.getD p 0)
                (((TS0 T rv).var? v).map (·.base) |>.getD 0)) t).length = t.length := by
            intro cols
            induction cols with
            | nil => intro; rfl
            | cons v cols ih => intro t; simp only [List.foldl_cons]; rw [ih, length_setV]
          rw [this]; exact ht
        · exact ht
    exact this _ _ hW
  · intro e he
    obtain ⟨c, hc, hce⟩ := pickOf_vars (mem_picks.mp hpk) e he
    obtain ⟨c0, hc0, hcc⟩ := List.mem_map.mp hc
    obtain ⟨x, hx, hcx⟩ := List.mem_flatMap.mp (List.mem_filter.mp hc0).1
    have hxv := (List.mem_filter.mp hx).2
    have hv := effC_var hcx
    obtain ⟨v, p, vs⟩ := c0
    have he1 : e.1 = v := by rw [← hce, ← hcc]
    rw [he1]
    intro hvr
    subst hvr
    have hxr : x.var? = some v := hv
    simp [hxr] at hxv

/-! ## Guards -/

theorem operand_TS0 (h : RunVar T rv) {S t : Built.State} {P B : List Nat} {x : Built.Term}
    (hx : ∀ v ∈ x.slotVars, v ≠ rv) :
    (TS0 T rv).operand S t P B x = T.operand S t P B x := by
  cases x with
  | slot v a =>
    simp only [TS.operand, h.var? (hx v (by simp [Built.Term.slotVars]))]
  | _ => rfl

theorem eval_TS0 (h : RunVar T rv) {S t : Built.State} {P : List Nat} :
    ∀ (g : Built.Pred) (B : List Nat), (∀ v ∈ g.slotVars, v ≠ rv) →
      (TS0 T rv).eval S t P B g = T.eval S t P B g
  | .tt, _, _ => by simp [TS.eval]
  | .ff, _, _ => by simp [TS.eval]
  | .cmp l op r, B, hg => by
    simp only [TS.eval]
    rw [operand_TS0 h fun v hv => hg v (by simp [Built.Pred.slotVars, hv]),
      operand_TS0 h fun v hv => hg v (by simp [Built.Pred.slotVars, hv])]
  | .inn x ys, B, hg => by
    simp only [TS.eval]
    rw [operand_TS0 h fun v hv => hg v (by simp [Built.Pred.slotVars, hv])]
    congr 1
    funext ⟨y, hy⟩
    rw [operand_TS0 h fun v hv => hg v (by
      simp only [Built.Pred.slotVars, List.mem_append, List.mem_flatMap]
      exact Or.inr ⟨y, hy, hv⟩)]
  | .not p, B, hg => by
    simp only [TS.eval]
    rw [eval_TS0 h p B fun v hv => hg v (by simpa [Built.Pred.slotVars] using hv)]
  | .and ps, B, hg => by
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_TS0 h p B fun v hv => hg v (by
      simp only [Built.Pred.slotVars, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
      exact ⟨p, hp, hv⟩)
  | .or ps, B, hg => by
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_TS0 h p B fun v hv => hg v (by
      simp only [Built.Pred.slotVars, List.mem_flatMap, List.mem_attach, true_and, Subtype.exists]
      exact ⟨p, hp, hv⟩)
  | .all e p, B, hg => by
    simp only [TS.eval]
    congr 1
    funext k
    rw [eval_TS0 h p (B ++ [k]) fun v hv => hg v (by simpa [Built.Pred.slotVars] using hv)]
    rfl
  | .any e p, B, hg => by
    simp only [TS.eval]
    congr 1
    funext k
    rw [eval_TS0 h p (B ++ [k]) fun v hv => hg v (by simpa [Built.Pred.slotVars] using hv)]
    rfl
  | .count e p op n, B, hg => by
    simp only [TS.eval]
    congr 4
    funext k
    rw [eval_TS0 h p (B ++ [k]) fun v hv => hg v (by simpa [Built.Pred.slotVars] using hv)]
    rfl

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

/-- A guard that does not read the run var reads a state with the run column appended as
`TS0 T rv` reads the state without it. -/
theorem eval_app (h : RunVar T rv) {S0 t0 : Built.State} (hl : S0.length = rv)
    (htl : t0.length = rv) (R R' : List Nat) {P B : List Nat} {g : Built.Pred}
    (hg : g.reads rv = false) :
    T.eval (S0 ++ [R]) (t0 ++ [R']) P B g = (TS0 T rv).eval S0 t0 P B g := by
  have hg' : ∀ v ∈ g.slotVars, v ≠ rv := by
    intro v hv hvr
    subst hvr
    simp [Built.Pred.reads, List.contains_iff_mem, hv] at hg
  rw [eval_TS0 h g B hg',
    eval_pre_congr g B (fun v hv k => getV_app_ne hl R (hg' v hv) k) fun e _ k =>
      present_congr (fun en hen k => getV_app_ne hl R (h.ents e en hen).1 k) k,
    eval_next_congr g B fun v hv k => getV_app_ne htl R' (hg' v (next_sub g hv)) k]

end RdraIsh.Deep
