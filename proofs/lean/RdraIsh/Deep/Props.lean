import RdraIsh.Deep.Semantics

/-!
# A deep embedding of the language: first theorems

Facts of docs/theory/semantics.md that its prose states and nothing proved, now theorems over
every `Core₀` model:

- `deleted_stays`: a deleted slot stays deleted, on every step. D7 relies on it ("a deleted
  slot is never reused (`Exists` never leaves `deleted`)").
- `reach_unlive_at_base`: in every reachable state, an absent or deleted slot holds the base
  value in every column, as D3 says ("A slot that is `absent` or `deleted` holds the base
  value in every column").

Both are stated over `Model.lts`, so they hold of the transition system the semantics
defines, whatever the model.
-/

namespace RdraIsh.Deep

/-- Replacing a slot's row, then reading it, gives the new row. -/
theorem State.row_put_same (s : State) (e i : Nat) (r : Row)
    (he : e < s.length) (hi : i < (s.rows e).length) : (s.put e i r).row e i = r := by
  unfold State.put State.row State.rows at *
  simp only [List.getD_eq_getElem?_getD] at *
  rw [List.getElem?_set_self he]
  simp
  rw [List.getElem?_set_self hi]
  simp

/-- Replacing a slot's row leaves every other slot's row as it was. -/
theorem State.row_put_other (s : State) (e i e' i' : Nat) (r : Row)
    (h : e' ≠ e ∨ i' ≠ i) : (s.put e i r).row e' i' = s.row e' i' := by
  unfold State.put State.row State.rows
  by_cases he : e' = e
  · subst he
    have hi : i' ≠ i := by simpa using h
    simp [List.getD_eq_getElem?_getD, List.getElem?_set]
    split <;> simp_all [Ne.symm hi]
  · simp [List.getD_eq_getElem?_getD, Ne.symm he]

/-- What a successor row of D8 looks like: a create makes the row present, an update keeps
its existence, a delete makes it deleted at the entity's base values. -/
theorem Act.post_shape {a : Act} {m : Nat} {e : Ent} {r r' : Row} (h : r' ∈ a.post m e r) :
    (a.kind = .create → r'.ex = .present) ∧
      (a.kind = .update → r'.ex = r.ex) ∧
      (a.kind = .delete → r' = { ex := .deleted, vals := e.baseVals }) := by
  unfold Act.post at h
  cases hk : a.kind <;> simp only [hk] at h
  · simp only [List.mem_filterMap] at h
    obtain ⟨pick, _, hp⟩ := h
    split at hp <;> simp at hp <;> (try obtain ⟨-, rfl⟩ := hp) <;> simp_all
  · simp only [List.mem_filterMap] at h
    obtain ⟨pick, _, hp⟩ := h
    split at hp <;> simp at hp <;> (try obtain ⟨-, rfl⟩ := hp) <;> simp_all
  · split at h <;> simp_all

/-- A successor of `s` replaces one row: the row of a slot some action binds (D7), by a row
D8 makes from it. -/
theorem Model.mem_succ {M : Model} {m : Nat} {s t : State} {l : Label}
    (h : (l, t) ∈ M.succ m s) :
    ∃ (a : Act) (e : Ent) (i : Nat) (r : Row), M.ents[a.ent]? = some e ∧ i ∈ a.slots s ∧
      r ∈ a.post m e (s.row a.ent i) ∧ t = s.put a.ent i r := by
  unfold Model.succ at h
  simp only [List.mem_flatMap] at h
  obtain ⟨⟨a, k⟩, _, hin⟩ := h
  split at hin
  · simp at hin
  · rename_i e he
    simp only [List.mem_flatMap, List.mem_map] at hin
    obtain ⟨i, hi, r, hr, heq⟩ := hin
    cases heq
    exact ⟨a, e, i, r, he, hi, hr, rfl⟩

/-- A slot an action binds holds a row: absent for a create, present otherwise (D7). -/
theorem Act.ex_of_mem_slots {a : Act} {s : State} {i : Nat} (h : i ∈ a.slots s) :
    i < (s.rows a.ent).length ∧
      (s.row a.ent i).ex = (if a.kind = .create then .absent else .present) := by
  unfold Act.slots at h
  cases hk : a.kind <;> simp only [hk] at h
  · split at h
    · rename_i j hj
      simp at h
      subst h
      obtain ⟨hlt, hex, _⟩ := List.findIdx?_eq_some_iff_getElem.mp hj
      refine ⟨hlt, ?_⟩
      simp [State.row, List.getD_eq_getElem?_getD, hlt]
      simpa using hex
    · simp at h
  all_goals
    simp only [List.mem_filter, List.mem_range] at h
    obtain ⟨hlt, hex⟩ := h
    refine ⟨hlt, ?_⟩
    simp [State.row, List.getD_eq_getElem?_getD, hlt] at hex ⊢
    simpa using hex

/-- Replacing a row keeps the number of slots of every entity. -/
theorem State.length_rows_put (s : State) (e i e' : Nat) (r : Row) :
    ((s.put e i r).rows e').length = (s.rows e').length := by
  unfold State.put State.rows
  simp only [List.getD_eq_getElem?_getD, List.getElem?_set]
  split <;> rename_i h
  · split <;> simp_all
  · rfl

/-- Every slot of the initial state holds its entity's base values (D4). -/
theorem Model.init_row_vals {M : Model} {β : Bounds} {e i : Nat} {ent : Ent}
    (he : M.ents[e]? = some ent) (hi : i < ((M.init β).rows e).length) :
    ((M.init β).row e i).vals = ent.baseVals := by
  unfold Model.init State.row State.rows at *
  simp only [List.getD_eq_getElem?_getD, List.getElem?_map, List.getElem?_zipIdx, he] at *
  simp at hi
  simp [hi]

/-- A deleted slot stays deleted on every step (D7: "`Exists` never leaves `deleted`"). -/
theorem deleted_stays {M : Model} {β : Bounds} {s t : State} {l : Label} {e i : Nat}
    (h : (M.lts β).step s l t) (hd : (s.row e i).ex = .deleted) : (t.row e i).ex = .deleted := by
  obtain ⟨a, _, j, r, _, hj, _, rfl⟩ := Model.mem_succ h
  by_cases hs : e = a.ent ∧ i = j
  · obtain ⟨rfl, rfl⟩ := hs
    have := (Act.ex_of_mem_slots hj).2
    rw [hd] at this
    split at this <;> simp at this
  · rw [State.row_put_other]
    · exact hd
    · exact (Decidable.not_and_iff_not_or_not).mp hs

/-- In every reachable state, a slot that is not present holds its entity's base values (D3:
"A slot that is `absent` or `deleted` holds the base value in every column"). -/
theorem reach_unlive_at_base {M : Model} {β : Bounds} {s : State}
    (h : (M.lts β).Reach s) :
    ∀ {e i : Nat} {ent : Ent}, M.ents[e]? = some ent → i < (s.rows e).length →
      (s.row e i).ex ≠ .present → (s.row e i).vals = ent.baseVals := by
  induction h with
  | init hs =>
    intro e i ent he hi _
    cases hs
    exact Model.init_row_vals he hi
  | @step s l t _ hst ih =>
    intro e i ent he hi hp
    obtain ⟨a, en, j, r, hen, hj, hr, rfl⟩ := Model.mem_succ hst
    rw [State.length_rows_put] at hi
    by_cases hs : e = a.ent ∧ i = j
    · obtain ⟨rfl, rfl⟩ := hs
      obtain ⟨hlt, hex⟩ := Act.ex_of_mem_slots hj
      have hlen : a.ent < s.length := by
        apply Classical.byContradiction
        intro hc
        simp [State.rows, List.getD_eq_getElem?_getD,
          List.getElem?_eq_none (Nat.le_of_not_lt hc)] at hlt
      rw [State.row_put_same s a.ent i r hlen hlt] at hp ⊢
      obtain ⟨hc, hu, hd⟩ := Act.post_shape hr
      cases hk : a.kind
      · exact absurd (hc hk) hp
      · rw [hk] at hex; simp at hex
        exact absurd ((hu hk).trans hex) hp
      · rw [hd hk]
        rw [he] at hen; cases hen
        rfl
    · rw [State.row_put_other s a.ent j e i r ((Decidable.not_and_iff_not_or_not).mp hs)] at hp ⊢
      exact ih he hi hp

end RdraIsh.Deep
