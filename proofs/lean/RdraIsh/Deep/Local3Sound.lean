import RdraIsh.Deep.Local3Model
import RdraIsh.Deep.Local3Built
open RdraIsh RdraIsh.Built RdraIsh.Deep

/-!
# The soundness of the local check of `Core₃ₐ`

docs/design/lean-deep-compile.md, "Core₃". A model that passes `check3` steps as its split model
`M3`, which passes `Core₂ₐ`'s check: a one-row action as itself, a two-entity one as its parent's
update, then its child's create with the updated row as its owner (`succ2_split`). Under each
binding the built two-entity action steps as its two parts (`two_step`), each of which is a
binding of an action of `M3` (`bind_step2`).
-/

namespace RdraIsh.Deep

variable {M : Model} {T : TS} {β : Bounds}

/-! ## The model's steps by action -/

/-- The successors of `s` by action `a` at index `k` (the body of `Model.succActs`). -/
def Model.branch (M : Model) (m : Nat) (s : State) (a : Act) (k : Nat) : List (Label × State) :=
  if let some o := a.other then M.succ2 m s a k o else
  match M.ents[a.ent]? with
  | none => []
  | some e =>
    (a.slots s).flatMap fun i =>
      if a.kind = .delete && !M.deleteOk s a.ent i then [] else
      (a.ownerChoices e s).flatMap fun owners =>
        (a.post m e (M.guardHolds s a.ent i none) (M.parentVal s a.ent) owners
          (s.row a.ent i)).map fun r =>
          ({ act := k, slot := i }, s.put a.ent i r)

theorem succActs_branch (M : Model) (m : Nat) (s : State) :
    M.succActs m s = M.acts.zipIdx.flatMap fun (a, k) => M.branch m s a k := rfl

theorem branch_M3 : (M3 M).branch = M.branch := rfl

theorem branch_act {m : Nat} {s : State} {a : Act} {k : Nat} {l : Label} {t : State}
    (h : (l, t) ∈ M.branch m s a k) : l.act = k := by
  unfold Model.branch at h
  split at h
  · unfold Model.succ2 at h
    split at h
    · simp at h
      obtain ⟨i, -, j, -, -, os, -, oos, -, r1, r2, -, rfl, -⟩ := h
      rfl
    · simp at h
  · split at h
    · simp at h
    · simp at h
      obtain ⟨i, -, -, os, -, r, -, rfl, -⟩ := h
      rfl

/-- The successors labelled with action `j` are those of action `j`. -/
theorem mem_succ_at (hs : M.splits = []) {m : Nat} {s t : State} (j : Nat) :
    (∃ l, (l, t) ∈ M.succ m s ∧ l.act = j) ↔
      ∃ a, M.acts[j]? = some a ∧ ∃ l, (l, t) ∈ M.branch m s a j := by
  unfold Model.succ
  rw [hs, succActs_branch]
  simp only [List.zipIdx_nil, List.flatMap_nil, List.append_nil, List.mem_flatMap, Prod.exists,
    List.mem_zipIdx_iff_getElem?]
  constructor
  · rintro ⟨l, ⟨a, k, hk, hl⟩, rfl⟩
    have := branch_act hl
    subst this
    exact ⟨a, hk, l, hl⟩
  · rintro ⟨a, hj, l, hl⟩
    exact ⟨l, ⟨a, j, hj, hl⟩, branch_act hl⟩

/-- A one-row action's successors do not read its index. -/
theorem branch_one {m : Nat} {s : State} {a : Act} (hao : a.other = none) (j j' : Nat)
    (t : State) : (∃ l, (l, t) ∈ M.branch m s a j) ↔ ∃ l, (l, t) ∈ M.branch m s a j' := by
  simp only [Model.branch, hao]
  split
  · simp
  · simp only [List.mem_flatMap, List.mem_map, List.mem_ite_nil_left, Prod.mk.injEq]
    constructor <;> rintro ⟨l, i, hi, hd, os, hos, r, hr, -, rfl⟩ <;>
      exact ⟨_, i, hi, hd, os, hos, r, hr, rfl, rfl⟩

/-! ## A two-entity step as two steps of `M3` -/

theorem rows_put_ne {s : State} {e e' i : Nat} {r : Row} (h : e ≠ e') :
    (s.put e i r).rows e' = s.rows e' := by
  unfold State.put State.rows
  simp only [List.getD_eq_getElem?_getD, List.getElem?_set]
  split
  · rename_i h'; exact absurd h' h
  · rfl

theorem slots_put_ne {s : State} {a : Act} {e i : Nat} {r : Row} (h : e ≠ a.ent) :
    a.slots (s.put e i r) = a.slots s := by
  have hr := rows_put_ne (s := s) (i := i) (r := r) h
  simp only [Act.slots, hr]

theorem filter_mandatory : ∀ (keys : List Key) (k : Nat) {key : Key}, keys[k]? = some key →
    key.optional = false → (∀ ki kk, keys[ki]? = some kk → ki ≠ k → kk.optional = true) →
    keys.filter (!·.optional) = [key]
  | [], _, _, hk, _, _ => by simp at hk
  | kk :: ks, 0, key, hk, hko, hopt => by
    simp only [List.getElem?_cons_zero, Option.some.injEq] at hk
    subst hk
    simp only [List.filter_cons, hko, Bool.not_false, ↓reduceIte, List.cons.injEq, true_and]
    rw [List.filter_eq_nil_iff]
    intro x hx
    obtain ⟨n, hn⟩ := List.mem_iff_getElem?.mp hx
    simp [hopt (n + 1) x (by simpa using hn) (by omega)]
  | kk :: ks, k + 1, key, hk, hko, hopt => by
    have h0 : kk.optional = true := hopt 0 kk rfl (by omega)
    simp only [List.filter_cons, h0, Bool.not_true, Bool.false_eq_true, ↓reduceIte]
    exact filter_mandatory ks k (by simpa using hk) hko fun ki x hx hne =>
      hopt (ki + 1) x (by simpa using hx) (by omega)

/-- The parents a create of the child binds: a present slot of the parent's entity. -/
theorem parentChoices_two {M : Model} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h : TwoAct M a o k eo) (s : State) (x : Nat) :
    [x] ∈ parentChoices eo s ↔ x ∈ s.presentSlots a.ent := by
  obtain ⟨key, hkey, hkp, hko⟩ := h.key
  simp [parentChoices, filter_mandatory eo.keys k hkey hko h.opt, cartesian, hkp]

/-- The parent's row stays present after its update. -/
theorem present_after_main {M : Model} {a : Act} {o : Other} {k : Nat} {eo : Ent}
    (h3 : Core2a (M3 M)) (ha : a ∈ M.acts) (h : TwoAct M a o k eo) {m : Nat} {e : Ent}
    {s : State} {i : Nat} (hi : i ∈ a.slots s) {r1 : Row}
    (hr1 : r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
      (s.row a.ent i)) :
    i ∈ (s.put a.ent i r1).presentSlots a.ent := by
  obtain ⟨hil, hex⟩ := Act.ex_of_mem_slots hi
  have hmain := mainAct_mem ha h.other
  obtain ⟨p, -, -, -, rfl⟩ := (mem_post_upd (a := paramAct (mainAct a)) h.kind
    (h3.copies (mainAct a) hmain) r1).mp hr1
  simp only [State.presentSlots, List.mem_filter, List.mem_range, State.length_rows_put]
  refine ⟨hil, ?_⟩
  rw [State.row_put_same _ _ _ _ (State.lt_length_of_rows' hil) hil]
  simp only [h.kind, reduceCtorEq, ↓reduceIte] at hex
  simp [hex]

/-- The two steps of `M3` a two-entity step of `Core₃ₐ` takes. -/
theorem two_steps_M3 {a : Act} {o : Other} {k : Nat} {eo : Ent} (h3 : Core2a (M3 M))
    (hc1 : Core1 (M2 (M3 M))) (ha : a ∈ M.acts) (h : TwoAct M a o k eo) (hne : a.ent ≠ o.ent)
    {m : Nat} {s : State} {e : Ent} (he : M.ents[a.ent]? = some e) {i : Nat}
    (hi : i ∈ a.slots s) (hpc : parentCond M s (mainAct a) i e.baseOwners = true) {r1 : Row}
    (hr1 : r1 ∈ (paramAct (mainAct a)).post m e rowHolds (fun _ _ _ => none) e.baseOwners
      (s.row a.ent i)) {j : Nat} (hj : j ∈ (childAct a o).slots s) {r2 : Row}
    (hr2 : r2 ∈ (paramAct (childAct a o)).post m eo rowHolds (fun _ _ _ => none)
      (fillOwners eo.keys [i]) (s.row o.ent j)) :
    (∃ l, (l, s.put a.ent i r1) ∈ (M3 M).succ m s) ∧
      ∃ l, (l, (s.put a.ent i r1).put o.ent j r2) ∈ (M3 M).succ m (s.put a.ent i r1) := by
  have hmain := mainAct_mem ha h.other
  have hchild := childAct_mem ha h.other
  obtain ⟨jm, hjm⟩ := List.mem_iff_getElem?.mp hmain
  obtain ⟨jc, hjc⟩ := List.mem_iff_getElem?.mp hchild
  refine ⟨?_, ?_⟩
  · obtain ⟨l, hl, -⟩ := (succ_core2a_label h3 jm).mpr ⟨mainAct a, hjm, e, he, i, hi,
      fun hd => by simp [mainAct, h.kind] at hd, e.baseOwners,
      by simp [Act.ownerChoices, paramAct, mainAct, h.kind], hpc, r1, hr1, rfl⟩
    exact ⟨l, hl⟩
  · have hpar := (parentChoices_two h (s.put a.ent i r1) i).mpr
      (present_after_main h3 ha h hi hr1)
    have hcr : (paramAct (childAct a o)).kind = .create := by simp [paramAct, childAct, h.okind]
    have hown : fillOwners eo.keys [i] ∈
        (paramAct (childAct a o)).ownerChoices eo (s.put a.ent i r1) := by
      rw [ownerChoices_create hc1 (List.mem_map_of_mem hchild) hcr]
      exact List.mem_map_of_mem hpar
    have hrow : (s.put a.ent i r1).row (childAct a o).ent j = s.row o.ent j := by
      show (s.put a.ent i r1).row o.ent j = s.row o.ent j
      simp only [State.row, rows_put_ne hne]
    obtain ⟨l, hl, -⟩ := (succ_core2a_label h3 jc).mpr ⟨childAct a o, hjc, eo, h.oent, j,
      by rw [slots_put_ne hne]; exact hj,
      fun hd => by simp [childAct, h.okind] at hd, fillOwners eo.keys [i], hown,
      by simp [parentCond, otherCond, quantCond, childAct], r2, by rw [hrow]; exact hr2, rfl⟩
    exact ⟨l, hl⟩

end RdraIsh.Deep
