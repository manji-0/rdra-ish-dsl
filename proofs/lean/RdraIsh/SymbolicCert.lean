import RdraIsh.LTS

/-!
# The symbolic engine's certificate

docs/design/symbolic-engine.md, Soundness. Before the symbolic engine decides a cone from its
set `R`, it checks three things on the diagrams (`symbolic/certify.rs`):

1. every initial state is in `R`;
2. `R` is closed under the learned relation `L`: the image of `R` under every learned move
   lies in `R`;
3. every projection of `R` onto an action's read cells was asked of the move generator, and
   the two calls of each (two fills of the cells outside the projection) passed the
   two-fill check.

`covers` proves that a set meeting 1 and 2, on which the system's steps are the learned ones,
holds every reachable state. Only the inclusion of the steps in `L` is used (`covers_of_sub`).
`eq_reach_of_length` adds the count: a finite `R` no larger than the reachable set is the
reachable set. `eq_reach_of_least` gives the same equality without a count, for an `R` that is
the least set holding the initial states and closed under `L`, which saturation computes.

`step_iff_learned` proves why 3 makes the steps on `R` the learned ones. A state is a
valuation of cells. An action's moves from a state depend only on the state's values on the
action's read cells, and each move writes some cells and copies the rest (`Local`, the step
cache's key in the code). The learner calls the move generator on the projection filled once
from `f₁` and once from `f₂`, two valuations that differ on every cell with more than one
value, and decodes each move (`decode`): a read cell is written when its value changed; any
other cell is copied when each call left its fill's value there, and written otherwise.
Under `Local` the decoded move has the generator's effect on every state with that
projection (`decode_upd`), so the learned relation on `R` is the generator's.

The file does not read the Rust code, and it does not import the BFS closure proof.
-/

namespace RdraIsh

namespace SymCert

universe u v w x

section Reach

variable {σ : Type u} {α : Type v}

/-- The states `L` reaches from `M`'s initial states. -/
inductive LReach (M : LTS σ α) (L : σ → σ → Prop) : σ → Prop
  | init {s} : M.init s → LReach M L s
  | step {s t} : LReach M L s → L s t → LReach M L t

/-- A set that holds the initial states, is closed under `L`, and on which every step of `M` is
an `L` step holds every reachable state. -/
theorem covers_of_sub {M : LTS σ α} {R : σ → Prop} {L : σ → σ → Prop}
    (hinit : ∀ s, M.init s → R s)
    (hsub : ∀ s t, R s → M.Next s t → L s t)
    (hclosed : ∀ s t, R s → L s t → R t) :
    ∀ s, M.Reach s → R s := by
  intro s h
  induction h with
  | init hi => exact hinit _ hi
  | step _ hst ih => exact hclosed _ _ ih (hsub _ _ ih ⟨_, hst⟩)

/-- Conditions 1 and 2 of the certificate, with `M`'s steps on `R` equal to `L`'s: `R` holds
every reachable state. -/
theorem covers {M : LTS σ α} {R : σ → Prop} {L : σ → σ → Prop}
    (hinit : ∀ s, M.init s → R s)
    (heq : ∀ s t, R s → (M.Next s t ↔ L s t))
    (hclosed : ∀ s t, R s → L s t → R t) :
    ∀ s, M.Reach s → R s :=
  covers_of_sub hinit (fun s t hs => (heq s t hs).1) hclosed

/-- A list without repeats inside `r` is no longer than `r`, and shorter when `r` holds an
element it lacks. -/
theorem length_lt_of_sub [DecidableEq σ] :
    ∀ {q r : List σ} {y : σ}, q.Nodup → (∀ s, s ∈ q → s ∈ r) → y ∈ r → y ∉ q →
      q.length < r.length
  | [], _, _, _, _, hy, _ => List.length_pos_of_mem hy
  | a :: q, r, y, hn, hsub, hy, hyq => by
    have ⟨haq, hqn⟩ := List.nodup_cons.1 hn
    have ha : a ∈ r := hsub a (List.mem_cons_self ..)
    have hya : y ≠ a := fun h => hyq (h ▸ List.mem_cons_self ..)
    have hsub' : ∀ s, s ∈ q → s ∈ r.erase a := fun s hs =>
      (List.mem_erase_of_ne (fun h => haq (by rw [← h]; exact hs))).2 (hsub s (List.mem_cons_of_mem _ hs))
    have hy' : y ∈ r.erase a := (List.mem_erase_of_ne hya).2 hy
    have hyq' : y ∉ q := fun h => hyq (List.mem_cons_of_mem _ h)
    have ih := length_lt_of_sub hqn hsub' hy' hyq'
    rw [List.length_erase_of_mem ha] at ih
    have := List.length_pos_of_mem ha
    simp only [List.length_cons]
    omega

/-- The count: when the reachable states are the list `q` without repeats and `R` is the list
`r`, no longer than `q`, a certified `R` is the reachable set. -/
theorem eq_reach_of_length [DecidableEq σ] {M : LTS σ α} {R : σ → Prop} {L : σ → σ → Prop}
    (hinit : ∀ s, M.init s → R s)
    (heq : ∀ s t, R s → (M.Next s t ↔ L s t))
    (hclosed : ∀ s t, R s → L s t → R t)
    (r q : List σ) (hr : ∀ s, R s ↔ s ∈ r) (hq : ∀ s, M.Reach s ↔ s ∈ q) (hqn : q.Nodup)
    (hlen : r.length ≤ q.length) :
    ∀ s, R s ↔ M.Reach s := by
  have hcov := covers hinit heq hclosed
  intro s
  refine ⟨fun hs => ?_, hcov s⟩
  apply Classical.byContradiction
  intro hns
  have hlt := length_lt_of_sub (y := s) hqn
    (fun t ht => (hr t).1 (hcov t ((hq t).2 ht))) ((hr s).1 hs) (fun h => hns ((hq s).2 h))
  omega

/-- Without a count: an `R` that only holds states `L` reaches from the initial states, the
least set saturation computes, is the reachable set once it is certified. -/
theorem eq_reach_of_least {M : LTS σ α} {R : σ → Prop} {L : σ → σ → Prop}
    (hinit : ∀ s, M.init s → R s)
    (heq : ∀ s t, R s → (M.Next s t ↔ L s t))
    (hclosed : ∀ s t, R s → L s t → R t)
    (hleast : ∀ s, R s → LReach M L s) :
    ∀ s, R s ↔ M.Reach s := by
  intro s
  refine ⟨fun hs => ?_, covers hinit heq hclosed s⟩
  have hR : ∀ t, LReach M L t → R t := by
    intro t h
    induction h with
    | init hi => exact hinit _ hi
    | step _ hl ih => exact hclosed _ _ ih hl
  have : ∀ t, LReach M L t → M.Reach t := by
    intro t h
    induction h with
    | init hi => exact LTS.Reach.init hi
    | @step a b ha hl ih =>
      obtain ⟨act, hs⟩ := (heq a b (hR a ha)).2 hl
      exact LTS.Reach.step ih hs
  exact this s (hleast s hs)

end Reach

section Learn

variable {Cell : Type u} {Val : Type v} [DecidableEq Val] {α : Type w} {B : Type x}

/-- A move: per cell, the value it writes, or `none` for a cell it copies. -/
def upd (wr : Cell → Option Val) (s : Cell → Val) : Cell → Val := fun c => (wr c).getD (s c)

/-- The state the learner hands the move generator: the read cells from the projection `k`,
the others from the fill `f`. -/
def fill (rd : Cell → Prop) [DecidablePred rd] (f k : Cell → Val) : Cell → Val :=
  fun c => if rd c then k c else f c

/-- The move the learner reads off the successors `a` and `b` of the projection `k` filled from
`f₁` and from `f₂`: a read cell is written when it changed; another cell is copied when each
successor holds its fill's value there, and written otherwise. -/
def decode (rd : Cell → Prop) [DecidablePred rd] (k f₁ f₂ a b : Cell → Val) :
    Cell → Option Val := fun c =>
  if rd c then (if a c = k c then none else some (a c))
  else if a c = f₁ c ∧ b c = f₂ c then none else some (a c)

/-- The decoded move has the move's effect on every state `s` with the projection `k`, when
the fills differ on every cell where `s` could differ from them. -/
theorem decode_upd (rd : Cell → Prop) [DecidablePred rd] (k f₁ f₂ s : Cell → Val)
    (wr : Cell → Option Val)
    (hk : ∀ c, rd c → s c = k c) (hfill : ∀ c, f₁ c = f₂ c → s c = f₁ c) :
    upd (decode rd k f₁ f₂ (upd wr (fill rd f₁ k)) (upd wr (fill rd f₂ k))) s = upd wr s := by
  funext c
  simp only [upd, decode, fill]
  by_cases hr : rd c
  · simp only [hr, ite_true]
    cases hw : wr c with
    | none => simp [hk c hr]
    | some v =>
      by_cases hv : v = k c
      · simp [hv, hk c hr]
      · simp [hv]
  · simp only [hr, ite_false]
    cases hw : wr c with
    | none => simp
    | some v =>
      simp only [Option.getD_some]
      by_cases h : v = f₁ c ∧ v = f₂ c
      · rw [ite_eq_left h, Option.getD_none, hfill c (h.1.symm.trans h.2)]
        exact h.1.symm
      · rw [ite_eq_right h]
        rfl

/-- The system of a move generator `gen`: action `a` moves `s` by each move `gen a s` lists,
each with its binding. -/
def genLTS (init : (Cell → Val) → Prop) (gen : α → (Cell → Val) → List (B × (Cell → Option Val))) :
    LTS (Cell → Val) α where
  init := init
  step s a t := ∃ p ∈ gen a s, t = upd p.2 s

/-- What the learner learned of action `a` at the projection `k`: the moves of the two calls,
paired in order, each decoded. -/
def learned (rd : α → Cell → Prop) [∀ a, DecidablePred (rd a)]
    (gen : α → (Cell → Val) → List (B × (Cell → Option Val))) (f₁ f₂ : Cell → Val) (a : α)
    (k : Cell → Val) : List (B × (Cell → Option Val)) :=
  List.zipWith
    (fun p q => (p.1, decode (rd a) k f₁ f₂ (upd p.2 (fill (rd a) f₁ k)) (upd q.2 (fill (rd a) f₂ k))))
    (gen a (fill (rd a) f₁ k)) (gen a (fill (rd a) f₂ k))

/-- The learned relation: a state moves by a learned move of a projection asked of the
generator that it has. -/
def LStep (rd : α → Cell → Prop) [∀ a, DecidablePred (rd a)]
    (gen : α → (Cell → Val) → List (B × (Cell → Option Val))) (f₁ f₂ : Cell → Val)
    (asked : α → (Cell → Val) → Prop) (s t : Cell → Val) : Prop :=
  ∃ a k, asked a k ∧ (∀ c, rd a c → s c = k c) ∧ ∃ p ∈ learned rd gen f₁ f₂ a k, t = upd p.2 s

/-- `Local`: an action's moves from a state depend only on its values on the read cells. -/
def Local (rd : α → Cell → Prop) (gen : α → (Cell → Val) → List (B × (Cell → Option Val))) :
    Prop :=
  ∀ a s t, (∀ c, rd a c → s c = t c) → gen a s = gen a t

/-- Condition 3: when every projection of `R` onto each action's read cells was asked, the
steps of the generator's system from a state of `R` are the learned ones. -/
theorem step_iff_learned {init : (Cell → Val) → Prop}
    (rd : α → Cell → Prop) [∀ a, DecidablePred (rd a)]
    (gen : α → (Cell → Val) → List (B × (Cell → Option Val))) (f₁ f₂ : Cell → Val)
    (asked : α → (Cell → Val) → Prop) (R : (Cell → Val) → Prop)
    (hloc : Local rd gen)
    (hasked : ∀ a s, R s → ∃ k, asked a k ∧ ∀ c, rd a c → s c = k c)
    (hfill : ∀ s, R s → ∀ c, f₁ c = f₂ c → s c = f₁ c) :
    ∀ s t, R s → ((genLTS init gen).Next s t ↔ LStep rd gen f₁ f₂ asked s t) := by
  intro s t hs
  -- The generator's moves at `k` filled either way are its moves at `s`.
  have same : ∀ a k, (∀ c, rd a c → s c = k c) → ∀ f,
      gen a (fill (rd a) f k) = gen a s := by
    intro a k hk f
    apply hloc
    intro c hc
    simp [fill, hc, hk c hc]
  have hlearned : ∀ a k, (∀ c, rd a c → s c = k c) →
      learned rd gen f₁ f₂ a k =
        (gen a s).map (fun p =>
          (p.1, decode (rd a) k f₁ f₂ (upd p.2 (fill (rd a) f₁ k)) (upd p.2 (fill (rd a) f₂ k)))) := by
    intro a k hk
    simp only [learned, same a k hk f₁, same a k hk f₂, List.zipWith_self]
  have heff : ∀ a k, (∀ c, rd a c → s c = k c) → ∀ wr : Cell → Option Val,
      upd (decode (rd a) k f₁ f₂ (upd wr (fill (rd a) f₁ k)) (upd wr (fill (rd a) f₂ k))) s =
        upd wr s :=
    fun a k hk wr => decode_upd (rd a) k f₁ f₂ s wr hk (hfill s hs)
  constructor
  · rintro ⟨a, p, hp, rfl⟩
    obtain ⟨k, hka, hk⟩ := hasked a s hs
    refine ⟨a, k, hka, hk,
      (p.1, decode (rd a) k f₁ f₂ (upd p.2 (fill (rd a) f₁ k)) (upd p.2 (fill (rd a) f₂ k))), ?_,
      (heff a k hk p.2).symm⟩
    rw [hlearned a k hk]
    exact List.mem_map.2 ⟨p, hp, rfl⟩
  · rintro ⟨a, k, _, hk, p', hp', rfl⟩
    rw [hlearned a k hk] at hp'
    obtain ⟨p, hp, rfl⟩ := List.mem_map.1 hp'
    exact ⟨a, p, hp, (heff a k hk p.2)⟩

/-- The whole certificate on the generator's system: the initial states are in `R` (1), `R`
is closed under the learned relation (2), and every projection of `R` was asked (3). Then `R`
holds every reachable state. -/
theorem certificate_covers {init : (Cell → Val) → Prop}
    (rd : α → Cell → Prop) [∀ a, DecidablePred (rd a)]
    (gen : α → (Cell → Val) → List (B × (Cell → Option Val))) (f₁ f₂ : Cell → Val)
    (asked : α → (Cell → Val) → Prop) (R : (Cell → Val) → Prop)
    (hloc : Local rd gen)
    (hinit : ∀ s, init s → R s)
    (hclosed : ∀ s t, R s → LStep rd gen f₁ f₂ asked s t → R t)
    (hasked : ∀ a s, R s → ∃ k, asked a k ∧ ∀ c, rd a c → s c = k c)
    (hfill : ∀ s, R s → ∀ c, f₁ c = f₂ c → s c = f₁ c) :
    ∀ s, (genLTS init gen).Reach s → R s :=
  covers hinit (step_iff_learned rd gen f₁ f₂ asked R hloc hasked hfill) hclosed

end Learn

end SymCert

end RdraIsh
