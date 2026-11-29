import RdraIsh.Deep.Semantics
open RdraIsh.Deep
theorem getD_set {α : Type} (l : List α) (kk ki : Nat) (v d : α) :
    (l.set kk v).getD ki d = if kk = ki ∧ ki < l.length then v else l.getD ki d := by
  simp only [List.getD_eq_getElem?_getD, List.getElem?_set]
  by_cases h : kk = ki
  · subst h
    by_cases hl : kk < l.length
    · simp [hl]
    · simp [hl, List.getElem?_eq_none (Nat.le_of_not_lt hl)]
  · simp [h, Ne.symm h]
#check @List.mem_zipIdx_iff_getElem?
#check @List.mem_of_getElem?
