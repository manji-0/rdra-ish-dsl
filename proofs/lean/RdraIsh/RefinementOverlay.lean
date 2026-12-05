import RdraIsh.RefinementProj

/-!
# Overlays: a lower system built over an upper one (D2 to D4 and D11 of the layered-lifecycles design)

docs/theory/refinement.md, "The overlay instance". `H` is a system by its actions over
valuations (`Proj.ActSys`). `L` is built over it: its variables are `H`'s and a set `D` of delta
variables, `VH ⊕ D`, and the state map is the projection `proj Sum.inl`, which drops `D`.

Each action of `L` has a role (`Role`), which names the action of `H` it stands for, if any:

- **inherited** `a ↦ b`: the guard of `a` implies the guard of `b` on the projection (more
  conjuncts may be added), and the effect of `a` on `H`'s variables is `b`'s (extra writes
  touch `D` only);
- **commit** `C ↦ U`: the effect of `C` on `H`'s variables is `U`'s. Nothing is assumed of its
  guard;
- **stutter**: writes no variable of `H`, by a write set (`Proj.Frame`).

`actOk_inherited` and `actOk_stutter` give the per-action condition `Proj.ActOk` of an
inherited action and of a stutter on every state, with no invariant. For a commit it is the
single condition `∀ s ∈ I, guard C s → guard U (π s)` (`actOk_commit_iff`).
`refinesReach_overlay` then gives the refinement under that condition alone, and
`refinesReach_overlay_iff` shows the condition is also necessary on the reachable states.
`holds_overlay` carries a state predicate of `H` to `L`.

That `U` is hidden, that `L` has no action mapped to `U` but a commit, is a property of how
`L` is built, not a hypothesis of any theorem here.
-/

namespace RdraIsh.Refinement.Overlay

open LTS Proj

universe u v

/-- The role of an action of the lower system. -/
inductive Role (AH : Type v) where
  /-- The action keeps the guard and the effect of an action `b` of `H`. -/
  | inherited (b : AH)
  /-- The action commits the use case `u` of `H`: it keeps the effect, not the guard. -/
  | commit (u : AH)
  /-- The action writes only delta variables. -/
  | stutter

/-- The action of `H` a role stands for: the label map `g` of the refinement. -/
def Role.target {AH : Type v} : Role AH → Option AH
  | .inherited b => some b
  | .commit u => some u
  | .stutter => none

section Overlay

variable {VH : Type u} {D : Type u} {Val : Type v} {AL : Type u} {AH : Type v}
variable {L : ActSys (VH ⊕ D) Val AL} {H : ActSys VH Val AH}
variable {wr : AL → VH ⊕ D → Prop} {r : AL → Role AH}

/-- What a role asks of the action `a` of `L`, as a condition on every state. -/
def RoleOk (L : ActSys (VH ⊕ D) Val AL) (H : ActSys VH Val AH) (wr : AL → VH ⊕ D → Prop)
    (a : AL) : Role AH → Prop
  | .inherited b =>
      (∀ s, L.guard a s → H.guard b (proj Sum.inl s)) ∧
        ∀ s, proj Sum.inl (L.eff a s) = H.eff b (proj Sum.inl s)
  | .commit u => ∀ s, proj Sum.inl (L.eff a s) = H.eff u (proj Sum.inl s)
  | .stutter => ∀ x, ¬ wr a (Sum.inl x)

/-- **Lemma O1 (inherited actions).** An action that inherits `b` meets `ActOk` on every set of
states, with no invariant. -/
theorem actOk_inherited {a : AL} {b : AH} {I : (VH ⊕ D → Val) → Prop}
    (hr : r a = .inherited b) (h : RoleOk L H wr a (r a)) :
    ActOk L H Sum.inl (fun a => (r a).target) I a := by
  rw [hr] at h
  obtain ⟨h1, h2⟩ := h
  unfold ActOk
  simp only [hr, Role.target]
  exact fun s _ hg => ⟨h1 s hg, h2 s⟩

/-- **Lemma O1 (stutters).** An action that writes only delta variables meets `ActOk` on every
set of states, with no invariant. -/
theorem actOk_stutter (hF : Frame L wr) {a : AL} {I : (VH ⊕ D → Val) → Prop}
    (hr : r a = .stutter) (h : RoleOk L H wr a (r a)) :
    ActOk L H Sum.inl (fun a => (r a).target) I a := by
  rw [hr] at h
  unfold ActOk
  simp only [hr, Role.target]
  exact fun s _ _ => silent_of_frame hF h s

/-- **Lemma O1 (commits).** For a commit, `ActOk` on `I` is the guard condition alone: on the
states of `I` where `C` is enabled, `U` is. -/
theorem actOk_commit_iff {a : AL} {u : AH} {I : (VH ⊕ D → Val) → Prop}
    (hr : r a = .commit u) (h : RoleOk L H wr a (r a)) :
    ActOk L H Sum.inl (fun a => (r a).target) I a ↔
      ∀ s, I s → L.guard a s → H.guard u (proj Sum.inl s) := by
  rw [hr] at h
  unfold ActOk
  simp only [hr, Role.target]
  exact ⟨fun hok s hI hg => (hok s hI hg).1, fun hg s hI hl => ⟨hg s hI hl, h s⟩⟩

/-- **Theorem O2 (soundness of an overlay).** If the initial states of `L` project into `H`'s,
`I` is an inductive invariant of `L`, every action meets its role, and on the states of `I`
each commit is enabled only where the use case it implements is, then `L` refines `H` under the
projection onto `H`'s variables, on `L`'s reachable states. -/
theorem refinesReach_overlay {I : (VH ⊕ D → Val) → Prop} (hF : Frame L wr)
    (hok : ∀ a, RoleOk L H wr a (r a))
    (hinit : ∀ s, L.init s → H.init (proj Sum.inl s))
    (hI0 : ∀ s, L.init s → I s) (hI : ∀ s a, I s → L.guard a s → I (L.eff a s))
    (hcommit : ∀ a u, r a = .commit u → ∀ s, I s → L.guard a s → H.guard u (proj Sum.inl s)) :
    RefinesReach L.lts H.lts (proj Sum.inl) (fun a => (r a).target) := by
  refine refinesReach_proj (I := I) hinit hI0 hI ?_
  intro a
  cases hra : r a with
  | inherited b => exact actOk_inherited hra (hok a)
  | stutter => exact actOk_stutter hF hra (hok a)
  | commit u => exact (actOk_commit_iff hra (hok a)).2 (hcommit a u hra)

/-- With the commit guards implied on every state, no invariant is needed and `L` refines `H`
on every state, not only the reachable ones. -/
theorem refines_overlay (hF : Frame L wr) (hok : ∀ a, RoleOk L H wr a (r a))
    (hinit : ∀ s, L.init s → H.init (proj Sum.inl s))
    (hcommit : ∀ a u, r a = .commit u → ∀ s, L.guard a s → H.guard u (proj Sum.inl s)) :
    Refines L.lts H.lts (proj Sum.inl) (fun a => (r a).target) := by
  refine refines_proj hinit ?_
  intro a
  cases hra : r a with
  | inherited b => exact actOk_inherited hra (hok a)
  | stutter => exact actOk_stutter hF hra (hok a)
  | commit u => exact (actOk_commit_iff hra (hok a)).2 fun s _ => hcommit a u hra s

/-- **Corollary O3 (transfer).** With the conditions of `refinesReach_overlay`, a state
predicate of `H` that holds on its reachable states holds, read through the projection, on
those of `L`. -/
theorem holds_overlay {I : (VH ⊕ D → Val) → Prop} (hF : Frame L wr)
    (hok : ∀ a, RoleOk L H wr a (r a))
    (hinit : ∀ s, L.init s → H.init (proj Sum.inl s))
    (hI0 : ∀ s, L.init s → I s) (hI : ∀ s a, I s → L.guard a s → I (L.eff a s))
    (hcommit : ∀ a u, r a = .commit u → ∀ s, I s → L.guard a s → H.guard u (proj Sum.inl s))
    {P : (VH → Val) → Prop} (hP : H.lts.Holds P) :
    L.lts.Holds (fun s => P (proj Sum.inl s)) :=
  holds_map (refinesReach_overlay hF hok hinit hI0 hI hcommit) hP

/-- **Lemma O4 (the guard condition is necessary).** If `L` refines `H` on its reachable
states, a commit is enabled on a reachable state only where the use case it implements is. -/
theorem commit_guard_of_refinesReach
    (h : RefinesReach L.lts H.lts (proj Sum.inl) (fun a => (r a).target))
    {a : AL} {u : AH} (hr : r a = .commit u) {s : VH ⊕ D → Val} (hs : L.lts.Reach s)
    (hg : L.guard a s) : H.guard u (proj Sum.inl s) := by
  have := h.2 s a (L.eff a s) hs ⟨hg, rfl⟩
  simp only [hr, Role.target, StepOpt] at this
  exact this.1

/-- **Theorem O5 (the one obligation).** For an overlay whose actions meet their roles, `L`
refines `H` on its reachable states if and only if its initial states project into `H`'s and
each commit is enabled on a reachable state only where the use case it implements is. -/
theorem refinesReach_overlay_iff (hF : Frame L wr) (hok : ∀ a, RoleOk L H wr a (r a)) :
    RefinesReach L.lts H.lts (proj Sum.inl) (fun a => (r a).target) ↔
      (∀ s, L.init s → H.init (proj Sum.inl s)) ∧
        ∀ a u, r a = .commit u → ∀ s, L.lts.Reach s → L.guard a s →
          H.guard u (proj Sum.inl s) := by
  constructor
  · intro h
    exact ⟨h.1, fun a u hr s hs hg => commit_guard_of_refinesReach h hr hs hg⟩
  · rintro ⟨hinit, hcommit⟩
    exact refinesReach_overlay (I := L.lts.Reach) hF hok hinit (fun _ h0 => Reach.init h0)
      (fun s a hs hg => Reach.step hs ⟨hg, rfl⟩) fun a u hr s hs hg => hcommit a u hr s hs hg

end Overlay

end RdraIsh.Refinement.Overlay
