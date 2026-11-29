import RdraIsh.SymActions

/-!
# Leaving a class out keeps `Hyp` (cones.md, "Leaving a class out", Theorem A20)

`SymActions.lean`'s `Hyp` reads which classes move (`Sys.moves`) in (G1)–(G4): a clause
that a class breaks holds once that class does not move. So a system whose scan leaves out
more classes than it needs still meets `Hyp`, and with `WF` and `Built` the commutation of
Theorem A18 (`step_comm`, `symOn`) holds of the smaller group as well.

- `hyp_fix`: if `S` meets `Hyp`, so does `S` with `moves` replaced by any `m` that lets
  move only classes `S` lets move.

This is the step A20 takes for the slot model: the classes `Group::leaving_out` leaves out
for `Rule::Reduced` and `Rule::Observed`, on top of the scan's, give such an `m`.
-/

namespace RdraIsh.SymAct

variable {K E C O A : Type}

namespace Sys

variable (S : Sys K E C O A) (m : K → Bool)

/-- `S` with the classes that move replaced by `m`. -/
def fix : Sys K E C O A := { S with moves := m }

variable {S m}

theorem fixed_of (hm : ∀ κ, m κ = true → S.moves κ = true) {κ : K} (h : S.moves κ = false) :
    m κ = false := by
  cases hk : m κ
  · rfl
  · have := hm κ hk
    rw [h] at this
    exact absurd this (by decide)

/-- A term's class that moves, under `m`: the class it names under `S`, kept when `m` lets it
move. -/
theorem ecl_fix (hm : ∀ κ, m κ = true → S.moves κ = true) (x : Term E C O) :
    (S.fix m).ecl x = (S.ecl x).bind fun κ => if m κ then some κ else none := by
  unfold ecl
  have ht : (S.fix m).tcls x = S.tcls x := by cases x <;> rfl
  rw [ht]
  cases S.tcls x with
  | none => rfl
  | some κ =>
    show (if m κ = true then some κ else none) = _
    cases hs : S.moves κ
    · simp [hs, fixed_of hm hs]
    · simp [hs]

theorem g1_fix (hm : ∀ κ, m κ = true → S.moves κ = true) :
    ∀ φ : Pred E C O, S.G1 φ → (S.fix m).G1 φ
  | .cmp x op y, h => by
    unfold G1 g1cmp at h ⊢
    rw [ecl_fix hm x, ecl_fix hm y]
    rcases h with ⟨he, hn⟩ | h
    · refine Or.inl ⟨by rw [he], ?_⟩
      rcases hn with hn | hn
      · exact Or.inl (by rw [hn]; rfl)
      · exact Or.inr hn
    · exact Or.inr h
  | .inn x ys, h => by
    unfold G1 at h ⊢
    refine ⟨by rw [ecl_fix hm x, h.1]; rfl, fun y hy => ?_⟩
    rw [ecl_fix hm y, h.2 y hy]; rfl
  | .not p, h => g1_fix hm p h
  | .and p q, h => ⟨g1_fix hm p h.1, g1_fix hm q h.2⟩
  | .or p q, h => ⟨g1_fix hm p h.1, g1_fix hm q h.2⟩
  | .all _ p, h => g1_fix hm p h
  | .any _ p, h => g1_fix hm p h
  | .count _ p _ _, h => g1_fix hm p h
  | .tt, _ => trivial
  | .ff, _ => trivial

theorem g2_fix (hm : ∀ κ, m κ = true → S.moves κ = true) (ps : List (Act.Param E)) :
    ∀ x : Eff C O, S.G2 ps x → (S.fix m).G2 ps x
  | .setOwn o _ q, h => by
    obtain ⟨q', hq, h⟩ := h
    refine ⟨q', hq, ?_⟩
    rcases h with h | ⟨h1, h2⟩
    · exact Or.inl h
    · exact Or.inr ⟨fixed_of hm h1, fixed_of hm h2⟩
  | .setOwnLit o _ v, h => by
    rcases h with h | h
    · exact Or.inl h
    · exact Or.inr (fixed_of hm h)
  | .copyCol _ _ q, h => by
    obtain ⟨q', hq, h⟩ := h
    exact ⟨q', hq, fixed_of hm h⟩
  | .chooseOwn o _ vs, h => by
    rcases h with h | h
    · exact Or.inl h
    · exact Or.inr (fixed_of hm h)
  | .create _, _ => trivial
  | .delete _, _ => trivial
  | .setCol _ _ _, _ => trivial
  | .chooseCol _ _ _, _ => trivial
  | .trans _ _ _, _ => trivial
  | .tick, _ => trivial

/-- **Leaving a class out keeps `Hyp`.** `S.fix m` lets move only classes `S` lets move. -/
theorem hyp_fix (hm : ∀ κ, m κ = true → S.moves κ = true) (h : S.Hyp) : (S.fix m).Hyp where
  g1 a φ hφ := g1_fix hm φ (h.g1 a φ hφ)
  g2 a x hx := g2_fix hm _ x (h.g2 a x hx)
  g3 o := by
    obtain ⟨h1, h2⟩ := h.g3 o
    refine ⟨fun hi => ?_, fun hb hp => ?_⟩
    · rcases h1 hi with h | ⟨ha, hb⟩
      · exact Or.inl h
      · exact Or.inr ⟨fixed_of hm ha, fixed_of hm hb⟩
    · rcases h2 hb hp with h | h
      · exact Or.inl h
      · exact Or.inr (fixed_of hm h)
  g4 a p hp o ho := by
    rcases h.g4 a p hp o ho with h | h | h
    · exact Or.inl h
    · exact Or.inr (Or.inl (fixed_of hm h))
    · exact Or.inr (Or.inr h)
  g6 a φ hφ := h.g6 a φ hφ

end Sys

end RdraIsh.SymAct
