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
        r' = { ex := .deleted, vals := e.baseVals, owners := r.owners, runs := r.runs }) := by
  unfold Act.post at h
  cases hk : a.kind <;> simp only [hk] at h
  · simp only [List.mem_filterMap] at h
    obtain ⟨pick, _, hp⟩ := h
    split at hp <;> simp at hp <;> (try obtain ⟨-, rfl⟩ := hp) <;> simp_all
  · simp only [List.mem_filterMap] at h
    obtain ⟨pick, _, hp⟩ := h
    split at hp <;> simp at hp <;> (try obtain ⟨-, rfl⟩ := hp) <;> simp_all
  · split at h <;> simp_all

/-- A successor of a two-entity action whose other row binds the parents `oreads` names
(`Model.succ2R`) replaces two rows: each the row of a slot the action binds (D7), by a row D8
makes from it with the owners the step binds, after the guards of D7 to D9. -/
theorem Model.mem_succ2R {M : Model} {m : Nat} {s t : State} {l : Label} {a : Act} {k : Nat}
    {o : Other} {oreads : Nat → Bool} (h : (l, t) ∈ M.succ2R m s a k o oreads) :
    ∃ (e eo : Ent) (i j : Nat) (r1 r2 : Row) (os oos : List (Option Nat)),
      M.ents[a.ent]? = some e ∧ M.ents[o.ent]? = some eo ∧
      i ∈ a.slots s ∧ j ∈ o.kind.slots o.ent s ∧
      M.linkOk a o (s.row a.ent i) (s.row o.ent j) i j = true ∧
      (a.kind = .delete → M.deleteOkExcept s a.ent i
        (if o.kind = .delete then some (o.ent, j) else none) = true) ∧
      (o.kind = .delete → M.deleteOkExcept s o.ent j
        (if a.kind = .delete then some (a.ent, i) else none) = true) ∧
      os ∈ ownerChoicesSkip a.kind e s
        (match o.link with | .childOf kk => some kk | .parentOf _ => none) a.readsParent ∧
      oos ∈ ownerChoicesSkip o.kind eo s
        (match o.link with | .parentOf kk => some kk | .childOf _ => none) oreads ∧
      (r1, r2) ∈ a.post2 o m e eo (fun r1 r2 g => M.guardHolds s a.ent i (some (j, r2)) r1 g)
        (M.parentVal s a.ent) (M.parentVal s o.ent) os oos i j (s.row a.ent i) (s.row o.ent j) ∧
      t = (s.put a.ent i r1).put o.ent j r2 := by
  unfold Model.succ2R at h
  split at h
  · rename_i e eo he heo
    simp only [List.mem_flatMap] at h
    obtain ⟨i, hi, j, hj, h⟩ := h
    simp only [List.mem_ite_nil_left, List.mem_flatMap, List.mem_map, Bool.or_eq_true,
      Bool.and_eq_true, Bool.not_eq_true', decide_eq_true_eq, not_or, not_and,
      Bool.not_eq_false] at h
    obtain ⟨⟨⟨hl, hd1⟩, hd2⟩, os, hos, oos, hoos, ⟨r1, r2⟩, hr, heq⟩ := h
    cases heq
    exact ⟨e, eo, i, j, r1, r2, os, oos, he, heo, hi, hj, hl, hd1, hd2, hos, hoos, hr, rfl⟩
  · simp at h

/-- A successor of a use case writes one entity, as D8 makes its row, or is a successor of a
two-entity action (`Model.succ2`). -/
theorem Model.mem_succActs_cases {M : Model} {m : Nat} {s t : State} {l : Label}
    (h : (l, t) ∈ M.succActs m s) :
    (∃ (a : Act) (e : Ent) (i : Nat) (os : List (Option Nat)) (r : Row),
      a ∈ M.acts ∧ a.other = none ∧ M.ents[a.ent]? = some e ∧ i ∈ a.slots s ∧
      r ∈ a.post m e (M.guardHolds s a.ent i none) (M.parentVal s a.ent) os (s.row a.ent i) ∧
      t = s.put a.ent i r ∧ (a.kind = .delete → M.deleteOk s a.ent i = true) ∧
      os ∈ a.ownerChoices e s ∧ M.acts[l.act]? = some a) ∨
    (∃ (a : Act) (k : Nat) (o : Other), a ∈ M.acts ∧ a.other = some o ∧
      (l, t) ∈ M.succ2 m s a k o) := by
  unfold Model.succActs at h
  simp only [List.mem_flatMap] at h
  obtain ⟨⟨a, k⟩, hak, hin⟩ := h
  have hacts : a ∈ M.acts := List.mem_of_getElem? (List.mem_zipIdx_iff_getElem?.mp hak)
  cases ho : a.other with
  | some o =>
    right
    simp only [ho] at hin
    exact ⟨a, k, o, hacts, ho, hin⟩
  | none =>
    left
    simp only [ho] at hin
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
        refine ⟨a, e, i, os, r, hacts, ho, he, hi, hr, rfl, ?_, hos,
          List.mem_zipIdx_iff_getElem?.mp hak⟩
        intro hk
        simpa [hk] using hok

/-- A successor of `s` replaces one row, or two in a two-entity step: each the row of a slot
the action binds (D7), by a row D8 makes from it with the owners the step binds, after the
guards of D7 to D9. -/
theorem Model.mem_succActs {M : Model} {m : Nat} {s t : State} {l : Label}
    (h : (l, t) ∈ M.succActs m s) :
    (∃ (a : Act) (e : Ent) (i : Nat) (os : List (Option Nat)) (r : Row),
      a ∈ M.acts ∧ a.other = none ∧ M.ents[a.ent]? = some e ∧ i ∈ a.slots s ∧
      r ∈ a.post m e (M.guardHolds s a.ent i none) (M.parentVal s a.ent) os (s.row a.ent i) ∧
      t = s.put a.ent i r ∧ (a.kind = .delete → M.deleteOk s a.ent i = true) ∧
      os ∈ a.ownerChoices e s ∧ M.acts[l.act]? = some a) ∨
    (∃ (a : Act) (o : Other) (e eo : Ent) (i j : Nat) (r1 r2 : Row)
        (os oos : List (Option Nat)),
      a ∈ M.acts ∧ a.other = some o ∧ M.ents[a.ent]? = some e ∧ M.ents[o.ent]? = some eo ∧
      i ∈ a.slots s ∧ j ∈ o.kind.slots o.ent s ∧
      M.linkOk a o (s.row a.ent i) (s.row o.ent j) i j = true ∧
      (a.kind = .delete → M.deleteOkExcept s a.ent i
        (if o.kind = .delete then some (o.ent, j) else none) = true) ∧
      (o.kind = .delete → M.deleteOkExcept s o.ent j
        (if a.kind = .delete then some (a.ent, i) else none) = true) ∧
      os ∈ ownerChoicesSkip a.kind e s
        (match o.link with | .childOf kk => some kk | .parentOf _ => none) a.readsParent ∧
      oos ∈ ownerChoicesSkip o.kind eo s
        (match o.link with | .parentOf kk => some kk | .childOf _ => none) ∧
      (r1, r2) ∈ a.post2 o m e eo (fun r1 r2 g => M.guardHolds s a.ent i (some (j, r2)) r1 g)
        (M.parentVal s a.ent) (M.parentVal s o.ent) os oos i j (s.row a.ent i) (s.row o.ent j) ∧
      t = (s.put a.ent i r1).put o.ent j r2) := by
  rcases Model.mem_succActs_cases h with h1 | ⟨a, k, o, hacts, ho, h2⟩
  · exact Or.inl h1
  · right
    obtain ⟨e, eo, i, j, r1, r2, os, oos, he, heo, hi, hj, hl, hd1, hd2, hos, hoos, hr, rfl⟩ :=
      Model.mem_succ2R h2
    exact ⟨a, o, e, eo, i, j, r1, r2, os, oos, hacts, ho, he, heo, hi, hj, hl, hd1, hd2, hos,
      hoos, hr, rfl⟩

/-- A successor of a split step replaces its own row as a use case's step does (D8), with a
run mark set, and then sets the run mark of every `Earlier` row it binds (D10). -/
theorem Model.mem_splitSucc {M : Model} {m : Nat} {s t : State} {l : Label} {u n : Nat}
    {sp : Split} {a : Act} (h : (l, t) ∈ M.splitSucc m s u n sp a) :
    ∃ (e : Ent) (i : Nat) (os : List (Option Nat)) (r : Row) (v : Nat)
        (bound : List (Nat × Nat)),
      M.ents[a.ent]? = some e ∧ i ∈ a.slots s ∧
      r ∈ a.post m e (M.guardHolds s a.ent i none) (M.parentVal s a.ent) os (s.row a.ent i) ∧
      (a.kind = .delete → M.deleteOk s a.ent i = true) ∧ os ∈ a.ownerChoices e s ∧
      t = bound.foldl (fun t (x, j) => t.put x j ((t.row x j).setRun u v))
        (s.put a.ent i (r.setRun u v)) := by
  unfold Model.splitSucc at h
  cases he : M.ents[a.ent]? with
  | none => simp [he] at h
  | some e =>
    simp only [he, List.mem_flatMap, List.mem_filter, List.mem_ite_nil_left, List.mem_map,
      Bool.and_eq_true, decide_eq_true_eq, Bool.not_eq_true'] at h
    obtain ⟨i, ⟨hi, _⟩, hok, os, hos, r, hr, bound, _, heq⟩ := h
    cases heq
    refine ⟨e, i, os, r, _, bound, rfl, hi, hr, ?_, hos, rfl⟩
    intro hk
    simpa [hk] using hok

/-- A successor of `s` is a use case's, as `mem_succActs` gives it but for the parents the other
row of a two-entity step binds, which are those of some `oreads` (`mem_succ2R`: none in
`Model.succBase`, those its paths read in `Model.succBound`), or a split step's
(`mem_splitSucc`). -/
theorem Model.mem_succ {M : Model} {m : Nat} {s t : State} {l : Label}
    (h : (l, t) ∈ M.succ m s) :
    ((∃ (a : Act) (e : Ent) (i : Nat) (os : List (Option Nat)) (r : Row),
      a ∈ M.acts ∧ a.other = none ∧ M.ents[a.ent]? = some e ∧ i ∈ a.slots s ∧
      r ∈ a.post m e (M.guardHolds s a.ent i none) (M.parentVal s a.ent) os (s.row a.ent i) ∧
      t = s.put a.ent i r ∧ (a.kind = .delete → M.deleteOk s a.ent i = true) ∧
      os ∈ a.ownerChoices e s ∧ M.acts[l.act]? = some a) ∨
    (∃ (a : Act) (o : Other) (e eo : Ent) (i j : Nat) (r1 r2 : Row)
        (os oos : List (Option Nat)),
      a ∈ M.acts ∧ a.other = some o ∧ M.ents[a.ent]? = some e ∧ M.ents[o.ent]? = some eo ∧
      i ∈ a.slots s ∧ j ∈ o.kind.slots o.ent s ∧
      M.linkOk a o (s.row a.ent i) (s.row o.ent j) i j = true ∧
      (a.kind = .delete → M.deleteOkExcept s a.ent i
        (if o.kind = .delete then some (o.ent, j) else none) = true) ∧
      (o.kind = .delete → M.deleteOkExcept s o.ent j
        (if a.kind = .delete then some (a.ent, i) else none) = true) ∧
      os ∈ ownerChoicesSkip a.kind e s
        (match o.link with | .childOf kk => some kk | .parentOf _ => none) a.readsParent ∧
      (∃ oreads, oos ∈ ownerChoicesSkip o.kind eo s
        (match o.link with | .parentOf kk => some kk | .childOf _ => none) oreads) ∧
      (r1, r2) ∈ a.post2 o m e eo (fun r1 r2 g => M.guardHolds s a.ent i (some (j, r2)) r1 g)
        (M.parentVal s a.ent) (M.parentVal s o.ent) os oos i j (s.row a.ent i) (s.row o.ent j) ∧
      t = (s.put a.ent i r1).put o.ent j r2)) ∨
      ∃ (u n : Nat) (sp : Split) (a : Act), (l, t) ∈ M.splitSucc m s u n sp a := by
  replace h := (List.mem_filter.mp h).1
  rcases List.mem_append.mp h with h | h
  · unfold Model.succBase at h
    rcases List.mem_append.mp h with h | h
    · rcases Model.mem_succActs h with h1 |
          ⟨a, o, e, eo, i, j, r1, r2, os, oos, hacts, ho, he, heo, hi, hj, hl, hd1, hd2, hos,
            hoos, hr, rfl⟩
      · exact Or.inl (Or.inl h1)
      · exact Or.inl (Or.inr ⟨a, o, e, eo, i, j, r1, r2, os, oos, hacts, ho, he, heo, hi, hj, hl,
          hd1, hd2, hos, ⟨_, hoos⟩, hr, rfl⟩)
    · simp only [List.mem_flatMap] at h
      obtain ⟨⟨sp, u⟩, _, ⟨a, n⟩, _, h⟩ := h
      exact Or.inr ⟨u, n, sp, a, h⟩
  · unfold Model.succBound at h
    simp only [List.mem_flatMap] at h
    obtain ⟨⟨a, k⟩, hak, hin⟩ := h
    have hacts : a ∈ M.acts := List.mem_of_getElem? (List.mem_zipIdx_iff_getElem?.mp hak)
    cases ho : a.other with
    | none => simp [ho] at hin
    | some o =>
      simp only [ho] at hin
      split at hin
      · simp at hin
      · obtain ⟨e, eo, i, j, r1, r2, os, oos, he, heo, hi, hj, hl, hd1, hd2, hos, hoos, hr, rfl⟩ :=
          Model.mem_succ2R hin
        exact Or.inl (Or.inr ⟨a, o, e, eo, i, j, r1, r2, os, oos, hacts, ho, he, heo, hi, hj, hl,
          hd1, hd2, hos, ⟨_, hoos⟩, hr, rfl⟩)

/-- A two-entity step's rows come from one pick of values. -/
theorem Act.mem_post2 {a : Act} {o : Other} {m : Nat} {e eo : Ent}
    {hl : Row → Row → Guard → Bool} {pv1 pv2 : Row → Nat → Nat → Option Val}
    {os oos : List (Option Nat)} {i j : Nat} {r ro r1 r2 : Row}
    (h : (r1, r2) ∈ a.post2 o m e eo hl pv1 pv2 os oos i j r ro) :
    ∃ pick, (r1, r2) = a.rows2 o (a.starts2 o e eo os oos i j r ro) pick := by
  unfold Act.post2 at h
  simp only [List.mem_filterMap] at h
  obtain ⟨pick, _, hp⟩ := h
  rw [Option.ite_none_right_eq_some] at hp
  exact ⟨pick, Option.some.inj hp.2.symm⟩

/-- What the two rows of a two-entity step look like (D8): a created row is present, an
updated row keeps its existence, a deleted row is deleted at its entity's base values. -/
theorem Act.rows2_shape {a : Act} {o : Other} {e eo : Ent} {os oos : List (Option Nat)}
    {i j : Nat} {r ro : Row} {pick : List ((Bool × Nat) × Val × Option Guard)} :
    let n := a.rows2 o (a.starts2 o e eo os oos i j r ro) pick
    (a.kind = .create → n.1.ex = .present) ∧ (a.kind = .update → n.1.ex = r.ex) ∧
      (a.kind = .delete → n.1.ex = .deleted ∧ n.1.vals = e.baseVals) ∧
      (o.kind = .create → n.2.ex = .present) ∧ (o.kind = .update → n.2.ex = ro.ex) ∧
      (o.kind = .delete → n.2.ex = .deleted ∧ n.2.vals = eo.baseVals) := by
  intro n
  refine ⟨?_, ?_, ?_, ?_, ?_, ?_⟩ <;> intro hk <;>
    cases hl1 : o.link <;> simp [n, Act.rows2, Act.starts2, hk, startRow, hl1] <;>
    split <;> simp_all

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

/-- A slot a row of kind `kind` binds holds a row: absent for a create, present otherwise. -/
theorem Kind.ex_of_mem_slots {kind : Kind} {ent : Nat} {s : State} {i : Nat}
    (h : i ∈ kind.slots ent s) :
    i < (s.rows ent).length ∧ (s.row ent i).ex = (if kind = .create then .absent else .present) :=
  Act.ex_of_mem_slots (a := { name := "", ent, kind }) h

/-- Replacing a row keeps the number of slots of every entity. -/
theorem State.length_rows_put (s : State) (e i e' : Nat) (r : Row) :
    ((s.put e i r).rows e').length = (s.rows e').length := by
  unfold State.put State.rows
  simp only [List.getD_eq_getElem?_getD, List.getElem?_set]
  split <;> rename_i h
  · split <;> simp_all
  · rfl

/-- An entity with a slot is one of the state's entities. -/
theorem State.lt_length_of_rows' {s : State} {e j : Nat} (h : j < (s.rows e).length) :
    e < s.length := by
  apply Classical.byContradiction
  intro hc
  simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_none (Nat.le_of_not_lt hc)] at h

/-- Reading a slot after a two-entity step puts its two rows: the second row, the first, or
the slot as it was. -/
theorem State.row_put2 (s : State) (e1 i1 e2 i2 : Nat) (r1 r2 : Row)
    (h1 : i1 < (s.rows e1).length) (h2 : i2 < (s.rows e2).length) (e x : Nat) :
    ((s.put e1 i1 r1).put e2 i2 r2).row e x =
      if e = e2 ∧ x = i2 then r2 else if e = e1 ∧ x = i1 then r1 else s.row e x := by
  have he2 : e2 < (s.put e1 i1 r1).length := by
    simp [State.put]; exact State.lt_length_of_rows' h2
  have h2' : i2 < ((s.put e1 i1 r1).rows e2).length := by rw [State.length_rows_put]; exact h2
  by_cases hb : e = e2 ∧ x = i2
  · obtain ⟨rfl, rfl⟩ := hb
    simp [State.row_put_same _ _ _ _ he2 h2']
  · rw [ite_eq_right_of_eq_false _ _ (eq_false hb), State.row_put_other _ _ _ _ _ _ ((Decidable.not_and_iff_not_or_not).mp hb)]
    by_cases ha : e = e1 ∧ x = i1
    · obtain ⟨rfl, rfl⟩ := ha
      simp [State.row_put_same _ _ _ _ (State.lt_length_of_rows' h1) h1]
    · rw [ite_eq_right_of_eq_false _ _ (eq_false ha), State.row_put_other _ _ _ _ _ _ ((Decidable.not_and_iff_not_or_not).mp ha)]

/-- Two states whose rows agree on existence, values and owners, and whose entities have as
many slots: they may differ in run marks only. -/
def State.SameShape (s t : State) : Prop :=
  (∀ e, (t.rows e).length = (s.rows e).length) ∧
  ∀ e i, (t.row e i).ex = (s.row e i).ex ∧ (t.row e i).vals = (s.row e i).vals ∧
    (t.row e i).owners = (s.row e i).owners

theorem State.SameShape.refl (s : State) : State.SameShape s s := ⟨fun _ => rfl, fun _ _ => ⟨rfl, rfl, rfl⟩⟩

theorem State.SameShape.trans {s t w : State} (h1 : State.SameShape s t) (h2 : State.SameShape t w) :
    State.SameShape s w :=
  ⟨fun e => (h2.1 e).trans (h1.1 e), fun e i =>
    ⟨(h2.2 e i).1.trans (h1.2 e i).1, (h2.2 e i).2.1.trans (h1.2 e i).2.1,
     (h2.2 e i).2.2.trans (h1.2 e i).2.2⟩⟩

theorem State.row_put_out (s : State) (e i : Nat) (r : Row) (h : ¬ i < (s.rows e).length) :
    (s.put e i r).row e i = s.row e i := by
  unfold State.put
  rw [List.set_eq_of_length_le (Nat.le_of_not_lt h)]
  unfold State.row State.rows
  simp only [List.getD_eq_getElem?_getD, List.getElem?_set]
  by_cases he : e < s.length <;> simp [he]

theorem setRun_fields (r : Row) (u v : Nat) :
    (r.setRun u v).ex = r.ex ∧ (r.setRun u v).vals = r.vals ∧ (r.setRun u v).owners = r.owners :=
  ⟨rfl, rfl, rfl⟩

/-- Putting back a row with only its run mark changed keeps the state's shape. -/
theorem State.sameShape_put_run (s : State) (e i : Nat) (r : Row)
    (hr : r.ex = (s.row e i).ex ∧ r.vals = (s.row e i).vals ∧ r.owners = (s.row e i).owners) :
    State.SameShape s (s.put e i r) := by
  refine ⟨fun e' => State.length_rows_put s e i e' r, fun e' i' => ?_⟩
  by_cases hb : e' = e ∧ i' = i
  · obtain ⟨rfl, rfl⟩ := hb
    by_cases hi : i' < (s.rows e').length
    · rw [State.row_put_same s e' i' r (State.lt_length_of_rows' hi) hi]; exact hr
    · rw [State.row_put_out s e' i' r hi]; exact ⟨rfl, rfl, rfl⟩
  · rw [State.row_put_other s e i e' i' r ((Decidable.not_and_iff_not_or_not).mp hb)]
    exact ⟨rfl, rfl, rfl⟩

/-- Marking the bound rows of a split step keeps the state's shape. -/
theorem State.sameShape_marks (t : State) (u v : Nat) (bound : List (Nat × Nat)) :
    State.SameShape t (bound.foldl (fun t (x, j) => t.put x j ((t.row x j).setRun u v)) t) := by
  induction bound generalizing t with
  | nil => exact State.SameShape.refl t
  | cons b rest ih =>
    simp only [List.foldl_cons]
    exact (State.sameShape_put_run t b.1 b.2 _ (setRun_fields _ u v)).trans (ih _)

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

/-- What a single-row step does to its row (D7 to D9): the slot it binds, the guards it passes,
the owners it chooses, and the existence, values and owners of the row it leaves, as
`Act.post_shape` gives them. A split step's row (`Row.setRun`) does the same. -/
def Step1 (M : Model) (s : State) (a : Act) (e : Ent) (i : Nat) (os : List (Option Nat))
    (r : Row) : Prop :=
  M.ents[a.ent]? = some e ∧ i ∈ a.slots s ∧ (a.kind = .delete → M.deleteOk s a.ent i = true) ∧
  os ∈ a.ownerChoices e s ∧
  (a.kind = .create → r.ex = .present ∧ r.owners = os) ∧
  (a.kind = .update → r.ex = (s.row a.ent i).ex ∧ r.owners = (s.row a.ent i).owners) ∧
  (a.kind = .delete → r.ex = .deleted ∧ r.vals = e.baseVals)

theorem Step1.of_post {M : Model} {m : Nat} {s : State} {a : Act} {e : Ent} {i : Nat}
    {os : List (Option Nat)} {r : Row} (he : M.ents[a.ent]? = some e) (hi : i ∈ a.slots s)
    (hr : r ∈ a.post m e (M.guardHolds s a.ent i none) (M.parentVal s a.ent) os (s.row a.ent i))
    (hdel : a.kind = .delete → M.deleteOk s a.ent i = true) (hos : os ∈ a.ownerChoices e s) :
    Step1 M s a e i os r := by
  obtain ⟨hc, hu, hd⟩ := Act.post_shape hr
  exact ⟨he, hi, hdel, hos, hc, hu, fun hk => by rw [hd hk]; exact ⟨rfl, rfl⟩⟩

theorem Step1.setRun {M : Model} {s : State} {a : Act} {e : Ent} {i : Nat}
    {os : List (Option Nat)} {r : Row} (h : Step1 M s a e i os r) (u v : Nat) :
    Step1 M s a e i os (r.setRun u v) := h

/-- In every slot of `s` that is not present, the entity's base values (D3). -/
def Unlive (M : Model) (s : State) : Prop :=
  ∀ {e i : Nat} {ent : Ent}, M.ents[e]? = some ent → i < (s.rows e).length →
    (s.row e i).ex ≠ .present → (s.row e i).vals = ent.baseVals

theorem Unlive.of_sameShape {M : Model} {s t : State} (hst : State.SameShape s t)
    (h : Unlive M s) : Unlive M t := by
  intro e i ent he hi hp
  rw [hst.1] at hi
  obtain ⟨hex, hvals, _⟩ := hst.2 e i
  rw [hex] at hp; rw [hvals]
  exact h he hi hp

theorem deleted_step1 {M : Model} {s : State} {a : Act} {en : Ent} {j : Nat}
    {os : List (Option Nat)} {r : Row} (h1 : Step1 M s a en j os r) {e i : Nat}
    (hd : (s.row e i).ex = .deleted) : ((s.put a.ent j r).row e i).ex = .deleted := by
  obtain ⟨_, hj, _⟩ := h1
  by_cases hs : e = a.ent ∧ i = j
  · obtain ⟨rfl, rfl⟩ := hs
    have := (Act.ex_of_mem_slots hj).2
    rw [hd] at this
    split at this <;> simp at this
  · rw [State.row_put_other]
    · exact hd
    · exact (Decidable.not_and_iff_not_or_not).mp hs

theorem unlive_step1 {M : Model} {s : State} {a : Act} {en : Ent} {j : Nat}
    {os : List (Option Nat)} {r : Row} (h1 : Step1 M s a en j os r) (ih : Unlive M s) :
    Unlive M (s.put a.ent j r) := by
  obtain ⟨hen, hj, _, _, hcr, hup, hdl⟩ := h1
  intro e i ent he hi hp
  rw [State.length_rows_put] at hi
  by_cases hs : e = a.ent ∧ i = j
  · obtain ⟨rfl, rfl⟩ := hs
    obtain ⟨hlt, hex⟩ := Act.ex_of_mem_slots hj
    rw [State.row_put_same s a.ent i r (State.lt_length_of_rows' hlt) hlt] at hp ⊢
    cases hk : a.kind
    · exact absurd (hcr hk).1 hp
    · rw [hk] at hex; simp at hex
      exact absurd ((hup hk).1.trans hex) hp
    · rw [(hdl hk).2]
      rw [he] at hen; cases hen
      rfl
  · rw [State.row_put_other s a.ent j e i r ((Decidable.not_and_iff_not_or_not).mp hs)] at hp ⊢
    exact ih he hi hp

/-- A deleted slot stays deleted on every step (D7: "`Exists` never leaves `deleted`"). -/
theorem deleted_stays {M : Model} {β : Bounds} {s t : State} {l : Label} {e i : Nat}
    (h : (M.lts β).step s l t) (hd : (s.row e i).ex = .deleted) : (t.row e i).ex = .deleted := by
  rcases Model.mem_succ h with hsa | ⟨u, n, sp, a, hsp⟩
  · rcases hsa with ⟨a, en, j, os, r, -, _, hen, hj, hr, rfl, hdel, hos, -⟩ |
        ⟨a, o, _, _, i1, j1, r1, r2, _, _, _, _, _, _, hi1, hj1, _, _, _, _, _, _, rfl⟩
    · exact deleted_step1 (Step1.of_post hen hj hr hdel hos) hd
    · obtain ⟨hlt1, hex1⟩ := Act.ex_of_mem_slots hi1
      obtain ⟨hlt2, hex2⟩ := Kind.ex_of_mem_slots hj1
      rw [State.row_put2 s _ _ _ _ r1 r2 hlt1 hlt2]
      split
      · rename_i hb; obtain ⟨rfl, rfl⟩ := hb
        rw [hd] at hex2; split at hex2 <;> simp at hex2
      · split
        · rename_i _ ha; obtain ⟨rfl, rfl⟩ := ha
          rw [hd] at hex1; split at hex1 <;> simp at hex1
        · exact hd
  · obtain ⟨en, j, os, r, v, bound, hen, hj, hr, hdel, hos, rfl⟩ := Model.mem_splitSucc hsp
    have h1 := (Step1.of_post hen hj hr hdel hos).setRun u v
    have hshape := State.sameShape_marks (s.put a.ent j (r.setRun u v)) u v bound
    rw [(hshape.2 e i).1]
    exact deleted_step1 h1 hd

/-- In every reachable state, a slot that is not present holds its entity's base values (D3:
"A slot that is `absent` or `deleted` holds the base value in every column"). -/
theorem reach_unlive_at_base {M : Model} {β : Bounds} {s : State}
    (h : (M.lts β).Reach s) : Unlive M s := by
  induction h with
  | init hs =>
    intro e i ent he hi hp
    obtain ⟨hex, hvals⟩ := Model.init_row hs he hi
    cases hc : M.created e
    · rw [hc] at hex; simp at hex; exact absurd hex hp
    · exact hvals hc
  | @step s l t _ hst ih =>
    rcases Model.mem_succ hst with hsa | ⟨u, n, sp, a, hsp⟩
    · rcases hsa with ⟨a, en, j, os, r, -, _, hen, hj, hr, rfl, hdel, hos, -⟩ |
          ⟨a, o, en, eon, i1, j1, r1, r2, _, _, _, _, hen, heon, hi1, hj1, _, _, _, _, _, hr, rfl⟩
      · exact unlive_step1 (Step1.of_post hen hj hr hdel hos) ih
      · intro e i ent he hi hp
        rw [State.length_rows_put, State.length_rows_put] at hi
        obtain ⟨hlt1, hex1⟩ := Act.ex_of_mem_slots hi1
        obtain ⟨hlt2, hex2⟩ := Kind.ex_of_mem_slots hj1
        obtain ⟨pick, hpick⟩ := Act.mem_post2 hr
        obtain ⟨hc1, hu1, hd1, hc2, hu2, hd2⟩ := Act.rows2_shape (pick := pick) (a := a) (o := o)
          (e := en) (eo := eon) (os := _) (oos := _) (i := i1) (j := j1) (r := s.row a.ent i1)
          (ro := s.row o.ent j1)
        rw [← hpick] at hc1 hu1 hd1 hc2 hu2 hd2
        rw [State.row_put2 s _ _ _ _ r1 r2 hlt1 hlt2] at hp ⊢
        split
        · rename_i hb; obtain ⟨rfl, rfl⟩ := hb
          rw [ite_eq_left_of_eq_true _ _ (eq_true ⟨rfl, rfl⟩)] at hp
          cases hk : o.kind
          · exact absurd (hc2 hk) hp
          · rw [hk] at hex2; simp at hex2; exact absurd ((hu2 hk).trans hex2) hp
          · rw [(hd2 hk).2]; rw [he] at heon; cases heon; rfl
        · rename_i hb
          rw [ite_eq_right_of_eq_false _ _ (eq_false hb)] at hp
          split
          · rename_i ha; obtain ⟨rfl, rfl⟩ := ha
            rw [ite_eq_left_of_eq_true _ _ (eq_true ⟨rfl, rfl⟩)] at hp
            cases hk : a.kind
            · exact absurd (hc1 hk) hp
            · rw [hk] at hex1; simp at hex1; exact absurd ((hu1 hk).trans hex1) hp
            · rw [(hd1 hk).2]; rw [he] at hen; cases hen; rfl
          · rename_i ha
            rw [ite_eq_right_of_eq_false _ _ (eq_false ha)] at hp
            exact ih he hi hp
    · obtain ⟨en, j, os, r, v, bound, hen, hj, hr, hdel, hos, rfl⟩ := Model.mem_splitSucc hsp
      exact Unlive.of_sameShape (State.sameShape_marks _ u v bound)
        (unlive_step1 ((Step1.of_post hen hj hr hdel hos).setRun u v) ih)

/-! ## Keys -/

/-- The owner a created child's row takes on key `ki` (D7, D8): unlinked, under `.optional()`,
or a present slot of the parent. -/
theorem Act.owner_of_create {a : Act} {e : Ent} {s : State} {os : List (Option Nat)} {k : Key}
    {ki : Nat} (hk : a.kind = .create) (hos : os ∈ a.ownerChoices e s)
    (hkey : e.keys[ki]? = some k) :
    (k.optional = true ∧ os.getD ki none = none) ∨
      (∃ j, os.getD ki none = some j ∧ (s.row k.parent j).ex = .present) := by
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
  · cases hr : a.readsParent ki <;> simp [hr] at hmem
    · exact Or.inl hmem
    · obtain ⟨j, hj, hjeq⟩ := hmem
      refine Or.inr ⟨j, hjeq.symm, ?_⟩
      simp [State.presentSlots] at hj
      simpa using hj.2

/-- Reading a list after `set`. -/
theorem getD_set {α : Type} (l : List α) (kk ki : Nat) (v d : α) :
    (l.set kk v).getD ki d = if kk = ki ∧ ki < l.length then v else l.getD ki d := by
  simp only [List.getD_eq_getElem?_getD, List.getElem?_set]
  by_cases h : kk = ki
  · subst h
    by_cases hl : kk < l.length
    · simp [hl]
    · simp [hl]
  · simp [h]

/-- D9's guard with a spared slot: a present child that names the deleted parent, other than
the spared one, contradicts it. -/
theorem deleteOkExcept_no_child {M : Model} {s : State} {p i : Nat} {spare : Option (Nat × Nat)}
    {c ki : Nat} {ce : Ent} {k : Key} (hc : M.ents[c]? = some ce) (hk : ce.keys[ki]? = some k)
    (hpar : k.parent = p) (hrestr : k.restricts = true)
    (hok : M.deleteOkExcept s p i spare = true) {x : Nat} (hx : x < (s.rows c).length)
    (hpres : (s.row c x).ex = .present) (hown : (s.row c x).owners.getD ki none = some i)
    (hnot : spare ≠ some (c, x)) : False := by
  unfold Model.deleteOkExcept at hok
  rw [List.all_eq_true] at hok
  have hce := hok (ce, c) (List.mem_zipIdx_iff_getElem?.mpr hc)
  simp only [List.all_eq_true] at hce
  have hkk := hce (k, ki) (List.mem_zipIdx_iff_getElem?.mpr hk)
  simp only [hpar, hrestr, bne_self_eq_false, Bool.not_true, Bool.false_or,
    List.all_eq_true, List.mem_range] at hkk
  have := hkk x hx
  rw [hpres, hown] at this
  simp [hnot] at this

/-- The owners a created row of a two-entity step takes on its keys but the link key (D7, D8). -/
theorem ownerSkip_of_create {kind : Kind} {e : Ent} {s : State} {skip : Option Nat}
    {reads : Nat → Bool} {os : List (Option Nat)} {k : Key} {ki : Nat} (hk : kind = .create)
    (hos : os ∈ ownerChoicesSkip kind e s skip reads) (hkey : e.keys[ki]? = some k) :
    os.length = e.keys.length ∧
      (skip ≠ some ki →
        (k.optional = true ∧ os.getD ki none = none) ∨
        (∃ j, os.getD ki none = some j ∧ (s.row k.parent j).ex = .present)) := by
  unfold ownerChoicesSkip at hos
  simp only [hk, ↓reduceIte] at hos
  have hlen := length_of_mem_cartesian hos
  simp only [List.length_map, List.length_zipIdx] at hlen
  refine ⟨hlen, fun hskip => ?_⟩
  have hki : ki < os.length := by
    rw [hlen]; exact (List.getElem?_eq_some_iff.mp hkey).1
  obtain ⟨xs, hxs, hmem⟩ := mem_cartesian hos (List.getElem?_eq_getElem hki)
  simp [List.getElem?_map, List.getElem?_zipIdx, hkey] at hxs
  subst hxs
  simp only [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hki, Option.getD_some]
  have hne : ¬ (skip = some ki) := hskip
  cases hopt : k.optional <;> simp [hopt, hne, Key.base] at hmem ⊢
  · obtain ⟨j, hj, hjeq⟩ := hmem
    refine ⟨j, hjeq.symm, ?_⟩
    simp [State.presentSlots] at hj
    simpa using hj.2
  · cases hr : reads ki <;> simp [hr] at hmem
    · exact Or.inl hmem
    · obtain ⟨j, hj, hjeq⟩ := hmem
      refine Or.inr ⟨j, hjeq.symm, ?_⟩
      simp [State.presentSlots] at hj
      simpa using hj.2

/-- A pick of values leaves both rows' owners as they start. -/
theorem rows2_owners {a : Act} {o : Other} {start : Row × Row}
    {pick : List ((Bool × Nat) × Val × Option Guard)} :
    (a.rows2 o start pick).1.owners = start.1.owners ∧
      (a.rows2 o start pick).2.owners = start.2.owners := by
  unfold Act.rows2
  by_cases h1 : a.kind = .delete <;> by_cases h2 : o.kind = .delete <;> simp [h1, h2]

/-- No two-entity step creates a row of `c` while it deletes a row of `p`: such a step passes
D9's guard, which reads the pre-state where the new child is absent, and may leave the child
naming a deleted parent (`ExampleTwo.swap_violated`). -/
def NoSwap (M : Model) (c p : Nat) : Prop :=
  ∀ a ∈ M.acts, ∀ o, a.other = some o →
    ¬ (a.ent = c ∧ a.kind = .create ∧ o.ent = p ∧ o.kind = .delete) ∧
    ¬ (o.ent = c ∧ o.kind = .create ∧ a.ent = p ∧ a.kind = .delete)

/-- Every two-entity step whose link is key `ki` of a row of `c` joins it to a row of `p`, the
key's parent: the link is well formed. -/
def LinksTo (M : Model) (c ki p : Nat) : Prop :=
  ∀ a ∈ M.acts, ∀ o, a.other = some o →
    (∀ kk, o.link = .childOf kk → a.ent = c → kk = ki → o.ent = p) ∧
    (∀ kk, o.link = .parentOf kk → o.ent = c → kk = ki → a.ent = p)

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

/-- One single-row step keeps `DanglingInv` (D7 to D9): the argument of `dangling_inv` for a
use case's step on one entity, and for a split step's own row. -/
theorem dangling_step1 {M : Model} {s : State} {a : Act} {en : Ent} {i : Nat}
    {os : List (Option Nat)} {r : Row} {c ki : Nat} {ce : Ent} {k : Key}
    (hc : M.ents[c]? = some ce) (hk : ce.keys[ki]? = some k) (hrestr : k.restricts = true)
    (hself : k.parent ≠ c) (h1 : Step1 M s a en i os r) (ih : DanglingInv k c ki s) :
    DanglingInv k c ki (s.put a.ent i r) := by
  obtain ⟨hen, hi, hdel, hos, hcr, hup, hdl⟩ := h1
  obtain ⟨hilt, hiex⟩ := Act.ex_of_mem_slots hi
  have hlen := State.lt_length_of_rows hilt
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
      rcases Act.owner_of_create hkind hos hk with ⟨hopt, hnone⟩ | ⟨p, hsome, hpp⟩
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
    · rw [(hdl hkind).1] at hp; cases hp
  · rw [State.row_put_other s a.ent i c j r ((Decidable.not_and_iff_not_or_not).mp hsame)] at hp ⊢
    have := ih j hj hp
    revert this
    cases hpo : (s.row c j).owners.getD ki none with
    | none => exact id
    | some p => exact parent_ok p j hj hp hpo

theorem DanglingInv.of_sameShape {k : Key} {c ki : Nat} {s t : State}
    (hst : State.SameShape s t) (h : DanglingInv k c ki s) : DanglingInv k c ki t := by
  intro j hj hp
  rw [hst.1] at hj
  obtain ⟨hex, _, how⟩ := hst.2 c j
  rw [hex] at hp; rw [how]
  have := h j hj hp
  revert this
  cases (s.row c j).owners.getD ki none with
  | none => exact id
  | some p => intro hpp; dsimp only at hpp ⊢; rw [(hst.2 k.parent p).1]; exact hpp

/-- The delete guard of D9 keeps `DanglingInv`: for a created child entity `c` and a
restricting key `ki` to another entity, every present row of `c` names a present parent
slot, or none under `.optional()`, in every reachable state. A create binds a present parent
(D7), an update keeps the owner, and a delete of the parent waits until no present child names
it (D9). -/
theorem dangling_inv {M : Model} {β : Bounds} {c ki : Nat} {ce : Ent} {k : Key}
    (hc : M.ents[c]? = some ce) (hk : ce.keys[ki]? = some k) (hcreated : M.created c = true)
    (hrestr : k.restricts = true) (hself : k.parent ≠ c)
    (hnoswap : NoSwap M c k.parent) (hlinks : LinksTo M c ki k.parent)
    {s : State} (h : (M.lts β).Reach s) : DanglingInv k c ki s := by
  induction h with
  | init hs =>
    intro j hj hp
    have := (Model.init_row hs hc hj).1
    rw [hcreated] at this
    simp [hp] at this
  | @step s l t _ hst ih =>
    rcases Model.mem_succ hst with hsa | ⟨u, n, sp, a, hsp⟩
    · rcases hsa with ⟨a, en, i, os, r, -, -, hen, hi, hr, rfl, hdel, hos, -⟩ |
        htwo
      case inr =>
        obtain ⟨a, o, e, eo, i, j, r1, r2, os, oos, hacts, ho, he, heo, hi, hj, _, hd1, hd2,
          hos, ⟨_, hoos⟩, hr, rfl⟩ := htwo
        obtain ⟨hlt1, hex1⟩ := Act.ex_of_mem_slots hi
        obtain ⟨hlt2, hex2⟩ := Kind.ex_of_mem_slots hj
        obtain ⟨pick, hpick⟩ := Act.mem_post2 hr
        have hsh := Act.rows2_shape (a := a) (o := o) (e := e) (eo := eo) (os := os) (oos := oos)
          (i := i) (j := j) (r := s.row a.ent i) (ro := s.row o.ent j) (pick := pick)
        obtain ⟨hc1, hu1, hd1', hc2, hu2, hd2'⟩ := hsh
        have hown := rows2_owners (a := a) (o := o)
          (start := a.starts2 o e eo os oos i j (s.row a.ent i) (s.row o.ent j)) (pick := pick)
        rw [← hpick] at hc1 hu1 hd1' hc2 hu2 hd2' hown
        dsimp only at hc1 hu1 hd1' hc2 hu2 hd2' hown
        obtain ⟨ho1, ho2⟩ := hown
        obtain ⟨hns1, hns2⟩ := hnoswap a hacts o ho
        obtain ⟨hlk1, hlk2⟩ := hlinks a hacts o ho
        intro x hx hp
        rw [State.length_rows_put, State.length_rows_put] at hx
        have rowt := State.row_put2 s a.ent i o.ent j r1 r2 hlt1 hlt2
        -- A parent slot is present after the step when the step writes it but does not delete it,
        -- or when the step leaves it and it was present before.
        have parent_t : ∀ p,
            (k.parent = o.ent ∧ p = j → o.kind ≠ .delete) →
            (¬ (k.parent = o.ent ∧ p = j) → k.parent = a.ent ∧ p = i → a.kind ≠ .delete) →
            (¬ (k.parent = o.ent ∧ p = j) → ¬ (k.parent = a.ent ∧ p = i) →
              (s.row k.parent p).ex = .present) →
            (((s.put a.ent i r1).put o.ent j r2).row k.parent p).ex = .present := by
          intro p hn2 hn1 hpp
          rw [rowt]
          split
          · rename_i hb
            obtain ⟨he2, rfl⟩ := hb
            cases hk2 : o.kind
            · exact hc2 hk2
            · rw [hu2 hk2]; rw [hk2] at hex2; simpa using hex2
            · exact absurd hk2 (hn2 ⟨he2, rfl⟩)
          · rename_i hb
            split
            · rename_i ha
              obtain ⟨he1, rfl⟩ := ha
              cases hk1 : a.kind
              · exact hc1 hk1
              · rw [hu1 hk1]; rw [hk1] at hex1; simpa using hex1
              · exact absurd hk1 (hn1 hb ⟨he1, rfl⟩)
            · rename_i ha
              exact hpp hb ha
        -- The goal for an owner `ow` of the child row after the step.
        have finish : ∀ ow : Option Nat,
            (ow = none → k.optional = true) →
            (∀ p, ow = some p → (((s.put a.ent i r1).put o.ent j r2).row k.parent p).ex = .present) →
            match ow with
            | some p => (((s.put a.ent i r1).put o.ent j r2).row k.parent p).ex = .present
            | none => k.optional = true := by
          intro ow hn hs
          cases ow with
          | none => exact hn rfl
          | some p => exact hs p rfl
        -- An owner a created row takes from `ownerChoicesSkip`: present before the step.
        have from_skip : ∀ (kind : Kind) (en : Ent) (skip : Option Nat) (reads : Nat → Bool)
            (ows : List (Option Nat)),
            M.ents[c]? = some en → kind = .create → ows ∈ ownerChoicesSkip kind en s skip reads →
            skip ≠ some ki →
            (ows.getD ki none = none → k.optional = true) ∧
            (∀ p, ows.getD ki none = some p → (s.row k.parent p).ex = .present) := by
          intro kind en skip reads ows hen hkd hows hsk
          rw [hc] at hen; cases hen
          rcases (ownerSkip_of_create hkd hows hk).2 hsk with ⟨hopt, hnone⟩ | ⟨p, hsome, hpp⟩
          · exact ⟨fun _ => hopt, fun p hp => (by rw [hnone] at hp; cases hp)⟩
          · exact ⟨fun hn => (by rw [hsome] at hn; cases hn),
              fun q hq => (by rw [hsome] at hq; cases hq; exact hpp)⟩
        rw [rowt] at hp ⊢
        by_cases hA : c = o.ent ∧ x = j
        · -- The child row is the step's other row.
          rw [ite_eq_left_of_eq_true _ _ (eq_true hA)] at hp ⊢
          obtain ⟨hco, hxj⟩ := hA
          subst hxj hco
          rw [ho2]
          cases hk2 : o.kind
          · -- A created child.
            have hlen := (ownerSkip_of_create hk2 hoos (by rw [heo] at hc; cases hc; exact hk)).1
            have hki : ki < eo.keys.length := by
              rw [heo] at hc; cases hc; exact (List.getElem?_eq_some_iff.mp hk).1
            cases hlk : o.link with
            | childOf kk =>
              simp only [Act.starts2, hlk, startRow, hk2]
              obtain ⟨hn, hs⟩ := from_skip _ eo _ _ oos heo hk2 hoos (by simp [hlk])
              refine finish _ hn fun p hp' => parent_t p ?_ ?_ ?_
              · intro hb; exact absurd hb.1 hself
              · intro _ hb hd; exact hns2 ⟨rfl, hk2, hb.1.symm, hd⟩
              · intro _ _; exact hs p hp'
            | parentOf kk =>
              simp only [Act.starts2, hlk, startRow, hk2, Bool.or_true, decide_true, ↓reduceIte]
              rw [getD_set]
              by_cases hkk : kk = ki
              · subst hkk
                rw [ite_eq_left_of_eq_true _ _ (eq_true ⟨rfl, by rw [hlen]; exact hki⟩)]
                have hpa := hlk2 kk hlk rfl rfl
                dsimp only
                refine parent_t i ?_ ?_ ?_
                · intro hb; exact absurd hb.1 hself
                · intro _ _ hd; exact hns2 ⟨rfl, hk2, hpa, hd⟩
                · intro _ hb; exact absurd ⟨hpa.symm, rfl⟩ hb
              · rw [ite_eq_right_of_eq_false _ _ (eq_false (fun h => hkk h.1))]
                obtain ⟨hn, hs⟩ := from_skip _ eo _ _ oos heo hk2 hoos
                  (by rw [hlk]; intro h; cases h; exact hkk rfl)
                refine finish _ hn fun p hp' => parent_t p ?_ ?_ ?_
                · intro hb; exact absurd hb.1 hself
                · intro _ hb hd; exact hns2 ⟨rfl, hk2, hb.1.symm, hd⟩
                · intro _ _; exact hs p hp'
          · -- An updated child.
            rw [hk2] at hex2; simp at hex2
            have hpre := ih x hlt2 hex2
            have pre_ok : ∀ p, (s.row o.ent x).owners.getD ki none = some p →
                (((s.put a.ent i r1).put o.ent x r2).row k.parent p).ex = .present := by
              intro p hp'
              rw [hp'] at hpre
              refine parent_t p ?_ ?_ ?_
              · intro hb; exact absurd hb.1 hself
              · intro _ hb hd
                exact deleteOkExcept_no_child (i := i) hc hk hb.1 hrestr (hd1 hd)
                  hlt2 hex2 (by rw [← hb.2]; exact hp') (by simp [hk2])
              · intro _ _; exact hpre
            have pre_none : (s.row o.ent x).owners.getD ki none = none → k.optional = true := by
              intro hn; rw [hn] at hpre; exact hpre
            cases hlk : o.link with
            | childOf kk =>
              simp only [Act.starts2, hlk, startRow, hk2]
              exact finish _ pre_none pre_ok
            | parentOf kk =>
              cases hak : a.kind
              · simp only [Act.starts2, hlk, startRow, hk2, hak, decide_true, Bool.true_or,
                  ↓reduceIte]
                rw [getD_set]
                by_cases hkk : kk = ki ∧ ki < (s.row o.ent x).owners.length
                · rw [ite_eq_left_of_eq_true _ _ (eq_true hkk)]
                  obtain ⟨rfl, _⟩ := hkk
                  have hpa := hlk2 kk hlk rfl rfl
                  dsimp only
                  refine parent_t i ?_ ?_ ?_
                  · intro hb; exact absurd hb.1 hself
                  · intro _ _ hd; rw [hak] at hd; cases hd
                  · intro _ hb; exact absurd ⟨hpa.symm, rfl⟩ hb
                · rw [ite_eq_right_of_eq_false _ _ (eq_false hkk)]
                  exact finish _ pre_none pre_ok
              all_goals
                simp only [Act.starts2, hlk, startRow, hk2, hak]
                exact finish _ pre_none pre_ok
          · -- A deleted child is not present.
            rw [(hd2' hk2).1] at hp; cases hp
        · rw [ite_eq_right_of_eq_false _ _ (eq_false hA)] at hp ⊢
          by_cases hB : c = a.ent ∧ x = i
          · -- The child row is the step's main row.
            rw [ite_eq_left_of_eq_true _ _ (eq_true hB)] at hp ⊢
            obtain ⟨hca, hxi⟩ := hB
            subst hxi hca
            rw [ho1]
            cases hk1 : a.kind
            · -- A created child.
              have hlen := (ownerSkip_of_create hk1 hos (by rw [he] at hc; cases hc; exact hk)).1
              have hki : ki < e.keys.length := by
                rw [he] at hc; cases hc; exact (List.getElem?_eq_some_iff.mp hk).1
              cases hlk : o.link with
              | parentOf kk =>
                simp only [Act.starts2, hlk, startRow, hk1]
                obtain ⟨hn, hs⟩ := from_skip _ e _ _ os he hk1 hos (by simp [hlk])
                refine finish _ hn fun p hp' => parent_t p ?_ ?_ ?_
                · intro hb hd; exact hns1 ⟨rfl, hk1, hb.1.symm, hd⟩
                · intro _ hb; exact absurd hb.1 hself
                · intro _ _; exact hs p hp'
              | childOf kk =>
                simp only [Act.starts2, hlk, startRow, hk1, Bool.true_or, decide_true, ↓reduceIte]
                rw [getD_set]
                by_cases hkk : kk = ki
                · subst hkk
                  rw [ite_eq_left_of_eq_true _ _ (eq_true ⟨rfl, by rw [hlen]; exact hki⟩)]
                  have hpo := hlk1 kk hlk rfl rfl
                  dsimp only
                  refine parent_t j ?_ ?_ ?_
                  · intro _ hd; exact hns1 ⟨rfl, hk1, hpo, hd⟩
                  · intro hb _; exact absurd ⟨hpo.symm, rfl⟩ hb
                  · intro hb _; exact absurd ⟨hpo.symm, rfl⟩ hb
                · rw [ite_eq_right_of_eq_false _ _ (eq_false (fun h => hkk h.1))]
                  obtain ⟨hn, hs⟩ := from_skip _ e _ _ os he hk1 hos
                    (by rw [hlk]; intro h; cases h; exact hkk rfl)
                  refine finish _ hn fun p hp' => parent_t p ?_ ?_ ?_
                  · intro hb hd; exact hns1 ⟨rfl, hk1, hb.1.symm, hd⟩
                  · intro _ hb; exact absurd hb.1 hself
                  · intro _ _; exact hs p hp'
            · -- An updated child.
              rw [hk1] at hex1; simp at hex1
              have hpre := ih x hlt1 hex1
              have pre_ok : ∀ p, (s.row a.ent x).owners.getD ki none = some p →
                  (((s.put a.ent x r1).put o.ent j r2).row k.parent p).ex = .present := by
                intro p hp'
                rw [hp'] at hpre
                refine parent_t p ?_ ?_ ?_
                · intro hb hd
                  exact deleteOkExcept_no_child (i := j) hc hk hb.1 hrestr (hd2 hd)
                    hlt1 hex1 (by rw [← hb.2]; exact hp') (by simp [hk1])
                · intro _ hb; exact absurd hb.1 hself
                · intro _ _; exact hpre
              have pre_none : (s.row a.ent x).owners.getD ki none = none → k.optional = true := by
                intro hn; rw [hn] at hpre; exact hpre
              cases hlk : o.link with
              | parentOf kk =>
                simp only [Act.starts2, hlk, startRow, hk1]
                exact finish _ pre_none pre_ok
              | childOf kk =>
                cases hok : o.kind
                · simp only [Act.starts2, hlk, startRow, hk1, hok, decide_true, Bool.or_true,
                    ↓reduceIte]
                  rw [getD_set]
                  by_cases hkk : kk = ki ∧ ki < (s.row a.ent x).owners.length
                  · rw [ite_eq_left_of_eq_true _ _ (eq_true hkk)]
                    obtain ⟨rfl, _⟩ := hkk
                    have hpo := hlk1 kk hlk rfl rfl
                    dsimp only
                    refine parent_t j ?_ ?_ ?_
                    · intro _ hd; rw [hok] at hd; cases hd
                    · intro hb _; exact absurd ⟨hpo.symm, rfl⟩ hb
                    · intro hb _; exact absurd ⟨hpo.symm, rfl⟩ hb
                  · rw [ite_eq_right_of_eq_false _ _ (eq_false hkk)]
                    exact finish _ pre_none pre_ok
                all_goals
                  simp only [Act.starts2, hlk, startRow, hk1, hok]
                  exact finish _ pre_none pre_ok
            · -- A deleted child is not present.
              rw [(hd1' hk1).1] at hp; cases hp
          · -- The child row is not written.
            rw [ite_eq_right_of_eq_false _ _ (eq_false hB)] at hp ⊢
            have hpre := ih x hx hp
            revert hpre
            cases hpo : (s.row c x).owners.getD ki none with
            | none => exact id
            | some p =>
              intro hpp
              refine parent_t p ?_ ?_ ?_
              · intro hb hd
                refine deleteOkExcept_no_child (i := j) hc hk hb.1 hrestr (hd2 hd) hx hp
                  (by rw [← hb.2]; exact hpo) ?_
                split
                · rename_i hak; intro h; cases h; exact hB ⟨rfl, rfl⟩
                · intro h; cases h
              · intro hn2 hb hd
                refine deleteOkExcept_no_child (i := i) hc hk hb.1 hrestr (hd1 hd) hx hp
                  (by rw [← hb.2]; exact hpo) ?_
                split
                · intro h; cases h; exact hA ⟨rfl, rfl⟩
                · intro h; cases h
              · intro _ _; exact hpp
      exact dangling_step1 hc hk hrestr hself (Step1.of_post hen hi hr hdel hos) ih
    · obtain ⟨en, j, os, r, v, bound, hen, hj, hr, hdel, hos, rfl⟩ := Model.mem_splitSucc hsp
      exact DanglingInv.of_sameShape (State.sameShape_marks _ u v bound)
        (dangling_step1 hc hk hrestr hself ((Step1.of_post hen hj hr hdel hos).setRun u v) ih)

/-- `DanglingKey_*` holds in every reachable state when the child is created and the key
restricts the delete (D16, from D7 and D9): the rule the build checks is one the semantics
already keeps, for every model of the fragment. -/
theorem dangling_holds {M : Model} {β : Bounds} {c ki : Nat} {ce : Ent} {k : Key}
    (hc : M.ents[c]? = some ce) (hk : ce.keys[ki]? = some k) (hcreated : M.created c = true)
    (hrestr : k.restricts = true) (hself : k.parent ≠ c)
    (hnoswap : NoSwap M c k.parent) (hlinks : LinksTo M c ki k.parent)
    {s : State} (h : (M.lts β).Reach s) : M.ruleHolds s (.dangling c ki) = true := by
  have hinv := dangling_inv hc hk hcreated hrestr hself hnoswap hlinks h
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
