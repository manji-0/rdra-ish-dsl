import RdraIsh.Deep.Semantics

/-!
# A deep embedding of the language: what the search finds

`Model.explore` is the search the examples' figures come from. `explore_sound` proves that it
returns only reachable states, so `violated_sound`: a rule it reports broken is broken in a
reachable state of `Model.lts`, whatever the fuel. The converse, that enough fuel finds every
reachable state, is not proved here; a figure such as "10 states" is the search's count, and
equal to the reachable set only when the search ran out of states before its fuel.
-/

namespace RdraIsh.Deep

/-- A state the search adds as fresh comes from the list it scans. -/
theorem mem_foldl_fresh {seen xs acc : List State} {t : State}
    (h : t ∈ xs.foldl (fun acc t => if t ∈ seen ∨ t ∈ acc then acc else acc ++ [t]) acc) :
    t ∈ acc ∨ t ∈ xs := by
  induction xs generalizing acc with
  | nil => exact Or.inl h
  | cons x xs ih =>
    simp only [List.foldl_cons] at h
    rcases ih h with h' | h'
    · split at h'
      · exact Or.inl h'
      · simp at h'
        rcases h' with h' | rfl
        · exact Or.inl h'
        · exact Or.inr (by simp)
    · exact Or.inr (by simp [h'])

/-- A search that starts from reachable states finds only reachable states. -/
theorem exploreFrom_sound {M : Model} {β : Bounds} :
    ∀ (fuel : Nat) (seen queue : List State),
      (∀ x ∈ seen, (M.lts β).Reach x) → (∀ x ∈ queue, (M.lts β).Reach x) →
      ∀ t ∈ M.exploreFrom β.intMax fuel seen queue, (M.lts β).Reach t := by
  intro fuel
  induction fuel with
  | zero => intro seen queue hs _ t ht; exact hs t ht
  | succ fuel ih =>
    intro seen queue hs hq t ht
    cases queue with
    | nil => exact hs t ht
    | cons x queue =>
      simp only [Model.exploreFrom] at ht
      have hx : (M.lts β).Reach x := hq x (by simp)
      have hfresh : ∀ y ∈ ((M.succ β.intMax x).map Prod.snd).foldl
          (fun acc t => if t ∈ seen ∨ t ∈ acc then acc else acc ++ [t]) [],
          (M.lts β).Reach y := by
        intro y hy
        rcases mem_foldl_fresh hy with h | h
        · simp at h
        · simp only [List.mem_map] at h
          obtain ⟨⟨l, y'⟩, hmem, rfl⟩ := h
          exact RdraIsh.LTS.Reach.step hx hmem
      refine ih _ _ ?_ ?_ t ht
      · intro y hy
        rcases List.mem_append.mp hy with h | h
        · exact hs y h
        · exact hfresh y h
      · intro y hy
        rcases List.mem_append.mp hy with h | h
        · exact hq y (by simp [h])
        · exact hfresh y h

/-- Every state `Model.explore` returns is reachable in `Model.lts` (D13): the search adds
only successors of states it has, starting from the initial states. -/
theorem explore_sound {M : Model} {β : Bounds} {fuel : Nat} {t : State}
    (h : t ∈ M.explore β fuel) : (M.lts β).Reach t := by
  have hinit : ∀ x ∈ M.inits β, (M.lts β).Reach x := fun x hx => RdraIsh.LTS.Reach.init hx
  exact exploreFrom_sound fuel _ _ hinit hinit t h

/-- A rule `Model.violated` names is broken in some reachable state (D16): a verdict computed by
the search is the semantics' verdict, whatever the fuel. -/
theorem violated_sound {M : Model} {β : Bounds} {fuel : Nat} {name : String}
    (h : name ∈ M.violated β fuel) :
    ∃ ρ ∈ M.rules ++ M.keyRules, ρ.name = name ∧
      ∃ s, (M.lts β).Reach s ∧ M.ruleHolds s ρ.body = false := by
  unfold Model.violated at h
  simp only [List.mem_map, List.mem_filter] at h
  obtain ⟨ρ, ⟨hρ, hany⟩, rfl⟩ := h
  rw [List.any_eq_true] at hany
  obtain ⟨s, hs, hbad⟩ := hany
  exact ⟨ρ, hρ, rfl, s, explore_sound hs, by simpa using hbad⟩

end RdraIsh.Deep
