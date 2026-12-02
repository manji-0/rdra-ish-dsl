import RdraIsh.Deep.Props

/-!
# Entities per parent: `entity X @per(Parent)` (#689)

`entity X @per(Parent) { … }` is sugar (docs/theory/semantics.md, "Entities per parent"): it
expands to a mandatory 1:1 key `relate(X, Parent, 1:1)`, a `status` that starts at `none`, and
no `creates` or `deletes` of `X`, nor a use case that updates `X` beside a created parent, which
would move it to another parent (`analysis::per`). This file proves what the sugar promises
from that expansion alone, over every model of the deep embedding's fragment:

- `per_frame`: no step changes whether a row of `X` exists, nor the parents it names;
- `per_rows`: in every reachable state, slot `i` of `X` is present and names parent slot `i`
  (D4 starts it so, by **Identity**), for every slot of `X`;
- `per_one_child`: so each of the first `β.slots X` parent slots, which under the `@per` bound
  (as many `X` slots as parent slots) is every parent slot, has exactly one present row of `X`
  that names it: the row of its own slot.

They are stated over `Model.lts`, so they hold of the transition system the semantics
defines.
-/

namespace RdraIsh.Deep

/-- What `entity c @per(parent)` expands to, read on the model: key `ki` of entity `c` is a
mandatory 1:1 key (`relate(c, parent, 1:1)`), no action creates or deletes a row of `c`, and
no two-entity action creates a parent of a row of `c` it updates, which would move that row to
the created parent (D8, `Act.starts2`). -/
structure PerKey (M : Model) (c ki : Nat) (ce : Ent) (k : Key) : Prop where
  ent : M.ents[c]? = some ce
  key : ce.keys[ki]? = some k
  unique : k.unique = true
  mandatory : k.optional = false
  notCreated : M.created c = false
  noDelete : ∀ a ∈ M.allActs, a.writesAs c .delete = false
  noMove : ∀ a ∈ M.acts, ∀ o, a.other = some o →
    (a.ent = c → ∀ kk, o.link = .childOf kk → o.kind ≠ .create) ∧
    (o.ent = c → ∀ kk, o.link = .parentOf kk → a.kind ≠ .create)

/-- `t` keeps the slots of entity `c`, and the existence and owners of each of its rows. -/
def KeepsRows (c : Nat) (s t : State) : Prop :=
  (t.rows c).length = (s.rows c).length ∧
    ∀ j, (t.row c j).ex = (s.row c j).ex ∧ (t.row c j).owners = (s.row c j).owners

theorem KeepsRows.of_sameShape {c : Nat} {s t : State} (h : State.SameShape s t) :
    KeepsRows c s t :=
  ⟨h.1 c, fun j => ⟨(h.2 c j).1, (h.2 c j).2.2⟩⟩

theorem KeepsRows.trans {c : Nat} {s t w : State} (h1 : KeepsRows c s t) (h2 : KeepsRows c t w) :
    KeepsRows c s w :=
  ⟨(h2.1).trans h1.1, fun j => ⟨(h2.2 j).1.trans (h1.2 j).1, (h2.2 j).2.trans (h1.2 j).2⟩⟩

/-- Every use case of the model is one of its actions. -/
theorem Model.mem_allActs_of_acts {M : Model} {a : Act} (h : a ∈ M.acts) : a ∈ M.allActs :=
  List.mem_append_left _ h

/-- Every step of a split use case is one of the model's actions. -/
theorem Model.mem_allActs_of_steps {M : Model} {sp : Split} {a : Act} (hsp : sp ∈ M.splits)
    (ha : a ∈ sp.steps) : a ∈ M.allActs :=
  List.mem_append_right _ (List.mem_flatMap.mpr ⟨sp, hsp, ha⟩)

/-- An action of a `@per` entity's row neither creates nor deletes it: it updates it. -/
theorem PerKey.update_of_ent {M : Model} {c ki : Nat} {ce : Ent} {k : Key}
    (hp : PerKey M c ki ce k) {a : Act} (ha : a ∈ M.allActs) (hc : a.ent = c) :
    a.kind = .update := by
  have hcr : a.writesAs c .create = false := by
    have := hp.notCreated
    unfold Model.created at this
    exact (List.any_eq_false.mp this) a ha |> fun h => by simpa using h
  have hdel := hp.noDelete a ha
  unfold Act.writesAs at hcr hdel
  cases hk : a.kind <;> simp_all

/-- The other row of a two-entity action, when it is a `@per` entity's, is updated. -/
theorem PerKey.update_of_other {M : Model} {c ki : Nat} {ce : Ent} {k : Key}
    (hp : PerKey M c ki ce k) {a : Act} {o : Other} (ha : a ∈ M.acts) (ho : a.other = some o)
    (hc : o.ent = c) : o.kind = .update := by
  have hdel := hp.noDelete a (Model.mem_allActs_of_acts ha)
  have hcr : a.writesAs c .create = false := by
    have := hp.notCreated
    unfold Model.created at this
    exact (List.any_eq_false.mp this) a (Model.mem_allActs_of_acts ha) |> fun h => by simpa using h
  unfold Act.writesAs at hcr hdel
  cases hk : o.kind <;> simp_all

/-- An updated row keeps its existence and owners (D8). -/
theorem post_keeps_of_update {a : Act} {m : Nat} {e : Ent} {hl : Row → Guard → Bool}
    {pv : Row → Nat → Nat → Option Val} {os : List (Option Nat)} {r r' : Row}
    (h : r' ∈ a.post m e hl pv os r) (hk : a.kind = .update) :
    r'.ex = r.ex ∧ r'.owners = r.owners :=
  (Act.post_shape h).2.1 hk

/-- A step that puts, at one slot of `c`, a row with the slot's existence and owners keeps the
rows of `c`. -/
theorem keepsRows_put {c : Nat} {s : State} {e i : Nat} {r : Row}
    (hr : e = c → r.ex = (s.row c i).ex ∧ r.owners = (s.row c i).owners) :
    KeepsRows c s (s.put e i r) := by
  refine ⟨State.length_rows_put s e i c r, fun j => ?_⟩
  by_cases hb : c = e ∧ j = i
  · obtain ⟨rfl, rfl⟩ := hb
    by_cases hj : j < (s.rows c).length
    · rw [State.row_put_same s c j r (State.lt_length_of_rows' hj) hj]
      exact hr rfl
    · rw [State.row_put_out s c j r hj]
      exact ⟨rfl, rfl⟩
  · rw [State.row_put_other s e i c j r ((Decidable.not_and_iff_not_or_not).mp hb)]
    exact ⟨rfl, rfl⟩

/-- A two-entity step keeps the rows of a `@per` entity: neither of its rows is created, so a
row of the entity is updated, which keeps its existence and owners (D8). -/
theorem PerKey.keeps_succ2R {M : Model} {c ki : Nat} {ce : Ent} {k : Key}
    (hp : PerKey M c ki ce k) {m : Nat} {s t : State} {l : Label} {a : Act} {kk : Nat}
    {o : Other} {oreads : Nat → Bool} (ha : a ∈ M.acts) (ho : a.other = some o)
    (h : (l, t) ∈ M.succ2R m s a kk o oreads) : KeepsRows c s t := by
  obtain ⟨e, eo, i, j, r1, r2, os, oos, -, -, hi, hj, -, -, -, -, -, hr, rfl⟩ :=
    Model.mem_succ2R h
  obtain ⟨pick, hpick⟩ := Act.mem_post2 hr
  obtain ⟨hlt1, -⟩ := Act.ex_of_mem_slots hi
  obtain ⟨hlt2, -⟩ := Kind.ex_of_mem_slots hj
  have hown := @rows2_owners a o (a.starts2 o e eo os oos i j (s.row a.ent i) (s.row o.ent j))
    pick
  have hshape := @Act.rows2_shape a o e eo os oos i j (s.row a.ent i) (s.row o.ent j) pick
  rw [← hpick] at hown hshape
  simp only at hown hshape
  -- With no created row, the rows start as they were (`startRow` of an update).
  have hstart1 : a.ent = c →
      (a.starts2 o e eo os oos i j (s.row a.ent i) (s.row o.ent j)).1 = s.row a.ent i := by
    intro hc
    have hk1 := hp.update_of_ent (Model.mem_allActs_of_acts ha) hc
    have hn := (hp.noMove a ha o ho).1 hc
    cases hl : o.link
    · simp [Act.starts2, startRow, hk1, hl, hn _ hl]
    · simp [Act.starts2, startRow, hk1, hl]
  have hstart2 : o.ent = c →
      (a.starts2 o e eo os oos i j (s.row a.ent i) (s.row o.ent j)).2 = s.row o.ent j := by
    intro hc
    have hk2 := hp.update_of_other ha ho hc
    have hn := (hp.noMove a ha o ho).2 hc
    cases hl : o.link
    · simp [Act.starts2, startRow, hk2, hl]
    · simp [Act.starts2, startRow, hk2, hl, hn _ hl]
  refine ⟨?_, fun x => ?_⟩
  · rw [State.length_rows_put, State.length_rows_put]
  · rw [State.row_put2 s _ _ _ _ r1 r2 hlt1 hlt2]
    split
    · rename_i hb
      obtain ⟨rfl, rfl⟩ := hb
      have hk2 := hp.update_of_other ha ho rfl
      exact ⟨hshape.2.2.2.2.1 hk2, hown.2.trans (by rw [hstart2 rfl])⟩
    · split
      · rename_i _ hb
        obtain ⟨rfl, rfl⟩ := hb
        have hk1 := hp.update_of_ent (Model.mem_allActs_of_acts ha) rfl
        exact ⟨hshape.2.1 hk1, hown.1.trans (by rw [hstart1 rfl])⟩
      · exact ⟨rfl, rfl⟩

/-- A successor of `s` is a use case's (`Model.succActs`), a two-entity use case's whose other
row binds the parents some `oreads` names (`Model.succBound`), or a step's of a split use case
of the model: `Model.mem_succ`, with the split step's membership kept. -/
theorem Model.mem_succ_parts {M : Model} {m : Nat} {s t : State} {l : Label}
    (h : (l, t) ∈ M.succ m s) :
    (l, t) ∈ M.succActs m s ∨
      (∃ (a : Act) (k : Nat) (o : Other) (oreads : Nat → Bool), a ∈ M.acts ∧
        a.other = some o ∧ (l, t) ∈ M.succ2R m s a k o oreads) ∨
      ∃ (u n : Nat) (sp : Split) (a : Act), sp ∈ M.splits ∧ a ∈ sp.steps ∧
        (l, t) ∈ M.splitSucc m s u n sp a := by
  replace h := (List.mem_filter.mp h).1
  rcases List.mem_append.mp h with h | h
  · unfold Model.succBase at h
    rcases List.mem_append.mp h with h | h
    · exact Or.inl h
    · simp only [List.mem_flatMap] at h
      obtain ⟨⟨sp, u⟩, hsp, ⟨a, n⟩, ha, h⟩ := h
      exact Or.inr (Or.inr ⟨u, n, sp, a,
        List.mem_of_getElem? (List.mem_zipIdx_iff_getElem?.mp hsp),
        List.mem_of_getElem? (List.mem_zipIdx_iff_getElem?.mp ha), h⟩)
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
      · exact Or.inr (Or.inl ⟨a, k, o, _, hacts, ho, hin⟩)

/-- No step changes whether a row of a `@per` entity exists, nor the parents it names. -/
theorem per_frame {M : Model} {β : Bounds} {c ki : Nat} {ce : Ent} {k : Key}
    (hp : PerKey M c ki ce k) {s t : State} {l : Label} (h : (M.lts β).step s l t) :
    KeepsRows c s t := by
  rcases Model.mem_succ_parts h with h | ⟨a, kk, o, oreads, ha, ho, h⟩ |
      ⟨u, n, sp, a, hsp, ha, h⟩
  · rcases Model.mem_succActs_cases h with
        ⟨a, e, i, os, r, ha, -, -, -, hr, rfl, -, -, -⟩ | ⟨a, kk, o, ha, ho, h⟩
    · exact keepsRows_put fun hc =>
        by subst hc; exact post_keeps_of_update hr (hp.update_of_ent (Model.mem_allActs_of_acts ha) rfl)
    · exact hp.keeps_succ2R ha ho h
  · exact hp.keeps_succ2R ha ho h
  · obtain ⟨e, i, os, r, v, bound, -, -, hr, -, -, rfl⟩ := Model.mem_splitSucc h
    have hput : KeepsRows c s (s.put a.ent i (r.setRun u v)) := keepsRows_put fun hc => by
      subst hc
      have := post_keeps_of_update hr (hp.update_of_ent (Model.mem_allActs_of_steps hsp ha) rfl)
      exact ⟨this.1, this.2⟩
    exact hput.trans (KeepsRows.of_sameShape (State.sameShape_marks _ u v bound))

/-- Every initial state has `β.slots c` slots of a `@per` entity `c`, slot `i` present and
naming parent slot `i` (D4: a pre-existing entity's slots are present, and a mandatory 1:1
key starts by **Identity**). -/
theorem per_init {M : Model} {β : Bounds} {c ki : Nat} {ce : Ent} {k : Key}
    (hp : PerKey M c ki ce k) {s : State} (hs : s ∈ M.inits β) :
    (s.rows c).length = β.slots c ∧ ∀ i, i < β.slots c →
      (s.row c i).ex = .present ∧ (s.row c i).owners.getD ki none = some i := by
  unfold Model.inits at hs
  have hlen := length_of_mem_cartesian hs
  simp only [List.length_map, List.length_zipIdx] at hlen
  have hcl : c < M.ents.length := (List.getElem?_eq_some_iff.mp hp.ent).1
  have hsc : c < s.length := by omega
  obtain ⟨xs, hxs, hrows⟩ := mem_cartesian hs (List.getElem?_eq_getElem hsc)
  simp [List.getElem?_map, List.getElem?_zipIdx, hp.ent] at hxs
  subst hxs
  have hrowsc : s.rows c = s[c] := by
    simp [State.rows, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hsc]
  have hlenc : (s.rows c).length = β.slots c := by
    rw [hrowsc, length_of_mem_cartesian hrows]; simp
  refine ⟨hlenc, fun i hi => ?_⟩
  have hilt : i < s[c].length := by rw [← hrowsc, hlenc]; exact hi
  obtain ⟨ys, hys, hrow⟩ := mem_cartesian hrows (List.getElem?_eq_getElem hilt)
  simp [hi] at hys
  subst hys
  simp only [List.mem_flatMap, List.mem_map] at hrow
  obtain ⟨vals, -, owners, howners, hr⟩ := hrow
  have hrowi : s.row c i = s[c][i] := by
    simp [State.row, hrowsc, List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hilt]
  rw [hrowi, ← hr]
  refine ⟨by simp [hp.notCreated], ?_⟩
  have hkl : ki < ce.keys.length := (List.getElem?_eq_some_iff.mp hp.key).1
  have holen := length_of_mem_cartesian howners
  simp only [List.length_map] at holen
  have hki : ki < owners.length := by omega
  obtain ⟨zs, hzs, hz⟩ := mem_cartesian howners (List.getElem?_eq_getElem hki)
  simp [List.getElem?_map, hp.key] at hzs
  subst hzs
  simp only [Model.starts, hp.notCreated, hp.mandatory, hp.unique, Bool.false_or,
    Bool.false_and, Bool.true_or, ite_true, Bool.false_eq_true, ite_false,
    List.mem_singleton] at hz
  simp [List.getD_eq_getElem?_getD, List.getElem?_eq_getElem hki, hz]

/-- In every reachable state, every slot of a `@per` entity `c` is present and names the
parent slot of its own index on the `@per` key: the start D4 gives it, which `per_frame` keeps. -/
theorem per_rows {M : Model} {β : Bounds} {c ki : Nat} {ce : Ent} {k : Key}
    (hp : PerKey M c ki ce k) {s : State} (h : (M.lts β).Reach s) :
    (s.rows c).length = β.slots c ∧ ∀ i, i < β.slots c →
      (s.row c i).ex = .present ∧ (s.row c i).owners.getD ki none = some i := by
  induction h with
  | init hs => exact per_init hp hs
  | step _ hst ih =>
    have hf := per_frame hp hst
    refine ⟨hf.1.trans ih.1, fun i hi => ?_⟩
    rw [(hf.2 i).1, (hf.2 i).2]
    exact ih.2 i hi

/-- A slot past the rows of an entity holds no present row. -/
theorem State.row_ex_of_le {s : State} {e j : Nat} (h : (s.rows e).length ≤ j) :
    (s.row e j).ex = .absent := by
  simp [State.row, List.getD_eq_getElem?_getD, List.getElem?_eq_none h]

/-- `@per` keeps its promise: in every reachable state, each of the first `β.slots c` parent
slots `p` has exactly one present row of `c` that names it on the `@per` key, the row of slot
`p`. With as many slots of `c` as of the parent, as the `@per` bound gives, that is every parent
slot. -/
theorem per_one_child {M : Model} {β : Bounds} {c ki : Nat} {ce : Ent} {k : Key}
    (hp : PerKey M c ki ce k) {s : State} (h : (M.lts β).Reach s) {p : Nat}
    (hpl : p < β.slots c) :
    ((s.row c p).ex = .present ∧ (s.row c p).owners.getD ki none = some p) ∧
      ∀ j, (s.row c j).ex = .present → (s.row c j).owners.getD ki none = some p → j = p := by
  obtain ⟨hlen, hrows⟩ := per_rows hp h
  refine ⟨hrows p hpl, fun j hj ho => ?_⟩
  by_cases hjl : j < β.slots c
  · rw [(hrows j hjl).2] at ho
    exact Option.some.inj ho
  · rw [State.row_ex_of_le (by omega)] at hj
    exact absurd hj (by decide)

end RdraIsh.Deep
