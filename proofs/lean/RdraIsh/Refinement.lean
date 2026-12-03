import RdraIsh.Behaviour

/-!
# Stuttering refinement of one transition system by another (#683)

The theory of docs/theory/refinement.md. A low-level system `L` refines a high-level system
`H` under a state map `f` and a label map `g` when `f` sends `L`'s initial states to `H`'s and
every step `s →a t` of `L` is either a step `f s →b f t` of `H` (`g a = some b`) or a stutter,
`f t = f s` (`g a = none`). This is a refinement mapping in the sense of Abadi and Lamport
(1991), with the label map made explicit.

`Refines` asks the step condition of every step; `RefinesReach` only of the steps from
reachable states, which is what a checker can establish by a search of `L` or by an inductive
invariant (`refinesReach_of_inv`, `refinesReach_iff_inv`). Every transfer theorem takes the
weaker `RefinesReach`.

What transfers from `H` to `L`:

- reachability and invariants (`reach_map`, `holds_map`);
- predicates on labelled steps, among them D17's `after` assertions (`stepHolds_map`,
  `stepHolds_map_refl`, `after_map`);
- finite traces, with the stutters removed (`trace_map`);
- refinement itself, along a chain `L ⊑ M ⊑ H` (`Refines.trans`, `RefinesReach.trans`);
- behaviours (`behaviour_map`, `run_map`), and with a variant that decreases on the stutters,
  progress: a run of `L` that takes infinitely many steps maps to one of `H` that does too
  (`progress_map`, `compress`), so a leads-to property of every infinite run of `H` holds of
  the image of every progressing run of `L` (`leadsTo_map`), and the same under
  `WF_vars(Next)` of `H` when `H` has no self-loops (`leadsTo_map_wf`), and under
  `WF_vars(Next)` of `L` when `L` also deadlocks only where `H` does (`leadsTo_map_wfNext`);
  the last two also with the side conditions asked only of the steps that change `L`'s state
  (`leadsTo_map_ch`, `leadsTo_map_wfNext_ch`), the form `rdra-ish refines` checks.

Fairness of `L` is not carried to `H` beyond that: `liveHolds_map` takes the carrying as a
hypothesis, and per-instance fairness (`FairP`) is not carried at all. Properties with an existential path quantifier, such as D22's `can_reach`, do not
transfer (`RefinementExample.lean` gives a refinement that loses one).
-/

namespace RdraIsh.Refinement

open LTS

universe u v w x y z

/-! ## Steps up to a stutter -/

section Generic

variable {σ : Type u} {α : Type v}

/-- A step of `M` by `b` for `some b`, and no move for `none` (a stutter). It is the step
condition of a refinement, read on the image, and one index of a `Run`. -/
def StepOpt (M : LTS σ α) (s : σ) : Option α → σ → Prop
  | some a, t => M.step s a t
  | none, t => t = s

/-- A step or a stutter from a reachable state ends in a reachable state. -/
theorem stepOpt_reach {M : LTS σ α} {s t : σ} {o : Option α} (hs : M.Reach s)
    (h : StepOpt M s o t) : M.Reach t := by
  cases o with
  | none => exact (show t = s from h) ▸ hs
  | some a => exact Reach.step hs h

end Generic

/-! ## Refinement -/

section Refine

variable {σL : Type u} {αL : Type v} {σH : Type w} {αH : Type x}

/-- `L` refines `H` under `f` and `g`: initial states map to initial states, and every step of
`L` maps to a step of `H` by `g a`, or to a stutter when `g a = none`. -/
def Refines (L : LTS σL αL) (H : LTS σH αH) (f : σL → σH) (g : αL → Option αH) : Prop :=
  (∀ s, L.init s → H.init (f s)) ∧ ∀ s a t, L.step s a t → StepOpt H (f s) (g a) (f t)

/-- `Refines` with the step condition asked only of the steps from reachable states of `L`. -/
def RefinesReach (L : LTS σL αL) (H : LTS σH αH) (f : σL → σH) (g : αL → Option αH) : Prop :=
  (∀ s, L.init s → H.init (f s)) ∧
    ∀ s a t, L.Reach s → L.step s a t → StepOpt H (f s) (g a) (f t)

variable {L : LTS σL αL} {H : LTS σH αH} {f : σL → σH} {g : αL → Option αH}

theorem Refines.toReach (h : Refines L H f g) : RefinesReach L H f g :=
  ⟨h.1, fun s a t _ hst => h.2 s a t hst⟩

/-- **Reachability.** `f` maps every reachable state of `L` to a reachable state of `H`. -/
theorem reach_map (h : RefinesReach L H f g) {s : σL} (hs : L.Reach s) : H.Reach (f s) := by
  induction hs with
  | init hi => exact Reach.init (h.1 _ hi)
  | @step s a t hs hst ih => exact stepOpt_reach ih (h.2 s a t hs hst)

/-- **Safety transfer.** An invariant `P` of `H` gives the invariant `P ∘ f` of `L`. -/
theorem holds_map (h : RefinesReach L H f g) {P : σH → Prop} (hP : H.Holds P) :
    L.Holds (fun s => P (f s)) :=
  fun _ hs => hP _ (reach_map h hs)

/-- A predicate `Q s a t` holds of every step `s →a t` of `M` from a reachable state. -/
def StepHolds {σ : Type y} {α : Type z} (M : LTS σ α) (Q : σ → α → σ → Prop) : Prop :=
  ∀ s a t, M.Reach s → M.step s a t → Q s a t

/-- **Safety transfer, steps.** A predicate on the labelled steps of `H` holds of the image of
every step of `L` that `g` maps to a step of `H`. -/
theorem stepHolds_map (h : RefinesReach L H f g) {Q : σH → αH → σH → Prop}
    (hQ : StepHolds H Q) : StepHolds L (fun s a t => ∀ b, g a = some b → Q (f s) b (f t)) := by
  intro s a t hs hst b hb
  have hm := h.2 s a t hs hst
  rw [hb] at hm
  exact hQ _ _ _ (reach_map h hs) hm

/-- **Safety transfer, steps, with stutters.** A predicate on the pre- and post-state of the
steps of `H` that holds of every reachable state paired with itself holds of the image of
every step of `L`, a stutter included. -/
theorem stepHolds_map_refl (h : RefinesReach L H f g) {Q : σH → σH → Prop}
    (hQ : StepHolds H (fun s _ t => Q s t)) (hrefl : ∀ x, H.Reach x → Q x x) :
    StepHolds L (fun s _ t => Q (f s) (f t)) := by
  intro s a t hs hst
  have hm := h.2 s a t hs hst
  cases hg : g a with
  | none =>
    rw [hg] at hm
    rw [show f t = f s from hm]
    exact hrefl _ (reach_map h hs)
  | some b =>
    rw [hg] at hm
    exact hQ _ _ _ (reach_map h hs) hm

/-- **`after` transfer** (D17). If `ψ` holds after every step of `H` by `b` that changes the
state, it holds of `f t` after every step `s →a t` of `L` with `g a = some b` that changes the
image. -/
theorem after_map (h : RefinesReach L H f g) {b : αH} {ψ : σH → Prop}
    (hH : StepHolds H (fun s b' t => b' = b → t ≠ s → ψ t)) :
    StepHolds L (fun s a t => g a = some b → f t ≠ f s → ψ (f t)) :=
  fun s a t hs hst hg hne => stepHolds_map h hH s a t hs hst b hg rfl hne

/-- A path of `L` from a reachable state whose states all meet `inv ∘ f` maps to a path of `H`
whose states all meet `inv`: each step to its image step, each stutter to nothing. -/
theorem pathWithin_map (h : RefinesReach L H f g) {inv : σH → Prop} {s t : σL}
    (hs : L.Reach s) (p : L.PathWithin (fun x => inv (f x)) s t) :
    H.PathWithin inv (f s) (f t) := by
  induction p with
  | refl hi => exact .refl hi
  | @cons s u t hi hsu _ ih =>
    obtain ⟨a, ha⟩ := hsu
    have hm := h.2 s a u hs ha
    have hu := Reach.step hs ha
    cases hg : g a with
    | none =>
      rw [hg] at hm
      rw [← show f u = f s from hm]
      exact ih hu
    | some b =>
      rw [hg] at hm
      exact .cons hi ⟨b, hm⟩ (ih hu)

/-- **`precedes` transfer** (D19). If no finite trace of `H` whose states all fail `A` ends in a
state of `B`, then no finite trace of `L` whose states all fail `A ∘ f` ends in a state of
`B ∘ f`: the image of such a trace of `L` is one of `H`, its stutters removed (R4). -/
theorem precedes_map (h : RefinesReach L H f g) {A B : σH → Prop}
    (hH : ∀ x₀ x, H.init x₀ → H.PathWithin (fun y => ¬ A y) x₀ x → ¬ B x)
    {s₀ s : σL} (h0 : L.init s₀) (p : L.PathWithin (fun y => ¬ A (f y)) s₀ s) : ¬ B (f s) :=
  hH _ _ (h.1 _ h0) (pathWithin_map h (.init h0) p)

/-! ## Finite traces -/

/-- `Trace M s as t`: from `s`, steps by the labels `as`, in order, lead to `t`. -/
inductive Trace {σ : Type y} {α : Type z} (M : LTS σ α) : σ → List α → σ → Prop
  | nil {s} : Trace M s [] s
  | cons {s a u as t} : M.step s a u → Trace M u as t → Trace M s (a :: as) t

/-- **Traces.** A trace of `L` from a reachable state maps to a trace of `H` between the
images of its ends, by the labels `g` gives, the stutters removed. -/
theorem trace_map (h : RefinesReach L H f g) {s t : σL} {as : List αL} (hs : L.Reach s)
    (ht : Trace L s as t) : Trace H (f s) (as.filterMap g) (f t) := by
  induction ht with
  | nil => exact Trace.nil
  | @cons s a u as t hst _ ih =>
    have hm := h.2 s a u hs hst
    have ih' := ih (Reach.step hs hst)
    cases hg : g a with
    | none =>
      rw [hg] at hm
      simp only [List.filterMap_cons, hg]
      rw [← show f u = f s from hm]
      exact ih'
    | some b =>
      rw [hg] at hm
      simp only [List.filterMap_cons, hg]
      exact Trace.cons hm ih'

/-- **Traces from the start.** A trace of `L` from an initial state maps to a trace of `H` from
an initial state. -/
theorem trace_map_init (h : RefinesReach L H f g) {s t : σL} {as : List αL} (hs : L.init s)
    (ht : Trace L s as t) : H.init (f s) ∧ Trace H (f s) (as.filterMap g) (f t) :=
  ⟨h.1 s hs, trace_map h (Reach.init hs) ht⟩

/-! ## The local check -/

/-- **Local check.** If an invariant `I` of `L` holds on `L`'s initial states and is kept by
`L`'s steps, and the step condition holds of every step from an `I`-state, `L` refines `H`
on its reachable states. -/
theorem refinesReach_of_inv {I : σL → Prop} (hinit : ∀ s, L.init s → H.init (f s))
    (hI0 : ∀ s, L.init s → I s) (hI : ∀ s a t, I s → L.step s a t → I t)
    (hstep : ∀ s a t, I s → L.step s a t → StepOpt H (f s) (g a) (f t)) :
    RefinesReach L H f g := by
  have hreach : ∀ s, L.Reach s → I s := by
    intro s hs
    induction hs with
    | init h0 => exact hI0 _ h0
    | step _ hst ih => exact hI _ _ _ ih hst
  exact ⟨hinit, fun s a t hs hst => hstep s a t (hreach s hs) hst⟩

/-- The local check is complete: `RefinesReach` holds iff some inductive invariant carries the
step condition. `L.Reach` itself is one, which is what a search of `L` checks. -/
theorem refinesReach_iff_inv :
    RefinesReach L H f g ↔
      (∀ s, L.init s → H.init (f s)) ∧
        ∃ I : σL → Prop, (∀ s, L.init s → I s) ∧ (∀ s a t, I s → L.step s a t → I t) ∧
          ∀ s a t, I s → L.step s a t → StepOpt H (f s) (g a) (f t) := by
  constructor
  · intro h
    exact ⟨h.1, L.Reach, fun _ h0 => Reach.init h0, fun _ _ _ hs hst => Reach.step hs hst, h.2⟩
  · rintro ⟨hinit, I, hI0, hI, hstep⟩
    exact refinesReach_of_inv hinit hI0 hI hstep

/-- An inductive invariant holds on every reachable state: `Reach(L) ⊆ I`. -/
theorem reach_of_inv {I : σL → Prop} (hI0 : ∀ s, L.init s → I s)
    (hI : ∀ s a t, I s → L.step s a t → I t) : L.Holds I := by
  intro s hs
  induction hs with
  | init h0 => exact hI0 _ h0
  | step _ hst ih => exact hI _ _ _ ih hst

/-- **Safety transfer through an invariant (R6, then R2).** With the local check of R6 on an
inductive invariant `I`, a state predicate that holds on `Reach(H)` holds, read through `f`, on
`Reach(L)`: `I ⊇ Reach(L)` is all the transfer needs of `I`. -/
theorem holds_of_inv {I : σL → Prop} (hinit : ∀ s, L.init s → H.init (f s))
    (hI0 : ∀ s, L.init s → I s) (hI : ∀ s a t, I s → L.step s a t → I t)
    (hstep : ∀ s a t, I s → L.step s a t → StepOpt H (f s) (g a) (f t))
    {P : σH → Prop} (hP : H.Holds P) : L.Holds (fun s => P (f s)) :=
  holds_map (refinesReach_of_inv hinit hI0 hI hstep) hP

end Refine

/-- **At every bound.** For two families of systems indexed by a bound `b` (a number of rows
per entity, an Int range), a refinement at each bound and a state predicate of `H` that holds
at each bound give the predicate, read through the map, on the reachable states of `L` at each
bound. This is how a refinement proved for any number of rows (Theorem R6 with an invariant,
by z3) and a rule of `H` proved for any number of rows compose: R2 at every bound, with no
bound shared between the two proofs but the one both hold at. -/
theorem holds_map_family {B : Type u} {σL : B → Type v} {αL : Type w} {σH : B → Type x}
    {αH : Type y} {L : ∀ b, LTS (σL b) αL} {H : ∀ b, LTS (σH b) αH} {f : ∀ b, σL b → σH b}
    {g : αL → Option αH} (h : ∀ b, RefinesReach (L b) (H b) (f b) g)
    {P : ∀ b, σH b → Prop} (hP : ∀ b, (H b).Holds (P b)) :
    ∀ b, (L b).Holds (fun s => P b (f b s)) :=
  fun b => holds_map (h b) (hP b)

/-! ## Transitivity -/

section Trans

variable {σL : Type u} {αL : Type v} {σM : Type w} {αM : Type x} {σH : Type y} {αH : Type z}
variable {L : LTS σL αL} {M : LTS σM αM} {H : LTS σH αH}
variable {f : σL → σM} {g : αL → Option αM} {f' : σM → σH} {g' : αM → Option αH}

theorem stepOpt_comp {s t : σL} {a : αL}
    (h1 : StepOpt M (f s) (g a) (f t)) (h2 : ∀ b, g a = some b → StepOpt H (f' (f s)) (g' b) (f' (f t))) :
    StepOpt H (f' (f s)) ((g a).bind g') (f' (f t)) := by
  cases hg : g a with
  | none =>
    rw [hg] at h1
    show f' (f t) = f' (f s)
    rw [show f t = f s from h1]
  | some b => exact h2 b hg

/-- **Transitivity.** Refinements compose: the state maps by composition, the label maps by
`Option.bind`, so a stutter of either level is a stutter of the composite. -/
theorem Refines.trans (h1 : Refines L M f g) (h2 : Refines M H f' g') :
    Refines L H (fun s => f' (f s)) (fun a => (g a).bind g') := by
  refine ⟨fun s hs => h2.1 _ (h1.1 s hs), fun s a t hst => ?_⟩
  have hm := h1.2 s a t hst
  refine stepOpt_comp hm fun b hb => ?_
  rw [hb] at hm
  exact h2.2 _ _ _ hm

/-- **Transitivity** on reachable states. -/
theorem RefinesReach.trans (h1 : RefinesReach L M f g) (h2 : RefinesReach M H f' g') :
    RefinesReach L H (fun s => f' (f s)) (fun a => (g a).bind g') := by
  refine ⟨fun s hs => h2.1 _ (h1.1 s hs), fun s a t hs hst => ?_⟩
  have hm := h1.2 s a t hs hst
  refine stepOpt_comp hm fun b hb => ?_
  rw [hb] at hm
  exact h2.2 _ _ _ (reach_map h1 hs) hm

end Trans

/-! ## Runs and progress

A `Run` labels each index with a step or a stutter, so it tells a self-loop step from a
stutter, which a `Behaviour` (a sequence of states) cannot. A run *progresses* when infinitely
many indices are steps. -/

section Runs

variable {σ : Type u} {α : Type v}

/-- A run of `M`: an initial state, then at each index a step by `ℓ n`, or a stutter when
`ℓ n = none`. -/
def Run (M : LTS σ α) (ρ : Nat → σ) (ℓ : Nat → Option α) : Prop :=
  M.init (ρ 0) ∧ ∀ n, StepOpt M (ρ n) (ℓ n) (ρ (n + 1))

/-- Infinitely many indices are steps. -/
def Progress (ℓ : Nat → Option α) : Prop := InfOften (fun n => ℓ n ≠ none)

variable {M : LTS σ α} {ρ : Nat → σ} {ℓ : Nat → Option α}

theorem Run.reach (h : Run M ρ ℓ) : ∀ n, M.Reach (ρ n) := by
  intro n
  induction n with
  | zero => exact Reach.init h.1
  | succ n ih => exact stepOpt_reach ih (h.2 n)

/-- A run is a behaviour, forgetting the labels. -/
theorem Run.behaviour (h : Run M ρ ℓ) : M.Behaviour ρ := by
  refine ⟨h.1, fun n => ?_⟩
  have hs := h.2 n
  cases hl : ℓ n with
  | none => rw [hl] at hs; exact Or.inl hs
  | some a => rw [hl] at hs; exact Or.inr ⟨a, hs⟩

/-- A behaviour has labels that make it a run, with a step at every index where it changes
state. -/
theorem run_of_behaviour (h : M.Behaviour ρ) :
    ∃ ℓ : Nat → Option α, Run M ρ ℓ ∧ ∀ n, ρ (n + 1) ≠ ρ n → ℓ n ≠ none := by
  have hex : ∀ n, ∃ o : Option α,
      StepOpt M (ρ n) o (ρ (n + 1)) ∧ (ρ (n + 1) ≠ ρ n → o ≠ none) := by
    intro n
    rcases h.2 n with he | ⟨a, ha⟩
    · exact ⟨none, he, fun hne => absurd he hne⟩
    · exact ⟨some a, ha, fun _ hn => by cases hn⟩
  exact ⟨fun n => Classical.choose (hex n),
    ⟨h.1, fun n => (Classical.choose_spec (hex n)).1⟩,
    fun n => (Classical.choose_spec (hex n)).2⟩

/-- Across indices whose labels are all `none`, a run stays put. -/
theorem Run.const (h : Run M ρ ℓ) {a b : Nat} (hn : ∀ j, a ≤ j → j < b → ℓ j = none) :
    ∀ j, a ≤ j → j ≤ b → ρ j = ρ a := by
  intro j
  induction j with
  | zero => intro ha _; rw [show a = 0 by omega]
  | succ j ih =>
    intro ha hb
    by_cases haj : a ≤ j
    · have hs := h.2 j
      rw [hn j haj (by omega)] at hs
      rw [show ρ (j + 1) = ρ j from hs]
      exact ih haj (by omega)
    · rw [show a = j + 1 by omega]

/-! ### Removing the stutters -/

/-- The first index in `[n, n + k]` whose label is a step, searching up; `n + k` if none
before it is. -/
def firstSome (ℓ : Nat → Option α) (n : Nat) : Nat → Nat
  | 0 => n
  | k + 1 =>
    match ℓ n with
    | some _ => n
    | none => firstSome ℓ (n + 1) k

theorem firstSome_spec (ℓ : Nat → Option α) :
    ∀ k n, ℓ (n + k) ≠ none →
      n ≤ firstSome ℓ n k ∧ ℓ (firstSome ℓ n k) ≠ none ∧
        ∀ j, n ≤ j → j < firstSome ℓ n k → ℓ j = none := by
  intro k
  induction k with
  | zero =>
    intro n hn
    exact ⟨Nat.le_refl _, hn, fun j h1 h2 => absurd h2 (by simp [firstSome]; omega)⟩
  | succ k ih =>
    intro n hn
    cases hl : ℓ n with
    | some b =>
      have he : firstSome ℓ n (k + 1) = n := by simp [firstSome, hl]
      rw [he]
      exact ⟨Nat.le_refl _, by rw [hl]; simp, fun j h1 h2 => absurd h2 (by omega)⟩
    | none =>
      have he : firstSome ℓ n (k + 1) = firstSome ℓ (n + 1) k := by simp [firstSome, hl]
      rw [he]
      obtain ⟨h1, h2, h3⟩ := ih (n + 1) (by rw [show n + 1 + k = n + (k + 1) by omega]; exact hn)
      refine ⟨by omega, h2, fun j hj hjr => ?_⟩
      by_cases hjn : j = n
      · rw [hjn]; exact hl
      · exact h3 j (by omega) hjr

/-- The first step index from `n` on, given that one exists past every index. -/
noncomputable def nextSome (hp : Progress ℓ) (n : Nat) : Nat :=
  firstSome ℓ n (Classical.choose (hp n) - n)

theorem nextSome_spec (hp : Progress ℓ) (n : Nat) :
    n ≤ nextSome hp n ∧ ℓ (nextSome hp n) ≠ none ∧
      ∀ j, n ≤ j → j < nextSome hp n → ℓ j = none := by
  obtain ⟨h1, h2⟩ := Classical.choose_spec (hp n)
  exact firstSome_spec ℓ _ n (by rw [show n + (Classical.choose (hp n) - n) =
    Classical.choose (hp n) by omega]; exact h2)

/-- The `k`-th step index of a progressing run. -/
noncomputable def stepIdx (hp : Progress ℓ) : Nat → Nat
  | 0 => nextSome hp 0
  | k + 1 => nextSome hp (stepIdx hp k + 1)

/-- Where the search for the `k`-th step index starts. -/
noncomputable def segStart (hp : Progress ℓ) : Nat → Nat
  | 0 => 0
  | k + 1 => stepIdx hp k + 1

theorem stepIdx_eq (hp : Progress ℓ) (k : Nat) : stepIdx hp k = nextSome hp (segStart hp k) := by
  cases k <;> rfl

theorem stepIdx_mono (hp : Progress ℓ) {k k' : Nat} (h : k ≤ k') :
    stepIdx hp k ≤ stepIdx hp k' := by
  induction k' with
  | zero => rw [show k = 0 by omega]; exact Nat.le_refl _
  | succ k' ih =>
    by_cases hk : k = k' + 1
    · rw [hk]; exact Nat.le_refl _
    · have h1 := ih (by omega)
      have h2 := (nextSome_spec hp (stepIdx hp k' + 1)).1
      show stepIdx hp k ≤ nextSome hp (stepIdx hp k' + 1)
      omega

/-- The segments `[segStart k, stepIdx k]` cover every index. -/
theorem seg_cover (hp : Progress ℓ) : ∀ i, ∃ k, segStart hp k ≤ i ∧ i ≤ stepIdx hp k := by
  intro i
  induction i with
  | zero => exact ⟨0, Nat.le_refl _, Nat.zero_le _⟩
  | succ i ih =>
    obtain ⟨k, h1, h2⟩ := ih
    by_cases hi : i + 1 ≤ stepIdx hp k
    · exact ⟨k, by omega, hi⟩
    · refine ⟨k + 1, show stepIdx hp k + 1 ≤ i + 1 by omega, ?_⟩
      have := (nextSome_spec hp (stepIdx hp k + 1)).1
      show i + 1 ≤ nextSome hp (stepIdx hp k + 1)
      omega

/-- A run is constant on each segment. -/
theorem Run.seg_const (h : Run M ρ ℓ) (hp : Progress ℓ) (k : Nat) :
    ∀ j, segStart hp k ≤ j → j ≤ stepIdx hp k → ρ j = ρ (segStart hp k) := by
  rw [stepIdx_eq]
  exact h.const (nextSome_spec hp (segStart hp k)).2.2

/-- **Removing the stutters.** A progressing run has a run with a step at every index that
visits the same states in the same order: the image of every index is a state of the run, and
every suffix of the run maps onto a suffix of it. -/
theorem compress (h : Run M ρ ℓ) (hp : Progress ℓ) :
    ∃ ρ' ℓ', Run M ρ' ℓ' ∧ (∀ k, ℓ' k ≠ none) ∧
      ∀ i, ∃ k, ρ' k = ρ i ∧ ∀ k', k ≤ k' → ∃ j, i ≤ j ∧ ρ' k' = ρ j := by
  refine ⟨fun k => ρ (stepIdx hp k), fun k => ℓ (stepIdx hp k), ⟨?_, fun k => ?_⟩, fun k => ?_,
    fun i => ?_⟩
  · have := h.seg_const hp 0 (stepIdx hp 0) (Nat.zero_le _) (Nat.le_refl _)
    show M.init (ρ (stepIdx hp 0))
    rw [this]; exact h.1
  · show StepOpt M (ρ (stepIdx hp k)) (ℓ (stepIdx hp k)) (ρ (stepIdx hp (k + 1)))
    have hs := h.2 (stepIdx hp k)
    have hc := h.seg_const hp (k + 1) (stepIdx hp (k + 1)) ?_ (Nat.le_refl _)
    · rw [hc]; exact hs
    · rw [stepIdx_eq]; exact (nextSome_spec hp _).1
  · show ℓ (stepIdx hp k) ≠ none
    rw [stepIdx_eq]; exact (nextSome_spec hp _).2.1
  · obtain ⟨k, h1, h2⟩ := seg_cover hp i
    refine ⟨k, ?_, fun k' hk' => ⟨stepIdx hp k', ?_, rfl⟩⟩
    · show ρ (stepIdx hp k) = ρ i
      rw [h.seg_const hp k i h1 h2, h.seg_const hp k _ (by
        rw [stepIdx_eq]; exact (nextSome_spec hp _).1) (Nat.le_refl _)]
    · exact Nat.le_trans h2 (stepIdx_mono hp hk')

/-- A leads-to violation of a progressing run is one of its stutter-free run. -/
theorem violates_compress {ρ' : Nat → σ}
    (hcov : ∀ i, ∃ k, ρ' k = ρ i ∧ ∀ k', k ≤ k' → ∃ j, i ≤ j ∧ ρ' k' = ρ j)
    {p q : σ → Prop} (hv : Violates p q ρ) : Violates p q ρ' := by
  obtain ⟨i, hpi, hqi⟩ := hv
  obtain ⟨k, hk, hsuf⟩ := hcov i
  refine ⟨k, hk ▸ hpi, fun k' hk' => ?_⟩
  obtain ⟨j, hij, hj⟩ := hsuf k' hk'
  rw [hj]
  exact hqi j hij

end Runs

/-! ## Behaviours, the variant, and liveness -/

/-- A sequence of naturals that never rises from `N` on cannot fall infinitely often. -/
theorem no_descent {u : Nat → Nat} {N : Nat} (hle : ∀ m, N ≤ m → u (m + 1) ≤ u m)
    (hlt : ∀ n, ∃ m, n ≤ m ∧ u (m + 1) < u m) : False := by
  have mono : ∀ n k, N ≤ n → u (n + k) ≤ u n := by
    intro n k hn
    induction k with
    | zero => exact Nat.le_refl _
    | succ k ih => exact Nat.le_trans (hle (n + k) (by omega)) ih
  have key : ∀ c n, N ≤ n → u n ≤ c → False := by
    intro c
    induction c with
    | zero =>
      intro n hn hc
      obtain ⟨m, hnm, hm⟩ := hlt n
      have := mono n (m - n) hn
      rw [show n + (m - n) = m by omega] at this
      omega
    | succ c ih =>
      intro n hn hc
      obtain ⟨m, hnm, hm⟩ := hlt n
      have := mono n (m - n) hn
      rw [show n + (m - n) = m by omega] at this
      exact ih (m + 1) (by omega) (by omega)
  exact key (u N) N (Nat.le_refl _) (Nat.le_refl _)

section Live

variable {σL : Type u} {αL : Type v} {σH : Type w} {αH : Type x}
variable {L : LTS σL αL} {H : LTS σH αH} {f : σL → σH} {g : αL → Option αH}

/-- **Behaviours.** The image of a behaviour of `L` is a behaviour of `H`. -/
theorem behaviour_map (h : RefinesReach L H f g) {ρ : Nat → σL} (hb : L.Behaviour ρ) :
    H.Behaviour (fun n => f (ρ n)) := by
  refine ⟨h.1 _ hb.1, fun n => ?_⟩
  rcases hb.2 n with he | ⟨a, ha⟩
  · exact Or.inl (by show f (ρ (n + 1)) = f (ρ n); rw [he])
  · have hm := h.2 _ _ _ (hb.reach n) ha
    cases hg : g a with
    | none => rw [hg] at hm; exact Or.inl hm
    | some b => rw [hg] at hm; exact Or.inr ⟨b, hm⟩

/-- **Runs.** The image of a run of `L`, labelled by `g`, is a run of `H`. -/
theorem run_map (h : RefinesReach L H f g) {ρ : Nat → σL} {ℓ : Nat → Option αL}
    (hr : Run L ρ ℓ) : Run H (fun n => f (ρ n)) (fun n => (ℓ n).bind g) := by
  refine ⟨h.1 _ hr.1, fun n => ?_⟩
  show StepOpt H (f (ρ n)) ((ℓ n).bind g) (f (ρ (n + 1)))
  have hs := hr.2 n
  cases hl : ℓ n with
  | none =>
    rw [hl] at hs
    show f (ρ (n + 1)) = f (ρ n)
    rw [show ρ (n + 1) = ρ n from hs]
  | some a =>
    rw [hl] at hs
    exact h.2 _ _ _ (hr.reach n) hs

/-- `v` falls on every step of `L` from a reachable state that `g` maps to a stutter. -/
def Variant (L : LTS σL αL) (g : αL → Option αH) (v : σL → Nat) : Prop :=
  ∀ s a t, L.Reach s → L.step s a t → g a = none → v t < v s

/-- **Progress.** Under a variant, the image of a progressing run of `L` progresses: `L` has
no run that, from some index on, takes only steps `g` maps to stutters. -/
theorem progress_map {v : σL → Nat} (hv : Variant L g v) {ρ : Nat → σL} {ℓ : Nat → Option αL}
    (hr : Run L ρ ℓ) (hp : Progress ℓ) : Progress (fun n => (ℓ n).bind g) := by
  refine Classical.byContradiction fun hc => ?_
  obtain ⟨N, hN⟩ := not_infOften hc
  have hnone : ∀ m, N ≤ m → (ℓ m).bind g = none := fun m hm =>
    Classical.byContradiction (hN m hm)
  apply no_descent (u := fun n => v (ρ n)) (N := N)
  · intro m hm
    have hs := hr.2 m
    have hb := hnone m hm
    cases hl : ℓ m with
    | none =>
      rw [hl] at hs
      show v (ρ (m + 1)) ≤ v (ρ m)
      rw [show ρ (m + 1) = ρ m from hs]
      exact Nat.le_refl _
    | some a =>
      rw [hl] at hs hb
      exact Nat.le_of_lt (hv _ _ _ (hr.reach m) hs hb)
  · intro n
    obtain ⟨m, hnm, hm⟩ := hp (max n N)
    refine ⟨m, by omega, ?_⟩
    have hs := hr.2 m
    have hb := hnone m (by omega)
    cases hl : ℓ m with
    | none => exact absurd hl hm
    | some a =>
      rw [hl] at hs hb
      exact hv _ _ _ (hr.reach m) hs hb

/-- **Infinite behaviours.** Under a variant, every run of `L` that takes infinitely many
steps maps to a run of `H` that takes a step at every index and visits the images of `L`'s
states in order. -/
theorem infinite_map {v : σL → Nat} (h : RefinesReach L H f g) (hv : Variant L g v)
    {ρ : Nat → σL} {ℓ : Nat → Option αL} (hr : Run L ρ ℓ) (hp : Progress ℓ) :
    ∃ ρ' ℓ', Run H ρ' ℓ' ∧ (∀ k, ℓ' k ≠ none) ∧
      ∀ i, ∃ k, ρ' k = f (ρ i) ∧ ∀ k', k ≤ k' → ∃ j, i ≤ j ∧ ρ' k' = f (ρ j) :=
  compress (run_map h hr) (progress_map hv hr hp)

/-- **Leads-to transfer.** Under a variant, if every run of `H` with a step at every index
satisfies `□(p → ◇q)`, so does the image of every progressing run of `L`: `L` satisfies
`□(p ∘ f → ◇(q ∘ f))` on those runs. -/
theorem leadsTo_map {v : σL → Nat} (h : RefinesReach L H f g) (hv : Variant L g v)
    {p q : σH → Prop}
    (hH : ∀ ρ ℓ, Run H ρ ℓ → (∀ n, ℓ n ≠ none) → ¬ Violates p q ρ)
    {ρ : Nat → σL} {ℓ : Nat → Option αL} (hr : Run L ρ ℓ) (hp : Progress ℓ) :
    ¬ Violates (fun s => p (f s)) (fun s => q (f s)) ρ := by
  intro hviol
  obtain ⟨ρ', ℓ', hr', hall, hcov⟩ := infinite_map h hv hr hp
  exact hH ρ' ℓ' hr' hall (violates_compress (ρ := fun n => f (ρ n)) hcov hviol)

/-- **Liveness transfer, with the fairness carried by hand.** If the image of every behaviour
of `L` that meets `fairL` meets `fairH`, a liveness verdict of `H` under `fairH` gives the
same verdict of `L` under `fairL` over the image. -/
theorem liveHolds_map (h : RefinesReach L H f g) {fairL : (Nat → σL) → Prop}
    {fairH : (Nat → σH) → Prop} (hfair : ∀ ρ, L.Behaviour ρ → fairL ρ → fairH (fun n => f (ρ n)))
    {p q : σH → Prop} (hH : H.LiveHolds fairH p q) :
    L.LiveHolds fairL (fun s => p (f s)) (fun s => q (f s)) :=
  fun ρ hb hf => hH _ (behaviour_map h hb) (hfair ρ hb hf)

/-- No reachable step of `M` is a self-loop. -/
def NoSelfLoop {σ : Type y} {α : Type z} (M : LTS σ α) : Prop :=
  ∀ s b t, M.Reach s → M.step s b t → t ≠ s

/-- **`WF_vars(Next)` of the image.** Under a variant, and when `H` has no self-loops, the
image of a behaviour of `L` that changes state infinitely often meets `WF_vars(Next)` of `H`:
it changes state infinitely often. -/
theorem wfNext_map {v : σL → Nat} (h : RefinesReach L H f g) (hv : Variant L g v)
    (hloop : NoSelfLoop H) {ρ : Nat → σL} (hb : L.Behaviour ρ)
    (hch : InfOften (fun n => ρ (n + 1) ≠ ρ n)) : H.WFNext (fun n => f (ρ n)) := by
  intro _ n
  obtain ⟨ℓ, hr, hne⟩ := run_of_behaviour hb
  have hp : Progress ℓ := fun n => by
    obtain ⟨m, hm, hc⟩ := hch n
    exact ⟨m, hm, hne m hc⟩
  obtain ⟨m, hm, hsome⟩ := progress_map hv hr hp n
  refine ⟨m, hm, ?_⟩
  have hs : StepOpt H (f (ρ m)) ((ℓ m).bind g) (f (ρ (m + 1))) := (run_map h hr).2 m
  show f (ρ (m + 1)) ≠ f (ρ m)
  cases hl : (ℓ m).bind g with
  | none => exact absurd hl hsome
  | some b =>
    rw [hl] at hs
    exact hloop _ _ _ (reach_map h (hr.reach m)) hs

/-- **Leads-to transfer under `WF_vars(Next)`.** Under a variant, and when `H` has no
self-loops, a leads-to verdict of `H` under `WF_vars(Next)` holds of the image of every
behaviour of `L` that changes state infinitely often. -/
theorem leadsTo_map_wf {v : σL → Nat} (h : RefinesReach L H f g) (hv : Variant L g v)
    (hloop : NoSelfLoop H) {p q : σH → Prop} (hH : H.LiveHolds H.WFNext p q) :
    L.LiveHolds (fun ρ => InfOften (fun n => ρ (n + 1) ≠ ρ n))
      (fun s => p (f s)) (fun s => q (f s)) :=
  liveHolds_map h (fun _ hb hch => wfNext_map h hv hloop hb hch) hH

/-- **Leads-to transfer, `WF_vars(Next)` on both sides.** Add to `leadsTo_map_wf` that `L`
deadlocks only where `H` does: from a reachable state of `L` whose image can move in `H`, `L`
can move. Then a leads-to verdict of `H` under `WF_vars(Next)` holds of `L` under its own
`WF_vars(Next)`. A behaviour of `L` that changes state infinitely often is
`leadsTo_map_wf`'s case; one that stops does so at a state `L` cannot leave, whose image `H`
cannot leave either, so its image meets `WF_vars(Next)` of `H` too. -/
theorem leadsTo_map_wfNext {v : σL → Nat} (h : RefinesReach L H f g) (hv : Variant L g v)
    (hloop : NoSelfLoop H) (hdead : ∀ s, L.Reach s → H.Moves (f s) → L.Moves s)
    {p q : σH → Prop} (hH : H.LiveHolds H.WFNext p q) :
    L.LiveHolds L.WFNext (fun s => p (f s)) (fun s => q (f s)) := by
  refine liveHolds_map h (fun ρ hb hwf => ?_) hH
  by_cases hch : InfOften (fun n => ρ (n + 1) ≠ ρ n)
  · exact wfNext_map h hv hloop hb hch
  · obtain ⟨n, hn⟩ := not_infOften hch
    have hc := const_of_stutter (fun m hm => Classical.byContradiction (hn m hm))
    have hstop : ¬ L.Moves (ρ n) := (L.wfNext_iff ρ).mp hwf n (ρ n) hc
    refine (H.wfNext_iff _).mpr fun n' q' hq hmv => ?_
    have hq' : q' = f (ρ n) := by
      rw [← hq (max n n') (by omega), hc (max n n') (by omega)]
    rw [hq'] at hmv
    exact hstop (hdead _ (hb.reach n) hmv)

/-! ### The side conditions on the changing steps

`Behaviour` reads a step that changes nothing as a stutter, so the conditions `wfNext_map` and
`leadsTo_map_wfNext` need only be asked of the steps of `L` that change its state: a variant
that falls on those of them `g` maps to a stutter (`VariantCh`), and a step `g` maps to a step
of `H` that changes the image (`ImageMoves`). Both are weaker than `Variant` and
`NoSelfLoop H` (`Variant.ch`, `imageMoves_of_noSelfLoop`), and both are read on `L` alone, so
a search of `L` decides them. -/

/-- `v` falls on every step of `L` from a reachable state that changes the state and that `g`
maps to a stutter. -/
def VariantCh (L : LTS σL αL) (g : αL → Option αH) (v : σL → Nat) : Prop :=
  ∀ s a t, L.Reach s → L.step s a t → t ≠ s → g a = none → v t < v s

theorem Variant.ch {v : σL → Nat} (hv : Variant L g v) : VariantCh L g v :=
  fun s a t hs hst _ hg => hv s a t hs hst hg

/-- Every step of `L` from a reachable state that changes the state and that `g` maps to a step
of `H` changes the image. -/
def ImageMoves (L : LTS σL αL) (f : σL → σH) (g : αL → Option αH) : Prop :=
  ∀ s a t b, L.Reach s → L.step s a t → t ≠ s → g a = some b → f t ≠ f s

/-- With no self-loop in `H`, every mapped step of `L` changes the image. -/
theorem imageMoves_of_noSelfLoop (h : RefinesReach L H f g) (hloop : NoSelfLoop H) :
    ImageMoves L f g := by
  intro s a t b hs hst _ hg
  have hm := h.2 s a t hs hst
  rw [hg] at hm
  exact hloop _ _ _ (reach_map h hs) hm

/-- **Changes of the image.** Under `VariantCh` and `ImageMoves`, the image of a behaviour of
`L` that changes state infinitely often changes state infinitely often. From some index on the
image would stand still, so every change of `L`'s state from there is a step `g` maps to a
stutter, on which `v` falls, and `v` never rises: `no_descent`. -/
theorem changes_map {v : σL → Nat} (hv : VariantCh L g v) (hmv : ImageMoves L f g)
    {ρ : Nat → σL} (hb : L.Behaviour ρ) (hch : InfOften (fun n => ρ (n + 1) ≠ ρ n)) :
    InfOften (fun n => f (ρ (n + 1)) ≠ f (ρ n)) := by
  refine Classical.byContradiction fun hc => ?_
  obtain ⟨N, hN⟩ := not_infOften hc
  have hsame : ∀ m, N ≤ m → f (ρ (m + 1)) = f (ρ m) := fun m hm =>
    Classical.byContradiction (hN m hm)
  have hfall : ∀ m, N ≤ m → ρ (m + 1) ≠ ρ m → v (ρ (m + 1)) < v (ρ m) := by
    intro m hm hne
    rcases hb.2 m with he | ⟨a, ha⟩
    · exact absurd he hne
    · cases hg : g a with
      | none => exact hv _ _ _ (hb.reach m) ha hne hg
      | some b => exact absurd (hsame m hm) (hmv _ _ _ b (hb.reach m) ha hne hg)
  apply no_descent (u := fun n => v (ρ n)) (N := N)
  · intro m hm
    by_cases hne : ρ (m + 1) = ρ m
    · show v (ρ (m + 1)) ≤ v (ρ m)
      rw [hne]
      exact Nat.le_refl _
    · exact Nat.le_of_lt (hfall m hm hne)
  · intro n
    obtain ⟨m, hnm, hm⟩ := hch (max n N)
    exact ⟨m, by omega, hfall m (by omega) hm⟩

/-- `wfNext_map` under the side conditions on the changing steps. -/
theorem wfNext_map_ch {v : σL → Nat} (hv : VariantCh L g v) (hmv : ImageMoves L f g)
    {ρ : Nat → σL} (hb : L.Behaviour ρ) (hch : InfOften (fun n => ρ (n + 1) ≠ ρ n)) :
    H.WFNext (fun n => f (ρ n)) :=
  fun _ => changes_map hv hmv hb hch

/-- **Leads-to transfer to the behaviours that never stop (R14′).** Under `VariantCh` and
`ImageMoves`, a leads-to verdict of `H` under `WF_vars(Next)` holds of the image of every
behaviour of `L` that changes state infinitely often. -/
theorem leadsTo_map_ch {v : σL → Nat} (h : RefinesReach L H f g) (hv : VariantCh L g v)
    (hmv : ImageMoves L f g) {p q : σH → Prop} (hH : H.LiveHolds H.WFNext p q) :
    L.LiveHolds (fun ρ => InfOften (fun n => ρ (n + 1) ≠ ρ n))
      (fun s => p (f s)) (fun s => q (f s)) :=
  liveHolds_map h (fun _ hb hch => wfNext_map_ch hv hmv hb hch) hH

/-- **Leads-to transfer, `WF_vars(Next)` on both sides (R15′).** `leadsTo_map_wfNext` under
the side conditions on the changing steps: with `VariantCh`, `ImageMoves`, and `L` deadlocking
only where `H` does, a leads-to verdict of `H` under `WF_vars(Next)` holds of `L` under its own
`WF_vars(Next)`. -/
theorem leadsTo_map_wfNext_ch {v : σL → Nat} (h : RefinesReach L H f g)
    (hv : VariantCh L g v) (hmv : ImageMoves L f g)
    (hdead : ∀ s, L.Reach s → H.Moves (f s) → L.Moves s)
    {p q : σH → Prop} (hH : H.LiveHolds H.WFNext p q) :
    L.LiveHolds L.WFNext (fun s => p (f s)) (fun s => q (f s)) := by
  refine liveHolds_map h (fun ρ hb hwf => ?_) hH
  by_cases hch : InfOften (fun n => ρ (n + 1) ≠ ρ n)
  · exact wfNext_map_ch hv hmv hb hch
  · obtain ⟨n, hn⟩ := not_infOften hch
    have hc := const_of_stutter (fun m hm => Classical.byContradiction (hn m hm))
    have hstop : ¬ L.Moves (ρ n) := (L.wfNext_iff ρ).mp hwf n (ρ n) hc
    refine (H.wfNext_iff _).mpr fun n' q' hq hmv' => ?_
    have hq' : q' = f (ρ n) := by
      rw [← hq (max n n') (by omega), hc (max n n') (by omega)]
    rw [hq'] at hmv'
    exact hstop (hdead _ (hb.reach n) hmv')

end Live

end RdraIsh.Refinement
