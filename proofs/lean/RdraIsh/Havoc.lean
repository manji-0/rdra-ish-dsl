import RdraIsh.Actions

/-!
# The havoc split of a cone (cones.md, "The havoc split", Theorem A29)

Over the action-level model of `Actions.lean`, a cone system `C` is split into a kept side `K`
and a dropped side `D`. The interface is the variables of `D` that `K`'s actions read, and
`W = K ∪ iface` (`Cut.w`). Two systems over `W` valuations stand in for `C`:

- **`havoc`**, the system `lifecycle/havoc.rs::HavocSplit` builds (`restrict_to_mapped(W, ..)`
  of the cone system): a `K` action keeps every conjunct and its effect, evaluated on the
  `W` valuation extended by `dflt` outside `W` (`ext`); a `D` action keeps the conjuncts
  `kept` names (the code keeps those whose reads lie in `W`) and its effect on `W`.
- **`free`**, the havoc of the issue: `K`'s actions as in `havoc`, and one free step that sets
  the interface to any values and leaves `K` as it is. No dropped-side action is read.

The theorems:

- `havoc_reach` (projection): every reachable valuation of `C` projects to a reachable
  valuation of `havoc`, given `HavocHyp`: `K`'s actions read only `W` (the interface is all
  of `D` they read) and write only `K`; a kept conjunct is a conjunct of its action and reads
  only `W`; and a `D` action's value on `W` depends only on `W`.
- `havoc_step`: every step of a `K` action from a reachable valuation of `C` projects to a step
  of `havoc` with the same label from a reachable valuation; an `after` assertion reads such a
  step.
- `havoc_holds`, `havoc_after` (the corollaries): a state predicate over `W` that holds on
  every reachable valuation of `havoc` holds on every reachable valuation of `C`, and a step
  predicate of a `K` action over `W` likewise.
- `free_reach`, `free_holds`: the same for `free`, given `FreeHyp` (`K`'s actions as above,
  and no `D` action writes `K`).
- `havoc_le_free`: every step of `havoc` is a step of `free` with `K`'s steps kept, so `havoc`
  reaches no more than `free`: the code's system lies between `C` and the havoc of the issue.

What this file takes as given: the initial valuations of `havoc` and `free` are the
projections of `C`'s (`Lemma 2`'s argument for `restrict_to`), and `D`'s effects on `W`
reading only `W` (`HavocHyp.d_eff`) is a fact about the code's effects (an assignment of a
literal or a slot, a transition of the variable it reads, a choice, a tick), not derived from
a syntax here.
-/

namespace RdraIsh.Act

open LTS

variable {V E A Val : Type}

/-- A havoc split: the kept variables `kv` (`K`), the interface `iv`, the kept side's actions
`ka`, and the conjuncts of a dropped-side action that the havoc system keeps. -/
structure Cut (V A Val : Type) where
  kv : V → Bool
  iv : V → Bool
  ka : A → Bool
  kept : A → Conj V Val → Prop

namespace Cut

variable (C : Cut V A Val)

/-- `W = K ∪ iface`: the variables the havoc system holds. -/
def w (v : V) : Bool := C.kv v || C.iv v

/-- A valuation of `W`. -/
abbrev WV := {v : V // C.w v = true} → Val

/-- The projection of a valuation of the cone onto `W`. -/
def proj (σ : V → Val) : C.WV := fun v => σ v.1

/-- A valuation of `W`, extended by `dflt` outside `W`. -/
def ext (dflt : V → Val) (x : C.WV) (v : V) : Val :=
  if h : C.w v = true then x ⟨v, h⟩ else dflt v

theorem ext_proj (dflt : V → Val) (σ : V → Val) (v : V) (h : C.w v = true) :
    C.ext dflt (C.proj σ) v = σ v := by
  simp [ext, proj, h]

theorem proj_ext (dflt : V → Val) (x : C.WV) : C.proj (C.ext dflt x) = x := by
  funext v
  simp [proj, ext, v.2]

theorem kv_w {v : V} (h : C.kv v = true) : C.w v = true := by simp [w, h]

end Cut

variable (M : Model V E A Val) (C : Cut V A Val) (dflt : V → Val)

/-- A step of a kept-side action on a `W` valuation: every conjunct holds of the extended
valuation, and the successor is the projection of the effect. -/
def kStep (a : A) (b : Binding) (x y : C.WV) : Prop :=
  M.guard a b (C.ext dflt x) ∧ y = C.proj (M.eff a b (C.ext dflt x))

/-- A step of a dropped-side action on a `W` valuation: the conjuncts `kept` names hold, and
the successor is the projection of the effect. -/
def dStep (a : A) (b : Binding) (x y : C.WV) : Prop :=
  (∀ g ∈ M.guards a, C.kept a g → g.holds b (C.ext dflt x)) ∧
    y = C.proj (M.eff a b (C.ext dflt x))

/-- The havoc system of the split: `K`'s actions whole, `D`'s restricted to `W`. -/
def havoc : LTS C.WV (A × Binding) where
  init x := ∃ σ, M.init σ ∧ x = C.proj σ
  step x l y := (C.ka l.1 = true ∧ kStep M C dflt l.1 l.2 x y) ∨
    (C.ka l.1 = false ∧ dStep M C dflt l.1 l.2 x y)

/-- The free havoc of the issue: `K`'s actions whole, and a step that sets the interface to any
values and keeps `K`. -/
def free : LTS C.WV ((A × Binding) ⊕ Unit) where
  init x := ∃ σ, M.init σ ∧ x = C.proj σ
  step x l y := match l with
    | .inl (a, b) => C.ka a = true ∧ kStep M C dflt a b x y
    | .inr () => ∀ v : {v : V // C.w v = true}, C.kv v.1 = true → y v = x v

/-- What the projection theorem needs of the split and the code (`havoc.rs::havoc_faults`
checks the first four on every split it uses):

- `local_`: the locality of `Rd` and `Wr` (`Local`);
- `k_rd`: a kept-side action reads only `W`: the interface holds every variable of `D` it
  reads;
- `k_wr`: a kept-side action writes only `K`;
- `kept_sub`, `kept_rd`: a conjunct the havoc system keeps of a dropped-side action is one of
  its conjuncts, and reads only `W`;
- `d_eff`: a dropped-side action's value on `W` depends only on `W`. -/
structure HavocHyp : Prop where
  local_ : Local M
  k_rd : ∀ a, C.ka a = true → ∀ v ∈ M.rd a, C.w v = true
  k_wr : ∀ a, C.ka a = true → ∀ v ∈ M.wr a, C.kv v = true
  kept_sub : ∀ a g, C.kept a g → g ∈ M.guards a
  kept_rd : ∀ a g, C.kept a g → ∀ v ∈ g.rd, C.w v = true
  d_eff : ∀ a, C.ka a = false → ∀ b σ τ, (∀ v, C.w v = true → σ v = τ v) →
    ∀ v, C.w v = true → M.eff a b σ v = M.eff a b τ v

/-- What `free` needs: `K`'s actions as in `HavocHyp`, and no dropped-side action writes `K`. -/
structure FreeHyp : Prop where
  local_ : Local M
  k_rd : ∀ a, C.ka a = true → ∀ v ∈ M.rd a, C.w v = true
  k_wr : ∀ a, C.ka a = true → ∀ v ∈ M.wr a, C.kv v = true
  d_wr : ∀ a, C.ka a = false → ∀ v ∈ M.wr a, C.kv v = false

variable {M C dflt}

/-- A kept-side step of the cone projects to a kept-side step of the havoc system: its guard
and its effect read only `W`. -/
theorem kStep_of_step (hL : Local M)
    (k_rd : ∀ a, C.ka a = true → ∀ v ∈ M.rd a, C.w v = true)
    (k_wr : ∀ a, C.ka a = true → ∀ v ∈ M.wr a, C.kv v = true)
    {a : A} {b : Binding} {σ τ : V → Val} (hk : C.ka a = true)
    (h : M.lts.step σ (a, b) τ) : kStep M C dflt a b (C.proj σ) (C.proj τ) := by
  obtain ⟨hg, rfl⟩ := h
  have hw : ∀ v ∈ M.rd a ++ M.wr a, C.w v = true := by
    intro v hv
    rcases List.mem_append.mp hv with hr | hr
    · exact k_rd a hk v hr
    · exact C.kv_w (k_wr a hk v hr)
  have hag : Agree (M.rd a ++ M.wr a) σ (C.ext dflt (C.proj σ)) := fun v hv =>
    (C.ext_proj dflt σ v (hw v hv)).symm
  refine ⟨hL.guard_local hag hg, ?_⟩
  funext v
  simp only [Cut.proj]
  by_cases hv : v.1 ∈ M.wr a
  · exact hL.eff_local a b σ _ hag v.1 hv
  · simp only [hL.eff_frame a b σ v.1 hv, hL.eff_frame a b _ v.1 hv, C.ext_proj dflt σ v.1 v.2]

/-- Every step of the cone projects to a step of the havoc system. -/
theorem havoc_step_of (hH : HavocHyp M C) {σ τ : V → Val} {l : A × Binding}
    (h : M.lts.step σ l τ) : (havoc M C dflt).step (C.proj σ) l (C.proj τ) := by
  obtain ⟨a, b⟩ := l
  cases hk : C.ka a with
  | true => exact Or.inl ⟨hk, kStep_of_step hH.local_ hH.k_rd hH.k_wr hk h⟩
  | false =>
    refine Or.inr ⟨hk, ?_, ?_⟩
    · intro g hgm hkept
      refine hH.local_.conj_local hgm b σ _ (fun v hv => ?_) (h.1 g hgm)
      exact (C.ext_proj dflt σ v (hH.kept_rd a g hkept v hv)).symm
    · obtain ⟨_, rfl⟩ := h
      funext v
      exact hH.d_eff a hk b σ _ (fun u hu => (C.ext_proj dflt σ u hu).symm) v.1 v.2

/-- **Projection.** Every reachable valuation of the cone projects to a reachable valuation of
the havoc system. -/
theorem havoc_reach (hH : HavocHyp M C) {σ : V → Val} (h : M.lts.Reach σ) :
    (havoc M C dflt).Reach (C.proj σ) := by
  induction h with
  | init hi => exact Reach.init ⟨_, hi, rfl⟩
  | step _ hs ih => exact Reach.step ih (havoc_step_of hH hs)

/-- Every step of a kept-side action from a reachable valuation of the cone projects to a step
of the havoc system, with the same label, from a reachable valuation. -/
theorem havoc_step (hH : HavocHyp M C) {σ τ : V → Val} {a : A} {b : Binding}
    (hr : M.lts.Reach σ) (hk : C.ka a = true) (h : M.lts.step σ (a, b) τ) :
    (havoc M C dflt).Reach (C.proj σ) ∧ C.ka a = true ∧
      kStep M C dflt a b (C.proj σ) (C.proj τ) :=
  ⟨havoc_reach hH hr, hk, kStep_of_step hH.local_ hH.k_rd hH.k_wr hk h⟩

/-- **Corollary (state rules).** A predicate over `W` that holds on every reachable valuation
of the havoc system holds on every reachable valuation of the cone. -/
theorem havoc_holds (hH : HavocHyp M C) (P : C.WV → Prop) (h : (havoc M C dflt).Holds P) :
    M.lts.Holds (fun σ => P (C.proj σ)) :=
  fun _ hr => h _ (havoc_reach hH hr)

/-- **Corollary (`after` assertions).** A predicate of a kept-side action's steps over `W`
that holds of every such step of the havoc system from a reachable valuation holds of every
such step of the cone from a reachable valuation. -/
theorem havoc_after (hH : HavocHyp M C) (Q : A → Binding → C.WV → C.WV → Prop)
    (h : ∀ x a b y, (havoc M C dflt).Reach x → C.ka a = true → kStep M C dflt a b x y →
      Q a b x y)
    {σ τ : V → Val} {a : A} {b : Binding} (hr : M.lts.Reach σ) (hk : C.ka a = true)
    (hs : M.lts.step σ (a, b) τ) : Q a b (C.proj σ) (C.proj τ) := by
  obtain ⟨hx, hk', hst⟩ := havoc_step hH hr hk hs
  exact h _ _ _ _ hx hk' hst

/-- Every step of the cone projects to a step of the free havoc. -/
theorem free_step_of (hF : FreeHyp M C) {σ τ : V → Val} {l : A × Binding}
    (h : M.lts.step σ l τ) : ∃ l', (free M C dflt).step (C.proj σ) l' (C.proj τ) := by
  obtain ⟨a, b⟩ := l
  cases hk : C.ka a with
  | true => exact ⟨.inl (a, b), hk, kStep_of_step hF.local_ hF.k_rd hF.k_wr hk h⟩
  | false =>
    refine ⟨.inr (), fun v hv => ?_⟩
    obtain ⟨_, rfl⟩ := h
    have hn : v.1 ∉ M.wr a := fun hw => by
      have := hF.d_wr a hk v.1 hw
      rw [hv] at this
      exact Bool.noConfusion this
    simp only [Cut.proj]
    exact hF.local_.eff_frame a b σ v.1 hn

/-- **Projection onto the free havoc.** -/
theorem free_reach (hF : FreeHyp M C) {σ : V → Val} (h : M.lts.Reach σ) :
    (free M C dflt).Reach (C.proj σ) := by
  induction h with
  | init hi => exact Reach.init ⟨_, hi, rfl⟩
  | step _ hs ih =>
    obtain ⟨l', hl⟩ := free_step_of hF hs
    exact Reach.step ih hl

/-- **Corollary (free havoc).** -/
theorem free_holds (hF : FreeHyp M C) (P : C.WV → Prop) (h : (free M C dflt).Holds P) :
    M.lts.Holds (fun σ => P (C.proj σ)) :=
  fun _ hr => h _ (free_reach hF hr)

/-- The havoc system lies inside the free havoc: a dropped-side step that writes no `K`
variable keeps `K`, so it is a free step. Hence the havoc system reaches no more than the free
havoc. -/
theorem havoc_le_free (hL : Local M)
    (d_wr : ∀ a, C.ka a = false → ∀ v ∈ M.wr a, C.kv v = false)
    {x y : C.WV} {l : A × Binding} (h : (havoc M C dflt).step x l y) :
    ∃ l', (free M C dflt).step x l' y := by
  rcases h with ⟨hk, hs⟩ | ⟨hk, _, rfl⟩
  · exact ⟨.inl l, hk, hs⟩
  · refine ⟨.inr (), fun v hv => ?_⟩
    have hn : v.1 ∉ M.wr l.1 := fun hw => by
      have := d_wr l.1 hk v.1 hw
      rw [hv] at this
      exact Bool.noConfusion this
    simp only [Cut.proj]
    rw [hL.eff_frame l.1 l.2 _ v.1 hn]
    simp [Cut.ext, v.2]

theorem havoc_reach_free (hL : Local M)
    (d_wr : ∀ a, C.ka a = false → ∀ v ∈ M.wr a, C.kv v = false)
    {x : C.WV} (h : (havoc M C dflt).Reach x) : (free M C dflt).Reach x := by
  induction h with
  | init hi => exact Reach.init hi
  | step _ hs ih =>
    obtain ⟨l', hl⟩ := havoc_le_free hL d_wr hs
    exact Reach.step ih hl

end RdraIsh.Act
