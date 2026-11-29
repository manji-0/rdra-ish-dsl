import RdraIsh.SymActions

/-!
# Each class at its least depth (cones.md, Theorem A18, step 7, *Depth*)

A breadth-first search over the canonical quotient stores a state at the length of a
shortest trace of the quotient that ends there. `ReachIn M d s` says a trace of `M` with at
most `d` steps ends at `s`. `quotient_covers_in` and `quotient_sound_in` are
`Symmetry.lean`'s `quotient_covers` and `quotient_sound` with the trace length carried, and
`Sym.quotient_depth` puts them together: the orbit of `s` meets the states the quotient
reaches in at most `d` steps exactly when it meets the states `M` reaches in at most `d`
steps. So the least `d` of a class is the same in both, and the search stores each class
first at its least depth. `SymAct.Sys.a18_depth` is the same over the slot model of
`SymActions.lean`, through its `SymOn` on the states whose absent rows hold base values.

That the search walks the quotient in layers by depth is read from the code (`bfs.rs`).
-/

namespace RdraIsh

open LTS

/-- `ReachIn M d s`: a trace of `M` with at most `d` steps ends at `s`. -/
inductive LTS.ReachIn {σ α : Type} (M : LTS σ α) : Nat → σ → Prop
  | init {d s} : M.init s → ReachIn M d s
  | step {d s a t} : ReachIn M d s → M.step s a t → ReachIn M (d + 1) t

variable {σ α G : Type} {M : LTS σ α}

theorem Sym.orbit_symm (h : Sym M G) {s u : σ} (hsu : h.orbit s u) : h.orbit u s := by
  obtain ⟨g, hg, rfl⟩ := hsu
  exact ⟨h.inv g, (h.mem_act hg).2 (h.inv_mem hg), (h.act_inv g s).symm⟩

theorem Sym.orbit_trans (h : Sym M G) {s u w : σ} (hsu : h.orbit s u) (huw : h.orbit u w) :
    h.orbit s w := by
  obtain ⟨g, hg, rfl⟩ := hsu
  obtain ⟨k, hk, rfl⟩ := huw
  exact ⟨h.mul k g, h.mul_mem ((h.mem_act hg).1 hk) hg, (h.act_mul k g s).symm⟩

section Quotient

variable (h : Sym M G) (can : σ → σ) (π : σ → G)
  (hcan : ∀ s, can s = h.act (π s) s) (hπ : ∀ s, h.mem s (π s))

include hcan hπ

/-- `quotient_covers` within `d` steps: a state `M` reaches in at most `d` steps has an image
the quotient reaches in at most `d` steps. -/
theorem quotient_covers_in : ∀ d s, M.ReachIn d s →
    ∃ g, h.mem s g ∧ (quotient M can).ReachIn d (h.act g s) := by
  intro d s hs
  induction hs with
  | @init d s hi => exact ⟨π s, hπ s, ReachIn.init ⟨s, hi, (hcan s).symm⟩⟩
  | @step d s a t _ hst ih =>
    obtain ⟨g, hg, hq⟩ := ih
    have hgt := h.mem_step hst hg
    have hm : h.mem (h.act g t) (π (h.act g t)) := hπ _
    have hm' : h.mem t (π (h.act g t)) := (h.mem_act hgt).1 hm
    refine ⟨h.mul (π (h.act g t)) g, h.mul_mem hm' hgt, ?_⟩
    rw [h.act_mul]
    exact ReachIn.step hq ⟨h.act g t, h.step hst hg, (hcan _).symm⟩

/-- `quotient_sound` within `d` steps: a state the quotient reaches in at most `d` steps is an
image of a state `M` reaches in at most `d` steps. -/
theorem quotient_sound_in : ∀ d r, (quotient M can).ReachIn d r →
    ∃ s g, M.ReachIn d s ∧ h.mem s g ∧ r = h.act g s := by
  intro d r hr
  induction hr with
  | @init d r hi =>
    obtain ⟨s, hs, rfl⟩ := hi
    exact ⟨s, π s, ReachIn.init hs, hπ s, hcan s⟩
  | @step d r a r' _ hst ih =>
    obtain ⟨s, g, hs, hg, rfl⟩ := ih
    obtain ⟨t, hrt, rfl⟩ := hst
    have hi : h.mem (h.act g s) (h.inv g) := (h.mem_act hg).2 (h.inv_mem hg)
    have hback := h.step hrt hi
    rw [h.act_inv] at hback
    obtain ⟨t₀, ht₀⟩ : ∃ t₀, h.act (h.inv g) t = t₀ := ⟨_, rfl⟩
    rw [ht₀] at hback
    have hgt : h.mem t₀ g := h.mem_step hback hg
    have ht : h.act g t₀ = t := by rw [← ht₀]; exact h.act_inv' g t
    have hπt : h.mem t₀ (π t) := by
      have : h.mem (h.act g t₀) (π t) := by rw [ht]; exact hπ t
      exact (h.mem_act hgt).1 this
    refine ⟨t₀, h.mul (π t) g, ReachIn.step hs hback, h.mul_mem hπt hgt, ?_⟩
    rw [h.act_mul, ht, hcan]

/-- **Theorem A18, least depth**: the class of `s` holds a state the quotient reaches in at
most `d` steps exactly when it holds a state `M` reaches in at most `d` steps. So a search
that stores the quotient by depth stores each class first at its least depth in `M`. -/
theorem Sym.quotient_depth (d : Nat) (s : σ) :
    (∃ u, h.orbit s u ∧ (quotient M can).ReachIn d u) ↔ ∃ u, h.orbit s u ∧ M.ReachIn d u := by
  constructor
  · rintro ⟨u, hsu, hu⟩
    obtain ⟨s', g, hs', hg, rfl⟩ := quotient_sound_in h can π hcan hπ d u hu
    exact ⟨s', h.orbit_trans hsu (h.orbit_symm ⟨g, hg, rfl⟩), hs'⟩
  · rintro ⟨u, hsu, hu⟩
    obtain ⟨g, hg, hq⟩ := quotient_covers_in h can π hcan hπ d u hu
    exact ⟨h.act g u, h.orbit_trans hsu ⟨g, hg, rfl⟩, hq⟩

end Quotient

section On

variable {W : σ → Prop}

/-- `restrict_reach_iff` within `d` steps. -/
theorem restrict_reachIn_iff (hWi : ∀ {s}, M.init s → W s)
    (hWs : ∀ {s a t}, W s → M.step s a t → W t) (d : Nat) (s : σ) :
    (M.restrict W).ReachIn d s ↔ M.ReachIn d s := by
  have hW : ∀ d s, M.ReachIn d s → W s := by
    intro d s hs
    induction hs with
    | init hi => exact hWi hi
    | step _ hst ih => exact hWs ih hst
  constructor
  · intro hs
    induction hs with
    | init hi => exact ReachIn.init hi
    | step _ hst ih => exact ReachIn.step ih hst.2
  · intro hs
    induction hs with
    | init hi => exact ReachIn.init hi
    | @step d s a t hs hst ih => exact ReachIn.step ih ⟨hW d s hs, hst⟩

/-- `SymOn.quotient_reach_iff` within `d` steps: the canonical quotient of `M` and that of `M`
restricted to `W` reach the same states in at most `d` steps. -/
theorem SymOn.quotient_reachIn_iff (h : SymOn M G W) (can : σ → σ) (π : σ → G)
    (hcan : ∀ s, can s = h.act (π s) s) (hπ : ∀ s, h.mem s (π s)) (d : Nat) (r : σ) :
    (quotient M can).ReachIn d r ↔ (quotient (M.restrict W) can).ReachIn d r := by
  have hW : ∀ d r, (quotient M can).ReachIn d r →
      W r ∧ (quotient (M.restrict W) can).ReachIn d r := by
    intro d r hr
    induction hr with
    | @init d r hi =>
      obtain ⟨s, hs, rfl⟩ := hi
      refine ⟨?_, ReachIn.init ⟨s, hs, rfl⟩⟩
      rw [hcan]; exact h.W_act (h.W_init hs) (hπ s)
    | @step d r a r' _ hst ih =>
      obtain ⟨t, hrt, rfl⟩ := hst
      have hWt := h.W_step ih.1 hrt
      refine ⟨?_, ReachIn.step ih.2 ⟨t, ⟨ih.1, hrt⟩, rfl⟩⟩
      rw [hcan]; exact h.W_act hWt (hπ t)
  constructor
  · exact fun hr => (hW d r hr).2
  · intro hr
    induction hr with
    | init hi => exact ReachIn.init hi
    | @step d r a r' _ hst ih =>
      obtain ⟨t, ⟨_, hrt⟩, rfl⟩ := hst
      exact ReachIn.step ih ⟨t, hrt, rfl⟩

/-- `Sym.quotient_depth` for a `SymOn`: the quotient of `M` itself, which is what the search
explores, against `M`. -/
theorem SymOn.quotient_depth (h : SymOn M G W) (can : σ → σ) (π : σ → G)
    (hcan : ∀ s, can s = h.act (π s) s) (hπ : ∀ s, h.mem s (π s)) (d : Nat) (s : σ) :
    (∃ u, h.toSym.orbit s u ∧ (quotient M can).ReachIn d u) ↔
      ∃ u, h.toSym.orbit s u ∧ M.ReachIn d u := by
  have e := Sym.quotient_depth h.toSym can π hcan hπ d s
  simp only [h.quotient_reachIn_iff can π hcan hπ d,
    restrict_reachIn_iff h.W_init h.W_step d] at e ⊢
  exact e

end On

namespace SymAct.Sys

variable {K E C O A : Type} [DecidableEq E] [DecidableEq C] [DecidableEq O]
  {S : Sys K E C O A}

/-- **Theorem A18, least depth, from (G1)–(G6)**: on the slot model, the class of a state
holds a state the canonical quotient reaches in at most `d` steps exactly when it holds a
state the cone system reaches in at most `d` steps. -/
theorem a18_depth (hwf : S.WF) (hb : S.Built) (hH : S.Hyp) (can : St E C O → St E C O)
    (π : St E C O → Perm S.n) (hcan : ∀ s, can s = S.act (π s) s) (hπ : ∀ s, S.mem s (π s))
    (d : Nat) (s : St E C O) :
    (∃ u, (S.symOn hwf hb hH).toSym.orbit s u ∧ (quotient S.lts can).ReachIn d u) ↔
      ∃ u, (S.symOn hwf hb hH).toSym.orbit s u ∧ S.lts.ReachIn d u :=
  SymOn.quotient_depth (S.symOn hwf hb hH) can π hcan hπ d s

end SymAct.Sys

end RdraIsh
