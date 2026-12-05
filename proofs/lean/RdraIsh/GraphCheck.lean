import Std.Data.HashMap
import RdraIsh.Behaviour

/-!
# Deciding properties on an explored graph

A finite explored graph of a transition system, by index (`Graph`), and the decision procedures
the checker's property forms need on it, each with a soundness theorem: a verdict `true` on a
graph that is the system's (`Graph.ok`) is the property of every reachable state, step, finite
trace or behaviour of the system.

* `Graph.ok inits next`: the graph's initial states are `inits` and the successors of each of
  its states are `next` of it, in order. With `M.init s ↔ s ∈ inits` and
  `M.Next s t ↔ t ∈ next s`, every reachable state of `M` is a state of the graph
  (`ok_reach`), and the graph's edges are `M`'s steps (`ok_step`, `ok_next`). The graph may come
  from anywhere: `ok` is checked, not assumed.
* `allSt`, `allEdges`: a state predicate on every state, a step predicate on every edge
  (`allSt_sound`, `allEdges_sound`).
* `avoidOk`: a set of states `U` that holds the initial states outside `A` and every successor
  outside `A` of a state of `U`, and meets no state of `B`. Then no finite trace whose states
  all fail `A` ends in `B` (`avoidOk_sound`): D19's `precedes` with `A = p`, `B = q`.
* `canReach`: the backward least fixpoint of the states from which a path within `P` reaches
  `P ∧ G`, iterated; every state it marks has such a path (`canReach_sound`): D22.
* `live`: the greatest fixpoint, from the states outside `goal`, of the states that cannot move
  or have a successor of another state in the set: the states from which a behaviour can avoid
  `goal` forever under `WF_vars(Next)`. When no state where `trig` holds is in it,
  `□(trig ⇒ ◇goal)` holds of every behaviour under `WF_vars(Next)` (`live_sound`), D21. The
  proof needs no claim that the iteration reached the fixpoint: every set of states that some
  fair violating behaviour visits from its trigger on stays in every iterate.

The sets are `Array Bool` by index. Nothing here is specific to the language; `Deep/Temporal.lean`
instantiates it with the deep embedding's states and properties.
-/

namespace RdraIsh

universe u v

/-- An explored graph: its states by index, the indices of its initial states, and per state the
indices of its successors. -/
structure Graph (σ : Type u) where
  states : Array σ
  init : List Nat
  succ : Array (List Nat)

namespace Graph

variable {σ : Type u} [DecidableEq σ] [Inhabited σ] {α : Type v}

/-- The number of states. -/
def size (G : Graph σ) : Nat := G.states.size

/-- The state of index `i`. -/
def st (G : Graph σ) (i : Nat) : σ := G.states.getD i default

/-- The successors of index `i`. -/
def next (G : Graph σ) (i : Nat) : List Nat := G.succ.getD i []

/-- The indices. -/
def idx (G : Graph σ) : List Nat := List.range G.size

/-- The graph is the system whose initial states are `inits` and whose successors are `nxt`. -/
def ok (G : Graph σ) (inits : List σ) (nxt : σ → List σ) : Bool :=
  G.init.all (· < G.size) && G.init.map G.st == inits &&
    G.idx.all fun i => (G.next i).all (· < G.size) && (G.next i).map G.st == nxt (G.st i)

section Sound

variable {G : Graph σ} {inits : List σ} {nxt : σ → List σ} {M : LTS σ α}

theorem ok_parts (h : G.ok inits nxt = true) :
    (∀ i ∈ G.init, i < G.size) ∧ G.init.map G.st = inits ∧
      ∀ i, i < G.size → (∀ k ∈ G.next i, k < G.size) ∧ (G.next i).map G.st = nxt (G.st i) := by
  simp only [ok, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq, beq_iff_eq, idx,
    List.mem_range] at h
  obtain ⟨⟨h1, h2⟩, h3⟩ := h
  exact ⟨h1, h2, fun i hi => h3 i hi⟩

/-- On a graph that is the system's, every reachable state is a state of the graph. -/
theorem ok_reach (h : G.ok inits nxt = true) (hinit : ∀ s, M.init s ↔ s ∈ inits)
    (hnext : ∀ s t, M.Next s t ↔ t ∈ nxt s) {s : σ} (hs : M.Reach s) :
    ∃ i, i < G.size ∧ G.st i = s := by
  obtain ⟨h1, h2, h3⟩ := ok_parts h
  induction hs with
  | init hi =>
    rw [hinit, ← h2, List.mem_map] at hi
    obtain ⟨i, hi, rfl⟩ := hi
    exact ⟨i, h1 i hi, rfl⟩
  | @step x a y _ hxy ih =>
    obtain ⟨i, hi, rfl⟩ := ih
    have hy : y ∈ nxt (G.st i) := (hnext _ _).mp ⟨a, hxy⟩
    rw [← (h3 i hi).2, List.mem_map] at hy
    obtain ⟨k, hk, rfl⟩ := hy
    exact ⟨k, (h3 i hi).1 k hk, rfl⟩

/-- On such a graph, a step of the system from a state of the graph is an edge. -/
theorem ok_next (h : G.ok inits nxt = true) (hnext : ∀ s t, M.Next s t ↔ t ∈ nxt s)
    {i : Nat} (hi : i < G.size) {t : σ} (ht : M.Next (G.st i) t) :
    ∃ k ∈ G.next i, k < G.size ∧ G.st k = t := by
  obtain ⟨-, -, h3⟩ := ok_parts h
  have := (hnext _ _).mp ht
  rw [← (h3 i hi).2, List.mem_map] at this
  obtain ⟨k, hk, rfl⟩ := this
  exact ⟨k, hk, (h3 i hi).1 k hk, rfl⟩

/-- On such a graph, an edge is a step of the system. -/
theorem ok_step (h : G.ok inits nxt = true) (hnext : ∀ s t, M.Next s t ↔ t ∈ nxt s)
    {i k : Nat} (hi : i < G.size) (hk : k ∈ G.next i) :
    k < G.size ∧ M.Next (G.st i) (G.st k) := by
  obtain ⟨-, -, h3⟩ := ok_parts h
  refine ⟨(h3 i hi).1 k hk, (hnext _ _).mpr ?_⟩
  rw [← (h3 i hi).2]
  exact List.mem_map_of_mem hk

end Sound

/-! ## Every state, every edge -/

/-- `P` on every state of the graph. -/
def allSt (G : Graph σ) (P : σ → Bool) : Bool := G.idx.all fun i => P (G.st i)

/-- `Q` on every edge of the graph. -/
def allEdges (G : Graph σ) (Q : σ → σ → Bool) : Bool :=
  G.idx.all fun i => (G.next i).all fun k => Q (G.st i) (G.st k)

section Sound

variable {G : Graph σ} {inits : List σ} {nxt : σ → List σ} {M : LTS σ α}

theorem allSt_sound (h : G.ok inits nxt = true) (hinit : ∀ s, M.init s ↔ s ∈ inits)
    (hnext : ∀ s t, M.Next s t ↔ t ∈ nxt s) {P : σ → Bool} (hP : G.allSt P = true) :
    M.Holds fun s => P s = true := by
  intro s hs
  obtain ⟨i, hi, rfl⟩ := ok_reach h hinit hnext hs
  simp only [allSt, idx, List.all_eq_true, List.mem_range] at hP
  exact hP i hi

theorem allEdges_sound (h : G.ok inits nxt = true) (hinit : ∀ s, M.init s ↔ s ∈ inits)
    (hnext : ∀ s t, M.Next s t ↔ t ∈ nxt s) {Q : σ → σ → Bool} (hQ : G.allEdges Q = true)
    {s t : σ} (hs : M.Reach s) (hst : M.Next s t) : Q s t = true := by
  obtain ⟨i, hi, rfl⟩ := ok_reach h hinit hnext hs
  obtain ⟨k, hk, -, rfl⟩ := ok_next h hnext hi hst
  simp only [allEdges, idx, List.all_eq_true, List.mem_range] at hQ
  exact hQ i hi k hk

end Sound

/-! ## Sets of states by index -/

/-- A set of indices. -/
abbrev Mark := Array Bool

/-- Index `i` is in `X`. -/
def mem (X : Mark) (i : Nat) : Bool := X.getD i false

/-- The set of the indices of the graph where `f` holds. -/
def tab (G : Graph σ) (f : Nat → Bool) : Mark := (Array.range G.size).map f

omit [DecidableEq σ] [Inhabited σ] in
theorem mem_tab {G : Graph σ} {f : Nat → Bool} {i : Nat} (hi : i < G.size) :
    mem (G.tab f) i = f i := by
  simp [mem, tab, Array.getD, hi]

omit [DecidableEq σ] [Inhabited σ] in
theorem lt_of_mem_tab {G : Graph σ} {f : Nat → Bool} {i : Nat} (h : mem (G.tab f) i = true) :
    i < G.size := by
  by_cases hi : i < G.size
  · exact hi
  · simp [mem, tab, Array.getD, hi] at h

/-- `f` applied until it changes nothing, at most `n` times. -/
def iter (f : Mark → Mark) : Nat → Mark → Mark
  | 0, X => X
  | n + 1, X => let Y := f X; if Y == X then X else iter f n Y

/-- What `f` keeps, every iterate keeps. -/
theorem iter_inv {f : Mark → Mark} {Inv : Mark → Prop} (h : ∀ X, Inv X → Inv (f X)) :
    ∀ n X, Inv X → Inv (iter f n X)
  | 0, _, hX => hX
  | n + 1, X, hX => by
    simp only [iter]
    split
    · exact hX
    · exact iter_inv h n _ (h X hX)

/-! ## `precedes`: the states a trace reaches avoiding `A` -/

/-- `U` holds the initial states outside `A` and each successor outside `A` of its states, and
none of its states is in `B`. -/
def avoidOk (G : Graph σ) (U : Mark) (A B : σ → Bool) : Bool :=
  G.init.all (fun i => A (G.st i) || mem U i) &&
    G.idx.all fun i => !mem U i ||
      (!B (G.st i) && (G.next i).all fun k => A (G.st k) || mem U k)

/-- The states a trace reaches avoiding `A`, by forward search from the initial states, up to
`n` rounds. Not part of the verdict's proof: `avoidOk` checks what it gives. -/
def avoidFrom (G : Graph σ) (A : σ → Bool) (n : Nat) : Mark :=
  let start := G.init.foldl (fun U i => if A (G.st i) then U else U.setIfInBounds i true)
    (G.tab fun _ => false)
  iter (fun U => G.idx.foldl (fun V i =>
      if mem U i then (G.next i).foldl
        (fun V k => if A (G.st k) then V else V.setIfInBounds k true) V
      else V) U) n start

/-- `precedes` on the graph: the states a trace reaches avoiding `A` meet no state of `B`. -/
def avoid (G : Graph σ) (A B : σ → Bool) : Bool := G.avoidOk (G.avoidFrom A (G.size + 1)) A B

theorem avoidOk_sound {G : Graph σ} {inits : List σ} {nxt : σ → List σ} {M : LTS σ α}
    (h : G.ok inits nxt = true) (hinit : ∀ s, M.init s ↔ s ∈ inits)
    (hnext : ∀ s t, M.Next s t ↔ t ∈ nxt s) {U : Mark} {A B : σ → Bool}
    (hU : G.avoidOk U A B = true) {s₀ s : σ} (h0 : M.init s₀)
    (hp : M.PathWithin (fun x => A x = false) s₀ s) : B s = false := by
  obtain ⟨h1, h2, h3⟩ := ok_parts h
  simp only [avoidOk, Bool.and_eq_true, List.all_eq_true, Bool.or_eq_true, Bool.not_eq_true',
    idx, List.mem_range] at hU
  obtain ⟨hI, hS⟩ := hU
  -- Every state of the path is a state of `U`.
  have key : ∀ x t, M.PathWithin (fun x => A x = false) x t →
      (∃ i, i < G.size ∧ G.st i = x ∧ mem U i = true) →
      ∃ k, k < G.size ∧ G.st k = t ∧ mem U k = true := by
    intro x t p
    induction p with
    | refl _ => exact id
    | @cons x u t _ hxu p ih =>
      rintro ⟨i, hi, rfl, hm⟩
      obtain ⟨k, hk, hks, rfl⟩ := ok_next h hnext hi hxu
      refine ih ⟨k, hks, rfl, ?_⟩
      rcases hS i hi with hn | ⟨-, hall⟩
      · rw [hm] at hn; cases hn
      · rcases hall k hk with ha | hk'
        · have hu : A (G.st k) = false := p.start
          rw [hu] at ha; cases ha
        · exact hk'
  rw [hinit, ← h2, List.mem_map] at h0
  obtain ⟨i, hi, rfl⟩ := h0
  have hm : mem U i = true := by
    rcases hI i hi with ha | hm
    · have h0 : A (G.st i) = false := hp.start
      rw [h0] at ha; cases ha
    · exact hm
  obtain ⟨k, hk, rfl, hmk⟩ := key _ _ hp ⟨i, h1 i hi, rfl, hm⟩
  rcases hS k hk with hn | ⟨hb, -⟩
  · rw [hmk] at hn; cases hn
  · exact hb

/-! ## `can_reach`: the states with a path within `P` to `P ∧ G` -/

/-- One backward round: a state of `P` with a successor in `W` joins it. -/
def reachStep (G : Graph σ) (P : σ → Bool) (W : Mark) : Mark :=
  G.tab fun i => mem W i || (P (G.st i) && (G.next i).any (mem W))

/-- The states from which a path within `P` reaches a state of `P ∧ Q`, up to `n` rounds. -/
def reachSet (G : Graph σ) (P Q : σ → Bool) (n : Nat) : Mark :=
  iter (G.reachStep P) n (G.tab fun i => P (G.st i) && Q (G.st i))

/-- `can_reach` on the graph: from every state of `T`, a path within `P` reaches `P ∧ Q`. -/
def canReach (G : Graph σ) (T P Q : σ → Bool) : Bool :=
  let W := G.reachSet P Q (G.size + 1)
  G.idx.all fun i => !T (G.st i) || mem W i

theorem canReach_sound {G : Graph σ} {inits : List σ} {nxt : σ → List σ} {M : LTS σ α}
    (h : G.ok inits nxt = true) (hinit : ∀ s, M.init s ↔ s ∈ inits)
    (hnext : ∀ s t, M.Next s t ↔ t ∈ nxt s) {T P Q : σ → Bool}
    (hc : G.canReach T P Q = true) {s : σ} (hs : M.Reach s) (hT : T s = true) :
    ∃ t, M.PathWithin (fun x => P x = true) s t ∧ Q t = true := by
  let Inv : Mark → Prop := fun W => ∀ i, mem W i = true →
    ∃ t, M.PathWithin (fun x => P x = true) (G.st i) t ∧ Q t = true
  have h0 : Inv (G.tab fun i => P (G.st i) && Q (G.st i)) := by
    intro i hm
    have hi := lt_of_mem_tab hm
    rw [mem_tab hi, Bool.and_eq_true] at hm
    exact ⟨G.st i, .refl hm.1, hm.2⟩
  have hstep : ∀ W, Inv W → Inv (G.reachStep P W) := by
    intro W hW i hm
    have hi := lt_of_mem_tab hm
    simp only [reachStep] at hm
    rw [mem_tab hi, Bool.or_eq_true, Bool.and_eq_true, List.any_eq_true] at hm
    rcases hm with hm | ⟨hp, k, hk, hmk⟩
    · exact hW i hm
    · obtain ⟨t, pt, ht⟩ := hW k hmk
      exact ⟨t, .cons hp (ok_step h hnext hi hk).2 pt, ht⟩
  have hInv := iter_inv hstep (G.size + 1) _ h0
  obtain ⟨i, hi, rfl⟩ := ok_reach h hinit hnext hs
  simp only [canReach, reachSet, List.all_eq_true, Bool.or_eq_true, Bool.not_eq_true', idx,
    List.mem_range] at hc
  rcases hc i hi with hn | hm
  · rw [hT] at hn; cases hn
  · exact hInv i hm

/-! ## `eventually` and `leads_to` under `WF_vars(Next)` -/

/-- Per index, its successors of another state. -/
def moving (G : Graph σ) (i : Nat) : List Nat := (G.next i).filter fun k => G.st k != G.st i

/-- One round of the greatest fixpoint: a state of `X` stays when no step leaves it, or a step
to another state of `X` does. The successors of another state are computed once. -/
def liveStep (G : Graph σ) (mv : Array (List Nat)) (X : Mark) : Mark :=
  G.tab fun i => mem X i && ((mv.getD i []).isEmpty || (mv.getD i []).any (mem X))

/-- The states from which a behaviour can avoid `goal` forever under `WF_vars(Next)`, up to `n`
rounds. -/
def liveSet (G : Graph σ) (goal : σ → Bool) (n : Nat) : Mark :=
  let mv := (Array.range G.size).map G.moving
  iter (G.liveStep mv) n (G.tab fun i => !goal (G.st i))

/-- `□(trig ⇒ ◇goal)` on the graph under `WF_vars(Next)`: no state of `trig` is one a behaviour
can avoid `goal` forever from. -/
def live (G : Graph σ) (trig goal : σ → Bool) : Bool :=
  let X := G.liveSet goal (G.size + 1)
  G.idx.all fun i => !trig (G.st i) || !mem X i

theorem live_sound {G : Graph σ} {inits : List σ} {nxt : σ → List σ} {M : LTS σ α}
    (h : G.ok inits nxt = true) (hinit : ∀ s, M.init s ↔ s ∈ inits)
    (hnext : ∀ s t, M.Next s t ↔ t ∈ nxt s) {trig goal : σ → Bool}
    (hl : G.live trig goal = true) :
    M.LiveHolds M.WFNext (fun s => trig s = true) (fun s => goal s = true) := by
  rintro ρ hb hwf ⟨i₀, htrig, hgoal⟩
  -- The states the behaviour visits from its trigger on.
  let Y : σ → Prop := fun s => ∃ j, i₀ ≤ j ∧ ρ j = s
  -- From a state of `Y` that can move, the behaviour moves to another state of `Y`.
  have hY : ∀ s, Y s → M.Moves s → ∃ t, Y t ∧ t ≠ s ∧ M.Next s t := by
    rintro s ⟨j, hj, rfl⟩ hmv
    refine Classical.byContradiction fun hno => ?_
    have hconst : ∀ m, j ≤ m → ρ m = ρ j := by
      intro m hm
      induction m with
      | zero =>
        have : j = 0 := by omega
        subst this; rfl
      | succ m ih =>
        by_cases hjm : j ≤ m
        · have hm' := ih hjm
          refine Classical.byContradiction fun hne => hno ⟨ρ (m + 1), ⟨m + 1, by omega, rfl⟩,
            fun he => hne he, ?_⟩
          rcases hb.2 m with heq | hn
          · exact absurd (heq.trans hm') hne
          · rw [← hm']; exact hn
        · have : j = m + 1 := by omega
          subst this; rfl
    obtain ⟨m, hm, hne⟩ := hwf ⟨j, fun m hm => by show M.Moves (ρ m); rw [hconst m hm]; exact hmv⟩ j
    exact hne (by rw [hconst (m + 1) (by omega), hconst m hm])
  let mv := (Array.range G.size).map G.moving
  have hmv : ∀ i, i < G.size → mv.getD i [] = G.moving i := by
    intro i hi; simp [mv, Array.getD, hi]
  let Inv : Mark → Prop := fun X => ∀ i, i < G.size → Y (G.st i) → mem X i = true
  have h0 : Inv (G.tab fun i => !goal (G.st i)) := by
    rintro i hi ⟨j, hj, he⟩
    rw [mem_tab hi, ← he]
    simpa using hgoal j hj
  have hstep : ∀ X, Inv X → Inv (G.liveStep mv X) := by
    intro X hX i hi hy
    simp only [liveStep]
    rw [mem_tab hi, hmv i hi, Bool.and_eq_true, Bool.or_eq_true, List.any_eq_true]
    refine ⟨hX i hi hy, ?_⟩
    by_cases hm : (G.moving i).isEmpty = true
    · exact Or.inl hm
    · right
      obtain ⟨k, hk⟩ : ∃ k, k ∈ G.moving i := by
        cases hmi : G.moving i with
        | nil => rw [hmi] at hm; simp at hm
        | cons k _ => exact ⟨k, by simp⟩
      simp only [moving, List.mem_filter, bne_iff_ne, ne_eq] at hk
      have hmoves : M.Moves (G.st i) :=
        ⟨G.st k, hk.2, (ok_step h hnext hi hk.1).2⟩
      obtain ⟨t, hyt, hne, hnt⟩ := hY _ hy hmoves
      obtain ⟨k', hk', hks, rfl⟩ := ok_next h hnext hi hnt
      refine ⟨k', ?_, hX k' hks hyt⟩
      simp only [moving, List.mem_filter, bne_iff_ne, ne_eq]
      exact ⟨hk', hne⟩
  have hInv := iter_inv hstep (G.size + 1) _ h0
  obtain ⟨i, hi, hiρ⟩ := ok_reach h hinit hnext (hb.reach i₀)
  simp only [live, liveSet, List.all_eq_true, Bool.or_eq_true, Bool.not_eq_true', idx,
    List.mem_range] at hl
  have hm := hInv i hi ⟨i₀, Nat.le_refl _, hiρ.symm⟩
  rcases hl i hi with hn | hn
  · rw [hiρ] at hn; rw [htrig] at hn; cases hn
  · rw [hm] at hn; cases hn

/-! ## Building a graph

Not part of any verdict's proof: a breadth-first search that numbers the states of a system,
for the checkers to decide on. `ok` checks what it gives. -/

/-- The graph a breadth-first search of `fuel` expansions from `inits` by `nxt` numbers. A state
it does not expand gets no successors, so `ok` fails on a search that did not close. -/
def build [Hashable σ] (inits : List σ) (nxt : σ → List σ) (fuel : Nat) : Graph σ := Id.run do
  let mut ids : Std.HashMap σ Nat := {}
  let mut states : Array σ := #[]
  let mut init : Array Nat := #[]
  for s in inits do
    match ids.get? s with
    | some i => init := init.push i
    | none =>
      ids := ids.insert s states.size
      init := init.push states.size
      states := states.push s
  let mut succ : Array (List Nat) := #[]
  for _ in [0:fuel] do
    let i := succ.size
    if h : i < states.size then
      let mut out : Array Nat := #[]
      for t in nxt states[i] do
        match ids.get? t with
        | some k => out := out.push k
        | none =>
          ids := ids.insert t states.size
          out := out.push states.size
          states := states.push t
      succ := succ.push out.toList
    else
      break
  return { states, init := init.toList, succ }

end Graph

end RdraIsh
