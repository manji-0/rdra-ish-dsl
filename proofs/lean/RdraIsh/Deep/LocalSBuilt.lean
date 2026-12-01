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

end RdraIsh.Deep
