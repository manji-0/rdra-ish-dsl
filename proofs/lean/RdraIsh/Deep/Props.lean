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

- `dangling_holds`: `DanglingKey_*` holds in every reachable state when the child is created
  and the key restricts the delete. D16 lists the rule and D9 the guard; that the guard keeps
  the rule was not stated.

They are stated over `Model.lts`, so they hold of the transition system the semantics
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

/-- What a successor row of D8 looks like: a create makes the row present with the owners the
step binds, an update keeps its existence and owners, a delete makes it deleted at the
entity's base values and keeps its owners. -/
theorem Act.post_shape {a : Act} {m : Nat} {e : Ent} {hl : Row → Guard → Bool}
    {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r r' : Row}
    (h : r' ∈ a.post m e hl pv os r) :
    (a.kind = .create → r'.ex = .present ∧ r'.owners = os) ∧
      (a.kind = .update → r'.ex = r.ex ∧ r'.owners = r.owners) ∧
      (a.kind = .delete →
        r' = { ex := .deleted, vals := e.baseVals, owners := r.owners }) := by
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
D8 makes from it with the owners the step binds, and a delete passes D9's guard. -/
theorem Model.mem_succ {M : Model} {m : Nat} {s t : State} {l : Label}
    (h : (l, t) ∈ M.succ m s) :
    ∃ (a : Act) (e : Ent) (i : Nat) (os : List (Option Nat)) (r : Row),
      M.ents[a.ent]? = some e ∧ i ∈ a.slots s ∧
      r ∈ a.post m e (M.guardHolds s a.ent i) (M.parentVal s a.ent) os (s.row a.ent i) ∧
      t = s.put a.ent i r ∧ (a.kind = .delete → M.deleteOk s a.ent i = true) ∧
      os ∈ a.ownerChoices e s := by
  unfold Model.succ at h
  simp only [List.mem_flatMap] at h
  obtain ⟨⟨a, k⟩, _, hin⟩ := h
  split at hin
  · simp at hin
  · rename_i e he
    simp only [List.mem_flatMap] at hin
    obtain ⟨i, hi, hin⟩ := hin
    split at hin
    · simp at hin
    · rename_i hok
      simp only [List.mem_flatMap, List.mem_map] at hin
      obtain ⟨os, hos, r, hr, heq⟩ := hin
      cases heq
      refine ⟨a, e, i, os, r, he, hi, hr, rfl, ?_, hos⟩
      intro hk
      simpa [hk] using hok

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

/-- Each element of a pick from `cartesian xss` comes from the list at its position. -/
theorem mem_cartesian {α : Type} {xss : List (List α)} {l : List α} (h : l ∈ cartesian xss) :
    ∀ {i : Nat} {a : α}, l[i]? = some a → ∃ xs, xss[i]? = some xs ∧ a ∈ xs := by
  induction xss generalizing l with
  | nil => simp [cartesian] at h; subst h; simp
  | cons xs rest ih =>
    simp only [cartesian, List.mem_flatMap, List.mem_map] at h
    obtain ⟨x, hx, t, ht, rfl⟩ := h
    intro i a hi
    cases i with
    | zero => simp at hi; subst hi; exact ⟨xs, rfl, hx⟩
    | succ i => simpa using ih ht (by simpa using hi)

/-- A pick from `cartesian xss` has one element per list. -/
theorem length_of_mem_cartesian {α : Type} {xss : List (List α)} {l : List α}
    (h : l ∈ cartesian xss) : l.length = xss.length := by
  induction xss generalizing l with
  | nil => simp [cartesian] at h; subst h; rfl
  | cons xs rest ih =>
    simp only [cartesian, List.mem_flatMap, List.mem_map] at h
    obtain ⟨x, _, t, ht, rfl⟩ := h
    simp [ih ht]

/-- The values a created entity's slot starts with are its base values (D4: clause 2 lets
only a pre-existing slot's variation columns range). -/
theorem startVals_created {M : Model} {ei : Nat} {e : Ent} {vals : List Val}
    (hc : M.created ei = true) (h : vals ∈ M.startVals ei e) : vals = e.baseVals := by
  unfold Model.startVals at h
  have hlen := length_of_mem_cartesian h
  apply List.ext_getElem?
  intro i
  unfold Ent.baseVals
  simp only [List.length_map] at hlen
  by_cases hi : i < vals.length
  · obtain ⟨xs, hxs, hmem⟩ := mem_cartesian h (List.getElem?_eq_getElem hi)
    rw [List.getElem?_eq_getElem hi]
    simp only [List.getElem?_map] at hxs ⊢
    cases hcol : e.cols[i]? with
    | none => simp [hcol] at hxs
    | some c =>
      simp [hcol] at hxs
      subst hxs
      cases hv : c.variationValues <;> simp [hv, hc] at hmem <;> simp [hmem]
  · rw [List.getElem?_eq_none (Nat.le_of_not_lt hi)]
    rw [hlen] at hi
    simp [List.getElem?_map, List.getElem?_eq_none (Nat.le_of_not_lt hi)]

/-- Every slot of every initial state is absent for a created entity and present for a
pre-existing one, and a created entity's slots hold its base values (D4). -/
theorem Model.init_row {M : Model} {β : Bounds} {s : State} (hs : s ∈ M.inits β)
    {e i : Nat} {ent : Ent} (he : M.ents[e]? = some ent) (hi : i < (s.rows e).length) :
    (s.row e i).ex = (if M.created e then .absent else .present) ∧
      (M.created e = true → (s.row e i).vals = ent.baseVals) := by
  unfold Model.inits at hs
  have hrows : (s.rows e) = s[e]?.getD [] := by simp [State.rows, List.getD_eq_getElem?_getD]
  cases hse : s[e]? with
  | none => simp [hrows, hse] at hi
  | some rows =>
    obtain ⟨xs, hxs, hrowsmem⟩ := mem_cartesian hs hse
    simp [List.getElem?_map, List.getElem?_zipIdx, he] at hxs
    subst hxs
    have hilt : i < rows.length := by simp [hrows, hse] at hi; exact hi
    have hri : rows[i]? = some (rows[i]'hilt) := by simp
    obtain ⟨ys, hys, hrow⟩ := mem_cartesian hrowsmem hri
    simp [List.getElem?_map] at hys
    obtain ⟨_, _, rfl⟩ := hys
    simp only [List.mem_flatMap, List.mem_map] at hrow
    obtain ⟨vals, hvals, owners, _, hr⟩ := hrow
    have hrow : s.row e i = rows[i]'hilt := by
      simp [State.row, State.rows, List.getD_eq_getElem?_getD, hse, hri]
    rw [hrow, ← hr]
    exact ⟨rfl, fun hc => startVals_created hc hvals⟩

/-- A deleted slot stays deleted on every step (D7: "`Exists` never leaves `deleted`"). -/
theorem deleted_stays {M : Model} {β : Bounds} {s t : State} {l : Label} {e i : Nat}
    (h : (M.lts β).step s l t) (hd : (s.row e i).ex = .deleted) : (t.row e i).ex = .deleted := by
  obtain ⟨a, _, j, _, r, _, hj, _, rfl, _⟩ := Model.mem_succ h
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
    intro e i ent he hi hp
    obtain ⟨hex, hvals⟩ := Model.init_row hs he hi
    cases hc : M.created e
    · rw [hc] at hex; simp at hex; exact absurd hex hp
    · exact hvals hc
  | @step s l t _ hst ih =>
    intro e i ent he hi hp
    obtain ⟨a, en, j, _, r, hen, hj, hr, rfl, _⟩ := Model.mem_succ hst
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
      · exact absurd (hc hk).1 hp
      · rw [hk] at hex; simp at hex
        exact absurd ((hu hk).1.trans hex) hp
      · rw [hd hk]
        rw [he] at hen; cases hen
        rfl
    · rw [State.row_put_other s a.ent j e i r ((Decidable.not_and_iff_not_or_not).mp hs)] at hp ⊢
      exact ih he hi hp

/-! ## Keys -/

/-- The owner a created child's row takes on key `ki` (D7, D8): unlinked under `.optional()`,
else a present slot of the parent. -/
theorem Act.owner_of_create {a : Act} {e : Ent} {s : State} {os : List (Option Nat)} {k : Key}
    {ki : Nat} (hk : a.kind = .create) (hos : os ∈ a.ownerChoices e s)
    (hkey : e.keys[ki]? = some k) :
    (k.optional = true ∧ os.getD ki none = none) ∨
      (k.optional = false ∧ ∃ j, os.getD ki none = some j ∧ (s.row k.parent j).ex = .present) := by
  unfold Act.ownerChoices at hos
  simp only [hk, ↓reduceIte] at hos
  have hlen := length_of_mem_cartesian hos
  have hki : ki < os.length := by
    rw [hlen]; simp
    exact (List.getElem?_eq_some_iff.mp hkey).1
  obtain ⟨xs, hxs, hmem⟩ := mem_cartesian hos (List.getElem?_eq_getElem hki)
  simp [List.getElem?_map, hkey] at hxs
  subst hxs
  simp only [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hki, Option.getD_some]
  cases hopt : k.optional <;> simp [hopt] at hmem ⊢
  · obtain ⟨j, hj, hjeq⟩ := hmem
    refine ⟨j, hjeq.symm, ?_⟩
    simp [State.presentSlots] at hj
    simpa using hj.2
  · exact hmem

/-- The invariant behind `DanglingKey_*`: every present row of child `c` names, on key `ki`,
a present slot of the parent, or none under `.optional()`. -/
def DanglingInv (k : Key) (c ki : Nat) (s : State) : Prop :=
  ∀ j, j < (s.rows c).length → (s.row c j).ex = .present →
    match (s.row c j).owners.getD ki none with
    | some p => (s.row k.parent p).ex = .present
    | none => k.optional = true

/-- A slot's row is one of its entity's rows. -/
theorem State.row_mem_rows {s : State} {e j : Nat} (h : j < (s.rows e).length) :
    s.row e j ∈ s.rows e := by
  simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem h]

/-- An entity with a slot is one of the state's entities. -/
theorem State.lt_length_of_rows {s : State} {e j : Nat} (h : j < (s.rows e).length) : e < s.length := by
  apply Classical.byContradiction
  intro hc
  simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_none (Nat.le_of_not_lt hc)] at h

/-- The delete guard of D9 keeps `DanglingInv`: for a created child entity `c` and a
restricting key `ki` to another entity, every present row of `c` names a present parent
slot, or none under `.optional()`, in every reachable state. A create binds a present parent
(D7), an update keeps the owner, and a delete of the parent waits until no present child names
it (D9). -/
theorem dangling_inv {M : Model} {β : Bounds} {c ki : Nat} {ce : Ent} {k : Key}
    (hc : M.ents[c]? = some ce) (hk : ce.keys[ki]? = some k) (hcreated : M.created c = true)
    (hrestr : k.restricts = true) (hself : k.parent ≠ c)
    {s : State} (h : (M.lts β).Reach s) : DanglingInv k c ki s := by
  induction h with
  | init hs =>
    intro j hj hp
    have := (Model.init_row hs hc hj).1
    rw [hcreated] at this
    simp [hp] at this
  | @step s l t _ hst ih =>
    obtain ⟨a, en, i, os, r, hen, hi, hr, rfl, hdel, hos⟩ := Model.mem_succ hst
    obtain ⟨hilt, hiex⟩ := Act.ex_of_mem_slots hi
    have hlen := State.lt_length_of_rows hilt
    obtain ⟨hcr, hup, hdl⟩ := Act.post_shape hr
    intro j hj hp
    rw [State.length_rows_put] at hj
    -- The parent slot `p` a present row `j'` of `c` names, read in the successor.
    have parent_ok : ∀ p j', j' < (s.rows c).length → (s.row c j').ex = .present →
        (s.row c j').owners.getD ki none = some p → (s.row k.parent p).ex = .present →
        ((s.put a.ent i r).row k.parent p).ex = .present := by
      intro p j' hj' hpj' hown hpp
      by_cases hsame : k.parent = a.ent ∧ p = i
      · obtain ⟨he, rfl⟩ := hsame
        rw [he, State.row_put_same s a.ent p r hlen hilt]
        cases hkind : a.kind
        · exact (hcr hkind).1
        · rw [(hup hkind).1]; rw [hkind] at hiex; simpa using hiex
        · -- D9: a restricting key's parent is deleted only when no present child names it.
          exfalso
          have hok := hdel hkind
          unfold Model.deleteOk at hok
          rw [List.all_eq_true] at hok
          have hce := hok (ce, c) (List.mem_zipIdx_iff_getElem?.mpr hc)
          simp only [List.all_eq_true] at hce
          have hkk := hce (k, ki) (List.mem_zipIdx_iff_getElem?.mpr hk)
          simp only [he, hrestr, bne_self_eq_false, Bool.not_true, Bool.false_or,
            List.all_eq_true] at hkk
          have := hkk (s.row c j') (State.row_mem_rows hj')
          rw [hpj', hown] at this
          simp at this
      · rw [State.row_put_other s a.ent i k.parent p r ((Decidable.not_and_iff_not_or_not).mp hsame)]
        exact hpp
    by_cases hsame : c = a.ent ∧ j = i
    · obtain ⟨rfl, rfl⟩ := hsame
      rw [State.row_put_same s a.ent j r hlen hilt] at hp ⊢
      rw [hc] at hen; cases hen
      cases hkind : a.kind
      · rw [(hcr hkind).2]
        rcases Act.owner_of_create hkind hos hk with ⟨hopt, hnone⟩ | ⟨_, p, hsome, hpp⟩
        · rw [hnone]; exact hopt
        · rw [hsome]
          dsimp only
          rw [State.row_put_other s a.ent j k.parent p r (Or.inl hself)]
          exact hpp
      · rw [(hup hkind).2]
        rw [hkind] at hiex; simp at hiex
        have := ih j hilt hiex
        revert this
        cases hpo : (s.row a.ent j).owners.getD ki none with
        | none => exact id
        | some p =>
          intro h'
          dsimp only at h' ⊢
          rw [State.row_put_other s a.ent j k.parent p r (Or.inl hself)]
          exact h'
      · rw [hdl hkind] at hp; simp at hp
    · rw [State.row_put_other s a.ent i c j r ((Decidable.not_and_iff_not_or_not).mp hsame)] at hp ⊢
      have := ih j hj hp
      revert this
      cases hpo : (s.row c j).owners.getD ki none with
      | none => exact id
      | some p => exact parent_ok p j hj hp hpo

/-- `DanglingKey_*` holds in every reachable state when the child is created and the key
restricts the delete (D16, from D7 and D9): the rule the build checks is one the semantics
already keeps, for every model of the fragment. -/
theorem dangling_holds {M : Model} {β : Bounds} {c ki : Nat} {ce : Ent} {k : Key}
    (hc : M.ents[c]? = some ce) (hk : ce.keys[ki]? = some k) (hcreated : M.created c = true)
    (hrestr : k.restricts = true) (hself : k.parent ≠ c)
    {s : State} (h : (M.lts β).Reach s) : M.ruleHolds s (.dangling c ki) = true := by
  have hinv := dangling_inv hc hk hcreated hrestr hself h
  unfold Model.ruleHolds
  simp only [hc, Option.bind_some, hk]
  rw [List.all_eq_true]
  intro r hr
  obtain ⟨j, hj, rfl⟩ := List.mem_iff_getElem.mp hr
  have hrow : s.row c j = (s.rows c)[j] := by
    simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hj]
  by_cases hp : (s.rows c)[j].ex = .present
  · have := hinv j hj (by rw [hrow]; exact hp)
    rw [hrow] at this
    revert this
    cases hpo : (s.rows c)[j].owners.getD ki none with
    | none => intro h'; simp [h']
    | some p => intro h'; simp [h']
  · simp [hp]

end RdraIsh.Deep
