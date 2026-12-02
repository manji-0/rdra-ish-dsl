import RdraIsh.Deep.Semantics

/-!
# Guards along branching paths

A guard's `.along(…)` path is read as a list of nodes, each hanging off an earlier one
(`State.nodesHold`, D6). A path that ends in a brace, `.along(A, B, {C, D})`, is its stem
`A, B` followed by the braced siblings, each hanging off the stem's last row. This file shows
that reading such a path is reading the stem once and then each sibling on its own from the
row the stem chose (`nodesHold_brace`), and that a sibling read on its own is one hop of the
chain an `after` assertion reads (`sibling_chain`, `State.chain`).
-/

namespace RdraIsh.Deep

/-- Node `n` hangs off none of the nodes from index `len` on. -/
def PathNode.below (n : PathNode) (len : Nat) : Prop :=
  ∀ p h, n.link = some (p, h) → p < len

/-- Reading `xs ++ ys` reads `xs`, then `ys` from the rows chosen for `xs`. -/
theorem nodesHoldK_append (s : State) (b : Bound → Option (Nat × Row))
    (k : List (Nat × Row) → Bool) (ys : List PathNode) :
    ∀ (xs : List PathNode) (c : List (Nat × Row)),
      s.nodesHoldK b k (xs ++ ys) c = s.nodesHoldK b (fun c' => s.nodesHoldK b k ys c') xs c
  | [], _ => rfl
  | x :: xs, c => by
    simp only [List.cons_append, State.nodesHoldK, nodesHoldK_append s b k ys xs]

/-- The continuation is read only on as many rows as there are nodes before it. -/
theorem nodesHoldK_congr (s : State) (b : Bound → Option (Nat × Row))
    {k k' : List (Nat × Row) → Bool} :
    ∀ (xs : List PathNode) (c : List (Nat × Row)),
      (∀ c', c'.length = c.length + xs.length → k c' = k' c') →
      s.nodesHoldK b k xs c = s.nodesHoldK b k' xs c
  | [], c, h => by simpa [State.nodesHoldK] using h c (by simp)
  | x :: xs, c, h => by
    simp only [State.nodesHoldK]
    congr 1
    funext y
    rw [nodesHoldK_congr s b xs (c ++ [y]) fun c' hc' => h c' (by
      simp only [List.length_append, List.length_cons, List.length_nil] at hc' ⊢; omega)]

/-- A node that hangs off a row of `c` fits `y` after `c ++ more` as after `c`. -/
theorem fits_append {n : PathNode} {c : List (Nat × Row)} (hn : n.below c.length)
    (more : List (Nat × Row)) (y : Nat × Row) : n.fits (c ++ more) y = n.fits c y := by
  unfold PathNode.fits
  cases hl : n.link with
  | none => rfl
  | some ph =>
    obtain ⟨p, h⟩ := ph
    simp only [List.getElem?_append_left (hn p h hl)]

theorem all_congr' {α : Type} {l : List α} {f g : α → Bool} (h : ∀ x ∈ l, f x = g x) :
    l.all f = l.all g := by
  induction l with
  | nil => rfl
  | cons a l ih => simp only [List.all_cons, h a (by simp), ih fun x hx => h x (by simp [hx])]

/-- Siblings that hang off rows already chosen are read each on its own. -/
theorem nodesHoldK_siblings (s : State) (b : Bound → Option (Nat × Row)) :
    ∀ (ls : List PathNode) (c : List (Nat × Row)), (∀ n ∈ ls, n.below c.length) →
      s.nodesHoldK b (fun _ => true) ls c =
        ls.all fun n => (s.candidates b n.row).any (n.fits c)
  | [], _, _ => rfl
  | n :: ls, c, h => by
    have hrest : ∀ y, s.nodesHoldK b (fun _ => true) ls (c ++ [y]) =
        ls.all fun m => (s.candidates b m.row).any (m.fits c) := by
      intro y
      rw [nodesHoldK_siblings s b ls (c ++ [y]) fun m hm p hp hl => by
        have := h m (List.mem_cons_of_mem _ hm) p hp hl
        simp; omega]
      apply all_congr'
      intro m hm
      congr 1
      funext y'
      exact fits_append (h m (List.mem_cons_of_mem _ hm)) [y] y'
    simp only [State.nodesHoldK, hrest, List.all_cons]
    cases (ls.all fun m => (s.candidates b m.row).any (m.fits c)) <;> simp

/-- A path that ends in a brace: its `stem`, then `siblings` that each hang off a row of the
stem. It holds exactly when some choice of rows for the stem, read once, lets every sibling
find its own row hanging off the stem's: the conjunction of the branches, sharing the stem's
rows. -/
theorem nodesHold_brace (s : State) (b : Bound → Option (Nat × Row))
    (stem siblings : List PathNode) (h : ∀ n ∈ siblings, n.below stem.length) :
    s.nodesHold b (stem ++ siblings) =
      s.nodesHoldK b (fun c => siblings.all fun n => (s.candidates b n.row).any (n.fits c))
        stem [] := by
  unfold State.nodesHold
  rw [nodesHoldK_append]
  apply nodesHoldK_congr
  intro c hc
  simp only [List.length_nil, Nat.zero_add] at hc
  exact nodesHoldK_siblings s b siblings c fun n hn => hc ▸ h n hn

/-- A braced sibling read on its own, a witness of entity `e` one hop from the stem's row `y`,
is one hop of the chain an `after` assertion reads along a guard's path (`State.chain`). -/
theorem sibling_chain (s : State) (b : Bound → Option (Nat × Row)) {e : Nat} {φ : Expr}
    {p : Nat} {h : Hop} (he : h.ent = e) {c : List (Nat × Row)} {y : Nat × Row}
    (hy : c[p]? = some y) :
    (s.candidates b (.witness e)).any
      (({ row := .witness e, body := φ, link := some (p, h) } : PathNode).fits c) =
      s.chain y [(h, φ)] := by
  obtain ⟨i, r⟩ := y
  simp only [State.candidates, PathNode.fits, hy, List.any_map, Function.comp_def]
  apply Bool.eq_iff_iff.mpr
  cases h with
  | up k e' =>
    simp only [Hop.ent] at he
    subst he
    cases ho : r.owners.getD k none with
    | none =>
      simp only [State.chain, Hop.links, ho]
      simp
    | some j =>
      simp only [State.chain, Hop.links, ho, List.any_eq_true, State.presentSlots,
        List.mem_filter, List.mem_range, Bool.and_true, Bool.and_eq_true, beq_iff_eq,
        Option.some.injEq]
      constructor
      · rintro ⟨x, ⟨-, hp⟩, hb, rfl⟩
        exact ⟨hp, hb⟩
      · rintro ⟨hp, hb⟩
        refine ⟨j, ⟨?_, hp⟩, hb, rfl⟩
        refine Nat.lt_of_not_le fun hj => ?_
        simp [State.row, List.getD, List.getElem?_eq_none hj] at hp
  | down e' k =>
    simp only [Hop.ent] at he
    subst he
    simp only [State.chain, Hop.links, List.any_eq_true, State.presentSlots, List.mem_filter,
      List.mem_range, Bool.and_true, Bool.and_eq_true, beq_iff_eq]
    constructor
    · rintro ⟨j, ⟨hj, hp⟩, hb, ho⟩
      exact ⟨j, hj, ⟨hp, ho⟩, hb⟩
    · rintro ⟨j, hj, ⟨hp, ho⟩, hb⟩
      exact ⟨j, ⟨hj, hp⟩, hb, ho⟩

/-! ## What a path reads of a row

A path reads of each row it chooses only its slot, its values and its owners (`PathNode.key`):
not its existence, which the candidates already decide, nor its run marks. So two readings
whose candidates agree on those agree (`nodesHoldK_key`). -/

/-- What a path node reads of a row it chooses: its slot, values and owners. -/
def PathNode.key (x : Nat × Row) : Nat × List Val × List (Option Nat) :=
  (x.1, x.2.vals, x.2.owners)

theorem Hop.links_key (h : Hop) {y y' x x' : Nat × Row} (hy : PathNode.key y = PathNode.key y')
    (hx : PathNode.key x = PathNode.key x') : h.links y x = h.links y' x' := by
  obtain ⟨j, r⟩ := y
  obtain ⟨j', r'⟩ := y'
  obtain ⟨i, x⟩ := x
  obtain ⟨i', x''⟩ := x'
  simp only [PathNode.key, Prod.mk.injEq] at hy hx
  cases h <;> simp [Hop.links, hy, hx]

theorem PathNode.fits_key (n : PathNode) {c c' : List (Nat × Row)}
    (hc : c.map PathNode.key = c'.map PathNode.key) {x x' : Nat × Row}
    (hx : PathNode.key x = PathNode.key x') : n.fits c x = n.fits c' x' := by
  have hv : x.2.vals = x'.2.vals := by
    simp only [PathNode.key, Prod.mk.injEq] at hx
    exact hx.2.1
  unfold PathNode.fits
  rw [Expr.eval_vals hv n.body]
  congr 1
  cases n.link with
  | none => rfl
  | some ph =>
    obtain ⟨p, h⟩ := ph
    dsimp only
    have hp : (c[p]?).map PathNode.key = (c'[p]?).map PathNode.key := by
      rw [← List.getElem?_map, ← List.getElem?_map, hc]
    cases hcp : c[p]? <;> cases hcp' : c'[p]? <;> simp only [hcp, hcp', Option.map] at hp
    · rfl
    · cases hp
    · cases hp
    · simp only [Option.some.injEq] at hp
      exact h.links_key hp hx

theorem any_key {l l' : List (Nat × Row)} (hl : l.map PathNode.key = l'.map PathNode.key)
    {f g : Nat × Row → Bool} (h : ∀ x x', PathNode.key x = PathNode.key x' → f x = g x') :
    l.any f = l'.any g := by
  induction l generalizing l' with
  | nil => cases l' <;> simp_all
  | cons x l ih =>
    cases l' with
    | nil => simp at hl
    | cons x' l' =>
      simp only [List.map_cons, List.cons.injEq] at hl
      simp only [List.any_cons, h x x' hl.1, ih hl.2]

/-- Two readings of a path agree when the rows each node may choose agree on what the path reads
of them, and so do the rows chosen before. -/
theorem nodesHoldK_key {s s' : State} {b b' : Bound → Option (Nat × Row)} :
    ∀ (ns : List PathNode) (c c' : List (Nat × Row)),
      (∀ n ∈ ns, (s.candidates b n.row).map PathNode.key =
        (s'.candidates b' n.row).map PathNode.key) →
      c.map PathNode.key = c'.map PathNode.key →
      s.nodesHoldK b (fun _ => true) ns c = s'.nodesHoldK b' (fun _ => true) ns c'
  | [], _, _, _, _ => rfl
  | n :: ns, c, c', hn, hc => by
    simp only [State.nodesHoldK]
    apply any_key (hn n (List.mem_cons_self ..))
    intro x x' hx
    rw [n.fits_key hc hx, nodesHoldK_key ns (c ++ [x]) (c' ++ [x'])
      (fun m hm => hn m (List.mem_cons_of_mem _ hm)) (by simp [hc, hx])]

theorem nodesHold_key {s s' : State} {b b' : Bound → Option (Nat × Row)} (ns : List PathNode)
    (hn : ∀ n ∈ ns, (s.candidates b n.row).map PathNode.key =
      (s'.candidates b' n.row).map PathNode.key) :
    s.nodesHold b ns = s'.nodesHold b' ns :=
  nodesHoldK_key ns [] [] hn rfl

/-! ## A write's path, and the other row's parent

A `.when` guard of a write along a path is a read `At.along i` of path `Model.paths[i]`, read on
the rows the step binds as an action's own path is (`Model.readHolds_along`, beside
`Model.pathsOk`). A node may read the parent the other row of a two-entity step names
(`Bound.otherParent`): the row of the slot the other row names, present before the step
(`Model.pathBound_otherParent`); when the other row is created and its key is `.optional()`, the
step binds that parent (`Model.succBound`), so every successor names one
(`Model.mem_succ_otherBinds`). -/

/-- A read of a write's path holds exactly when that path does, on the step's row `now` and the
other row `other` as `Model.pathsOk` reads an action's paths, and the pre-state `s`. -/
theorem Model.readHolds_along (M : Model) (s : State) (ent slot : Nat) (now : Row)
    (other : Option (Nat × Row)) {rd : Read} {i : Nat} {g : GuardPath} (hp : rd.place = .along i)
    (hg : M.paths[i]? = some g) :
    M.readHolds s ent slot now other rd = s.nodesHold (M.pathBound s ent slot now other) g.nodes := by
  simp [Model.readHolds, hp, hg]

/-- A read of a path the model does not have fails. -/
theorem Model.readHolds_along_none (M : Model) (s : State) (ent slot : Nat) (now : Row)
    (other : Option (Nat × Row)) {rd : Read} {i : Nat} (hp : rd.place = .along i)
    (hg : M.paths[i]? = none) : M.readHolds s ent slot now other rd = false := by
  simp [Model.readHolds, hp, hg]

/-- A guard holds where it reads a write's path only when that path holds. -/
theorem Model.guardHolds_along {M : Model} {s : State} {ent slot : Nat} {now : Row}
    {other : Option (Nat × Row)} {g : Guard} (h : M.guardHolds s ent slot other now g = true)
    {rd : Read} (hrd : rd ∈ g) {i : Nat} (hp : rd.place = .along i) :
    ∃ gp, M.paths[i]? = some gp ∧ s.nodesHold (M.pathBound s ent slot now other) gp.nodes = true := by
  have hr := List.all_eq_true.mp h rd hrd
  cases hg : M.paths[i]? with
  | none => rw [Model.readHolds_along_none M s ent slot now other hp hg] at hr; cases hr
  | some gp => exact ⟨gp, rfl, by rwa [Model.readHolds_along M s ent slot now other hp hg] at hr⟩

/-- A path node of the other row's parent on key `k` reads the slot the other row names on it,
which must be present before the step, as the parent of the step's own row is read. -/
theorem Model.pathBound_otherParent (M : Model) (s : State) (ent slot : Nat) (now : Row)
    (j : Nat) (ro : Row) (k p : Nat) (q : Nat) (x : Row) :
    M.pathBound s ent slot now (some (j, ro)) (.otherParent k p) = some (q, x) ↔
      ro.owners.getD k none = some q ∧ (s.row p q).ex = .present ∧ x = s.row p q := by
  simp only [Model.pathBound]
  cases ho : ro.owners.getD k none with
  | none => simp
  | some q' =>
    by_cases hq : (s.row p q').ex = .present
    · simp only [hq, beq_self_eq_true, ↓reduceIte, Option.some.injEq, Prod.mk.injEq]
      constructor
      · rintro ⟨rfl, rfl⟩; exact ⟨rfl, hq, rfl⟩
      · rintro ⟨rfl, -, rfl⟩; exact ⟨rfl, rfl⟩
    · simp only [hq, beq_iff_eq, ↓reduceIte, reduceCtorEq, false_iff, not_and]
      intro he hp
      cases he
      exact absurd hp hq

/-- Without another row, no node reads its parent. -/
theorem Model.pathBound_otherParent_none (M : Model) (s : State) (ent slot : Nat) (now : Row)
    (k p : Nat) : M.pathBound s ent slot now none (.otherParent k p) = none := rfl

/-- A step of a use case whose other row it creates names, on every `.optional()` key on which a
path of the use case reads that row's parent (`Model.otherBinds`), a parent slot. -/
theorem Model.mem_succ_otherBinds {M : Model} {m : Nat} {s t : State} {l : Label} {a : Act}
    {o : Other} {j ki : Nat} (h : (l, t) ∈ M.succ m s) (ha : M.acts[l.act]? = some a)
    (ho : a.other = some o) (hj : l.slot2 = some j) (hlt : j < 1000)
    (hk : ki ∈ M.otherBinds l.act o) : ∃ q, (t.row o.ent j).owners.getD ki none = some q := by
  have hok := (List.mem_filter.mp h).2
  have hs : M.stepAct l = some a := by simp [Model.stepAct, hj, Nat.not_le.mpr hlt, ha]
  have hb : M.othersBound (l, t) = true := by
    simp only [Model.pathsOk, hs, Bool.and_eq_true] at hok
    exact hok.1
  simp only [Model.othersBound, ha, hj, ho, Bool.or_eq_true, decide_eq_true_eq,
    List.all_eq_true] at hb
  rcases hb with hb | hb
  · omega
  · cases hq : (t.row o.ent j).owners.getD ki none with
    | none =>
      have := hb ki hk
      rw [hq] at this
      exact absurd this (by decide)
    | some q => exact ⟨q, rfl⟩

end RdraIsh.Deep
