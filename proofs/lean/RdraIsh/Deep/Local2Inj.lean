import RdraIsh.Deep.Local1Inj
import RdraIsh.Deep.Local2Sound
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# E1 of `Core₂ₐ`: `enc1` is one to one on the reachable states

docs/design/lean-deep-compile.md, "Core₂". A reachable state of a model of `Core₂ₐ` satisfies
`Inv1` (`inv_reach2`) and has one row list per entity (`length_reach2`), and the model without
its reads of other rows passes what `Core₁`'s lemma E1 reads of the check (`base_of_check2`); so
`enc1` is one to one on the reachable states (`enc1_inj`).
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

theorem core2a_of_check2 (h : check2 M T β = true) : M.core2a = true := by
  unfold check2 at h
  revert h
  cases M.core2a <;> simp

/-- In `Core₂ₐ` a reachable state has one row list per model entity. -/
theorem length_reach2 (h2 : Core2a M) (hc1 : (M2 M).core1 = true) {s : State}
    (h : (M.lts β).Reach s) : s.length = M.ents.length := by
  induction h with
  | init h => exact length_init (M := M2 M) hc1 (by rw [inits_M2]; exact h)
  | @step s0 l t0 _ hst ih =>
    obtain ⟨a, -, e, -, k, -, -, os, -, -, r, -, rfl⟩ :=
      (succ_core2a_label h2 l.act).mp ⟨l, hst, rfl⟩
    simpa [State.put] using ih

/-- The local check of `Core₂ₐ` makes `enc1` an isomorphism of the reachable graphs:
`check2_sound`, and `enc1` is one to one on the model's reachable states. -/
theorem check2_iso (h : check2 M T β = true) :
    (∀ t, (builtLts T).Reach t ↔ ∃ s, (M.lts β).Reach s ∧ t = enc1 M T s) ∧
    (∀ s, (M.lts β).Reach s → ∀ n t,
      (builtLts T).step (enc1 M T s) n t ↔ ∃ t0, (namedLts M β).step s n t0 ∧ t = enc1 M T t0) ∧
    (∀ s s', (M.lts β).Reach s → (M.lts β).Reach s' → enc1 M T s = enc1 M T s' → s = s') := by
  have hc := base_of_check2 h
  have h2a := core2a_of_check2 h
  have h2 := Core2a.of h2a
  have hc1 := core1_M2 h2a
  have hinv0 : ∀ s ∈ M.inits β, Inv1 M T β.intMax s := fun s hs =>
    inv_init1 hc hc1 (by rw [inits_M2]; exact hs)
  refine ⟨(check2_sound h).1, (check2_sound h).2, fun s s' hs hs' heq => ?_⟩
  exact enc1_inj (M := M2 M) hc (inv_reach2 hc h2 hinv0 hs) (inv_reach2 hc h2 hinv0 hs')
    (length_reach2 h2 hc1 hs) (length_reach2 h2 hc1 hs') heq

end RdraIsh.Deep
