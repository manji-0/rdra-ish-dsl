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

end RdraIsh.Deep
