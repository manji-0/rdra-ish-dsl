import RdraIsh.Deep.Local
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The soundness of the local check, as docs/theory/local-check.md proves it

Lemma L1 (`eval_local`): a guard of a row-local built action reads only its slot. The other
lemmas follow the document.
-/

namespace RdraIsh.Deep

/-- Var `v` belongs to built entity `e`: its existence or one of its columns. -/
def OfEnt (T : TS) (e v : Nat) : Prop :=
  ∃ x, T.var? v = some x ∧ (x.kind = .exists e ∨ ∃ n b, x.kind = .column e n b)

theorem operand_local {T : TS} {e : Nat} {x : Built.Term} (hx : Built.Term.local T e x)
    {s t s' t' : Built.State} {k : Nat} {bound : List Nat}
    (hs : ∀ v, OfEnt T e v → getV s v k = getV s' v k)
    (ht : ∀ v, OfEnt T e v → getV t v k = getV t' v k) :
    T.operand s t [k] bound x = T.operand s' t' [k] bound x := by
  match x, hx with
  | .slot v (.param 0), hx =>
    simp only [Built.Term.local] at hx
    have hv : OfEnt T e v := by
      cases hvar : T.var? v with
      | none => simp [hvar] at hx
      | some y =>
        rw [hvar] at hx
        refine ⟨y, hvar, ?_⟩
        cases hk : y.kind <;> simp_all
    simp [TS.operand, TS.slotAt, hs v hv]
  | .slot v (.next 0), hx =>
    simp only [Built.Term.local] at hx
    have hv : OfEnt T e v := by
      cases hvar : T.var? v with
      | none => simp [hvar] at hx
      | some y =>
        rw [hvar] at hx
        refine ⟨y, hvar, ?_⟩
        cases hk : y.kind <;> simp_all
    simp [TS.operand, TS.slotAt, ht v hv]
  | .lit _, _ => rfl
  | .int _, _ => rfl

end RdraIsh.Deep

namespace RdraIsh.Deep

theorem eval_local {T : TS} {e : Nat} {s t s' t' : Built.State} {k : Nat}
    (hs : ∀ v, OfEnt T e v → getV s v k = getV s' v k)
    (ht : ∀ v, OfEnt T e v → getV t v k = getV t' v k) :
    ∀ (p : Built.Pred), Built.Pred.local T e p → ∀ bound,
      T.eval s t [k] bound p = T.eval s' t' [k] bound p
  | .tt, _, _ => by simp [TS.eval]
  | .ff, _, _ => by simp [TS.eval]
  | .cmp l op r, h, bound => by
    simp only [Built.Pred.local, Bool.and_eq_true] at h
    simp only [TS.eval, operand_local h.1 hs ht, operand_local h.2 hs ht]
  | .inn x ys, h, bound => by
    simp only [Built.Pred.local, Bool.and_eq_true, List.all_eq_true] at h
    simp only [TS.eval, operand_local h.1 hs ht]
    congr 1
    funext ⟨y, hy⟩
    simp only [operand_local (h.2 y hy) hs ht]
  | .not p, h, bound => by
    simp only [Built.Pred.local] at h
    simp only [TS.eval, eval_local hs ht p h bound]
  | .and ps, h, bound => by
    simp only [Built.Pred.local, List.all_eq_true] at h
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_local hs ht p (h ⟨p, hp⟩ (List.mem_attach _ _)) bound
  | .or ps, h, bound => by
    simp only [Built.Pred.local, List.all_eq_true] at h
    simp only [TS.eval]
    congr 1
    funext ⟨p, hp⟩
    exact eval_local hs ht p (h ⟨p, hp⟩ (List.mem_attach _ _)) bound
  | .all _ _, h, _ => by simp [Built.Pred.local] at h
  | .any _ _, h, _ => by simp [Built.Pred.local] at h
  | .count _ _ _ _, h, _ => by simp [Built.Pred.local] at h

end RdraIsh.Deep
