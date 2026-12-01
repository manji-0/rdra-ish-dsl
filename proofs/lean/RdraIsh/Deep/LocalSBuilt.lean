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

/-- One run assignment, applied to the run var's column. -/
def runStep (rv : Nat) (bd : List Nat) (R : List Nat) : Eff → List Nat
  | .assign v p (.lit y) => if v = rv then R.set (bd.getD p 0) y else R
  | _ => R

/-- The run var's column after the run assignments of effects `xs` under binding `bd`. -/
def runsAfter (rv : Nat) (bd : List Nat) (xs : List Eff) (R : List Nat) : List Nat :=
  xs.foldl (runStep rv bd) R

theorem runStep_ne {rv : Nat} {bd : List Nat} {R : List Nat} {x : Eff} (hx : x.var? ≠ some rv) :
    runStep rv bd R x = R := by
  cases x with
  | assign v p rhs =>
    cases rhs with
    | lit y =>
      have hv : v ≠ rv := fun he => hx (by simp [Built.Eff.var?, he])
      simp [runStep, hv]
    | param q => rfl
  | _ => rfl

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
      simp [runsAfter, runStep]
    · have hx' : (x.var? != some rv) = true := by simpa using hx
      simp only [List.foldl_cons, List.filter_cons, hx', ↓reduceIte]
      rw [effStep_app h hl htl R R' del ch hx, effStep_TS0 h _ hx]
      have htl' : (T.effStep a bd S0 (t0, del, ch) x).1.length = rv := by
        rw [length_effStep0]; exact htl
      generalize T.effStep a bd S0 (t0, del, ch) x = E at htl' ⊢
      obtain ⟨t1, d1, c1⟩ := E
      rw [fold_app h hl R xs t1 R' d1 c1 htl' hA']
      have hR : runsAfter rv bd (x :: xs) R' = runsAfter rv bd xs R' := by
        simp only [runsAfter, List.foldl_cons, runStep_ne hx]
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

/-! ## Bindings, the run assignments and the run guards -/

theorem candidates_app (h : RunVar T rv) {S0 : Built.State} (hl : S0.length = rv) (R : List Nat)
    (p : Param) : T.candidates (S0 ++ [R]) p = (TS0 T rv).candidates S0 p := by
  simp only [TS.candidates, ent?_TS0]
  split
  · rfl
  · rename_i en hen
    have hex := (h.ents _ en hen).1
    simp only [getV_app_ne hl R hex]

theorem bindings_app (h : RunVar T rv) {S0 : Built.State} (hl : S0.length = rv) (R : List Nat)
    (ps : List Param) : T.bindings (S0 ++ [R]) ps = (TS0 T rv).bindings S0 ps := by
  simp only [TS.bindings, candidates_app h hl R]

theorem runsAfter_filter (rv : Nat) (bd : List Nat) :
    ∀ (xs : List Eff) (R : List Nat),
      runsAfter rv bd xs R = runsAfter rv bd (xs.filter (·.var? == some rv)) R
  | [], _ => rfl
  | x :: xs, R => by
    by_cases hx : x.var? = some rv
    · simp only [List.filter_cons, hx, beq_self_eq_true, ↓reduceIte, runsAfter, List.foldl_cons]
      exact runsAfter_filter rv bd xs _
    · have hx' : (x.var? == some rv) = false := by simpa using hx
      simp only [List.filter_cons, hx', Bool.false_eq_true, ↓reduceIte, runsAfter,
        List.foldl_cons, runStep_ne hx]
      exact runsAfter_filter rv bd xs R

/-- The run column after the one run assignment `runOk` asks. -/
theorem runsAfter_one {rv p y : Nat} {x : Option Nat} {b : Action} (h : runOk rv p x y b = true)
    (bd : List Nat) (R : List Nat) : runsAfter rv bd b.effects R = R.set (bd.getD p 0) y := by
  rw [runsAfter_filter]
  simp only [runOk, Bool.and_eq_true, beq_iff_eq, List.all_eq_true] at h
  obtain ⟨⟨-, hlen⟩, hall⟩ := h
  obtain ⟨x0, hx0⟩ := List.length_eq_one_iff.mp hlen
  rw [hx0]
  have := hall x0 (by rw [hx0]; exact List.mem_singleton_self _)
  cases x0 with
  | assign v q rhs =>
    cases rhs with
    | lit z =>
      simp only [isRunAssign, Bool.and_eq_true, beq_iff_eq] at this
      obtain ⟨⟨rfl, rfl⟩, rfl⟩ := this
      simp [runsAfter, runStep]
    | param _ => simp [isRunAssign] at this
  | _ => simp [isRunAssign] at this

theorem runAssigns_of_runOk {rv p y : Nat} {x : Option Nat} {b : Action}
    (h : runOk rv p x y b = true) : RunAssigns rv b.effects := by
  intro e he hev
  simp only [runOk, Bool.and_eq_true, beq_iff_eq, List.all_eq_true] at h
  have := h.2 e (List.mem_filter.mpr ⟨he, by simp [hev]⟩)
  cases e with
  | assign v q rhs =>
    cases rhs with
    | lit z =>
      simp only [isRunAssign, Bool.and_eq_true, beq_iff_eq] at this
      exact ⟨q, z, by rw [this.1.1]⟩
    | param _ => simp [isRunAssign] at this
  | _ => simp [isRunAssign] at this

/-- The guard `run(param p) == x` reads the run column at the param's slot. -/
theorem eval_runGuard {S0 t : Built.State} (hl : S0.length = rv) (R : List Nat) {P B : List Nat}
    {p x : Nat} {xv : Var} (hx : T.var? rv = some xv) (hd : ∃ d0 d1, xv.dom = .enum [d0, d1])
    {g : Pred} (hg : isRunGuard rv p x g = true) :
    T.eval (S0 ++ [R]) t P B g = (R.getD (P.getD p 0) 0 == x) := by
  obtain ⟨d0, d1, hdom⟩ := hd
  match g, hg with
  | .cmp (.slot v (.param q)) .eq (.lit y), hg =>
    simp only [isRunGuard, Bool.and_eq_true, beq_iff_eq] at hg
    obtain ⟨⟨rfl, rfl⟩, rfl⟩ := hg
    simp only [TS.eval, TS.operand, TS.slotAt, getV_app_rv hl, hx, Option.map_some, hdom,
      compareOps, numericDom, Dom.numeric]
    simp [Built.ordered]
    rw [Bool.eq_iff_iff, beq_iff_eq, beq_iff_eq]
    exact Nat.compare_eq_eq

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

end RdraIsh.Deep
