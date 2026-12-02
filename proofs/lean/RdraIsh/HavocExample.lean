import RdraIsh.Havoc

/-!
# A concrete havoc split (Theorem A29), with a dropped variable

Three Boolean variables and three actions:

- `step` (the kept side) needs `i` and sets `k`;
- `arm` needs `d` and sets `i`;
- `prime` sets `d`.

The cut keeps `K = {k}`; `step` reads `i`, so the interface is `{i}`, and `d` is dropped. The
havoc system keeps `step` whole, and `arm` without its conjunct on `d` (`kept` holds the
conjuncts that read only `W`), so `arm` may run at any time there. `hyp` discharges
`HavocHyp`, so the hypotheses are jointly satisfiable. `holds` proves the rule `k → i` on the
havoc system by induction over its steps, and `cone_holds` reads it off for the cone through
`havoc_holds`, without an induction over the cone's own steps.
-/

namespace RdraIsh.ExampleHavoc

open RdraIsh.Act RdraIsh.LTS

inductive Var | k | i | d
  deriving DecidableEq

inductive Act | step | arm | prime
  deriving DecidableEq

def stepEff (σ : Var → Bool) : Var → Bool
  | .k => true
  | v => σ v

def armEff (σ : Var → Bool) : Var → Bool
  | .i => true
  | v => σ v

def primeEff (σ : Var → Bool) : Var → Bool
  | .d => true
  | v => σ v

def M : Model Var Unit Act Bool where
  vars := [.k, .i, .d]
  acts := [.step, .arm, .prime]
  vars_all v := by cases v <;> simp
  acts_all a := by cases a <;> simp
  own _ := none
  existences _ := []
  counted _ := false
  params _ := []
  guards
    | .step => [⟨[.i], fun _ σ => σ .i = true⟩]
    | .arm => [⟨[.d], fun _ σ => σ .d = true⟩]
    | .prime => []
  rd
    | .step => [.i]
    | .arm => [.d]
    | .prime => []
  wr
    | .step => [.k]
    | .arm => [.i]
    | .prime => [.d]
  eff
    | .step => fun _ => stepEff
    | .arm => fun _ => armEff
    | .prime => fun _ => primeEff
  init σ := ∀ v, σ v = false

def kv : Var → Bool
  | .k => true
  | _ => false

def iv : Var → Bool
  | .i => true
  | _ => false

def ka : Act → Bool
  | .step => true
  | _ => false

/-- The cut: `K = {k}`, the interface `{i}`, `step` on the kept side, and the conjuncts of a
dropped-side action that read only `W`. -/
def C : Cut Var Act Bool where
  kv := kv
  iv := iv
  ka := ka
  kept a g := g ∈ M.guards a ∧ ∀ v ∈ g.rd, (kv v || iv v) = true

def dflt : Var → Bool := fun _ => false

theorem local_ : Local M where
  conj_rd := by
    intro a g hg v hv
    cases a <;> simp [M] at hg <;> subst hg <;> simp at hv <;> subst hv <;> simp [M]
  conj_local := by
    intro a g hg b σ τ hag h
    cases a <;> simp [M] at hg <;> subst hg <;>
      simp only [Agree, List.mem_cons, List.mem_nil_iff, or_false, forall_eq] at hag
    · show τ .i = true
      rw [← hag]; exact h
    · show τ .d = true
      rw [← hag]; exact h
  eff_frame := by
    intro a b σ v hv
    cases a <;> cases v <;> simp [M] at hv ⊢ <;> rfl
  eff_local := by
    intro a b σ τ hag v hv
    cases a <;> cases v <;> simp [M] at hv ⊢ <;> rfl

theorem w_k : C.w .k = true := rfl
theorem w_i : C.w .i = true := rfl

theorem hyp : HavocHyp M C where
  local_ := local_
  k_rd a ha v hv := by
    cases a <;> simp [C, ka] at ha
    simp [M] at hv
    subst hv
    rfl
  k_wr a ha v hv := by
    cases a <;> simp [C, ka] at ha
    simp [M] at hv
    subst hv
    rfl
  kept_sub _ _ h := h.1
  kept_rd _ _ h v hv := h.2 v hv
  d_eff a ha b σ τ hag v hv := by
    cases a <;> simp [C, ka] at ha <;> cases v <;> simp [M, armEff, primeEff] <;>
      first | rfl | exact hag _ hv

/-- The rule `k → i`, over `W`. -/
def P (x : C.WV) : Prop := x ⟨.k, w_k⟩ = true → x ⟨.i, w_i⟩ = true

/-- The rule holds on the havoc system: `step` sets `k` only where `i` holds, nothing clears
`i`, and `arm`, which the havoc system runs without its conjunct on `d`, only sets `i`. -/
theorem holds : (havoc M C dflt).Holds P := by
  intro x hx
  induction hx with
  | init h =>
    obtain ⟨σ, hσ, rfl⟩ := h
    intro hk
    simp [Cut.proj, hσ .k] at hk
  | @step x l y _ hs ih =>
    obtain ⟨a, b⟩ := l
    rcases hs with ⟨hk, hg, rfl⟩ | ⟨hk, _, rfl⟩
    · cases a <;> simp [C, ka] at hk
      intro _
      have : C.ext dflt x .i = true :=
        hg ⟨[.i], fun _ σ => σ .i = true⟩ (by simp [M])
      simpa [Cut.proj, M, stepEff, Cut.ext, w_i] using this
    · cases a <;> simp [C, ka] at hk
      · intro _
        simp [Cut.proj, M, armEff]
      · intro hk'
        have hk2 : x ⟨.k, w_k⟩ = true := by
          simpa [Cut.proj, M, primeEff, Cut.ext, w_k] using hk'
        simpa [Cut.proj, M, primeEff, Cut.ext, w_i] using ih hk2

/-- The rule on the cone, through the projection theorem. -/
theorem cone_holds : M.lts.Holds (fun σ => σ .k = true → σ .i = true) := by
  have := havoc_holds (dflt := dflt) hyp P holds
  intro σ hσ
  exact this σ hσ

end RdraIsh.ExampleHavoc
