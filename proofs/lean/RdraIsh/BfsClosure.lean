import RdraIsh.LTS

/-!
# The BFS loop and what a complete run stores (native.md, N1 and N5)

`Bfs::go` and `Bfs::explore` (`explore/bfs.rs`), read as one sequential loop over an abstract
step function and an abstract set of states:

- `Sys` is the system as the loop reads it: the initial states in the order
  `TransitionSystem::initial_states` lists them, the moves of a state in the order
  `TransitionSystem::moves_into` gives them, one state rule (`rule`, each rule the run
  evaluates is one instance) and one `after` assertion on a move (`after`).
- `SoundSet` is the store's look-up: membership after a run of inserts holds only of inserted
  states, and may miss one. It stands for `arena::Seen` over the packed rows. `ExactSet`
  misses none.
- `store` is a state's admission (`Bfs::admit_packed`): a state the set holds is left as it
  is; any other is inserted, appended to the states to read, and its rule evaluated
  (`Bfs::check_invariants`).
- `take` is the reading of one move (`Bfs::take`): the `after` assertion evaluated unless the
  move stutters (`Bfs::check_after`, skipped on `Probe::Loop`), the successor resolved
  (`Bfs::resolve`) and the move recorded as an edge (`Bfs::push`).
- `read` reads the first state not yet read, in admission order, and takes each of its moves
  in move order; `bfs` stores the initial states and then reads `fuel` times.

A run is complete (`Run.Complete`) when no stored state is left to read. On a complete run on
a sound set, whatever the fuel: the stored states are exactly the reachable states of
`Sys.lts` (`complete_stores_iff_reach`); every step from a stored state is a recorded edge and
every edge such a step (`complete_edge_iff`); the rule's flag is set iff the rule holds on
every reachable state (`complete_rule_iff`), and the `after` flag iff the assertion holds on
every step with `s ≠ t` from a reachable state (`complete_after_iff`). On an exact set no
state is stored twice (`bfs_nodup`). A look-up that misses a stored state stores it again; it
cannot make the run skip a state.
-/

namespace RdraIsh

namespace Bfs

universe u v w

/-- A set of states whose membership is sound: `mem` after a run of inserts holds only of
inserted states. It may miss one. The code's set is `arena::Seen`, keyed by the packed rows,
whose look-up returns a row only when its bytes equal the key's. -/
structure SoundSet (σ : Type u) (τ : Type v) where
  empty : τ
  insert : τ → σ → τ
  mem : τ → σ → Bool
  mem_empty : ∀ x, mem empty x = false
  mem_insert : ∀ t x y, mem (insert t x) y = true → y = x ∨ mem t y = true

/-- A sound set that misses nothing: `mem` after a run of inserts holds of exactly the inserted
states. -/
structure ExactSet (σ : Type u) (τ : Type v) extends SoundSet σ τ where
  mem_insert_self : ∀ t x, mem (insert t x) x = true
  mem_insert_keep : ∀ t x y, mem t y = true → mem (insert t x) y = true

/-- The system as the loop reads it: initial states, the moves of each state in order, one
state rule and one `after` assertion. -/
structure Sys (σ : Type u) (α : Type v) where
  init : List σ
  moves : σ → List (α × σ)
  rule : σ → Bool
  after : σ → α → σ → Bool

variable {σ : Type u} {α : Type v} {τ : Type w}

/-- The transition system `Sys` describes: its initial states and its moves. -/
def Sys.lts (M : Sys σ α) : LTS σ α where
  init s := s ∈ M.init
  step s a t := (a, t) ∈ M.moves s

/-- The loop's state: the set, the states read (`done`) and those stored but not read
(`todo`), in admission order, the edges recorded, and whether the rule and the `after`
assertion held on every evaluation so far. -/
structure Run (σ : Type u) (α : Type v) (τ : Type w) where
  seen : τ
  done : List σ
  todo : List σ
  edges : List (σ × α × σ)
  ruleOk : Bool
  afterOk : Bool

/-- The stored states, in admission order. -/
def Run.stored (r : Run σ α τ) : List σ := r.done ++ r.todo

/-- No stored state is left to read. -/
def Run.Complete (r : Run σ α τ) : Prop := r.todo = []

variable [DecidableEq σ] (S : SoundSet σ τ) (M : Sys σ α)

/-- A state's admission: a state the set holds is left; any other is inserted, appended to the
states to read, and the rule evaluated on it. -/
def store (r : Run σ α τ) (x : σ) : Run σ α τ :=
  if S.mem r.seen x then r
  else { r with seen := S.insert r.seen x, todo := r.todo ++ [x], ruleOk := r.ruleOk && M.rule x }

/-- The move `m` from `x`: the successor stored, the `after` assertion evaluated unless the
move stutters, the edge recorded. -/
def take (x : σ) (r : Run σ α τ) (m : α × σ) : Run σ α τ :=
  let r := store S M r m.2
  { r with afterOk := r.afterOk && (decide (x = m.2) || M.after x m.1 m.2),
           edges := r.edges ++ [(x, m.1, m.2)] }

/-- Reads the first stored state not yet read, and takes each of its moves in order. -/
def read (r : Run σ α τ) : Run σ α τ :=
  match r.todo with
  | [] => r
  | x :: rest => (M.moves x).foldl (take S M x) { r with done := r.done ++ [x], todo := rest }

/-- `fuel` reads. -/
def loop : Nat → Run σ α τ → Run σ α τ
  | 0, r => r
  | n + 1, r => loop n (read S M r)

/-- The run before any read: the initial states stored in order. -/
def start : Run σ α τ := M.init.foldl (store S M) ⟨S.empty, [], [], [], true, true⟩

/-- The loop: the initial states, then `fuel` reads. -/
def bfs (fuel : Nat) : Run σ α τ := loop S M fuel (start S M)

/-! ## The invariant -/

/-- What every step of the loop keeps: the set holds only stored states, each reachable; the
flags say whether the rule holds on every stored state and the assertion on every recorded
edge that does not stutter; every edge is a move of a read state. -/
structure Core (r : Run σ α τ) : Prop where
  seen : ∀ y, S.mem r.seen y = true → y ∈ r.stored
  reach : ∀ y ∈ r.stored, M.lts.Reach y
  rule : r.ruleOk = true ↔ ∀ y ∈ r.stored, M.rule y = true
  after : r.afterOk = true ↔ ∀ e ∈ r.edges, e.1 ≠ e.2.2 → M.after e.1 e.2.1 e.2.2 = true
  edges : ∀ e ∈ r.edges, e.1 ∈ r.done ∧ (e.2.1, e.2.2) ∈ M.moves e.1

/-- Every move of a read state reaches a stored state and is a recorded edge. -/
def Closed (r : Run σ α τ) : Prop :=
  ∀ x ∈ r.done, ∀ m ∈ M.moves x, m.2 ∈ r.stored ∧ (x, m.1, m.2) ∈ r.edges

/-- `r'` extends `r`: the same states read, and every stored state and edge kept. -/
structure Grows (r r' : Run σ α τ) : Prop where
  done : r'.done = r.done
  stored : ∀ y ∈ r.stored, y ∈ r'.stored
  edges : ∀ e ∈ r.edges, e ∈ r'.edges

omit [DecidableEq σ] in
theorem Grows.refl (r : Run σ α τ) : Grows r r := ⟨rfl, fun _ h => h, fun _ h => h⟩

omit [DecidableEq σ] in
theorem Grows.trans {r₁ r₂ r₃ : Run σ α τ} (h₁ : Grows r₁ r₂) (h₂ : Grows r₂ r₃) :
    Grows r₁ r₃ :=
  ⟨h₂.done.trans h₁.done, fun y h => h₂.stored y (h₁.stored y h),
    fun e h => h₂.edges e (h₁.edges e h)⟩

variable {S M}

omit [DecidableEq σ] in
/-- Storing a reachable state keeps the invariant, holds the state, and only grows the run. -/
theorem store_core {r : Run σ α τ} {x : σ} (hc : Core S M r) (hx : M.lts.Reach x) :
    Core S M (store S M r x) ∧ x ∈ (store S M r x).stored ∧ Grows r (store S M r x) := by
  unfold store
  split
  · next hm =>
    exact ⟨hc, hc.seen x hm, Grows.refl r⟩
  · next =>
    let r' : Run σ α τ :=
      { r with seen := S.insert r.seen x, todo := r.todo ++ [x], ruleOk := r.ruleOk && M.rule x }
    have hst : r'.stored = r.stored ++ [x] := by
      simp [r', Run.stored, List.append_assoc]
    show Core S M r' ∧ x ∈ r'.stored ∧ Grows r r'
    refine ⟨⟨?_, ?_, ?_, hc.after, hc.edges⟩, ?_, ⟨rfl, ?_, fun _ h => h⟩⟩
    · intro y hy
      rw [hst, List.mem_append, List.mem_singleton]
      exact (S.mem_insert _ _ _ hy).elim .inr (fun h => .inl (hc.seen y h))
    · rw [hst]
      intro y hy
      rcases List.mem_append.1 hy with h | h
      · exact hc.reach y h
      · rw [List.mem_singleton] at h
        subst h
        exact hx
    · rw [hst]
      show (r.ruleOk && M.rule x) = true ↔ _
      rw [Bool.and_eq_true, hc.rule]
      constructor
      · rintro ⟨h, hr⟩ y hy
        rcases List.mem_append.1 hy with h' | h'
        · exact h y h'
        · rw [List.mem_singleton] at h'
          subst h'
          exact hr
      · intro h
        exact ⟨fun y hy => h y (List.mem_append.2 (.inl hy)),
          h x (List.mem_append.2 (.inr (List.mem_singleton.2 rfl)))⟩
    · rw [hst]
      exact List.mem_append.2 (.inr (List.mem_singleton.2 rfl))
    · intro y hy
      rw [hst]
      exact List.mem_append.2 (.inl hy)

/-- Taking a move of a read, reachable state keeps the invariant, stores the successor,
records the edge, and only grows the run. -/
theorem take_core {r : Run σ α τ} {x : σ} {m : α × σ} (hc : Core S M r) (hd : x ∈ r.done)
    (hx : M.lts.Reach x) (hm : m ∈ M.moves x) :
    Core S M (take S M x r m) ∧ m.2 ∈ (take S M x r m).stored ∧
      (x, m.1, m.2) ∈ (take S M x r m).edges ∧ Grows r (take S M x r m) := by
  obtain ⟨hc₁, hin, hg⟩ := store_core (x := m.2) hc (LTS.Reach.step hx hm)
  let r₁ := store S M r m.2
  have hst : (take S M x r m).stored = r₁.stored := rfl
  show Core S M { r₁ with
      afterOk := r₁.afterOk && (decide (x = m.2) || M.after x m.1 m.2),
      edges := r₁.edges ++ [(x, m.1, m.2)] } ∧ _
  refine ⟨⟨hc₁.seen, hc₁.reach, hc₁.rule, ?_, ?_⟩, hst ▸ hin,
    List.mem_append.2 (.inr (List.mem_singleton.2 rfl)),
    ⟨hg.done, fun y h => hst ▸ hg.stored y h, fun e h => List.mem_append.2 (.inl (hg.edges e h))⟩⟩
  · show (r₁.afterOk && (decide (x = m.2) || M.after x m.1 m.2)) = true ↔ _
    rw [Bool.and_eq_true, hc₁.after]
    constructor
    · rintro ⟨h, hn⟩ e he hne
      rcases List.mem_append.1 he with h' | h'
      · exact h e h' hne
      · rw [List.mem_singleton] at h'
        subst h'
        rcases Bool.or_eq_true _ _ ▸ hn with h'' | h''
        · exact absurd (of_decide_eq_true h'') hne
        · exact h''
    · intro h
      refine ⟨fun e he hne => h e (List.mem_append.2 (.inl he)) hne, ?_⟩
      by_cases hxy : x = m.2
      · simp [hxy]
      · have := h (x, m.1, m.2) (List.mem_append.2 (.inr (List.mem_singleton.2 rfl))) hxy
        simp [this]
  · intro e he
    rcases List.mem_append.1 he with h' | h'
    · exact hc₁.edges e h'
    · rw [List.mem_singleton] at h'
      subst h'
      exact ⟨hg.done ▸ hd, hm⟩

/-- Taking a list of moves of a read, reachable state, in order: the invariant holds after,
every successor is stored, every move is an edge, and the run only grew. -/
theorem foldl_take {x : σ} (hx : M.lts.Reach x) :
    ∀ (l : List (α × σ)) (r : Run σ α τ), Core S M r → x ∈ r.done → (∀ m ∈ l, m ∈ M.moves x) →
      Core S M (l.foldl (take S M x) r) ∧
      (∀ m ∈ l, m.2 ∈ (l.foldl (take S M x) r).stored ∧
        (x, m.1, m.2) ∈ (l.foldl (take S M x) r).edges) ∧
      Grows r (l.foldl (take S M x) r) := by
  intro l
  induction l with
  | nil => intro r hc _ _; exact ⟨hc, (fun _ h => nomatch h), Grows.refl r⟩
  | cons m l ih =>
    intro r hc hd hl
    obtain ⟨hc₁, hin, hed, hg⟩ := take_core hc hd hx (hl m (List.mem_cons_self ..))
    have hd₁ : x ∈ (take S M x r m).done := hg.done ▸ hd
    obtain ⟨hc₂, hall, hg₂⟩ :=
      ih (take S M x r m) hc₁ hd₁ (fun m' h => hl m' (List.mem_cons_of_mem _ h))
    refine ⟨hc₂, ?_, hg.trans hg₂⟩
    intro m' h
    rcases List.mem_cons.1 h with rfl | h
    · exact ⟨hg₂.stored _ hin, hg₂.edges _ hed⟩
    · exact hall m' h

/-- One read keeps the invariant and the closure of the states read. -/
theorem read_inv {r : Run σ α τ} (hc : Core S M r) (hcl : Closed M r) :
    Core S M (read S M r) ∧ Closed M (read S M r) ∧
      (∀ y ∈ r.stored, y ∈ (read S M r).stored) := by
  unfold read
  split
  · exact ⟨hc, hcl, fun _ h => h⟩
  · next x rest ht =>
    let r₀ : Run σ α τ := { r with done := r.done ++ [x], todo := rest }
    have hst : r₀.stored = r.stored := by
      simp [r₀, Run.stored, ht, List.append_assoc]
    have hc₀ : Core S M r₀ := by
      refine ⟨?_, ?_, ?_, hc.after, ?_⟩
      · intro y h; rw [hst]; exact hc.seen y h
      · rw [hst]; exact hc.reach
      · rw [hst]; exact hc.rule
      · intro e he
        obtain ⟨h₁, h₂⟩ := hc.edges e he
        exact ⟨List.mem_append.2 (.inl h₁), h₂⟩
    have hx : x ∈ r.stored := by simp [Run.stored, ht]
    have hxd : x ∈ r₀.done := List.mem_append.2 (.inr (List.mem_singleton.2 rfl))
    obtain ⟨hc₁, hall, hg⟩ := foldl_take (hc.reach x hx) (M.moves x) r₀ hc₀ hxd (fun _ h => h)
    refine ⟨hc₁, ?_, fun y hy => hg.stored y (hst ▸ hy)⟩
    intro z hz m hm
    rw [hg.done] at hz
    rcases List.mem_append.1 hz with hz | hz
    · obtain ⟨h₁, h₂⟩ := hcl z hz m hm
      exact ⟨hg.stored _ (hst ▸ h₁), hg.edges _ h₂⟩
    · rw [List.mem_singleton] at hz
      subst hz
      exact hall m hm

theorem loop_inv : ∀ (n : Nat) (r : Run σ α τ), Core S M r → Closed M r →
    Core S M (loop S M n r) ∧ Closed M (loop S M n r) ∧
      (∀ y ∈ r.stored, y ∈ (loop S M n r).stored) := by
  intro n
  induction n with
  | zero => intro r hc hcl; exact ⟨hc, hcl, fun _ h => h⟩
  | succ n ih =>
    intro r hc hcl
    obtain ⟨hc₁, hcl₁, hg₁⟩ := read_inv hc hcl
    obtain ⟨hc₂, hcl₂, hg₂⟩ := ih (read S M r) hc₁ hcl₁
    exact ⟨hc₂, hcl₂, fun y h => hg₂ y (hg₁ y h)⟩

omit [DecidableEq σ] in
/-- Storing initial states into a run that has read nothing. -/
theorem foldl_store : ∀ (l : List σ) (r : Run σ α τ), Core S M r → r.done = [] →
    (∀ x ∈ l, x ∈ M.init) →
    Core S M (l.foldl (store S M) r) ∧ (l.foldl (store S M) r).done = [] ∧
      (∀ x ∈ l, x ∈ (l.foldl (store S M) r).stored) := by
  intro l
  induction l with
  | nil => intro r hc hd _; exact ⟨hc, hd, fun _ h => nomatch h⟩
  | cons x l ih =>
    intro r hc hd hl
    obtain ⟨hc₁, hin, hg⟩ := store_core hc (LTS.Reach.init (hl x (List.mem_cons_self ..)))
    obtain ⟨hc₂, hd₂, hall⟩ :=
      ih _ hc₁ (hg.done.trans hd) (fun y h => hl y (List.mem_cons_of_mem _ h))
    refine ⟨hc₂, hd₂, ?_⟩
    intro y h
    rcases List.mem_cons.1 h with rfl | h
    · -- Every later store keeps what is stored.
      have keep : ∀ (l' : List σ) (r' : Run σ α τ), Core S M r' → (∀ z ∈ l', z ∈ M.init) →
          ∀ z ∈ r'.stored, z ∈ (l'.foldl (store S M) r').stored := by
        intro l'
        induction l' with
        | nil => intro _ _ _ z h; exact h
        | cons w l' ih' =>
          intro r' hc' hl' z hz
          obtain ⟨hc'', _, hg'⟩ := store_core hc' (LTS.Reach.init (hl' w (List.mem_cons_self ..)))
          exact ih' _ hc'' (fun v hv => hl' v (List.mem_cons_of_mem _ hv)) z (hg'.stored z hz)
      exact keep l _ hc₁ (fun v hv => hl v (List.mem_cons_of_mem _ hv)) _ hin
    · exact hall y h

omit [DecidableEq σ] in
/-- The empty run. -/
theorem empty_core : Core S M (⟨S.empty, [], [], [], true, true⟩ : Run σ α τ) := by
  refine ⟨?_, (fun _ h => nomatch h), ?_, ?_, (fun _ h => nomatch h)⟩
  · intro y h
    rw [S.mem_empty] at h
    exact nomatch h
  · exact ⟨(fun _ _ h => nomatch h), fun _ => rfl⟩
  · exact ⟨(fun _ _ h => nomatch h), fun _ => rfl⟩

/-! ## The loop's end -/

/-- After any fuel the invariant holds, every read state's moves are stored edges, and every
initial state is stored. -/
theorem bfs_inv (n : Nat) :
    Core S M (bfs S M n) ∧ Closed M (bfs S M n) ∧ ∀ x ∈ M.init, x ∈ (bfs S M n).stored := by
  obtain ⟨hc, hd, hall⟩ := foldl_store M.init _ empty_core rfl (fun _ h => h)
  have hcl : Closed M (start S M) := by
    intro x hx
    simp only [start] at hx
    rw [hd] at hx
    exact nomatch hx
  obtain ⟨hc', hcl', hg⟩ := loop_inv n (start S M) hc hcl
  exact ⟨hc', hcl', fun x h => hg x (hall x h)⟩

/-- Every stored state is reachable, on any run, complete or not. -/
theorem bfs_reach (n : Nat) : ∀ y ∈ (bfs S M n).stored, M.lts.Reach y := (bfs_inv n).1.reach

/-- N1: a complete run stores exactly the reachable states. -/
theorem complete_stores_iff_reach {n : Nat} (hdone : (bfs S M n).Complete) (y : σ) :
    y ∈ (bfs S M n).done ↔ M.lts.Reach y := by
  obtain ⟨hc, hcl, hinit⟩ := bfs_inv (S := S) (M := M) n
  have hst : (bfs S M n).stored = (bfs S M n).done := by
    simp [Run.stored, Run.Complete] at hdone ⊢
    exact hdone
  constructor
  · intro h
    exact hc.reach y (hst ▸ h)
  · intro h
    induction h with
    | init hi => exact hst ▸ hinit _ hi
    | step _ hs ih => exact hst ▸ (hcl _ ih _ hs).1

/-- N1: on a complete run the recorded edges are exactly the steps from reachable states. -/
theorem complete_edge_iff {n : Nat} (hdone : (bfs S M n).Complete) (x : σ) (a : α) (y : σ) :
    (x, a, y) ∈ (bfs S M n).edges ↔ M.lts.Reach x ∧ M.lts.step x a y := by
  obtain ⟨hc, hcl, _⟩ := bfs_inv (S := S) (M := M) n
  constructor
  · intro h
    obtain ⟨hd, hm⟩ := hc.edges _ h
    exact ⟨(complete_stores_iff_reach hdone x).1 hd, hm⟩
  · rintro ⟨hx, hm⟩
    exact (hcl x ((complete_stores_iff_reach hdone x).2 hx) (a, y) hm).2

/-- N5: on a complete run the rule's flag is set iff the rule holds on every reachable
state. -/
theorem complete_rule_iff {n : Nat} (hdone : (bfs S M n).Complete) :
    (bfs S M n).ruleOk = true ↔ M.lts.Holds (fun s => M.rule s = true) := by
  obtain ⟨hc, _, _⟩ := bfs_inv (S := S) (M := M) n
  have hst : (bfs S M n).stored = (bfs S M n).done := by
    simp [Run.stored, Run.Complete] at hdone ⊢
    exact hdone
  rw [hc.rule]
  constructor
  · intro h y hy
    exact h y (hst ▸ (complete_stores_iff_reach hdone y).2 hy)
  · intro h y hy
    exact h y ((complete_stores_iff_reach hdone y).1 (hst ▸ hy))

/-- D17 on a complete run: the `after` flag is set iff the assertion holds on every step
`s → t` with `s ≠ t` from a reachable state. -/
theorem complete_after_iff {n : Nat} (hdone : (bfs S M n).Complete) :
    (bfs S M n).afterOk = true ↔
      ∀ x a y, M.lts.Reach x → M.lts.step x a y → x ≠ y → M.after x a y = true := by
  obtain ⟨hc, _, _⟩ := bfs_inv (S := S) (M := M) n
  rw [hc.after]
  constructor
  · intro h x a y hx hm hne
    exact h (x, a, y) ((complete_edge_iff hdone x a y).2 ⟨hx, hm⟩) hne
  · intro h e he hne
    obtain ⟨hx, hm⟩ := (complete_edge_iff hdone e.1 e.2.1 e.2.2).1 he
    exact h _ _ _ hx hm hne

/-! ## No state twice, on an exact set -/

/-- The set holds every stored state, and none is stored twice. -/
def Tight (E : ExactSet σ τ) (r : Run σ α τ) : Prop :=
  (∀ y ∈ r.stored, E.mem r.seen y = true) ∧ r.stored.Nodup

omit [DecidableEq σ] in
/-- Storing a state on an exact set keeps every stored state in the set, none twice. -/
theorem store_tight {E : ExactSet σ τ} {r : Run σ α τ} {x : σ} (h : Tight E r) :
    Tight E (store E.toSoundSet M r x) := by
  unfold store
  split
  · exact h
  · next hm =>
    have hnot : x ∉ r.stored := fun hx => hm (h.1 x hx)
    let r' : Run σ α τ :=
      { r with seen := E.insert r.seen x, todo := r.todo ++ [x], ruleOk := r.ruleOk && M.rule x }
    have hst : r'.stored = r.stored ++ [x] := by
      simp [r', Run.stored, List.append_assoc]
    show Tight E r'
    refine ⟨?_, ?_⟩
    · rw [hst]
      intro y hy
      rcases List.mem_append.1 hy with hy | hy
      · exact E.mem_insert_keep _ _ _ (h.1 y hy)
      · rw [List.mem_singleton] at hy
        subst hy
        exact E.mem_insert_self _ _
    · rw [hst, List.nodup_append]
      refine ⟨h.2, List.nodup_cons.2 ⟨by simp, List.nodup_nil⟩, ?_⟩
      intro a ha b hb hab
      rw [List.mem_singleton] at hb
      subst hb
      subst hab
      exact hnot ha

theorem foldl_take_tight {E : ExactSet σ τ} {x : σ} :
    ∀ (l : List (α × σ)) (r : Run σ α τ), Tight E r →
      Tight E (l.foldl (take E.toSoundSet M x) r) := by
  intro l
  induction l with
  | nil => intro r h; exact h
  | cons m l ih => intro r h; exact ih _ (store_tight (x := m.2) h)

theorem read_tight {E : ExactSet σ τ} {r : Run σ α τ} (h : Tight E r) :
    Tight E (read E.toSoundSet M r) := by
  unfold read
  split
  · exact h
  · next x rest ht =>
    apply foldl_take_tight
    have hst : Run.stored { r with done := r.done ++ [x], todo := rest } = r.stored := by
      simp [Run.stored, ht, List.append_assoc]
    exact ⟨fun y hy => h.1 y (hst ▸ hy), hst ▸ h.2⟩

theorem loop_tight {E : ExactSet σ τ} :
    ∀ (n : Nat) (r : Run σ α τ), Tight E r → Tight E (loop E.toSoundSet M n r)
  | 0, _, h => h
  | n + 1, _, h => loop_tight n _ (read_tight h)

/-- On an exact set, no state is stored twice. A sound set that misses a state it holds
stores that state again: the closure theorems above still hold, and this one does not. -/
theorem bfs_nodup (E : ExactSet σ τ) (n : Nat) : (bfs E.toSoundSet M n).stored.Nodup := by
  have hs : ∀ (l : List σ) (r : Run σ α τ), Tight E r →
      Tight E (l.foldl (store E.toSoundSet M) r) := by
    intro l
    induction l with
    | nil => intro r h; exact h
    | cons x l ih => intro r h; exact ih _ (store_tight h)
  have h0 : Tight E (⟨E.empty, [], [], [], true, true⟩ : Run σ α τ) :=
    ⟨(fun _ h => nomatch h), List.nodup_nil⟩
  exact (loop_tight n _ (hs M.init _ h0)).2

/-- An exact set exists for any state type with decidable equality: a list of the inserted
states. So the hypothesis `ExactSet` is satisfiable. -/
def listSet : ExactSet σ (List σ) where
  empty := []
  insert t x := x :: t
  mem t y := decide (y ∈ t)
  mem_empty _ := by simp
  mem_insert _ _ _ h := by simp at h; simpa using h
  mem_insert_self _ _ := by simp
  mem_insert_keep _ _ _ h := by simp at h; simp [h]

end Bfs

end RdraIsh
